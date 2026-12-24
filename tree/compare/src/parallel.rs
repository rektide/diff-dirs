//! Bounded parallel lookahead budgets (`ParallelLimits`) and borrowed-pool
//! convenience walks backed directly by the unified [`Walker`](crate::Walker)
//! prefetch engine (`walker_prefetch.rs`).

use std::iter::FusedIterator;
use std::num::NonZeroUsize;
use std::path::Path;

use rayon::ThreadPool;

use crate::walk::walk_with_prefetch_limits;
use crate::{Check, DirDiff, Error, NoCheck, NoScope, Scope, Summary, Walk};

/// Per-walk admission budgets, not worker counts or a byte-memory bound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParallelLimits {
    /// Queued plus running complete directory inspections (J).
    pub max_directory_jobs: NonZeroUsize,
    /// Uncommitted speculative directories (K), including completed results.
    /// An additional demand slot is always reserved; zero permits progress.
    pub max_speculative_directories: usize,
}

impl ParallelLimits {
    pub const fn new(max_directory_jobs: NonZeroUsize, max_speculative_directories: usize) -> Self {
        Self {
            max_directory_jobs,
            max_speculative_directories,
        }
    }

    /// Starting policy J=P, K=4P. No workers are created or reconfigured.
    pub fn for_pool(pool: &ThreadPool) -> Self {
        Self::for_threads(pool.current_num_threads())
    }

    pub(crate) fn for_threads(threads: usize) -> Self {
        Self::new(
            NonZeroUsize::new(threads).expect("Rayon pool has workers"),
            threads.saturating_mul(4),
        )
    }
}

/// Borrowed-pool wrapper over unified [`Walk`] + [`Walker`](crate::Walker) prefetch.
///
/// Every `next()` call installs its work in `pool` and joins before returning;
/// no jobs run between calls.
pub struct PoolWalk<'pool, C: Check + Send = NoCheck, S: Scope + Send = NoScope> {
    walk: Walk<C, S>,
    pool: &'pool ThreadPool,
}

impl<C: Check + Send, S: Scope + Send> PoolWalk<'_, C, S> {
    pub fn prune_here(&mut self) -> bool {
        self.walk.prune_here()
    }

    pub fn into_summary(self) -> Summary {
        self.walk.into_summary()
    }
}

impl<C: Check + Send, S: Scope + Send> Iterator for PoolWalk<'_, C, S> {
    type Item = Result<DirDiff, Error>;

    fn next(&mut self) -> Option<Self::Item> {
        self.pool.install(|| self.walk.next())
    }
}

impl<C: Check + Send, S: Scope + Send> FusedIterator for PoolWalk<'_, C, S> {}

/// Compare real directory roots using a borrowed Rayon pool and bounded `J`/`K`
/// speculation on the unified [`Walker`](crate::Walker).
pub fn walk_in_pool<'pool>(
    original: impl AsRef<Path>,
    target: impl AsRef<Path>,
    pool: &'pool ThreadPool,
    limits: ParallelLimits,
) -> Result<PoolWalk<'pool>, Error> {
    walk_in_pool_checked(original, target, pool, limits, NoCheck)
}

/// Checked borrowed-pool comparison on the unified [`Walker`](crate::Walker).
pub fn walk_in_pool_checked<C: Check + Send>(
    original: impl AsRef<Path>,
    target: impl AsRef<Path>,
    pool: &ThreadPool,
    limits: ParallelLimits,
    check: C,
) -> Result<PoolWalk<'_, C>, Error> {
    walk_in_pool_scoped(original, target, pool, limits, check, NoScope)
}

/// Scoped and checked borrowed-pool comparison on the unified [`Walker`](crate::Walker).
pub fn walk_in_pool_scoped<C: Check + Send, S: Scope + Send>(
    original: impl AsRef<Path>,
    target: impl AsRef<Path>,
    pool: &ThreadPool,
    limits: ParallelLimits,
    check: C,
    scope: S,
) -> Result<PoolWalk<'_, C, S>, Error> {
    let walk = walk_with_prefetch_limits(original, target, check, scope, limits)?;
    Ok(PoolWalk { walk, pool })
}
