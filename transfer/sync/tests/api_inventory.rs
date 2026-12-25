//! Reproducible public 1.0 API export inventory & diff check across all six library crates.
//!
//! Invokes `rustdoc --output-format json` (via nightly toolchain) across the six library crates
//! for default features, supported feature sets (`file-comparison`, `parallel`,
//! `phase-diagnostics`, `phase-histograms`, and `parallel+phase-diagnostics`), and separately
//! tracked `experimental-continuation`.
//!
//! Enforces five release invariants:
//! 1. Local transitive reachability: zero public field, variant, trait, or method signatures
//!    reference a private or `#[doc(hidden)]` type from the same crate.
//! 2. Cross-crate workspace reachability: zero downstream public signatures or re-exports
//!    reference a `#[doc(hidden)]` or unexported item from another `diff-dirs-*` crate.
//! 3. Feature-unification field stability: enabling any feature flag never adds, removes, or
//!    alters public fields on any existing struct.
//! 4. Default-build boundary: no engine-internal staging/scope/fault/donor-cache or
//!    experimental-continuation symbols appear on default or supported-feature surfaces.
//! 5. Checked-in export diff check: the normalized surface matches `doc/api/v1-surface.txt`
//!    byte-for-byte. Run with `UPDATE_API_INVENTORY=1` to intentionally update the snapshot.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

struct CrateSpec {
    package: &'static str,
    crate_ident: &'static str,
    feature_sets: &'static [FeatureSet],
}

#[derive(Clone, Copy)]
struct FeatureSet {
    label: &'static str,
    features: &'static str,
    experimental: bool,
}

const DEFAULT_FS: FeatureSet = FeatureSet {
    label: "default",
    features: "",
    experimental: false,
};

const FILE_CMP_FS: FeatureSet = FeatureSet {
    label: "+file-comparison",
    features: "file-comparison",
    experimental: false,
};

const PARALLEL_FS: FeatureSet = FeatureSet {
    label: "+parallel",
    features: "parallel",
    experimental: false,
};

const PHASE_DIAG_FS: FeatureSet = FeatureSet {
    label: "+phase-diagnostics",
    features: "phase-diagnostics",
    experimental: false,
};

const PHASE_HIST_FS: FeatureSet = FeatureSet {
    label: "+phase-histograms",
    features: "phase-histograms",
    experimental: false,
};

const PARALLEL_PHASE_DIAG_FS: FeatureSet = FeatureSet {
    label: "+parallel+phase-diagnostics",
    features: "parallel,phase-diagnostics",
    experimental: false,
};

const EXP_CONT_FS: FeatureSet = FeatureSet {
    label: "+experimental-continuation",
    features: "experimental-continuation",
    experimental: true,
};

const CRATES: &[CrateSpec] = &[
    CrateSpec {
        package: "diff-dirs-measure-phases",
        crate_ident: "diff_dirs_measure_phases",
        feature_sets: &[DEFAULT_FS, PHASE_HIST_FS],
    },
    CrateSpec {
        package: "diff-dirs-tree-observe",
        crate_ident: "diff_dirs_tree_observe",
        feature_sets: &[DEFAULT_FS, FILE_CMP_FS, PHASE_DIAG_FS, PHASE_HIST_FS],
    },
    CrateSpec {
        package: "diff-dirs-tree-inspect",
        crate_ident: "diff_dirs_tree_inspect",
        feature_sets: &[
            DEFAULT_FS,
            FILE_CMP_FS,
            PARALLEL_FS,
            PHASE_DIAG_FS,
            PHASE_HIST_FS,
        ],
    },
    CrateSpec {
        package: "diff-dirs-tree-compare",
        crate_ident: "diff_dirs_tree_compare",
        feature_sets: &[
            DEFAULT_FS,
            FILE_CMP_FS,
            PARALLEL_FS,
            PHASE_DIAG_FS,
            PHASE_HIST_FS,
            EXP_CONT_FS,
        ],
    },
    CrateSpec {
        package: "diff-dirs-tree-api",
        crate_ident: "diff_dirs_tree_api",
        feature_sets: &[
            DEFAULT_FS,
            FILE_CMP_FS,
            PARALLEL_FS,
            PHASE_DIAG_FS,
            PHASE_HIST_FS,
        ],
    },
    CrateSpec {
        package: "diff-dirs-transfer-sync",
        crate_ident: "diff_dirs_transfer_sync",
        feature_sets: &[
            DEFAULT_FS,
            FILE_CMP_FS,
            PARALLEL_FS,
            PHASE_DIAG_FS,
            PHASE_HIST_FS,
            PARALLEL_PHASE_DIAG_FS,
            EXP_CONT_FS,
        ],
    },
];

/// Compiler auto-traits and structural derive traits excluded from explicit trait-impl listings
/// to keep the inventory focused on authored API contracts. Blanket impls (such as std's blanket
/// `Any`, `Borrow`, `Into`, `TryFrom`, `TryInto`, `ToOwned`, `ToString`) are already skipped via
/// `blanket_impl`, so authored `TryFrom`/`From`/`Into` impls remain tracked.
const IGNORED_TRAITS: &[&str] = &[
    "Freeze",
    "RefUnwindSafe",
    "Send",
    "StructuralPartialEq",
    "Sync",
    "Unpin",
    "UnwindSafe",
];

const FORBIDDEN_DEFAULT_TOKENS: &[&str] = &[
    "StreamFaults",
    "StreamScope",
    "LazyAncestor",
    "LaneFrame",
    "ScopeKind",
    "ChildOpenIntent",
    "ExpandStageState",
    "PrivateStageLayout",
    "PrivateStageState",
    "DesiredXattrs",
    "DonorSharingCache",
    "DonorSharingCacheStats",
    "probe_pair_sharing_verify_repaired",
    "take_donor_sharing",
    "restore_donor_sharing",
    "donor_sharing_stats",
    "sharing_donor_cache_stats",
    "SnapshotFrame",
    "SnapshotLane",
    "SnapshotPendingChild",
    "snapshot_frames",
    "resume_from_snapshot",
    "QuiescentSync",
    "PartsV7",
    "__test_support",
    "PROFILE_ZONES",
];

