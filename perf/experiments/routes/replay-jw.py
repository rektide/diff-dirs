#!/usr/bin/env python3
"""Replay one serial, one-receiver run-jw.py trace; validate against live counters."""

import argparse
from bisect import bisect_left
from collections import Counter, defaultdict
import csv
from functools import cache
import json
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parents[3]
FIXTURE = re.compile(rb"^(.*/trial-[^/]+)/(donor|receiver)(?:/|$)")
POLICIES = ("whole", "finish", "active")
SCOPED = {"stream-effect", "coordinated-inspection"}
ACTIVE = {"current", "active-ancestor", "shared-ancestry", "active-staging"}


def within(path, root):
    return path == root or path.startswith(root.rstrip(b"/") + b"/")


def coordinate(encoded):
    path = bytes.fromhex(encoded).rstrip(b"/") or b"/"
    assert path.startswith(b"/") and not any(p in (b".", b"..") for p in path.split(b"/"))
    return path


def prefixes(path):
    yield b"/"
    prefix = b""
    for part in path.split(b"/")[1:]:
        if part:
            prefix += b"/" + part
            yield prefix


def staging_owner(path):
    return path.split(b"/.diff-dirs-sync-", 1)[0]


class Index:
    """A path set with component-prefix deletion and exact parent invalidation."""

    def __init__(self):
        self.paths = []
        self.peak = 0

    def admit(self, path, keep):
        i = bisect_left(self.paths, path)
        if i < len(self.paths) and self.paths[i] == path:
            return False
        if keep:
            self.paths.insert(i, path)
            self.peak = max(self.peak, len(self.paths))
        return True

    def discard(self, path):
        i = bisect_left(self.paths, path)
        if i < len(self.paths) and self.paths[i] == path:
            self.paths.pop(i)

    def subtree(self, path):
        if path == b"/":
            self.paths.clear()
            return
        self.discard(path)
        # Descendants occupy [path + '/', path + '0') in byte order.
        del self.paths[bisect_left(self.paths, path + b"/"):bisect_left(self.paths, path + b"0")]


class Scopes:
    def __init__(self):
        self.active = defaultdict(list)
        self.finished = set()
        self.seen = set()
        self.revisited = set()

    def enter(self, side, path):
        stack = self.active[side]
        assert not stack or within(path, stack[-1]), "expected nested one-lane scopes"
        stack.append(path)

    def leave(self, side, path):
        assert self.active[side].pop() == path, "unmatched scope return"
        if path in self.seen:
            self.finished.add(path)
            self.revisited.discard(path)

    def close(self):
        assert not any(self.active.values()), "unfinished scope in successful fixture"

    def lifetime(self, side, path):
        if side == "shared":
            return "shared-ancestry"
        if side == "staging":
            owner = staging_owner(path)
            if owner in self.active["destination"]:
                return "active-staging"
            return "finished-outside-scope" if owner in self.finished else "unmarked"
        stack = self.active[side]
        if stack:
            if stack[-1] == path:
                return "current"
            if within(stack[-1], path):
                return "active-ancestor"
            if within(path, stack[-1]):
                return "descendant-before-enter" if path not in self.finished else "finished-outside-scope"
        return "finished-outside-scope" if path in self.finished else "unmarked"

    def observe(self, path, reused_after_owner_finish):
        self.seen.add(path)
        if (path in self.finished or reused_after_owner_finish) and path not in self.revisited:
            self.revisited.add(path)
            return True
        return False


class Epoch:
    def __init__(self, role):
        self.role = role
        self.scopes = Scopes()
        self.indices = {policy: Index() for policy in POLICIES}
        self.stats = Counter(epochs=1)
        self.observed = set()


class Fixture:
    def __init__(self, root):
        self.source = root + b"/donor"
        self.destination = root + b"/receiver"

    def side(self, path):
        if within(path, self.source):
            return "source"
        if within(path, self.destination):
            if any(p.startswith(b".diff-dirs-sync-") for p in path[len(self.destination):].split(b"/")):
                return "staging"
            return "destination"
        return "shared" if within(self.source, path) and within(self.destination, path) else "outside"


