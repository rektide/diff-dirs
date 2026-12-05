#!/usr/bin/env python3
"""Exercise the selected-root specimen on an owned reflink-capable filesystem."""

import argparse
from collections import Counter
from contextlib import contextmanager
import csv
import errno
import fcntl
import hashlib
import json
import os
from pathlib import Path
import random
import re
import resource
import shutil
import stat
import subprocess
import tempfile
import time


REPO = Path(__file__).resolve().parents[3]
MODES = ("visible", "staged", "direct", "visible-patched")
STAMP = 1_700_000_000_123_456_789
CLOCK_FIELDS = ("transfer_ns", "process_ns", "user_s", "system_s")
PROGRESS_FIELDS = (
    "files_reflinked",
    "bytes_reflinked",
    "files_copied",
    "bytes_copied",
    "symlinks_created",
    "directories_created",
    "directory_permissions_set",
)


@contextmanager
def owned_case(parent):
    directory = Path(tempfile.mkdtemp(prefix="case-", dir=parent))
    try:
        yield directory
    finally:
        # Restore modes only in this disposable tree, without following symlinks.
        for here, dirs, _ in os.walk(directory, followlinks=False):
            os.chmod(here, 0o700)
            for name in dirs:
                child = Path(here) / name
                if not child.is_symlink():
                    child.chmod(0o700)
        shutil.rmtree(directory)


def run(prog, *args, **kwargs):
    return subprocess.run([prog, *args], check=True, text=True, **kwargs)


def invoke(build, mode, source, dest, event="none", trace=None, inject=False):
    binary = build / ("visible" if mode == "visible" else "experiment")
    arm = "visible" if mode == "visible-patched" else mode
    command = [binary, arm, source, dest, event]
    if trace:
        syscalls = "mkdir,mkdirat,rename,renameat,renameat2,ioctl"
        options = []
        if inject:
            syscalls += ",openat,unlinkat,unlink,rmdir"
            options = ["-e", "inject=ioctl:error=EIO:when=3"]
        command = [
            "strace",
            "-qq",
            "-y",
            "-o",
            trace,
            "-e",
            f"trace={syscalls}",
            *options,
            *command,
        ]

    before = resource.getrusage(resource.RUSAGE_CHILDREN)
    started = time.perf_counter_ns()
    receipt = run(*command, capture_output=True)
    elapsed = time.perf_counter_ns() - started
    after = resource.getrusage(resource.RUSAGE_CHILDREN)
    row = {
        "process_ns": elapsed,
        "user_s": after.ru_utime - before.ru_utime,
        "system_s": after.ru_stime - before.ru_stime,
    }
    for line in receipt.stdout.splitlines():
        name, sep, value = line.partition("\t")
        assert sep, receipt.stdout
        if name == "outcome":
            status, duration, *progress = value.split("\t")
            row.update(status=status, transfer_ns=int(duration))
            row.update(zip(PROGRESS_FIELDS, map(int, progress), strict=True))
        else:
            row[name] = value
    assert "status" in row, receipt.stdout
    return row


def inventory(root, exclude=False):
    """Record file mtime/mode/content, directory mode and literal link targets."""
    entries = {}

    def visit(path, key):
        attrs = path.lstat()
        if stat.S_ISLNK(attrs.st_mode):
            entries[key] = ("link", os.readlink(path))
        elif stat.S_ISDIR(attrs.st_mode):
            entries[key] = ("directory", stat.S_IMODE(attrs.st_mode))
            for child in sorted(path.iterdir()):
                if not (exclude and child.name == "__excluded__"):
                    visit(child, key / child.name)
        elif stat.S_ISREG(attrs.st_mode):
            entries[key] = (
                "file",
                stat.S_IMODE(attrs.st_mode),
                attrs.st_mtime_ns,
                attrs.st_size,
                hashlib.sha256(path.read_bytes()).hexdigest(),
            )
        else:
            raise RuntimeError(f"unsupported entry in fixture: {path}")

    visit(root, Path("."))
    return entries


def counts(entries):
    types = Counter(values[0] for values in entries.values())
    return {
        "files_reflinked": types["file"],
        "bytes_reflinked": sum(v[3] for v in entries.values() if v[0] == "file"),
        "files_copied": 0,
        "bytes_copied": 0,
        "symlinks_created": types["link"],
        "directories_created": types["directory"],
    }


def verify_success(row, entries, target):
    assert row["status"] == "ok", row
    for field, value in counts(entries).items():
        assert row[field] == value, (field, row, value)
    assert inventory(target) == entries, target
    assert no_arenas(target), target


def no_arenas(target):
    # The caller owns this fresh parent. No other operation can make an arena here.
    return not any(target.parent.glob(".diff-dirs-sync-*"))