#[derive(Default)]
struct CrateSurface {
    /// Sorted public API lines (declarations, fields, variants, methods, trait impls, re-exports).
    lines: BTreeSet<String>,
    /// Public fields per struct path (`struct_path -> Vec<(field_name, rendered_type)>`).
    struct_fields: BTreeMap<String, Vec<String>>,
    /// Every local item's public exported path(s) (by item short name & full path).
    exported_public_paths: BTreeSet<String>,
    /// Definition-site paths (from `paths[id]`) for every locally exported item, so downstream
    /// crates can cross-check `paths[external_id]` against the owning crate's public exports.
    exported_def_paths: BTreeSet<String>,
    /// Transitive external/workspace types referenced in public signatures (`crate::...`).
    transitive_workspace_types: BTreeSet<String>,
    /// Transitive non-std third-party crate types referenced in public signatures.
    transitive_third_party_types: BTreeSet<String>,
    /// Direct cross-crate re-exports (`paths[target_id]`) into this crate.
    reexported_workspace_paths: BTreeSet<String>,
}

enum NightlyCargo {
    RustupPlusNightly,
    AmbientNightly,
}

fn detect_nightly_cargo() -> Option<NightlyCargo> {
    let probe = Command::new("cargo")
        .arg("+nightly")
        .arg("--version")
        .env_remove("RUSTC")
        .env_remove("RUSTDOC")
        .env_remove("RUSTUP_TOOLCHAIN")
        .env_remove("CARGO")
        .output();
    if let Ok(out) = probe
        && out.status.success()
    {
        return Some(NightlyCargo::RustupPlusNightly);
    }
    let rustc_out = Command::new("rustc").arg("--version").output().ok()?;
    let ver = String::from_utf8_lossy(&rustc_out.stdout);
    if ver.contains("nightly") {
        Some(NightlyCargo::AmbientNightly)
    } else {
        None
    }
}

fn generate_rustdoc_json(
    mode: &NightlyCargo,
    workspace_root: &Path,
    target_dir: &Path,
    package: &str,
    crate_ident: &str,
    features: &str,
) -> Value {
    let mut cmd = Command::new("cargo");
    match mode {
        NightlyCargo::RustupPlusNightly => {
            cmd.arg("+nightly")
                .env_remove("RUSTC")
                .env_remove("RUSTDOC")
                .env_remove("RUSTUP_TOOLCHAIN")
                .env_remove("CARGO");
        }
        NightlyCargo::AmbientNightly => {}
    }
    cmd.env_remove("RUSTDOCFLAGS")
        .current_dir(workspace_root)
        .arg("rustdoc")
        .arg("--offline")
        .arg("--locked")
        .arg("--lib")
        .arg("--target-dir")
        .arg(target_dir)
        .arg("-p")
        .arg(package)
        .arg("--no-default-features");
    if !features.is_empty() {
        cmd.arg("--features").arg(features);
    }
    cmd.arg("--")
        .arg("-Z")
        .arg("unstable-options")
        .arg("--output-format")
        .arg("json");

    let output = cmd.output().expect("spawn cargo rustdoc");
    assert!(
        output.status.success(),
        "cargo rustdoc JSON failed for {package} (features={features:?}):\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let json_path = target_dir.join("doc").join(format!("{crate_ident}.json"));
    let raw = fs::read_to_string(&json_path)
        .unwrap_or_else(|e| panic!("read rustdoc JSON {}: {e}", json_path.display()));
    serde_json::from_str(&raw).expect("parse rustdoc JSON")
}

struct Extractor<'a> {
    crate_ident: &'a str,
    index: &'a serde_json::Map<String, Value>,
    paths: &'a serde_json::Map<String, Value>,
    /// Map local item ID -> canonical shortest exported path.
    canonical_paths: BTreeMap<u64, String>,
    /// All exported local item IDs.
    exported_ids: BTreeSet<u64>,
    /// Referenced type IDs collected from every rendered public signature.
    referenced_ids: BTreeSet<u64>,
}

impl<'a> Extractor<'a> {
    fn new(crate_ident: &'a str, root_json: &'a Value) -> Self {
        let index = root_json["index"].as_object().expect("rustdoc index");
        let paths = root_json["paths"].as_object().expect("rustdoc paths");
        Self {
            crate_ident,
            index,
            paths,
            canonical_paths: BTreeMap::new(),
            exported_ids: BTreeSet::new(),
            referenced_ids: BTreeSet::new(),
        }
    }

