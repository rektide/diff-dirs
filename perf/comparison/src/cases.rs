//! Untimed Criterion case selection from a verified realization, not source sizes
//! alone. This module is not a comparator: exact fixture references establish the
//! intended relation and production inspection must independently return it.
use crate::{
    Result,
    inspect::{Outcome, Verdict},
};
use diff_dirs_perf_fixture::{Plan, mutation::Operation, oracle::ReferenceRow, spec::MutationClass};
use serde::Serialize;
use std::{collections::BTreeMap, fs, path::Path};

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

/// Caller must first verify the Ready fixture, including its exact byte recipes.
pub fn select(root: &Path, plan: &Plan) -> Result<Selection> {
    let mut rows = BTreeMap::new();
    for d in &plan.destinations {
        for line in fs::read_to_string(root.join(format!("oracle/{}.jsonl", d.id)))?.lines() {
            let row: ReferenceRow = serde_json::from_str(line)?;
            if row.destination != d.id || rows.insert((d.id.clone(), row.path.clone()), row).is_some() {
                return Err("invalid Criterion reference coordinate".into());
            }
        }
    }
    let compatible = |id: &str, path: &str| -> Result<Option<(u64, u64)>> {
        let Some(row) = rows.get(&(id.to_string(), path.to_string())) else {
            return Ok(None);
        };
        if row.source_kind.as_deref() != Some("file") || row.target_kind.as_deref() != Some("file") || row.size_equal != Some(true) {
            return Ok(None);
        }
        let mut parent = diff_dirs_perf_fixture::plan::parent(path);
        while !parent.is_empty() {
            if !rows
                .get(&(id.to_string(), parent.to_string()))
                .is_some_and(|r| r.source_kind.as_deref() == Some("directory") && r.target_kind.as_deref() == Some("directory"))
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
                if !e.size().is_some_and(|s| size.map_or(s > 65536, |n| s == n)) || rows[&(d.id.clone(), e.path.clone())].bytes_equal != Some(true) {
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
                let Operation::Xor { offset, mask } = m.op else { continue };
                let in_region = match class {
                    MutationClass::BytesEarly => offset < 16384,
                    MutationClass::BytesBetweenPrefixes => (16384..32768).contains(&offset),
                    MutationClass::BytesLate => offset > 32768,
                    _ => unreachable!(),
                };
                let Some(row) = rows.get(&(d.id.clone(), m.path.clone())) else { continue };
                if m.class != class || mask == 0 || !in_region || row.bytes_equal != Some(false) || !row.mutation_classes.contains(&class) {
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
            "Criterion case {} did not produce its promised {:?} regular-file relation",
            case.name, case.expected
        )
        .into());
    }
    Ok(())
}
