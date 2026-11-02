# Run only via the Rust owner, with an exclusively owned scratch directory.
# stdin EOF also arrives after owner abort/SIGKILL; no Rust destructor is needed.
set -eu
base=$1
options=$2
device=
mounted=no
cleanup() {
    status=$?
    trap - EXIT HUP INT TERM
    if [ "$mounted" = yes ]; then
        if ! umount "$base/root"; then
            echo "loop-rig: unmount failed; preserving $base and $device" >&2
            exit 1
        fi
    fi
    if [ -n "$device" ]; then
        if ! losetup --detach "$device"; then
            echo "loop-rig: detach failed; preserving $base and $device" >&2
            exit 1
        fi
    fi
    rm -rf -- "$base"
    exit "$status"
}
trap cleanup EXIT
trap 'exit 1' HUP INT TERM
# Owner death before READY closes stdout too. Turn EPIPE into a command failure
# so set -e runs EXIT cleanup rather than terminating the shell via SIGPIPE.
trap '' PIPE
mkdir "$base/root"
# truncate creates a sparse image; never preallocate a large test payload.
truncate -s 256M "$base/image"
mkfs.btrfs -q -f "$base/image" >&2
if ! device=$(losetup --find --show "$base/image"); then
    echo 'SKIP: no usable loop device' >&2
    exit 77
fi
if ! mount -t btrfs -o "$options" "$device" "$base/root"; then
    echo 'SKIP: loop Btrfs mount unavailable (privilege/kernel/options)' >&2
    exit 77
fi
mounted=yes
echo READY
# Block until explicit close, panic unwinding, or owner process death closes pipe.
cat >/dev/null
