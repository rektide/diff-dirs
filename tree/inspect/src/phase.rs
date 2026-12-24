//! Internal explicit-context helpers. There is deliberately no ambient
//! active-recorder scope: `pool.install` does not inherit caller TLS, Rayon
//! steals work, two callers can use one pool concurrently, and nested
//! operations need explicit attribution. The only thread-derived value here
//! is a shard-selection hint — a contention optimization, never a worker
//! identity claim.

use diff_dirs_measure_phases::PhaseContext;

/// Derive a per-task context: worker hints select their shard when running
/// inside a pool; everything else records on the base context's shard.
#[allow(clippy::module_name_repetitions)]
pub(crate) fn worker(phases: Option<&PhaseContext>) -> Option<PhaseContext> {
    phases.map(|context| {
        #[cfg(feature = "parallel")]
        if let Some(index) = rayon::current_thread_index() {
            return context.for_worker(index);
        }
        context.to_owned()
    })
}

/// Count-only dispatch denominators at the physical-union comparator dispatch
/// decision. These are operational eligibility bounds, not unique-path
/// counts; structural conclusions never reach a comparator dispatch.
#[cfg(feature = "phase-diagnostics")]
pub(crate) fn dispatch_denominators(phases: &PhaseContext, shape: crate::Shape) {
    match (shape.source_kind(), shape.target) {
        (Some(crate::Kind::File), Some(crate::Kind::File)) => phases.denominator_regular_dispatch(),
        (Some(crate::Kind::Symlink), Some(crate::Kind::Symlink)) => {
            phases.denominator_symlink_dispatch()
        }
        _ => phases.denominator_other_dispatch(),
    }
}
