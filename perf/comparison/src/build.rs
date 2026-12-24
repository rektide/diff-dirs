//! Full committed repository archives, built normally with the archived lock.
//! No generated workspace/manifests or historical-source compatibility layer.
use crate::{Result, config::Measurement};
use diff_dirs_perf_fixture::{canonical, sha256, write_record};
use diff_dirs_perf_runner::{
    artifacts::{self, Control},
    fixture::fresh_path,
    host_lock, process,
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap, fs, os::unix::fs::PermissionsExt, path::Path, process::Command,
    time::Duration,
};

fn command(command: &mut Command, stem: &Path) -> Result<String> {
    let result = process::run(command, stem, Duration::from_secs(3600))?;
    if result.code != Some(0) || result.timed_out {
        return Err(format!("command failed; retained {}.stderr", stem.display()).into());
    }
    Ok(fs::read_to_string(stem.with_extension("stdout"))?)
}
fn inputs(root: &Path) -> Result<BTreeMap<String, String>> {
    fn walk(root: &Path, at: &Path, out: &mut BTreeMap<String, String>) -> Result<()> {
        let mut entries = fs::read_dir(at)?.collect::<std::io::Result<Vec<_>>>()?;
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            let path = e.path();
            let meta = fs::symlink_metadata(&path)?;
            if meta.is_dir() {
                walk(root, &path, out)?;
            } else {
                let bytes = if meta.is_symlink() {
                    fs::read_link(&path)?
                        .as_os_str()
                        .as_encoded_bytes()
                        .to_vec()
                } else {
                    fs::read(&path)?
                };
                let mode = meta.permissions().mode();
                out.insert(
                    path.strip_prefix(root)?.to_string_lossy().into_owned(),
                    sha256(&canonical(&(mode, sha256(&bytes)))?),
                );
            }
        }
        Ok(())
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out)?;
    Ok(out)
}
pub fn build(
    repository: &Path,
    revision: &str,
    output: &Path,
    measurement: Measurement,
) -> Result<()> {
    crate::require_no_profile_instrumentation()?;
    let _lock = host_lock()?;
    if ![40, 64].contains(&revision.len()) || !revision.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("build requires a full immutable git commit ID".into());
    }
    let output = fresh_path(output)?;
    fs::create_dir(&output)?;
    let result = (|| -> Result<()> {
        let repository = fs::canonicalize(repository)?;
        let actual = command(
            Command::new("git").arg("-C").arg(&repository).args([
                "rev-parse",
                "--verify",
                &format!("{revision}^{{commit}}"),
            ]),
            &output.join("revision"),
        )?;
        if actual.trim() != revision {
            return Err("archive revision mismatch".into());
        }
        command(
            Command::new("git")
                .arg("-C")
                .arg(&repository)
                .args(["archive", "--format=tar", "--output"])
                .arg(output.join("source.tar"))
                .arg(revision),
            &output.join("archive"),
        )?;
        let source = output.join("source");
        fs::create_dir(&source)?;
        command(
            Command::new("tar")
                .arg("-xf")
                .arg(output.join("source.tar"))
                .arg("-C")
                .arg(&source),
            &output.join("extract"),
        )?;
        if !source.join("perf/comparison/Cargo.toml").is_file() {
            return Err(
                "revision predates this comparison instrument; historical layouts are unsupported"
                    .into(),
            );
        }
        let before = inputs(&source)?;
        let lock_sha = artifacts::sha256(&source.join("Cargo.lock"))?;
        let compiler = command(
            Command::new(std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
                .args(["--version", "--verbose"])
                .current_dir(&source),
            &output.join("compiler"),
        )?;
        let cargo_version = command(
            Command::new("cargo")
                .args(["--version", "--verbose"])
                .current_dir(&source),
            &output.join("cargo-version"),
        )?;
        let features = if measurement == Measurement::Diagnostic {
            vec!["phase-diagnostics"]
        } else {
            vec![]
        };
        let mut cargo = Command::new("cargo");
        cargo
            .current_dir(&source)
            .args([
                "build",
                "--locked",
                "--release",
                "--no-default-features",
                "-p",
                "diff-dirs-perf-comparison",
                "--bin",
                "diff-dirs-perf-comparison",
                "--target-dir",
            ])
            .arg(output.join("target"));
        if !features.is_empty() {
            cargo.args(["--features", &features.join(",")]);
        }
        let argv = format!("{cargo:?}");
        command(&mut cargo, &output.join("cargo-build"))?;
        let mut tree = Command::new("cargo");
        tree.current_dir(&source).args([
            "tree",
            "--locked",
            "--no-default-features",
            "-p",
            "diff-dirs-perf-comparison",
            "-e",
            "normal",
            "--prefix",
            "none",
            "--format",
            "{p}\t{f}",
        ]);
        if !features.is_empty() {
            tree.args(["--features", &features.join(",")]);
        }
        let resolved = command(&mut tree, &output.join("resolved-features"))?;
        let has = |package: &str, feature: &str| {
            resolved.lines().any(|line| {
                line.split_once('\t').is_some_and(|(name, list)| {
                    name.split_ascii_whitespace().next() == Some(package)
                        && list
                            .trim_end_matches(" (*)")
                            .split(',')
                            .any(|f| f == feature)
                })
            })
        };
        let tracy = has("diff-dirs-perf-comparison", "tracy");
        let profile_zones = json!({
            "inspect": has("diff-dirs-tree-inspect", "profile-zones"),
            "compare": has("diff-dirs-tree-compare", "profile-zones"),
        });
        require_native_provenance(&json!({"tracy": tracy, "profile_zones": profile_zones}))?;
        let mut metadata = Command::new("cargo");
        metadata.current_dir(&source).args([
            "metadata",
            "--format-version",
            "1",
            "--locked",
            "--no-default-features",
        ]);
        if !features.is_empty() {
            metadata.args(["--features", &features.join(",")]);
        }
        let metadata_argv = format!("{metadata:?}");
        command(&mut metadata, &output.join("dependency-graph"))?;
        if inputs(&source)? != before || artifacts::sha256(&source.join("Cargo.lock"))? != lock_sha
        {
            return Err("archived source/lock changed during locked build".into());
        }
        let binary = output.join("comparison");
        fs::copy(
            output.join("target/release/diff-dirs-perf-comparison"),
            &binary,
        )?;
        fs::set_permissions(&binary, fs::Permissions::from_mode(0o555))?;
        let flags = [
            "RUSTFLAGS",
            "CARGO_ENCODED_RUSTFLAGS",
            "CARGO_BUILD_TARGET",
            "RUSTC",
            "RUSTC_WRAPPER",
            "RUSTC_WORKSPACE_WRAPPER",
            "CARGO_PROFILE_RELEASE_OPT_LEVEL",
            "CARGO_PROFILE_RELEASE_LTO",
            "CARGO_PROFILE_RELEASE_CODEGEN_UNITS",
            "CARGO_PROFILE_RELEASE_DEBUG",
            "CARGO_PROFILE_RELEASE_PANIC",
        ]
        .into_iter()
        .map(|key| {
            (
                key,
                std::env::var_os(key).map(|v| v.to_string_lossy().into_owned()),
            )
        })
        .collect::<BTreeMap<_, _>>();
        let instrument = before
            .iter()
            .filter(|(k, _)| {
                k.starts_with("perf/comparison/")
                    || k.starts_with("perf/fixture/")
                    || k.starts_with("perf/runner/")
            })
            .collect::<BTreeMap<_, _>>();
        let provenance = json!({"schema":"diff-dirs.comparison-build/v1","source_revision":revision,"repository":repository,
            "archive_sha256":artifacts::sha256(&output.join("source.tar"))?,"source_inputs":before,"source_input_scheme":"SHA-256 canonical(mode,SHA-256 bytes or symlink target); archive-relative names",
            "instrument_inputs_sha256":sha256(&canonical(&instrument)?),"compiler":compiler,"cargo":cargo_version,"profile":"release","measurement":measurement,"features":features,
            "tracy":tracy,"profile_zones":profile_zones,"resolved_features_sha256":artifacts::sha256(&output.join("resolved-features.stdout"))?,
            "build_argv":argv,"metadata_argv":metadata_argv,"dependency_graph_sha256":artifacts::sha256(&output.join("dependency-graph.stdout"))?,
            "lock_sha256":lock_sha,"binary_sha256":artifacts::sha256(&binary)?,"flags":flags,"locked":true});
        let provenance_path = output.join("provenance.json");
        write_record(&provenance_path, &provenance)?;
        let control = Control {
            label: "artifact".into(),
            binary: binary.clone(),
            sha256: artifacts::sha256(&binary)?,
            mode: "comparison".into(),
            provenance_path: provenance_path.clone(),
            provenance,
            provenance_sha256: artifacts::sha256(&provenance_path)?,
        };
        write_record(&output.join("control.json"), &control)?;
        Ok(())
    })();
    if let Err(e) = &result {
        write_record(
            &output.join("failure.json"),
            &json!({"error":e.to_string(),"cleanup":"none"}),
        )?;
    }
    result
}
pub fn read(root: &Path) -> Result<Control> {
    if root.join("failure.json").try_exists()? {
        return Err("failed build cannot supply controls".into());
    }
    let c: Control = serde_json::from_slice(&fs::read(root.join("control.json"))?)?;
    artifacts::verify(&c)?;
    if c.provenance["schema"] != "diff-dirs.comparison-build/v1"
        || c.provenance["locked"] != true
        || c.provenance["binary_sha256"] != c.sha256
        || artifacts::sha256(&c.provenance_path)? != c.provenance_sha256
        || serde_json::from_slice::<Value>(&fs::read(&c.provenance_path)?)? != c.provenance
    {
        return Err("comparison build provenance mismatch".into());
    }
    require_native_provenance(&c.provenance)?;
    Ok(c)
}

pub(crate) fn require_native_provenance(value: &Value) -> Result<()> {
    // Existing archived controls predate these keys. New controls declare both
    // owner bits, which may be enabled without the instrument's feature.
    if value.get("tracy").is_some_and(|v| v != false)
        || value
            .get("profile_zones")
            .is_some_and(|v| v != &json!({"inspect":false,"compare":false}))
    {
        return Err("instrumented build provenance cannot supply native controls".into());
    }
    Ok(())
}
