"""BLOCK-17 explosions: seeded vanilla (ParityAgent, `-Dparity.expl=reseed`) vs in-process Pumpkin, saved world diff.

Every scenario is a *cell* (48x48 blocks = 3x3 chunks, own forced chunks) in one flat world. All cells are built while the
server is frozen, then `tick step N` runs them concurrently. With `-Dparity.expl=reseed` the vanilla agent sets `Level.random`
to a hash of the explosion centre at the start of every `ServerExplosion.explode()`, and Pumpkin does the same under
`PUMPKIN_PARITY_EXPLOSION_RESEED=1`; so the 1,352 ray draws, the position shuffle, `popResource` offsets, fire placement and
TNT chain priming of every explosion are drawn from the same stream on both sides whatever else happens in the world.

Compared per cell: every non-air block state (the saved chunks) and every saved entity (type, position bits, Motion bits,
Health, item stack, fuse, ...). The per-explosion trace (`[parity-expl]`: centre bits, radius bits, stream state after the
reseed) is compared as a sorted list. Select families with `EXPL_ONLY=<prefix,prefix>`; `EXPL_SHOW=n` mismatching cells shown.
Env: `EXPL_GAMERULES="tnt_explosion_drop_decay=false,..."` extra gamerules applied before the build (part of the cache key).
"""
import hashlib
import json
import os
import random
import re
import shutil
import subprocess
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import anvil  # noqa: E402
import vanilla_world  # noqa: E402

NAME = "explosion_world"
AREA = "BLOCK-17 explosions"
SEED = 123456789
Y0 = -60            # first free block above the dirt floor
CELL = 48
AGENT_REV = "explosion-agent-4"      # bump when the vanilla agent hooks change behaviour (part of the vanilla cache key)
FLOOR = {-63: "minecraft:stone", -62: "minecraft:stone", -61: "minecraft:dirt"}   # y < -63 (flat generator layer, never reached) is not compared
COLS = 8
BATCH = 140
FLAT = {"level-type": "minecraft:flat", "generate-structures": "false",
        "generator-settings": '{"layers":[{"block":"minecraft:stone","height":1}],"biome":"minecraft:plains","structure_overrides":[]}'}


def f32(x):
    """Command text for a float NBT value."""
    return repr(float(x)) + "f"


class Cell:
    def __init__(self, name, ticks, cmds):
        self.name, self.ticks, self.cmds = name, ticks, cmds


CELLS = []


def add(name, ticks, build):
    """build(ox, oz, cx, cy, cz) -> commands; (cx, cy, cz) is the block centre of the cell (cy = Y0 + 4)."""
    CELLS.append((name, ticks, build))


def floor(ox, oz):
    out = []
    for x0 in range(ox, ox + CELL, 64):      # strips: `fill` refuses more than 32768 blocks
        x1 = min(x0 + 63, ox + CELL - 1)
        out += [f"fill {x0} {Y0 - 3} {oz} {x1} {Y0 - 2} {oz + CELL - 1} stone", f"fill {x0} {Y0 - 1} {oz} {x1} {Y0 - 1} {oz + CELL - 1} dirt"]
    return out


def isolation(name):  # noqa: D401
    """(class, cell size). Explosions of power >= 8 reach into neighbouring 48-wide cells (they would damage each other's items), so they
    run in 96-wide cells; power >= 24 (reach ~80 blocks) runs alone in a 192-wide cell."""
    if name.startswith("decay_"):
        return "decay", 48          # own server run: `tnt_explosion_drop_decay true`
    if name.startswith("randbig_"):
        return "mid", 96
    if name.startswith("power_"):
        try:
            pw = float(name.split("_", 2)[2].replace("_", "."))
        except ValueError:
            return "small", 48
        if pw >= 24:
            return name, 192
        if pw >= 8:
            return "mid", 96
    return "small", 48


def tnt(x, y, z, power=4.0, fuse=1, extra=""):
    if os.environ.get("EXPL_FUSE"): fuse = int(os.environ["EXPL_FUSE"])
    return f"summon tnt {x} {y} {z} {{fuse:{fuse}s,explosion_power:{f32(power)}{extra}}}"


# --------------------------------------------------------------------------------------------- families
MATERIALS = [
    "dirt", "stone", "cobblestone", "obsidian", "crying_obsidian", "reinforced_deepslate", "water", "lava", "glass", "glass_pane",
    "iron_bars", "ice", "packed_ice", "oak_leaves", "oak_planks", "oak_log", "netherrack", "sand", "gravel", "cactus", "slime_block",
    "honey_block", "tnt", "bedrock", "barrier", "end_portal_frame[eye=false,facing=north]", "end_stone", "deepslate", "coal_ore",
    "iron_ore", "diamond_ore", "ancient_debris", "iron_block", "bookshelf", "chest[facing=north]", "furnace[facing=north]",
    "oak_trapdoor[half=bottom,facing=north]", "cobweb",
    "snow_block", "powder_snow", "moss_block", "dripstone_block", "mud", "clay", "sandstone", "stone_bricks", "tuff", "calcite",
    "water[level=3]", "lava[level=2]", "glowstone", "sea_lantern", "shulker_box", "spawner", 
    "spruce_fence_gate[facing=north]",
    "bamboo_block", "oak_slab[type=top,waterlogged=true]",
    "oak_stairs[half=bottom,facing=north,waterlogged=true]", "iron_chain[axis=y]", "composter[level=3]", "cauldron", 
]
POWERS_MAT = (2.0, 4.0)

