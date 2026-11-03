#!/usr/bin/env python3
"""Summarize extent-same hyperfine results into per-call costs.

Usage: summarize.py results.json <bs> <blocks> <batch>

hyperfine 1.20 stores the -n label in each result's `command` field.
Uses the per-scenario MEDIAN (robust on this noisy shared host),
subtracts the `open (no ioctl)` scenario (process + open/close), and
divides by ioctl calls per invocation. Every ioctl scenario moves the
same total bytes (batch pairs x blocks x bs), so the fresh k-series
isolates fixed per-call overhead:

    fixed_per_call ≈ (net(fresh k=1) − net(fresh all)) / (calls(k=1) − calls(all))
"""
import json
import sys


def main():
    path = sys.argv[1]
    bs, blocks, batch = int(sys.argv[2]), int(sys.argv[3]), int(sys.argv[4])
    with open(path) as f:
        data = json.load(f)

    calls = {
        "open (no ioctl)": 0,
        "fresh k=1 (2048x4KiB)": blocks * batch,
        "fresh k=16 (128x64KiB)": (blocks // 16) * batch,
        "fresh k=128 (16x512KiB)": (blocks // 128) * batch,
        "fresh all (2x4MiB)": batch,
        "shared k=1 (2048x4KiB)": blocks * batch,
        "shared all (2x4MiB)": batch,
        "differ k=1 (2048x4KiB)": blocks * batch,
        "differ all (2x4MiB)": batch,
        "open-final (drift check)": 0,
    }

    med = {r["command"]: r["median"] for r in data["results"]
           if r["command"] in calls}
    if "open (no ioctl)" not in med:
        sys.exit("summarize: no open scenario found")
    open_med = med["open (no ioctl)"]
    net = {k: v - open_med for k, v in med.items()}

    total_mib = blocks * bs * batch / (1 << 20)
    hdr = (f"{'scenario':<26} {'median ms':>10} {'min ms':>8} "
           f"{'calls':>6} {'µs/call':>9} {'net MiB/s':>10}")
    print(hdr)
    print("-" * len(hdr))
    mins = {r["command"]: r["min"] for r in data["results"]}
    for name in calls:
        if name not in med:
            continue
        n = calls[name]
        per_call_us = net[name] / n * 1e6 if n else 0.0
        rate = total_mib / net[name] if (n and net[name] > 0) else 0.0
        print(f"{name:<26} {med[name] * 1e3:>10.2f} "
              f"{mins.get(name, 0) * 1e3:>8.2f} {n or '—':>6} "
              f"{per_call_us:>9.1f} {rate:>10.1f}")

    k1, al = "fresh k=1 (2048x4KiB)", "fresh all (2x4MiB)"
    if k1 in net and al in net:
        fixed = (net[k1] - net[al]) / (calls[k1] - calls[al]) * 1e6
        print()
        print(f"per-call fixed overhead (fresh, k=1 vs whole-file): "
              f"{fixed:.1f} µs/call")
        print(f"whole-file 4 MiB merge net: {net[al] * 1e3 / batch:.2f} ms "
              f"({net[al] * 1e3 / total_mib:.3f} ms/MiB)")
    if "open-final (drift check)" in med:
        d_ms = (med["open-final (drift check)"] - open_med) * 1e3
        print(f"drift: open-final median minus open median: {d_ms:+.2f} ms")


if __name__ == "__main__":
    main()
