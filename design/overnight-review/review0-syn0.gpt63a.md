---
type: ReviewSynthesis
title: "Keep the walker. Make the writer prove what it may change."
description: "Owner's decision guide after five independent reviews, their follow-ups, the serial test reconciliation and a later jj-waltz adapter check."
resource: /design/overnight-review/review0-syn0.gpt63a.md
status: draft
generated: { by: "model:openai/gpt-6.3-astra", at: "2026-12-15" }
sources:
  - resource: "opencode://ses_d846bc251ffejWyc2jcgqXghe7"
    title: "Joined both rounds, checked implementation and acceptance claims, ran the example and tested the later consumer."
  - resource: /design/overnight-review/README.md
    revision: 44ccece2
    title: "Review scope and commissioned questions."
  - resource: /design/architecture/overnight-session-assessment0.gem4cm.md
    revision: ecaee572f63da58dd7e8737cbeec86903081d6fb
    title: "Claims under review."
  - resource: /design/architecture/rfc2-acceptance0.gem4ch.md
    revision: 2ee56d7ff04ff6674e9c139143b404f02ae92a28
    title: "Required distinctions and acceptance gates."
  - resource: /README.md
    title: "Comparison and embedding contracts."
  - resource: /transfer/sync/README.md
    title: "Replacement, publication and stable-tree contract."
  - resource: /design/overnight-review/outcomes0.gpt63a.md
    revision: 303bd85f
    title: "Specimens, measurement denominators and adoption."
  - resource: /design/overnight-review/owner1.gpt63a.md
    revision: 992c1148
    title: "Qualified refresh advice and independent authorization check."
  - resource: /design/overnight-review/architecture0.gpt63a.md
    revision: 82501cc3
    title: "Caller model, lost distinctions and composition failures."
  - resource: /design/overnight-review/contracts1.gpt63a.md
    revision: d1dd7f58
    title: "Minimal authority and completion rules."
  - resource: /design/overnight-review/architecture0.glm53m.md
    revision: c45a764c
    title: "Architectural fit, positive controls and sharing trials."
  - resource: /design/overnight-review/sharing1.glm53m.md
    revision: 82024f63
    title: "Revised sharing, renewal and suite conclusions."
  - resource: /design/overnight-review/correctness0.gpt63a.md
    revision: 7352a3ae
    title: "Filesystem and reporting counterexamples."
  - resource: /design/overnight-review/replacement1.gpt63a.md
    revision: 3589ea53
    title: "Operation-specific failure windows."
  - resource: /design/overnight-review/correctness0.glm53m.md
    revision: e8ae7078
    title: "Single-request controls, compressed extents and policy interactions."
  - resource: /design/overnight-review/boundaries1.glm53m.md
    revision: e7d2d8a4
    title: "Independent reproduction and corrected peer-only exposure."
  - resource: /design/overnight-review/workspace0.gpt63a.md
    revision: 9d70ac54
    title: "Serial workspace run and isolated failures."
  - resource: /design/overnight-review/consumer0.gpt63a.md
    revision: 965a2d8a
    title: "Newer JW adoption, scope and feature checks."
  - resource: /examples/correspondence/src/main.rs
    title: "Generated-tree demonstration rerun during synthesis."
  - resource: /design/performance/cutover-log0.gem4nh.md
    title: "Published controls and replacement costs."
verification:
  method: "Compared the two review rounds to the specification, acceptance text and selected implementation paths. Reran the correspondence demo; separate consumer note records new checks. Other trials and suite results attributed inline."
  scope: "diff-dirs f0c6a150 to ecaee572 (code eb54db01); later JW d7de022a only where identified. Recommendations, not accepted changes."
---

# Keep the walker. Make the writer prove what it may change.

**The rebuild was worth it.** You can now ask several trees a cheap
question together, then spend the expensive work only where the answer
matters. I'd keep that design and the overnight hardening. I'd pause wider
use of selective writes and leave both optional repairs off. Even ordinary
`mirror` needs a safer failure path when the old copy matters.

One component (`Walker`) visits the trees directory by directory. You
can read one tree's results down a column, or look across a row to see
who has the same name. A separate writer (`SyncStream`) lets a policy pick
changes from that view and applies them as it goes. The reader knows *what
it saw*; only the caller knows *what it owns*. In a mirror, the donor is
the source of truth and the receiver is the copy being updated.

The most useful test of the design came from a file called `a`. It existed
only on the receiver. The reviewer supplied a list to the mirror:

| What the list said | What happened |
|---|---|
| Pass through `a` to reach something below it | Refused: a file blocks the way. `a` survived. |
| Look at `a` on the receiver only | Nothing to compare. `a` survived. |
| Both instructions, in either order | **Success. `a` was deleted.** |