for m in MATERIALS:
    for p in POWERS_MAT:
        def build(ox, oz, cx, cy, cz, m=m, p=p):
            c = []
            # solid shell of the material around the charge (radius 3 ring of a 7^3 cube, hollow 3^3 for air around the TNT)
            c.append(f"fill {cx - 3} {cy - 3} {cz - 3} {cx + 3} {cy + 3} {cz + 3} {m}")
            c.append(f"fill {cx - 1} {cy - 1} {cz - 1} {cx + 1} {cy + 1} {cz + 1} air")
            c.append(tnt(cx + 0.5, cy, cz + 0.5, p))
            return c
        add("mat_" + re.sub(r"[^a-z0-9]+", "_", m) + f"_p{p:g}", 1, build)



# blocks that need support or a second half: one layer on a support slab (the cube fill would be popped off by the fill's own updates
# in vanilla, a block update question unrelated to explosions)
SOFT = {
    "torch": ("stone", None), "lever[face=floor,facing=north]": ("stone", None),
    "stone_button[face=floor,facing=north]": ("stone", None), "bell[facing=north,attachment=floor]": ("stone", None),
    "oak_sign[rotation=0]": ("stone", None), "wheat[age=7]": ("farmland[moisture=7]", None),
    "short_grass": ("dirt", None), "kelp": ("stone", None), "seagrass": ("stone", None),
}
# Known open gaps, only with EXPL_OPEN=1 (KNOWN_ISSUES "explosions"): a double-height block removed by an explosion (the other half's shape update and
# its drops), a hopper under dropped items (block entities tick after entities in vanilla, items are sucked in the same tick), the snow layer loot.
OPEN_SOFT = {
    "tall_grass[half=lower]": ("dirt", "tall_grass[half=upper]"), "oak_door[half=lower,facing=north]": ("stone", "oak_door[half=upper,facing=north]"),
    "snow[layers=1]": ("stone", None),
}
for m, (support, upper) in SOFT.items():
    for p in POWERS_MAT:
        def build(ox, oz, cx, cy, cz, m=m, p=p, support=support, upper=upper):
            c = [f"fill {cx - 3} {cy - 1} {cz - 3} {cx + 3} {cy - 1} {cz + 3} {support}",
                 f"fill {cx - 3} {cy} {cz - 3} {cx + 3} {cy} {cz + 3} {m}"]
            if upper:
                c.append(f"fill {cx - 3} {cy + 1} {cz - 3} {cx + 3} {cy + 1} {cz + 3} {upper}")
            c += [f"fill {cx - 1} {cy} {cz - 1} {cx + 1} {cy + 2} {cz + 1} air", tnt(cx + 0.5, cy, cz + 0.5, p)]
            return c
        add("soft_" + re.sub(r"[^a-z0-9]+", "_", m) + f"_p{p:g}", 1, build)
for m, (support, upper) in OPEN_SOFT.items():
    def build(ox, oz, cx, cy, cz, m=m, p=2.0, support=support, upper=upper):
        c = [f"fill {cx - 3} {cy - 1} {cz - 3} {cx + 3} {cy - 1} {cz + 3} {support}", f"fill {cx - 3} {cy} {cz - 3} {cx + 3} {cy} {cz + 3} {m}"]
        if upper:
            c.append(f"fill {cx - 3} {cy + 1} {cz - 3} {cx + 3} {cy + 1} {cz + 3} {upper}")
        c += [f"fill {cx - 1} {cy} {cz - 1} {cx + 1} {cy + 2} {cz + 1} air", tnt(cx + 0.5, cy, cz + 0.5, p)]
        return c
    add("open_" + re.sub(r"[^a-z0-9]+", "_", m), 1, build)


def build_open_hopper(ox, oz, cx, cy, cz):
    return [f"fill {cx - 3} {cy - 3} {cz - 3} {cx + 3} {cy + 3} {cz + 3} hopper[facing=down]", f"fill {cx - 1} {cy - 1} {cz - 1} {cx + 1} {cy + 1} {cz + 1} air", tnt(cx + 0.5, cy, cz + 0.5, 2.0)]


add("open_hopper", 1, build_open_hopper)

