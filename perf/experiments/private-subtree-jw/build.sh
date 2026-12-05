#!/usr/bin/env bash
set -euo pipefail
if [[ $# != 2 || $(uname -s) != Linux ]]; then
    echo "usage on Linux: $0 JJ_WALTZ_CHECKOUT NEW_BUILD_DIR" >&2
    exit 2
fi

here=$(realpath "$(dirname "$0")")
repo=$(realpath "$here/../../..")
jw=$(realpath "$1")
mkdir "$2"
build=$(realpath "$2")
diff_revision=8b6afced6bc092b682be05a43f15845e82724b32
jw_revision=644c20e33ddb36ef69b0912822c37d376bc009af
specimen_revision=6c2484ed3048c4d70b3b0d3658ac6b9a5321cf24
mkdir "$build"/{diff-dirs,jj-waltz}
git -C "$repo" archive "$diff_revision" | tar -x -C "$build/diff-dirs"
git -C "$jw" archive "$jw_revision" | tar -x -C "$build/jj-waltz"
export CARGO_TARGET_DIR="$build/target"
export CARGO_PROFILE_RELEASE_DEBUG=line-tables-only
export CARGO_PROFILE_RELEASE_STRIP=none
export GIT_CEILING_DIRECTORIES="$build"
rustc +stable -Vv > "$build/rustc.txt"
printf '%s\n' "$diff_revision" > "$build/diff-dirs-revision"
printf '%s\n' "$jw_revision" > "$build/jw-revision"
specimen="$build/private-subtree.patch"
git -C "$repo" show "$specimen_revision:perf/experiments/private-subtree/experiment.patch" > "$specimen"
(
    cd "$here"
    sha=$(sha256sum "$specimen")
    printf '%s  ../private-subtree/experiment.patch\n' "${sha%% *}"
    sha256sum paired.patch jw.patch
) > "$build/patch-sha256.txt"

cd "$build/jj-waltz"
cargo +stable build --locked --offline --release -p jj-waltz --bin jw
cp "$CARGO_TARGET_DIR/release/jw" "$build/jw-stock"

# Retain the specimen's private kernel and directory-copy implementation. Its
# initialize adapter is replaced with a paired-frontier opt-in.
(
    cd "$build/diff-dirs"
    git apply --check --exclude=transfer/sync/src/apply.rs "$specimen"
    git apply --exclude=transfer/sync/src/apply.rs "$specimen"
    git apply --check "$here/paired.patch"
    git apply "$here/paired.patch"
    grep -q run_private_creation_experiment transfer/sync/src/lib.rs
)
git apply --check "$here/jw.patch"
git apply "$here/jw.patch"
grep -q run_creation_experiment workspace/lifecycle/src/ignored.rs
cargo +stable build --locked --offline --release -p jj-waltz --bin jw
cp "$CARGO_TARGET_DIR/release/jw" "$build/jw-experiment"
cd "$build"
sha256sum jw-stock jw-experiment > sha256.txt
