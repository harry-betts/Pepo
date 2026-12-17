"""End-to-end world generation: real vanilla server vs Pumpkin, compared chunk by chunk.

Vanilla generates `minecraft:full` chunks for a seed/dimension/rectangle (tools/parity/vanilla_world.py);
Pumpkin generates the same rectangle from the same level.dat; block states, biomes (and optionally more)
are compared per position. Use `--show N` to print more per-chunk detail, and env WORLDGEN_CASES to pick
cases ("seed:dimension:cx0,cz0,cx1,cz1;...").
"""
import collections
import os
import shutil
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import anvil  # noqa: E402
import vanilla_world  # noqa: E402

NAME = "worldgen_e2e"
AREA = "pumpkin-world generation (noise, surface, carvers, features, structures)"

CASES = [
    (12345, "overworld", (0, 0, 7, 7)),
    (-4172144997902289642, "overworld", (-4, -4, 3, 3)),
    (12345, "the_nether", (0, 0, 7, 7)),
    (12345, "the_end", (0, 0, 7, 7)),
]


def cases():
    env = os.environ.get("WORLDGEN_CASES")
    if not env:
        return CASES
    out = []
    for c in env.split(";"):
        seed, dim, rect = c.split(":")
        out.append((int(seed), dim, tuple(int(v) for v in rect.split(","))))
    return out


def pumpkin_world(lab, vanilla_root, seed, dimension, rect, fresh):
    key = lab.sha(seed, dimension, rect)[:12]
    root = lab.LOCAL / "worlds" / f"pumpkin-{seed}-{dimension}-{key}"
    shutil.rmtree(root, ignore_errors=True)
    root.mkdir(parents=True)
    shutil.copy(vanilla_root / "level.dat", root / "level.dat")
    shutil.copytree(vanilla_root / "data", root / "data")   # world_gen_settings.dat holds the seed in 26.x
    exe = lab.probe_binary()
    r = subprocess.run([str(exe), "worldgen", str(root), str(seed), dimension, *map(str, rect)], capture_output=True, text=True)
    if r.returncode:
        sys.exit(f"pumpkin worldgen failed:\n{r.stderr[-3000:]}")
    return root


def dim_dir(root, dimension):
    return Path(root) / "dimensions" / "minecraft" / dimension / "region"


def compare_chunk(v, p):
    """-> (block_mismatches Counter[(vanilla, pumpkin)], biome_mismatches, n_blocks)"""
    blocks = collections.Counter()
    biomes = collections.Counter()
    vs = {s["Y"]: s for s in v["sections"]}
    ps = {s["Y"]: s for s in p["sections"]}
    for y in sorted(set(vs) | set(ps)):
        a = anvil.section_blocks(vs[y]) if y in vs else ["<no section>"] * 4096
        b = anvil.section_blocks(ps[y]) if y in ps else ["minecraft:air"] * 4096
        if a is None: a = ["minecraft:air"] * 4096
        if b is None: b = ["minecraft:air"] * 4096
        if a != b:
            for x, z in zip(a, b):
                if x != z:
                    blocks[(x, z)] += 1
        ba = anvil.section_biomes(vs[y]) if y in vs else None
        bb = anvil.section_biomes(ps[y]) if y in ps else None
        if ba and bb and ba != bb:
            for x, z in zip(ba, bb):
                if x != z:
                    biomes[(x, z)] += 1
    return blocks, biomes


def run(lab, fresh=False, show=8):
    empty = lab.LOCAL / "empty.txt"
    empty.parent.mkdir(parents=True, exist_ok=True)
    empty.write_text("\n")
    anvil.set_defaults(lab.run_oracle("BlockDefaults", empty).splitlines())
    total_cases = 0
    mismatched = 0
    for seed, dimension, rect in cases():
        vroot = vanilla_world.generate(seed, dimension, rect, fresh=fresh)
        proot = pumpkin_world(lab, vroot, seed, dimension, rect, fresh)
        vc = anvil.read_dimension_chunks(dim_dir(vroot, dimension))
        pc = anvil.read_dimension_chunks(dim_dir(proot, dimension))
        bad_chunks = 0
        all_blocks = collections.Counter()
        all_biomes = collections.Counter()
        missing = 0
        n = 0
        for cx in range(rect[0], rect[2] + 1):
            for cz in range(rect[1], rect[3] + 1):
                n += 1
                v, p = vc.get((cx, cz)), pc.get((cx, cz))
                if v is None or p is None or v.get("status") != "minecraft:full" or p.get("status") != "minecraft:full":
                    missing += 1
                    continue
                b, bi = compare_chunk(v, p)
                if b or bi:
                    bad_chunks += 1
                all_blocks.update(b)
                all_biomes.update(bi)
        total_cases += n
        mismatched += bad_chunks + missing
        print(f"  seed={seed} {dimension} rect={rect}: {n} chunks, {bad_chunks} differ, {missing} missing/not-full; "
              f"{sum(all_blocks.values())} block diffs, {sum(all_biomes.values())} biome-cell diffs")
        for (a, b), c in all_blocks.most_common(show):
            print(f"      block vanilla={a} pumpkin={b}: {c}")
        for (a, b), c in all_biomes.most_common(min(show, 4)):
            print(f"      biome vanilla={a} pumpkin={b}: {c}")
    return {"cases": total_cases, "mismatches": mismatched}
