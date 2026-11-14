#!/usr/bin/env python3
"""RAM and chunk-generation speed vs loaded-chunk radius: vanilla 26.3 (default heap and -Xmx2g) vs the real Pumpkin binary.

Both servers are real processes driven over the stdin console (see perf.py). Growing squares of chunks are force-loaded
(`forceload add`; no players, so no send buffers) and "loaded" is decided by `execute if loaded` on a sample point of every
forceload block, replies matched by counting (the old single-probe polling mis-matched replies and timed out).
Per radius: wall seconds to generate/load the new ring, chunks per second, VmRSS after settling, and for vanilla the JVM
live heap after `jcmd GC.run`. Medians over --reps runs (default 3).
Usage: python3 tools/parity/bench_mem.py [radii, default 4,8,12,16,24,32] [--reps N] [--only vanilla|vanilla2g|pumpkin]
"""
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import lab  # noqa: E402
import perf  # noqa: E402

CONFIGS = {"vanilla": ("vanilla", perf.JVM_DEFAULT), "vanilla2g": ("vanilla", perf.JVM_2G), "pumpkin": ("pumpkin", None)}


def run_once(name, radii, tag):
    kind, jvm = CONFIGS[name]
    s = perf.Server(kind, lab.LOCAL / "worlds" / f"bench-{name}-{tag}", jvm=jvm)
    out = {}
    try:
        s.ready()
        time.sleep(5)
        out[0] = {"chunks": 0, "gen_s": 0, "cps": 0, "rss": s.rss(), "heap": perf.jvm_live_heap_mb(s.p.pid) if kind == "vanilla" else None}
        prev = 0
        for r in radii:
            secs = s.load_radius(r, prev)
            new = (2 * r + 1) ** 2 - ((2 * prev + 1) ** 2 if prev else 0)
            time.sleep(6)
            out[r] = {"chunks": (2 * r + 1) ** 2, "gen_s": secs, "cps": new / secs, "rss": s.rss(),
                      "heap": perf.jvm_live_heap_mb(s.p.pid) if kind == "vanilla" else None}
            print(f"  {name} r={r}: {out[r]['rss']:.0f} MB rss, {out[r]['cps']:.0f} chunks/s, heap {out[r]['heap']}", flush=True)
            prev = r
    finally:
        s.stop()
    return out


def bench(radii, reps, only=None):
    res = {}
    for name in CONFIGS:
        if only and name != only:
            continue
        runs = [run_once(name, radii, i) for i in range(reps)]
        res[name] = {r: {k: perf.median([run[r][k] for run in runs]) for k in runs[0][r]} for r in [0] + radii}
    return res


def table(res, radii):
    names = [n for n in CONFIGS if n in res]
    lines = ["| radius | chunks | " + " | ".join(f"{n} RSS MB" for n in names) + " | vanilla live heap MB (default / 2g) | " + " | ".join(f"{n} chunks/s" for n in names) + " |",
             "|---:|---:|" + "---:|" * (len(names) * 2 + 1)]
    for r in [0] + radii:
        c = (2 * r + 1) ** 2 if r else 0
        f = lambda n, k: ("%.0f" % res[n][r][k]) if res[n][r][k] else "-"
        heap = " / ".join(f(n, "heap") for n in ("vanilla", "vanilla2g") if n in res)
        lines.append(f"| {r} | {c} | " + " | ".join(f(n, "rss") for n in names) + f" | {heap} | " + " | ".join(f(n, "cps") if r else "-" for n in names) + " |")
    return "\n".join(lines)


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    reps = int(sys.argv[sys.argv.index("--reps") + 1]) if "--reps" in sys.argv else 3
    only = sys.argv[sys.argv.index("--only") + 1] if "--only" in sys.argv else None
    args = [a for a in args if a not in (str(reps), only)]
    radii = [int(x) for x in args[0].split(",")] if args else [4, 8, 12, 16, 24, 32]
    print(table(bench(radii, reps, only), radii))


if __name__ == "__main__":
    main()
