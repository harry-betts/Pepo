"""ENB-01 determinism proof for the vanilla oracle: the same -Dparity.seed gives byte-identical saved worlds after a
random-tick-heavy scenario, a different seed gives a different world.

Vanilla side only (Pumpkin's seeded stream is the second half of ENB-01). Runs the dedicated server under
oracle/ParityAgent three times with seed A and once with seed B on a flat world (no worldgen thread races), with
`randomTickSpeed 3000`, forced chunks full of crops, saplings, grass spread, fire, lava, leaves, cactus, vines ...
frozen and advanced with `tick step`. The saved region/entities files are canonicalised (block states, block
entities, entities; no timestamps) and hashed. Env: RNG_DET_RUNS (default 3), RNG_DET_TICKS (default 100).
"""
import hashlib
import json
import os
import shutil
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import anvil  # noqa: E402
import vanilla_world  # noqa: E402

NAME = "rng_determinism"
AREA = "ENB-01 seeded vanilla randomness"
SEED_A, SEED_B = 123456789, 987654321
DIM = "minecraft:overworld"
Y = -60  # flat world with the single stone layer at y=-64: builds happen on a generated dirt floor at y=-61 (see scenario)


def scenario():
    f = lambda x0, y0, z0, x1, y1, z1, b: f"fill {x0} {y0} {z0} {x1} {y1} {z1} {b}"
    c = []
    # 32x32 area, rows of 4 along z; each strip is its own random-tick family
    c.append(f(0, Y - 1, 0, 31, Y - 1, 31, "dirt"))                    # grass surface becomes dirt: grass spreads from seeds
    c.append(f(0, Y - 1, 0, 31, Y - 1, 1, "grass_block"))
    c.append(f(0, Y - 1, 4, 31, Y - 1, 5, "farmland[moisture=3]"))      # crops need farmland
    c.append(f(0, Y, 4, 31, Y, 5, "wheat[age=0]"))
    c.append(f(0, Y - 1, 8, 31, Y - 1, 8, "farmland[moisture=7]"))
    c.append(f(0, Y, 8, 15, Y, 8, "beetroots[age=0]"))
    c.append(f(16, Y, 8, 31, Y, 8, "carrots[age=0]"))
    c.append(f(0, Y, 11, 31, Y, 11, "oak_sapling[stage=0]"))
    c.append(f(0, Y, 14, 31, Y, 14, "birch_sapling[stage=0]"))
    c.append(f(0, Y, 17, 31, Y, 17, "cactus[age=0]"))
    c.append(f(0, Y - 1, 20, 31, Y - 1, 20, "sand"))
    c.append(f(0, Y, 20, 31, Y, 20, "sugar_cane[age=0]"))
    c.append(f(0, Y - 1, 23, 31, Y - 1, 23, "netherrack"))
    c.append(f(0, Y, 23, 31, Y, 23, "fire[age=0]"))
    c.append(f(0, Y, 24, 31, Y + 2, 24, "oak_planks"))                  # fuel for the fire
    c.append(f(0, Y + 3, 26, 31, Y + 3, 26, "lava"))                    # lava next to wood: lava fire spread
    c.append(f(0, Y, 26, 31, Y + 2, 26, "oak_planks"))
    c.append(f(0, Y, 27, 31, Y + 2, 27, "oak_leaves[persistent=false,distance=7]"))  # decay + drops
    c.append(f(0, Y - 1, 29, 31, Y - 1, 29, "copper_block"))           # oxidation
    c.append(f(0, Y, 30, 31, Y, 30, "pumpkin_stem[age=0]"))
    c.append(f(0, Y, 31, 31, Y, 31, "melon_stem[age=0]"))
    c.append(f(0, Y, 29, 31, Y, 29, "bamboo_sapling"))
    return c


def settle_wait(srv, n):
    srv.cmd("time query gametime")
    start = int(srv.wait_for("game time is", 30).split("game time is")[1].split()[0])
    srv.cmd(f"tick step {n}")
    end = time.time() + 600
    while time.time() < end:
        time.sleep(0.2)
        srv.cmd("time query gametime")
        if int(srv.wait_for("game time is", 30).split("game time is")[1].split()[0]) >= start + n:
            return
    raise TimeoutError("tick step did not finish")