def regular(path, data, mode):
    path.write_bytes(data)
    path.chmod(mode)
    os.utime(path, ns=(STAMP, STAMP))


def semantic_fixture(source, fail=False):
    (source / "a-first").mkdir(parents=True)
    (source / "z-last").mkdir()
    data = random.Random(742037).randbytes(256 * 1024)
    regular(source / "a-first/first", data, 0o640)
    regular(source / "executable", bytes(range(64)), 0o751)
    if fail:
        os.mkfifo(source / "z-last/second")
    else:
        regular(source / "z-last/second", b"second\n", 0o444)
    (source / "dangling").symlink_to("../not/there")
    (source / "literal").symlink_to("./a-first/../a-first/first")
    os.utime(source / "dangling", ns=(STAMP, STAMP), follow_symlinks=False)
    # Early exclusion is meaningful: this name would fail ordinary installation.
    os.mkfifo(source / "__excluded__")
    (source / "a-first").chmod(0o550)
    (source / "z-last").chmod(0o500)
    source.chmod(0o550)
    os.utime(source, ns=(STAMP, STAMP))
    return data


def shared_map(path):
    output = run("xfs_io", "-r", "-c", "fiemap -v", path, capture_output=True).stdout
    extents = []
    for line in output.splitlines():
        match = re.search(
            r"\[(\d+)\.\.(\d+)\]:\s+(\d+)\.\.(\d+)\s+\d+\s+(0x[0-9a-f]+)", line
        )
        assert "hole" not in line, output
        if match:
            first, last, start, end = map(int, match.groups()[:4])
            flags = int(match[5], 16)
            assert flags & 0x2000 and end >= start > 0, output
            extents.append((first, last, start, end))
    assert (
        extents
        and extents[0][0] == 0
        and (extents[-1][1] + 1) * 512 == path.stat().st_size
    ), output
    return extents


def independent(source, target, data):
    for path in (source, target):
        with path.open("rb") as file:
            os.fsync(file.fileno())
    assert source.stat().st_ino != target.stat().st_ino
    assert shared_map(source) == shared_map(target)
    for path, peer, fill in ((target, source, b"y"), (source, target, b"z")):
        peer_data = peer.read_bytes()
        with path.open("r+b") as file:
            file.write(fill * 8192)
            file.flush()
            os.fsync(file.fileno())
        assert path.read_bytes() == fill * 8192 + data[8192:]
        assert peer.read_bytes() == peer_data


def assert_progress(row, **expected):
    actual = {field: row[field] for field in PROGRESS_FIELDS}
    assert actual == {field: expected.get(field, 0) for field in PROGRESS_FIELDS}, row


def verify_failure(mode, scenario, row, target, data, trace, collider_inode):
    assert row["status"] == "err", row
    code, _, planned, secondary, detail = row["failure"].split("\t", 4)
    assert secondary == "0", row
    if scenario == "already-empty":
        assert "midpoint" not in row and "target already exists" in detail, row
        assert target.stat().st_ino == collider_inode and not list(target.iterdir())
    elif scenario == "public-parent":
        assert "midpoint" not in row and "mode-0700 parent" in detail, row
        assert (
            not os.path.lexists(target)
            and stat.S_IMODE(target.parent.stat().st_mode) == 0o755
        )
    else:
        assert int(planned) > 0, row

    if scenario in {"selected-fifo", "clone-eio"}:
        if scenario == "selected-fifo":
            assert "z-last/second" in detail, row
        else:
            assert code == f"Some({errno.EIO})" and "prepare reflink" in detail, row
            (injected,) = (
                line for line in trace.read_text().splitlines() if "(INJECTED)" in line
            )
            assert "FICLONE" in injected, injected
            if mode == "direct":
                # The output descriptor already points at the incomplete final
                # leaf inside the private root, not the public target.
                assert re.search(
                    r"/\.diff-dirs-sync-[^/]+/z-last/second>", injected
                ), injected
        if mode == "visible":
            assert_progress(
                row,
                files_reflinked=2,
                bytes_reflinked=len(data) + 64,
                symlinks_created=2,
                directories_created=3,
                directory_permissions_set=3,
            )
            assert (target / "a-first/first").read_bytes() == data
            assert (target / "a-first").stat().st_mode & 0o777 == 0o550
            assert not list((target / "z-last").iterdir())
            return
        assert not os.path.lexists(target)
    elif scenario not in {"already-empty", "public-parent"}:
        assert code == f"Some({errno.EEXIST})", row
        assert (
            "publish absent experimental root" in detail
            and target.lstat().st_ino == int(row["collider"])
        ), row
        if scenario == "empty-dir":
            assert target.is_dir() and not list(target.iterdir())
        elif scenario == "full-dir":
            assert (target / "sentinel").read_bytes() == b"keep"
            assert [p.name for p in target.iterdir()] == ["sentinel"]
        elif scenario == "file":
            assert target.is_file() and target.read_bytes() == b"\0" * 123
        elif scenario == "symlink":
            assert target.is_symlink() and os.readlink(target) == "nowhere"
    assert_progress(row)


