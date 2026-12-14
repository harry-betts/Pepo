"""Isolated world-generation FEATURES parity: one chunk decorated at a time, on both sides.

`worldgen_e2e` compares whole regions, but vanilla (and Pumpkin) decorate neighbouring chunks in a
scheduler-dependent order and features write into neighbouring chunks, so two *vanilla* runs already differ by
~25k blocks (see docs/parity/KNOWN_ISSUES.md #4). Here each corpus chunk is the only one decorated within its 3x3
neighbourhood: vanilla via `oracle/FeaturesOracle.java` (the real dedicated server, chunk requested at status
FEATURES, neighbours stay at TERRAIN), Pumpkin via `pumpkin-parity features` (3x3 chunks generated to Carvers,
Features run on the centre only). The 3x3 block areas are then compared exactly.

Cases: env WORLDGEN_FEATURES_CASES="seed:dimension:cx0,cz0,cx1,cz1[:step]" (centres every `step` chunks, default 3,
must be >= 3 so neighbourhoods are disjoint). Default: far from the world spawn (the vanilla server fully generates the chunks around spawn at start-up, which
decorates them in the normal scheduler order and would contaminate the isolation).
Env WORLDGEN_FEATURES_DETAIL=<n>: print every differing block (y z x vanilla pumpkin) of the n smallest diffs.
"""
import collections
import os
import shutil
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import lab  # noqa: E402

NAME = "worldgen_features"
AREA = "pumpkin-world feature placement (isolated per chunk)"

CASES = [
    (12345, "overworld", (24, 24, 39, 39), 5),
    # Spawn of this seed is at chunk (-28, -27): the vanilla server fully generates the spawn area at
    # start-up, which contaminates isolated chunks near it. Keep sampled centres >= 15 chunks away.
    (-4172144997902289642, "overworld", (-65, -65, -50, -50), 5),
    (-4172144997902289642, "overworld", (40, 40, 55, 55), 5),
    # pale garden east and west of the spawn (0, 0) of this seed: pale oak trees with the `pale_moss` decorator (shuffle
    # draw, ground moss patch) and moss carpets against leaves (WORLD-05)
    (424242, "overworld", (5, -10, 11, 11), 3),
    (424242, "overworld", (-11, -10, -5, 11), 3),
]


def cases():
    env = os.environ.get("WORLDGEN_FEATURES_CASES")
    if not env:
        return CASES
    out = []
    for c in env.split(";"):
        parts = c.split(":")
        if "/" in parts[2]:
            # explicit centre list "x,z/x,z/..." (step 0), e.g. the start chunks of chosen structures
            cl = tuple(tuple(int(v) for v in p.split(",")) for p in parts[2].split("/") if p)
            out.append((int(parts[0]), parts[1], cl, 0))
            continue
        seed, dim, rect = parts[0], parts[1], tuple(int(v) for v in parts[2].split(","))
        out.append((int(seed), dim, rect, int(parts[3]) if len(parts) > 3 else 3))
    return out


_FLUIDAIR = {"air", "cave_air", "void_air", "water", "lava"}
_TERRAIN = {"stone", "deepslate", "tuff", "granite", "diorite", "andesite", "dirt", "coarse_dirt", "gravel", "sand",
            "red_sand", "sandstone", "red_sandstone", "netherrack", "basalt", "blackstone", "end_stone", "calcite",
            "dripstone_block", "clay", "grass_block", "podzol", "mycelium", "mud", "terracotta", "snow_block", "ice",
            "packed_ice", "blue_ice", "bedrock", "magma_block", "soul_sand", "soul_soil", "rooted_dirt", "moss_block"}
_SURFACE = _TERRAIN - {"stone", "deepslate", "tuff", "granite", "diorite", "andesite", "netherrack", "basalt",
                       "blackstone", "end_stone", "calcite", "dripstone_block", "magma_block"}


def _row_class(pair):
    """Row of one differing block pair: WORLD-04 carvers/fluids (terrain block vs air/fluid), WORLD-03 surface rules and
    material placement (two terrain/surface blocks, bedrock included), WORLD-05 everything else (features, ores, plants,
    structure pieces)."""
    a, b = pair
    if (a in _FLUIDAIR and b in _TERRAIN) or (b in _FLUIDAIR and a in _TERRAIN) or (a in _FLUIDAIR and b in _FLUIDAIR):
        return "WORLD-04"
    if a in _TERRAIN and b in _TERRAIN:
        return "WORLD-03"
    return "WORLD-05"


