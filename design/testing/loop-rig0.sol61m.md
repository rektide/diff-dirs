---
type: Implementation
title: Owned loop Btrfs correctness-test rig
description: Delivered support crate with selectable compression, explicit capability skips, bounded fixture data and an external cleanup guardian; real mount execution awaits privileges.
resource: /design/testing/loop-rig0.sol61m.md
status: partially-implemented
generated: { by: "model:openai/gpt-6.1-sol#medium", at: 2026-11-02 }
sources:
  - resource: "opencode://ses_e61b46566ffepjbUHB3WwYrJZd"
    title: Commissioned build wave implements and checks the loop-filesystem correctness rig without touching benchmark mounts
  - resource: /Cargo.toml
    title: Domain-grouped workspace crate placement
  - resource: /transfer/sync/Cargo.toml
    title: Existing tempfile and rustix dependency conventions
  - resource: /tree/observe/src/tests.rs
    title: Existing small owned-fixture Cargo test style
  - resource: /design/comparison/reflink0.gpt6a.md
    title: Tiny real Btrfs acceptance fixtures and compression-sensitive FIEMAP limits
  - resource: /support/filesystem/src/lib.rs
    title: Implemented direct-mode builder, skip result, owner and fixture helper
  - resource: /support/filesystem/src/guardian.sh
    title: Mounted-resource lifecycle independent of Rust unwinding
  - resource: /support/filesystem/tests/btrfs.rs
    title: Two real-filesystem FICLONE smoke tests with capability skip reporting
verification:
  method: Cargo package tests with uncaptured diagnostics, package all-target Clippy, shell syntax checking and targeted Markdown OKF checking
  scope: Two unit tests executed; both real Btrfs smoke bodies skipped because effective CAP_SYS_ADMIN is absent. No loop mount, FICLONE, live teardown, abort cleanup, FIEMAP or dedupe execution is claimed.
---

# Delivered shape and boundary

The unpublished `diff-dirs-test-filesystem` crate lives in
[`support/filesystem`](../../support/filesystem/README.md), newly creating that
domain group in this checkout. The commission mentioned an existing `support/`,
but initial directory inspection found none. Placement follows the existing
`tree/<concern>`, `transfer/<concern>`, `perf/<concern>` and `app/<concern>` shape;
the directory does not repeat the registry package name.

The implementation is present and compiles. Status remains **partially-implemented**
in this report because privileged acceptance has not run. No production consumer
is wired to the support crate, and no FIEMAP observer or FIDEDUPERANGE executor was
authorized or added.

## API and resources

- `LoopBtrfsBuilder::new(label).compression(...).mount_option(...).create()`
  returns `io::Result<Availability<LoopBtrfs>>`. `Skipped(reason)` is distinct from
  an ordinary I/O error. Direct `CAP_SYS_ADMIN` and required tools are checked
  before allocating scratch; no sudo is attempted.
- A sparse 256 MiB image is formatted with `mkfs.btrfs`, assigned a loop device,
  and mounted under a unique ignored `target/loop-rig/` directory. Compression
  choices are `compress=no` and `compress=zstd:3`; extra options are literal
  arguments, not shell fragments. Loop allocation/mount rejection skips, while
  formatting and cleanup failure are errors. Invalid caller options can produce
  a setup skip; the reason remains visible in diagnostics.
- `root()` exposes the owned mount. Explicit `close()` reports cleanup failures;
  Drop invokes the same cleanup and logs failures during unwinding.
- An external shell guardian owns setup and teardown, blocking on a pipe held by
  the Rust owner. Pipe EOF after return, panic or owner abort starts unmount,
  explicit loop detach and image/directory removal. Ignoring SIGPIPE preserves
  EXIT cleanup if the owner disappears before the readiness reply. Abort cleanup
  is asynchronous and is not yet runtime-verified here.
- Failed unmount/detach preserves backing storage with diagnostics; there is no
  automatic stale cleanup. Host/guardian death or inherited control pipes remain
  explicit limits, not a claimed universal abort guarantee.
- `tiny_fixture` supplies 24 regular files (~3 MiB) alternating compressible and
  pseudorandom bytes, partial-block tails, one empty file and one all-hole file.
  This is foundation material, not the complete future extent-test matrix.

The two smoke tests select each compression policy independently, build the
fixture, FICLONE one file, check different inodes, receiver link count, byte
identity, receiver-write isolation and explicit teardown directory removal.
Mount policy alone is not evidence of compressed extents: future FIEMAP tests
must establish actual representation before asserting their case was covered.

## Verification on this machine

Commands run from `/home/rektide/src/diff-dirs`:

```sh
cargo fmt -p diff-dirs-test-filesystem
cargo test -p diff-dirs-test-filesystem -- --nocapture
cargo clippy -p diff-dirs-test-filesystem --all-targets -- -D warnings
sh -n support/filesystem/src/guardian.sh
```

The two unit tests passed: capability-zero clean-skip policy, and bounded fixture
payload/empty/all-hole contents on an ordinary temporary directory. Both smoke
tests reported `SKIP ... direct mode needs CAP_SYS_ADMIN; no sudo attempted`.
Cargo counts early-return skips as `ok`; the uncaptured diagnostic is the actual
execution distinction. Zero doctests were discovered. Clippy passed without
warnings and shell syntax checking passed. The focused suite was rerun after the
guardian SIGPIPE correction. No full-workspace test claim is made.

Host inspection found all four principal tools (`mkfs.btrfs`, `losetup`, `mount`,
`umount`) but `/proc/self/status` reported `CapEff: 0000000000000000`, UID 1000.
Thus **no sparse image, mount, FICLONE, unmount, detach or abort cleanup ran**.
There is no repository nextest configuration; the established Cargo harness was
used even though cargo-nextest is installed. Markdown files were checked with
Rekon's explicit-file `check --okf` command.

## Checkpoints and autonomous forks

- `wnltrylq` (`7b3763c0`): support crate, workspace registration/lock and tests.
- `wonktrnl` (`08dbca0a`): preserve cleanup on owner loss before READY via SIGPIPE
  handling. This saves the predecessor and correction separately.
- Documentation/index are a subsequent explicit-path checkpoint.

Choices made within commission: `support/filesystem` rather than perf tooling;
`target/loop-rig` rather than `.test-agent`; direct capability mode without sudo;
an external guardian rather than falsely claiming Drop handles abort; regular
Cargo tests with explicit runtime skip diagnostics. No benchmark was run, no
performance result changed, and `/mnt/alchemical` was never accessed.

## Related reading

- [Donor-sharing design](../comparison/reflink0.gpt6a.md#cost-and-bounded-verification-before-implementation-acceptance):
  this rig equips its tiny filesystem acceptance matrix but does not implement
  its proof, policy, or executor changes.
- [Crate usage and lifecycle limits](../../support/filesystem/README.md):
  maintained entrypoint for future test consumers and privileged execution.
- [Design reading map](../index.md#filesystem-correctness-testing): distinguishes
  this correctness infrastructure from measurement methods and benchmarking.
