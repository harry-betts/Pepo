"""Live L3 item scenarios 2 (vanilla 26.3 server vs Pumpkin, bot): ITMS-04 entity and special placement items (armor stand, boat,
minecart on rail, end crystal on obsidian, scaffolding, lily pad on water, seeds on farmland, painting, item frame, spawn egg on ground and
on a spawner). The result is read by commands at tick 20 (counts of the entities by type near the bot and placed block states)."""
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[0]))
sys.path.insert(0, str(HERE))
import live_lib as L  # noqa: E402
import live_blocks2 as B  # noqa: E402
from live_l2_mobs_a import dash  # noqa: E402

NAME = "live_l3_itms2"
AREA = "L3 item placement (entities, special blocks) and spawn eggs (live, bot)"
RULES = dict(difficulty="peaceful", time=6000)
floor = B.floor


def itms04_entity_items(S):
    """ITMS-04: armor stand, oak boat, minecart (on a rail), end crystal (on obsidian), painting and item frame (on a wall), scaffolding,
    lily pad (on water), wheat/melon/pumpkin seeds on farmland, zombie spawn egg on the ground and on a spawner: block states of the
    placed blocks (final), the inventory (counts left) and probes of the entity counts / facing."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Pe", 0.5, 0, 0.5, yaw=0, gamemode="survival")
    items = ("armor_stand", "oak_boat", "minecart", "end_crystal", "scaffolding", "lily_pad", "wheat_seeds", "melon_seeds", "pumpkin_seeds")
    for i, it in enumerate(items):
        B.give(S, bot, f"hotbar.{i}", it)
    S.block(-4, -1, 3, "stone")
    S.block(-3, -1, 3, "stone")
    S.block(-2, 0, 3, "rail")
    S.block(0, -1, 3, "obsidian")
    S.block(3, -1, 3, "water")
    S.block(4, -1, 3, "farmland")
    S.block(5, -1, 3, "farmland")
    S.block(6, -1, 3, "farmland")
    S.fill(-6, 0, 6, 6, 3, 6, "stone")      # wall for painting / frame (face north at z=6)
    S.block(-2, 0, 4, "spawner")
    S.block(-3, 0, 4, "spawner")
    seq = [(3, 0, -4, -1, 3, 1), (5, 1, -3, -1, 3, 1), (7, 2, -2, 0, 3, 1), (9, 3, 0, -1, 3, 1), (11, 4, 2, -1, 3, 1),
           (13, 5, 3, -1, 3, 1), (15, 6, 4, -1, 3, 1), (17, 7, 5, -1, 3, 1), (19, 8, 6, -1, 3, 1)]
    for t, n, x, y, z, face in seq:
        B.hotbar(S, bot, t, n)
        B.use_on(S, bot, t + 1, x, y, z, face)
    # inventory items need to be in the hotbar: move with commands
    S.cmd("item replace entity {bot:Pe} hotbar.0 with painting", tick=22)
    S.cmd("item replace entity {bot:Pe} hotbar.1 with item_frame", tick=22)
    S.cmd("item replace entity {bot:Pe} hotbar.2 with pig_spawn_egg 3", tick=22)
    S.cmd("item replace entity {bot:Pe} hotbar.3 with zombie_spawn_egg 2", tick=22)
    B.hotbar(S, bot, 23, 0)
    B.use_on(S, bot, 24, -3, 1, 6, 2)
    B.hotbar(S, bot, 25, 1)
    B.use_on(S, bot, 26, 0, 1, 6, 2)
    B.hotbar(S, bot, 27, 2)
    B.use_on(S, bot, 28, 1, -1, 3, 1)
    B.use_on(S, bot, 29, -2, 0, 4, 1)
    B.hotbar(S, bot, 30, 3)
    B.use_on(S, bot, 31, 1, -1, 3, 1)       # hostile egg on the ground in peaceful
    B.use_on(S, bot, 32, -3, 0, 4, 1)       # hostile egg on a spawner
    for p in ((-4, 0, 3), (-3, 0, 3), (-2, 0, 3), (0, 0, 3), (2, 0, 3), (3, 0, 3), (4, 0, 3), (5, 0, 3), (6, 0, 3), (-2, 0, 4), (-3, 0, 4)):
        S.watch(bot, None, S.blk(*p), mode="final")
    S.record(bot, "Inventory")
    ox, oy, oz = S.abs(0, 0, 3)
    probes = (("stand", "armor_stand", "Rotation[0] 1"), ("boat", "oak_boat", "Rotation[0] 1"), ("cart", "minecart", "Rotation[0] 1"),
              ("crystal", "end_crystal", "ShowBottom 1"), ("paint", "painting", "facing 1"), ("frame", "item_frame", "Facing 1"),
              ("pig", "pig", "Health 1"))
    for i, (tag, typ, path) in enumerate(probes):
        z1 = S.summon("zombie", -14.5 + i, 0, -6.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Invulnerable:1b", label=f"pe_{tag}_{S.idx}")
        z2 = S.summon("zombie", -14.5 + i, 0, -8.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Invulnerable:1b", label=f"pc_{tag}_{S.idx}")
        sel = f"@e[type={typ},x={ox},y={oy},z={oz},distance=..14,limit=1,sort=nearest]"
        S.cmd(f"execute store result entity {dash(z1)} AbsorptionAmount float 1 run data get entity {sel} {path}", tick=40)
        S.cmd(f"execute store result entity {dash(z2)} AbsorptionAmount float 1 if entity @e[type={typ},x={ox},y={oy},z={oz},distance=..14]", tick=40)
        S.record(z1, "AbsorptionAmount", window=(40, 41), tol=1)
        S.record(z2, "AbsorptionAmount", window=(40, 41), tol=1)
    for k, (sp, ent) in enumerate(((( -2, 0, 4), "pig"), ((-3, 0, 4), "zombie"))):
        sx, sy, sz = S.abs(*sp)
        zs = S.summon("zombie", -20.5 + k, 0, -6.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Invulnerable:1b", label=f"pe_spawner{k}_{S.idx}")
        S.cmd(f"execute store success entity {dash(zs)} AbsorptionAmount float 1 if data block {sx} {sy} {sz} SpawnData.entity{{id:\"minecraft:{ent}\"}}", tick=40)
        S.record(zs, "AbsorptionAmount", window=(40, 41), tol=1)


SCENARIOS = [
    ("itms04_entity_items", itms04_entity_items, 50),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
