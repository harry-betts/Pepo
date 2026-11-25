"""ENB-01 comparison: a seeded random-tick-heavy flat world, vanilla (ParityAgent, `-Dparity.seed`) vs Pumpkin
(`PUMPKIN_PARITY_SEED`, same value), compared block by block after N ticks.

Both sides start the world with `random_tick_speed 0`, force-load chunks (0,0)..(1,1), settle, only then raise the speed
and build the scenario with commands (so the world random streams are untouched until the first counted tick; see
METHODS.md ENB-01 "chunk promotion timing"). Families are strips of one block type each; select with
`RT_FAMILIES=wheat,sapling` (default: all families that are enabled in FAMILIES). Ticks: `RT_TICKS=1,2,5,20,100`
(each a separate vanilla+Pumpkin run, the first count that differs is reported with the first differing positions, in
vanilla sampling order of the section). `RT_SPEED` = randomTickSpeed (default 3000, vanilla default is 3).
"""
import json
import os
import shutil
import subprocess
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import anvil  # noqa: E402
import vanilla_world  # noqa: E402

NAME = "random_tick_world"
AREA = "ENB-01 random ticks, seeded vanilla vs Pumpkin"
SEED = 123456789
Y = -60

# family -> commands (relative to a 32x32 area at chunks 0..1; rows are separated so families do not interact)
FAMILIES = {
    "wheat": [
        f"fill 0 {Y-1} 4 31 {Y-1} 5 farmland[moisture=3]",
        f"fill 0 {Y} 4 31 {Y} 5 wheat[age=0]",
    ],
    "beetroot_carrot": [
        f"fill 0 {Y-1} 8 31 {Y-1} 8 farmland[moisture=7]",
        f"fill 0 {Y} 8 15 {Y} 8 beetroots[age=0]",
        f"fill 16 {Y} 8 31 {Y} 8 carrots[age=0]",
    ],
    "sapling": [
        f"fill 0 {Y} 11 31 {Y} 11 oak_sapling[stage=0]",
        f"fill 0 {Y} 14 31 {Y} 14 birch_sapling[stage=0]",
    ],
    # every other sapling species (BLOCK-12q): single saplings spaced 8 apart (a tree is up to 7 wide) and 2x2 groups for the mega / dark
    # species, one species group per family so the trees stay apart (select with RT_FAMILIES=sap_spruce,... one per run)
    "sap_spruce": [
        *[f"setblock {x} {Y} 3 spruce_sapling[stage=0]" for x in (2, 10, 18, 26)],
        *[f"fill {x} {Y} 18 {x + 1} {Y} 19 spruce_sapling[stage=0]" for x in (6, 22)],
    ],
    "sap_jungle": [
        *[f"setblock {x} {Y} 3 jungle_sapling[stage=0]" for x in (2, 10, 18, 26)],
        *[f"fill {x} {Y} 18 {x + 1} {Y} 19 jungle_sapling[stage=0]" for x in (6, 22)],
    ],
    "sap_dark_oak": [f"fill {x} {Y} {z} {x + 1} {Y} {z + 1} dark_oak_sapling[stage=0]" for x in (4, 20) for z in (4, 20)],
    "sap_pale_oak": [f"fill {x} {Y} {z} {x + 1} {Y} {z + 1} pale_oak_sapling[stage=0]" for x in (4, 20) for z in (4, 20)],
    "sap_acacia_cherry": [
        *[f"setblock {x} {Y} 4 acacia_sapling[stage=0]" for x in (3, 11, 19, 27)],
        *[f"setblock {x} {Y} 20 cherry_sapling[stage=0]" for x in (3, 11, 19, 27)],
    ],
    "cactus_cane": [
        f"fill 0 {Y-1} 17 31 {Y-1} 17 sand",
        *[f"setblock {x} {Y} 17 cactus[age=0]" for x in range(0, 32, 2)],   # spaced: adjacent cacti break each other in vanilla
        f"fill 0 {Y-1} 20 31 {Y-1} 20 sand",
        f"fill 1 {Y-1} 21 30 {Y-1} 21 water",   # sugar cane needs adjacent water to survive in vanilla
        f"fill 2 {Y} 20 29 {Y} 20 sugar_cane[age=0]",
    ],
    "grass": [f"fill 0 {Y-1} 0 31 {Y-1} 1 grass_block"],
    "stems": [
        f"fill 0 {Y-1} 30 31 {Y-1} 30 farmland[moisture=7]",
        f"fill 0 {Y} 30 31 {Y} 30 pumpkin_stem[age=0]",
        f"fill 0 {Y-1} 31 31 {Y-1} 31 farmland[moisture=7]",
        f"fill 0 {Y} 31 31 {Y} 31 melon_stem[age=0]",
    ],
    "fire": [
        f"fill 0 {Y-1} 23 31 {Y-1} 23 netherrack",
        # x 1..30: a fire next to the chunk border reads/ignites cells in the unloaded neighbour chunk, which differs
        f"fill 1 {Y} 23 30 {Y} 23 fire[age=0]",
        f"fill 1 {Y} 24 30 {Y+2} 24 oak_planks",
    ],
    "lava": [
        # x 4..27: vanilla lava returns when the sampled neighbour chunk is not loaded (chunk 2 is not forced in vanilla,
        # Pumpkin's `chunk` script op loads it), so keep the row away from the chunk border
        f"fill 4 {Y+3} 26 27 {Y+3} 26 lava",
        f"fill 4 {Y} 26 27 {Y+2} 26 oak_planks",
    ],
    "nether_wart": [
        f"fill 0 {Y-1} 3 31 {Y-1} 3 soul_sand",
        f"fill 0 {Y} 3 31 {Y} 3 nether_wart[age=0]",
    ],
    "kelp": [
        f"fill 0 {Y-1} 9 31 {Y-1} 9 dirt",
        f"fill 0 {Y} 9 31 {Y+9} 9 water",
        f"fill 0 {Y} 9 31 {Y} 9 kelp[age=0]",
    ],
    "cocoa_berries": [
        f"fill 0 {Y} 12 31 {Y+2} 12 jungle_log",
        f"fill 0 {Y} 11 31 {Y} 11 cocoa[age=0,facing=south]",
        f"fill 0 {Y-1} 13 31 {Y-1} 13 grass_block",
        f"fill 0 {Y} 13 31 {Y} 13 sweet_berry_bush[age=0]",
    ],
    "farmland": [
        f"fill 0 {Y-1} 15 31 {Y-1} 15 farmland[moisture=7]",
        f"fill 0 {Y-1} 16 31 {Y-1} 16 farmland[moisture=3]",
        f"fill 0 {Y} 16 31 {Y} 16 wheat[age=0]",
        f"fill 0 {Y-1} 18 31 {Y-1} 18 farmland[moisture=0]",
        f"fill 0 {Y-1} 19 31 {Y-1} 19 farmland[moisture=0]",
        f"fill 0 {Y} 19 31 {Y} 19 carrots[age=0]",
        f"setblock 5 {Y-1} 17 water", f"setblock 20 {Y-1} 17 water",
    ],
    "vines": [
        # sparse: vanilla vines stop spreading once 5 vines are within 4 blocks (canSpread)
        f"fill 0 {Y} 3 31 {Y+4} 3 stone",
        *[f"setblock {x} {Y+1} 4 vine[north=true]" for x in range(1, 32, 9)],
    ],
    "mushroom": [
        f"fill 0 {Y-1} 6 31 {Y-1} 6 podzol",
        f"fill 0 {Y-1} 7 31 {Y-1} 7 mycelium",
        *[f"setblock {x} {Y} 6 brown_mushroom" for x in range(0, 32, 4)],
        *[f"setblock {x} {Y} 7 red_mushroom" for x in range(2, 32, 4)],
    ],
    "nether_plants": [
        f"fill 0 {Y+6} 10 31 {Y+6} 10 netherrack",
        f"fill 0 {Y+5} 10 31 {Y+5} 10 weeping_vines[age=0]",
        f"fill 0 {Y-1} 11 31 {Y-1} 11 netherrack",
        f"fill 0 {Y} 11 31 {Y} 11 twisting_vines[age=0]",
        f"fill 0 {Y+6} 12 31 {Y+6} 12 stone",
        f"fill 0 {Y+5} 12 31 {Y+5} 12 cave_vines[age=0,berries=false]",
    ],
    "gem_crops": [
        f"fill 0 {Y-1} 14 31 {Y-1} 14 farmland[moisture=7]",
        f"fill 0 {Y} 14 15 {Y} 14 torchflower_crop[age=0]",
        f"fill 16 {Y} 14 31 {Y} 14 pitcher_crop[age=0,half=lower]",
    ],
    "decay": [
        f"fill 0 {Y-1} 15 15 {Y-1} 15 grass_block",
        f"fill 0 {Y} 15 15 {Y} 15 stone",
        f"fill 16 {Y-1} 15 31 {Y-1} 15 crimson_nylium",
        f"fill 16 {Y} 15 31 {Y} 15 stone",
        f"fill 0 {Y-1} 17 31 {Y-1} 17 netherrack",
        f"fill 0 {Y-1} 18 31 {Y-1} 18 crimson_nylium",
    ],
    "spread": [
        f"fill 0 {Y-1} 5 31 {Y-1} 5 mycelium",
        f"fill 10 {Y-1} 5 12 {Y-1} 5 dirt",
    ],
    "ice": [
        f"fill 0 {Y-1} 22 31 {Y-1} 22 ice",
        f"fill 0 {Y} 22 31 {Y} 22 torch",
    ],
    "snow": [
        f"fill 0 {Y-1} 24 31 {Y-1} 24 stone",
        f"fill 0 {Y} 24 31 {Y} 24 snow[layers=3]",
        f"fill 0 {Y} 25 31 {Y} 25 torch",
    ],
    "chorus": [
        f"fill 0 {Y-1} 18 31 {Y-1} 18 end_stone",   # flowers only on x 3..28: the chunk-2 edge is not loaded the same way (KNOWN_ISSUES 15f)
        f"fill 3 {Y} 18 28 {Y} 18 chorus_flower[age=0]",
    ],
    "amethyst": [
        f"fill 0 {Y-1} 20 31 {Y-1} 20 stone",
        f"fill 0 {Y} 20 31 {Y} 20 budding_amethyst",
    ],
    "precip": [
        # dry ground that collects snow layers, a pond that freezes from the edge, cauldrons filling
        f"fill 0 {Y-1} 0 31 {Y-1} 31 dirt",
        f"fill 6 {Y-1} 6 13 {Y-1} 13 water",
        f"setblock 20 {Y} 6 cauldron", f"setblock 22 {Y} 6 water_cauldron[level=1]",
        f"setblock 24 {Y} 6 powder_snow_cauldron[level=1]", f"setblock 26 {Y} 6 water_cauldron[level=2]",
        f"setblock 20 {Y} 10 snow[layers=2]", f"fill 20 {Y} 14 24 {Y} 14 stone_slab[type=bottom]",
        f"setblock 28 {Y} 28 torch",
    ],
    "propagule": [
        f"fill 0 {Y-1} 11 31 {Y-1} 11 dirt",
        # x 10..21: a mangrove's roots reach 8+ blocks sideways, a tree near the forced-chunk edge reads the unloaded
        # neighbour chunk (vanilla generates it on demand, Pumpkin sees air there and its roots grow without limit)
        f"fill 10 {Y} 11 21 {Y} 11 mangrove_propagule[age=4,hanging=false,stage=0,waterlogged=false]",
    ],
    "leaves": [f"fill 0 {Y} 27 31 {Y} 27 oak_leaves[persistent=false,distance=7]"],
    # decaying leaf with a vine chain hanging from its side: the chain must collapse like vanilla when the leaf decays
    "vine_chain": [
        *[c for x in range(2, 30, 4) for c in (
            f"setblock {x} {Y + 3} 20 oak_leaves[persistent=false,distance=7]",
            f"setblock {x - 1} {Y + 3} 20 vine[east=true]", f"setblock {x - 1} {Y + 2} 20 vine[east=true]",
            f"setblock {x - 1} {Y + 1} 20 vine[east=true]", f"setblock {x - 1} {Y} 20 vine[east=true]")],
    ],
    "copper": [f"fill 0 {Y-1} 29 31 {Y-1} 29 copper_block"],
    "bamboo": [f"fill 0 {Y} 28 31 {Y} 28 bamboo_sapling"],
    # Pass A smoke families (BLOCK-12x/12y, BLOCK-06q, BLKS-09, BIOM-02g)
    "turtle_egg": [
        f"fill 0 {Y-1} 13 31 {Y-1} 13 sand",
        *[f"setblock {x} {Y} 13 turtle_egg[eggs={1 + x % 4},hatch={x % 3}]" for x in range(1, 31)],
    ],
    "eyeblossom": [
        f"fill 0 {Y-1} 7 31 {Y-1} 7 coarse_dirt",
        f"fill 1 {Y} 7 15 {Y} 7 open_eyeblossom",
        f"fill 16 {Y} 7 30 {Y} 7 closed_eyeblossom",
    ],
    "drip": [
        # stalactites under a stone ceiling with water (x 2..15) / lava (x 16..29) above it, cauldrons below: fluid drip fill;
        # second row: dripstone_block ceiling with water above it (stalactite growth)
        f"fill 1 {Y+4} 1 30 {Y+5} 3 stone",
        f"fill 2 {Y+5} 2 14 {Y+5} 2 water", f"fill 16 {Y+5} 2 29 {Y+5} 2 lava",
        f"fill 2 {Y+3} 2 29 {Y+3} 2 pointed_dripstone[vertical_direction=down,thickness=tip]",
        f"fill 2 {Y} 2 29 {Y} 2 cauldron",
        f"fill 1 {Y+4} 4 30 {Y+5} 6 stone", f"fill 2 {Y+4} 5 29 {Y+4} 5 dripstone_block", f"fill 2 {Y+5} 5 29 {Y+5} 5 water",
        f"fill 2 {Y+3} 5 29 {Y+3} 5 pointed_dripstone[vertical_direction=down,thickness=tip]",
    ],
    "campfire": [
        f"fill 1 {Y} 9 30 {Y} 9 campfire[lit=true,facing=north]",
        f"fill 1 {Y} 10 30 {Y} 10 soul_campfire[lit=true,facing=north]",
    ],
}
DEFAULT = ["wheat", "beetroot_carrot", "stems", "cactus_cane", "bamboo", "grass", "copper", "fire", "lava"]