@cache
def need(caller, line, is_reseed):
    # Intended facts at the requesting boundary for the pinned JW adapter.
    # Unknown sites remain visible; they cannot inherit a claim from the type
    # that symlink_metadata happens to return.
    relative = re.search(r"(?:^|/)((?:tree|transfer)/[^:]+)$", caller)
    if not relative:
        return "unknown"
    source = ROOT / relative[1]
    if not source.is_file():
        return "unknown"
    lines = source.read_text().splitlines()
    if not 0 < int(line) <= len(lines):
        return "unknown"
    text = lines[int(line) - 1]
    if ".permissions()" in text:
        return "permissions"
    match source.name:
        case "declared.rs" if "epoch.directory(&prefix)" in text:
            return "identity-metadata" if is_reseed else "route/kind"
        case "seed.rs" if "kernel::route(&epoch, root)" in text:
            return "route/kind"  # JW materialize_clone uses NoCheck.
        case "runner.rs" if "match epoch.directory(&frame.job.place.output)" in text:
            return "existence/kind"
        case "kernel.rs" if "route(epoch, self.parent)" in text:
            return "route/kind"
        case "roots.rs" | "shared.rs" | "epoch.rs" | "mod.rs" if "epoch.directory(" in text or "self.directory(parent)" in text:
            return "route/kind"
        case "opaque.rs" if "kernel::route(" in text:
            return "route/kind"
        case _:
            return "unknown"


