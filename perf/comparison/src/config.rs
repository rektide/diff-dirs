use crate::{
    Result,
    recipes::{Recipe, RecipeInput},
};
use diff_dirs_perf_fixture::{canonical, sha256, spec::valid_component};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub const MATRIX_SCHEMA: &str = "diff-dirs.comparison-matrix/v1";
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Inspection {
    Immediate,
    Enumerated,
    Declared,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum SourceMode {
    Joined,
    SeparateSessions,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Coverage {
    Union,
    Paths { paths: Vec<String> },
    SupportedLayout,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Regime {
    Preverified,
    WarmRepeat,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Measurement {
    Timing,
    Diagnostic,
}
pub fn measurement() -> Measurement {
    if cfg!(feature = "phase-diagnostics") {
        Measurement::Diagnostic
    } else {
        Measurement::Timing
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct RunSpec {
    pub recipe: Recipe,
    pub inspection: Inspection,
    pub directory: String,
    pub destination_ids: Vec<String>,
    pub source_mode: SourceMode,
    pub coverage: Coverage,
    pub threads: usize,
    pub max_outcomes: usize,
    pub max_outcome_bytes: usize,
}
pub fn relative(path: &str) -> bool {
    path.is_empty() || path.split('/').all(valid_component)
}
impl RunSpec {
    pub fn validate(&self) -> Result<()> {
        self.recipe.core()?;
        let ids: BTreeSet<_> = self.destination_ids.iter().collect();
        if ids.is_empty()
            || ids.len() != self.destination_ids.len()
            || ids.iter().any(|id| !valid_component(id))
        {
            return Err("destination IDs must be nonempty, distinct, safe stable IDs".into());
        }
        if !relative(&self.directory)
            || self.inspection != Inspection::Immediate && !self.directory.is_empty()
        {
            return Err(
                "directory must be a safe relative path and is only valid for immediate inspection"
                    .into(),
            );
        }
        if self.threads > 256
            || self.max_outcomes == 0
            || self.max_outcomes > 10_000_000
            || self.max_outcome_bytes == 0
            || self.max_outcome_bytes > 1024 * 1024 * 1024
        {
            return Err("invalid thread/outcome resource bounds".into());
        }
        match &self.coverage {
            Coverage::Paths { paths }
                if paths.is_empty()
                    || paths.iter().any(|p| p.is_empty() || !relative(p))
                    || paths.windows(2).any(|w| w[0] >= w[1]) =>
            {
                return Err(
                    "sparse paths must be nonempty sorted distinct safe relative coordinates"
                        .into(),
                );
            }
            Coverage::SupportedLayout if self.recipe.layout.is_none() => {
                return Err("supported-layout coverage requires a layout recipe".into());
            }
            _ => (),
        }
        Ok(())
    }
    pub fn identity(&self) -> Result<String> {
        self.validate()?;
        Ok(sha256(&canonical(self)?))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ControlSpec {
    pub id: String,
    pub recipe: RecipeInput,
    pub source_mode: SourceMode,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cell {
    pub id: String,
    pub inspection: Inspection,
    pub directory: String,
    pub destination_ids: Vec<String>,
    pub coverage: Coverage,
    pub threads: usize,
    pub max_outcomes: usize,
    pub max_outcome_bytes: usize,
    pub homogeneous: bool,
    pub baseline: String,
    pub controls: Vec<ControlSpec>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Matrix {
    pub schema: String,
    pub cells: Vec<Cell>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ResolvedCell {
    pub id: String,
    pub homogeneous: bool,
    pub controls: Vec<(String, RunSpec)>,
}
impl Matrix {
    pub fn resolve(&self) -> Result<Vec<ResolvedCell>> {
        if self.schema != MATRIX_SCHEMA || self.cells.is_empty() {
            return Err("unsupported/empty matrix".into());
        }
        let mut ids = BTreeSet::new();
        let mut out = Vec::new();
        for c in &self.cells {
            if !valid_component(&c.id) || !ids.insert(&c.id) || c.controls.is_empty() {
                return Err("invalid/duplicate/empty matrix cell".into());
            }
            let mut labels = BTreeSet::new();
            let mut controls = Vec::new();
            for control in &c.controls {
                if !valid_component(&control.id) || !labels.insert(&control.id) {
                    return Err("invalid/duplicate control ID".into());
                }
                let spec = RunSpec {
                    recipe: control.recipe.resolve()?,
                    inspection: c.inspection,
                    directory: c.directory.clone(),
                    destination_ids: c.destination_ids.clone(),
                    source_mode: control.source_mode,
                    coverage: c.coverage.clone(),
                    threads: c.threads,
                    max_outcomes: c.max_outcomes,
                    max_outcome_bytes: c.max_outcome_bytes,
                };
                spec.validate()?;
                controls.push((control.id.clone(), spec));
            }
            let baseline = controls
                .iter()
                .position(|(id, _)| *id == c.baseline)
                .ok_or("missing baseline control")?;
            controls.swap(0, baseline);
            // Weaker stat predicates are intentionally isolated cells, not fast content controls.
            if controls
                .iter()
                .any(|(_, s)| s.recipe.predicate() != controls[0].1.recipe.predicate())
            {
                return Err("cell controls must select the same predicate (stat baselines need separate cells)".into());
            }
            out.push(ResolvedCell {
                id: c.id.clone(),
                homogeneous: c.homogeneous,
                controls,
            });
        }
        Ok(out)
    }
}
