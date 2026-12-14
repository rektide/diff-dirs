#!/usr/bin/env python3
"""Collapse strace output and summarize intact timing rows, no outlier rejection."""
import csv
from pathlib import Path
from statistics import median
import sys

base = Path(__file__).resolve().parent


def traces():
    out = csv.writer(sys.stdout, lineterminator="\n")
    out.writerow("arm phase umask jj workspace_list_current workspace_root distinct_root_argv op_log revision_log donor_dir_opens clone_ok sibling wrapper".split())
    for f in sorted(base.glob("*-2-*-*.trace")):
        arm, _, phase, mask = f.stem.split("-")
        lines = f.read_text().splitlines()
        jj = [l for l in lines if 'execve("/usr/local/bin/jj"' in l]
        roots = [l.split("[", 1)[1].split("]", 1)[0] for l in jj if '"workspace", "root", "--name"' in l]
        nr = [l for l in lines if "RENAME_NOREPLACE" in l and ".diff-dirs-stage-" in l and l.endswith("= 0")]
        wrappers = sum('/root", AT_FDCWD' in l for l in nr)
        out.writerow([arm, phase, mask, len(jj), sum('"workspace", "list"' in l and "current_working_copy" in l for l in jj),
                      len(roots), len(set(roots)), sum('"operation", "log"' in l for l in jj),
                      sum('"log"' in l and '"operation", "log"' not in l for l in jj),
                      sum("openat(" in l and "/repo/node_modules" in l and "O_DIRECTORY" in l for l in lines),
                      sum("FICLONE" in l and l.endswith("= 0") for l in lines), len(nr)-wrappers, wrappers])


def timings():
    for f in ("paired.csv", "large.csv"):
        with (base / f).open() as inp:
            rows = list(csv.DictReader(inp))
        for n in sorted({r["lanes"] for r in rows}):
            for phase in ("add", "clean", "mixed"):
                arms = [[r for r in rows if r["lanes"] == n and r["phase"] == phase and r["arm"] == a] for a in ("old", "new")]
                assert [r["rep"] for r in arms[0]] == [r["rep"] for r in arms[1]] == list("0123")
                delta = [100 * (int(b["wall_us"]) / int(a["wall_us"]) - 1) for a, b in zip(*arms)]
                print(f, n, phase, f"{median(delta):+.1f}%", sum(d < 0 for d in delta), "wins")
                for arm in arms:
                    print(arm[0]["arm"], *(round(median(int(r[k])/1000 for r in arm), 1) for k in ("wall_us", "user_us", "sys_us")),
                          median(int(r["ordinary_ms"]) for r in arm) if phase != "add" else "-")


if __name__ == "__main__":
    traces() if "trace" in sys.argv else timings()
