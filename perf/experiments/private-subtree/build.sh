#!/usr/bin/env bash
set -euo pipefail
if [[ $# != 1 || $(uname -s) != Linux ]]; then
    echo "usage on Linux: $0 NEW_BUILD_DIR" >&2
    exit 2
fi
here=$(realpath "$(dirname "$0")")
repo=$(realpath "$here/../../..")
revision=8b6afced6bc092b682be05a43f15845e82724b32
mkdir "$1"
build=$(realpath "$1")
mkdir "$build/source"
git -C "$repo" archive "$revision" | tar -x -C "$build/source"
cd "$build/source"
export CARGO_TARGET_DIR="$build/target"
rustc -Vv > "$build/rustc.txt"
printf '%s\n' "$revision" > "$build/base.txt"

example=transfer/sync/examples/private-subtree.rs
adapter=transfer/sync/examples/private-subtree-mode.inc
cp "$here/probe.rs" "$example"
cat > "$adapter" <<'RUST'
fn install(mode: &str, binding: &Binding) -> Result<Progress, Failure> {
    assert_eq!(mode, "visible");
    binding.initialize()
}
RUST
cargo build --locked --release -p diff-dirs-transfer-sync --example private-subtree
cp "$CARGO_TARGET_DIR/release/examples/private-subtree" "$build/visible"

git apply --check "$here/experiment.patch"
git apply "$here/experiment.patch"
cat > "$adapter" <<'RUST'
fn install(mode: &str, binding: &Binding) -> Result<Progress, Failure> {
    use diff_dirs_transfer_sync::PrivateLeaves;
    match mode {
        "visible" => binding.initialize(),
        "staged" => binding.initialize_private_experiment(PrivateLeaves::Staged),
        "direct" => binding.initialize_private_experiment(PrivateLeaves::Direct),
        _ => panic!("unknown mode"),
    }
}
RUST
cargo build --locked --release -p diff-dirs-transfer-sync --example private-subtree
cp "$CARGO_TARGET_DIR/release/examples/private-subtree" "$build/experiment"
cd "$build"
sha256sum visible experiment > sha256.txt
