"""STRU-06 contents evidence: mineshafts (normal and mesa) beyond `l2_stru`'s start-chunk blocks. For several mineshaft starts of
each seed, and for the mesa mineshaft of seed 12345 at chunk (-168,110), chunks spread over the whole start box are decorated
in isolation on both servers (`worldgen_features` machinery, only the centre chunk is written) and compared:
  * `mineshaft_mesa_starts`  start lines (id, box, piece count) of a window around the mesa mineshaft;
  * `mineshaft_blocks`       the 3x3 area of each sampled chunk: no differing block may involve a mineshaft material
                             (`MATERIALS`, cave_air included). Other differences (surface, dripstone features of other rows) are
                             printed as `other` lines and are NOT part of this row;
  * `mineshaft_contents`     the centre chunk's cave spider spawners (block entity: position, mob) and chest minecarts (entity:
                             position, loot table, loot seed). Other block entities that differ are printed as `other`.
A NOTE line counts what the vanilla sample really contains (spawners, chest minecarts, rails, cobwebs, planks types).
Env: `STRU06_STARTS` (normal starts per seed, default 5).

Run: `python3 tools/parity/parity.py stru06_mineshaft`."""
import collections
import os
import re
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
sys.path.insert(0, str(Path(__file__).resolve().parent))
import lab  # noqa: E402
import structure_starts as ss  # noqa: E402
import worldgen_features as wf  # noqa: E402

NAME = "stru06_mineshaft"
AREA = "STRU-06 mineshaft blocks, spawners and chest minecarts over whole start boxes (vanilla vs Pumpkin)"

MATERIALS = {"rail", "cobweb", "oak_planks", "dark_oak_planks", "oak_fence", "dark_oak_fence", "oak_log", "dark_oak_log",
             "iron_chain", "spawner", "wall_torch", "cave_air"}
SEEDS = (12345, -4172144997902289642, 987654321)
SPAWN = {12345: (0, 0), -4172144997902289642: (-28, -27), 987654321: (0, 0)}
MESA = (12345, "overworld", (-176, 102, -160, 118))


def _boxes(rect_case):
    """-> [(start chunk, (minX, minZ, maxX, maxZ) in blocks)] of the vanilla mineshaft starts of one `structure_starts` case."""
    seed, dim, (x0, z0, x1, z1) = rect_case
    cs = [(x, z) for x in range(x0, x1 + 1) for z in range(z0, z1 + 1)]
    key = lab.sha(seed, dim, cs, lab.file_sha(lab.PARITY / "oracle" / "StructuresOracle.java"))[:12]
    work = lab.LOCAL / "worlds" / f"vstruct-{seed}-{dim}-{key}"
    v = ss.parse((work / "starts.out").read_text())
    p = ss.parse((work / "pumpkin.out").read_text())
    out, bad = [], 0
    for c in cs:
        a = sorted(l for l in v.get(c, []) if l.startswith("mineshaft"))
        b = sorted(l for l in p.get(c, []) if l.startswith("mineshaft"))
        bad += a != b
        for line in a:
            f = line.split()
            out.append((c, (int(f[1]), int(f[3]), int(f[4]), int(f[6]))))
    return out, bad


def _centres(seed, boxes, taken):
    """Chunks every 3 chunks inside the boxes, at least 3 apart from each other and 12 from the world spawn."""
    out = []
    sx, sz = SPAWN[seed]
    for _, (ax, az, bx, bz) in boxes:
        for cx in range((ax >> 4) + 1, (bx >> 4) + 1, 3):
            for cz in range((az >> 4) + 1, (bz >> 4) + 1, 3):
                if max(abs(cx - sx), abs(cz - sz)) <= 12:
                    continue
                if all(max(abs(cx - o[0]), abs(cz - o[1])) >= 3 for o in taken):
                    taken.append((cx, cz))
                    out.append((cx, cz))
    return out


def _contents(text):
    # vanilla records a data-less `DUMMY` entry for every block with a block entity whose data was not set
    return sorted(l for l in text.splitlines() if l.startswith(("BE ", "E ")) and " DUMMY " not in l)


def _mine(line):
    return "mob=minecraft:cave_spider" in line or "minecraft:chest_minecart" in line


def _name(state):
    return state.split("[")[0][10:]


