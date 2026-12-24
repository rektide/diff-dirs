//! Shared Criterion/replay case selection from a verified realization, not source sizes
//! alone. This module is not a comparator: exact fixture references establish the
//! intended relation and production inspection must independently return it.
use crate::{
    Result,
    config::{Coverage, Inspection, RunSpec, SourceMode},
    inspect::{Outcome, Prepared, Verdict, visible},
    recipes::Recipe,
};
use diff_dirs_perf_fixture::{
    Plan, mutation::Operation, oracle::ReferenceRow, spec::MutationClass,
};
use serde::Serialize;
use std::{collections::BTreeMap, fs, path::Path};

pub const EXACT_GROUP: &str = "warm-file-exact-name-inspector";
pub const SAMPLED_16K: &str = "content-sampled-16k";
pub const EARLY_ID: &str = "warm-file-exact-name-inspector/content-sampled-16k/early";
pub const ENUMERATED_GROUP: &str = "inspector/fresh-enumerated-session/content-sampled-16k";
pub const ENUMERATED_CASES: [(&str, usize); 2] = [("serial", 0), ("width-4", 4)];

#[derive(Debug, Serialize)]
pub struct Case {
    pub name: String,
    pub destination: String,
    pub path: String,
    pub source_size: u64,
    pub target_size: u64,
    pub expected: Verdict,
    pub mutation_class: Option<MutationClass>,
    pub difference_offset: Option<u64>,
}
#[derive(Debug, Serialize)]
pub struct Selection {
    pub cases: Vec<Case>,
    pub skipped: Vec<String>,
}

pub fn exact_run(case: &Case, method: &str) -> Result<RunSpec> {
    Ok(RunSpec {
        recipe: Recipe::alias(method)?,
        inspection: Inspection::Declared,
        coverage: Coverage::Paths {
            paths: vec![case.path.clone()],
        },
        destination_ids: vec![case.destination.clone()],
        threads: 0,
        directory: String::new(),
        source_mode: SourceMode::Joined,
        max_outcomes: 10_000,
        max_outcome_bytes: 4 * 1024 * 1024,
    })
}

pub fn enumerated_run(threads: usize) -> Result<RunSpec> {
    Ok(RunSpec {
        recipe: Recipe::alias(SAMPLED_16K)?,
        inspection: Inspection::Enumerated,
        coverage: Coverage::Union,
        destination_ids: vec!["d0".into(), "d1".into()],
        threads,
        directory: String::new(),
        source_mode: SourceMode::Joined,
        max_outcomes: 10_000,
        max_outcome_bytes: 4 * 1024 * 1024,
    })
}

#[derive(Debug, Serialize)]
pub struct WideGroup<'a> {
    pub directory: &'a str,
    pub compatible_files_per_lane: Vec<usize>,
}

/// Require a paired, visible batch of at least 64 admitted regular-file names
/// in *each* lane (shared.rs `indexed_map`); two destinations do not multiply
/// per-lane width. This qualifies the input, not measured worker utilization.
pub fn wide_group(p: &Prepared) -> Option<WideGroup<'_>> {
    let mut groups = BTreeMap::<&str, BTreeMap<&str, usize>>::new();
    for ((id, path), row) in &p.reference {
        if row.source_kind.as_deref() == Some("file")
            && row.target_kind.as_deref() == Some("file")
            && p.selected(path)
            && visible(&p.reference, id, path, &p.spec)
        {
            *groups
                .entry(diff_dirs_perf_fixture::plan::parent(path))
                .or_default()
                .entry(id)
                .or_default() += 1;
        }
    }
    groups.into_iter().find_map(|(directory, lanes)| {
        let counts: Vec<_> = p
            .spec
            .destination_ids
            .iter()
            .map(|id| lanes.get(id.as_str()).copied().unwrap_or(0))
            .collect();
        counts.iter().all(|&n| n >= 64).then_some(WideGroup {
            directory,
            compatible_files_per_lane: counts,
        })
    })
}

pub const NO_WIDE_GROUP: &str = "enumerated case needs one paired directory with at least 64 compatible regular files in each of d0,d1";

pub fn resolve(id: &str, root: &Path, plan: &Plan) -> Result<(RunSpec, Option<Case>)> {
    if id == EARLY_ID {
        let case = select(root, plan)?
            .cases
            .into_iter()
            .find(|c| c.name == "early")
            .ok_or("fixture has no realized early case")?;
        return Ok((exact_run(&case, SAMPLED_16K)?, Some(case)));
    }
    if let Some((_, threads)) = ENUMERATED_CASES.iter().find(|(label, _)| {
        id.strip_prefix(ENUMERATED_GROUP)
            .and_then(|s| s.strip_prefix('/'))
            == Some(label)
    }) {
        return Ok((enumerated_run(*threads)?, None));
    }
    Err(format!("unknown profile case {id:?}; use --help for case IDs or supply --run").into())
}