def families():
    sel = os.environ.get("RT_FAMILIES")
    names = sel.split(",") if sel else DEFAULT
    if names == ["all"]:
        names = list(FAMILIES)
    return names


def build_commands():
    c = [f"fill 0 {Y-3} 0 31 {Y-2} 31 stone", f"fill 0 {Y-1} 0 31 {Y-1} 31 dirt"] if os.environ.get("RT_DIRT", "1") == "1" else []
    for n in families():
        c += FAMILIES[n]
    return c


def extra_rules():
    """RT_RULES="max_snow_accumulation_height 8;spread_vines false": extra gamerules applied on both sides before the scenario."""
    return [r.strip() for r in os.environ.get("RT_RULES", "").split(";") if r.strip()]


def settle_wait(srv, n):
    srv.cmd("time query gametime")
    start = int(srv.wait_for("game time is", 30).split("game time is")[1].split()[0])
    srv.cmd(f"tick step {n}")
    end = time.time() + 600
    while time.time() < end:
        time.sleep(0.1)
        srv.cmd("time query gametime")
        if int(srv.wait_for("game time is", 30).split("game time is")[1].split()[0]) >= start + n:
            return
    raise TimeoutError("tick step did not finish")


def flat_props():
    biome = os.environ.get("RT_BIOME", "plains")
    return {"level-type": "minecraft:flat", "generate-structures": "false",
            "generator-settings": '{"layers":[{"block":"minecraft:stone","height":1}],"biome":"minecraft:%s","structure_overrides":[]}' % biome}


