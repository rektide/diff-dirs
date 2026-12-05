#!/usr/bin/env python3
"""Verify short Linux x86-64 strace runs used the requested publication path."""

import argparse
import csv
from pathlib import Path
import re
import sys

PACKAGE = re.compile(r"/receiver/node_modules/\.bun/(?:layer-\d+/)*(package-\d{5})")
LEAF = re.compile(r"/?(file-\d+)\x22")
RESULT = re.compile(r" = (\d+)<")
DIRECTORY_ARG = re.compile(r"(?:newfstatat|statx)\((\d+)<[^>]+>, \x22file-")
RENAME_DIRFD = re.compile(r"renameat2?\((\d+)<[^>]+>, \x22\.diff-dirs-sync-[^\x22]+\x22, (\d+)<")
CLOSE = re.compile(r"close\((\d+)<")


def evidence(trace, mode, packages):
    expected = 8 * packages
    relative = mode in ("reopen", "held-relative")
    stat_call = "statx" if mode in ("stock", "indexed", "uncached") else "newfstatat"
    rename_call = "rename" if stat_call == "statx" else "renameat"
    opens, closes, peak, clones, stage_opens, publishes = 0, 0, 0, 0, 0, 0
    live = set()
    previous = {}
    for line in trace.read_text().splitlines():
        task, call = line.split(maxsplit=1)
        last = previous.get(task, "")
        previous[task] = call
        package = PACKAGE.search(call)
        if not package:
            continue
        component = package[1]
        if call.startswith("openat(") and "O_PATH" in call:
            fd = RESULT.search(call)
            assert fd, call
            live.add((task, fd[1]))
            opens += 1
            peak = max(peak, len(live))
        elif fd := CLOSE.match(call):
            if (task, fd[1]) in live:
                assert call.endswith(" = 0"), call
                live.remove((task, fd[1]))
                closes += 1
        elif call.startswith("openat(AT_FDCWD") and ".diff-dirs-sync-" in call and "O_EXCL" in call:
            stage_opens += 1
        elif call.startswith("ioctl(") and "FICLONE" in call and ".diff-dirs-sync-" in call:
            assert call.endswith(" = 0"), call
            clones += 1

        leaf = LEAF.search(call)
        if not leaf:
            continue
        if call.startswith(("rename(", "renameat(", "renameat2(")) and ".diff-dirs-sync-" in call:
            assert last.startswith(f"{stat_call}(") and "AT_SYMLINK_NOFOLLOW" in last and "ENOENT" in last, last
            assert PACKAGE.search(last)[1] == component and LEAF.search(last)[1] == leaf[1], (last, call)
            checked = DIRECTORY_ARG.match(last)
            assert bool(checked) == relative, last
            assert call.startswith(f"{rename_call}(") and call.endswith(" = 0"), call
            if relative:
                descriptors = RENAME_DIRFD.match(call)
                assert descriptors and descriptors[1] == descriptors[2] == checked[1], (last, call)
                assert (task, descriptors[1]) in live, call
            else:
                assert "AT_FDCWD<" in last and len(PACKAGE.findall(call)) == 2, (last, call)
                if rename_call == "renameat":
                    assert call.count("AT_FDCWD<") == 2, call
            publishes += 1
    expected_opens = (
        expected if mode == "reopen" else packages if mode in ("held-absolute", "held-relative") else 0
    )
    assert publishes == clones == stage_opens == expected, (trace, publishes, clones, stage_opens)
    assert opens == closes == expected_opens and not live, (trace, opens, closes, live)
    assert peak == int(expected_opens > 0), (trace, peak)
    return dict(
        mode=mode, payload_publications=publishes, fstat_kind=stat_call, rename=rename_call,
        fd_relative=relative, parent_opens=opens, parent_closes=closes, peak_parent_fds=peak,
        absolute_stage_opens=stage_opens, successful_ficlones=clones,
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    output = parser.parse_args().output
    with (output / "strace-runs.csv").open() as file:
        rows = list(csv.DictReader(file))
    writer = None
    for row in rows:
        stem = f"{row['shape']}-{row['packages']}-{int(row['repeat']):02d}-{row['mode']}"
        facts = evidence(output / f"{stem}.strace", row["mode"], int(row["packages"]))
        if writer is None:
            writer = csv.DictWriter(sys.stdout, facts.keys(), delimiter="\t", lineterminator="\n")
            writer.writeheader()
        writer.writerow(facts)


if __name__ == "__main__":
    main()
