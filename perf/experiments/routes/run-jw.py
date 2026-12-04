#!/usr/bin/env python3
"""Time real JW commands on newly owned 8-leaf-per-directory payloads."""

import argparse
import csv
import json
import os
from pathlib import Path
import resource
import stat
import subprocess
import tempfile
import time

MODES = ("plain", "off", "counts", "none", "none-counts", "trace")
LEAVES = 8


def run(args, cwd, env, destination):
    with destination.with_suffix(".out").open("wb") as out, destination.with_suffix(".err").open("wb") as err:
        try:
            subprocess.run(args, cwd=cwd, env=env, stdout=out, stderr=err, check=True)
        except subprocess.CalledProcessError as failure:
            raise RuntimeError(f"{failure}; see {destination.with_suffix('.err')}") from failure


def seed(donor, packages):
    payload = donor / "node_modules/.bun"
    payload.mkdir(parents=True)
    for package in range(packages):
        directory = payload / f"package-{package:05}"
        directory.mkdir()
        for leaf in range(LEAVES):
            (directory / f"file-{leaf}").write_bytes(f"{package}:{leaf}\n".encode())


def verify(donor, receiver, packages):
    source = donor / "node_modules/.bun"
    target = receiver / "node_modules/.bun"
    assert set((receiver / "node_modules").iterdir()) == {target}
    assert len(list(target.iterdir())) == packages
    for package in range(packages):
        name = f"package-{package:05}"
        a, b = source / name, target / name
        assert stat.S_ISDIR(b.lstat().st_mode) and a.stat().st_mode == b.stat().st_mode
        assert len(list(b.iterdir())) == LEAVES
        for leaf in range(LEAVES):
            name = f"file-{leaf}"
            x, y = (a / name).stat(), (b / name).lstat()
            assert (x.st_mode, x.st_mtime_ns) == (y.st_mode, y.st_mtime_ns)
            assert (b / name).read_bytes() == f"{package}:{leaf}\n".encode()


def timed(command, phase, packages, mode, repeat, order, work, env, name):
    env = env.copy()
    if mode in ("counts", "none-counts", "trace"):
        env["DIFF_DIRS_ROUTE_COUNTS"] = str(name.with_suffix(".counts"))
    if mode == "trace":
        env["DIFF_DIRS_ROUTE_TRACE"] = str(name.with_suffix(".trace"))
    if mode in ("none", "none-counts"):
        env["DIFF_DIRS_ROUTE_POLICY"] = "none"
    before = resource.getrusage(resource.RUSAGE_CHILDREN)
    start = time.perf_counter_ns()
    run(command, work, env, name)
    wall = time.perf_counter_ns() - start
    after = resource.getrusage(resource.RUSAGE_CHILDREN)
    result = dict(
        phase=phase, packages=packages, mode=mode, repeat=repeat, order=order,
        wall_ns=wall, user_us=round((after.ru_utime - before.ru_utime) * 1e6),
        system_us=round((after.ru_stime - before.ru_stime) * 1e6),
        command_ms="", ordinary_ms="", examined_directories="", applications="",
        route_artifact=name.name if mode in ("counts", "none-counts", "trace") else "",
    )
    if phase == "reseed":
        report = json.loads(name.with_suffix(".out").read_bytes())
        receiver, = report["receivers"]
        ordinary = receiver["ordinary"]["report"]
        result.update(
            command_ms=int(report["timings"]["command_ms"]),
            ordinary_ms=int(report["timings"]["ordinary_ms"]),
            examined_directories=int(ordinary["observed"]["examined_directories"]),
            applications=int(ordinary["applications"]),
        )
        assert report["status"] == "complete"
        assert ordinary["satisfied"] and ordinary["observed"]["state"] == "complete"
        assert result["examined_directories"] == packages + 3 and result["applications"] == 0
        assert all(int(value) == 0 for value in ordinary["completed"].values())
        assert receiver["native"]["manifest"]["complete"] and receiver["native"]["manifest"]["retained"] == "1"
        assert all(int(value) == 0 for value in receiver["native"]["renewal_effects"].values())
    return result