/// Caller must first verify the Ready fixture, including its exact byte recipes.
pub fn select(root: &Path, plan: &Plan) -> Result<Selection> {
    let mut rows = BTreeMap::new();
    for d in &plan.destinations {
        for line in fs::read_to_string(root.join(format!("oracle/{}.jsonl", d.id)))?.lines() {
            let row: ReferenceRow = serde_json::from_str(line)?;
            if row.destination != d.id
                || rows.insert((d.id.clone(), row.path.clone()), row).is_some()
            {
                return Err("invalid Criterion reference coordinate".into());
            }
        }
    }
    let compatible = |id: &str, path: &str| -> Result<Option<(u64, u64)>> {
        let Some(row) = rows.get(&(id.to_string(), path.to_string())) else {
            return Ok(None);
        };
        if row.source_kind.as_deref() != Some("file")
            || row.target_kind.as_deref() != Some("file")
            || row.size_equal != Some(true)
        {
            return Ok(None);
        }
        let mut parent = diff_dirs_perf_fixture::plan::parent(path);
        while !parent.is_empty() {
            if !rows
                .get(&(id.to_string(), parent.to_string()))
                .is_some_and(|r| {
                    r.source_kind.as_deref() == Some("directory")
                        && r.target_kind.as_deref() == Some("directory")
                })
            {
                return Ok(None);
            }
            parent = diff_dirs_perf_fixture::plan::parent(parent);
        }
        let a = fs::symlink_metadata(root.join("source").join(path))?;
        let b = fs::symlink_metadata(root.join("destinations").join(id).join(path))?;
        Ok((a.is_file() && b.is_file() && a.len() == b.len()).then_some((a.len(), b.len())))
    };
    let mut selection = Selection {
        cases: Vec::new(),
        skipped: Vec::new(),
    };
    for (name, size) in [
        ("empty", Some(0)),
        ("short", Some(16383)),
        ("threshold16", Some(16384)),
        ("over16", Some(16385)),
        ("below32", Some(32767)),
        ("threshold32", Some(32768)),
        ("over32", Some(32769)),
        ("equal-long", None),
    ] {
        let mut found = None;
        'destinations: for d in &plan.destinations {
            for e in &plan.entries {
                if !e.size().is_some_and(|s| size.map_or(s > 65536, |n| s == n))
                    || rows[&(d.id.clone(), e.path.clone())].bytes_equal != Some(true)
                {
                    continue;
                }
                if let Some((source_size, target_size)) = compatible(&d.id, &e.path)? {
                    found = Some(Case {
                        name: name.into(),
                        destination: d.id.clone(),
                        path: e.path.clone(),
                        source_size,
                        target_size,
                        expected: Verdict::Equal,
                        mutation_class: None,
                        difference_offset: None,
                    });
                    break 'destinations;
                }
            }
        }
        match found {
            Some(case) => selection.cases.push(case),
            None => selection
                .skipped
                .push(format!("{name}: no realized equal compatible file with the requested length and paired route")),
        }
    }
    for (name, class) in [
        ("early", MutationClass::BytesEarly),
        ("middle", MutationClass::BytesBetweenPrefixes),
        ("late", MutationClass::BytesLate),
    ] {
        let mut found = None;
        'destinations: for d in &plan.destinations {
            for m in &d.mutations {
                let Operation::Xor { offset, mask } = m.op else {
                    continue;
                };
                let in_region = match class {
                    MutationClass::BytesEarly => offset < 16384,
                    MutationClass::BytesBetweenPrefixes => (16384..32768).contains(&offset),
                    MutationClass::BytesLate => offset > 32768,
                    _ => unreachable!(),
                };
                let Some(row) = rows.get(&(d.id.clone(), m.path.clone())) else {
                    continue;
                };
                if m.class != class
                    || mask == 0
                    || !in_region
                    || row.bytes_equal != Some(false)
                    || !row.mutation_classes.contains(&class)
                {
                    continue;
                }
                if let Some((source_size, target_size)) = compatible(&d.id, &m.path)?
                    && offset < source_size
                {
                    found = Some(Case {
                        name: name.into(),
                        destination: d.id.clone(),
                        path: m.path.clone(),
                        source_size,
                        target_size,
                        expected: Verdict::Different,
                        mutation_class: Some(class),
                        difference_offset: Some(offset),
                    });
                    break 'destinations;
                }
            }
        }
        match found {
            Some(case) => selection.cases.push(case),
            None => selection.skipped.push(format!(
                "{name}: no realized preserved-length byte mismatch in the requested prefix region/class"
            )),
        }
    }
    Ok(selection)
}

pub fn validate(case: &Case, outcomes: &[Outcome]) -> Result<()> {
    let selected = outcomes.iter().filter(|o| o.selected).collect::<Vec<_>>();
    if selected.len() != 1
        || selected[0].destination != case.destination
        || selected[0].path != case.path
        || selected[0].source != "file"
        || selected[0].target.as_deref() != Some("file")
        || selected[0].opaque
        || selected[0].verdict != case.expected
    {
        return Err(format!(
            "exact-name case {} did not produce its promised {:?} regular-file relation",
            case.name, case.expected
        )
        .into());
    }
    Ok(())
}
