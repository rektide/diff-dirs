use crate::mutation::{Mutation, Operation};
use crate::oracle::{self, Expected, Inventory};
use crate::payload::{BUFFER_BYTES, Range};
use crate::plan::{EntryKind, Plan};
use crate::spec::{MutationClass, OptionalPolicy};
use crate::{Result, canonical, write_new, write_record};
use diff_dirs_perf_runner::fixture::{clone_tree, fresh_path, tree};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::CString;
use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Write};
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{FileExt, MetadataExt, OpenOptionsExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::time::Instant;

const MARKER: &str = "diff-dirs deterministic comparison fixture v1\n";
const READY_SCHEMA: &str = "diff-dirs.fixture-ready/v1";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Capability {
    pub name: String,
    pub status: String,
    pub detail: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct JournalRow {
    pub destination: String,
    pub mutation_id: String,
    pub class: MutationClass,
    pub path: String,
    pub status: String,
    pub affected_entries: u64,
    pub requested_write_bytes: u64,
    pub detail: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Realization {
    pub schema: String,
    pub root: PathBuf,
    pub kernel: String,
    pub filesystem_type: String,
    pub mountinfo: Option<String>,
    pub sync_policy: String,
    pub layout_oracle: String,
    pub capabilities: Vec<Capability>,
    pub inventories: BTreeMap<String, Inventory>,
    pub mutation_counts: BTreeMap<String, BTreeMap<MutationClass, ClassCounts>>,
    pub source_before: String,
    pub source_after: String,
    pub fingerprints: BTreeMap<String, String>,
    pub setup_ns: u128,
    pub verification_ns: u128,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ClassCounts {
    pub requested: u64,
    pub applied: u64,
    pub skipped: u64,
    pub affected_entries: u64,
    pub requested_write_bytes: u64,
    pub applied_write_bytes: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ready {
    pub schema: String,
    pub state: String,
    pub root: PathBuf,
    pub plan_sha256: String,
    /// Hashes bind the exact retained records, including inode/environment bindings.
    pub records: BTreeMap<String, String>,
    pub fingerprints: BTreeMap<String, String>,
    pub requested_mutations: u64,
    pub applied_mutations: u64,
    pub skipped_mutations: u64,
}
impl Ready {
    /// Identity of a particular inode/environment-bound realization, not the seed.
    pub fn identity(&self) -> Result<String> {
        Ok(crate::sha256(&canonical(self)?))
    }
}

/// Creates exactly one new owned root. Errors after creation retain failure.json;
/// no partial tree is repaired/reused and required reflinks never fall back.
pub fn materialize(plan: &Plan, root: &Path) -> Result<Ready> {
    plan.validate()?;
    let _lock = diff_dirs_perf_runner::host_lock()?;
    let root = fresh_path(root)?;
    fs::create_dir(&root)?;
    let mut stage = "ownership";
    let result = realize(plan, &root, &mut stage);
    if let Err(error) = &result {
        let failure = serde_json::json!({"schema":"diff-dirs.fixture-failure/v1", "state":"failed", "stage":stage,
            "root":root,"plan_sha256":plan.identity().ok(),"error":error.to_string(),"cleanup":"none; use a new root"});
        if let Err(record_error) = write_record(&root.join("failure.json"), &failure) {
            return Err(format!(
                "{error}; additionally could not retain failure record: {record_error}"
            )
            .into());
        }
    }
    result
}

fn realize(plan: &Plan, root: &Path, stage: &mut &str) -> Result<Ready> {
    let start = Instant::now();
    write_new(&root.join(".owned"), MARKER.as_bytes())?;
    write_new(&root.join("plan.json"), &plan.bytes()?)?;
    fs::create_dir(root.join("preflight"))?;
    let probe = root.join("preflight/source");
    write_new(&probe, &[0xa5; 65536])?;
    *stage = "required-reflink-preflight";
    clone_tree(&probe, &root.join("preflight/clone"))?;
    let a = fs::metadata(&probe)?;
    let b = fs::metadata(root.join("preflight/clone"))?;
    if (a.dev(), a.ino()) == (b.dev(), b.ino()) {
        return Err("reflink preflight produced an inode alias".into());
    }
    let mut capabilities = vec![Capability {
        name: "required-reflink".into(),
        status: "available".into(),
        detail: "GNU cp -a --reflink=always succeeded; distinct source/destination inodes; no copy fallback".into(),
    }];
    let needs_punch = plan
        .destinations
        .iter()
        .flat_map(|d| &d.mutations)
        .any(|m| m.class == MutationClass::HolePunch);
    *stage = "optional-feature-preflight";
    let punch = if needs_punch {
        let path = root.join("preflight/hole-punch");
        write_new(&path, &[0; 16384])?;
        match punch_hole(
            &OpenOptions::new().write(true).open(path)?,
            Range {
                offset: 4096,
                length: 4096,
            },
        ) {
            Ok(()) => {
                capabilities.push(Capability {
                    name: "hole-punch".into(),
                    status: "available".into(),
                    detail: "fallocate PUNCH_HOLE|KEEP_SIZE succeeded; map effect still requires observation".into(),
                });
                true
            }
            Err(e)
                if unsupported(&e)
                    && plan.spec.optional_policy == OptionalPolicy::AllowUnsupported =>
            {
                capabilities.push(Capability {
                    name: "hole-punch".into(),
                    status: "unsupported".into(),
                    detail: e.to_string(),
                });
                false
            }
            Err(e) => return Err(e.into()),
        }
    } else {
        false
    };
    *stage = "source-materialization";
    let source = root.join("source");
    fs::create_dir(&source)?;
    let source_expected = oracle::source_entries(&plan.entries);
    create_entries(&source, &source_expected)?;
    let mut ignore_link_mtime = normalize(
        &source,
        &source_expected,
        plan.spec.optional_policy,
        &mut capabilities,
    )?;
    sync_filesystem(&source)?;
    let mut inventories = BTreeMap::new();
    inventories.insert(
        "source".into(),
        oracle::verify_tree(&source, &source_expected, ignore_link_mtime)?,
    );
    let source_before = tree(&source, true, true)?;
    let mut private_inodes: BTreeSet<_> = inventories["source"]
        .bindings
        .iter()
        .filter(|b| b.kind == "file")
        .map(|b| (b.device, b.inode))
        .collect();
    fs::create_dir(root.join("destinations"))?;
    fs::create_dir(root.join("staging"))?;
    fs::create_dir(root.join("oracle"))?;
    let journal_file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(root.join("mutations.jsonl"))?;
    let mut journal = BufWriter::new(journal_file);
    let mut all_journal = Vec::new();
    let mut records = BTreeMap::new();
    let mut applied = 0;
    let mut skipped_count = 0;
    for d in &plan.destinations {
        *stage = "required-destination-reflink";
        let destination = root.join("destinations").join(&d.id);
        clone_tree(&source, &destination)?;
        let baseline = oracle::verify_tree(&destination, &source_expected, ignore_link_mtime)?;
        for binding in baseline.bindings.iter().filter(|b| b.kind == "file") {
            if !private_inodes.insert((binding.device, binding.inode)) {
                return Err(format!(
                    "destination {} inode aliases source/another destination",
                    d.id
                )
                .into());
            }
        }
        *stage = "destination-mutations";
        let mut skipped = BTreeSet::new();
        for mutation in &d.mutations {
            let mut row = JournalRow {
                destination: d.id.clone(),
                mutation_id: mutation.id.clone(),
                class: mutation.class,
                path: mutation.path.clone(),
                status: "requested".into(),
                affected_entries: mutation.affected_entries,
                requested_write_bytes: mutation.write_bytes,
                detail: None,
            };
            append_journal(&mut journal, &row)?;
            all_journal.push(row.clone());
            if mutation.class == MutationClass::HolePunch && !punch {
                row.status = "skipped".into();
                row.detail = Some("explicit allow-unsupported policy; hole-punch unavailable; excluded from coverage".into());
                skipped.insert(mutation.id.clone());
                skipped_count += 1;
            } else {
                if let Err(error) = apply(&destination, root, mutation, &source_expected) {
                    row.status = "failed".into();
                    row.detail = Some(error.to_string());
                    append_journal(&mut journal, &row)?;
                    return Err(error);
                }
                row.status = "applied".into();
                applied += 1;
                if matches!(
                    mutation.class,
                    MutationClass::EqualIndependent
                        | MutationClass::CowEqual
                        | MutationClass::CowChanged
                        | MutationClass::HoleFill
                        | MutationClass::HolePunch
                ) {
                    row.detail =
                        Some("logical operation completed; physical layout effect is not asserted; FIEMAP oracle pending core-integration stage".into());
                }
            }
            append_journal(&mut journal, &row)?;
            all_journal.push(row);
        }
        let expected = oracle::expected_entries(&plan.entries, d, &skipped)?;
        ignore_link_mtime |= normalize(
            &destination,
            &expected,
            plan.spec.optional_policy,
            &mut capabilities,
        )?;
        sync_filesystem(&destination)?;
        *stage = "destination-exact-verification";
        inventories.insert(
            format!("destinations/{}", d.id),
            oracle::verify_tree(&destination, &expected, ignore_link_mtime)?,
        );
        if tree(&source, true, true)? != source_before {
            return Err("source changed during destination realization".into());
        }
        let rows = oracle::reference_rows(&source, &destination, d)?;
        let path = format!("oracle/{}.jsonl", d.id);
        let mut file = BufWriter::new(
            OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(root.join(&path))?,
        );
        for row in rows {
            file.write_all(&canonical(&row)?)?;
        }
        file.flush()?;
        file.get_ref().sync_all()?;
        records.insert(path.clone(), file_sha(&root.join(path))?);
    }
    journal.flush()?;
    journal.get_ref().sync_all()?;
    let setup_ns = start.elapsed().as_nanos();
    *stage = "final-source-and-fixture-verification";
    let verification_start = Instant::now();
    oracle::verify_tree(&source, &source_expected, ignore_link_mtime)?;
    let source_after = tree(&source, true, true)?;
    if source_before != source_after {
        return Err("source identity changed".into());
    }
    let mut fingerprints = BTreeMap::new();
    for path in inventories.keys() {
        fingerprints.insert(path.clone(), tree(&root.join(path), true, true)?);
    }
    let layout = serde_json::json!({"schema":"diff-dirs.fixture-layout-coverage/v1","status":"not-assessed",
        "reason":"independent raw FIEMAP/address-domain oracle belongs to the core-integration stage",
        "requested_classes":["equal-independent","cow-equal","cow-changed","hole-punch","hole-fill"],
        "positive_layout_equality_claims":0});
    write_record(&root.join("oracle/layout-coverage.json"), &layout)?;
    records.insert(
        "oracle/layout-coverage.json".into(),
        file_sha(&root.join("oracle/layout-coverage.json"))?,
    );
    let realization = Realization {
        schema: "diff-dirs.fixture-realization/v1".into(),
        root: root.into(),
        kernel: fs::read_to_string("/proc/sys/kernel/osrelease")?.trim().into(),
        filesystem_type: filesystem_type(root)?,
        mountinfo: mountinfo(root)?,
        sync_policy: "sync_all on written files; syncfs before verification/layout capture; no mount/cache changes".into(),
        layout_oracle: "not-assessed".into(),
        capabilities,
        inventories,
        mutation_counts: histogram(plan, &all_journal),
        source_before,
        source_after,
        fingerprints: fingerprints.clone(),
        setup_ns,
        verification_ns: verification_start.elapsed().as_nanos(),
    };
    write_record(&root.join("realization.json"), &realization)?;
    for name in ["plan.json", "realization.json", "mutations.jsonl", ".owned"] {
        records.insert(name.into(), file_sha(&root.join(name))?);
    }
    let ready = Ready {
        schema: READY_SCHEMA.into(),
        state: "ready".into(),
        root: root.into(),
        plan_sha256: plan.identity()?,
        records,
        fingerprints,
        requested_mutations: applied + skipped_count,
        applied_mutations: applied,
        skipped_mutations: skipped_count,
    };
    validate_journal(plan, &all_journal, &ready)?;
    *stage = "ready-publication";
    write_record(&root.join("fixture.json"), &ready)?;
    fs::set_permissions(root.join("fixture.json"), fs::Permissions::from_mode(0o444))?;
    File::open(root.join("fixture.json"))?.sync_all()?;
    File::open(root)?.sync_all()?;
    Ok(ready)
}

fn append_journal(file: &mut BufWriter<File>, row: &JournalRow) -> Result<()> {
    file.write_all(&canonical(row)?)?;
    file.flush()?;
    file.get_ref().sync_data()?;
    Ok(())
}

fn create_entries(root: &Path, entries: &BTreeMap<String, Expected>) -> Result<()> {
    for (relative, value) in entries {
        if relative.is_empty() {
            continue;
        }
        let path = root.join(relative);
        match &value.entry.entry {
            EntryKind::Directory => fs::create_dir(path)?,
            EntryKind::Link { target } => symlink(target, path)?,
            EntryKind::File { .. } => write_recipe(&path, value, false)?,
        }
    }
    Ok(())
}

fn write_recipe(path: &Path, expected: &Expected, dense: bool) -> Result<()> {
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(path)?;
    let size = expected
        .entry
        .size()
        .ok_or("write_recipe requires regular file")?;
    file.set_len(size)?;
    let ranges = if dense {
        if size == 0 {
            Vec::new()
        } else {
            vec![Range {
                offset: 0,
                length: size,
            }]
        }
    } else {
        expected.entry.payload().unwrap().written.clone()
    };
    let mut buffer = vec![0; BUFFER_BYTES];
    for range in ranges {
        let mut offset = range.offset;
        let end = range.end().ok_or("write range overflow")?;
        while offset < end {
            let count = (end - offset).min(BUFFER_BYTES as u64) as usize;
            expected.render(offset, &mut buffer[..count])?;
            file.write_all_at(&buffer[..count], offset)?;
            offset += count as u64;
        }
    }
    file.sync_all()?;
    Ok(())
}

fn apply(
    destination: &Path,
    root: &Path,
    mutation: &Mutation,
    source: &BTreeMap<String, Expected>,
) -> Result<()> {
    let path = destination.join(&mutation.path);
    match &mutation.op {
        Operation::Remove => {
            if fs::symlink_metadata(&path)?.is_dir() {
                fs::remove_dir_all(path)?;
            } else {
                fs::remove_file(path)?;
            }
        }
        Operation::Rename { to } => fs::rename(path, destination.join(to))?,
        Operation::TypeToLink { target } | Operation::LinkTarget { target } => {
            fs::remove_file(&path)?;
            symlink(target, &path)?;
        }
        Operation::Add { entry } => write_recipe(
            &path,
            &Expected {
                entry: entry.clone(),
                patches: Vec::new(),
            },
            false,
        )?,
        Operation::Mtime { .. } | Operation::Mode { .. } => {} // Applied by exact metadata normalization.
        Operation::EqualIndependent => {
            let old = fs::symlink_metadata(&path)?;
            let new = root.join("staging").join(&mutation.id);
            write_recipe(
                &new,
                source
                    .get(&mutation.path)
                    .ok_or("missing independent recipe")?,
                true,
            )?;
            let new_meta = fs::symlink_metadata(&new)?;
            if (old.dev(), old.ino()) == (new_meta.dev(), new_meta.ino()) {
                return Err("independent replacement reused live inode".into());
            }
            fs::rename(new, path)?;
        }
        op => {
            let file = OpenOptions::new()
                .read(true)
                .write(true)
                .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC)
                .open(&path)?;
            if !file.metadata()?.is_file() {
                return Err("mutation object is not regular".into());
            }
            match op {
                Operation::Xor { offset, mask } => {
                    let mut byte = [0];
                    file.read_exact_at(&mut byte, *offset)?;
                    byte[0] ^= mask;
                    file.write_all_at(&byte, *offset)?;
                }
                Operation::Resize {
                    new_size,
                    append_byte,
                } => {
                    let old = file.metadata()?.len();
                    file.set_len(*new_size)?;
                    let bytes = vec![*append_byte; BUFFER_BYTES];
                    let mut at = old;
                    while at < *new_size {
                        let count = (*new_size - at).min(BUFFER_BYTES as u64) as usize;
                        file.write_all_at(&bytes[..count], at)?;
                        at += count as u64;
                    }
                }
                Operation::Cow { range, xor } => {
                    let expected = source.get(&mutation.path).ok_or("missing CoW recipe")?;
                    let mut buffer = vec![0; BUFFER_BYTES];
                    let mut at = range.offset;
                    let end = range.end().ok_or("CoW range overflow")?;
                    while at < end {
                        let count = (end - at).min(BUFFER_BYTES as u64) as usize;
                        expected.render(at, &mut buffer[..count])?;
                        if let Some((offset, mask)) = xor
                            && *offset >= at
                            && *offset - at < count as u64
                        {
                            buffer[(*offset - at) as usize] ^= mask;
                        }
                        file.write_all_at(&buffer[..count], at)?;
                        at += count as u64;
                    }
                }
                Operation::HolePunch { range } => punch_hole(&file, *range)?,
                Operation::HoleFill { range } => {
                    let zeros = vec![0; BUFFER_BYTES];
                    let mut at = range.offset;
                    let end = range.end().ok_or("hole fill range overflow")?;
                    while at < end {
                        let count = (end - at).min(BUFFER_BYTES as u64) as usize;
                        file.write_all_at(&zeros[..count], at)?;
                        at += count as u64;
                    }
                }
                _ => unreachable!(),
            }
            file.sync_all()?;
        }
    }
    Ok(())
}

fn normalize(
    root: &Path,
    expected: &BTreeMap<String, Expected>,
    policy: OptionalPolicy,
    capabilities: &mut Vec<Capability>,
) -> Result<bool> {
    let mut entries: Vec<_> = expected.values().collect();
    entries.sort_by_key(|e| {
        (
            std::cmp::Reverse(crate::plan::depth(&e.entry.path)),
            &e.entry.path,
        )
    });
    let mut ignored_link = false;
    for value in entries {
        let path = root.join(&value.entry.path);
        let link = matches!(value.entry.entry, EntryKind::Link { .. });
        if !link {
            fs::set_permissions(&path, fs::Permissions::from_mode(value.entry.mode))?;
        }
        if let Err(error) = set_mtime(&path, value.entry.mtime_seconds) {
            if link && policy == OptionalPolicy::AllowUnsupported && unsupported(&error) {
                ignored_link = true;
                capabilities.push(Capability {
                    name: "symlink-mtime".into(),
                    status: "unsupported".into(),
                    detail: format!("{}: {error}", path.display()),
                });
            } else {
                return Err(error.into());
            }
        }
    }
    if !ignored_link {
        capabilities.push(Capability {
            name: "symlink-mtime".into(),
            status: "available".into(),
            detail: root.display().to_string(),
        });
    }
    Ok(ignored_link)
}

fn set_mtime(path: &Path, seconds: i64) -> std::io::Result<()> {
    let path = CString::new(path.as_os_str().as_bytes())?;
    // Do not normalize atime. It is an environmental observation, not recipe identity.
    let times = [
        libc::timespec {
            tv_sec: 0,
            tv_nsec: libc::UTIME_OMIT,
        },
        libc::timespec {
            tv_sec: seconds as libc::time_t,
            tv_nsec: 0,
        },
    ];
    // SAFETY: valid terminated path and two initialized timespec values; no-follow.
    if unsafe {
        libc::utimensat(
            libc::AT_FDCWD,
            path.as_ptr(),
            times.as_ptr(),
            libc::AT_SYMLINK_NOFOLLOW,
        )
    } != 0
    {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

fn punch_hole(file: &File, range: Range) -> std::io::Result<()> {
    let offset = libc::off_t::try_from(range.offset)
        .map_err(|_| std::io::Error::other("hole offset overflow"))?;
    let length = libc::off_t::try_from(range.length)
        .map_err(|_| std::io::Error::other("hole length overflow"))?;
    // SAFETY: borrowed live descriptor, checked bounded offsets, no memory pointers.
    if unsafe {
        libc::fallocate(
            file.as_raw_fd(),
            libc::FALLOC_FL_PUNCH_HOLE | libc::FALLOC_FL_KEEP_SIZE,
            offset,
            length,
        )
    } != 0
    {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}
fn unsupported(error: &std::io::Error) -> bool {
    matches!(
        error.raw_os_error(),
        Some(libc::EOPNOTSUPP | libc::ENOSYS | libc::EINVAL)
    )
}
fn sync_filesystem(path: &Path) -> Result<()> {
    let file = File::open(path)?;
    // SAFETY: a valid borrowed directory descriptor, no memory pointers.
    if unsafe { libc::syncfs(file.as_raw_fd()) } != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(())
}

fn filesystem_type(path: &Path) -> Result<String> {
    let file = File::open(path)?;
    let mut stat = std::mem::MaybeUninit::<libc::statfs>::uninit();
    // SAFETY: output points to adequate statfs storage; descriptor is live.
    if unsafe { libc::fstatfs(file.as_raw_fd(), stat.as_mut_ptr()) } != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    // SAFETY: successful fstatfs initialized the output.
    Ok(format!("0x{:x}", unsafe { stat.assume_init() }.f_type))
}
fn mountinfo(root: &Path) -> Result<Option<String>> {
    let data = fs::read_to_string("/proc/self/mountinfo")?;
    Ok(data
        .lines()
        .filter(|line| {
            line.split_whitespace()
                .nth(4)
                .is_some_and(|mount| root.starts_with(mount))
        })
        .max_by_key(|line| line.split_whitespace().nth(4).unwrap().len())
        .map(str::to_owned))
}
fn file_sha(path: &Path) -> Result<String> {
    diff_dirs_perf_runner::artifacts::sha256(path)
}

fn validate_journal(
    plan: &Plan,
    rows: &[JournalRow],
    ready: &Ready,
) -> Result<BTreeMap<String, BTreeSet<String>>> {
    let mut at = 0;
    let mut applied = 0;
    let mut skipped_count = 0;
    let mut skipped = BTreeMap::new();
    for d in &plan.destinations {
        let mut skip = BTreeSet::new();
        for m in &d.mutations {
            let requested = rows.get(at).ok_or("missing requested journal row")?;
            let completed = rows.get(at + 1).ok_or("missing completed journal row")?;
            for row in [requested, completed] {
                if row.destination != d.id
                    || row.mutation_id != m.id
                    || row.class != m.class
                    || row.path != m.path
                    || row.affected_entries != m.affected_entries
                    || row.requested_write_bytes != m.write_bytes
                {
                    return Err("journal/plan mismatch".into());
                }
            }
            if requested.status != "requested" {
                return Err("journal request ordering mismatch".into());
            }
            match completed.status.as_str() {
                "applied" => applied += 1,
                "skipped"
                    if plan.spec.optional_policy == OptionalPolicy::AllowUnsupported
                        && m.class == MutationClass::HolePunch =>
                {
                    skip.insert(m.id.clone());
                    skipped_count += 1;
                }
                _ => return Err("invalid completed journal status/capability skip".into()),
            }
            at += 2;
        }
        skipped.insert(d.id.clone(), skip);
    }
    if at != rows.len()
        || applied != ready.applied_mutations
        || skipped_count != ready.skipped_mutations
        || applied + skipped_count != ready.requested_mutations
    {
        return Err("journal totals mismatch".into());
    }
    Ok(skipped)
}

fn histogram(
    plan: &Plan,
    rows: &[JournalRow],
) -> BTreeMap<String, BTreeMap<MutationClass, ClassCounts>> {
    let mut result: BTreeMap<_, BTreeMap<_, _>> = plan
        .destinations
        .iter()
        .map(|d| {
            (
                d.id.clone(),
                MutationClass::ALL
                    .into_iter()
                    .map(|c| (c, ClassCounts::default()))
                    .collect(),
            )
        })
        .collect();
    for row in rows {
        let counts = result
            .get_mut(&row.destination)
            .unwrap()
            .get_mut(&row.class)
            .unwrap();
        match row.status.as_str() {
            "requested" => {
                counts.requested += 1;
                counts.affected_entries += row.affected_entries;
                counts.requested_write_bytes += row.requested_write_bytes;
            }
            "applied" => {
                counts.applied += 1;
                counts.applied_write_bytes += row.requested_write_bytes;
            }
            "skipped" => counts.skipped += 1,
            _ => {}
        }
    }
    result
}

/// Full read-only validation of the bound ready fixture, not just digest parity.
/// Includes exact planned bytes and direct source/target oracle regeneration.
pub fn verify(root: &Path) -> Result<Ready> {
    if !fs::symlink_metadata(root)?.is_dir() {
        return Err("fixture root must be a real directory".into());
    }
    let root = fs::canonicalize(root)?;
    let ready: Ready = serde_json::from_slice(&fs::read(root.join("fixture.json"))?)?;
    if ready.schema != READY_SCHEMA
        || ready.state != "ready"
        || ready.root != root
        || fs::read_to_string(root.join(".owned"))? != MARKER
        || root.join("failure.json").try_exists()?
    {
        return Err("fixture identity/state mismatch".into());
    }
    if fs::metadata(root.join("fixture.json"))?.mode() & 0o222 != 0 {
        return Err("ready manifest must be read-only".into());
    }
    for (path, hash) in &ready.records {
        if path.starts_with('/')
            || path.split('/').any(|c| c == "." || c == "..")
            || !fs::symlink_metadata(root.join(path))?.is_file()
            || file_sha(&root.join(path))? != *hash
        {
            return Err("fixture record changed/unsafe".into());
        }
    }
    let plan = Plan::read(&root.join("plan.json"))?;
    if plan.identity()? != ready.plan_sha256 {
        return Err("plan identity mismatch".into());
    }
    let realization: Realization =
        serde_json::from_slice(&fs::read(root.join("realization.json"))?)?;
    if realization.schema != "diff-dirs.fixture-realization/v1"
        || realization.root != root
        || realization.fingerprints != ready.fingerprints
        || realization.source_before != realization.source_after
    {
        return Err("realization identity mismatch".into());
    }
    let rows: Vec<JournalRow> = fs::read_to_string(root.join("mutations.jsonl"))?
        .lines()
        .map(serde_json::from_str)
        .collect::<std::result::Result<_, _>>()?;
    let skipped = validate_journal(&plan, &rows, &ready)?;
    if histogram(&plan, &rows) != realization.mutation_counts {
        return Err("realized mutation histogram mismatch".into());
    }
    let ignore_links = realization
        .capabilities
        .iter()
        .any(|c| c.name == "symlink-mtime" && c.status == "unsupported");
    let mut expected_trees = BTreeSet::from(["source".to_string()]);
    oracle::verify_tree(
        &root.join("source"),
        &oracle::source_entries(&plan.entries),
        ignore_links,
    )?;
    for d in &plan.destinations {
        let path = format!("destinations/{}", d.id);
        expected_trees.insert(path.clone());
        oracle::verify_tree(
            &root.join(&path),
            &oracle::expected_entries(&plan.entries, d, &skipped[&d.id])?,
            ignore_links,
        )?;
        let actual_rows = oracle::reference_rows(&root.join("source"), &root.join(path), d)?;
        let stored_rows: Vec<oracle::ReferenceRow> =
            fs::read_to_string(root.join("oracle").join(format!("{}.jsonl", d.id)))?
                .lines()
                .map(serde_json::from_str)
                .collect::<std::result::Result<_, _>>()?;
        if actual_rows != stored_rows {
            return Err("independent reference coordinates/verdicts changed".into());
        }
    }
    if ready.fingerprints.keys().cloned().collect::<BTreeSet<_>>() != expected_trees {
        return Err("missing/extra tree binding".into());
    }
    for (path, hash) in &ready.fingerprints {
        if tree(&root.join(path), true, true)? != *hash {
            return Err(format!("fixture tree changed, including inode/stat/bytes: {path}").into());
        }
    }
    // Records are created only by this package, but explicitly require the essential
    // names so removing entries from a hand-edited manifest cannot relax validation.
    for path in [
        "plan.json",
        "realization.json",
        "mutations.jsonl",
        ".owned",
        "oracle/layout-coverage.json",
    ] {
        if !ready.records.contains_key(path) {
            return Err("missing required record binding".into());
        }
    }
    for d in &plan.destinations {
        if !ready
            .records
            .contains_key(&format!("oracle/{}.jsonl", d.id))
        {
            return Err("missing oracle binding".into());
        }
    }
    Ok(ready)
}
