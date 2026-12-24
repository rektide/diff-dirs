//! Small, owned loop-Btrfs fixtures for correctness tests, not benchmarking.

use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

/// Mount-wide compression policy. Individual extents still need observation.
#[derive(Clone, Copy, Debug)]
pub enum Compression {
    None,
    Zstd3,
}

/// Capability absence is not a successful filesystem test.
pub enum Availability<T> {
    Ready(T),
    Skipped(String),
}

/// Builder seam for future privilege strategies; today commands run directly.
pub struct LoopBtrfsBuilder {
    label: String,
    compression: Compression,
    options: Vec<String>,
}

impl LoopBtrfsBuilder {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            compression: Compression::None,
            options: Vec::new(),
        }
    }

    pub fn compression(mut self, compression: Compression) -> Self {
        self.compression = compression;
        self
    }

    /// Additional mount options, passed as one argument, never shell-evaluated.
    /// Compression selection is appended last. Invalid options skip mount setup.
    pub fn mount_option(mut self, option: impl Into<String>) -> Self {
        self.options.push(option.into());
        self
    }

    pub fn create(self) -> io::Result<Availability<LoopBtrfs>> {
        if let Some(reason) = unavailable()? {
            return Ok(Availability::Skipped(reason));
        }
        if self.label.is_empty()
            || !self
                .label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "label must contain only ASCII letters, digits or hyphens",
            ));
        }
        let scratch = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/loop-rig");
        fs::create_dir_all(&scratch)?;
        let directory = tempfile::Builder::new()
            .prefix(&format!("{}-", self.label))
            .tempdir_in(scratch)?;
        let mut options = self.options;
        options.push(match self.compression {
            Compression::None => "compress=no".into(),
            Compression::Zstd3 => "compress=zstd:3".into(),
        });
        let mut child = Command::new("sh")
            .arg("-c")
            .arg(include_str!("guardian.sh"))
            .arg("loop-rig")
            .arg(directory.path())
            .arg(options.join(","))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()?;
        // Once spawned, only the guardian may remove the directory: it might be mounted.
        let directory = directory.keep();
        let mut ready = String::new();
        let read = BufReader::new(child.stdout.take().unwrap()).read_line(&mut ready);
        if read.is_ok() && ready.trim() == "READY" {
            return Ok(Availability::Ready(LoopBtrfs {
                root: directory.join("root"),
                child: Some(child),
            }));
        }
        drop(child.stdin.take());
        let status = child.wait()?;
        read?;
        if status.code() == Some(77) {
            Ok(Availability::Skipped(
                "loop device or Btrfs mount unavailable; see guardian diagnostic".into(),
            ))
        } else {
            Err(io::Error::other(format!(
                "loop-rig setup failed: {status}; scratch: {}",
                directory.display()
            )))
        }
    }
}

fn unavailable() -> io::Result<Option<String>> {
    if !cfg!(target_os = "linux") {
        return Ok(Some("loop Btrfs requires Linux".into()));
    }
    for tool in [
        "mkfs.btrfs",
        "losetup",
        "mount",
        "umount",
        "truncate",
        "sh",
        "cat",
        "rm",
        "mkdir",
    ] {
        let found = std::env::var_os("PATH").is_some_and(|paths| {
            std::env::split_paths(&paths).any(|path| path.join(tool).is_file())
        });
        if !found {
            return Ok(Some(format!(
                "missing {tool} (install btrfs-progs and util-linux)"
            )));
        }
    }
    let status = fs::read_to_string("/proc/self/status")?;
    let caps = status
        .lines()
        .find_map(|line| line.strip_prefix("CapEff:\t"))
        .and_then(|value| u64::from_str_radix(value.trim(), 16).ok())
        .ok_or_else(|| io::Error::other("cannot read effective Linux capabilities"))?;
    Ok(privilege_skip(caps))
}

fn privilege_skip(caps: u64) -> Option<String> {
    (caps & (1 << 21) == 0).then(|| "direct mode needs CAP_SYS_ADMIN; no sudo attempted".into())
}

/// Guardian owns the mount, device and image. Keep this alive until files close.
pub struct LoopBtrfs {
    root: PathBuf,
    child: Option<Child>,
}

impl LoopBtrfs {
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Explicit teardown reports failures; Drop can only emit diagnostics.
    pub fn close(mut self) -> io::Result<()> {
        self.cleanup()
    }

    fn cleanup(&mut self) -> io::Result<()> {
        if let Some(mut child) = self.child.take() {
            drop(child.stdin.take());
            let status = child.wait()?;
            if !status.success() {
                return Err(io::Error::other(format!(
                    "loop-rig cleanup failed: {status}; preserved {}",
                    self.root.display()
                )));
            }
        }
        Ok(())
    }
}

impl Drop for LoopBtrfs {
    fn drop(&mut self) {
        if let Err(error) = self.cleanup() {
            eprintln!("{error}");
        }
    }
}

/// 24 regular files (~3 MiB), empty and sparse shapes. No sharing claims.
/// Compressible and pseudorandom payloads permit later encoded-extent tests.
pub fn tiny_fixture(root: &Path) -> io::Result<Vec<PathBuf>> {
    fs::create_dir_all(root)?;
    let mut files = Vec::new();
    let mut state = 0x12345678_u32;
    for index in 0..24 {
        let path = root.join(format!("file-{index:02}"));
        let mut bytes = vec![b'a' + index; 128 * 1024 + usize::from(index)];
        if index % 2 != 0 {
            for byte in &mut bytes {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                *byte = state as u8;
            }
        }
        let mut file = File::create(&path)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        files.push(path);
    }
    for (name, length) in [("empty", 0), ("all-hole", 256 * 1024)] {
        let path = root.join(name);
        let file = File::create(&path)?;
        file.set_len(length)?;
        file.sync_all()?;
        files.push(path);
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    #[test]
    fn unprivileged_capability_is_a_clean_skip() {
        let reason = super::privilege_skip(0).unwrap();
        assert!(reason.contains("CAP_SYS_ADMIN"));
        assert!(super::privilege_skip(1 << 21).is_none());
    }

    #[test]
    fn tiny_fixture_has_bounded_payload_and_sparse_shapes() {
        let directory = tempfile::tempdir().unwrap();
        let files = super::tiny_fixture(directory.path()).unwrap();
        assert_eq!(files.len(), 26);
        let length: u64 = files
            .iter()
            .map(|path| std::fs::metadata(path).unwrap().len())
            .sum();
        assert!(length > 3 * 1024 * 1024 && length < 4 * 1024 * 1024);
        assert_eq!(
            std::fs::metadata(directory.path().join("empty"))
                .unwrap()
                .len(),
            0
        );
        assert!(
            std::fs::read(directory.path().join("all-hole"))
                .unwrap()
                .iter()
                .all(|byte| *byte == 0)
        );
    }
}
