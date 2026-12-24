//! Predicate-aware, read-only comparison observations and native campaigns.
pub mod build;
pub mod campaign;
pub mod cases;
pub mod config;
pub mod diagnostics;
pub mod inspect;
pub mod oracle;
pub mod profile;
pub mod recipes;
pub mod report;
pub mod sample;
pub use diff_dirs_perf_runner::Result;
/// Exact compile-time owned/core source hashes, compiler, features and relevant flags.
pub const BUILD_IDENTITY: &str = include_str!(concat!(env!("OUT_DIR"), "/identity.json"));

/// Final provenance joins build-script inputs to the features of the linked
/// owners. Cargo does not expose dependency feature unification to build.rs.
pub fn compiled_inputs() -> Result<serde_json::Value> {
    let mut value: serde_json::Value = serde_json::from_str(BUILD_IDENTITY)?;
    value["profile_zones"] = serde_json::json!({
        "inspect": diff_dirs_tree_inspect::PROFILE_ZONES,
        "compare": diff_dirs_tree_compare::PROFILE_ZONES,
    });
    Ok(value)
}

/// Refuse native observations even when no collector/subscriber is present.
pub fn require_no_profile_instrumentation() -> Result<()> {
    if cfg!(feature = "tracy")
        || diff_dirs_tree_inspect::PROFILE_ZONES
        || diff_dirs_tree_compare::PROFILE_ZONES
    {
        return Err("timing and native campaigns require an artifact without tracy or linked profile-zones; use profile for replay".into());
    }
    Ok(())
}
