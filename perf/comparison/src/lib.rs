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