def canonical(world):
    """-> (sha256, stats, parts). Only the scenario chunks (0..1, 0..1) are compared: blocks, block entities, entities.
    Timestamps are not included. parts = {(kind, cx, cz): canonical text} for diagnosing a mismatch."""
    parts = {}
    base = Path(world) / "dimensions" / "minecraft" / "overworld"
    for sub in ("region", "entities"):
        for f in sorted((base / sub).glob("r.*.*.mca")):
            for cx, cz, nbt in anvil.read_region(f):
                if not (0 <= cx <= 1 and 0 <= cz <= 1):
                    continue
                if sub == "region":
                    rows = []
                    for sec in sorted(nbt.get("sections", []), key=lambda s: s.get("Y", 0)):
                        blocks = anvil.section_blocks(sec)
                        if blocks:
                            rows += [f"{sec.get('Y')},{i}:{b}" for i, b in enumerate(blocks)]
                    parts[("blocks", cx, cz)] = "\n".join(rows)
                    parts[("block_entities", cx, cz)] = json.dumps(nbt.get("block_entities", []), sort_keys=True, default=str)
                else:
                    parts[("entities", cx, cz)] = json.dumps(nbt.get("Entities", []), sort_keys=True, default=str)
    h = hashlib.sha256()
    for k in sorted(parts):
        h.update(repr(k).encode())
        h.update(parts[k].encode())
    stats = {"chunks": len({k[1:] for k in parts}),
             "non_air_blocks": sum(1 for k, v in parts.items() if k[0] == "blocks" for r in v.split("\n") if not r.endswith(":minecraft:air") and not r.endswith(":minecraft:cave_air")),
             "entities": sum(json.loads(v).__len__() for k, v in parts.items() if k[0] == "entities")}
    return h.hexdigest(), stats, parts


def run_once(label, seed, ticks):
    root = Path(vanilla_world.lab.LOCAL) / "rng_determinism" / label
    shutil.rmtree(root, ignore_errors=True)
    srv = vanilla_world.Server(root, 4242, seeded_random=seed, extra_props={
        "level-type": "minecraft:flat", "generate-structures": "false",
        # one stone layer: no random-ticking blocks outside the scenario chunks (default flat grass would consume world RNG
        # in every spawn chunk, and the number of ticking spawn chunks changes with wall-clock promotion timing)
        "generator-settings": '{"layers":[{"block":"minecraft:stone","height":1}],"biome":"minecraft:plains","structure_overrides":[]}'})
    try:
        srv.wait_for("Done (", 300)
        # tickChunk draws randomTickSpeed times from the world RNG in EVERY ticking chunk, so while chunks are still
        # being promoted (wall-clock timing) the speed must be 0, else the RNG state depends on promotion timing.
        srv.cmd("gamerule random_tick_speed 0")
        srv.wait_for("is now set to", 30)
        srv.cmd(f"execute in {DIM} run forceload add 0 0 31 31")
        srv.wait_for("force loaded", 120)
        srv.cmd("tick freeze")
        for _ in range(int(os.environ.get("RNG_DET_SETTLE", "40"))):                      # let the forced chunks reach entity-ticking before building
            settle_wait(srv, 1)
            time.sleep(float(os.environ.get("RNG_DET_PAUSE", "0.15")))
        srv.cmd("gamerule random_tick_speed 3000")
        srv.wait_for("is now set to", 30)
        for line in scenario():
            srv.cmd(f"execute in {DIM} run {line}")
            srv.wait_for("Successfully filled", 30)
        settle_wait(srv, ticks)
        srv.cmd("save-all flush")
        srv.wait_for("Saved the game", 300)
    finally:
        srv.stop()
    trace = [l.strip() for l in srv.log if "[parity-seed]" in l]
    return canonical(root / "world"), trace


def run(lab_, fresh=False, show=8):
    runs = int(os.environ.get("RNG_DET_RUNS", "3"))
    ticks = int(os.environ.get("RNG_DET_TICKS", "100"))
    same = [run_once(f"a{i}", SEED_A, ticks) for i in range(runs)]
    other = run_once("b0", SEED_B, ticks)
    hashes = [s[0][0] for s in same]
    parts0 = same[0][0][2]
    for i, ((hh, st, _), tr) in enumerate(same + [other]):
        print(f"  run {'a%d' % i if i < runs else 'b0'} seed={SEED_A if i < runs else SEED_B}: {hh[:16]} {st}")
        for t in tr[:show]:
            print("     " + t)
    bad = 0
    if len(set(hashes)) != 1:
        bad += 1
        print("  FAIL: identical seed gave different worlds")
        for i, (r, _) in enumerate(same[1:], 1):
            for k in sorted(set(parts0) | set(r[2])):
                x, y = parts0.get(k, ""), r[2].get(k, "")
                if x != y:
                    d = [(a, b) for a, b in zip(x.split("\n"), y.split("\n")) if a != b]
                    print(f"    run a{i} vs a0 differs in {k}: {len(d)} rows; first {d[:show]}")
    if other[0][0] in hashes:
        bad += 1
        print("  FAIL: different seed gave the same world (seed not used?)")
    if same[0][0][1]["non_air_blocks"] == 0:
        bad += 1
        print("  FAIL: nothing saved")
    return {"cases": runs + 1, "mismatches": bad}