    fn item(&self, id: u64) -> Option<&'a Value> {
        self.index.get(&id.to_string())
    }

    fn path_entry(&self, id: u64) -> Option<&'a Value> {
        self.paths.get(&id.to_string())
    }

    fn full_def_path(&self, id: u64) -> Option<String> {
        let entry = self.path_entry(id)?;
        let parts = entry["path"].as_array()?;
        Some(
            parts
                .iter()
                .filter_map(|p| p.as_str())
                .collect::<Vec<_>>()
                .join("::"),
        )
    }

    fn record_canonical_path(&mut self, id: u64, path: String) {
        self.exported_ids.insert(id);
        match self.canonical_paths.get(&id) {
            Some(existing)
                if (existing.matches("::").count(), existing.as_str())
                    <= (path.matches("::").count(), path.as_str()) => {}
            _ => {
                self.canonical_paths.insert(id, path);
            }
        }
    }

    fn collect_exports(
        &mut self,
        mod_id: u64,
        prefix: &str,
        visited_mods: &mut BTreeSet<u64>,
        entries: &mut Vec<(String, ExportKind)>,
    ) {
        let Some(mod_item) = self.item(mod_id) else {
            return;
        };
        let Some(items) = mod_item["inner"]["module"]["items"].as_array() else {
            return;
        };
        for cid_val in items {
            let Some(cid) = cid_val.as_u64() else {
                continue;
            };
            let Some(child) = self.item(cid) else {
                continue;
            };
            let Some(inner) = child["inner"].as_object() else {
                continue;
            };
            if let Some(u) = inner.get("use") {
                let is_glob = u["is_glob"].as_bool().unwrap_or(false);
                let target_id = u["id"].as_u64();
                let source = u["source"].as_str().unwrap_or("");
                let name = u["name"].as_str().unwrap_or("");
                if is_glob {
                    if let Some(tid) = target_id
                        && self.item(tid).is_some()
                    {
                        if visited_mods.insert(tid) {
                            self.collect_exports(tid, prefix, visited_mods, entries);
                        }
                    } else {
                        entries.push((format!("{prefix}::*"), ExportKind::ExternalGlob(source.to_owned())));
                    }
                } else if let Some(tid) = target_id {
                    let pub_path = format!("{prefix}::{name}");
                    if let Some(target_item) = self.item(tid) {
                        self.record_canonical_path(tid, pub_path.clone());
                        entries.push((pub_path.clone(), ExportKind::LocalItem(tid)));
                        if target_item["inner"].get("module").is_some() && visited_mods.insert(tid) {
                            self.collect_exports(tid, &pub_path, visited_mods, entries);
                        }
                    } else {
                        let target_path = self
                            .full_def_path(tid)
                            .unwrap_or_else(|| source.to_owned());
                        entries.push((pub_path, ExportKind::ExternalReexport(target_path)));
                    }
                }
            } else {
                let kind_key = inner.keys().next().map(String::as_str).unwrap_or("");
                if kind_key == "impl" {
                    continue;
                }
                let Some(name) = child["name"].as_str() else {
                    continue;
                };
                let pub_path = format!("{prefix}::{name}");
                self.record_canonical_path(cid, pub_path.clone());
                entries.push((pub_path.clone(), ExportKind::LocalItem(cid)));
                if kind_key == "module" && visited_mods.insert(cid) {
                    self.collect_exports(cid, &pub_path, visited_mods, entries);
                }
            }
        }
    }

    fn has_non_exhaustive(&self, item: &Value) -> bool {
        item["attrs"].as_array().is_some_and(|attrs| {
            attrs.iter().any(|a| {
                a.as_str()
                    .is_some_and(|s| s == "non_exhaustive" || s.contains("non_exhaustive"))
                    || a.to_string().contains("non_exhaustive")
            })
        })
    }

    fn resolve_path_name(&mut self, id: Option<u64>, fallback: &str) -> String {
        if let Some(id) = id {
            self.referenced_ids.insert(id);
            if let Some(canon) = self.canonical_paths.get(&id) {
                return canon.clone();
            }
            if let Some(def) = self.full_def_path(id) {
                return def;
            }
        }
        fallback.to_owned()
    }

    fn fmt_generic_args(&mut self, args: &Value) -> String {
        if args.is_null() {
            return String::new();
        }
        if let Some(ab) = args.get("angle_bracketed") {
            let mut parts = Vec::new();
            if let Some(arr) = ab["args"].as_array() {
                for a in arr {
                    if let Some(lt) = a.get("lifetime").and_then(Value::as_str) {
                        parts.push(lt.to_owned());
                    } else if let Some(ty) = a.get("type") {
                        parts.push(self.fmt_type(ty));
                    } else if let Some(c) = a.get("const") {
                        parts.push(
                            c["expr"]
                                .as_str()
                                .or_else(|| c["value"].as_str())
                                .unwrap_or("_")
                                .to_owned(),
                        );
                    } else if a.as_str() == Some("infer") {
                        parts.push("_".to_owned());
                    }
                }
            }
            if let Some(constraints) = ab["constraints"].as_array() {
                for c in constraints {
                    let name = c["name"].as_str().unwrap_or("?");
                    let binding = &c["binding"];
                    if let Some(ty) = binding.get("equality").and_then(|e| e.get("type")) {
                        parts.push(format!("{name} = {}", self.fmt_type(ty)));
                    } else if let Some(bounds) = binding.get("constraint").and_then(Value::as_array)
                    {
                        let bs = self.fmt_bounds(bounds);
                        parts.push(format!("{name}: {bs}"));
                    }
                }
            }
            if parts.is_empty() {
                String::new()
            } else {
                format!("<{}>", parts.join(", "))
            }
        } else if let Some(par) = args.get("parenthesized") {
            let inputs = par["inputs"]
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .map(|t| self.fmt_type(t))
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .unwrap_or_default();
            let output = if !par["output"].is_null() {
                format!(" -> {}", self.fmt_type(&par["output"]))
            } else {
                String::new()
            };
            format!("({inputs}){output}")
        } else {
            String::new()
        }
    }

    fn fmt_bounds(&mut self, bounds: &[Value]) -> String {
        let mut out = Vec::new();
        for b in bounds {
            if let Some(tb) = b.get("trait_bound") {
                let tr = &tb["trait"];
                let name = self.resolve_path_name(
                    tr["id"].as_u64(),
                    tr["path"].as_str().unwrap_or("?"),
                );
                let args = self.fmt_generic_args(&tr["args"]);
                let modifier = match tb["modifier"].as_str() {
                    Some("maybe") => "?",
                    Some("maybe_const") => "~const ",
                    _ => "",
                };
                out.push(format!("{modifier}{name}{args}"));
            } else if let Some(lt) = b.get("outlives").and_then(Value::as_str) {
                out.push(lt.to_owned());
            } else if let Some(use_lt) = b.get("use").and_then(Value::as_array) {
                let items: Vec<&str> = use_lt.iter().filter_map(Value::as_str).collect();
                out.push(format!("use<{}>", items.join(", ")));
            }
        }
        out.join(" + ")
    }

    fn fmt_generics(&mut self, generics: &Value) -> (String, String) {
        let mut params = Vec::new();
        if let Some(arr) = generics["params"].as_array() {
            for p in arr {
                let name = p["name"].as_str().unwrap_or("?");
                let kind = &p["kind"];
                if let Some(tk) = kind.get("type") {
                    if tk["is_synthetic"].as_bool().unwrap_or(false) {
                        continue;
                    }
                    let mut s = name.to_owned();
                    if let Some(bounds) = tk["bounds"].as_array() {
                        let b = self.fmt_bounds(bounds);
                        if !b.is_empty() {
                            s.push_str(": ");
                            s.push_str(&b);
                        }
                    }
                    if !tk["default"].is_null() {
                        s.push_str(" = ");
                        s.push_str(&self.fmt_type(&tk["default"]));
                    }
                    params.push(s);
                } else if let Some(lk) = kind.get("lifetime") {
                    let mut s = name.to_owned();
                    if let Some(outlives) = lk["outlives"].as_array()
                        && !outlives.is_empty()
                    {
                        let ls: Vec<&str> = outlives.iter().filter_map(Value::as_str).collect();
                        s.push_str(": ");
                        s.push_str(&ls.join(" + "));
                    }
                    params.push(s);
                } else if let Some(ck) = kind.get("const") {
                    let ty = self.fmt_type(&ck["type"]);
                    params.push(format!("const {name}: {ty}"));
                }
            }
        }
        let gen_str = if params.is_empty() {
            String::new()
        } else {
            format!("<{}>", params.join(", "))
        };

        let mut preds = Vec::new();
        if let Some(arr) = generics["where_predicates"].as_array() {
            for wp in arr {
                if let Some(bp) = wp.get("bound_predicate") {
                    let ty = self.fmt_type(&bp["type"]);
                    let b = bp["bounds"]
                        .as_array()
                        .map(|a| self.fmt_bounds(a))
                        .unwrap_or_default();
                    preds.push(format!("{ty}: {b}"));
                } else if let Some(rp) = wp.get("region_predicate") {
                    let lt = rp["lifetime"].as_str().unwrap_or("'_");
                    let b = rp["bounds"]
                        .as_array()
                        .map(|a| self.fmt_bounds(a))
                        .unwrap_or_default();
                    preds.push(format!("{lt}: {b}"));
                } else if let Some(ep) = wp.get("eq_predicate") {
                    let lhs = self.fmt_type(&ep["lhs"]);
                    let rhs = if let Some(t) = ep["rhs"].get("type") {
                        self.fmt_type(t)
                    } else {
                        "_".to_owned()
                    };
                    preds.push(format!("{lhs} = {rhs}"));
                }
            }
        }
        let where_str = if preds.is_empty() {
            String::new()
        } else {
            format!(" where {}", preds.join(", "))
        };
        (gen_str, where_str)
    }

    fn fmt_type(&mut self, ty: &Value) -> String {
        if let Some(p) = ty.get("primitive").and_then(Value::as_str) {
            return p.to_owned();
        }
        if let Some(g) = ty.get("generic").and_then(Value::as_str) {
            return g.to_owned();
        }
        if let Some(rp) = ty.get("resolved_path") {
            let name = self.resolve_path_name(
                rp["id"].as_u64(),
                rp["path"].as_str().unwrap_or("?"),
            );
            let args = self.fmt_generic_args(&rp["args"]);
            return format!("{name}{args}");
        }
        if let Some(br) = ty.get("borrowed_ref") {
            let lt = br["lifetime"]
                .as_str()
                .map(|l| format!("{l} "))
                .unwrap_or_default();
            let mut_s = if br["is_mutable"].as_bool().unwrap_or(false) {
                "mut "
            } else {
                ""
            };
            return format!("&{lt}{mut_s}{}", self.fmt_type(&br["type"]));
        }
        if let Some(sl) = ty.get("slice") {
            return format!("[{}]", self.fmt_type(sl));
        }
        if let Some(arr) = ty.get("array") {
            let inner = self.fmt_type(&arr["type"]);
            let len = arr["len"].as_str().unwrap_or("_");
            return format!("[{inner}; {len}]");
        }
        if let Some(tup) = ty.get("tuple").and_then(Value::as_array) {
            let items: Vec<String> = tup.iter().map(|t| self.fmt_type(t)).collect();
            return format!("({})", items.join(", "));
        }
        if let Some(rp) = ty.get("raw_pointer") {
            let m = if rp["is_mutable"].as_bool().unwrap_or(false) {
                "mut"
            } else {
                "const"
            };
            return format!("*{m} {}", self.fmt_type(&rp["type"]));
        }
        if let Some(it) = ty.get("impl_trait").and_then(Value::as_array) {
            return format!("impl {}", self.fmt_bounds(it));
        }
        if let Some(dt) = ty.get("dyn_trait") {
            let mut parts = Vec::new();
            if let Some(traits) = dt["traits"].as_array() {
                for pt in traits {
                    let tr = &pt["trait"];
                    let name = self.resolve_path_name(
                        tr["id"].as_u64(),
                        tr["path"].as_str().unwrap_or("?"),
                    );
                    let args = self.fmt_generic_args(&tr["args"]);
                    parts.push(format!("{name}{args}"));
                }
            }
            if let Some(lt) = dt["lifetime"].as_str() {
                parts.push(lt.to_owned());
            }
            return format!("dyn {}", parts.join(" + "));
        }
        if let Some(qp) = ty.get("qualified_path") {
            let self_ty = self.fmt_type(&qp["self_type"]);
            let name = qp["name"].as_str().unwrap_or("?");
            if !qp["trait"].is_null() {
                let tr = &qp["trait"];
                let tr_name = self.resolve_path_name(
                    tr["id"].as_u64(),
                    tr["path"].as_str().unwrap_or("?"),
                );
                let args = self.fmt_generic_args(&tr["args"]);
                return format!("<{self_ty} as {tr_name}{args}>::{name}");
            }
            return format!("{self_ty}::{name}");
        }
        if let Some(fp) = ty.get("function_pointer") {
            let sig = &fp["sig"];
            let inputs = sig["inputs"]
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .map(|pair| self.fmt_type(&pair[1]))
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .unwrap_or_default();
            let output = if !sig["output"].is_null() {
                format!(" -> {}", self.fmt_type(&sig["output"]))
            } else {
                String::new()
            };
            return format!("fn({inputs}){output}");
        }
        if ty.as_str() == Some("infer") {
            return "_".to_owned();
        }
        "?".to_owned()
    }

    fn fmt_fn_sig(&mut self, name: &str, f: &Value) -> String {
        let header = &f["header"];
        let mut prefix = String::new();
        if header["is_const"].as_bool().unwrap_or(false) {
            prefix.push_str("const ");
        }
        if header["is_async"].as_bool().unwrap_or(false) {
            prefix.push_str("async ");
        }
        if header["is_unsafe"].as_bool().unwrap_or(false) {
            prefix.push_str("unsafe ");
        }
        let (gens, wh) = self.fmt_generics(&f["generics"]);
        let inputs = f["sig"]["inputs"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .map(|pair| {
                        let arg_name = pair[0].as_str().unwrap_or("_");
                        let arg_ty = self.fmt_type(&pair[1]);
                        if arg_name == "self" {
                            if arg_ty == "Self" {
                                "self".to_owned()
                            } else if arg_ty == "&Self" {
                                "&self".to_owned()
                            } else if arg_ty == "&mut Self" {
                                "&mut self".to_owned()
                            } else {
                                format!("self: {arg_ty}")
                            }
                        } else {
                            format!("{arg_name}: {arg_ty}")
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default();
        let output = if !f["sig"]["output"].is_null() {
            format!(" -> {}", self.fmt_type(&f["sig"]["output"]))
        } else {
            String::new()
        };
        format!("{prefix}fn {name}{gens}({inputs}){output}{wh}")
    }

    fn emit_impls(&mut self, owner_path: &str, impl_ids: &[Value], out: &mut CrateSurface) {
        for iid_val in impl_ids {
            let Some(iid) = iid_val.as_u64() else {
                continue;
            };
            let Some(impl_item) = self.item(iid) else {
                continue;
            };
            let imp = &impl_item["inner"]["impl"];
            if imp["is_synthetic"].as_bool().unwrap_or(false) || !imp["blanket_impl"].is_null() {
                continue;
            }
            if imp["trait"].is_null() {
                // Inherent impl: emit every public associated item.
                if let Some(items) = imp["items"].as_array() {
                    for mid_val in items {
                        let Some(mid) = mid_val.as_u64() else {
                            continue;
                        };
                        let Some(m) = self.item(mid) else {
                            continue;
                        };
                        let Some(mname) = m["name"].as_str() else {
                            continue;
                        };
                        let minner = &m["inner"];
                        if let Some(f) = minner.get("function") {
                            let sig = self.fmt_fn_sig(&format!("{owner_path}::{mname}"), f);
                            out.lines.insert(format!("pub {sig}"));
                        } else if let Some(ac) = minner.get("assoc_const") {
                            let ty = self.fmt_type(&ac["type"]);
                            out.lines
                                .insert(format!("pub const {owner_path}::{mname}: {ty}"));
                        } else if let Some(at) = minner.get("assoc_type") {
                            let ty = if !at["type"].is_null() {
                                format!(" = {}", self.fmt_type(&at["type"]))
                            } else {
                                String::new()
                            };
                            out.lines
                                .insert(format!("pub type {owner_path}::{mname}{ty}"));
                        }
                    }
                }
            } else {
                let tr = &imp["trait"];
                let raw_name = tr["path"].as_str().unwrap_or("?");
                let short_name = raw_name.rsplit("::").next().unwrap_or(raw_name);
                if IGNORED_TRAITS.contains(&short_name) {
                    continue;
                }
                let tr_name = self.resolve_path_name(tr["id"].as_u64(), raw_name);
                let tr_args = self.fmt_generic_args(&tr["args"]);
                let (gens, wh) = self.fmt_generics(&imp["generics"]);
                let for_ty = self.fmt_type(&imp["for"]);
                out.lines
                    .insert(format!("impl{gens} {tr_name}{tr_args} for {for_ty}{wh}"));
            }
        }
    }

    fn emit_local_item(&mut self, pub_path: &str, id: u64, out: &mut CrateSurface) {
        let Some(item) = self.item(id) else {
            return;
        };
        let inner = &item["inner"];
        let ne = if self.has_non_exhaustive(item) {
            "#[non_exhaustive] "
        } else {
            ""
        };

        if inner.get("module").is_some() {
            out.lines.insert(format!("pub mod {pub_path}"));
        } else if let Some(st) = inner.get("struct") {
            let (gens, wh) = self.fmt_generics(&st["generics"]);
            let kind = &st["kind"];
            let mut field_sigs = Vec::new();
            if let Some(plain) = kind.get("plain") {
                out.lines
                    .insert(format!("{ne}pub struct {pub_path}{gens}{wh}"));
                if let Some(fields) = plain["fields"].as_array() {
                    for fid_val in fields {
                        let Some(fid) = fid_val.as_u64() else {
                            continue;
                        };
                        let Some(fitem) = self.item(fid) else {
                            continue;
                        };
                        let fname = fitem["name"].as_str().unwrap_or("?");
                        let fty = self.fmt_type(&fitem["inner"]["struct_field"]);
                        let fsig = format!("{fname}: {fty}");
                        out.lines.insert(format!("pub field {pub_path}.{fsig}"));
                        field_sigs.push(fsig);
                    }
                }
            } else if let Some(tuple) = kind.get("tuple").and_then(Value::as_array) {
                let mut elems = Vec::new();
                for (idx, fid_val) in tuple.iter().enumerate() {
                    if let Some(fid) = fid_val.as_u64()
                        && let Some(fitem) = self.item(fid)
                    {
                        let fty = self.fmt_type(&fitem["inner"]["struct_field"]);
                        elems.push(format!("pub {fty}"));
                        field_sigs.push(format!("{idx}: {fty}"));
                    } else {
                        elems.push("_".to_owned());
                    }
                }
                out.lines.insert(format!(
                    "{ne}pub struct {pub_path}{gens}({}){wh}",
                    elems.join(", ")
                ));
            } else {
                out.lines
                    .insert(format!("{ne}pub struct {pub_path}{gens};{wh}"));
            }
            out.struct_fields.insert(pub_path.to_owned(), field_sigs);
            if let Some(impls) = st["impls"].as_array() {
                self.emit_impls(pub_path, impls, out);
            }
        } else if let Some(en) = inner.get("enum") {
            let (gens, wh) = self.fmt_generics(&en["generics"]);
            out.lines
                .insert(format!("{ne}pub enum {pub_path}{gens}{wh}"));
            if let Some(variants) = en["variants"].as_array() {
                for vid_val in variants {
                    let Some(vid) = vid_val.as_u64() else {
                        continue;
                    };
                    let Some(vitem) = self.item(vid) else {
                        continue;
                    };
                    let vname = vitem["name"].as_str().unwrap_or("?");
                    let vkind = &vitem["inner"]["variant"]["kind"];
                    if let Some(tup) = vkind.get("tuple").and_then(Value::as_array) {
                        let elems: Vec<String> = tup
                            .iter()
                            .map(|fid_val| {
                                fid_val
                                    .as_u64()
                                    .and_then(|fid| self.item(fid))
                                    .map(|fi| self.fmt_type(&fi["inner"]["struct_field"]))
                                    .unwrap_or_else(|| "_".to_owned())
                            })
                            .collect();
                        out.lines.insert(format!(
                            "pub variant {pub_path}::{vname}({})",
                            elems.join(", ")
                        ));
                    } else if let Some(st) = vkind.get("struct") {
                        let fields: Vec<String> = st["fields"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(|fid_val| {
                                let fid = fid_val.as_u64()?;
                                let fi = self.item(fid)?;
                                let fnm = fi["name"].as_str()?;
                                let fty = self.fmt_type(&fi["inner"]["struct_field"]);
                                Some(format!("{fnm}: {fty}"))
                            })
                            .collect();
                        out.lines.insert(format!(
                            "pub variant {pub_path}::{vname} {{ {} }}",
                            fields.join(", ")
                        ));
                    } else {
                        out.lines
                            .insert(format!("pub variant {pub_path}::{vname}"));
                    }
                }
            }
            if let Some(impls) = en["impls"].as_array() {
                self.emit_impls(pub_path, impls, out);
            }
        } else if let Some(tr) = inner.get("trait") {
            let unsf = if tr["is_unsafe"].as_bool().unwrap_or(false) {
                "unsafe "
            } else {
                ""
            };
            let (gens, wh) = self.fmt_generics(&tr["generics"]);
            let bounds = tr["bounds"]
                .as_array()
                .map(|b| self.fmt_bounds(b))
                .unwrap_or_default();
            let bstr = if bounds.is_empty() {
                String::new()
            } else {
                format!(": {bounds}")
            };
            out.lines
                .insert(format!("pub {unsf}trait {pub_path}{gens}{bstr}{wh}"));
            if let Some(items) = tr["items"].as_array() {
                for tid_val in items {
                    let Some(tid) = tid_val.as_u64() else {
                        continue;
                    };
                    let Some(ti) = self.item(tid) else {
                        continue;
                    };
                    let Some(tname) = ti["name"].as_str() else {
                        continue;
                    };
                    let tinner = &ti["inner"];
                    if let Some(f) = tinner.get("function") {
                        let sig = self.fmt_fn_sig(&format!("{pub_path}::{tname}"), f);
                        out.lines.insert(format!("pub trait-item {sig}"));
                    } else if let Some(at) = tinner.get("assoc_type") {
                        let ab = at["bounds"]
                            .as_array()
                            .map(|b| self.fmt_bounds(b))
                            .unwrap_or_default();
                        let bs = if ab.is_empty() {
                            String::new()
                        } else {
                            format!(": {ab}")
                        };
                        out.lines
                            .insert(format!("pub trait-item type {pub_path}::{tname}{bs}"));
                    } else if let Some(ac) = tinner.get("assoc_const") {
                        let ty = self.fmt_type(&ac["type"]);
                        out.lines
                            .insert(format!("pub trait-item const {pub_path}::{tname}: {ty}"));
                    }
                }
            }
        } else if let Some(f) = inner.get("function") {
            let sig = self.fmt_fn_sig(pub_path, f);
            out.lines.insert(format!("pub {sig}"));
        } else if let Some(ta) = inner.get("type_alias") {
            let (gens, wh) = self.fmt_generics(&ta["generics"]);
            let ty = self.fmt_type(&ta["type"]);
            out.lines
                .insert(format!("pub type {pub_path}{gens}{wh} = {ty}"));
        } else if let Some(c) = inner.get("constant") {
            let ty = self.fmt_type(&c["type"]);
            out.lines.insert(format!("pub const {pub_path}: {ty}"));
        } else if let Some(st) = inner.get("static") {
            let ty = self.fmt_type(&st["type"]);
            out.lines.insert(format!("pub static {pub_path}: {ty}"));
        }
    }

    fn extract(mut self, root_id: u64) -> CrateSurface {
        let mut visited_mods = BTreeSet::new();
        visited_mods.insert(root_id);
        let mut entries = Vec::new();
        self.collect_exports(root_id, self.crate_ident, &mut visited_mods, &mut entries);

        let mut surface = CrateSurface::default();
        let mut emitted_local = BTreeSet::new();

        // Record exported public & definition paths for cross-crate reachability validation.
        for (&id, canon) in &self.canonical_paths {
            surface.exported_public_paths.insert(canon.clone());
            if let Some(def) = self.full_def_path(id) {
                surface.exported_def_paths.insert(def);
            }
        }

        for (pub_path, kind) in entries {
            match kind {
                ExportKind::LocalItem(id) => {
                    let canon = self.canonical_paths[&id].clone();
                    if pub_path == canon && emitted_local.insert(id) {
                        self.emit_local_item(&pub_path, id, &mut surface);
                    } else if pub_path != canon {
                        surface
                            .lines
                            .insert(format!("pub use {canon} as {pub_path}"));
                    }
                }
                ExportKind::ExternalReexport(target) => {
                    surface
                        .lines
                        .insert(format!("pub use {target} as {pub_path}"));
                    if target.starts_with("diff_dirs_") {
                        surface.reexported_workspace_paths.insert(target);
                    }
                }
                ExportKind::ExternalGlob(source) => {
                    surface.lines.insert(format!("pub use {source}::*;"));
                }
            }
        }

        // Invariant 1: Every local (crate_id == 0) type referenced in any public signature
        // MUST be publicly exported (no private or #[doc(hidden)] type reachable!).
        let mut unexported_local = Vec::new();
        for &rid in &self.referenced_ids {
            if let Some(entry) = self.path_entry(rid) {
                let crate_id = entry["crate_id"].as_u64().unwrap_or(u64::MAX);
                let full_path = self.full_def_path(rid).unwrap_or_default();
                if crate_id == 0 {
                    if !self.exported_ids.contains(&rid) {
                        unexported_local.push(full_path);
                    }
                } else if let Some(first) = full_path.split("::").next() {
                    if first.starts_with("diff_dirs_") {
                        surface.transitive_workspace_types.insert(full_path);
                    } else if !matches!(first, "core" | "alloc" | "std") {
                        surface.transitive_third_party_types.insert(full_path);
                    }
                }
            }
        }
        assert!(
            unexported_local.is_empty(),
            "crate `{}` exposes private or #[doc(hidden)] local type(s) in public signatures: {unexported_local:#?}",
            self.crate_ident
        );

        surface
    }
}

enum ExportKind {
    LocalItem(u64),
    ExternalReexport(String),
    ExternalGlob(String),
}

fn render_diff(expected: &str, actual: &str) -> String {
    let exp_lines: Vec<&str> = expected.lines().collect();
    let act_lines: Vec<&str> = actual.lines().collect();
    let exp_set: BTreeSet<&str> = exp_lines.iter().copied().collect();
    let act_set: BTreeSet<&str> = act_lines.iter().copied().collect();

    let mut out = String::new();
    let removed: Vec<&str> = exp_set.difference(&act_set).copied().collect();
    let added: Vec<&str> = act_set.difference(&exp_set).copied().collect();
    if !removed.is_empty() {
        out.push_str("--- removed from checked-in inventory ---\n");
        for l in removed.iter().take(60) {
            out.push_str(&format!("- {l}\n"));
        }
        if removed.len() > 60 {
            out.push_str(&format!("... and {} more removed lines\n", removed.len() - 60));
        }
    }
    if !added.is_empty() {
        out.push_str("+++ added vs checked-in inventory +++\n");
        for l in added.iter().take(60) {
            out.push_str(&format!("+ {l}\n"));
        }
        if added.len() > 60 {
            out.push_str(&format!("... and {} more added lines\n", added.len() - 60));
        }
    }
    if out.is_empty() {
        out.push_str("(line order or trailing newline differed)\n");
    }
    out
}

#[test]
fn public_api_inventory_matches_checked_in_snapshot() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("canonicalize workspace root");
    let inventory_path = workspace_root.join("doc/api/v1-surface.txt");
    let update = std::env::var("UPDATE_API_INVENTORY").as_deref() == Ok("1");
    let require = std::env::var("REQUIRE_API_INVENTORY").as_deref() == Ok("1");

    if !inventory_path.exists() && !update {
        assert!(
            !require,
            "REQUIRE_API_INVENTORY=1 set, but checked-in snapshot is missing at {}",
            inventory_path.display()
        );
        // Running from an unpacked .crate archive outside the workspace repository.
        return;
    }

    let Some(mode) = detect_nightly_cargo() else {
        assert!(
            !require,
            "REQUIRE_API_INVENTORY=1 set, but no nightly cargo toolchain was detected"
        );
        eprintln!(
            "skipping rustdoc JSON API inventory check: no nightly cargo toolchain available"
        );
        return;
    };

    let target_dir = workspace_root.join("target/api-inventory-doc");

    // Extract all (crate, feature_set) surfaces.
    // Keyed by (crate_ident, feature_label).
    let mut surfaces: BTreeMap<(&'static str, &'static str), CrateSurface> = BTreeMap::new();
    for spec in CRATES {
        for fs in spec.feature_sets {
            let json = generate_rustdoc_json(
                &mode,
                &workspace_root,
                &target_dir,
                spec.package,
                spec.crate_ident,
                fs.features,
            );
            let root_id = json["root"].as_u64().expect("rustdoc root id");
            let surface = Extractor::new(spec.crate_ident, &json).extract(root_id);
            surfaces.insert((spec.crate_ident, fs.label), surface);
        }
    }

    // Invariant 2: Cross-crate workspace reachability.
    // Every `diff_dirs_*` type referenced in a public signature or re-export MUST exist in
    // the owning crate's documented public API (catching any #[doc(hidden)] cross-crate leak!).
    for spec in CRATES {
        for fs in spec.feature_sets {
            let surf = &surfaces[&(spec.crate_ident, fs.label)];
            for ws_path in surf
                .transitive_workspace_types
                .iter()
                .chain(surf.reexported_workspace_paths.iter())
            {
                let owner = ws_path.split("::").next().unwrap_or("");
                // Match feature set if owner defines it; otherwise check owner's default + matching subset.
                let owner_surface = surfaces
                    .get(&(owner, fs.label))
                    .or_else(|| {
                        if fs.label == "+parallel+phase-diagnostics" {
                            surfaces.get(&(owner, "+phase-diagnostics"))
                        } else {
                            None
                        }
                    })
                    .or_else(|| surfaces.get(&(owner, "default")))
                    .unwrap_or_else(|| {
                        panic!("unknown workspace owner `{owner}` referenced by `{ws_path}`")
                    });
                let owner_also = if fs.label == "+parallel+phase-diagnostics" {
                    surfaces.get(&(owner, "+parallel"))
                } else {
                    None
                };
                let is_public = owner_surface.exported_def_paths.contains(ws_path)
                    || owner_surface.exported_public_paths.contains(ws_path)
                    || owner_also.is_some_and(|s| {
                        s.exported_def_paths.contains(ws_path)
                            || s.exported_public_paths.contains(ws_path)
                    });
                assert!(
                    is_public,
                    "crate `{}` ({}) leaks non-public or #[doc(hidden)] workspace type `{ws_path}`!",
                    spec.package,
                    fs.label
                );
            }
        }
    }

    // Invariant 3: Feature unification field stability — no feature flag may add, remove, or
    // alter public fields on any struct present in the default build.
    for spec in CRATES {
        let default_surf = &surfaces[&(spec.crate_ident, "default")];
        for fs in spec.feature_sets {
            if fs.label == "default" {
                continue;
            }
            let feat_surf = &surfaces[&(spec.crate_ident, fs.label)];
            for (struct_path, default_fields) in &default_surf.struct_fields {
                let feat_fields = feat_surf
                    .struct_fields
                    .get(struct_path)
                    .unwrap_or_else(|| {
                        panic!(
                            "struct `{struct_path}` disappeared under {} ({})",
                            spec.package, fs.label
                        )
                    });
                assert_eq!(
                    default_fields, feat_fields,
                    "Cargo feature unification violation: enabling {} on {} changed public fields of `{struct_path}`!",
                    fs.label, spec.package
                );
            }
        }
    }

    // Invariant 4: Default and supported non-experimental feature builds must NEVER expose
    // engine-internal or experimental-continuation symbols.
    for spec in CRATES {
        for fs in spec.feature_sets {
            if fs.experimental {
                continue;
            }
            let surf = &surfaces[&(spec.crate_ident, fs.label)];
            for line in &surf.lines {
                for forbidden in FORBIDDEN_DEFAULT_TOKENS {
                    assert!(
                        !line.contains(forbidden),
                        "forbidden internal/experimental symbol `{forbidden}` leaked in {} ({}):\n  {line}",
                        spec.package,
                        fs.label
                    );
                }
            }
        }
    }

    // Render deterministic, human-readable checked-in inventory.
    let mut rendered = String::new();
    rendered.push_str("# diff-dirs v1.0 Public API Export Inventory\n");
    rendered.push_str("#\n");
    rendered.push_str("# Generated and verified from rustdoc JSON across all six library crates.\n");
    rendered.push_str("# Covers default features, supported feature deltas, transitive types reachable\n");
    rendered.push_str("# through public signatures, and separately tracked experimental-continuation.\n");
    rendered.push_str("#\n");
    rendered.push_str("# Verify: cargo test --offline --locked -p diff-dirs-transfer-sync --test api_inventory\n");
    rendered.push_str("# Update: UPDATE_API_INVENTORY=1 cargo test --offline --locked -p diff-dirs-transfer-sync --test api_inventory\n");

    for spec in CRATES {
        let default_surf = &surfaces[&(spec.crate_ident, "default")];
        rendered.push_str(
            "\n==============================================================================\n",
        );
        rendered.push_str(&format!("CRATE {} [default]\n", spec.package));
        rendered.push_str("==============================================================================\n");
        for line in &default_surf.lines {
            rendered.push_str(line);
            rendered.push('\n');
        }
        rendered.push_str("\n[transitive workspace types in signatures]\n");
        if default_surf.transitive_workspace_types.is_empty() {
            rendered.push_str("  (none)\n");
        } else {
            for t in &default_surf.transitive_workspace_types {
                rendered.push_str(&format!("  {t}\n"));
            }
        }
        rendered.push_str("\n[transitive third-party types in signatures]\n");
        if default_surf.transitive_third_party_types.is_empty() {
            rendered.push_str("  (none)\n");
        } else {
            for t in &default_surf.transitive_third_party_types {
                rendered.push_str(&format!("  {t}\n"));
            }
        }

        for fs in spec.feature_sets {
            if fs.label == "default" {
                continue;
            }
            let feat_surf = &surfaces[&(spec.crate_ident, fs.label)];
            let added_lines: Vec<&String> =
                feat_surf.lines.difference(&default_surf.lines).collect();
            let removed_lines: Vec<&String> =
                default_surf.lines.difference(&feat_surf.lines).collect();
            assert!(
                removed_lines.is_empty(),
                "enabling feature {} on {} removed default public items: {removed_lines:#?}",
                fs.label,
                spec.package
            );
            let added_ws: Vec<&String> = feat_surf
                .transitive_workspace_types
                .difference(&default_surf.transitive_workspace_types)
                .collect();
            let added_tp: Vec<&String> = feat_surf
                .transitive_third_party_types
                .difference(&default_surf.transitive_third_party_types)
                .collect();

            let tag = if fs.experimental {
                " [EXPERIMENTAL]"
            } else {
                ""
            };
            rendered.push_str(&format!(
                "\n--- {} [{}{}]: +{} items ---\n",
                spec.package,
                fs.label,
                tag,
                added_lines.len()
            ));
            if added_lines.is_empty() {
                rendered.push_str("  (no public API additions)\n");
            } else {
                for line in added_lines {
                    rendered.push_str(line);
                    rendered.push('\n');
                }
            }
            if !added_ws.is_empty() {
                rendered.push_str("[+transitive workspace types]\n");
                for t in added_ws {
                    rendered.push_str(&format!("  {t}\n"));
                }
            }
            if !added_tp.is_empty() {
                rendered.push_str("[+transitive third-party types]\n");
                for t in added_tp {
                    rendered.push_str(&format!("  {t}\n"));
                }
            }
        }
    }

    if update {
        if let Some(parent) = inventory_path.parent() {
            fs::create_dir_all(parent).expect("create doc/api dir");
        }
        fs::write(&inventory_path, &rendered).expect("write doc/api/v1-surface.txt");
        return;
    }

    let expected = fs::read_to_string(&inventory_path)
        .unwrap_or_else(|e| panic!("read {}: {e}", inventory_path.display()));
    if expected != rendered {
        let diff = render_diff(&expected, &rendered);
        panic!(
            "Public API export inventory mismatch against `{}`!\n\
             If this public API change is intentional, review the diff below and regenerate with:\n\
             \n  UPDATE_API_INVENTORY=1 cargo test --offline --locked -p diff-dirs-transfer-sync --test api_inventory\n\n\
             {diff}",
            inventory_path.display()
        );
    }
}
