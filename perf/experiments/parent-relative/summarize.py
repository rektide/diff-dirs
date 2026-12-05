#!/usr/bin/env python3
"""Summarize observer-off timing and collect separate route-count receipts."""

import argparse
from collections import defaultdict
import csv
from pathlib import Path
from statistics import median
import sys

COMPARISONS = (
    ("indexed", "stock"),
    ("absolute-at", "indexed"),
    ("held-absolute", "absolute-at"),
    ("held-relative", "reopen"),
    ("held-relative", "held-absolute"),
    ("held-relative", "stock"),
    ("held-relative", "indexed"),
    ("held-relative", "uncached"),
)


def timing(output):
    groups = defaultdict(lambda: defaultdict(dict))
    with (output / "timing.csv").open() as file:
        for row in csv.DictReader(file):
            key = row["shape"], int(row["packages"])
            groups[key][row["mode"]][int(row["repeat"])] = tuple(
                int(row[unit]) / divisor
                for unit, divisor in (("wall_ns", 1e6), ("user_us", 1e3), ("system_us", 1e3))
            )
    for (shape, packages), modes in groups.items():
        print(f"{shape}, {packages} directories")
        print("mode\tmedian wall ms\tmedian user ms\tmedian system ms")
        for mode, values in modes.items():
            fields = "\t".join(f"{median(measure):.1f}" for measure in zip(*values.values()))
            print(f"{mode}\t{fields}")
        print("challenger\tcontrol\tpaired wall delta % (median, min, max)\tfaster pairs")
        for challenger, control in COMPARISONS:
            if challenger not in modes or control not in modes:
                continue
            left, right = modes[challenger], modes[control]
            assert left.keys() == right.keys(), (shape, packages, challenger, control)
            deltas = [(left[i][0] / right[i][0] - 1) * 100 for i in right]
            wins = sum(change < 0 for change in deltas)
            print(f"{challenger}\t{control}\t{median(deltas):+.1f}, {min(deltas):+.1f}, {max(deltas):+.1f}\t{wins}/{len(deltas)}")
        print()


def counts(output):
    writer = None
    with (output / "counts-runs.csv").open() as file:
        for row in csv.DictReader(file):
            fields = {k: row[k] for k in ("shape", "packages", "mode", "repeat")}
            stem = f"{row['shape']}-{row['packages']}-{int(row['repeat']):02d}-{row['mode']}"
            with (output / f"{stem}.counts").open() as receipt:
                for role in csv.DictReader(receipt, delimiter="\t"):
                    record = fields | role
                    if writer is None:
                        writer = csv.DictWriter(sys.stdout, record.keys(), delimiter="\t", lineterminator="\n")
                        writer.writeheader()
                    writer.writerow(record)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=("timing", "counts"))
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    operations = {"timing": timing, "counts": counts}
    operations[args.action](args.output)


if __name__ == "__main__":
    main()