def vanilla_run(label, ticks, speed, lab):
    root = Path(lab.LOCAL) / "random_tick_world" / f"vanilla-{label}"
    shutil.rmtree(root, ignore_errors=True)
    srv = vanilla_world.Server(root, 4242, seeded_random=SEED, extra_props=flat_props())
    try:
        srv.wait_for("Done (", 300)
        srv.cmd("gamerule random_tick_speed 0")
        srv.wait_for("is now set to", 30)
        srv.cmd("execute in minecraft:overworld run forceload add 0 0 31 31")
        srv.wait_for("force loaded", 120)
        if os.environ.get("RT_WEATHER"):
            # explicit duration: no draw from the world stream; the 40 settle ticks let the rain level ramp past 0.2
            srv.cmd(f"weather {os.environ['RT_WEATHER']} 1000000")
            srv.wait_for("the weather to", 30)
        srv.cmd("tick freeze")
        for _ in range(int(os.environ.get("RT_SETTLE", "40"))):
            settle_wait(srv, 1)
            time.sleep(float(os.environ.get("RT_PAUSE", "0.15")))
        srv.cmd(f"gamerule random_tick_speed {speed}")
        srv.wait_for("is now set to", 30)
        srv.cmd("gamerule fire_spread_radius_around_player -1")     # fire/lava only act near a player otherwise
        srv.wait_for("is now set to", 30)
        for rule in extra_rules():
            srv.cmd(f"gamerule {rule}")
            srv.wait_for("is now set to", 30)
        for line in build_commands():
            srv.cmd(f"execute in minecraft:overworld run {line}")
            srv.wait_for("block", 30)
        settle_wait(srv, ticks)
        srv.cmd("save-all flush")
        srv.wait_for("Saved the game", 300)
    finally:
        srv.stop()
    if os.environ.get("PARITY_RTRACE"):
        (root / "rtrace.txt").write_text("".join(l[l.index("[parity-"):] for l in srv.log if "[parity-rt]" in l or "[parity-chunk]" in l or "[parity-fire" in l or "[parity-focus" in l))
    return root / "world"