def semantic_cases(build, output):
    rows = []
    collisions = {"empty-dir", "full-dir", "file", "symlink"}
    for mode in ("visible", "staged", "direct"):
        scenarios = ["success", "selected-fifo", "clone-eio", "already-empty"]
        if mode != "visible":
            scenarios += ["public-parent", *sorted(collisions)]
        for scenario in scenarios:
            with owned_case(output) as case:
                source, target = case / "source", case / "target"
                data = semantic_fixture(source, fail=scenario == "selected-fifo")
                sibling = case / "sibling"
                sibling.write_bytes(b"external to the selected root")
                collider_inode = None
                if scenario == "already-empty":
                    target.mkdir()
                    collider_inode = target.stat().st_ino
                elif scenario == "public-parent":
                    case.chmod(0o755)
                inject = scenario == "clone-eio"
                trace = output / f"{mode}-fault.strace" if inject else None
                event = scenario if scenario in collisions else "observe"
                row = invoke(
                    build, mode, source, target, event=event, trace=trace, inject=inject
                )
                assert sibling.read_bytes() == b"external to the selected root"
                assert no_arenas(target), row
                if scenario not in {"already-empty", "public-parent"}:
                    midpoint = (
                        "true\ttrue\t[]" if mode == "visible" else "false\tfalse\t[448]"
                    )
                    assert row["midpoint"] == midpoint, row
                if scenario == "success":
                    verify_success(row, inventory(source, exclude=True), target)
                    assert target.stat().st_mtime_ns != source.stat().st_mtime_ns
                    assert (target / "dangling").lstat().st_mtime_ns != STAMP
                    independent(
                        source / "a-first/first", target / "a-first/first", data
                    )
                    row["fiemap_shared_and_writes_independent"] = True
                else:
                    verify_failure(
                        mode, scenario, row, target, data, trace, collider_inode
                    )
                    row["failure"] = re.sub(
                        re.escape(str(case)) + r"/?", "", row["failure"]
                    )
                rows.append(
                    {
                        "mode": mode,
                        "scenario": scenario,
                        **{k: v for k, v in row.items() if k not in CLOCK_FIELDS},
                    }
                )
    (output / "semantics.json").write_text(json.dumps(rows, indent=2) + "\n")
    print(f"verified {len(rows)} semantic cases", flush=True)


def synthetic_fixture(source, packages):
    source.mkdir()
    source.chmod(0o755)
    for i in range(packages):
        package = source / f"pkg-{i:04d}"
        package.mkdir()
        package.chmod(0o755)
        for j in range(8):
            data = f"package {i} leaf {j}\n".encode() * 8
            regular(package / f"leaf-{j}", data, 0o644 if j < 7 else 0o755)


def traced_counts(trace):
    observed = Counter()
    with trace.open() as lines:
        for line in lines:
            if not line.endswith("= 0\n"):
                continue
            if line.startswith(("mkdir(", "mkdirat(")) and re.search(
                r'/\.diff-dirs-sync-\d+-[^/"]+"', line
            ):
                observed["arenas"] += 1
            elif line.startswith(("rename(", "renameat(")):
                observed["leaf_renames"] += 1
            elif line.startswith("renameat2(") and "RENAME_NOREPLACE" in line:
                observed["absent_root_renames"] += 1
            elif line.startswith("ioctl(") and "FICLONE" in line:
                observed["ficlones"] += 1
    return {
        label: observed[label]
        for label in ("arenas", "leaf_renames", "absent_root_renames", "ficlones")
    }


def verify_counts(mode, entries, observed):
    leaves = sum(v[0] in {"file", "link"} for v in entries.values())
    parents = {p.parent for p, v in entries.items() if v[0] in {"file", "link"}}
    private = mode in {"staged", "direct"}
    assert observed == {
        "arenas": int(private) + (len(parents) if mode != "direct" else 0),
        "leaf_renames": leaves if mode != "direct" else 0,
        "absent_root_renames": int(private),
        "ficlones": counts(entries)["files_reflinked"],
    }, observed


