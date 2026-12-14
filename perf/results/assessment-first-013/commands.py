#!/usr/bin/env python3
"""Paired release JW control and candidate on disposable, isolated workspaces."""
import csv
import json
import os
from pathlib import Path
import resource
import shutil
import subprocess
import sys
import tempfile
import time

here = Path(__file__).resolve().parent
jj = Path("/usr/local/bin/jj")
count = 256
leaves = 8


def isolated(base):
    env = dict(PATH=f"{jj.parent}:/usr/bin:/bin", LC_ALL="C", JJ_CONFIG="", JJ_USER="Cutover",
               JJ_EMAIL="fixture@example.invalid", JJ_EDITOR="true", GIT_CONFIG_NOSYSTEM="1",
               GIT_CONFIG_GLOBAL="/dev/null")
    for key in ["TMPDIR", "HOME", "XDG_CACHE_HOME", "XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_STATE_HOME"]:
        root = base / key
        root.mkdir()
        env[key] = str(root)
    return env


def run(cmd, cwd, env, mask):
    r = subprocess.run(cmd, cwd=cwd, env=env, umask=mask, capture_output=True, text=True)
    if r.returncode:
        raise RuntimeError((cmd, r.returncode, r.stderr, r.stdout[-2500:]))
    return r.stdout


def seed(base, env, mask):
    root = base / "repo"
    run([jj, "git", "init", "--no-colocate", root], base, env, mask)
    (root / ".gitignore").write_text("node_modules/\ncache/\n")
    for i in range(32):
        (root / f"tracked{i:02}").write_bytes(f"tracked{i}".encode() * 64)
    run([jj, "commit", "-m", "Fixture"], root, env, mask)
    for i in range(count):
        folder = root / "node_modules" / f"p{i:04}"
        folder.mkdir(parents=True)
        for j in range(leaves):
            (folder / f"f{j}").write_bytes(f"data-{i}-{j}".encode() * 16)
    return root


def trial(arm, n, rep, mask, out, trace=False):
    with tempfile.TemporaryDirectory(dir=here) as name:
        base = Path(name)
        env = isolated(base)
        root = seed(base, env, mask)
        jw = here / arm / "target/release/jw"
        names = ["a", "b"][:n]
        targets = [base / f"repo.{lane}" for lane in names]
        payload = "node_modules"
        options = ["--from", root, "--copy-ignored", payload]
        for phase in ["add", "clean", "mixed"]:
            if phase == "mixed":
                shutil.rmtree(targets[0] / payload / "p0001" if n == 1 else targets[0] / payload)
                (targets[-1] / payload / "p0000/f0").write_bytes(b"dirty")
                (targets[-1] / payload / "stale").write_bytes(b"stale")
            cmd = [jw, "add", *names, "--cow", "--no-colocate", "--no-links", "--no-bookmark", *options] if phase == "add" else [
                jw, "reseed", *names, *options, "--allow-unbookmarked", "--format=json"]
            if trace:
                cmd = ["strace", "-f", "-qq", "-s", "300", "-e", "trace=execve,renameat2,ioctl,openat",
                       "-o", here / f"{arm}-{n}-{phase}-{mask:04o}.trace", *cmd]
            before = resource.getrusage(resource.RUSAGE_CHILDREN)
            start = time.monotonic_ns()
            stdout = run(cmd, root, env, mask)
            wall = (time.monotonic_ns() - start) // 1000
            after = resource.getrusage(resource.RUSAGE_CHILDREN)
            row = [arm, n, rep, f"{mask:04o}", phase, wall,
                   round(1e6 * (after.ru_utime - before.ru_utime)), round(1e6 * (after.ru_stime - before.ru_stime))]
            if phase != "add":
                data = json.loads(stdout)
                if rep == 0:
                    (here / f"{mode}-{arm}-{n}-{phase}.json").write_text(stdout)
                assert len(data["receivers"]) == n
                assert all(r["native"]["manifest"]["complete"] and r["ordinary"]["report"]["satisfied"] for r in data["receivers"])
                ops = [r["ordinary"]["report"]["completed"] for r in data["receivers"]]
                refl = sum(int(o["files_reflinked"]) for o in ops)
                assert refl == (0 if phase == "clean" else (leaves if n == 1 else leaves*count) + 1), ops
                assert sum(int(o["files_removed"]) for o in ops) == int(phase == "mixed")
                assert not any(int(o["files_copied"]) for o in ops)
                row.extend([data["timings"]["ordinary_ms"], refl, data["source_diagnostics"]["native"]["declared"]["metadata_acquisitions"]])
            else:
                row.extend(["", "", ""])
            for t in targets:
                assert not (t / payload / "stale").exists()
                assert (t / "tracked00").read_bytes() == (root / "tracked00").read_bytes()
                for i in range(count):
                    for j in range(leaves):
                        f = f"node_modules/p{i:04}/f{j}"
                        assert (t / f).read_bytes() == (root / f).read_bytes()
                        src, dst = (root / f).stat(), (t / f).stat()
                        assert src.st_ino != dst.st_ino and src.st_mtime_ns == dst.st_mtime_ns
            out.writerow(row)


if __name__ == "__main__":
    mode = sys.argv[1]
    if mode == "large":
        count = 1500
    with (here / (mode + ".csv")).open("x", newline="") as log:
        out = csv.writer(log, lineterminator="\n")
        out.writerow("arm lanes rep umask phase wall_us user_us sys_us ordinary_ms reflinks declared_metadata".split())
        for rep in range(4 if mode in ("paired", "large") else 1):
            for n in ([1, 2] if mode == "paired" else [2]):
                for mask in ([0o077, 0o022] if mode == "trace" else [0o077 if rep in (0, 3) else 0o022]):
                    for arm in (["new"] if mode == "smoke" else (["old", "new"] if (rep+n)%2 else ["new", "old"])):
                        trial(arm, n, rep, mask, out, mode == "trace")
                        log.flush()