def pumpkin_run(label, vroot, ticks, speed, lab):
    root = Path(lab.LOCAL) / "random_tick_world" / f"pumpkin-{label}"
    shutil.rmtree(root, ignore_errors=True)
    root.mkdir(parents=True)
    shutil.copy(vroot / "level.dat", root / "level.dat")
    if (vroot / "data").exists():
        shutil.copytree(vroot / "data", root / "data", ignore=shutil.ignore_patterns(*lab.VANILLA_END_STATE_FILES))
    lines = ["chunk 0 0", "cmd gamerule random_tick_speed 0", "cmd forceload add 0 0 31 31"]
    if os.environ.get("RT_WEATHER"):
        lines.append(f"cmd weather {os.environ['RT_WEATHER']} 1000000")
    lines += [f"tick {os.environ.get('RT_SETTLE', '40')}", f"cmd gamerule random_tick_speed {speed}",
              "cmd gamerule fire_spread_radius_around_player -1"]
    lines += [f"cmd gamerule {r}" for r in extra_rules()]
    lines += [f"cmd {c}" for c in build_commands()]
    lines.append(f"tick {ticks}")
    sp = Path(lab.LOCAL) / "random_tick_world" / f"script-{label}.txt"
    sp.write_text("\n".join(lines) + "\n")
    env = dict(os.environ)
    if os.environ.get("RT_PROD") != "1":
        env["PUMPKIN_PARITY_SEED"] = str(SEED)      # RT_PROD=1: production path (parallel callbacks, entropy-seeded stream)
    if os.environ.get("PARITY_RTRACE"):
        env["PUMPKIN_PARITY_TRACE"] = "1"
    r = subprocess.run([str(lab.probe_binary()), "redstone", str(root), str(sp)], capture_output=True, text=True, env=env)
    if r.returncode:
        raise RuntimeError("pumpkin redstone failed:\n" + r.stderr[-3000:])
    (root.parent / f"ptrace-{label}.txt").write_text("\n".join(l for l in r.stderr.splitlines() if l.startswith("[parity-")))
    return root, r.stderr


