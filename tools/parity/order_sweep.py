"""Order-insensitive worldgen comparison.

Vanilla generates features of neighbouring chunks in a scheduling dependent order (and so does any
multi-threaded engine), so cells that several chunks' features can write are not reproducible even
between two vanilla runs. This tool runs the case with several vanilla runs and several Pumpkin request
orders, marks every cell that differs between any two runs of the SAME engine as "unstable" and reports the
remaining vanilla-vs-Pumpkin differences ("hard diffs"), which cannot be explained by ordering.

usage: python3 tools/parity/order_sweep.py <seed> <dimension> cx0 cz0 cx1 cz1 [--vanilla-runs N] [--orders par,rev,shuf]
Writes the hard diffs to .local/parity/hard_diffs_<dim>.txt.
"""
import argparse, collections, os, shutil, subprocess, sys
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parent))
import anvil, lab, vanilla_world

ap = argparse.ArgumentParser()
ap.add_argument("seed", type=int); ap.add_argument("dimension"); ap.add_argument("rect", type=int, nargs=4)
ap.add_argument("--vanilla-runs", type=int, default=2)
ap.add_argument("--orders", default="par,rev,shuf")
a = ap.parse_args()
rect = tuple(a.rect)
empty = lab.LOCAL / "empty.txt"; empty.parent.mkdir(parents=True, exist_ok=True); empty.write_text("\n")
anvil.set_defaults(lab.run_oracle("BlockDefaults", empty).splitlines())

def dim_dir(root): return Path(root) / "dimensions" / "minecraft" / a.dimension / "region"

vroots = [vanilla_world.generate(a.seed, a.dimension, rect)]
for i in range(1, a.vanilla_runs):
    vroots.append(vanilla_world.generate(a.seed, a.dimension, rect, variant=f"run{i}"))
exe = lab.probe_binary()
proots = []
for order in a.orders.split(","):
    root = lab.LOCAL / "worlds" / f"pumpkin-{a.seed}-{a.dimension}-order-{order}"
    shutil.rmtree(root, ignore_errors=True); root.mkdir(parents=True)
    shutil.copy(vroots[0] / "level.dat", root / "level.dat"); shutil.copytree(vroots[0] / "data", root / "data")
    env = dict(os.environ); env["PARITY_GEN_ORDER"] = order
    r = subprocess.run([str(exe), "worldgen", str(root), str(a.seed), a.dimension, *map(str, rect)], capture_output=True, text=True, env=env)
    if r.returncode: sys.exit(r.stderr[-2000:])
    proots.append(root)

V = [anvil.read_dimension_chunks(Path(r) / "dimensions" / "minecraft" / a.dimension / "region") for r in vroots]
P = [anvil.read_dimension_chunks(dim_dir(r)) for r in proots]

def secs(c):
    out = {}
    for s in c["sections"]:
        out[s["Y"]] = anvil.section_blocks(s) or ["minecraft:air"] * 4096
    return out

hard = []; total = 0; unstable_cells = 0; raw = 0
for cx in range(rect[0], rect[2] + 1):
    for cz in range(rect[1], rect[3] + 1):
        vs = [secs(v[(cx, cz)]) for v in V if (cx, cz) in v]
        ps = [secs(p[(cx, cz)]) for p in P if (cx, cz) in p]
        if not vs or not ps: continue
        for y in vs[0]:
            if y not in ps[0]: continue
            ref_v, ref_p = vs[0][y], ps[0][y]
            if ref_v == ref_p:
                continue
            for i in range(4096):
                bv, bp = ref_v[i], ref_p[i]
                if bv == bp: continue
                raw += 1
                unstable = any(x[y][i] != bv for x in vs[1:] if y in x) or any(x[y][i] != bp for x in ps[1:] if y in x)
                if unstable:
                    unstable_cells += 1
                else:
                    hard.append((cx * 16 + i % 16, y * 16 + i // 256, cz * 16 + (i // 16) % 16, bv, bp))
def pair_diff(x, y):
    """Block differences between two worlds over the requested rectangle (sections present on both sides)."""
    n = 0
    for cx in range(rect[0], rect[2] + 1):
        for cz in range(rect[1], rect[3] + 1):
            if (cx, cz) not in x or (cz and False) or (cx, cz) not in y: continue
            sx, sy = secs(x[(cx, cz)]), secs(y[(cx, cz)])
            for yy in sx:
                if yy in sy and sx[yy] != sy[yy]:
                    n += sum(1 for i in range(4096) if sx[yy][i] != sy[yy][i])
    return n

print("pairwise block differences (whole rectangle):")
for i in range(len(V)):
    for j in range(i + 1, len(V)): print(f"   vanilla run{i} vs run{j}: {pair_diff(V[i], V[j])}")
for k, order in enumerate(a.orders.split(",")):
    for j in range(len(V)): print(f"   pumpkin {order} vs vanilla run{j}: {pair_diff(P[k], V[j])}")
for i in range(len(P)):
    for j in range(i + 1, len(P)): print(f"   pumpkin {a.orders.split(',')[i]} vs {a.orders.split(',')[j]}: {pair_diff(P[i], P[j])}")
print(f"{a.dimension} seed={a.seed} rect={rect}: vanilla runs={len(V)} pumpkin orders={a.orders}")
print(f"raw diffs (run0 vs run0): {raw}; order-unstable: {unstable_cells}; HARD diffs: {len(hard)}")
cnt = collections.Counter((b[10:], c[10:]) for _, _, _, b, c in hard)
for (b, c), n in cnt.most_common(15): print(f"   vanilla={b} pumpkin={c}: {n}")
out = lab.LOCAL / f"hard_diffs_{a.dimension}.txt"
out.write_text("".join(f"x{x} y{y} z{z} van={b} pum={c}\n" for x, y, z, b, c in sorted(hard)))
print("wrote", out)
