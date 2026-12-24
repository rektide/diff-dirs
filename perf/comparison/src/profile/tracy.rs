//! One-shot native session owned by the profile command, never production code.
use crate::Result;
use diff_dirs_perf_fixture::write_record;
use diff_dirs_perf_runner::artifacts;
use serde::Serialize;
use std::{
    fs::{self, File},
    io,
    net::{Ipv4Addr, TcpListener},
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use tracing::{Dispatch, dispatcher};
use tracing_subscriber::prelude::*;
use tracy_client::Client;

const ATTACH: Duration = Duration::from_secs(3);
const CAPTURE: Duration = Duration::from_secs(60);
const FINISH: Duration = Duration::from_secs(10);
const POLL: Duration = Duration::from_millis(10);
const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;
const TRACE: &str = "comparison.tracy";

#[derive(Serialize)]
pub(super) struct Evidence {
    collector: PathBuf,
    collector_sha256: String,
    argv: Vec<String>,
    protocol: u32,
    attach_ms: u128,
    capture_ms: u128,
    finish_ms: u128,
    max_file_bytes: u64,
    pub(super) attached: bool,
    pub(super) trace_bytes: Option<u64>,
    pub(super) trace_sha256: Option<String>,
}

pub(super) struct Active<'a> {
    dispatch: Dispatch,
    collector: &'a mut Collector,
    deadline: Instant,
}

impl Active<'_> {
    pub(super) fn check(&mut self) -> Result<()> {
        if let Some(status) = self.collector.0.try_wait()? {
            return Err(format!(
                "Tracy collector exited during replay ({status}); see capture.stdout/stderr"
            )
            .into());
        }
        if Instant::now() >= self.deadline || !Client::is_connected() {
            return Err("Tracy capture deadline or collector disconnect during replay".into());
        }
        Ok(())
    }

    pub(super) fn dispatch(&self) -> &Dispatch {
        &self.dispatch
    }
}

struct Collector(Child);

impl Collector {
    fn wait_until(&mut self, deadline: Instant) -> Result<Option<ExitStatus>> {
        loop {
            let status = self.0.try_wait()?;
            if status.is_some() || Instant::now() >= deadline {
                return Ok(status);
            }
            thread::sleep(POLL);
        }
    }
}

impl Drop for Collector {
    fn drop(&mut self) {
        if matches!(self.0.try_wait(), Ok(None)) {
            let _ = self.0.kill();
            let _ = self.wait_until(Instant::now() + Duration::from_millis(250));
        }
    }
}

fn port() -> Result<u16> {
    let port: u16 = std::env::var("TRACY_PORT")
        .map_err(
            |_| "explicit capture requires TRACY_PORT set to a free localhost port (1024..=65535)",
        )?
        .parse()?;
    if port < 1024 {
        return Err("TRACY_PORT must be in 1024..=65535".into());
    }
    if std::env::var_os("TRACY_NO_EXIT").is_some_and(|v| v.as_encoded_bytes().starts_with(b"1")) {
        return Err("unset TRACY_NO_EXIT for bounded capture".into());
    }
    // Fail early on the wrong/occupied port; the native client must bind it
    // next. Use only a trusted localhost (a Tracy port is not authenticated).
    TcpListener::bind((Ipv4Addr::LOCALHOST, port))?;
    Ok(port)
}

