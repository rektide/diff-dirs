#!/bin/sh
# extent-same hyperfine baseline: measures the userspace cost of the
# FIDEDUPERANGE (file-extent-same) ioctl on btrfs against pre-built pools.
#
# Every scenario consumes fresh single-use pairs (the first invocation
# merges their extents), so each scenario owns a pool. Timed invocations
# are driven by hyperfine with direct exec (-N), pinned to one CPU, and —
# when passwordless sudo allows it — run under SCHED_FIFO so the host's
# heavy background load (loadavg ≫ nproc on this workstation) does not
# swamp millisecond invocations.
#
# Scenarios (files are 4 MiB; ioctl scenarios move 8 MiB per invocation
# across 2 pairs, so the fresh k-series shares total work and isolates
# the fixed per-call overhead):
#   open        — process + open/close baseline (subtracted in summary)
#   fresh k=N   — N blocks/call: real extent-merge work
#   fresh all   — one whole-file call per pair
#   shared      — extents already merged: repeated-call no-op scan
#   differ      — content differs everywhere: compare-and-refuse path
#   open-final  — open again at the end to expose drift
#
# Pool data must live on btrfs (FIDEDUPERANGE is btrfs-backed here); /tmp
# is tmpfs on this host, so the default data root is /var/tmp.
#
# Usage: sh bench.sh [data-root]   (default /var/tmp/extent-same-bench)
set -eu

HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=${1:-${ESAME_ROOT:-/var/tmp/extent-same-bench}}
BS=4096
BLOCKS=1024         # 4 MiB per file
BATCH=2             # pairs per invocation for ioctl scenarios
PAIRS=60            # warmup 5 + runs 20 = 25 invocations; margin
OPEN_PAIRS=55       # open + open-final
WARMUP=5
RUNS=20
RESULTS="$HERE/results"

# RT-pin the whole hyperfine run when passwordless sudo allows it, so
# every timed child inherits SCHED_FIFO without per-invocation sudo cost.
RT_WRAP=""
if sudo -n true 2>/dev/null; then
	RT_WRAP="sudo -n chrt -f 50 taskset -c 14"
fi
echo "== rt wrap: ${RT_WRAP:-none (plain host scheduling)}"

cc -O2 -Wall -Wextra -o "$HERE/esame" "$HERE/esame.c"
mkdir -p "$RESULTS"

echo "== host: $(uname -r), root fs: $(findmnt -no FSTYPE,SOURCE /)"
findmnt -no OPTIONS / | sed 's/^/   mount: /'

echo "== building pools under $ROOT (~4 GiB, one-time)"
rm -rf "$ROOT"
mkdir -p "$ROOT"

