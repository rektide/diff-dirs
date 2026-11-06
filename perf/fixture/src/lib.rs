//! Deterministic logical recipes and explicitly non-deterministic physical realizations.
pub mod layout;
pub mod materialize;
pub mod mutation;
pub mod oracle;
pub mod payload;
pub mod plan;
pub mod rng;
pub mod spec;

pub use diff_dirs_perf_runner::Result;
pub use materialize::{Ready, materialize, verify};
pub use plan::{Plan, generate};
pub use spec::{FixtureSpec, Preset};

use serde::Serialize;
use sha2::{Digest, Sha256};
use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;

pub fn sha256(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

pub fn canonical<T: Serialize>(value: &T) -> Result<Vec<u8>> {
    let mut bytes = serde_json::to_vec(value)?;
    bytes.push(b'\n');
    Ok(bytes)
}

pub fn write_new(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    Ok(())
}

pub fn write_record(path: &Path, value: &impl Serialize) -> Result<()> {
    write_new(path, &canonical(value)?)
}