/// The caller must be the sole Tracy owner and invoke this at most once per
/// process. All dispatches, including the scoped worker pool, end before stop.
pub(super) unsafe fn capture<T>(
    tool: &Path,
    output: &Path,
    evidence: &mut Option<Evidence>,
    replay: impl FnOnce(&mut Active<'_>) -> Result<T>,
) -> Result<T> {
    let port = port()?;
    let tool = fs::canonicalize(tool)?;
    let stdout = output.join("capture.stdout");
    let trace = output.join(TRACE);
    let args = [
        "-a".into(),
        "127.0.0.1".into(),
        "-p".into(),
        port.to_string(),
        "-s".into(),
        CAPTURE.as_secs().to_string(),
        "-m".into(),
        "1".into(),
        "-o".into(),
        TRACE.into(),
    ];
    *evidence = Some(Evidence {
        collector: tool.clone(),
        collector_sha256: artifacts::sha256(&tool)?,
        argv: args.to_vec(),
        protocol: 83,
        attach_ms: ATTACH.as_millis(),
        capture_ms: CAPTURE.as_millis(),
        finish_ms: FINISH.as_millis(),
        max_file_bytes: MAX_FILE_BYTES,
        attached: false,
        trace_bytes: None,
        trace_sha256: None,
    });
    let evidence = evidence.as_mut().expect("collector evidence initialized");
    write_record(&output.join("capture-start.json"), evidence)?;
    let mut command = Command::new(tool);
    command
        .args(args)
        .current_dir(output)
        .stdin(Stdio::null())
        .stdout(File::create_new(&stdout)?)
        .stderr(File::create_new(output.join("capture.stderr"))?);
    let parent = std::process::id();
    // Only async-signal-safe syscalls in the forked child. The kernel bounds
    // file growth, and even a killed profile process cannot orphan its collector.
    unsafe {
        command.pre_exec(move || {
            if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL, 0, 0, 0) != 0 {
                return Err(io::Error::last_os_error());
            }
            if libc::getppid() as u32 != parent {
                return Err(io::Error::from_raw_os_error(libc::ESRCH));
            }
            let limit = libc::rlimit {
                rlim_cur: MAX_FILE_BYTES,
                rlim_max: MAX_FILE_BYTES,
            };
            if libc::setrlimit(libc::RLIMIT_FSIZE, &limit) != 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut collector = Collector(command.spawn()?);
    let dispatch =
        Dispatch::new(tracing_subscriber::registry().with(tracing_tracy::TracyLayer::default()));
    let attach_deadline = Instant::now() + ATTACH;
    // Do not return early after native startup; the owner must drain it first.
    let result = (|| -> Result<T> {
        loop {
            if let Some(status) = collector.0.try_wait()? {
                return Err(format!("Tracy collector exited before attach ({status}); see capture.stdout/stderr for protocol or startup errors").into());
            }
            if Client::is_connected() {
                evidence.attached = true;
                break;
            }
            if Instant::now() >= attach_deadline {
                return Err("Tracy attach deadline exceeded; see capture.stdout/stderr".into());
            }
            thread::sleep(POLL);
        }
        let mut active = Active {
            dispatch: dispatch.clone(),
            collector: &mut collector,
            deadline: Instant::now() + CAPTURE,
        };
        dispatcher::with_default(&dispatch, || {
            let result = replay(&mut active)?;
            active.check()?;
            Ok(result)
        })
    })();
    drop(dispatch);
    // The collector has no useful data to drain on attach failure.
    if !evidence.attached && matches!(collector.0.try_wait(), Ok(None)) {
        let _ = collector.0.kill();
    }
    let deadline = Instant::now() + FINISH;
    let (send, recv) = mpsc::channel();
    let note = output.join("capture-timeout.txt");
    let watchdog = thread::spawn(move || {
        if matches!(
            recv.recv_timeout(deadline.saturating_duration_since(Instant::now())),
            Err(mpsc::RecvTimeoutError::Timeout)
        ) {
            // Native shutdown waits for network queries, without a deadline API.
            // The already-retained request is authoritative on this hard failure.
            let _ = fs::write(note, "Tracy native shutdown deadline exceeded\n");
            std::process::exit(124);
        }
    });
    // SAFETY: the one-shot driver owns the only client and shuts down on the
    // startup thread. All entered spans, dispatch scopes and workers have ended.
    unsafe { tracy_client_sys::___tracy_shutdown_profiler() };
    let _ = send.send(());
    let _ = watchdog.join();
    let status = collector.wait_until(deadline)?;
    let result = result?;
    let status = status.ok_or("Tracy collector did not exit before the finish deadline")?;
    if !status.success() {
        return Err(format!("Tracy collector failed ({status}); see capture.stdout/stderr").into());
    }
    // tracy-capture 0.15 can exit zero on instrumentation or write failure.
    let log = fs::read_to_string(&stdout)?;
    if log.contains("Instrumentation failure:") || !log.contains("Trace size ") {
        return Err(
            "Tracy collector did not report a clean save; see capture.stdout/stderr".into(),
        );
    }
    let meta = fs::symlink_metadata(&trace)?;
    if !meta.is_file() || !(1..MAX_FILE_BYTES).contains(&meta.len()) {
        return Err("Tracy output missing, empty, or at its file-size limit".into());
    }
    evidence.trace_bytes = Some(meta.len());
    evidence.trace_sha256 = Some(artifacts::sha256(&trace)?);
    Ok(result)
}
