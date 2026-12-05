#!/usr/bin/env bash
set -euo pipefail

if [[ ${1:-} != "" && ${1:-} != --regression ]] || (( $# > 1 )); then
  printf 'Usage: %s [--regression]\n' "$0" >&2
  exit 2
fi

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)
repo=$(git -C "$here" rev-parse --show-toplevel)
base=22ecb404987f28eaa93dfa413b5d9d73c1529853
scratch="$repo/.test-agent/assessment-lowering"
mkdir -p "$scratch"
prepare_tree() {
  local tree=$1
  git -C "$repo" archive "$base" | tar -x -C "$tree"
  (
    cd "$tree"
    git init -q
    git apply --check "$here/prototype.patch"
    git apply "$here/prototype.patch"
  )
  cp "$here/specimen.rs" "$tree/transfer/sync/tests/assessment_lowering_specimen.rs"
  mkdir -p "$tree/tmp"
}

tree=$(mktemp -d "$scratch/run.XXXXXX")
prepare_tree "$tree"
export CARGO_TARGET_DIR="$scratch/target"
printf 'Pinned scratch build: %s\n' "$tree"
cd "$tree"
feature=assessment-lowering-experiment
TMPDIR="$tree/tmp" cargo test --locked -p diff-dirs-transfer-sync --features "$feature" --test assessment_lowering_specimen -- --test-threads=1 --nocapture

if [[ ${1:-} == --regression ]]; then
  cargo clippy --locked -p diff-dirs-transfer-sync --features "$feature" --test assessment_lowering_specimen -- -D warnings
  # Existing regression fixtures construct absolute socket paths under the
  # manifest directory; use a shorter real checkout, not a symlink.
  mkdir -p "$HOME/.cache/opencode/tmp"
  regression=$(mktemp -d "$HOME/.cache/opencode/tmp/al.XXXXXX")
  prepare_tree "$regression"
  # This fixture includes literal ../../ in its socket path. Canonicalize the
  # same scratch directory before the test passes it to bind(2).
  sed -i 's/tempfile::tempdir_in(scratch).unwrap()/tempfile::tempdir_in(scratch.canonicalize().unwrap()).unwrap()/' \
    "$regression/transfer/sync/tests/sync.rs"
  printf 'Short-path regression build: %s\n' "$regression"
  cd "$regression"
  TMPDIR="$regression/tmp" cargo nextest run --locked --no-fail-fast --status-level fail -p diff-dirs-tree-inspect -p diff-dirs-transfer-sync
fi
