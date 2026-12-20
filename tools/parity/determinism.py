"""Reproducibility check of Pumpkin world generation: the same seed must give byte-identical chunks whatever the
request order and the number of generation threads.

usage: python3 tools/parity/determinism.py [--seed 12345] [--dimension overworld] [--rect 0 0 7 7]
                                           [--configs par:4,fwd:1,rev:16,shuf:2] [--sub x0 z0 x1 z1] [--restart]
       order = par (all chunks requested at once), fwd, rev, shuf (one at a time); threads = PUMPKIN_GEN_THREADS.
       --sub: besides the full rectangle, also generate only this sub rectangle and compare the chunks of its
              interior (one chunk in from the border of the sub rectangle) with the full run: a chunk must not depend
              on which other chunks were requested.
       --restart: generate the rectangle in two halves with a server stop in between (frontier chunks are saved
              and reloaded) and compare with the uninterrupted run.
Compares blocks, biomes, block entities and heightmaps of every chunk against the first configuration. Exit code 1 on
any difference. Light data is not compared (reported separately with --light).
"""
import argparse, collections, os, shutil, subprocess, sys
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parent))
import anvil, lab, vanilla_world

ap = argparse.ArgumentParser()
ap.add_argument("--seed", type=int, default=12345)
ap.add_argument("--dimension", default="overworld")
ap.add_argument("--rect", type=int, nargs=4, default=[0, 0, 7, 7])
ap.add_argument("--configs", default="par:4,fwd:1,rev:16,shuf:2")
ap.add_argument("--sub", type=int, nargs=4)
ap.add_argument("--restart", action="store_true")
ap.add_argument("--light", action="store_true")
ap.add_argument("--bin")
ap.add_argument("--template", help="world folder with level.dat and data (default: any cached vanilla world of the seed)")
ap.add_argument("--keep", action="store_true")
a = ap.parse_args()
rect = tuple(a.rect)
empty = lab.LOCAL / "empty.txt"; empty.parent.mkdir(parents=True, exist_ok=True); empty.write_text("\n")
anvil.set_defaults(lab.run_oracle("BlockDefaults", empty).splitlines())
exe = Path(a.bin) if a.bin else lab.probe_binary()
tag = f"det-{a.seed}-{a.dimension}"
cached = sorted((lab.LOCAL / "worlds").glob(f"vanilla-{a.seed}-{a.dimension}-*/world/level.dat"))
if a.template:
    template = Path(a.template)
elif cached:
    template = cached[0].parent
else:
    # no vanilla world of this seed: take any cached one and patch the seed (only level.dat and data/ are used)
    donors = sorted((lab.LOCAL / "worlds").glob("vanilla-*-overworld-*/world/level.dat"))
    if not donors: sys.exit("no cached vanilla world to use as a template (pass --template)")
    import nbt
    template = lab.LOCAL / "worlds" / f"{tag}-template" if False else lab.LOCAL / "worlds" / f"det-template-{a.seed}"
    shutil.rmtree(template, ignore_errors=True); template.mkdir(parents=True)
    shutil.copy(donors[0].parent / "level.dat", template / "level.dat")
    shutil.copytree(donors[0].parent / "data", template / "data")
    f = template / "data" / "minecraft" / "world_gen_settings.dat"
    name, t = nbt.read_gzip(f)
    nbt.put_long(t[1]["data"], "seed", a.seed)
    nbt.write_gzip(f, t, name)


def region_dir(root): return Path(root) / "dimensions" / "minecraft" / a.dimension / "region"


def run(name, order, threads, r):
    root = lab.LOCAL / "worlds" / f"{tag}-{name}"
    shutil.rmtree(root, ignore_errors=True); root.mkdir(parents=True)
    shutil.copy(template / "level.dat", root / "level.dat"); shutil.copytree(template / "data", root / "data")
    env = dict(os.environ, PARITY_GEN_ORDER=order, PUMPKIN_GEN_THREADS=str(threads))
    return root, lambda rr: subprocess.run([str(exe), "worldgen", str(root), str(a.seed), a.dimension, *map(str, rr)],
                                           capture_output=True, text=True, env=env)


def load(root):
    return anvil.read_dimension_chunks(region_dir(root))


def chunk_view(c):
    blocks = {}; biomes = {}
    for s in c["sections"]:
        b = anvil.section_blocks(s)
        blocks[s["Y"]] = b if b is not None else ["minecraft:air"] * 4096
        bm = anvil.section_biomes(s)
        if bm is not None: biomes[s["Y"]] = bm
    bes = sorted(anvil.canon(e) for e in c.get("block_entities", []))
    hm = anvil.canon(c.get("Heightmaps", {}))
    light = {s["Y"]: (anvil.canon(s.get("SkyLight")), anvil.canon(s.get("BlockLight"))) for s in c["sections"]} if a.light else None
    return blocks, biomes, bes, hm, light


