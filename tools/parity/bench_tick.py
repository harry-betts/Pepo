#!/usr/bin/env python3
"""Tick time (MSPT) benchmark, vanilla 26.3 vs the real Pumpkin binary, same commands on both.

Radius-16 square force-loaded (1089 chunks), then workloads built on a stone platform at y=100 with plain console
commands. Tick time comes from each server's own `/tick query` (mean + P50/P95/P99 over the last 100 ticks, same command
and window on both). Workloads: idle; N zombies (NoAI, invulnerable); 2000 item entities; 500 villagers (AI on);
redstone cumulative: 300 observer clocks, + 300 hopper chains, + 200 piston machines.
Usage: python3 tools/parity/bench_tick.py [--reps N] [--only vanilla|pumpkin] [--quick]
"""
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import lab  # noqa: E402
import perf  # noqa: E402

Y = 100
HALF = 120      # platform covers -HALF..HALF in x and z (inside the radius-16 square = +-256 blocks)


def grid(n, spacing, margin=4):
    """n cell origins on a square grid inside the platform (x, z)."""
    per = (2 * HALF - 2 * margin) // spacing
    return [(-HALF + margin + (i % per) * spacing, -HALF + margin + (i // per) * spacing) for i in range(n)]


def platform(s):
    for z in range(-HALF, HALF + 1, 8):
        s.cmd(f"fill {-HALF} {Y} {z} {HALF} {Y + 6} {z + 7} air")      # clear anything built before
        s.cmd(f"fill {-HALF} {Y - 1} {z} {HALF} {Y - 1} {z + 7} stone")


def clear(s):
    s.cmd("kill @e[type=!player]")
    for z in range(-HALF, HALF + 1, 8):
        s.cmd(f"fill {-HALF} {Y} {z} {HALF} {Y + 6} {z + 7} air")
    time.sleep(3)


def zombies(n):
    return lambda s: [s.cmd(f"summon zombie {x + .5} {Y} {z + .5} {{NoAI:1b,Silent:1b,Invulnerable:1b,PersistenceRequired:1b}}") for x, z in grid(n, 3)]


def items(n):
    return lambda s: [s.cmd(f'summon item {x + .5} {Y} {z + .5} {{Item:{{id:"minecraft:stone",count:1}},Age:-32768}}') for x, z in grid(n, 5)]


def villagers(n):
    return lambda s: [s.cmd(f"summon villager {x + .5} {Y} {z + .5} {{Invulnerable:1b,PersistenceRequired:1b}}") for x, z in grid(n, 6)]


def observer_clock(x, z):
    return [f"setblock {x + 1} {Y} {z} observer[facing=east]", f"setblock {x + 2} {Y} {z} observer[facing=west]",
            f"setblock {x} {Y} {z} redstone_lamp", f"setblock {x + 3} {Y} {z} redstone_lamp"]


def hopper_chain(x, z):
    return [f"setblock {x} {Y} {z} chest", f"setblock {x} {Y + 1} {z} hopper[facing=down]",
            f"item replace block {x} {Y + 1} {z} container.0 with stone 8", f"item replace block {x} {Y + 1} {z} container.2 with oak_planks 3",
            f"setblock {x + 4} {Y} {z} chest", f"setblock {x + 3} {Y} {z} hopper[facing=east]", f"setblock {x + 2} {Y} {z} hopper[facing=east]",
            f"item replace block {x + 2} {Y} {z} container.0 with iron_ingot 5"]


def piston_machine(x, z):
    # observer clock whose output powers a piston that pushes a stone block up and down
    return [f"setblock {x + 1} {Y} {z} observer[facing=east]", f"setblock {x + 2} {Y} {z} observer[facing=west]",
            f"setblock {x} {Y} {z} piston[facing=up]", f"setblock {x} {Y + 1} {z} stone"]


def redstone(kind, n, offset):
    def go(s):
        for i, (x, z) in enumerate(grid(n + offset, 6)[offset:]):
            for c in kind(x, z):
                s.cmd(c)
    return go


def workloads(quick):
    k = 0.1 if quick else 1
    return [("idle (r16 loaded)", None),
            ("500 zombies NoAI", zombies(int(500 * k))), ("2000 zombies NoAI", zombies(int(2000 * k))),
            ("2000 item entities", items(int(2000 * k))), ("500 villagers", villagers(int(500 * k))),
            ("300 observer clocks", redstone(observer_clock, int(300 * k), 0)),
            ("+300 hopper chains", redstone(hopper_chain, int(300 * k), int(300 * k))),
            ("+200 piston machines", redstone(piston_machine, int(200 * k), int(600 * k)))]


def sample(s, n=4, gap=6):
    time.sleep(12)  # let queued commands drain and the 100-tick window fill with steady-state ticks
    rows = []
    for _ in range(n):
        q = s.tick_query()
        if q:
            rows.append(q)
        time.sleep(gap)
    return [perf.median([r[i] for r in rows]) for i in range(4)] if rows else [None] * 4


def run_once(kind, tag, quick):
    s = perf.Server(kind, lab.LOCAL / "worlds" / f"tick-{kind}-{tag}", vd=2, sd=2)
    res = {}
    try:
        s.ready()
        time.sleep(3)
        s.load_radius(16)
        s.cmd("gamerule max_entity_cramming 0")
        s.cmd("time set 18000")
        platform(s)
        time.sleep(5)
        prev = None
        for name, build in workloads(quick):
            if build:
                if not name.startswith("+"):
                    clear(s)
                build(s)
            m = sample(s)
            res[name] = m + [s.rss()]
            print(f"  {kind} {name}: mean {m[0]} p50 {m[1]} p95 {m[2]} p99 {m[3]}", flush=True)
    finally:
        s.stop()
    return res


def bench(reps, only=None, quick=False):
    out = {}
    for kind in ("vanilla", "pumpkin"):
        if only and kind != only:
            continue
        runs = [run_once(kind, i, quick) for i in range(reps)]
        out[kind] = {w: [perf.median([r[w][i] for r in runs]) for i in range(5)] for w in runs[0]}
    return out


def table(res):
    kinds = list(res)
    names = list(res[kinds[0]])
    f = lambda v: "-" if v is None else f"{v:.2f}"
    lines = ["| workload | " + " | ".join(f"{k} mean / p95 / p99 ms" for k in kinds) + " | RSS MB " + " / ".join(kinds) + " |",
             "|---|" + "---|" * (len(kinds) + 1)]
    for n in names:
        lines.append(f"| {n} | " + " | ".join(" / ".join(f(res[k][n][i]) for i in (0, 2, 3)) for k in kinds) + " | " + " / ".join(f"{res[k][n][4]:.0f}" for k in kinds) + " |")
    return "\n".join(lines)


if __name__ == "__main__":
    reps = int(sys.argv[sys.argv.index("--reps") + 1]) if "--reps" in sys.argv else 3
    only = sys.argv[sys.argv.index("--only") + 1] if "--only" in sys.argv else None
    print(table(bench(reps, only, "--quick" in sys.argv)))