# Large scenario data is single-use; schedule a transient user timer to
# remove it 6h from now (per-experiments/ convention). The unit name is
# derived from the root path, so a rerun within 6h keeps the existing
# timer covering the same path. Only approved scratch roots are touched.
case "$ROOT" in
/var/tmp/*|/tmp/opencode/*)
	ESC=$(systemd-escape "$ROOT" 2>/dev/null) || ESC=
	ESC=${ESC#-} # systemd-escape of an absolute path keeps a leading dash
	if [ -n "$ESC" ] && systemd-run --user --on-active=6h \
		--unit="esame-cleanup-$ESC" \
		/usr/bin/rm -rf -- "$ROOT" >/dev/null 2>&1; then
		echo "== cleanup scheduled: esame-cleanup-$ESC.timer (6h) -> rm -rf $ROOT"
	elif [ -n "$ESC" ] && systemctl --user quiet is-active \
		"esame-cleanup-$ESC.timer" 2>/dev/null; then
		echo "== cleanup already scheduled earlier (esame-cleanup-$ESC.timer)"
	else
		echo "!! no cleanup timer scheduled; remove $ROOT manually when done"
	fi
	;;
*)
	echo "!! root outside /var/tmp or /tmp/opencode: no auto cleanup for $ROOT"
	;;
esac

for pool in s-fresh; do
	"$HERE/esame" setup "$ROOT" fresh "$pool" 5 "$BLOCKS" "$BS"
done
"$HERE/esame" setup "$ROOT" shared s-shared  4 "$BLOCKS" "$BS"
"$HERE/esame" setup "$ROOT" differ s-differ  4 "$BLOCKS" "$BS"
"$HERE/esame" setup "$ROOT" fresh  open      "$OPEN_PAIRS" "$BLOCKS" "$BS"
for pool in fresh1 fresh16 fresh128 freshall; do
	"$HERE/esame" setup "$ROOT" fresh "$pool" "$PAIRS" "$BLOCKS" "$BS"
done
"$HERE/esame" setup "$ROOT" shared shared1   "$PAIRS" "$BLOCKS" "$BS"
"$HERE/esame" setup "$ROOT" shared sharedall "$PAIRS" "$BLOCKS" "$BS"
"$HERE/esame" setup "$ROOT" differ differ1   "$PAIRS" "$BLOCKS" "$BS"
"$HERE/esame" setup "$ROOT" differ differall "$PAIRS" "$BLOCKS" "$BS"

echo "== dedupe sanity (fiemap): fresh b unshared, shared b shared"
"$HERE/esame" fiemap "$ROOT/fresh1/pair-000000/b"
"$HERE/esame" fiemap "$ROOT/shared1/pair-000000/b"
"$HERE/esame" fiemap "$ROOT/shared1/pair-000000/a"

ES="$HERE/esame"
c1=$((BLOCKS))
c16=$((BLOCKS / 16))
c128=$((BLOCKS / 128))

echo "== smoke: one invocation of each scenario before timing (s-* pools)"
"$ES" run "$ROOT" open   s-fresh  1 "$c1"   1   "$BLOCKS" "$BS"
"$ES" run "$ROOT" fresh  s-fresh  1 "$c1"   1   "$BLOCKS" "$BS"
"$ES" run "$ROOT" fresh  s-fresh  1 "$c16"  16  "$BLOCKS" "$BS"
"$ES" run "$ROOT" fresh  s-fresh  1 "$c128" 128 "$BLOCKS" "$BS"
"$ES" run "$ROOT" fresh  s-fresh  1 1       all "$BLOCKS" "$BS"
"$ES" run "$ROOT" shared s-shared "$BATCH" "$c1" 1   "$BLOCKS" "$BS"
"$ES" run "$ROOT" shared s-shared "$BATCH" 1    all "$BLOCKS" "$BS"
"$ES" run "$ROOT" differ s-differ "$BATCH" "$c1" 1   "$BLOCKS" "$BS"
"$ES" run "$ROOT" differ s-differ "$BATCH" 1    all "$BLOCKS" "$BS"

echo "== settling: sync + 10s idle so setup writeback/discard tails drain"
sync
sleep 10

echo "== hyperfine: warmup $WARMUP, runs $RUNS (direct exec${RT_WRAP:+, RT-pinned})"
$RT_WRAP hyperfine -N -w "$WARMUP" -r "$RUNS" \
	--export-json "$RESULTS/results.json" \
	--export-markdown "$RESULTS/results.md" \
	-n "open (no ioctl)" \
	"$ES run $ROOT open open 1 $c1 1 $BLOCKS $BS" \
	-n "fresh k=1 (2048x4KiB)" \
	"$ES run $ROOT fresh fresh1 $BATCH $c1 1 $BLOCKS $BS" \
	-n "fresh k=16 (128x64KiB)" \
	"$ES run $ROOT fresh fresh16 $BATCH $c16 16 $BLOCKS $BS" \
	-n "fresh k=128 (16x512KiB)" \
	"$ES run $ROOT fresh fresh128 $BATCH $c128 128 $BLOCKS $BS" \
	-n "fresh all (2x4MiB)" \
	"$ES run $ROOT fresh freshall $BATCH 1 all $BLOCKS $BS" \
	-n "shared k=1 (2048x4KiB)" \
	"$ES run $ROOT shared shared1 $BATCH $c1 1 $BLOCKS $BS" \
	-n "shared all (2x4MiB)" \
	"$ES run $ROOT shared sharedall $BATCH 1 all $BLOCKS $BS" \
	-n "differ k=1 (2048x4KiB)" \
	"$ES run $ROOT differ differ1 $BATCH $c1 1 $BLOCKS $BS" \
	-n "differ all (2x4MiB)" \
	"$ES run $ROOT differ differall $BATCH 1 all $BLOCKS $BS" \
	-n "open-final (drift check)" \
	"$ES run $ROOT open open 1 $c1 1 $BLOCKS $BS"

echo "== derived per-call costs (open-median subtracted)"
python3 "$HERE/summarize.py" "$RESULTS/results.json" "$BS" "$BLOCKS" "$BATCH" \
	> "$RESULTS/summary.txt"
cat "$RESULTS/summary.txt"
