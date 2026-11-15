#!/usr/bin/env python3
"""Player scaling with real protocol clients: N bots (target/release/bench_bots, built from tools/pumpkin-tester) join a
vanilla 26.3 server or the real Pumpkin binary in offline mode with spectator gamemode, then are moved outward on distinct
radial lines (20 blocks per second, by console `/tp`, because the bot's own move packets are rejected by vanilla) so the server
keeps generating and sending new terrain. Per run: server RSS (baseline / end / peak), CPU seconds per wall second during the
steady window, `tick query` at the end, and what the clients actually received: chunk packets, decompressed chunk bytes, wire
bytes. Medians over --reps runs.
Usage: python3 tools/parity/bench_players.py [--reps N] [--players 1,10,50] [--vd 16,32] [--window S] [--only vanilla|pumpkin]
"""
import os
import math
import subprocess
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import lab  # noqa: E402
import perf  # noqa: E402

BOTS = lab.ROOT / "target" / "release" / "bench_bots"
SPEED = 20.0  # blocks per second per bot


def run_once(kind, n, vd, window, tag):
    s = perf.Server(kind, lab.LOCAL / "worlds" / f"players-{kind}-{tag}", vd=vd, sd=8, gamemode="spectator")
    try:
        s.ready()
        time.sleep(6)
        base = s.rss()
        join = 0.15 * n + 4
        bots = subprocess.Popen([str(BOTS), f"127.0.0.1:{s.port}", str(n), str(vd), str(int(join + window + 2))],
                                stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
        time.sleep(join)
        c0, t0, peak = s.cpu(), time.time(), 0
        while time.time() - t0 < window:
            t = time.time() - t0
            for i in range(n):
                a = math.tau * i / n
                s.cmd(f"tp Bot{i} {math.cos(a) * SPEED * t:.1f} 150 {math.sin(a) * SPEED * t:.1f}")
            time.sleep(1.0)
            peak = max(peak, s.rss())
        cpu = (s.cpu() - c0) / (time.time() - t0)
        end = s.rss()
        tq = s.tick_query()
        heap = perf.jvm_live_heap_mb(s.p.pid) if kind == "vanilla" else None
        out = bots.communicate(timeout=window + 120)[0]
        kv = dict(p.split("=") for p in out.split()[1:]) if out.startswith("BOTS") else {}
        time.sleep(12)  # bots are gone: let unloads and allocator decay run
        after = s.rss()
        if os.environ.get("BENCH_LONG_AFTER"):
            time.sleep(int(os.environ["BENCH_LONG_AFTER"]))
            print(f"  rss {os.environ['BENCH_LONG_AFTER']} s later: {s.rss():.0f} MB", flush=True)
        return {"base": base, "end": end, "peak": peak, "after": after, "cpu": cpu, "mspt": tq[0] if tq else None, "p95": tq[2] if tq else None,
                "heap": heap, **{k: int(v) for k, v in kv.items()}}
    finally:
        s.stop()


def bench(reps, players, vds, window, only=None):
    res = {}
    for kind in ("vanilla", "pumpkin"):
        if only and kind != only:
            continue
        for vd in vds:
            for n in players:
                runs = [run_once(kind, n, vd, window, f"{n}-{vd}-{i}") for i in range(reps)]
                res[(kind, vd, n)] = {k: perf.median([r.get(k) for r in runs]) for k in runs[0]}
                r = res[(kind, vd, n)]
                print(f"  {kind} vd={vd} N={n}: rss {r['end']:.0f} MB, cpu {r['cpu']:.2f} cores, joined {r.get('joined')}, chunks {r.get('chunk_packets')}", flush=True)
    return res


def table(res, window):
    lines = ["| server | view dist | bots | RSS base / end / peak / after-disconnect MB | RSS per bot MB | CPU cores (steady) | MSPT mean / p95 | chunk pkts / bot / s | wire MB / bot / s | decompressed MB / bot / s | kicked |",
             "|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|"]
    for (kind, vd, n), r in sorted(res.items()):
        d = max(r.get("joined") or n, 1) * (window + 4)
        f = lambda v, k=1: "-" if v is None else f"{v:.{k}f}"
        lines.append(f"| {kind} | {vd} | {n} | {r['base']:.0f} / {r['end']:.0f} / {r['peak']:.0f} / {r.get('after', 0):.0f} | {(r['end'] - r['base']) / n:.1f} | {r['cpu']:.2f} | "
                     f"{f(r['mspt'], 2)} / {f(r['p95'], 2)} | {(r.get('chunk_packets') or 0) / d:.1f} | {(r.get('wire_bytes') or 0) / d / 1e6:.2f} | {(r.get('chunk_payload_bytes') or 0) / d / 1e6:.2f} | {r.get('kicked')} |")
    return "\n".join(lines)


def arg(name, default):
    return sys.argv[sys.argv.index(name) + 1] if name in sys.argv else default


if __name__ == "__main__":
    window = int(arg("--window", 40))
    res = bench(int(arg("--reps", 3)), [int(x) for x in arg("--players", "1,10,50").split(",")], [int(x) for x in arg("--vd", "16,32").split(",")], window, arg("--only", None))
    print(table(res, window))