def _row_summary(per_centre):
    """Per-row text for `raise_l2.py` (`ROW: N same, M DIFF`): a centre is a DIFF of a row when one of its differing
    blocks falls into that row's class (isolated 3x3 areas, features status; D3 in DEVIATIONS)."""
    out = []
    for row in ("WORLD-03", "WORLD-04", "WORLD-05"):
        bad = sum(1 for _, _, _, cc in per_centre if any(_row_class(p) == row for p in cc))
        out.append(f"{row}: {len(per_centre) - bad} same, {bad} DIFF")
    print("  rows: " + "; ".join(out))


def centres(rect, step):
    if step == 0:
        return list(rect)
    return [(x, z) for x in range(rect[0], rect[2] + 1, step) for z in range(rect[1], rect[3] + 1, step)]


SPAWN_GUARD = 4
ONLY = os.environ.get("PARITY_ONLY_FEATURES", "")   # isolate placed features (vanilla datapack + PUMPKIN_PARITY_ONLY_FEATURES)
STATUS = os.environ.get("WORLDGEN_FEATURES_STATUS", "features")   # "terrain": compare the state before decoration


def vanilla_dump(seed, dim, cs, oracle="FeaturesOracle"):
    """Run the vanilla oracle (cached). Returns (dump path, server world dir containing level.dat/data)."""
    classes = lab.build_oracle(oracle)
    key = lab.sha(lab.file_sha(lab.PARITY / "oracle" / f"{oracle}.java"), lab.jar_id(), seed, dim, cs, STATUS, ONLY)[:16]
    work = lab.LOCAL / "worlds" / f"vfeat-{seed}-{dim}-{key}"
    out = work / "features.out"
    if out.exists() and (work / "world" / "level.dat").exists():
        return out, work / "world"
    shutil.rmtree(work, ignore_errors=True)
    work.mkdir(parents=True)
    (work / "eula.txt").write_text("eula=true\n")
    props = {"level-seed": str(seed), "online-mode": "false", "server-port": str(lab.free_port()),
             "view-distance": "2", "simulation-distance": "2", "spawn-protection": "0", "max-tick-time": "-1",
             "enable-jmx-monitoring": "false", "spawn-monsters": "false", "spawn-animals": "false",
             "spawn-npcs": "false", "generate-structures": "true", "level-type": "minecraft:normal",
             "enable-query": "false", "enable-rcon": "false", "sync-chunk-writes": "false"}
    if ONLY:
        import types, vanilla_world
        vanilla_world.Server._write_only_features_pack(types.SimpleNamespace(dir=work), ONLY)
        props["initial-enabled-packs"] = "vanilla,file/parity_only_features"
    (work / "server.properties").write_text("".join(f"{k}={v}\n" for k, v in props.items()))
    corpus = work / "corpus.txt"
    corpus.write_text("".join(f"{dim} {x} {z}\n" for x, z in cs))
    tmp = work / "features.tmp"
    r = subprocess.run(["java", f"-Xmx{os.environ.get('PARITY_FEATURES_XMX', '3g')}", "-XX:+UseG1GC", "--add-opens", "java.base/java.lang=ALL-UNNAMED",
                        "-cp", lab.classpath([classes]), oracle, str(corpus), str(tmp), STATUS],
                       cwd=work, stdin=subprocess.DEVNULL, capture_output=True, text=True)
    if r.returncode or not tmp.exists():
        sys.exit(f"FeaturesOracle failed:\n{r.stdout[-2000:]}\n{r.stderr[-3000:]}")
    tmp.rename(out)
    return out, work / "world"


def pumpkin_dump(vworld, seed, dim, cs):
    key = lab.sha(seed, dim, cs, STATUS, ONLY)[:12]
    root = lab.LOCAL / "worlds" / f"pfeat-{seed}-{dim}-{key}"
    shutil.rmtree(root, ignore_errors=True)
    root.mkdir(parents=True)
    shutil.copy(vworld / "level.dat", root / "level.dat")
    shutil.copytree(vworld / "data", root / "data")
    corpus = root.parent / f"{root.name}.corpus"
    corpus.write_text("".join(f"{x} {z}\n" for x, z in cs))
    out = root.parent / f"{root.name}.out"
    exe = lab.probe_binary()
    r = subprocess.run([str(exe), "features", str(root), str(seed), dim, str(corpus), str(out), STATUS],
                       capture_output=True, text=True)
    if r.returncode:
        sys.exit(f"pumpkin features probe failed:\n{r.stderr[-3000:]}")
    return out