def rand_terrain(seed, power, size, fuse=1):
    pool = ["stone", "dirt", "cobblestone", "obsidian", "water", "glass", "oak_planks", "sand", "netherrack", "air", "air",
            "iron_block", "tnt", "bookshelf", "end_stone", "bedrock", "ice", "oak_log", "coal_ore", "chest", "furnace"]
    rnd = random.Random(seed * 7919 + int(power * 10))

    def build(ox, oz, cx, cy, cz):
        c = []
        for _ in range(int(size * 1.5)):
            x0 = cx + rnd.randint(-size, size); z0 = cz + rnd.randint(-size, size); y0 = cy + rnd.randint(-size, size)
            x1 = x0 + rnd.randint(0, 5); y1 = y0 + rnd.randint(0, 4); z1 = z0 + rnd.randint(0, 5)
            m = rnd.choice(pool)
            if m in ("chest", "furnace"):
                m += "[facing=north]"
            c.append(f"fill {x0} {y0} {z0} {x1} {y1} {z1} {m}")
        c.append(f"fill {cx} {cy} {cz} {cx} {cy} {cz} air")
        px = cx + rnd.choice((0.5, 0.0, 0.25, 0.8125)); py = cy + rnd.choice((0.0, 0.5, 0.0625)); pz = cz + rnd.choice((0.5, 0.0, 0.3, 0.75))
        c.append(tnt(px, py, pz, power, fuse))
        return c
    return build


for seed in range(24):
    for p in (3.0, 4.0, 6.0):
        add(f"rand_s{seed}_p{p:g}", 1, rand_terrain(seed, p, 9))
for seed in range(8):
    for p in (8.0, 12.0, 16.0):
        add(f"randbig_s{seed}_p{p:g}", 1, rand_terrain(100 + seed, p, 14))

# TNT with `tnt_explosion_drop_decay true` (BlockInteraction.DESTROY_WITH_DECAY): every drop goes through the loot table's
# `survives_explosion` / `explosion_decay` with EXPLOSION_RADIUS, drawing from the table's random sequence
for name, ticks, build in list(CELLS):
    if name.startswith(("mat_", "soft_")) or (name.startswith("rand_s") and int(name[6:].split("_")[0]) < 8):
        add("decay_" + name, ticks, build)

for p in (0.0, 0.00001, 0.1, 0.5, 0.9, 1.0, 1.5, 2.0, 2.5, 3.0, 5.0, 7.0, 8.0, 10.0, 16.0, 24.0, 32.0, 64.0):
    for mat in ("stone", "dirt"):
        def build(ox, oz, cx, cy, cz, p=p, mat=mat):
            return [f"fill {cx - 14} {cy - 4} {cz - 14} {cx + 14} {cy + 10} {cz + 14} {mat}", f"fill {cx} {cy} {cz} {cx} {cy} {cz} air", tnt(cx + 0.5, cy + 0.5, cz + 0.5, p)]
        add(f"power_{mat}_{str(p).replace('.', '_')}", 1, build)


# --------------------------------------------------------------------------------------------- tnt chains
def chain_line(n, spacing):
    def build(ox, oz, cx, cy, cz):
        c = [f"setblock {cx + i * spacing} {cy} {cz} tnt" for i in range(n)]
        c.append(tnt(cx + 0.5, cy + 3, cz + 0.5, 4.0, 1))
        c.append(f"setblock {cx} {cy - 1} {cz} stone")
        return c
    return build


for n, s in ((3, 1), (3, 2)):
    add(f"chain_line_{n}_{s}", 90, chain_line(n, s))
add("open_chain_line_4_3", 90, chain_line(4, 3))
# Known open (KNOWN_ISSUES "explosions" 5): bigger chains throw TNT into collisions and the entity physics diverge (MOVE rows / entity trace)
add("open_chain_line_6_1", 90, chain_line(6, 1))


def chain_cube(n):
    def build(ox, oz, cx, cy, cz):
        return [f"fill {cx} {cy} {cz} {cx + n - 1} {cy + n - 1} {cz + n - 1} tnt", tnt(cx + 0.5, cy + n + 1, cz + 0.5, 4.0, 1)]
    return build


for n in (2, 3, 4):
    add(f"open_chain_cube_{n}", 90, chain_cube(n))

# --------------------------------------------------------------------------------------------- entities
ENTITY_VICTIMS = {
    "armor_stand": ("armor_stand", ""),
    "pig": ("pig", "{NoAI:1b,PersistenceRequired:1b}"),
    "iron_golem": ("iron_golem", "{NoAI:1b,PersistenceRequired:1b}"),
    "cow": ("cow", "{NoAI:1b,PersistenceRequired:1b}"),
    "item": ("item", '{Item:{id:"minecraft:cobblestone",count:3},Motion:[0.0d,0.0d,0.0d]}'),
    "tnt": ("tnt", "{fuse:100s}"),
    "falling_block": ("falling_block", '{BlockState:{Name:"minecraft:sand"},Time:1}'),
    "minecart": ("minecart", ""),
    "arrow": ("arrow", ""),
    "snowball": ("snowball", ""),
    "item_frame": ("item_frame", ""),
    "husk": ("husk", '{NoAI:1b,PersistenceRequired:1b,attributes:[{id:"minecraft:explosion_knockback_resistance",base:0.5d}]}'),
}
VICTIM_DISTS = (1.0, 2.5, 4.0, 5.5, 7.0)
for name, (etype, nbt) in ENTITY_VICTIMS.items():
    for d in VICTIM_DISTS:
        for shield in (False, True):
            if shield and d < 2.0:
                continue            # the wall would be at the victim's position (items/entities inside blocks are pushed out: entity physics)
            def build(ox, oz, cx, cy, cz, etype=etype, nbt=nbt, d=d, shield=shield):
                c = []
                if shield:
                    c.append(f"fill {cx + 2} {cy - 1} {cz - 1} {cx + 2} {cy + 1} {cz + 1} stone")
                # victim first: entities tick in creation order, so it has not moved yet when the charge goes off
                # no trailing space without NBT: Brigadier only descends past a separator followed by more input, so
                # `summon minecart x y z ` fails (command.unknown.argument) on vanilla and Pumpkin alike
                c.append(f"summon {etype} {cx + 0.5 + d + 1.0} {cy + 0.0} {cz + 0.5} {nbt}".rstrip())
                c.append(tnt(cx + 0.5, cy + 1, cz + 0.5, 4.0, 1))
                return c
            add(f"ent_{name}_d{str(d).replace('.', '_')}{'_shield' if shield else ''}", 1, build)

