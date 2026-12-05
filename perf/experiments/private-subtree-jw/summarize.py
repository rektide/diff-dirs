#!/usr/bin/env python3
"""Report per-arm medians and paired differences from untraced fresh adds."""

import argparse
import csv
from pathlib import Path
from statistics import median


def medians(fixture, rows):
    print(f"{fixture:10}  arm       trials  wall ms  core ms  user ms  system ms")
    conditions = {}
    for mode in ("stock", "off", "staged", "direct"):
        arm = [row for row in rows if row["mode"] == mode]
        conditions[mode] = {int(row["repeat"]): row for row in arm}
        values = []
        for field, scale in (
            ("wall_ns", 1e6),
            ("core_ns", 1e6),
            ("user_us", 1e3),
            ("system_us", 1e3),
        ):
            cells = [int(row[field]) / scale for row in arm if row[field]]
            values.append(f"{median(cells):9.1f}" if cells else "        —")
        print(f"{'':10}  {mode:8}  {len(arm):6}", *values)
    for first, second, metric in (
        ("off", "stock", "wall_ns"),
        ("staged", "off", "core_ns"),
        ("staged", "off", "wall_ns"),
        ("direct", "staged", "core_ns"),
        ("direct", "staged", "wall_ns"),
        ("direct", "stock", "wall_ns"),
    ):
        left = conditions[first]
        right = conditions[second]
        assert left.keys() == right.keys()
        change = [
            100 * (int(row[metric]) / int(right[repeat][metric]) - 1)
            for repeat, row in left.items()
        ]
        print(
            f"  {first}/{second} {metric}: {median(change):+.1f}%"
            f" [{min(change):+.1f}%, {max(change):+.1f}%],"
            f" {sum(d < 0 for d in change)}/{len(change)} faster"
        )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("csv", type=Path)
    args = parser.parse_args()
    with args.csv.open() as file:
        rows = list(csv.DictReader(file))
    for fixture in sorted({row["fixture"] for row in rows}):
        medians(fixture, [row for row in rows if row["fixture"] == fixture])


if __name__ == "__main__":
    main()