def blocks(world):
    """{(x, y, z): block} of non-air blocks above the stone floor in chunks 0..1 of the overworld."""
    out = {}
    base = Path(world) / "dimensions" / "minecraft" / "overworld" / "region"
    for f in sorted(base.glob("r.*.*.mca")):
        for cx, cz, nbt in anvil.read_region(f):
            if not (0 <= cx <= 1 and 0 <= cz <= 1):
                continue
            for sec in nbt.get("sections", []):
                sy = sec.get("Y", 0)
                b = anvil.section_blocks(sec)
                if not b:
                    continue
                for i, name in enumerate(b):
                    if name in ("minecraft:air", "minecraft:cave_air", "minecraft:stone"):
                        continue
                    out[(cx * 16 + (i & 15), sy * 16 + (i >> 8), cz * 16 + ((i >> 4) & 15))] = name
    return out


def trace_diff(vroot, perr, show=6):
    """RT_TRACE=1 (vanilla -Dparity.rtrace, Pumpkin PUMPKIN_PARITY_TRACE): first differing sampled random tick."""
    import re
    v = []
    for l in (vroot.parent / "rtrace.txt").read_text().splitlines():
        m = re.match(r"\[parity-rt\] BlockPos\{x=(-?\d+), y=(-?\d+), z=(-?\d+)\} Block\{([^}]*)\}.* random=(\S+)", l)
        if m:
            v.append(("rt",) + tuple(m.groups()[:3]) + (m.group(4), m.group(5)))
        elif l.startswith("[parity-fire"):
            m = re.match(r"\[parity-(fire\w*)\] (?:Mutable)?BlockPos\{x=(-?\d+), y=(-?\d+), z=(-?\d+)\} random=(\S+)", l)
            v.append(m.groups())
        elif l.startswith("[parity-chunk]"):
            m = re.search(r"\[(-?\d+), (-?\d+)\] random=(\S+)", l)
            v.append(("chunk",) + tuple(m.groups()))
    p = []
    for l in perr.splitlines():
        t = l.split()
        if l.startswith("[parity-rt]"):
            p.append(("rt", t[1], t[2], t[3], "minecraft:" + t[4], t[5].removeprefix("random=")))
        elif l.startswith("[parity-fire"):
            p.append((t[0][len("[parity-"):-1], t[1], t[2], t[3], t[4].removeprefix("random=")))
        elif l.startswith("[parity-chunk]"):
            p.append(("chunk", t[1], t[2], t[3].removeprefix("random=")))
    def trim(ev):
        while len(ev) > 1 and ev[0][0] == "chunk" and ev[1][0] != "rt":
            ev = ev[1:]
        return ev
    v, p = trim(v), trim(p)
    print(f"    trace: vanilla {len(v)} events, pumpkin {len(p)} events")
    for i, (a, b) in enumerate(zip(v, p)):
        if a != b:
            print(f"    first trace divergence at event {i}: vanilla {a} pumpkin {b}")
            print(f"       vanilla ctx {v[max(0, i - 2):i + 3]}")
            print(f"       pumpkin ctx {p[max(0, i - 2):i + 3]}")
            return
    if len(v) != len(p):
        print(f"    traces agree on the common prefix of {min(len(v), len(p))}; lengths differ")


