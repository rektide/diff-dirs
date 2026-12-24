use std::path::Path;

use diff_dirs_tree_inspect::{CheckError, Comparison, DesiredInput, Kind, LeafId, NodeId};

use super::{
    ListedEntryCandidate, ListedGuard, ListedIntent, ListedRelation, ListedTarget,
    PreparedLeafList, RetainedAttributes,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Mode {
    Declared,
    Prepare,
    Coupled { root: NodeId },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Context {
    pub intent: ListedIntent,
    pub retained_attributes: RetainedAttributes,
    pub desired_slice: NodeId,
    pub owned_node: Option<NodeId>,
    pub mode: Mode,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ListedDestination {
    AbsentOnly,
    ReplaceLeaf,
    ReplaceTree,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum ListedAction {
    KeepLeaf,
    ConfirmAbsent,
    PreserveTree,
    InstallLeaf { destination: ListedDestination },
    RemoveLeaf { owned_leaf: LeafId },
    KeepDir { child: Context },
    CreateDir { child: Context },
    ExpandDir { owned_leaf: LeafId, child: Context },
    CollapseToLeaf { child: Context },
    RemoveDir { child: Context },
}

impl ListedAction {
    pub fn is_planned(&self) -> bool {
        matches!(
            self,
            Self::InstallLeaf { .. }
                | Self::RemoveLeaf { .. }
                | Self::CreateDir { .. }
                | Self::ExpandDir { .. }
                | Self::CollapseToLeaf { .. }
                | Self::RemoveDir { .. }
        )
    }

    pub fn child_context(&self) -> Option<&Context> {
        match self {
            Self::KeepDir { child }
            | Self::CreateDir { child }
            | Self::ExpandDir { child, .. }
            | Self::CollapseToLeaf { child }
            | Self::RemoveDir { child } => Some(child),
            _ => None,
        }
    }
}

pub(super) struct Selector<'a, G: ListedGuard> {
    pub desired: &'a PreparedLeafList,
    pub target: &'a ListedTarget<'a, G>,
}

impl<'a, G: ListedGuard> Selector<'a, G> {
    pub fn new(desired: &'a PreparedLeafList, target: &'a ListedTarget<'a, G>) -> Self {
        Self { desired, target }
    }

    pub fn root(&self) -> Context {
        Context {
            intent: self.target.intent,
            retained_attributes: self.target.retained_attributes,
            desired_slice: NodeId(0),
            owned_node: (self.target.intent != ListedIntent::CreateAbsent).then_some(NodeId(0)),
            mode: Mode::Declared,
        }
    }

    pub fn relation(&self, context: &Context, path: &Path) -> ListedRelation {
        let desired = (!matches!(context.mode, Mode::Coupled { .. }))
            .then(|| self.desired.index.find(path))
            .flatten()
            .map(|n| self.desired.index.input(n));
        let owned = context
            .owned_node
            .and_then(|root| {
                let root = self.target.owned.index.node(root)?;
                path.starts_with(&root.relative)
                    .then(|| self.target.owned.index.find(path))
                    .flatten()
            })
            .and_then(|n| self.target.owned.index.node(n).map(|node| (n, node)));
        ListedRelation {
            desired,
            owned_leaf: owned.and_then(|(_, n)| n.leaf),
            owned_directory: owned.and_then(|(id, n)| n.leaf.is_none().then_some(id)),
        }
    }

    pub fn validate_context(&self, relative: &Path, context: &Context) -> Result<(), CheckError> {
        if context.intent != self.target.intent
            || context.retained_attributes != self.target.retained_attributes
        {
            return Err("invalid listed context interpretation".into());
        }
        let slice = self
            .desired
            .index
            .node(context.desired_slice)
            .filter(|n| n.leaf.is_none())
            .ok_or("invalid enclosing desired slice")?;
        if !relative.starts_with(&slice.relative) {
            return Err("listed context escaped enclosing desired slice".into());
        }
        if context.intent == ListedIntent::CreateAbsent
            && (context.owned_node.is_some() || !matches!(context.mode, Mode::Declared))
        {
            return Err("strict-create context has owned authority".into());
        }
        if let Some(node) = context.owned_node {
            let node = self
                .target
                .owned
                .index
                .node(node)
                .ok_or("unknown owned node")?;
            if node.leaf.is_some() || node.relative != relative {
                return Err("owned scope is not this exact structural directory".into());
            }
        }
        match context.mode {
            Mode::Prepare if context.owned_node.is_some() || slice.relative != relative => {
                return Err("private desired preparation escaped its S-only slice".into());
            }
            Mode::Coupled { root } => {
                let root = self
                    .target
                    .owned
                    .index
                    .node(root)
                    .filter(|n| n.leaf.is_none())
                    .ok_or("invalid coupled root")?;
                if !relative.starts_with(&root.relative) || context.owned_node.is_none() {
                    return Err("coupled removal escaped its owned subtree".into());
                }
            }
            _ => {}
        }
        if !matches!(context.mode, Mode::Coupled { .. })
            && let Some(node) = self
                .desired
                .index
                .find(relative)
                .and_then(|id| self.desired.index.node(id))
            && node.leaf.is_none()
            && node.relative != slice.relative
        {
            return Err("desired directory did not narrow its input slice".into());
        }
        Ok(())
    }

    pub fn lower(
        &self,
        context: &Context,
        at: ListedEntryCandidate<'_>,
    ) -> Result<ListedAction, CheckError> {
        let path = at.relative();
        let relation = self.relation(context, &path);
        if relation.desired != at.desired {
            return Err("declared candidate does not match desired index".into());
        }
        let source_kind = at.source_kind.observed().and_then(|avail| avail.present());
        let target_kind = at.target_kind.present();
        if target_kind == Some(Kind::Other) || source_kind == Some(Kind::Other) {
            return Err("unsupported declared physical kind".into());
        }
        if relation.owned_leaf.is_some() && target_kind == Some(Kind::Directory) {
            return Err("exact owned leaf is now a directory".into());
        }

        let mut child = context.clone();
        match relation.desired {
            Some(DesiredInput::Leaf { .. }) => match target_kind {
                None => Ok(ListedAction::InstallLeaf {
                    destination: ListedDestination::AbsentOnly,
                }),
                Some(Kind::File | Kind::Symlink) if relation.owned_leaf.is_some() => {
                    if matches!(context.intent, ListedIntent::RefreshOwned(_))
                        && at.comparison == Comparison::Equal
                    {
                        return Ok(ListedAction::KeepLeaf);
                    }
                    Ok(ListedAction::InstallLeaf {
                        destination: ListedDestination::ReplaceLeaf,
                    })
                }
                Some(Kind::Directory) if relation.owned_directory.is_some() => {
                    let root = relation.owned_directory.unwrap();
                    child.owned_node = Some(root);
                    child.mode = Mode::Coupled { root };
                    Ok(ListedAction::CollapseToLeaf { child })
                }
                _ => Err("desired occupied leaf lacks exact owned authority".into()),
            },
            Some(DesiredInput::Directory { node }) => {
                child.desired_slice = node;
                child.owned_node = relation
                    .owned_directory
                    .filter(|_| target_kind == Some(Kind::Directory));
                match target_kind {
                    None => Ok(ListedAction::CreateDir { child }),
                    Some(Kind::Directory) => Ok(ListedAction::KeepDir { child }),
                    Some(Kind::File | Kind::Symlink) if relation.owned_leaf.is_some() => {
                        let owned_leaf = relation.owned_leaf.unwrap();
                        child.mode = Mode::Prepare;
                        child.owned_node = None;
                        Ok(ListedAction::ExpandDir { owned_leaf, child })
                    }
                    _ => Err("desired routing directory is obstructed by an unowned leaf".into()),
                }
            }
            None if relation.owned_leaf.is_some() => {
                let owned_leaf = relation.owned_leaf.unwrap();
                if target_kind.is_none() {
                    Ok(ListedAction::ConfirmAbsent)
                } else if target_kind.is_some_and(Kind::is_leaf) {
                    Ok(ListedAction::RemoveLeaf { owned_leaf })
                } else {
                    Err("obsolete owned leaf has unsupported actual shape".into())
                }
            }
            None if relation.owned_directory.is_some() => {
                if target_kind.is_none() && !matches!(context.mode, Mode::Coupled { .. }) {
                    return Ok(ListedAction::PreserveTree);
                }
                if target_kind != Some(Kind::Directory) {
                    return Err("owned structural route is not a real directory".into());
                }
                child.owned_node = relation.owned_directory;
                if matches!(context.mode, Mode::Coupled { .. }) {
                    Ok(ListedAction::RemoveDir { child })
                } else {
                    Ok(ListedAction::KeepDir { child })
                }
            }
            _ => Err("actual census child is not owned".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CopyPolicy, EffectBinding, NoListedGuard, OwnedLeafSet, TargetId};
    use diff_dirs_tree_inspect::observation::{Available, SourceObservation};
    use std::ffi::OsStr;
    use std::path::PathBuf;
    use std::sync::Arc;

    #[test]
    fn lowering_enforces_exact_ownership_and_context_invariants() {
        let scratch =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.test-agent/listed-selection");
        std::fs::create_dir_all(&scratch).unwrap();
        let temp = tempfile::tempdir_in(std::fs::canonicalize(&scratch).unwrap()).unwrap();
        let source_root = temp.path().join("source");
        let target_root = temp.path().join("target");
        std::fs::create_dir(&source_root).unwrap();
        std::fs::create_dir(&target_root).unwrap();

        let desired = PreparedLeafList::new(["a", "q"]).unwrap();
        let clone = desired.clone();
        assert!(Arc::ptr_eq(&desired.index, &clone.index));
        let owned = OwnedLeafSet::new(["a", "q/child"]).unwrap();
        let owned_clone = owned.clone();
        assert!(Arc::ptr_eq(&owned.index, &owned_clone.index));
        let binding = EffectBinding::new(&source_root, &target_root, CopyPolicy::Copy).unwrap();
        let id = TargetId::from("unit");

        // Strict CreateAbsent refuses occupied leaf even if it appears in owned set.
        let strict_target = ListedTarget {
            id: &id,
            binding: &binding,
            owned: &owned,
            intent: ListedIntent::CreateAbsent,
            guard: &NoListedGuard,
            retained_attributes: Default::default(),
        };
        let strict = Selector::new(&desired, &strict_target);
        let strict_root = strict.root();
        assert!(strict.validate_context(Path::new(""), &strict_root).is_ok());
        let occupied = ListedEntryCandidate {
            source_root: &source_root,
            target_root: &target_root,
            parent: Path::new(""),
            name: OsStr::new("a"),
            desired: strict.relation(&strict_root, Path::new("a")).desired,
            source_kind: SourceObservation::Observed(Available::Present(Kind::File)),
            target_kind: Available::Present(Kind::File),
            source_early: None,
            target_early: None,
            comparison: Comparison::NotAssessed,
        };
        assert!(strict.lower(&strict_root, occupied).is_err());

        // RenewOwned allows replacing exact owned leaf, refuses owned leaf turned directory,
        // and lowers owned directory under desired leaf to CollapseToLeaf.
        let renew_target = ListedTarget {
            id: &id,
            binding: &binding,
            owned: &owned,
            intent: ListedIntent::RenewOwned,
            guard: &NoListedGuard,
            retained_attributes: Default::default(),
        };
        let renew = Selector::new(&desired, &renew_target);
        let renew_root = renew.root();
        assert_eq!(
            renew.lower(&renew_root, occupied).unwrap(),
            ListedAction::InstallLeaf {
                destination: ListedDestination::ReplaceLeaf,
            }
        );

        let leaf_now_dir = ListedEntryCandidate {
            target_kind: Available::Present(Kind::Directory),
            ..occupied
        };
        assert!(renew.lower(&renew_root, leaf_now_dir).is_err());

        let collapse = ListedEntryCandidate {
            name: OsStr::new("q"),
            desired: renew.relation(&renew_root, Path::new("q")).desired,
            target_kind: Available::Present(Kind::Directory),
            ..occupied
        };
        let action = renew.lower(&renew_root, collapse).unwrap();
        assert!(matches!(action, ListedAction::CollapseToLeaf { .. }));
        let coupled_ctx = action.child_context().unwrap();
        assert!(renew.validate_context(Path::new("q"), coupled_ctx).is_ok());

        // Unowned entry during coupled census is rejected.
        let unowned_census = ListedEntryCandidate {
            source_root: &source_root,
            target_root: &target_root,
            parent: Path::new("q"),
            name: OsStr::new("stranger"),
            desired: None,
            source_kind: SourceObservation::NotRequested,
            target_kind: Available::Present(Kind::File),
            source_early: None,
            target_early: None,
            comparison: Comparison::NotAssessed,
        };
        assert!(renew.lower(coupled_ctx, unowned_census).is_err());

        // Strict-create rejects fabricated owned authority in context.
        let mut corrupt = strict_root.clone();
        corrupt.owned_node = Some(NodeId(0));
        assert!(strict.validate_context(Path::new(""), &corrupt).is_err());
        let _ = PathBuf::new();
    }
}
