//! Build-time source/flags binding for Criterion's companion provenance record.
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, fs, path::Path, process::Command};
fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn inputs(root: &Path, path: &Path, out: &mut BTreeMap<String, String>) {
    let m = fs::symlink_metadata(path).expect("benchmark build input metadata");
    if m.is_dir() {
        for e in fs::read_dir(path).expect("benchmark build input directory") {
            inputs(root, &e.expect("build input entry").path(), out);
        }
    } else {
        let bytes = if m.is_symlink() {
            fs::read_link(path)
                .unwrap()
                .as_os_str()
                .as_encoded_bytes()
                .to_vec()
        } else {
            fs::read(path).unwrap()
        };
        out.insert(
            path.strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .into_owned(),
            hash(&bytes),
        );
    }
}
fn main() {
    let manifest = std::env::var_os("CARGO_MANIFEST_DIR").unwrap();
    let root = Path::new(&manifest).join("../..").canonicalize().unwrap();
    let mut sources = BTreeMap::new();
    for owner in [
        "Cargo.toml",
        "Cargo.lock",
        "tree/observe",
        "tree/inspect",
        "tree/compare",
        "measure/phases",
        "perf/comparison",
        "perf/fixture",
        "perf/runner",
        ".cargo",
        "rust-toolchain",
        "rust-toolchain.toml",
    ] {
        let path = root.join(owner);
        println!("cargo:rerun-if-changed={}", path.display());
        if path.exists() {
            inputs(&root, &path, &mut sources);
        }
    }
    let flags = [
        "RUSTFLAGS",
        "CARGO_ENCODED_RUSTFLAGS",
        "RUSTC",
        "RUSTC_WRAPPER",
        "RUSTC_WORKSPACE_WRAPPER",
        "CARGO_BUILD_TARGET",
        "CARGO_PROFILE_RELEASE_OPT_LEVEL",
        "CARGO_PROFILE_RELEASE_LTO",
        "CARGO_PROFILE_RELEASE_CODEGEN_UNITS",
        "CARGO_PROFILE_RELEASE_DEBUG",
        "CARGO_PROFILE_RELEASE_PANIC",
        "CARGO_PROFILE_PROFILING_DEBUG",
        "CARGO_PROFILE_PROFILING_STRIP",
        "CXX",
        "CXXFLAGS",
    ]
    .into_iter()
    .map(|name| {
        println!("cargo:rerun-if-env-changed={name}");
        (name, std::env::var(name).ok())
    })
    .collect::<BTreeMap<_, _>>();
    let compiler = Command::new(std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
        .args(["--version", "--verbose"])
        .output()
        .expect("compiler identity");
    assert!(
        compiler.status.success(),
        "compiler identity command failed"
    );
    let source_identity = hash(&serde_json::to_vec(&sources).unwrap());
    let identity = serde_json::json!({"schema":"diff-dirs.comparison-compiled-inputs/v1","sources_sha256":source_identity,"sources":sources,
        "compiler":String::from_utf8(compiler.stdout).unwrap(),"profile":std::env::var("PROFILE").unwrap(),"target":std::env::var("TARGET").unwrap(),"flags":flags,
        "phase_diagnostics":std::env::var_os("CARGO_FEATURE_PHASE_DIAGNOSTICS").is_some(),"phase_histograms":std::env::var_os("CARGO_FEATURE_PHASE_HISTOGRAMS").is_some(),
        "tracy":std::env::var_os("CARGO_FEATURE_TRACY").is_some()});
    fs::write(
        Path::new(&std::env::var_os("OUT_DIR").unwrap()).join("identity.json"),
        serde_json::to_vec(&identity).unwrap(),
    )
    .unwrap();
}