The [first experiment](architecture0.gpt63a.md#1--a-union-can-invent-write-authority)
and [second reviewer's reproduction](boundaries1.glm53m.md) explain why
apparently reassuring tests passed. The guard works on each instruction.
Before it runs, the [merger](../../tree/inspect/src/observation.rs#L2974-L2984)
takes the donor lookup from the first instruction and treats `a` as the
destination of the second. The writer sees a two-sided mirror request.
When it finds no donor file, it removes the receiver's copy. Neither input
asked for a two-sided mirror of `a`.

**Sharing the work of looking something up must never grant new permission
to change it.** That's the architectural correction I'd make first.

## What you can use today

Run this from the repository root. It creates its own disposable trees:

```sh
TMPDIR="$HOME/.cache/opencode/tmp" cargo run --quiet --offline --locked --manifest-path examples/correspondence/Cargo.toml
```

Look at **Program 2: Directory Linker** first. Imagine assembling an SDK,
a compiler and a system image. Which files collide?

1. List names across the three trees. A file called `include` would hide
   another tree's `include/` directory. That's already a conflict.
2. Two regular-file names have multiple claimants. Compare just those
   bytes. The two `libz.so` copies match; the `libstdc++.so` copies differ.
   You now know where a human or application must choose.

I got eight directory listings and zero content comparisons, then **two
comparisons and zero new listings**. The [larger traced case](outcomes0.gpt63a.md#2-what-i-would-use-today)
opened none of 50 single-owner files for reading. If a tree declined to
show a file, say “only one copy *seen*.” The example demonstrates why.
The [ordinary CLI](../../README.md#cli-thin-wrapper) still compares two
trees and uses size and modification time for regular files.

Program 1, **Pick Two**, shows why the application owns the final decision.
Mix files freely and drives A+C need one extra byte. Require one base drive
per project and A+B win at six bytes. Keep this as an example: it can
[request work that cannot change the winner and quote a loose root file
it cannot reconstruct](architecture0.gpt63a.md#3--the-second-question-works-the-caller-still-owns-its-meaning).

For a write demonstration, [mirror all of an existing `docs/` to two
disposable receivers](owner1.gpt63a.md#1-would-i-still-recommend-the-focused-refresh).
One donor listing serves both; `cache/local` outside `docs` survives.
If `docs/` is the entire job, use those directories as roots. This proves
nothing about drift elsewhere.

## What to repair first

These are proposed priorities. The filesystem outcomes below were observed
on test trees. They don't establish damage to an operator's workspace.

### 1. Keep changes inside the selected names

For focused lists, reject conflicting duplicates before writing. Also handle a *single*
request where a donor file would replace a receiver directory. A narrower
instruction protecting `a/hidden` [didn't reach the recursive removal](correctness0.gpt63a.md#3-focus-can-widen-into-recursive-deletion).
The existing explicit refusal check worked. Keep that full inspection and
require permission to destroy the entire subtree. Precedence on this type
change is [an open decision](contracts1.gpt63a.md#1-where-should-a-focused-mirror-stop).

For extended attributes (tags stored on the file), two names can point
to the **same file** through a hardlink. Two reviewers saw a successful
repair [swap the source files' tags](boundaries1.glm53m.md). Refuse
in-place changes to multiply linked files before the first write, or
explicitly authorize making a private copy. Treat the workspace root as
a separate permission: [selecting just `cache/` in the newer jj-waltz (JW) adapter
also removed a workspace tag](consumer0.gpt63a.md), even without hardlinks.

**First test to fund:** write down the allowed changes *before* the engine
combines requests. Run the opening table, a deliberately authorized deletion,
the protected child with and without its restriction, and the alias and root
cases. Compare actual names, bytes, tags and reports against that list on
both sides. Preview agreeing with execution can merely repeat the same error.

### 2. Prepare the new copy before discarding the old one

This one **predates the overnight work and reaches default `mirror`**.
An unreadable donor file left the [old target file or entire directory
gone](correctness0.gpt63a.md#1-a-replacement-can-destroy-the-working-copy-before-preparation-succeeds).
Direct replacement deletes first. Zero completed installs can mean either
“nothing changed” or “the old name is gone.” The [contract](../../transfer/sync/README.md#safety-boundary-and-verification)
allows partial failure. I'd change the tradeoff.

I'd default to preparing a sibling file and renaming it into place. The
[256-replacement benchmark](../performance/cutover-log0.gem4nh.md#entry-12--post-annealing1--opt-in-xattr--pairwise-btrfs-sharing-yqoqutxx)
took a median 40.14 ms staged versus 33.09 ms direct. Stage directory-to-file transitions
separately; the existing leaf setting doesn't cover them. Report each
removal even if installation fails. Test a **readable** donor whose clone
fails: just opening it earlier [doesn't protect the old copy](replacement1.gpt63a.md).
JW [chooses direct replacement itself](file:///home/rektide/src/jj-waltz/transfer/workspace/src/streaming.rs#L601-L608);
changing the library default alone would miss it.

### 3. Keep the answer true across a pause or failure

Check only `docs/a`, leaving `docs/local` untouched. [Same trees, same
policy](outcomes0.gpt63a.md#same-files-three-different-answers-about-coverage):
the writer correctly says partial; a read-only sync summary can say clean;
resuming after `docs` closes can turn partial into complete. The
[parent remembers the narrow check](../../tree/compare/src/walker.rs#L1755-L1763)
but its [saved state drops it](../../tree/compare/src/walker.rs#L1143-L1161).
This is separate from a caller changing policy during a pause.

Use one answer for readers and writers: what was examined and by which test,
what required work remains, and how the operation ended. Today an exact
byte check can be [labeled as a size/time check](correctness0.gpt63a.md#4-a-partial-question-can-come-back-clean-or-complete),
and a [requested `lost/old` never reached](architecture0.gpt63a.md#1--a-union-can-invent-write-authority)
can still yield `satisfied=true`. A deliberate exclusion differs from an
unanswered request.

[The current checkpoint format (V6) can withhold
credit](contracts1.gpt63a.md#2-what-must-survive-a-pause) where evidence was
lost; exact parity needs more saved information. Compare every legal pause
with an uninterrupted run. Also [check immediately after cleanup fails](correctness0.gpt63a.md#5-a-snapshot-can-report-success-after-a-known-publication-error):
the new tree was visible **and** the operation failed. The final report
got both right; the intermediate snapshot still claimed success.

### 4. Keep storage measurements distinct from repair

A hardlink shares a file; a reflink gives separate files shared disk
blocks. Keep the probe that asks which is true. A completed copy cannot
answer it. On one Btrfs target [two successful renewals still shared zero
bytes](correctness0.gpt63a.md#new-trigger-ensureshared-can-keep-renewing-without-fixing-sharing).
Compressed or tiny files can instead be *unknown*. Rewriting every unknown
can repeat forever. [Require a fresh measurement](sharing1.glm53m.md)
before reporting verified sharing; distinguish attempts, unknowns and
failures. Keep unconditional renewal separate and reject conflicting options.

**Adoption changed during review.** At JW `d7de022a`, both repair switches
exist and default off. The [default CLI build lacks the block probe](consumer0.gpt63a.md#the-sharing-test-passed-without-checking-block-sharing);
its adapter test passed by splitting a hardlink alone. Test an independent
copy by itself before counting this as delivered repair.

## How much of the plan held up?

Against the [five accepted waves](../architecture/rfc2-acceptance0.gem4ch.md#2-commissioned-sequential-build-waves):

| Wave | Judgment after both rounds |
|---|---|
| 1 · Comparison and onboarding | Keep the recovered exact-read tests. [Active tutorials](outcomes0.gpt63a.md#4-who-benefits-yet) still call retired APIs or pass the wrong arguments. Compile and run them. |
| 2 · Two applications | The second question works. Pick Two's limits belong in that example. |
| 3 · Skip work early and select regions | Strongest investment: each receiver can decline a name before paying for metadata. Listing still costs work. Combined write permissions need step 1 above. |
| 4 · Reports | [All three required end states passed](outcomes0.gpt63a.md#2-what-i-would-use-today), including publication followed by failure. Keep the internal accounting; fix intermediate and resumed answers before exposing a general reporting API. |
| 5 · Cross-tree API | Keep peer census and grouped rows. A [misleading peer removal preview](boundaries1.glm53m.md#2--peer-binding-no-reachable-writer--severity-revised) has **no built-in writer**. Use `TargetCensus`. Workspace verification remains open. |

The [numbers](outcomes0.gpt63a.md#3-what-the-numbers-buy) show less wasted
work: the filtered search fell from 8,154 allocation requests at cutover to
2,838. But with useful work fixed, increasing rejected pairs from 64 to
4,096 still raised requests from 1,040 to 17,180. The 4.26× improvement
counts probes in one merge on one name ordering. Disabled repairs avoided
the specific extra system calls traced, but the cell grew 200 → 208 bytes
and Unix gained an unconditional `libc` dependency. The [earlier JW timings](outcomes0.gpt63a.md#4-who-benefits-yet)
measured different revisions and changed direction with payload size.

Use the [serial workspace result](workspace0.gpt63a.md): **309/312** at
`077`. Changing the file creation mask to `022` cleared only the permission
count on the three-test rerun. A disconnected performance recorder and a
Python-file policy check still failed. Neither explains the filesystem cases.

**Why keep one engine?** The [positive controls](architecture0.glm53m.md#boundary-tests-i-ran-and-what-they-showed)
and [counterexamples](architecture0.gpt63a.md#what-a-caller-now-has-to-understand)
point to the same conclusion. Sharing the walk works. The failures arise
when a later step loses part of the request, acts on more names than it
owns, or forgets what happened. Fix those handoffs in the common path.
In particular, JW [makes its own repair decisions](file:///home/rektide/src/jj-waltz/transfer/workspace/src/streaming.rs#L800-L875).
A hardlink check only in the library's default mirror policy would leave
that caller exposed. Put it where the engine actually writes the tag.