def run(lab_, fresh=False, show=8):
    per = int(os.environ.get("STRU06_STARTS", "5"))
    saved = ss.CASES
    cases = [c for c in saved if c[0] in SEEDS and c[1] == "overworld" and c[2] == (-48, -48, 47, 47)]
    ss.CASES = cases + [MESA]
    try:
        ss.run(lab_, fresh, 0)
    finally:
        ss.CASES = saved

    mesa_boxes, mesa_bad = _boxes(MESA)
    mesa_boxes = [b for b in mesa_boxes if b[0] == (-168, 110)]
    print(f"  mineshaft_mesa_starts: " + ("no starts" if not mesa_boxes else "ok" if not mesa_bad else f"{mesa_bad} mismatch(es)"))

    plan = []        # (seed, centres)
    for case in cases:
        boxes, _ = _boxes(case)
        chosen = []
        for c, box in boxes:
            sx, sz = SPAWN[case[0]]
            if max(abs(c[0] - sx), abs(c[1] - sz)) > 20 and all(max(abs(c[0] - o[0]), abs(c[1] - o[1])) >= 14 for o, _ in chosen):
                chosen.append((c, box))
            if len(chosen) == per:
                break
        taken = []
        cs = _centres(case[0], chosen, taken)
        if case[0] == MESA[0]:
            cs += _centres(case[0], mesa_boxes, taken)
        plan.append((case[0], cs))

    os.environ["PARITY_CONTENTS"] = "1"
    total = blocks_bad = contents_bad = 0
    seen = collections.Counter()
    for seed, cs in plan:
        vout, vworld = wf.vanilla_dump(seed, "overworld", cs, "StructureContentsOracle")    # blocks + contents
        pout = wf.pumpkin_dump(vworld, seed, "overworld", cs)
        vtext, ptext = vout.read_text(), pout.read_text()
        vch, _ = _parse(vout)
        pch, _ = _parse(pout)
        va, pa = _contents(vtext), _contents(ptext)
        for line in va:
            f = line.split()
            seen[("cave spider " if "mob=minecraft:cave_spider" in line else "") + (f[6])] += 1
        print(f"  seed={seed}: {len(cs)} isolated chunks; vanilla contents {len(va)}, pumpkin {len(pa)}")
        for cx, cz in cs:
            total += 1
            pairs = collections.Counter()
            n = 0
            for dx in (-1, 0, 1):
                for dz in (-1, 0, 1):
                    k = (cx + dx, cz + dz)
                    if k not in vch or k not in pch:
                        n += 1 << 20
                        continue
                    for x, y in zip(vch[k][1], pch[k][1]):
                        if x != y:
                            n += 1
                            pairs[(x, y)] += 1
                    if not (dx or dz):
                        for s in vch[k][1]:
                            name = s.split("[")[0][10:]
                            if name in ("rail", "cobweb", "oak_planks", "dark_oak_planks", "oak_fence", "dark_oak_fence", "iron_chain",
                                        "spawner"):
                                seen["block " + name] += 1
            if n:
                mine = n >= 1 << 20 or any(_name(a) in MATERIALS or _name(b) in MATERIALS for a, b in pairs)
                blocks_bad += mine
                print(f"    {'blocks' if mine else 'other blocks'} seed={seed} centre {(cx, cz)}: {n} diffs "
                      + "; ".join(f"{a[10:]}->{b[10:]}:{c}" for (a, b), c in pairs.most_common(5)))
            tag = f"{cx} {cz}"
            a = [l for l in va if " ".join(l.split()[1:3]) == tag]
            b = [l for l in pa if " ".join(l.split()[1:3]) == tag]
            if a != b:
                mine = sorted(filter(_mine, a)) != sorted(filter(_mine, b))
                contents_bad += mine
                print(f"    {'contents' if mine else 'other contents'} seed={seed} centre {(cx, cz)}:")
                for l in sorted(set(a) - set(b))[:show]:
                    print(f"        vanilla only: {l}")
                for l in sorted(set(b) - set(a))[:show]:
                    print(f"        pumpkin only: {l}")
    print("NOTE vanilla sample holds: " + ", ".join(f"{k}={v}" for k, v in sorted(seen.items())))
    print("  mineshaft_blocks: " + ("ok" if total and not blocks_bad else f"{blocks_bad} mismatch(es)") + f" ({total} chunks)")
    print("  mineshaft_contents: " + ("ok" if total and not contents_bad else f"{contents_bad} mismatch(es)") + f" ({total} chunks)")
    return {"cases": 2 * total + 1, "mismatches": blocks_bad + contents_bad + bool(mesa_bad)}


def _parse(path):
    """`worldgen_features.parse` on a dump that also holds `BE` / `E` lines."""
    clean = path.parent / (path.name + ".blocks")
    clean.write_text("".join(l + "\n" for l in path.read_text().splitlines() if not l.startswith(("BE ", "E "))))
    return wf.parse(clean)
