#!/usr/bin/env bash
set -euo pipefail

if [[ $# != 2 ]]; then
    echo "usage: $0 JJ_WALTZ_CHECKOUT NEW_BUILD_DIR" >&2
    exit 2
fi
diff_dirs=$(realpath "$(dirname "$0")/../../..")
jw_repo=$(realpath "$1")
jw_revision=644c20e33ddb36ef69b0912822c37d376bc009af
mkdir "$2"
build=$(realpath "$2")
mkdir "$build/jj-waltz"
git -C "$jw_repo" archive "$jw_revision" | tar -x -C "$build/jj-waltz"
export CARGO_TARGET_DIR="$build/target"
export CARGO_PROFILE_RELEASE_DEBUG=line-tables-only
export CARGO_PROFILE_RELEASE_STRIP=none
# Keep the compilation inputs fixed across both builds; JW normally resolves
# ../../../diff-dirs from its sibling checkout.
ln -s "$diff_dirs" "$build/diff-dirs"
cd "$build/jj-waltz"
rustc +stable -Vv > "$build/rustc.txt"
printf '%s\n' "$jw_revision" > "$build/jw-revision"
cargo +stable build --locked --release -p jj-waltz --bin jw
cp "$CARGO_TARGET_DIR/release/jw" "$build/jw-plain"

# Enable the hooks only in the scratch CLI. No application-level environment
# probing or route diagnostics are added to the JW checkout.
python3 - <<'PY'
from pathlib import Path

manifest = Path("app/cli/Cargo.toml")
text = manifest.read_text()
for dependency, package, path in (
    ("diff-dirs-inspect", "diff-dirs-tree-inspect", "tree/inspect"),
    ("diff-dirs-sync", "diff-dirs-transfer-sync", "transfer/sync"),
):
    line = f'{dependency} = {{ package = "{package}", version = "=0.12.0", path = "../../../diff-dirs/{path}" }}'
    assert text.count(line) == 1
    text = text.replace(line, line[:-2] + ', features = ["route-experiment"] }')
manifest.write_text(text)

main = Path("app/cli/src/main.rs")
text = main.read_text()
signature = "fn main() -> ExitCode {"
assert text.count(signature) == 1
main.write_text(text.replace(signature, """fn main() -> ExitCode {
    let capture = diff_dirs_inspect::route_experiment::Capture::start().expect("start route capture");
    let result = run();
    capture.finish().expect("finish route capture");
    result
}

fn run() -> ExitCode {"""))
PY
cargo +stable build --locked --release -p jj-waltz --bin jw
cp "$CARGO_TARGET_DIR/release/jw" "$build/jw-routes"
cd "$build"
sha256sum jw-plain jw-routes > sha256.txt
