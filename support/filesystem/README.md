---
type: Guide
title: Owned loop-filesystem correctness fixtures
description: Direct-mode Btrfs setup, capability skips, bounded fixtures and external cleanup ownership.
resource: /support/filesystem/README.md
status: implemented
generated: { by: "model:openai/gpt-6.1-sol#medium", at: 2026-11-02 }
sources:
  - resource: "opencode://ses_e61b46566ffepjbUHB3WwYrJZd"
    title: Implements the commissioned loop Btrfs correctness rig and documents privilege and cleanup limits
  - resource: /design/comparison/reflink0.gpt6a.md
    title: Tiny real-filesystem acceptance cases and compressed-extent soundness limits
  - resource: /support/filesystem/src/lib.rs
    title: Builder, availability result, guardian owner and small fixture
  - resource: /support/filesystem/src/guardian.sh
    title: External mount and teardown lifecycle
---

# Loop Btrfs correctness fixtures

This unpublished test-support crate is **not a benchmark rig**. It does not use
or modify `/mnt/alchemical`, the performance harness, or performance results.
Add it as a dev-dependency in filesystem-dependent crates as needed; no production
crate depends on it today.

```rust,no_run
use diff_dirs_test_filesystem::{Availability, Compression, LoopBtrfsBuilder, tiny_fixture};

let rig = match LoopBtrfsBuilder::new("extent-test")
    .compression(Compression::Zstd3)
    .create()?
{
    Availability::Ready(rig) => rig,
    Availability::Skipped(reason) => {
        eprintln!("SKIP extent-test: {reason}");
        return Ok::<(), std::io::Error>(());
    }
};
let files = tiny_fixture(&rig.root().join("data"))?;
assert_eq!(files.len(), 26);
rig.close()?;
# Ok::<(), std::io::Error>(())
```

## Prerequisites and honest skips

- Linux, `btrfs-progs` (`mkfs.btrfs`), util-linux (`losetup`, `mount`, `umount`),
  shell/core utilities, kernel Btrfs and loop support.
- Direct effective `CAP_SYS_ADMIN` is required. Missing tools or capability return
  `Availability::Skipped` before allocating scratch. This version never invokes
  sudo and never prompts; a privileged/integrated strategy is a future builder seam.
- Loop-device allocation or mount rejection also returns `Skipped`, with the
  command's diagnostic on stderr. A bad caller mount option is therefore a setup
  skip too, not proof of a valid configuration. Formatting, scratch I/O, cleanup
  and assertions after a successful mount are errors, not skips.
- `Compression::None` selects `compress=no`; `Zstd3` selects `compress=zstd:3`.
  `mount_option` adds other options as literal command arguments. Tests must inspect
  real extent flags before claiming compressed or uncompressed *extent* coverage;
  a mount policy does not establish individual-file storage representation.

Run with the established Cargo test harness (no repository nextest config):

```sh
cargo test -p diff-dirs-test-filesystem -- --nocapture
```

Rust's stable test harness has no dynamic skipped result. Smoke tests print an
explicit `SKIP` and return; Cargo counts these as `ok`. Always retain `--nocapture`
output and report actual filesystem execution separately. Nextest may also run the
crate, but is not needed for setup.

## Scratch, cleanup, and limits

Each run owns a unique `target/loop-rig/<label>-<random>/` directory under this
checkout, a sparse 256 MiB image, one loop device and one mount. This is ignored
scratch, not retained evidence. Labels accept ASCII letters, digits and hyphens.
The tiny helper writes 24 files (about 3 MiB, mixed compressible/pseudorandom data,
including partial-block tails), an empty file and an all-hole file. It flushes
payloads, but makes no FIEMAP/sharing claims and does not run deduplication.

The external shell guardian creates and owns the mount. `close()` closes its
control pipe, waits for unmount/detach/removal, and reports cleanup failure. Drop
does the same on ordinary return or panic unwinding, logging errors. Owner process
abort/SIGKILL also closes the pipe, letting the independently running guardian
clean up. Abort cleanup is asynchronous, not a promise that the mount disappears
before the owner exits. Close all filesystem handles and do not leave subprocesses
working in the mount before dropping the rig.

If unmount or detach fails, the guardian deliberately preserves the image and
prints its location/device instead of deleting backing storage. Inspect those
specific resources and unmount/detach/remove them deliberately. There is no broad
automatic stale-rig pruning. Host crash, simultaneous guardian termination,
inherited control pipes, and abrupt machine shutdown cannot be solved by Drop or
this guardian. No cleanup guarantee is claimed for those cases. The implementation
report records which lifecycle paths have actually been exercised.

See [implementation and verification](../../design/testing/loop-rig0.sol61m.md)
and the [future observation/executor acceptance cases](../../design/comparison/reflink0.gpt6a.md#cost-and-bounded-verification-before-implementation-acceptance).
