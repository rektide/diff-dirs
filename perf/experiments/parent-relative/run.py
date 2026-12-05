#!/usr/bin/env python3
"""Compare actual fresh JW CoW adds on private, matched payloads."""

import argparse
import csv
import fcntl
import json
import os
from pathlib import Path
import resource
import shutil
import stat
import subprocess
import tempfile
import time

HERE = Path(__file__).resolve().parent
LOCK = HERE.parents[2] / ".test-agent/sol-transfer-measure.lock"
MODES = ("stock", "indexed", "uncached", "absolute-at", "reopen", "held-absolute", "held-relative")
SHAPES = ("broad", "deep")
LEAVES = 8
DEEP = tuple(f"layer-{i:02d}" for i in range(24))


def package_root(workspace, shape):
    base = workspace / "node_modules/.bun"
    return base.joinpath(*DEEP) if shape == "deep" else base


def write_payload(donor, shape, packages):
    root = package_root(donor, shape)
    root.mkdir(parents=True)
    for folder in range(packages):
        package = root / f"package-{folder:05d}"
        package.mkdir()
        for leaf in range(LEAVES):
            path = package / f"file-{leaf}"
            path.write_bytes(f"{folder}:{leaf}\n".encode())
            os.chmod(path, 0o644 if leaf % 2 == 0 else 0o751)
            t = 1700000000000000000 + (folder * LEAVES + leaf) * 391
            os.utime(path, ns=(t, t))


def verify(donor, receiver, shape, packages):
    def directories(workspace):
        root = workspace / "node_modules"
        stack = [root]
        while stack:
            current = stack.pop()
            mode = current.lstat().st_mode
            assert stat.S_ISDIR(mode), current
            names = sorted(current.iterdir())
            yield current.relative_to(root), mode, [n.name for n in names]
            stack.extend(reversed([n for n in names if not n.name.startswith("file-")]))

    assert list(directories(receiver)) == list(directories(donor)), receiver
    for folder in range(packages):
        for leaf in range(LEAVES):
            name = Path(f"package-{folder:05d}") / f"file-{leaf}"
            source, target = (package_root(root, shape) / name for root in (donor, receiver))
            x, y = source.lstat(), target.lstat()
            assert (x.st_mode, x.st_mtime_ns) == (y.st_mode, y.st_mtime_ns), target
            assert target.read_bytes() == source.read_bytes(), target


