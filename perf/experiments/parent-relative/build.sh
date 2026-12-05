#!/usr/bin/env bash
set -euo pipefail

if [[ $# != 2 ]]; then
    echo "usage: $0 JJ_WALTZ_CHECKOUT NEW_BUILD_DIR" >&2
    exit 2
fi

experiment=$(realpath "$(dirname "$0")")
repo=$(realpath "$experiment/../../..")
jw=$(realpath "$1")
mkdir "$2"
build=$(realpath "$2")
base=8b6afced
jw_revision=644c20e33ddb36ef69b0912822c37d376bc009af
mkdir "$build"/{diff-dirs,jj-waltz}
git -C "$repo" archive "$base" | tar -x -C "$build/diff-dirs"
git -C "$jw" archive "$jw_revision" | tar -x -C "$build/jj-waltz"
export CARGO_TARGET_DIR="$build/target"
export CARGO_PROFILE_RELEASE_DEBUG=line-tables-only
export CARGO_PROFILE_RELEASE_STRIP=none
rustc +stable -Vv > "$build/rustc.txt"
printf '%s\n' "$jw_revision" > "$build/jw-revision"
git -C "$repo" rev-parse "$base" > "$build/diff-dirs-revision"
sha256sum "$experiment/publication.patch" > "$build/patch-sha256.txt"

cd "$build/jj-waltz"
cargo +stable build --locked --offline --release -p jj-waltz --bin jw
cp "$CARGO_TARGET_DIR/release/jw" "$build/jw-stock"
(
    # This archive is nested under the real checkout in the default layout.
    # Without a ceiling Git can find the outer worktree and skip every hunk.
    cd "$build/diff-dirs"
    export GIT_CEILING_DIRECTORIES="$build"
    git apply --check "$experiment/publication.patch"
    git apply "$experiment/publication.patch"
    test -f transfer/sync/src/parent_relative.rs
)

# The existing optional route probe is only used in separate diagnostic trials.
python3 - <<'PY'
from pathlib import Path

manifest = Path("app/cli/Cargo.toml")
s = manifest.read_text()
for dep in ("diff-dirs-sync", "diff-dirs-inspect"):
    line, = [line for line in s.splitlines() if line.startswith(f"{dep} = ")]
    assert line.endswith(" }")
    s = s.replace(line, line[:-2] + ', features = ["route-experiment"] }')
manifest.write_text(s)

main = Path("app/cli/src/main.rs")
s = main.read_text()
signature = "fn main() -> ExitCode {"
assert s.count(signature) == 1
main.write_text(s.replace(signature, """fn main() -> ExitCode {
    let capture = diff_dirs_inspect::route_experiment::Capture::start().expect("start route capture");
    let status = run();
    capture.finish().expect("finish route capture");
    status
}

fn run() -> ExitCode {"""))
PY
cargo +stable build --locked --offline --release -p jj-waltz --bin jw
cp "$CARGO_TARGET_DIR/release/jw" "$build/jw-experiment"
cd "$build"
sha256sum jw-stock jw-experiment > sha256.txt