def replay(trace, counts):
    roles = {}
    fixture = None
    trailer = None
    with trace.open() as rows:
        for row in rows:
            fields = row.rstrip("\n").split("\t")
            if fields[0] == "D":
                roles[fields[1]] = fields[2]
            if fields[0] == "Q":
                match = FIXTURE.match(coordinate(fields[-1]))
                if match:
                    if fixture is None:
                        fixture = Fixture(match[1])
                    assert fixture.source == match[1] + b"/donor", "multiple fixture roots"
            trailer = fields
    if trailer != ["Z", "serial"] or fixture is None:
        raise ValueError("expected a complete serial run-jw.py event stream")
    is_reseed = "coordinated-inspection" in roles.values()
    epochs = {}
    comparison = Scopes()
    totals = defaultdict(Counter)
    lookups = defaultdict(Counter)
    insertions = Counter()
    scope_returns = Counter()
    peak_process = Counter()

    with trace.open() as rows:
        for row in rows:
            op, *fields = row.rstrip("\n").split("\t")
            if op == "Z":
                break
            if op in ("B", "C"):
                source, target = map(coordinate, fields)
                assert within(source, fixture.source) and within(target, fixture.destination)
                transition = comparison.enter if op == "B" else comparison.leave
                for side, path in (("source", source), ("destination", target)):
                    transition(side, path)
                    if op == "C":
                        scope_returns["comparison", side] += 1
                continue
            key, *fields = fields
            if op == "E":
                assert key not in epochs
                epochs[key] = Epoch(roles[key])
                continue
            epoch = epochs[key]
            role = epoch.role
            scopes = comparison if role == "coordinated-inspection" else epoch.scopes
            if op == "D":
                epoch.scopes.close()
                total = totals[role]
                total.update(epoch.stats)
                for policy, index in epoch.indices.items():
                    total[f"{policy}_peak_epoch"] = max(total[f"{policy}_peak_epoch"], index.peak)
                del epochs[key]
                continue
            path = coordinate(fields[-1])
            side = fixture.side(path)
            if op in ("+", "-"):
                assert role == "stream-effect", "replay only defines serial stream effects"
                if op == "+":
                    scopes.enter(side, path)
                else:
                    scopes.leave(side, path)
                    scope_returns["effect", side] += 1
                    epoch.indices["finish"].subtree(path)
                    epoch.indices["active"].subtree(path)
            elif op == "I":
                for index in epoch.indices.values():
                    index.subtree(path)
                    if path != b"/":
                        index.discard(path.rpartition(b"/")[0] or b"/")
            elif op == "A":
                for index in epoch.indices.values():
                    index.discard(path)
            elif op == "P":
                lifetime = scopes.lifetime(side, path) if role in SCOPED else "unmarked"
                insertions[role, side, lifetime] += 1
                epoch.observed.add(path)
                for policy, index in epoch.indices.items():
                    if policy != "active" or role not in SCOPED or lifetime in ACTIVE:
                        index.admit(path, True)
            elif op == "Q":
                caller, line, attempts, _ = fields
                attempts = int(attempts)
                steps = list(prefixes(path))
                assert 0 <= attempts <= len(steps)
                requested_need = need(caller, line, is_reseed)
                requested_lifetime = scopes.lifetime(side, path) if role in SCOPED else "unmarked"
                lookups[role, side, requested_lifetime, requested_need]["requests"] += 1
                epoch.stats.update(requests=1, prefixes=attempts, none_reads=attempts)
                for prefix in steps[:attempts]:
                    prefix_side = fixture.side(prefix)
                    lifetime = scopes.lifetime(prefix_side, prefix) if role in SCOPED else "unmarked"
                    demand = requested_need if prefix == path else "route/kind"
                    bucket = lookups[role, prefix_side, lifetime, demand]
                    bucket["prefixes"] += 1
                    in_epoch = prefix in epoch.observed
                    earlier = prefix in scopes.seen
                    epoch.observed.add(prefix)
                    retired_stage = prefix_side == "staging" and lifetime == "finished-outside-scope" and earlier
                    revisited = scopes.observe(prefix, retired_stage) if role in SCOPED else False
                    if revisited:
                        bucket["first_lookup_after_finish"] += 1
                    underlying = {}
                    for policy, index in epoch.indices.items():
                        keep = policy != "active" or role not in SCOPED or lifetime in ACTIVE
                        underlying[policy] = index.admit(prefix, keep)
                        bucket[f"{policy}_reads"] += underlying[policy]
                        epoch.stats[f"{policy}_reads"] += underlying[policy]
                    if revisited:
                        bucket["after_finish_whole_reads"] += underlying["whole"]
                    if underlying["whole"]:
                        bucket["same_epoch_invalidated_reads"] += in_epoch
                        bucket["read_after_earlier_group"] += role == "coordinated-inspection" and earlier and not in_epoch
                    bucket["finish_added_reads"] += underlying["finish"] and not underlying["whole"]
                    bucket["active_added_reads"] += underlying["active"] and not underlying["whole"]
            else:
                raise ValueError(f"unknown event: {op}")
            for policy in POLICIES:
                peak_process[policy] = max(peak_process[policy], sum(len(e.indices[policy].paths) for e in epochs.values()))

    assert not epochs
    comparison.close()
    with counts.open() as rows:
        observed = {row["role"]: row for row in csv.DictReader(rows, delimiter="\t")}
    assert set(totals) == set(observed)
    for role, row in observed.items():
        actual = [int(row[key]) for key in ("epochs", "requests", "prefixes", "reads", "peak_epoch")]
        expected = [totals[role][key] for key in ("epochs", "requests", "prefixes", "whole_reads", "whole_peak_epoch")]
        assert actual == expected, (role, actual, expected)
    return dict(
        scope="clean-reseed" if is_reseed else "fresh-add",
        whole_replay_matches_live_counts=True,
        observed_trace_bytes=trace.stat().st_size,
        process_index_peaks={**peak_process, "none": 0},
        roles=totals,
        scope_returns=[dict(scope=scope, side=side, count=count) for (scope, side), count in sorted(scope_returns.items())],
        acquired_insertions=[dict(role=role, side=side, lifetime=lifetime, count=count)
                             for (role, side, lifetime), count in sorted(insertions.items())],
        lookups=[dict(role=role, side=side, lifetime=lifetime, need=demand, **counts)
                 for (role, side, lifetime, demand), counts in sorted(lookups.items())],
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("trace", type=Path, help="one run-jw.py .trace; matching .counts must exist")
    args = parser.parse_args()
    print(json.dumps(replay(args.trace, args.trace.with_suffix(".counts")), indent=2, sort_keys=True))
