//! Separate immutable evidence, bound to an already-ready logical realization.
//! Capturing never upgrades or rewrites the fixture's historical ready manifest.
use super::*;
use crate::oracle::ReferenceRow;
use crate::spec::MutationClass;
use crate::{Ready, canonical, sha256, verify, write_new, write_record};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::os::unix::fs::PermissionsExt;
use std::time::Instant;

pub const INVENTORY_SCHEMA: &str = "diff-dirs.layout-inventory/v1";
pub const CAPTURE_SCHEMA: &str = "diff-dirs.layout-capture/v1";

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Options {
    pub scope: Scope,
    pub limits: Limits,
    pub max_entries: u64,
    pub max_files: u64,
    pub max_total_extents: u64,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            scope: Scope::Full,
            limits: Limits::default(),
            max_entries: 100000,
            max_files: 10000,
            max_total_extents: 262144,
        }
    }
}
impl Options {
    pub fn validate(self) -> crate::Result<()> {
        self.limits.validate()?;
        if self.max_entries == 0
            || self.max_entries > 1_000_000
            || self.max_files == 0
            || self.max_files > 100000
            || self.max_total_extents == 0
            || self.max_total_extents > 1_048_576
        {
            return Err("invalid bounded layout inventory entry/file/extent limits".into());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "kebab-case", deny_unknown_fields)]
pub enum FileEvidence {
    Observed {
        observation: Box<Observation>,
    },
    IoFailure {
        operation: String,
        path: PathBuf,
        errno: Option<i32>,
        message: String,
        partial: Box<Observation>,
    },
    NotAcquired {
        reason: String,
    },
}
impl FileEvidence {
    pub fn observation(&self) -> Option<&Observation> {
        if let Self::Observed { observation } = self {
            Some(observation)
        } else {
            None
        }
    }
    fn raw_extents(&self) -> usize {
        match self {
            Self::Observed { observation } => observation.raw_extents(),
            Self::IoFailure { partial, .. } => partial.raw_extents(),
            _ => 0,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Reference {
    pub destination: String,
    pub path: String,
    pub mutation_classes: Vec<MutationClass>,
    /// None is structural/not a regular-file pair, not positive layout equality.
    pub full: Option<Relation>,
    pub prefix_16k: Option<Relation>,
    pub prefix_32k: Option<Relation>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Coverage {
    pub requested_files: u64,
    pub full_supported_files: u64,
    pub requested_scope_supported_files: u64,
    pub unsupported: BTreeMap<Reason, u64>,
    pub unresolved: BTreeMap<Reason, u64>,
    pub io_failures: u64,
    pub not_acquired: u64,
    pub pages: u64,
    pub raw_extents: u64,
    pub extent_flags: BTreeMap<u32, u64>,
    pub filesystem_types: BTreeMap<i64, u64>,
    pub domains: BTreeMap<String, Domain>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Inventory {
    pub schema: String,
    pub profile: String,
    pub fixture_root: PathBuf,
    pub ready_identity: String,
    pub plan_sha256: String,
    pub kernel: String,
    pub mount_namespace: String,
    pub options: Options,
    pub files: BTreeMap<String, FileEvidence>,
    pub references: Vec<Reference>,
    pub coverage: Coverage,
    pub acquisition_ns: u128,
}
impl Inventory {
    pub fn identity(&self) -> crate::Result<String> {
        Ok(sha256(&canonical(self)?))
    }
}

fn evidence_relation(a: &FileEvidence, b: &FileEvidence, scope: Scope) -> Relation {
    match (a.observation(), b.observation()) {
        (Some(a), Some(b)) => relation(a, b, scope),
        _ => Relation::issue(Issue::unresolved(
            Reason::MissingBinding,
            0,
            "reference pair has a retained I/O failure or was not acquired; no layout conclusion",
        )),
    }
}

pub fn coverage(files: &BTreeMap<String, FileEvidence>, scope: Scope) -> Coverage {
    let mut out = Coverage {
        requested_files: files.len() as u64,
        ..Coverage::default()
    };
    for evidence in files.values() {
        let (observation, assess) = match evidence {
            FileEvidence::Observed { observation } => (observation, true),
            FileEvidence::IoFailure { partial, .. } => {
                out.io_failures += 1;
                (partial, false)
            }
            FileEvidence::NotAcquired { .. } => {
                out.not_acquired += 1;
                continue;
            }
        };
        out.pages += observation.pages.len() as u64;
        out.raw_extents += observation.raw_extents() as u64;
        if let Some(magic) = observation.filesystem_type {
            *out.filesystem_types.entry(magic).or_default() += 1;
        }
        if let Some(b) = &observation.before {
            out.domains
                .insert(sha256(&canonical(&b.domain).unwrap()), b.domain.clone());
        }
        for extent in observation.pages.iter().flat_map(|p| &p.extents) {
            *out.extent_flags.entry(extent.flags).or_default() += 1;
        }
        if !assess {
            continue;
        }
        match relation(observation, observation, Scope::Full) {
            Relation::Equal => out.full_supported_files += 1,
            Relation::Unsupported { issue } => {
                *out.unsupported.entry(issue.reason).or_default() += 1
            }
            Relation::Unresolved { issue } => *out.unresolved.entry(issue.reason).or_default() += 1,
            _ => {} // Self cannot be different; prefix-only evidence is unresolved for Full.
        }
        if matches!(
            relation(observation, observation, scope),
            Relation::Equal | Relation::PrefixMatch { .. }
        ) {
            out.requested_scope_supported_files += 1;
        }
    }
    out
}

/// Runtime baseline acquisition. Caller supplies the already-verified Ready and
/// owns quiescence/host locking. Use capture() for the checked standalone protocol.
/// Full logical verification is intentionally not hidden inside every file call.
pub fn inventory(root: &Path, ready: &Ready, options: Options) -> crate::Result<Inventory> {
    options.validate()?;
    let root = fs::canonicalize(root)?;
    if root != ready.root {
        return Err("layout inventory root/Ready binding mismatch".into());
    }
    let plan = crate::Plan::read(&root.join("plan.json"))?;
    if plan.identity()? != ready.plan_sha256 {
        return Err("layout inventory plan/Ready binding mismatch".into());
    }
    let mut trees = vec!["source".to_string()];
    trees.extend(
        plan.destinations
            .iter()
            .map(|d| format!("destinations/{}", d.id)),
    );
    let mut paths = Vec::new();
    let mut entries = 0u64;
    for tree in trees {
        let census = crate::oracle::enumerate(&root.join(&tree))?;
        entries = entries
            .checked_add(census.len() as u64)
            .ok_or("inventory entry count overflow")?;
        if entries > options.max_entries {
            return Err("layout inventory entry budget exceeded before acquisition".into());
        }
        paths.extend(
            census
                .into_values()
                .filter(|b| b.kind == "file")
                .map(|b| format!("{tree}/{}", b.path)),
        );
        if paths.len() as u64 > options.max_files {
            return Err("layout inventory file budget exceeded before acquisition".into());
        }
    }
    let start = Instant::now();
    let mut files = BTreeMap::new();
    let mut remaining = options.max_total_extents;
    for path in paths {
        let evidence = if remaining == 0 {
            FileEvidence::NotAcquired {
                reason: "explicit global raw-extent budget exhausted; not claimed as coverage"
                    .into(),
            }
        } else {
            let limits = Limits {
                max_extents: options.limits.max_extents.min(remaining as u32),
                ..options.limits
            };
            match acquire(&root.join(&path), options.scope, limits) {
                Ok(observation) => FileEvidence::Observed {
                    observation: Box::new(observation),
                },
                Err(error) => FileEvidence::IoFailure {
                    operation: error.operation.into(),
                    path: error.path,
                    errno: error.source.raw_os_error(),
                    message: error.source.to_string(),
                    partial: error.partial,
                },
            }
        };
        remaining -= evidence.raw_extents() as u64;
        files.insert(path, evidence);
    }
    let mut references = Vec::new();
    for d in &plan.destinations {
        for line in fs::read_to_string(root.join("oracle").join(format!("{}.jsonl", d.id)))?.lines()
        {
            let row: ReferenceRow = serde_json::from_str(line)?;
            let pair = if row.source_kind.as_deref() == Some("file")
                && row.target_kind.as_deref() == Some("file")
            {
                Some((
                    files
                        .get(&format!("source/{}", row.path))
                        .ok_or("missing source evidence coordinate")?,
                    files
                        .get(&format!("destinations/{}/{}", d.id, row.path))
                        .ok_or("missing target evidence coordinate")?,
                ))
            } else {
                None
            };
            references.push(Reference {
                destination: d.id.clone(),
                path: row.path,
                mutation_classes: row.mutation_classes,
                full: pair.map(|(a, b)| evidence_relation(a, b, Scope::Full)),
                prefix_16k: pair
                    .map(|(a, b)| evidence_relation(a, b, Scope::Prefix { end: 16384 })),
                prefix_32k: pair
                    .map(|(a, b)| evidence_relation(a, b, Scope::Prefix { end: 32768 })),
            });
        }
    }
    Ok(Inventory {
        schema: INVENTORY_SCHEMA.into(),
        profile: PROFILE.into(),
        fixture_root: root,
        ready_identity: ready.identity()?,
        plan_sha256: ready.plan_sha256.clone(),
        kernel: fs::read_to_string("/proc/sys/kernel/osrelease")?
            .trim()
            .into(),
        mount_namespace: fs::read_link("/proc/self/ns/mnt")?.to_string_lossy().into(),
        options,
        coverage: coverage(&files, options.scope),
        files,
        references,
        acquisition_ns: start.elapsed().as_nanos(),
    })
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Capture {
    pub schema: String,
    pub state: String,
    pub ready_identity: String,
    pub inventory_sha256: String,
    pub coverage: Coverage,
    pub preparation: String,
}

/// Standalone NEW-output, cooperative-lock capture with full exact logical checks
/// before/after. A failed post-check retains layout.json plus failure.json, never
/// a completed capture. Source/targets and fixture manifests are not written.
pub fn capture(root: &Path, output: &Path, options: Options) -> crate::Result<Capture> {
    options.validate()?;
    let _lock = diff_dirs_perf_runner::host_lock()?;
    let root = fs::canonicalize(root)?;
    let output = diff_dirs_perf_runner::fixture::fresh_path(output)?;
    if output.starts_with(&root) {
        return Err("layout evidence must be outside the fixture root".into());
    }
    fs::create_dir(&output)?;
    let result: crate::Result<Capture> = (|| {
        let before = verify(&root)?;
        let inventory = inventory(&root, &before, options)?;
        let bytes = canonical(&inventory)?;
        write_new(&output.join("layout.json"), &bytes)?;
        fs::set_permissions(
            output.join("layout.json"),
            fs::Permissions::from_mode(0o444),
        )?;
        let after = verify(&root)?;
        if before.identity()? != after.identity()? {
            return Err("fixture Ready identity changed during layout capture".into());
        }
        let capture = Capture {
            schema: CAPTURE_SCHEMA.into(),
            state: "captured".into(),
            ready_identity: before.identity()?,
            inventory_sha256: sha256(&bytes),
            coverage: inventory.coverage,
            preparation: "full exact logical fixture verification before/after; per-file FIEMAP SYNC; read-induced cache state unmeasured".into(),
        };
        write_record(&output.join("capture.json"), &capture)?;
        fs::set_permissions(
            output.join("capture.json"),
            fs::Permissions::from_mode(0o444),
        )?;
        File::open(&output)?.sync_all()?;
        Ok(capture)
    })();
    if let Err(error) = &result {
        write_record(
            &output.join("failure.json"),
            &serde_json::json!({"schema":"diff-dirs.layout-capture-failure/v1","error":error.to_string(),"fixture_root":root,"cleanup":"none"}),
        )?;
    }
    result
}

pub fn read_capture(output: &Path) -> crate::Result<Inventory> {
    for name in ["capture.json", "layout.json"] {
        let meta = fs::symlink_metadata(output.join(name))?;
        if !meta.is_file() || meta.permissions().mode() & 0o222 != 0 {
            return Err("layout capture records must be real read-only files".into());
        }
    }
    let capture: Capture = serde_json::from_slice(&fs::read(output.join("capture.json"))?)?;
    let bytes = fs::read(output.join("layout.json"))?;
    let inventory: Inventory = serde_json::from_slice(&bytes)?;
    if output.join("failure.json").try_exists()?
        || capture.schema != CAPTURE_SCHEMA
        || capture.state != "captured"
        || capture.inventory_sha256 != sha256(&bytes)
        || capture.ready_identity != inventory.ready_identity
        || inventory.schema != INVENTORY_SCHEMA
        || inventory.profile != PROFILE
        || capture.coverage != inventory.coverage
        || inventory.coverage != coverage(&inventory.files, inventory.options.scope)
        || canonical(&inventory)? != bytes
    {
        return Err("layout capture state/hash/schema binding mismatch".into());
    }
    inventory.options.validate()?;
    Ok(inventory)
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Stability {
    pub stable_supported: Vec<String>,
    pub changed: BTreeMap<String, String>,
    pub uncertified: BTreeMap<String, String>,
}
impl Stability {
    pub fn complete_and_stable(&self) -> bool {
        !self.stable_supported.is_empty() && self.changed.is_empty() && self.uncertified.is_empty()
    }
}

/// Exact supported mapping/domain stability, not byte/stat fingerprint equality.
/// Unsupported or prefix-only evidence is explicitly uncertified for a full start.
pub fn stable(before: &Inventory, after: &Inventory) -> crate::Result<Stability> {
    if before.schema != INVENTORY_SCHEMA
        || after.schema != INVENTORY_SCHEMA
        || before.profile != PROFILE
        || after.profile != PROFILE
        || before.fixture_root != after.fixture_root
        || before.ready_identity != after.ready_identity
        || before.plan_sha256 != after.plan_sha256
        || before.files.keys().ne(after.files.keys())
    {
        return Err(
            "cannot compare different fixture/evidence coordinates or profiles as stable starts"
                .into(),
        );
    }
    let mut out = Stability::default();
    for (path, first) in &before.files {
        let second = &after.files[path];
        if [first.observation(), second.observation()]
            .into_iter()
            .flatten()
            .any(|o| {
                o.terminal
                    .as_ref()
                    .is_some_and(|issue| issue.reason == Reason::ObservedChange)
                    || o.before.is_some() && o.after.is_some() && o.before != o.after
            })
        {
            out.changed.insert(
                path.clone(),
                "an acquisition detected changing object/domain/name bindings".into(),
            );
            continue;
        }
        if let (Some(a), Some(b)) = (first.observation(), second.observation())
            && a.before != b.before
        {
            out.changed.insert(
                path.clone(),
                "pre/post domain or subvolume/inode/modification binding changed".into(),
            );
            continue;
        }
        match evidence_relation(first, second, Scope::Full) {
            Relation::Equal => out.stable_supported.push(path.clone()),
            Relation::Different { .. } => {
                out.changed.insert(
                    path.clone(),
                    "supported mapping/holes/EOF changed, even if logical byte fingerprints match"
                        .into(),
                );
            }
            other => {
                out.uncertified
                    .insert(path.clone(), serde_json::to_string(&other)?);
            }
        }
    }
    Ok(out)
}
