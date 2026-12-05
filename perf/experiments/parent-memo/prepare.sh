#!/usr/bin/env bash
set -euo pipefail

experiment=$(realpath "$(dirname "$0")")
repo=$(realpath "$experiment/../../..")
scratch="$repo/.test-agent/parent-memo"
prior=perf/experiments/parent-relative
revision=a164a980ca6d7656d17f5e44d4a7c64adbdccf11

mkdir -p "$scratch"
harness=$(mktemp -d "$scratch/harness.XXXXXX")
git -C "$repo" archive "$revision" "$prior/build.sh" "$prior/run.py" "$prior/summarize.py" "$prior/trace.py" \
    | tar -x --strip-components=3 -C "$harness"
(
    cd "$harness"
    export GIT_CEILING_DIRECTORIES="$scratch"
    git apply --check "$experiment/harness.patch"
    git apply "$experiment/harness.patch"
)
printf '%s\n' "$harness"