def trial(args, output, mode, packages, repeat, order):
    prefix = f"{packages}-{repeat:02}-{mode}"
    # Each case owns a new repo, state/config/temp roots and one receiver.
    with tempfile.TemporaryDirectory(prefix="trial-", dir=output) as directory:
        case = Path(directory)
        env = {
            key: value for key, value in os.environ.items()
            if not key.startswith(("JJ_", "JW_", "JUI_", "GIT_", "XDG_", "DIFF_DIRS_"))
        }
        for key, path in (("HOME", "home"), ("XDG_CONFIG_HOME", "config"), ("XDG_STATE_HOME", "state"),
                          ("XDG_CACHE_HOME", "cache"), ("XDG_DATA_HOME", "data"), ("TMPDIR", "tmp")):
            (case / path).mkdir()
            env[key] = str(case / path)
        env.update(JJ_USER="Route experiment", JJ_EMAIL="experiment@example.invalid",
                   LC_ALL="C", PATH=f"{output / 'bin'}:{env['PATH']}")
        donor, receiver = case / "donor", case / "receiver"
        binary = args.build / ("jw-plain" if mode == "plain" else "jw-routes")
        ignored = ["--copy-ignored", "node_modules"]
        run(["jj", "git", "init", "--no-colocate", donor], case, env, output / f"{prefix}-init")
        (donor / ".gitignore").write_text("node_modules/\n")
        run(["jj", "commit", "-m", "Track ignore rule"], donor, env, output / f"{prefix}-commit")
        seed(donor, packages)

        add = [binary, "add", "receiver", "--from", donor, "--path", receiver, "--cow",
               "--no-colocate", "--no-links", "--no-bookmark", *ignored]
        reseed = [binary, "reseed", "receiver", "--from", donor, "--allow-unbookmarked",
                  *ignored, "--format=json"]
        for phase, command in (("add", add), ("reseed", reseed)):
            row = timed(command, phase, packages, mode, repeat, order, donor, env, output / f"{prefix}-{phase}")
            verify(donor, receiver, packages)
            yield row


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("build", type=Path, help="directory produced by build-jw.sh")
    parser.add_argument("output", type=Path, help="nonexistent output directory on a reflink filesystem")
    parser.add_argument("--jj", required=True, type=Path, help="absolute path to a real JJ binary")
    parser.add_argument("--packages", type=int, default=750, help="base scale; both N and 2N are run")
    parser.add_argument("--repeats", type=int, default=5)
    parser.add_argument("--modes", nargs="+", choices=MODES, default=MODES[:5])
    args = parser.parse_args()
    if args.packages < 1 or args.repeats < 1 or len(set(args.modes)) != len(args.modes):
        parser.error("positive counts and distinct modes required")
    args.build = args.build.resolve(strict=True)
    jj = args.jj.resolve(strict=True)
    for binary in (jj, args.build / "jw-plain", args.build / "jw-routes"):
        if not binary.is_file() or not os.access(binary, os.X_OK):
            parser.error(f"missing executable: {binary}")
    output = args.output.resolve()
    output.mkdir()
    (output / "bin").mkdir()
    (output / "bin/jj").symlink_to(jj)
    (output / "run.json").write_text(json.dumps(dict(
        packages=[args.packages, 2 * args.packages], leaves_per_package=LEAVES,
        repeats=args.repeats, modes=args.modes, jj=str(jj),
        jj_version=subprocess.check_output([jj, "--version"], text=True).strip(),
        binary_hashes=(args.build / "sha256.txt").read_text(),
        compiler=(args.build / "rustc.txt").read_text(),
    ), indent=2) + "\n")
    with (output / "timing.csv").open("w", newline="") as file:
        writer = None
        for repeat in range(args.repeats):
            modes = args.modes[repeat % len(args.modes):] + args.modes[:repeat % len(args.modes)]
            scales = (args.packages, 2 * args.packages)
            for packages in scales if repeat % 2 == 0 else reversed(scales):
                for order, mode in enumerate(modes):
                    for row in trial(args, output, mode, packages, repeat, order):
                        if writer is None:
                            writer = csv.DictWriter(file, row.keys())
                            writer.writeheader()
                        writer.writerow(row)
                        file.flush()
                        print(row, flush=True)


if __name__ == "__main__":
    main()
