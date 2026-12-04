//! Development-only measurements of actual InspectionEpoch operations.

use std::collections::BTreeMap;
use std::fs::{File, OpenOptions};
use std::io::{self, BufWriter, Write};
use std::panic::Location;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::thread::{self, ThreadId};

static RUN: OnceLock<Run> = OnceLock::new();

struct Run {
    uncached: bool,
    counting: bool,
    tracing: bool,
    next_epoch: AtomicU64,
    output: Mutex<Output>,
}

struct Output {
    counts: Option<File>,
    trace: Option<BufWriter<File>>,
    owner: Option<ThreadId>,
    serial: bool,
    error: Option<io::Error>,
    totals: BTreeMap<&'static str, Totals>,
}

#[derive(Default)]
struct Totals {
    epochs: u64,
    requests: u64,
    prefixes: u64,
    reads: u64,
    peak: u64,
}

/// Explicit process-wide opt-in for a scratch executable. Finish after joining
/// all work. With no settings, the original cache runs and no recorder exists.
pub struct Capture;

impl Capture {
    pub fn start() -> io::Result<Self> {
        let policy = std::env::var_os("DIFF_DIRS_ROUTE_POLICY");
        let uncached = match policy.as_deref().and_then(|s| s.to_str()) {
            None if policy.is_none() => false,
            Some("whole") => false,
            Some("none") => true,
            _ => return Err(io::Error::other("DIFF_DIRS_ROUTE_POLICY must be whole or none")),
        };
        let create = |name| {
            std::env::var_os(name)
                .map(|path| OpenOptions::new().write(true).create_new(true).open(path))
                .transpose()
        };
        let counts = create("DIFF_DIRS_ROUTE_COUNTS")?;
        let trace = create("DIFF_DIRS_ROUTE_TRACE")?.map(BufWriter::new);
        if trace.is_some() && (uncached || counts.is_none()) {
            return Err(io::Error::other("route trace requires whole policy and a counts file"));
        }
        if (uncached || counts.is_some())
            && RUN
                .set(Run {
                    uncached,
                    counting: counts.is_some(),
                    tracing: trace.is_some(),
                    next_epoch: AtomicU64::new(1),
                    output: Mutex::new(Output {
                        counts,
                        trace,
                        owner: None,
                        serial: true,
                        error: None,
                        totals: BTreeMap::new(),
                    }),
                })
                .is_err()
        {
            return Err(io::Error::other("route capture already started"));
        }
        Ok(Self)
    }

    pub fn finish(self) -> io::Result<()> {
        let Some(run) = RUN.get() else { return Ok(()) };
        let mut output = run.output.lock().expect("route recorder poisoned");
        if let Some(error) = output.error.take() {
            return Err(error);
        }
        let mut trace = output.trace.take();
        if let Some(trace) = trace.as_mut() {
            writeln!(trace, "Z\t{}", if output.serial { "serial" } else { "multi-thread" })?;
            trace.flush()?;
        }
        if let Some(mut counts) = output.counts.take() {
            writeln!(counts, "role\tepochs\trequests\tprefixes\treads\tpeak_epoch")?;
            for (role, t) in &output.totals {
                writeln!(counts, "{role}\t{}\t{}\t{}\t{}\t{}", t.epochs, t.requests, t.prefixes, t.reads, t.peak)?;
            }
        }
        Ok(())
    }
}

fn event(run: &Run, write: impl FnOnce(&mut BufWriter<File>) -> io::Result<()>) {
    let mut output = run.output.lock().expect("route recorder poisoned");
    if output.error.is_some() {
        return;
    }
    if let Some(trace) = output.trace.as_mut()
        && let Err(error) = write(trace)
    {
        output.error = Some(error);
        return;
    }
    let thread = thread::current().id();
    if *output.owner.get_or_insert(thread) != thread {
        output.serial = false;
    }
}

