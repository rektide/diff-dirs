//! Predicate-specific mapping over fixture-owned exact bytes/stat/link and the
//! independent raw FIEMAP interval reference. No candidate comparator is called.
use crate::{
    Result,
    config::Inspection,
    inspect::{Outcome, Prepared, Verdict, visible},
    recipes::{HashMethod, Recipe, StatPredicate},
};
use diff_dirs_perf_fixture::{
    layout::{
        self, Relation, Scope,
        inventory::{FileEvidence, Inventory},
    },
    oracle::ReferenceRow,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

fn status(r: Relation) -> Verdict {
    match r {
        Relation::Equal | Relation::PrefixMatch { .. } => Verdict::Equal,
        Relation::Different { .. } => Verdict::Different,
        Relation::Unsupported { .. } => Verdict::Unsupported,
        Relation::Unresolved { .. } => Verdict::Unresolved,
    }
}
fn layout_expected(row: &ReferenceRow, method: HashMethod, maps: &Inventory) -> Result<Verdict> {
    let get = |key: &str| -> Result<&layout::Observation> {
        maps.files
            .get(key)
            .and_then(FileEvidence::observation)
            .ok_or_else(|| format!("uncertified reference evidence: {key}").into())
    };
    let a = get(&format!("source/{}", row.path))?;
    let b = get(&format!("destinations/{}/{}", row.destination, row.path))?;
    // Production must acquire a complete source/target map or digest before
    // comparing it. A pairwise early address difference cannot bypass an
    // unsupported suffix in those full controls.
    let assess = |scope| {
        for o in [a, b] {
            let v = status(layout::relation(o, o, scope));
            if v != Verdict::Equal {
                return v;
            }
        }
        status(layout::relation(a, b, scope))
    };
    if let HashMethod::Sampled { bytes } = method {
        let v = assess(Scope::Prefix { end: bytes });
        if v != Verdict::Equal {
            return Ok(v);
        }
    }
    Ok(assess(Scope::Full))
}
fn predicate(row: &ReferenceRow, p: &Prepared, maps: Option<&Inventory>) -> Result<Verdict> {
    let r = &p.spec.recipe;
    if row.source_kind.as_deref() == Some("link") {
        return Ok(if row.link_equal.ok_or("missing literal-link oracle")? {
            Verdict::Equal
        } else {
            Verdict::Different
        });
    }
    if stat_rejects(row, r) {
        return Ok(Verdict::Different);
    }
    if let Some(method) = r.layout {
        let v = layout_expected(
            row,
            method,
            maps.ok_or("layout recipe needs independent maps")?,
        )?;
        if v != Verdict::Equal {
            return Ok(v);
        }
    }
    if r.content.is_some() && row.bytes_equal != Some(true) {
        return Ok(Verdict::Different);
    }
    Ok(Verdict::Equal)
}
fn stat_rejects(row: &ReferenceRow, r: &Recipe) -> bool {
    (r.stat.is_some() || r.content.is_some() || r.layout.is_some()) && row.size_equal != Some(true)
        || matches!(
            r.stat,
            Some(StatPredicate::SizeMtime | StatPredicate::SizeMtimeMode)
        ) && row.mtime_equal != Some(true)
        || r.stat == Some(StatPredicate::SizeMtimeMode) && row.mode_equal != Some(true)
}

/// Reassess only predicates actually supplied by historical independent evidence.
/// Exact logical bytes and literal-link targets are not recreated from metadata.
/// Their original validated verdicts remain bound to the retained child stdout.
pub fn validate_retained_predicates(
    p: &Prepared,
    maps: Option<&Inventory>,
    actual: &[Outcome],
) -> Result<()> {
    for a in actual
        .iter()
        .filter(|a| a.selected && a.source == "file" && a.target.as_deref() == Some("file"))
    {
        let row = &p.reference[&(a.destination.clone(), a.path.clone())];
        let wanted = if stat_rejects(row, &p.spec.recipe) {
            Some(Verdict::Different)
        } else if let Some(method) = p.spec.recipe.layout {
            let v = layout_expected(
                row,
                method,
                maps.ok_or("missing retained independent layout predicate evidence")?,
            )?;
            (v != Verdict::Equal || p.spec.recipe.content.is_none()).then_some(v)
        } else {
            p.spec.recipe.content.is_none().then_some(Verdict::Equal)
        };
        if wanted.is_some_and(|v| v != a.verdict) {
            return Err(
                "retained outcome disagrees with independent metadata/layout predicate".into(),
            );
        }
    }
    Ok(())
}

pub fn expected(p: &Prepared, maps: Option<&Inventory>) -> Result<Vec<Outcome>> {
    let mut out = coordinates(p);
    for o in &mut out {
        let row = &p.reference[&(o.destination.clone(), o.path.clone())];
        if o.selected
            && row.source_kind == row.target_kind
            && matches!(row.source_kind.as_deref(), Some("file" | "link"))
        {
            o.verdict = predicate(row, p, maps)?;
        }
    }
    Ok(out)
}
fn coordinates(p: &Prepared) -> Vec<Outcome> {
    let mut out = Vec::new();
    for ((id, path), row) in &p.reference {
        if path.is_empty()
            || !visible(&p.reference, id, path, &p.spec)
            || p.spec.inspection == Inspection::Declared && !p.declared_contains(id, path)
        {
            continue;
        }
        let declared = p.spec.inspection == Inspection::Declared;
        let paired_dir = row.source_kind.as_deref() == Some("directory")
            && row.target_kind.as_deref() == Some("directory");
        let compatible = row.source_kind.as_ref() == row.target_kind.as_ref()
            && matches!(row.source_kind.as_deref(), Some("file" | "link"));
        let selected = p.selected(path);
        let verdict = if !selected && !paired_dir || declared && !compatible {
            Verdict::NotAssessed
        } else if paired_dir {
            Verdict::Equal
        } else if !compatible {
            Verdict::Different
        } else {
            Verdict::NotAssessed // Filled only by the independent predicate oracle.
        };
        out.push(Outcome {
            destination: id.clone(),
            path: path.clone(),
            source: row
                .source_kind
                .clone()
                .unwrap_or_else(|| if declared { "not-requested" } else { "absent" }.into()),
            target: row.target_kind.clone(),
            verdict,
            code: None,
            selected,
            opaque: (row.source_kind.as_deref() == Some("directory")
                || row.target_kind.as_deref() == Some("directory"))
                && !paired_dir,
        });
    }
    out
}

pub fn validate_coordinates(p: &Prepared, actual: &[Outcome]) -> Result<()> {
    let mut observed = BTreeMap::new();
    for a in actual {
        if observed
            .insert((a.destination.clone(), a.path.clone()), a)
            .is_some()
        {
            return Err("duplicate outcome coordinate".into());
        }
    }
    for e in coordinates(p) {
        let a = observed
            .remove(&(e.destination.clone(), e.path.clone()))
            .ok_or("missing outcome coordinate")?;
        let leaf = e.selected
            && e.source == e.target.as_deref().unwrap_or("")
            && matches!(e.source.as_str(), "file" | "link");
        if e.source != a.source
            || e.target != a.target
            || e.selected != a.selected
            || e.opaque != a.opaque
            || (if leaf {
                a.verdict == Verdict::NotAssessed
            } else {
                a.verdict != e.verdict
            })
            || matches!(a.verdict, Verdict::Unsupported | Verdict::Unresolved) != a.code.is_some()
        {
            return Err("outcome shape/coverage differs from retained realization".into());
        }
    }
    if !observed.is_empty() {
        return Err("extra outcome coordinate".into());
    }
    Ok(())
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Validation {
    pub valid: bool,
    pub coordinates: usize,
    pub selected: usize,
    pub confusion: BTreeMap<String, u64>,
    pub mutation_classes: BTreeMap<String, BTreeMap<String, u64>>,
    pub mismatches: Vec<String>,
}
pub fn validate(p: &Prepared, maps: Option<&Inventory>, actual: &[Outcome]) -> Result<Validation> {
    let expected = expected(p, maps)?;
    validate_expected(p, &expected, actual)
}

/// Check each replay against the same precomputed independent predicate oracle.
pub(crate) fn validate_expected(
    p: &Prepared,
    expected: &[Outcome],
    actual: &[Outcome],
) -> Result<Validation> {
    let mut observed = BTreeMap::new();
    for a in actual {
        if observed
            .insert((a.destination.clone(), a.path.clone()), a)
            .is_some()
        {
            return Err("duplicate candidate outcome coordinate".into());
        }
    }
    let mut v = Validation {
        valid: true,
        coordinates: expected.len(),
        selected: 0,
        confusion: BTreeMap::new(),
        mutation_classes: BTreeMap::new(),
        mismatches: Vec::new(),
    };
    for e in expected {
        v.selected += usize::from(e.selected);
        let key = (e.destination.clone(), e.path.clone());
        let Some(a) = observed.remove(&key) else {
            v.mismatches
                .push(format!("missing {}/{}", e.destination, e.path));
            continue;
        };
        *v.confusion
            .entry(format!("{:?}/{:?}", e.verdict, a.verdict))
            .or_default() += 1;
        for class in &p.reference[&key].mutation_classes {
            *v.mutation_classes
                .entry(format!("{class:?}"))
                .or_default()
                .entry(format!("{:?}", a.verdict))
                .or_default() += 1;
        }
        if e.source != a.source
            || e.target != a.target
            || e.verdict != a.verdict
            || e.selected != a.selected
            || e.opaque != a.opaque
            || matches!(a.verdict, Verdict::Unsupported | Verdict::Unresolved) != a.code.is_some()
        {
            v.mismatches.push(format!(
                "{}/{} expected {e:?}, actual {a:?}",
                e.destination, e.path
            ));
        }
    }
    for ((id, path), _) in observed {
        v.mismatches.push(format!("extra {id}/{path}"));
    }
    v.valid = v.mismatches.is_empty();
    Ok(v)
}

/// Only selected regular objects (plus participating source/targets) determine
/// layout ratio certification. Any detected global change is handled separately.
pub fn required_layout_keys(p: &Prepared) -> Vec<String> {
    let mut out = std::collections::BTreeSet::new();
    for ((id, path), r) in &p.reference {
        if !p.selected(path)
            || !visible(&p.reference, id, path, &p.spec)
            || p.spec.inspection == Inspection::Declared && !p.declared_contains(id, path)
        {
            continue;
        }
        if r.source_kind.as_deref() == Some("file") && r.target_kind.as_deref() == Some("file") {
            out.insert(format!("source/{path}"));
            out.insert(format!("destinations/{id}/{path}"));
        }
    }
    out.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use diff_dirs_perf_fixture::layout::*;
    #[test]
    fn sampled_early_difference_is_distinct_from_full_unsupported_suffix() {
        let binding = ObjectBinding {
            domain: Domain {
                boot_id: "boot".into(),
                unique_mount_id: 1,
                filesystem_id: [1; 16],
                sector_size: 4096,
            },
            subvolume_id: 5,
            subvolume_uuid: [2; 16],
            inode: 1,
            device: 1,
            size: 8192,
            mode: 0o644,
            mtime_seconds: 1,
            mtime_nanoseconds: 0,
            ctime_seconds: 1,
            ctime_nanoseconds: 0,
        };
        let observation = |path: &str, physical| Observation {
            schema: OBSERVATION_SCHEMA.into(),
            profile: PROFILE.into(),
            path: path.into(),
            scope: Scope::Full,
            limits: Limits::default(),
            filesystem_type: Some(0x9123683e),
            size: Some(8192),
            before: Some(binding.clone()),
            after: Some(binding.clone()),
            coverage_end: 8192,
            terminal: None,
            pages: vec![RawPage {
                start: 0,
                length: 8192,
                input_flags: SYNC,
                output_flags: SYNC,
                capacity: 256,
                reported_extents: 2,
                extents: vec![
                    RawExtent {
                        logical: 0,
                        physical,
                        length: 4096,
                        flags: 0,
                    },
                    RawExtent {
                        logical: 4096,
                        physical: 65536,
                        length: 4096,
                        flags: ENCODED | LAST,
                    },
                ],
            }],
        };
        let mut files = BTreeMap::new();
        files.insert(
            "source/f".into(),
            FileEvidence::Observed {
                observation: Box::new(observation("source/f", 4096)),
            },
        );
        files.insert(
            "destinations/d0/f".into(),
            FileEvidence::Observed {
                observation: Box::new(observation("target/f", 32768)),
            },
        );
        let maps = Inventory {
            schema: inventory::INVENTORY_SCHEMA.into(),
            profile: PROFILE.into(),
            fixture_root: "/fixture".into(),
            ready_identity: "ready".into(),
            plan_sha256: "plan".into(),
            kernel: "kernel".into(),
            mount_namespace: "namespace".into(),
            options: inventory::Options::default(),
            coverage: inventory::coverage(&files, Scope::Full),
            files,
            references: vec![],
            acquisition_ns: 1,
        };
        let row: ReferenceRow = serde_json::from_value(
            serde_json::json!({"destination":"d0","path":"f","source_kind":"file","target_kind":"file","kind_equal":true,
            "size_equal":true,"mtime_equal":true,"mode_equal":true,"bytes_equal":true,"link_equal":null,"mutation_classes":[]}),
        )
        .unwrap();
        assert_eq!(
            layout_expected(&row, HashMethod::Full, &maps).unwrap(),
            Verdict::Unsupported
        );
        assert_eq!(
            layout_expected(&row, HashMethod::Exact, &maps).unwrap(),
            Verdict::Unsupported
        );
        assert_eq!(
            layout_expected(&row, HashMethod::Sampled { bytes: 4096 }, &maps).unwrap(),
            Verdict::Different
        );
        assert_eq!(
            layout_expected(&row, HashMethod::Sampled { bytes: 8192 }, &maps).unwrap(),
            Verdict::Unsupported
        );
    }
}
