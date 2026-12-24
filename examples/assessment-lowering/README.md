# Action-free assessment and optional mirror lowering

> [!NOTE]
> **Historical pre-`0.13` prototype specimen.** This archived patch harness
> replays a pre-`0.13` commit (`22ecb404987f28eaa93dfa413b5d9d73c1529853`) and
> is retained as design evidence for the `0.13.0` observation/effect split. For
> active `0.13.0` consumers, use
> [`examples/reconcile`](/examples/reconcile/README.md) (`QuiescentSync` /
> `PartsV7` via `experimental-continuation`),
> [`examples/cursor`](/examples/cursor/README.md) (`Walker` +
> `ObservationPolicy`), or
> [`examples/correspondence`](/examples/correspondence/README.md) (multi-tree
> correspondence specimens).

This Linux/Rust specimen binds one donor and two receivers. A has no `new`;
B has a real `new` with an empty child and a directory where the donor has a
regular file. The assessor owns neutral descent and postorder counts. Only A
can request mirror work, using the same observations. The fixture adds a
donor-only symlink so execution needs a literal link that neither assessment
requested.

From the repository root:

```sh
examples/assessment-lowering/run.sh
examples/assessment-lowering/run.sh --regression  # also needs cargo-nextest and clippy
```

The runner archives the first-wave commit
`22ecb404987f28eaa93dfa413b5d9d73c1529853` into a fresh directory under
`.test-agent/assessment-lowering/`, checks and applies
[`prototype.patch`](prototype.patch), and copies in
[`specimen.rs`](specimen.rs). The patch enables a scratch-only Cargo feature.
The printed build directory is kept for inspection; the checkout and its
production manifests are not patched. The optional regression run uses a second,
short-path archive under `~/.cache/opencode/tmp/` for the existing tests that
bind Unix sockets at paths relative to their manifests. It canonicalizes one
fixture path in that copy to remove literal `../..` components before the
socket bind.

The eight tests cover observation alone, validated preparation without writes,
a late injected link-acquisition error, actual mirror with and without reuse
in the recursive kernel, parity with the stock inspector's selected projection,
binding refusals, and an independent B observation failure. Tests print donor
listing, metadata and link-attempt counters as well as actual effect progress.

The [experiment report](/design/execution/assessment-lowering1.sol62h.md)
explains the validation boundary, fixture preconditions, and what the result
supports for the observation/work split. The
[first-wave example](/examples/assessment-first/README.md) remains the control
for wider traversal and stock coordinated behavior.