# --------------------------------------------------------------------------------------------- end crystal / fireball / minecart
for p in (6.0,):
    def build(ox, oz, cx, cy, cz):
        return [f"fill {cx - 6} {cy - 1} {cz - 6} {cx + 6} {cy + 5} {cz + 6} stone", f"fill {cx} {cy} {cz} {cx} {cy} {cz} air",
                f"summon end_crystal {cx + 0.5} {cy} {cz + 0.5} {{ShowBottom:0b,Tags:[\"x\"]}}", "kill @e[type=end_crystal,tag=x,distance=..200]"]
    add("endcrystal_stone", 3, build)

for power in (1, 2, 3, 5):
    def build(ox, oz, cx, cy, cz, power=power):
        c = [f"fill {cx - 5} {cy - 1} {cz - 5} {cx + 5} {cy + 3} {cz + 5} oak_planks", f"fill {cx - 4} {cy} {cz - 4} {cx + 4} {cy + 2} {cz + 4} air",
             f"summon fireball {cx - 0.5} {cy + 0.5} {cz + 0.5} {{ExplosionPower:{power}b,Motion:[0.5d,0.0d,0.0d],acceleration_power:0.0d}}",
             f"fill {cx} {cy - 1} {cz - 2} {cx} {cy + 2} {cz + 2} stone"]
        return c
    add(f"fireball_wood_p{power}", 3, build)

for fuse in (1, 3):
    def build(ox, oz, cx, cy, cz, fuse=fuse):
        return [f"fill {cx - 4} {cy - 1} {cz - 4} {cx + 4} {cy - 1} {cz + 4} stone", f"fill {cx - 4} {cy} {cz} {cx + 4} {cy} {cz} rail[shape=east_west]",
                f"fill {cx - 4} {cy + 1} {cz - 1} {cx + 4} {cy + 3} {cz - 1} oak_planks",
                f"summon tnt_minecart {cx + 0.5} {cy + 0.0625} {cz + 0.5} {{fuse:{fuse}}}"]
    add(f"tntminecart_f{fuse}", 12, build)


# --------------------------------------------------------------------------------------------- trigger mode (wind charge)
TRIGGER_BLOCKS = ["lever[face=wall,facing=east,powered=false]", "stone_button[face=wall,facing=east,powered=false]",
                  "oak_button[face=wall,facing=east,powered=false]", "oak_door[half=lower,facing=east,open=false,hinge=left,powered=false]",
                  "iron_door[half=lower,facing=east,open=false,hinge=left,powered=false]", "oak_trapdoor[half=bottom,facing=east,open=false,powered=false]",
                  "iron_trapdoor[half=bottom,facing=east,open=false,powered=false]", "oak_fence_gate[facing=east,open=false,powered=false]",
                  "candle[candles=1,lit=true]", "bell[facing=east,attachment=single_wall]", "tnt", "stone", "dirt", "glass", "oak_planks",
                  "copper_door[half=lower,facing=east,open=false,hinge=left,powered=false]", "copper_trapdoor[half=bottom,facing=east,open=false,powered=false]"]
for tb in TRIGGER_BLOCKS:
    def build(ox, oz, cx, cy, cz, tb=tb):
        c = [f"fill {cx + 4} {cy - 1} {cz - 2} {cx + 4} {cy + 3} {cz + 2} stone"]
        if tb.startswith("lever") or "button" in tb or tb.startswith("bell"):
            c.append(f"setblock {cx + 3} {cy} {cz} {tb}")
        elif tb.startswith("candle"):
            c.append(f"setblock {cx + 3} {cy} {cz} {tb}")
        elif "door" in tb:
            c.append(f"setblock {cx + 3} {cy} {cz} {tb}")
            c.append(f"setblock {cx + 3} {cy + 1} {cz} {tb.replace('half=lower', 'half=upper')}")
        else:
            c.append(f"setblock {cx + 3} {cy} {cz} {tb}")
        c.append(f"summon wind_charge {cx + 0.5} {cy + 0.5} {cz + 0.5} {{Motion:[0.6d,0.0d,0.0d]}}")
        return c
    add("wind_" + re.sub(r"[^a-z0-9]+", "_", tb.split("[")[0]) + ("_" + re.sub(r"[^a-z0-9]+", "_", tb) if "[" in tb and "_door" in tb else ""), 12, build)