def parse(path):
    """-> {(cx, cz): (min_y, [state per block in y,z,x order])}; also records the centre list."""
    chunks = {}
    centres_seen = []
    cur = None
    for line in Path(path).read_text().splitlines():
        if line.startswith("center "):
            _, dim, cx, cz, *_ = line.split()
            centres_seen.append((int(cx), int(cz)))
        elif line.startswith("chunk "):
            _, cx, cz, min_y, height, *_ = line.split()
            cur = ((int(cx), int(cz)), int(min_y), [])
        elif line == "end":
            states = cur[2]
            chunks.setdefault(cur[0], (cur[1], states))
            cur = None
        elif cur is not None:
            n, s = line.split(" ", 1)
            cur[2].extend([s] * int(n))
    return chunks, centres_seen


def run(lab_, fresh=False, show=8):
    total = 0
    bad_total = 0
    detail = int(os.environ.get("WORLDGEN_FEATURES_DETAIL", "0"))
    for seed, dim, rect, step in cases():
        cs = centres(rect, step)
        if dim == "overworld" and not os.environ.get("WORLDGEN_FEATURES_NEAR_SPAWN"):
            # The vanilla server decorates the spawn area (spawn is ~(0,0)) in normal scheduler order at start-up, so
            # neighbour-spilled blobs/caves are present in the oracle but not in an isolated Pumpkin chunk: centres
            # within SPAWN_GUARD chunks of the origin are false positives (seed 1795976482347272840 centre (-1,-1):
            # 13663 diffs, (0,0): 30769, but (-4,4)/(-5,-5)/(10,-10) pass). Set WORLDGEN_FEATURES_NEAR_SPAWN=1 to keep them.
            kept = [c for c in cs if max(abs(c[0]), abs(c[1])) > SPAWN_GUARD]
            if len(kept) != len(cs):
                print(f"  skipped {len(cs) - len(kept)} centre(s) within {SPAWN_GUARD} chunks of the spawn (vanilla contamination)")
            cs = kept
            if not cs:
                continue
        vout, vworld = vanilla_dump(seed, dim, cs)
        pout = pumpkin_dump(vworld, seed, dim, cs)
        vch, vcen = parse(vout)
        pch, pcen = parse(pout)
        cats = collections.Counter()
        per_centre = []
        for (cx, cz) in cs:
            n = 0
            diffs = []
            ccats = collections.Counter()
            for dx in (-1, 0, 1):
                for dz in (-1, 0, 1):
                    k = (cx + dx, cz + dz)
                    if k not in vch or k not in pch:
                        n += 1 << 20
                        continue
                    miny, a = vch[k]
                    b = pch[k][1]
                    if a == b:
                        continue
                    for i, (x, y) in enumerate(zip(a, b)):
                        if x != y:
                            n += 1
                            cat = (x.split("[")[0][10:], y.split("[")[0][10:])
                            cats[cat] += 1
                            ccats[cat] += 1
                            if detail:
                                diffs.append((miny + i // 256, (cz + dz) * 16 + (i // 16) % 16, (cx + dx) * 16 + i % 16, x, y))
            per_centre.append((n, (cx, cz), diffs, ccats))
        bad = sum(1 for x in per_centre if x[0])
        total += len(cs)
        bad_total += bad
        print(f"  seed={seed} {dim} rect={rect} step={step}: {len(cs)} isolated chunks, {bad} differ, "
              f"{sum(x[0] for x in per_centre)} block diffs (3x3 areas)")
        for (a, b), c in cats.most_common(show):
            print(f"      vanilla={a} pumpkin={b}: {c}")
        _row_summary(per_centre)
        if os.environ.get("WORLDGEN_FEATURES_PER_CENTRE"):
            for n, c, _, ccats in per_centre:
                print(f"    centre {c}: {n} diffs " + ", ".join(f"{a}->{b}:{k}" for (a, b), k in ccats.most_common(4)))
        if detail:
            for n, c, diffs, ccats in sorted((x for x in per_centre if x[0]), key=lambda x: x[:2])[:detail]:
                print(f"    centre {c}: {n} diffs; " + ", ".join(f"{a}->{b}:{k}" for (a, b), k in ccats.most_common(6)))
                for d in diffs[:200]:
                    print("       y%d z%d x%d vanilla=%s pumpkin=%s" % d)
    return {"cases": total, "mismatches": bad_total}
