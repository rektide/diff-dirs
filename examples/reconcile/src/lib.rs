//! Application-owned fresh-process transport consumer of `SyncStream` / `QuiescentSync` (`PartsV7`).

pub mod native;
pub mod transport;

use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use diff_dirs_transfer_sync::{MirrorEffectPolicy, PartsV7};
use diff_dirs_tree_compare::observation::{
    EarlyHints, NameAdmission, ObservationPolicy, PolicyError, RootAdmission, RootBinding,
    ShapeDecision, ShapeInput, SidePresence, Sides,
};
use diff_dirs_tree_compare::{ComparisonRecipe, Demand, Kind, SideDemands};
use serde::{Deserialize, Serialize};

use native::NativeString;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rules {
    pub preserve: Vec<NativeString>,
    pub refuse: Option<NativeString>,
}

impl Rules {
    pub fn descriptor(&self) -> Result<String> {
        Ok(format!(
            "reconcile-example/v7:{}",
            serde_json::to_string(self)?
        ))
    }

    pub fn validate(&self) -> Result<()> {
        for p in self.preserve.iter().chain(&self.refuse) {
            let p = p.path()?;
            if p.as_os_str().as_encoded_bytes().contains(&0)
                || p.components().any(|c| !matches!(c, Component::Normal(_)))
                || p.components().collect::<PathBuf>().as_os_str() != p.as_os_str()
            {
                return Err("invalid example relative rule path".into());
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PolicyConfig {
    pub target: String,
    pub descriptor: String,
    pub rules: Rules,
}

/// Serializable per-frame context carried across `PartsV6` fresh-process boundaries.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaneContext {
    pub lane: usize,
    pub depth: u32,
}

struct CompiledLaneRules {
    preserve: Vec<PathBuf>,
    refuse: Option<PathBuf>,
}

/// Unified neutral [`ObservationPolicy`] driving `SyncStream` / `QuiescentSync`.
pub struct ReconcilePolicy {
    lanes: Vec<CompiledLaneRules>,
    descriptor: String,
    root_hooks: Arc<AtomicU64>,
}

impl ReconcilePolicy {
    pub fn from_configs(configs: &[PolicyConfig], root_hooks: Arc<AtomicU64>) -> Result<Self> {
        let mut lanes = Vec::with_capacity(configs.len());
        let mut descriptors = Vec::with_capacity(configs.len());
        for c in configs {
            c.rules.validate()?;
            let preserve = c
                .rules
                .preserve
                .iter()
                .map(NativeString::path)
                .collect::<Result<Vec<_>>>()?;
            let refuse = c
                .rules
                .refuse
                .as_ref()
                .map(NativeString::path)
                .transpose()?;
            lanes.push(CompiledLaneRules { preserve, refuse });
            descriptors.push(format!("{}={}", c.target, c.rules.descriptor()?));
        }
        Ok(Self {
            lanes,
            descriptor: descriptors.join(";"),
            root_hooks,
        })
    }
}

impl ObservationPolicy for ReconcilePolicy {
    type Context = LaneContext;

    fn bind_root(
        &self,
        root: RootBinding<'_>,
    ) -> std::result::Result<RootAdmission<Self::Context>, PolicyError> {
        self.root_hooks.fetch_add(1, Ordering::Relaxed);
        let sides = Sides {
            source: root.source_kind == Some(Kind::Directory),
            target: root.target_kind == Some(Kind::Directory),
        };
        if !sides.any() {
            return Ok(RootAdmission::Prune);
        }
        Ok(RootAdmission::Enter {
            context: LaneContext {
                lane: root.lane,
                depth: 0,
            },
            sides,
        })
    }

    fn names(
        &self,
        ctx: &Self::Context,
        parent_rel: &Path,
        name: &OsStr,
        _presence: SidePresence,
        _early: EarlyHints,
    ) -> NameAdmission {
        let rel = if parent_rel.as_os_str().is_empty() {
            PathBuf::from(name)
        } else {
            parent_rel.join(name)
        };
        if self.lanes[ctx.lane].preserve.iter().any(|p| p == &rel) {
            NameAdmission::Prune
        } else {
            NameAdmission::Observe
        }
    }

    fn shape(
        &self,
        ctx: &Self::Context,
        input: ShapeInput<'_>,
    ) -> std::result::Result<ShapeDecision<Self::Context>, PolicyError> {
        let rel = if input.parent_rel.as_os_str().is_empty() {
            PathBuf::from(input.name)
        } else {
            input.parent_rel.join(input.name)
        };
        if self.lanes[ctx.lane].refuse.as_deref() == Some(rel.as_path()) {
            return Err(PolicyError::new(format!(
                "example policy refusal at {rel:?}"
            )));
        }
        let src_kind = input.source_kind.observed().and_then(|a| a.present());
        let tgt_kind = input.target_kind.present();
        let demands = SideDemands {
            source: Demand {
                attributes: src_kind.is_some(),
                literal_link: false,
                xattrs: None,
            },
            target: Demand {
                attributes: tgt_kind.is_some(),
                literal_link: false,
                xattrs: None,
            },
        };
        let mut decision = ShapeDecision::compare(ComparisonRecipe::stat_key(), demands);
        let next = LaneContext {
            lane: ctx.lane,
            depth: ctx.depth + 1,
        };
        if src_kind == Some(Kind::Directory) && tgt_kind == Some(Kind::Directory) {
            decision = decision.with_descent(Sides::BOTH, next);
        } else if src_kind == Some(Kind::Directory) && tgt_kind.is_none() {
            decision = decision.with_descent(Sides::SOURCE_ONLY, next);
        } else if src_kind.is_none() && tgt_kind == Some(Kind::Directory) {
            decision = decision.with_descent(Sides::TARGET_ONLY, next);
        }
        Ok(decision)
    }

    fn policy_descriptor(&self) -> Option<String> {
        Some(self.descriptor.clone())
    }
}

pub fn default_effect_policy() -> MirrorEffectPolicy {
    MirrorEffectPolicy::default()
}

/// Validate every frozen rule descriptor against the checkpoint before resuming.
pub fn validate_config<C: Clone + Eq>(parts: &PartsV7<C>, config: &[PolicyConfig]) -> Result<()> {
    parts.validate()?;
    if config.len() != parts.lanes.len() {
        return Err("policy config count mismatch".into());
    }
    for c in config {
        c.rules.validate()?;
        if c.descriptor != c.rules.descriptor()? {
            return Err("incompatible example policy descriptor".into());
        }
    }
    Ok(())
}

pub fn native_path(path: &Path) -> NativeString {
    NativeString::new(path.as_os_str())
}