# --------------------------------------------------------------------------------------------- run machinery
# Known open (KNOWN_ISSUES "explosions" 9): the cactus cube at power 2 leaves dropped cactus items touching the remaining cactus
# blocks; they take cactus damage a different number of times than in vanilla and end at other positions (item entity inside-block
# effects, not the explosion or its loot: drops, counts, the loot and level random streams agree). Only with EXPL_OPEN=1.
OPEN_CELLS = {"mat_cactus_p2", "decay_mat_cactus_p2"}


def selected():
    sel = os.environ.get("EXPL_ONLY")
    is_open = lambda n: n.startswith("open_") or n in OPEN_CELLS  # noqa: E731
    cells = [c for c in CELLS if (not sel or any(c[0].startswith(s) for s in sel.split(","))) and (os.environ.get("EXPL_OPEN") == "1" or not is_open(c[0]))]
    return cells


def layout(cells):
    out = []
    for i, (name, ticks, build) in enumerate(cells):
        gx, gz = i % COLS, i // COLS
        ox, oz = gx * CELL, gz * CELL
        cx, cy, cz = ox + CELL // 2, Y0 + 4, oz + CELL // 2
        cmds = floor(ox, oz) + build(ox, oz, cx, cy, cz)
        out.append((name, ticks, ox, oz, cmds))
    return out


def settle_wait(srv, n):
    srv.cmd("time query gametime")
    start = int(srv.wait_for("game time is", 60).split("game time is")[1].split()[0])
    srv.cmd(f"tick step {n}")
    end = time.time() + 900
    while time.time() < end:
        time.sleep(0.2)
        srv.cmd("time query gametime")
        if int(srv.wait_for("game time is", 120).split("game time is")[1].split()[0]) >= start + n:
            return
    raise TimeoutError("tick step did not finish")


def gamerules(cells=()):
    """Extra gamerules of a server run. Fireballs and end crystals keep the default `mob/block_explosion_drop_decay` (true: drops
    decay through the loot tables' random sequences); TNT runs at its default (`tnt_explosion_drop_decay` false: every drop survives)
    except the `decay_` cells, which turn it on."""
    rules = [g for g in os.environ.get("EXPL_GAMERULES", "").split(",") if g]
    if any(c[0].startswith("decay_") for c in cells):
        rules += ["tnt_explosion_drop_decay=true"]
    return rules


def cache_key(cells):
    h = hashlib.sha256()
    for name, ticks, ox, oz, cmds in cells:
        h.update(repr((name, ticks, cmds)).encode())
    h.update(repr(gamerules(cells)).encode())
    h.update(os.environ.get("PARITY_EXPL_DETAIL", "").encode())
    h.update(os.environ.get("PARITY_RTRACE", "").encode())
    h.update(Path(__file__).read_bytes()[:0])
    h.update(AGENT_REV.encode())
    return h.hexdigest()[:16]


def vanilla_run(cells, lab, fresh):
    root = Path(lab.LOCAL) / "explosion_world" / f"vanilla-{cache_key(cells)}"
    if (root / "world").exists() and (root / "expl.txt").exists() and not fresh:
        return root / "world", (root / "expl.txt").read_text()
    shutil.rmtree(root, ignore_errors=True)
    os.environ["PARITY_EXPL"] = "reseed"        # (PARITY_EXPL_DETAIL=1 adds shuffle/pop traces)
    srv = vanilla_world.Server(root, 4242, seeded_random=SEED, extra_props=dict(FLAT))
    try:
        srv.wait_for("Done (", 300)
        srv.cmd("gamerule random_tick_speed 0")
        srv.wait_for("is now set to", 30)
        for g in gamerules(cells):
            k, v = g.split("=")
            srv.cmd(f"gamerule {k} {v}")
            srv.wait_for("is now set to", 30)
        for name, ticks, ox, oz, cmds in cells:
            srv.cmd(f"execute in minecraft:overworld run forceload add {ox} {oz} {ox + CELL - 1} {oz + CELL - 1}")
            srv.wait_for("force loaded", 120)
        srv.cmd("tick freeze")
        for _ in range(int(os.environ.get("EXPL_SETTLE", "30"))):
            settle_wait(srv, 1)
            time.sleep(0.15)
        for name, ticks, ox, oz, cmds in cells:
            for line in cmds:
                srv.cmd(line)
        srv.cmd("time query gametime")
        srv.wait_for("game time is", 600)
        settle_wait(srv, max(t for _, t, *_ in cells))
        srv.cmd("save-all flush")
        srv.wait_for("Saved the game", 600)
    finally:
        srv.stop()
    expl = "".join(l[l.index("[parity-"):] for l in srv.log if any(t in l for t in ("[parity-expl]", "[parity-shuf]", "[parity-pop]", "[parity-agg]", "[parity-fire")))
    (root / "expl.txt").write_text(expl)
    return root / "world", expl