def run(lab_, fresh=False, show=int(os.environ.get("RT_SHOW", "8"))):
    empty = Path(lab_.LOCAL) / "empty.txt"
    empty.parent.mkdir(parents=True, exist_ok=True)
    empty.write_text("\n")
    anvil.set_defaults(lab_.run_oracle("BlockDefaults", empty).splitlines())
    speed = int(os.environ.get("RT_SPEED", "3000"))
    ticks_list = [int(t) for t in os.environ.get("RT_TICKS", "1,5,20,60").split(",")]
    print(f"  families={families()} speed={speed} ticks={ticks_list}")
    bad = 0
    cases = 0
    for t in ticks_list:
        vroot = vanilla_run(f"t{t}", t, speed, lab_)
        proot, err = pumpkin_run(f"t{t}", vroot, t, speed, lab_)
        for l in err.splitlines():
            if "command failed" in l:
                print("    pumpkin:", l[:200])
        v, p = blocks(vroot), blocks(proot / "")
        cases += 1
        if os.environ.get("RT_PROD") == "1":
            # statistical comparison (M6): per-state counts, tolerance 5 sigma of the Poisson difference + 2
            from collections import Counter
            cv, cp = Counter(v.values()), Counter(p.values())
            worst = 0.0
            outliers = []
            for st in sorted(set(cv) | set(cp)):
                a, b = cv.get(st, 0), cp.get(st, 0)
                z = abs(a - b) / max(1.0, (a + b) ** 0.5)
                worst = max(worst, z)
                if abs(a - b) > 5 * (a + b) ** 0.5 + 2:
                    outliers.append((st, a, b))
            n_states = len(set(cv) | set(cp))
            print(f"  ticks={t}: STATISTICAL {n_states} distinct states, vanilla {sum(cv.values())} blocks, pumpkin {sum(cp.values())}, worst |a-b|/sqrt(a+b)={worst:.2f}, outliers(>5 sigma+2)={len(outliers)}")
            for o in outliers[:show]:
                print(f"     outlier {o}")
            bad += bool(outliers)
            continue
        if os.environ.get("RT_DUMP"):
            import json as _j
            Path(os.environ["RT_DUMP"]).write_text(_j.dumps({"v": {",".join(map(str, k)): x for k, x in v.items()}, "p": {",".join(map(str, k)): x for k, x in p.items()}}))
        diff = sorted((k for k in set(v) | set(p) if v.get(k) != p.get(k)), key=lambda k: (k[1], k[2], k[0]))
        print(f"  ticks={t}: vanilla {len(v)} blocks, pumpkin {len(p)} blocks, {len(diff)} differ")
        if os.environ.get("PARITY_RTRACE"):
            trace_diff(vroot, err)
        if diff:
            bad += 1
            for k in diff[:int(os.environ.get("RT_SHOW", show))]:
                print(f"     {k}: vanilla={v.get(k)} pumpkin={p.get(k)}")
            if os.environ.get("RT_CONTINUE") != "1":
                print(f"  FIRST DIVERGENCE at tick count {t} (previous counts matched: {ticks_list[:ticks_list.index(t)]})")
                break
    return {"cases": cases, "mismatches": bad}