def compare(ref, got, label, only=None):
    nb = nbi = nbe = nhm = nli = nchunks = missing = 0
    worst = []
    for pos, rc in ref.items():
        if only is not None and pos not in only: continue
        if rc.get("Status", rc.get("status")) not in ("minecraft:full", "full"): continue
        gc = got.get(pos)
        if gc is None: missing += 1; continue
        rb, rbi, rbe, rhm, rli = chunk_view(rc); gb, gbi, gbe, ghm, gli = chunk_view(gc)
        d = 0
        for y in set(rb) | set(gb):
            x, z = rb.get(y), gb.get(y)
            if x is None or z is None: d += 4096; continue
            if x != z: d += sum(1 for i in range(4096) if x[i] != z[i])
        nb += d
        if rbi != gbi: nbi += 1
        if rbe != gbe: nbe += 1
        if rhm != ghm: nhm += 1
        if rli != gli: nli += 1
        if d or rbi != gbi or rbe != gbe or rhm != ghm: nchunks += 1; worst.append((d, pos))
    worst.sort(reverse=True)
    print(f"  {label}: block diffs {nb} in {nchunks} chunks; biome-differing chunks {nbi}; block-entity-differing {nbe}; heightmap-differing {nhm}"
          + (f"; light-differing {nli}" if a.light else "") + (f"; missing {missing}" if missing else "")
          + (f"; worst {worst[:3]}" if worst else ""))
    return nb + nbi + nbe + nhm + missing


results = {}
bad = 0
cfgs = [c.split(":") for c in a.configs.split(",")]
for order, threads in cfgs:
    name = f"{order}{threads}"
    root, go = run(name, order, threads, rect)
    r = go(rect)
    if r.returncode: sys.exit(f"{name} failed:\n{r.stderr[-2000:]}")
    if "decoration trace" in r.stderr:
        print(f"  {name}: " + "\n  ".join(l for l in r.stderr.splitlines() if "decoration trace" in l)[:3000])
    results[name] = load(root)
    print(f"generated {name}: {len(results[name])} chunks")
names = list(results)
ref = results[names[0]]
in_rect = {(x, z) for x in range(rect[0], rect[2] + 1) for z in range(rect[1], rect[3] + 1)}
if a.dimension == "overworld":
    # a generator that decorates nothing is trivially reproducible: the reference must hold decoration blocks
    feats = sum(1 for pos, c in ref.items() if pos in {(x, z) for x in range(rect[0], rect[2] + 1) for z in range(rect[1], rect[3] + 1)}
                for s_ in c["sections"] for b in (anvil.section_blocks(s_) or []) if b.endswith("coal_ore") or b.endswith("_leaves"))
    if feats == 0:
        sys.exit("the reference world has no ore or leaves at all: decoration did not run")
    print(f"sanity: {feats} ore / leaf blocks in the reference")
print(f"reference {names[0]} (only the {len(in_rect)} requested chunks are compared; the ring around them is saved at "
      "whatever stage the run stopped)")
for n in names[1:]:
    bad += compare(ref, results[n], f"{n} vs {names[0]}", in_rect)
if a.sub:
    sx0, sz0, sx1, sz1 = a.sub
    root, go = run("sub", "fwd", 4, a.sub)
    r = go(a.sub)
    if r.returncode: sys.exit(r.stderr[-2000:])
    inner = {(x, z) for x in range(sx0 + 1, sx1) for z in range(sz0 + 1, sz1)}
    bad += compare(ref, load(root), f"sub rectangle {a.sub} interior vs full run", inner)
if a.restart:
    cx0, cz0, cx1, cz1 = rect
    mid = (cx0 + cx1) // 2
    root, go = run("restart", "fwd", 4, rect)
    for part in ((cx0, cz0, mid, cz1), (mid + 1, cz0, cx1, cz1)):
        r = go(part)
        if r.returncode: sys.exit(r.stderr[-2000:])
    bad += compare(ref, load(root), "two halves with a restart in between vs one run", in_rect)
if not a.keep:
    for n in names + ["sub", "restart"]:
        shutil.rmtree(lab.LOCAL / "worlds" / f"{tag}-{n}", ignore_errors=True)
print("REPRODUCIBLE" if bad == 0 else f"NOT REPRODUCIBLE ({bad} differences)")
sys.exit(1 if bad else 0)