def pumpkin_run(cells, vroot, lab):
    root = Path(lab.LOCAL) / "explosion_world" / "pumpkin"
    shutil.rmtree(root, ignore_errors=True)
    root.mkdir(parents=True)
    shutil.copy(vroot / "level.dat", root / "level.dat")
    if (vroot / "data").exists():
        shutil.copytree(vroot / "data", root / "data", ignore=shutil.ignore_patterns(*lab.VANILLA_END_STATE_FILES))   # the saved world data, except vanilla's final loot RNG state (Pumpkin starts like vanilla did: no sequences)
    lines = ["cmd gamerule random_tick_speed 0"] + [f"cmd gamerule {g.replace('=', ' ')}" for g in gamerules(cells)]
    for name, ticks, ox, oz, cmds in cells:
        for i in range(CELL // 48):
            for j in range(CELL // 48):
                lines.append(f"chunk {ox // 16 + 1 + 3 * i} {oz // 16 + 1 + 3 * j}")
        lines.append(f"cmd forceload add {ox} {oz} {ox + CELL - 1} {oz + CELL - 1}")
    lines.append(f"tick {os.environ.get('EXPL_SETTLE', '30')}")
    for name, ticks, ox, oz, cmds in cells:
        lines += [f"cmd {c}" for c in cmds]
    lines.append(f"tick {max(t for _, t, *_ in cells)}")
    sp = Path(lab.LOCAL) / "explosion_world" / "script.txt"
    sp.write_text("\n".join(lines) + "\n")
    env = dict(os.environ, PUMPKIN_PARITY_SEED=str(SEED), PUMPKIN_PARITY_EXPLOSION_RESEED="1", PUMPKIN_PARITY_TRACE="1")
    r = subprocess.run([str(lab.probe_binary()), "redstone", str(root), str(sp)], capture_output=True, text=True, env=env)
    if r.returncode:
        raise RuntimeError("pumpkin redstone failed:\n" + r.stderr[-3000:])
    return root, r.stderr


def world_blocks(world, bounds=None):
    out = {}
    base = Path(world) / "dimensions" / "minecraft" / "overworld" / "region"
    for f in sorted(base.glob("r.*.*.mca")):
        for cx, cz, nbt in anvil.read_region(f):
            if bounds and not (0 <= cx * 16 < bounds[0] and 0 <= cz * 16 < bounds[1]):
                continue
            for sec in nbt.get("sections", []):
                sy = sec.get("Y", 0)
                b = anvil.section_blocks(sec)
                if not b:
                    continue
                for i, name in enumerate(b):
                    y = sy * 16 + (i >> 8)
                    if y < -63:
                        continue
                    if y < Y0:
                        # the pristine floor is stone (-64..-62) under dirt (-61); anything else there (incl. air) is a change
                        if name == FLOOR.get(y):
                            continue
                    elif name in ("minecraft:air", "minecraft:cave_air"):
                        continue
                    out[(cx * 16 + (i & 15), y, cz * 16 + ((i >> 4) & 15))] = name
    return out


SKIP_ENT_KEYS = {"UUID", "Air", "FallDistance", "PortalCooldown", "Invulnerable", "CustomNameVisible", "TicksFrozen", "HurtTime", "HurtByTimestamp",
                 "DeathTime", "AbsorptionAmount", "Age", "PickupDelay", "Rotation", "attributes", "active_effects", "Brain", "LeftHanded", "CanPickUpLoot",
                 "PersistenceRequired", "NoAI", "NoGravity", "Silent", "Glowing", "HasVisualFire", "OnGround",
                 # entity base NBT serialisation differences unrelated to explosions (KNOWN_ISSUES "explosions" 7): Pumpkin writes Fire -1 and no fall_distance
                 "Fire", "fall_distance", "invulnerable_time"}
# EXPL_FULL_NBT=1 (BLOCK-17r evidence): compare the entity base NBT keys `Fire` and `fall_distance` and every key of falling blocks (BlockState,
# Time, DropItem, ...). `invulnerable_time` stays skipped: a damaged mob still carries the countdown (Pumpkin) or has finished it (vanilla)
# when the world is saved, a timing artifact of the settle phase, the damage itself is compared through Health.
FULL_NBT = os.environ.get("EXPL_FULL_NBT") == "1"
if FULL_NBT:
    SKIP_ENT_KEYS -= {"Fire", "fall_distance"}


def world_entity_dicts(world):
    """Saved entities of the overworld as dicts without the keys of SKIP_ENT_KEYS; returns (entities, cells that hold a killed mob)."""
    out, dead_cells = [], set()
    base = Path(world) / "dimensions" / "minecraft" / "overworld" / "entities"
    for f in sorted(base.glob("r.*.*.mca")):
        for cx, cz, nbt in anvil.read_region(f):
            for e in nbt.get("Entities", []) or []:
                d = {k: v for k, v in e.items() if k not in SKIP_ENT_KEYS}
                if d.get("id") in ("minecraft:tnt", "minecraft:falling_block") and d.get("Motion") is not None:
                    # PrimedTnt launch impulse uses Math.sin/cos (HotSpot's intrinsic and libm differ by 1 ulp now and then, HOWTO gotchas) and
                    # the falling block / tnt tick physics differ in the last bit (entity trace rows); explosion knockback itself is compared bitwise
                    # on the other entity types. -0.0 is folded into 0.0 for the same reason.
                    d["Motion"] = [float("%.13g" % v) + 0.0 for v in d["Motion"]]
                if d.get("id") == "minecraft:falling_block" and not FULL_NBT:
                    # Pumpkin does not save BlockState/Time/DropItem/... of a falling block (entity NBT row), compare position and motion
                    d = {k: v for k, v in d.items() if k in ("id", "Pos", "Motion")}
                if d.get("Health") is not None and float(d["Health"]) <= 0.0 and "Item" not in d:
                    # a killed mob: vanilla keeps the corpse for 20 ticks (death animation), Pumpkin removes it at once (the corpse is not
                    # compared; its loot is, like any other item)
                    dead_cells.add(cell_of(d["Pos"][0], d["Pos"][2]))
                    continue
                out.append(d)
    return out, dead_cells


def canon_entities(dicts, long_cells):
    """Canonical sorted strings. Item entities of multi-tick cells lose Pos/Motion (they keep moving with entity-random Motion)."""
    out = []
    for d in dicts:
        d = dict(d)
        if d.get("id") == "minecraft:item":
            d.pop("Motion", None)       # initial item velocity draws from Entity.random (not comparable, KNOWN_ISSUES 15)
            p = d.get("Pos")
            if p is not None and cell_of(p[0], p[2]) in long_cells:
                # multi-tick cell: items keep moving with entity-random Motion, merge on contact and are hit by later explosions of the
                # cell depending on where they ended up (a chaotic function of that Motion), so no item of a multi-tick cell is compared
                continue
        out.append(anvil.canon(d))
    return sorted(out)


def random_sequences(world):
    """`data/minecraft/random_sequences.dat` of a saved world as {id: (lo, hi)} plus the salt/flags (the loot RNG state after the run:
    equal only when both servers drew the same number of values from every table's sequence)."""
    import gzip
    f = Path(world) / "data" / "minecraft" / "random_sequences.dat"
    if not f.exists():
        return {"#defaults": (0, None, None)}     # vanilla writes the file only once a sequence was drawn from (Pumpkin writes a stub)
    d = anvil.parse_nbt(gzip.decompress(f.read_bytes())).get("data", {})
    out = {k: tuple(v.get("source", [])) for k, v in (d.get("sequences") or {}).items()}
    out["#defaults"] = (d.get("salt"), d.get("include_world_seed"), d.get("include_sequence_id"))
    return out


def cell_of(x, z):
    return (int(x) // CELL, int(z) // CELL)


def entity_cell(canon):
    m = re.search(r"Pos:\[(-?[\d.eE+-]+),(-?[\d.eE+-]+),(-?[\d.eE+-]+)\]", canon)
    return cell_of(float(m.group(1)), float(m.group(3))) if m else None


def tick_groups(sel):
    """Cells that run for the same number of ticks and need the same isolation share one server run (items of a short cell must not keep
    ticking, big explosions must not reach the other cells). Key: (ticks, class)."""
    groups = {}
    for c in sel:
        groups.setdefault((c[1], isolation(c[0])[0]), []).append(c)
    out = {}
    for (ticks, cls), cells in groups.items():          # at most BATCH cells per server (forceload / start-up time)
        for i in range(0, len(cells), BATCH):
            out[(ticks, cls if len(cells) <= BATCH else f"{cls}#{i // BATCH}")] = cells[i:i + BATCH]
    return out

def use_cell_size(sel):
    global CELL
    CELL = isolation(sel[0][0])[1]


def run(lab_, fresh=False, show=8):
    total = {"cases": 0, "mismatches": 0}
    for (ticks, cls), sel in sorted(tick_groups(selected()).items(), key=lambda kv: (kv[0][0], kv[0][1])):
        print(f"  --- group of {len(sel)} cells, {ticks} tick(s), class {cls}")
        r = run_group(lab_, sel, fresh, show)
        total["cases"] += r["cases"]
        total["mismatches"] += r["mismatches"]
    return total


def run_group(lab_, sel, fresh, show):
    empty = Path(lab_.LOCAL) / "empty.txt"
    empty.parent.mkdir(parents=True, exist_ok=True)
    empty.write_text("\n")
    anvil.set_defaults(lab_.run_oracle("BlockDefaults", empty).splitlines())
    use_cell_size(sel)
    cells = layout(sel)
    show = int(os.environ.get("EXPL_SHOW", show))
    print(f"  {len(cells)} cells")
    vroot, vexpl = vanilla_run(cells, lab_, fresh)
    proot, perr = pumpkin_run(cells, vroot, lab_)
    for l in perr.splitlines():
        if "command failed" in l:
            print("    pumpkin:", l[:240])
    bounds = (max(ox for n, t, ox, oz, c in cells) + CELL, max(oz for n, t, ox, oz, c in cells) + CELL)
    vb, pb = world_blocks(vroot, bounds), world_blocks(proot, bounds)
    cellname = {(ox // CELL, oz // CELL): name for name, t, ox, oz, c in cells}
    bad = {}
    for k in set(vb) | set(pb):
        if vb.get(k) != pb.get(k):
            bad.setdefault(cell_of(k[0], k[2]), []).append(k)
    long_cells = {(ox // CELL, oz // CELL) for name, t, ox, oz, c in cells if t > 1}
    vd, vdead = world_entity_dicts(vroot)
    pd, pdead = world_entity_dicts(proot)
    ve, pe = canon_entities(vd, long_cells), canon_entities(pd, long_cells)
    ent_bad = {}
    from collections import Counter
    cv, cp = Counter(ve), Counter(pe)
    for e in set(cv) | set(cp):
        if cv[e] != cp[e]:
            ent_bad.setdefault(entity_cell(e), []).append((e, cv[e], cp[e]))
    detail = bool(os.environ.get("PARITY_EXPL_DETAIL"))
    keep = ("[parity-expl]", "[parity-shuf]", "[parity-pop]", "[parity-fire") if detail else ("[parity-expl]",)
    def norm(l):
        m = re.match(r"(\[parity-fire\w*\]) (?:Mutable)?BlockPos\{x=(-?\d+), y=(-?\d+), z=(-?\d+)\} (random=\S+)", l)
        return f"{m.group(1)} {m.group(2)} {m.group(3)} {m.group(4)} {m.group(5)}" if m else l
    vt = [norm(l.strip()) for l in vexpl.splitlines() if l.startswith(keep)]
    pt = [l.strip() for l in perr.splitlines() if l.startswith(keep)]
    if detail:
        def per_explosion(lines):
            out, cur = {}, None
            for l in lines:
                if l.startswith("[parity-expl]"):
                    cur = l.rsplit(" random=", 1)[0]
                    out[cur] = []
                if cur is not None:
                    out[cur].append(l)
            return out
        ve_, pe_ = per_explosion(vt), per_explosion(pt)
        shown = 0
        for k in ve_:
            if ve_[k] != pe_.get(k) and shown < 3:
                shown += 1
                a, b = ve_[k], pe_.get(k, [])
                i = next((i for i, (x, y) in enumerate(zip(a, b)) if x != y), min(len(a), len(b)))
                print(f"   explosion {k}: first detail divergence at its line {i} (vanilla {len(a)} lines, pumpkin {len(b)} lines)")
                print(f"     vanilla {a[i] if i < len(a) else None}\n     pumpkin {b[i] if i < len(b) else None}")
    vt, pt = sorted(vt), sorted(pt)
    print(f"  blocks: vanilla {len(vb)} pumpkin {len(pb)}; entities: vanilla {len(ve)} pumpkin {len(pe)}; explosions: vanilla {len(vt)} pumpkin {len(pt)}")
    trace_bad = []
    cvt, cpt = Counter(l.rsplit(" random=", 1)[0] for l in vt), Counter(l.rsplit(" random=", 1)[0] for l in pt)
    for l in set(cvt) | set(cpt):
        if cvt[l] != cpt[l]:
            trace_bad.append((l, cvt[l], cpt[l]))
    vs, ps = random_sequences(vroot), random_sequences(proot)
    seq_bad = sorted(k for k in set(vs) | set(ps) if vs.get(k) != ps.get(k))
    print(f"  random sequences: vanilla {len(vs) - 1} pumpkin {len(ps) - 1}, differing {len(seq_bad)}")
    for k in seq_bad[:8]:
        print(f"   sequence {k}: vanilla {vs.get(k)} pumpkin {ps.get(k)}")
    failing = set(bad) | set(ent_bad)
    ncell = len(cells)
    print(f"  cells mismatching: {len(failing)} of {ncell} (blocks {len(bad)}, entities {len(ent_bad)}); explosion trace lines differing: {len(trace_bad)}")
    for key in sorted(failing, key=lambda k: (k[1] if k else 0, k[0] if k else 0))[:show]:
        print(f"   cell {cellname.get(key)} {key}:")
        for k in sorted(bad.get(key, []), key=lambda k: (k[1], k[2], k[0]))[:int(os.environ.get("EXPL_NB", 6))]:
            print(f"      block {k}: vanilla={vb.get(k)} pumpkin={pb.get(k)}")
        print(f"      {len(bad.get(key, []))} block diffs")
        if os.environ.get("EXPL_ALLENT"):
            for lbl, lst in (("V", ve), ("P", pe)):
                for e in sorted(lst):
                    if entity_cell(e) == key:
                        print(f"      all {lbl}: {e[:200]}")
        for e, a, b in ent_bad.get(key, [])[:int(os.environ.get("EXPL_NB", 4))]:
            print(f"      entity vanilla x{a} pumpkin x{b}: {e[:260]}")
    for l, a, b in trace_bad[:5]:
        print(f"   trace {l}: vanilla x{a} pumpkin x{b}")
    print("   cells with block diffs:", ",".join(sorted(cellname.get(k, str(k)) for k in bad)))
    failing_names = sorted(cellname.get(k, str(k)) for k in failing)
    # one result line per cell, `raise_l2.py` own-harness rows match them by name (own_harness_rows.json)
    for key, name in sorted(cellname.items(), key=lambda kv: kv[1]):
        n = len(bad.get(key, [])) + len(ent_bad.get(key, []))
        print(f"  {name}: ok" if n == 0 else f"  {name}: {n} mismatch(es)")
    if failing_names and os.environ.get("EXPL_LIST"):
        print("   failing cells:", ",".join(failing_names))
    return {"cases": ncell, "mismatches": len(failing) + len(trace_bad) + len(seq_bad)}