fn path(w: &mut BufWriter<File>, path: &Path) -> io::Result<()> {
    const HEX: &[u8] = b"0123456789abcdef";
    for &byte in path.as_os_str().as_encoded_bytes() {
        w.write_all(&[HEX[(byte >> 4) as usize], HEX[(byte & 15) as usize]])?;
    }
    Ok(())
}

#[derive(Default)]
pub(crate) struct Probe {
    run: Option<&'static Run>,
    id: u64,
    pub(crate) role: &'static str,
    pub(crate) uncached: bool,
    counting: bool,
    tracing: bool,
    requests: AtomicU64,
    prefixes: AtomicU64,
    peak: AtomicU64,
}

impl Probe {
    pub(crate) fn new() -> Self {
        let Some(run) = RUN.get() else { return Self::default() };
        let id = if run.tracing { run.next_epoch.fetch_add(1, Relaxed) } else { 0 };
        if run.tracing {
            event(run, |w| writeln!(w, "E\t{id}"));
        }
        Self {
            run: Some(run),
            id,
            role: "other",
            uncached: run.uncached,
            counting: run.counting,
            tracing: run.tracing,
            ..Self::default()
        }
    }

    pub(crate) fn lookup(&self, route: &Path, caller: &Location<'_>, prefixes: u64) {
        if self.counting {
            self.requests.fetch_add(1, Relaxed);
            self.prefixes.fetch_add(prefixes, Relaxed);
        }
        self.event(|w, id| {
            write!(w, "Q\t{id}\t{}\t{}\t{prefixes}\t", caller.file(), caller.line())?;
            path(w, route)?;
            writeln!(w)
        });
    }

    pub(crate) fn retained(&self, count: usize) {
        if self.counting && count as u64 > self.peak.load(Relaxed) {
            self.peak.fetch_max(count as u64, Relaxed);
        }
    }

    pub(crate) fn path_event(&self, op: char, coordinate: &Path) {
        self.event(|w, id| {
            write!(w, "{op}\t{id}\t")?;
            path(w, coordinate)?;
            writeln!(w)
        });
    }

    fn event(&self, write: impl FnOnce(&mut BufWriter<File>, u64) -> io::Result<()>) {
        if self.tracing {
            event(self.run.expect("active trace"), |w| write(w, self.id));
        }
    }

    pub(crate) fn finish(&self, reads: u64) {
        self.event(|w, id| writeln!(w, "D\t{id}\t{}", self.role));
        if self.counting {
            let mut output = self.run.expect("active counters").output.lock().expect("route recorder poisoned");
            let totals = output.totals.entry(self.role).or_default();
            totals.epochs += 1;
            totals.requests += self.requests.load(Relaxed);
            totals.prefixes += self.prefixes.load(Relaxed);
            totals.reads += reads;
            totals.peak = totals.peak.max(self.peak.load(Relaxed));
        }
    }

    pub(crate) fn scope<'a>(&'a self, source: Option<&'a Path>, target: &'a Path) -> EffectScope<'a> {
        if self.tracing {
            for coordinate in source.into_iter().chain([target]) {
                self.path_event('+', coordinate);
            }
        }
        EffectScope { probe: self, source, target }
    }
}

/// Ends only after the caller's recursive body and finish/cleanup return.
pub struct EffectScope<'a> {
    probe: &'a Probe,
    source: Option<&'a Path>,
    target: &'a Path,
}

impl Drop for EffectScope<'_> {
    fn drop(&mut self) {
        if self.probe.tracing {
            for coordinate in self.source.into_iter().chain([self.target]) {
                self.probe.path_event('-', coordinate);
            }
        }
    }
}

/// A logical comparison enter/return; distinct from the lookup epoch.
pub fn comparison_scope(entering: bool, source: &Path, target: &Path, relative: &Path) {
    if let Some(run) = RUN.get().filter(|run| run.tracing) {
        // Join only on an enabled trace. The recorder never looks up either route.
        event(run, |w| {
            write!(w, "{}\t", if entering { 'B' } else { 'C' })?;
            path(w, &source.join(relative))?;
            w.write_all(b"\t")?;
            path(w, &target.join(relative))?;
            writeln!(w)
        });
    }
}