def measurements(options, output):
    fixtures = [(str(n), n) for n in options.scales]
    if options.payload:
        fixtures.append(("payload", options.payload))

    fixture_info = {}
    layouts = {}
    for label, origin in fixtures:
        start = time.perf_counter()
        source = output / f"source-{label}"
        if isinstance(origin, int):
            synthetic_fixture(source, origin)
        else:
            run("cp", "-a", "--reflink=always", "--", origin, source)
        entries = inventory(source, exclude=True)
        fingerprint = hashlib.sha256()
        for key, values in entries.items():
            fingerprint.update(
                repr((os.fsencode(key), values)).encode(
                    "utf-8", errors="backslashreplace"
                )
            )
            fingerprint.update(b"\n")
        fixture_info[label] = {
            "origin": str(origin),
            "inventory_sha256": fingerprint.hexdigest(),
            **counts(entries),
            "setup_and_initial_inventory_s": time.perf_counter() - start,
        }
        layouts[label] = (source, entries)

    with (output / "timing.csv").open("w") as receipt:
        columns = (
            "fixture",
            "round",
            "position",
            "mode",
            *CLOCK_FIELDS,
            *PROGRESS_FIELDS,
        )
        writer = csv.DictWriter(receipt, columns, lineterminator="\n")
        writer.writeheader()
        for repeat in range(options.repeats):
            for label, _ in fixtures[:: 1 if repeat % 2 == 0 else -1]:
                source, entries = layouts[label]
                order = MODES if repeat // len(MODES) % 2 == 0 else MODES[::-1]
                rotation = repeat % len(MODES)
                for position, mode in enumerate(order[rotation:] + order[:rotation]):
                    with owned_case(output) as case:
                        dest = case / "target"
                        row = invoke(options.build, mode, source, dest)
                        verify_success(row, entries, dest)
                    writer.writerow(
                        {
                            "fixture": label,
                            "round": repeat,
                            "position": position,
                            "mode": mode,
                            **{
                                field: row[field]
                                for field in (*CLOCK_FIELDS, *PROGRESS_FIELDS)
                            },
                        }
                    )
                    receipt.flush()
                    print(
                        label,
                        repeat,
                        mode,
                        round(row["transfer_ns"] / 1e6, 1),
                        "ms",
                        flush=True,
                    )

    with (output / "syscalls.csv").open("w") as receipt:
        writer = csv.DictWriter(
            receipt,
            (
                "fixture",
                "mode",
                "arenas",
                "leaf_renames",
                "absent_root_renames",
                "ficlones",
            ),
            lineterminator="\n",
        )
        writer.writeheader()
        for label, _ in fixtures:
            source, entries = layouts[label]
            for mode in ("visible", "staged", "direct"):
                trace = output / f"{label}-{mode}.strace"
                with owned_case(output) as case:
                    dest = case / "target"
                    row = invoke(options.build, mode, source, dest, trace=trace)
                    verify_success(row, entries, dest)
                observed = traced_counts(trace)
                verify_counts(mode, entries, observed)
                writer.writerow({"fixture": label, "mode": mode, **observed})
        for source, entries in layouts.values():
            assert inventory(source, exclude=True) == entries, source

    return fixture_info


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("build", type=lambda path: Path(path).resolve(strict=True))
    parser.add_argument("output", type=lambda path: Path(path).resolve())
    parser.add_argument("--repeats", type=int, default=8)
    parser.add_argument("--scales", nargs="+", type=int, default=[750, 1500])
    parser.add_argument("--payload", type=lambda path: Path(path).resolve(strict=True))
    parser.add_argument("--semantic-only", action="store_true")
    options = parser.parse_args()
    if (
        options.repeats < 1
        or any(n < 1 for n in options.scales)
        or len(set(options.scales)) != len(options.scales)
    ):
        parser.error("use positive repeats and distinct positive scales")
    if options.payload and (
        not options.payload.is_dir() or options.payload in options.output.parents
    ):
        parser.error("payload must be a directory outside the output ancestry")

    os.umask(0o077)
    options.output.mkdir()
    semantic_cases(options.build, options.output)
    fixtures = {}
    if not options.semantic_only:
        (REPO / ".test-agent").mkdir(exist_ok=True)
        with (REPO / ".test-agent/sol-transfer-measure.lock").open("a") as lock:
            fcntl.flock(lock, fcntl.LOCK_EX)
            fixtures = measurements(options, options.output)
    (options.output / "run.json").write_text(
        json.dumps(
            {
                "base": (options.build / "base.txt").read_text().strip(),
                "rustc": (options.build / "rustc.txt").read_text().splitlines(),
                "binaries": (options.build / "sha256.txt").read_text().splitlines(),
                "filesystem": run(
                    "stat", "-f", "-c", "%T", options.output, capture_output=True
                ).stdout.strip(),
                "kernel": os.uname().release,
                "machine": os.uname().machine,
                "repeats": options.repeats,
                "fixtures": fixtures,
            },
            indent=2,
        )
        + "\n"
    )


if __name__ == "__main__":
    main()
