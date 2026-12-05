//! The same tiny geometry is used by every consumer.

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use crate::Result;

pub struct Fixture {
    _owner: tempfile::TempDir,
    pub source: PathBuf,
    pub targets: [PathBuf; 2],
}

impl Fixture {
    pub fn new(scratch: &Path) -> Result<Self> {
        let owner = tempfile::tempdir_in(scratch.canonicalize()?)?;
        let source = owner.path().join("source");
        let a = owner.path().join("A");
        let b = owner.path().join("B");
        fs::create_dir_all(source.join("new/empty"))?;
        fs::create_dir_all(a.join("retired"))?;
        fs::create_dir_all(b.join("new/a"))?;
        fs::create_dir(b.join("new/empty"))?;

        for root in [&source, &a, &b] {
            let equal = root.join("equal");
            fs::write(&equal, b"same")?;
            File::options()
                .write(true)
                .open(equal)?
                .set_modified(UNIX_EPOCH + Duration::from_secs(1_600_000_000))?;
        }
        fs::write(source.join("changed"), b"donor bytes")?;
        fs::write(source.join("new/a"), b"child")?;
        fs::write(a.join("changed"), b"A")?;
        fs::write(a.join("retired/old"), b"retired")?;
        fs::write(b.join("changed"), b"B")?;
        fs::write(b.join("new/a/old"), b"replaced")?;
        Ok(Self {
            _owner: owner,
            source,
            targets: [a, b],
        })
    }
}

pub fn scratch() -> Result<PathBuf> {
    let path = std::env::var_os("ASSESSMENT_SCRATCH")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache/opencode/tmp")))
        .ok_or("set ASSESSMENT_SCRATCH to a writable directory")?;
    fs::create_dir_all(&path)?;
    Ok(path)
}