def trial(args, output, repeat, order, shape, packages, mode):
    stem = f"{shape}-{packages}-{repeat:02d}-{mode}"
    with tempfile.TemporaryDirectory(prefix="case-", dir=output) as path:
        case = Path(path)
        donor, receiver = case / "donor", case / "receiver"
        env = {
            key: value for key, value in os.environ.items()
            if not key.startswith(("JJ_", "JW_", "JUI_", "GIT_", "XDG_", "DIFF_DIRS_"))
        }
        for key, name in (("HOME", "home"), ("XDG_CONFIG_HOME", "config"), ("XDG_STATE_HOME", "state"),
                          ("XDG_CACHE_HOME", "cache"), ("XDG_DATA_HOME", "data"), ("TMPDIR", "tmp")):
            dest = case / name
            dest.mkdir()
            env[key] = str(dest)
        env.update(JJ_USER="Parent publication experiment", JJ_EMAIL="experiment@example.invalid",
                   LC_ALL="C", PATH=f"{output / 'bin'}:{env['PATH']}")
        setup = dict(cwd=case, env=env, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
        try:
            subprocess.run([args.jj, "git", "init", "--no-colocate", donor], **setup)
            (donor / ".gitignore").write_text("node_modules/\n")
            subprocess.run([args.jj, "commit", "-m", "Track ignore rule"], **(setup | {"cwd": donor}))
        except subprocess.CalledProcessError as failure:
            raise RuntimeError(failure.stderr.decode(errors="replace")) from failure
        write_payload(donor, shape, packages)
        binary = args.build / ("jw-stock" if mode == "stock" else "jw-experiment")
        if mode == "uncached":
            env["DIFF_DIRS_ROUTE_POLICY"] = "none"
        if mode not in ("stock", "indexed", "uncached"):
            env["DIFF_DIRS_PARENT_LAYOUT"] = mode
        if args.observe == "counts":
            env["DIFF_DIRS_ROUTE_COUNTS"] = str(output / f"{stem}.counts")
        command = [binary, "add", "receiver", "--from", donor, "--path", receiver, "--cow",
                   "--no-colocate", "--no-links", "--no-bookmark", "--copy-ignored", "node_modules"]
        if args.observe == "strace":
            command = [
                "strace", "-f", "-qq", "-yy", "-s", "1024",
                "-e", "trace=openat,statx,newfstatat,rename,renameat,renameat2,close,ioctl,rmdir,mkdir",
                "-o", output / f"{stem}.strace", *command,
            ]
        with (output / f"{stem}.out").open("wb") as out, (output / f"{stem}.err").open("wb") as err:
            before = resource.getrusage(resource.RUSAGE_CHILDREN)
            start = time.perf_counter_ns()
            subprocess.run(command, cwd=donor, env=env, check=True, stdout=out, stderr=err)
            wall_ns = time.perf_counter_ns() - start
            after = resource.getrusage(resource.RUSAGE_CHILDREN)
        verify(donor, receiver, shape, packages)
    return dict(
        shape=shape, packages=packages, mode=mode, repeat=repeat, order=order, wall_ns=wall_ns,
        user_us=round((after.ru_utime - before.ru_utime) * 1e6),
        system_us=round((after.ru_stime - before.ru_stime) * 1e6),
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("build", type=Path)
    parser.add_argument("output", type=Path, help="new output directory on a reflink filesystem")
    parser.add_argument("--jj", type=Path, required=True)
    parser.add_argument("--packages", type=int, nargs="+", default=[750, 1500])
    parser.add_argument("--shapes", nargs="+", choices=SHAPES, default=SHAPES)
    parser.add_argument("--modes", nargs="+", choices=MODES, default=MODES)
    parser.add_argument("--repeats", type=int, default=7)
    parser.add_argument("--observe", choices=("counts", "strace"))
    args = parser.parse_args()
    for values in (args.packages, args.shapes, args.modes):
        if len(set(values)) != len(values):
            parser.error("repeat counts, shapes, or modes with --repeats")
    if min(*args.packages, args.repeats) < 1:
        parser.error("positive package and repeat counts required")
    if args.observe == "counts" and "stock" in args.modes:
        parser.error("stock has no route counter: pass the experiment modes explicitly")
    args.build = args.build.resolve(strict=True)
    args.jj = args.jj.resolve(strict=True)
    output = args.output.resolve()
    output.mkdir()
    (output / "bin").mkdir()
    (output / "bin/jj").symlink_to(args.jj)
    LOCK.parent.mkdir(exist_ok=True)
    with LOCK.open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        (output / "run.json").write_text(json.dumps(dict(
            packages=args.packages, shapes=args.shapes, deep_components=list(DEEP), leaves_per_package=LEAVES,
            repeats=args.repeats, modes=args.modes, observe=args.observe,
            jj_version=subprocess.check_output([args.jj, "--version"], text=True).strip(),
            mount=subprocess.check_output(["findmnt", "-no", "FSTYPE,OPTIONS", "-T", output], text=True).strip(),
            kernel=os.uname().release, strace=shutil.which("strace") if args.observe == "strace" else None,
            binaries=(args.build / "sha256.txt").read_text(), compiler=(args.build / "rustc.txt").read_text(),
            diff_dirs_revision=(args.build / "diff-dirs-revision").read_text().strip(),
            jw_revision=(args.build / "jw-revision").read_text().strip(),
            patch_hash=(args.build / "patch-sha256.txt").read_text().split()[0],
        ), indent=2) + "\n")
        name = "timing.csv" if args.observe is None else f"{args.observe}-runs.csv"
        with (output / name).open("w", newline="") as file:
            writer = None
            designs = [(shape, n) for shape in args.shapes for n in args.packages]
            for repeat in range(args.repeats):
                for case in designs if repeat % 2 == 0 else reversed(designs):
                    shift = repeat % len(args.modes)
                    modes = args.modes[shift:] + args.modes[:shift]
                    for order, mode in enumerate(modes):
                        row = trial(args, output, repeat, order, *case, mode)
                        if writer is None:
                            writer = csv.DictWriter(file, row.keys())
                            writer.writeheader()
                        writer.writerow(row)
                        file.flush()
                        print(row, flush=True)


if __name__ == "__main__":
    main()
