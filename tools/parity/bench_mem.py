#!/usr/bin/env python3
"""RAM vs loaded-chunk radius, vanilla 26.3 server vs Pumpkin (in-process parity server).

Both servers force-load growing squares of chunks of the same world seed (`forceload add`, the closest headless proxy for
a view distance: the chunks are generated, held in memory, and ticked/kept like watched chunks) and report resident memory
(VmRSS) once every square has finished loading and settled. Output: table + markdown block for docs/parity/STATUS.md.
Usage: python3 tools/parity/bench_mem.py [radii, default 4,8,12,16,24,32] [--no-vanilla] [--no-pumpkin]
"""
import re
import subprocess
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import lab  # noqa: E402
import vanilla_world  # noqa: E402

SEED = 12345


def rss_mb(pid):
    for l in open(f"/proc/{pid}/status"):
        if l.startswith("VmRSS:"):
            return int(l.split()[1]) / 1024


def vanilla(radii):
    root = lab.LOCAL / "worlds" / "bench-vanilla"
    import shutil
    shutil.rmtree(root, ignore_errors=True)
    srv = vanilla_world.Server(root, SEED, extra_props={"pause-when-empty-seconds": "-1", "view-distance": "32", "simulation-distance": "4"})
    out = {}
    try:
        srv.wait_for("Done (", 300)
        time.sleep(3)
        out[0] = (1, rss_mb(srv.p.pid), 0)
        prev = 0
        for r in radii:
            t0 = time.time()
            for cx in range(-r, r + 1, 16):
                for cz in range(-r, r + 1, 16):
                    if prev and abs(cx) <= prev and abs(cz) <= prev:
                        continue
                    x2, z2 = min(cx + 15, r), min(cz + 15, r)
                    srv.cmd(f"forceload add {cx * 16} {cz * 16} {x2 * 16 + 15} {z2 * 16 + 15}")
            prev = r
            far = f"execute if loaded {r * 16 + 8} 64 {r * 16 + 8}"
            for _ in range(1200):
                srv.cmd(far)
                try:
                    l = srv.wait_for("Test", 30)
                except TimeoutError:
                    continue
                if "passed" in l:
                    break
                time.sleep(0.5)
            time.sleep(8)
            out[r] = ((2 * r + 1) ** 2, rss_mb(srv.p.pid), time.time() - t0)
            print(f"  vanilla r={r}: {out[r][1]:.0f} MB ({time.time() - t0:.0f}s)", flush=True)
    finally:
        srv.stop()
    return out


def pumpkin(radii):
    corpus = lab.LOCAL / "corpus" / "bench_mem.txt"
    corpus.parent.mkdir(parents=True, exist_ok=True)
    corpus.write_text("\n".join(f"radius {r}" for r in radii) + "\n")
    t0 = time.time()
    r = subprocess.run([str(lab.probe_binary()), "mem_chunks", str(corpus)], capture_output=True, text=True)
    out = {}
    for l in r.stdout.splitlines():
        a = l.split()
        if len(a) == 3:
            out[int(a[0]) if a[0] != "baseline" else 0] = (int(a[1]), int(a[2]) / 1024, 0)
    print(f"  pumpkin done in {time.time() - t0:.0f}s", flush=True)
    return out


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    radii = [int(x) for x in args[0].split(",")] if args else [4, 8, 12, 16, 24, 32]
    v = {} if "--no-vanilla" in sys.argv else vanilla(radii)
    p = {} if "--no-pumpkin" in sys.argv else pumpkin(radii)
    print("\n| radius | chunks | vanilla RSS (MB) | Pumpkin RSS (MB) | Pumpkin / vanilla |\n|---:|---:|---:|---:|---:|")
    for r in [0] + radii:
        c = (2 * r + 1) ** 2 if r else 0
        vm = v.get(r, (0, 0, 0))[1]
        pm = p.get(r, (0, 0, 0))[1]
        print(f"| {r} | {c} | {vm:.0f} | {pm:.0f} | {pm / vm:.2f} |" if vm and pm else f"| {r} | {c} | {vm:.0f} | {pm:.0f} | |")


if __name__ == "__main__":
    main()
