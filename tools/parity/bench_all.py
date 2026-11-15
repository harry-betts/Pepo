#!/usr/bin/env python3
"""Run the whole PERF rig (ENB-07) with fixed seeds and print one markdown report.

Sections: RAM + chunk generation speed (bench_mem), tick time under workloads (bench_tick), player scaling with real
protocol bots (bench_players). Vanilla 26.3 = the jar in ~/.minecraft/versions/26.3 on this machine's java; Pumpkin = the
real `pumpkin` binary built with the project's `[profile.release]` (CARGO_TARGET_DIR=target-perf cargo build --release -p
pumpkin). The bots come from CARGO_PROFILE_RELEASE_LTO=false cargo build --release -p pumpkin-tester --bin bench_bots.
Usage: python3 tools/parity/bench_all.py [--reps N] [--quick] [--skip mem,tick,players] > report.md
Run on an otherwise idle machine: the report records the load average; rerun when it is high.
"""
import os
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import bench_mem  # noqa: E402
import bench_players  # noqa: E402
import bench_tick  # noqa: E402
import perf  # noqa: E402


def main():
    arg = lambda n, d: sys.argv[sys.argv.index(n) + 1] if n in sys.argv else d
    reps = int(arg("--reps", 3))
    quick = "--quick" in sys.argv
    skip = arg("--skip", "").split(",")
    radii = [4, 8] if quick else [4, 8, 12, 16, 24, 32]
    print(f"# PERF report ({time.strftime('%Y-%m-%d %H:%M')})\n")
    print(f"- machine: {perf.machine_info()}")
    print(f"- seed {perf.SEED}, reps {reps} (medians), vanilla java: {os.popen('java -version 2>&1 | head -1').read().strip()}")
    print(f"- Pumpkin binary: {perf.PUMPKIN_BIN} (project release profile: lto=true, codegen-units=1)\n", flush=True)
    if "mem" not in skip:
        print("## RAM and chunk generation vs force-loaded radius\n")
        print(bench_mem.table(bench_mem.bench(radii, reps), radii), "\n", flush=True)
    if "tick" not in skip:
        print("## Tick time (`/tick query`, mean and percentiles of the last 100 ticks)\n")
        print(bench_tick.table(bench_tick.bench(reps, quick=quick)), "\n", flush=True)
    if "players" not in skip:
        players, vds, window = ([1, 4], [16], 15) if quick else ([1, 10, 50], [16, 32], 40)
        print("## Player scaling (protocol bots)\n")
        print(bench_players.table(bench_players.bench(reps, players, vds, window), window), "\n", flush=True)
    print(f"load average at end: {os.getloadavg()[0]:.1f}")


if __name__ == "__main__":
    main()
