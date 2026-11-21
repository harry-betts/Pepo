"""Live block interaction smoke scenarios (pass A, L1): headline outcome of a player or world action on a block, compared
on vanilla and Pumpkin with `mode="changed"`/`"final"` (no exact trace). Levers/buttons/doors by player use, block
break drops, falling anvil damage, dragon egg click, composter empty, jukebox insert, spawner spawn, piston carrying an
entity, wheat harvest, azalea bone meal. Same machinery as live_move (`tools/parity/live_lib.py`).
Rows: BLKS-02i, BLOCK-02, BLOCK-03, BLOCK-08k/08n, BLOCK-08l, BLOCK-11k, BLOCK-12s, BLOCK-12u, BLOCK-12w, BLOCK-14d/14f,
BLOCK-15."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402

NAME = "live_blocks"
AREA = "block use, break drops, falling blocks, jukebox/composter/spawner/piston smoke outcomes (live, bot)"

RULES = dict(difficulty="normal", time=6000)
NOAI = "PersistenceRequired:1b,NoAI:1b,Silent:1b,Rotation:[0f,0f]"


def give(S, bot, slot, item, tick=1):
    S.cmd(f"item replace entity {{bot:{bot.label[:-len(str(S.idx))]}}} {slot} with {item}", tick=tick)


def use_on(S, bot, tick, x, y, z, face=1):
    X, Y, Z = S.abs(x, y, z)
    S.at(tick, lambda T: T.bot(bot).use_item_on(X, Y, Z, face))


def lever_button_door(S):
    """BLKS-02i/BLOCK-02: the bot right-clicks a floor lever, a stone button and an oak door; lever flips, button
    presses (and releases after 20 ticks), door opens."""
    S.rules(**RULES)
    S.extent = (-32, -32, 32, 32)
    S.fill(-3, -1, 1, 3, -1, 5, "stone")
    bot = S.bot("Lv", 0.5, 0, 0.5, yaw=0)
    S.block(-2, 0, 3, "lever[face=floor,facing=north]")
    S.cmd("setblock %d %d %d stone_button[face=floor,facing=north]" % S.abs(0, 0, 3), tick=1)
    S.block(2, 0, 3, "oak_door[half=lower,facing=south,hinge=left,open=false]")
    S.block(2, 1, 3, "oak_door[half=upper,facing=south,hinge=left,open=false]")
    use_on(S, bot, 3, -2, 0, 3)
    use_on(S, bot, 4, 0, 0, 3)
    use_on(S, bot, 5, 2, 0, 3)
    for p in ((-2, 0, 3), (0, 0, 3), (2, 0, 3), (2, 1, 3)):
        S.watch(bot, None, S.blk(*p), mode="final")
    S.watch(bot, None, S.blk(0, 0, 3), mode="seq")


def break_drops(S):
    """BLOCK-03: `setblock ... destroy` of logs and dirt drops their item; a survival bot breaks a wheat crop
    (age 7) by hand (instant) and the plant and an item entity result."""
    S.rules(**RULES)
    S.extent = (-32, -32, 32, 32)
    S.fill(-4, -1, 1, 4, -1, 5, "dirt")
    bot = S.bot("Br", 0.5, 0, 0.5, yaw=0)
    S.block(-3, 0, 3, "oak_log")
    S.block(3, -1, 3, "farmland[moisture=7]")
    S.block(3, 0, 3, "wheat[age=7]")
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~-3 ~ ~3 air destroy", tick=2)
    X, Y, Z = S.abs(3, 0, 3)
    S.at(4, lambda T: T.bot(bot).dig(X, Y, Z, 1, 0))
    S.at(5, lambda T: T.bot(bot).dig(X, Y, Z, 1, 2))
    S.watch(bot, None, S.blk(-3, 0, 3), mode="final")
    S.watch(bot, None, S.blk(3, 0, 3), mode="final")
    why = ("D58: vanilla oracle: the setup-time wheat pops once (async light engine) and its two items (pre-tick eids) shift "
           "the `item#n` numbering by two; Pumpkin has no pre-tick items")
    S.watch(bot, "item#1", "present", mode="final", known=why)
    S.watch(bot, "item#2", "present", mode="final", known=why)


def anvil_fall(S):
    """BLOCK-08k/08n, BLOCK-08m: a falling anvil (HurtEntities) lands on a NoAI zombie: the zombie is hurt, the anvil entity is
    removed. The landing block (anvil or damaged_anvil, random) is not compared."""
    S.rules(**RULES)
    S.extent = (-32, -32, 32, 32)
    S.fill(-4, -1, 1, 4, -1, 5, "stone")
    bot = S.bot("Av", 0.5, 0, -3.5, yaw=0)
    z = S.summon("zombie", 0.5, 0, 3.5, NOAI)
    a = S.summon("falling_block", 0.5, 8, 3.5,
                 'BlockState:{Name:"minecraft:anvil",Properties:{facing:"north"}},HurtEntities:1b,'
                 'FallHurtMax:40,FallHurtAmount:2.0f,Time:1')
    S.record(z, "Health", mode="changed")
    S.watch(bot, a, "present", mode="final")


def dragon_egg(S):
    """BLOCK-08l: left-clicking a dragon egg teleports it away; its original cell is no longer an egg. The target
    cell is a random draw and not compared."""
    S.rules(**RULES)
    S.extent = (-32, -32, 32, 32)
    S.fill(-3, -1, 1, 3, -1, 5, "stone")
    bot = S.bot("De", 0.5, 0, 0.5, yaw=0)
    S.block(0, 0, 3, "dragon_egg")
    X, Y, Z = S.abs(0, 0, 3)
    S.at(3, lambda T: T.bot(bot).dig(X, Y, Z, 1, 0))
    S.at(4, lambda T: T.bot(bot).dig(X, Y, Z, 1, 2))
    S.watch(bot, None, S.blk(0, 0, 3), mode="final")


def composter_jukebox(S):
    """BLOCK-12u/BLOCK-14d/14f: a full composter (level 8) emptied by a right click yields bone meal and level 0;
    a music disc is inserted into a jukebox (has_record) and ejected by a second click."""
    S.rules(**RULES)
    S.extent = (-32, -32, 32, 32)
    S.fill(-3, -1, 1, 3, -1, 5, "stone")
    bot = S.bot("Cj", 0.5, 0, 0.5, yaw=0)
    S.block(-2, 0, 3, "composter[level=8]")
    S.cmd("setblock %d %d %d jukebox" % S.abs(2, 0, 3), tick=1)
    give(S, bot, "hotbar.0", "music_disc_cat")
    use_on(S, bot, 3, -2, 0, 3)
    use_on(S, bot, 5, 2, 0, 3)
    use_on(S, bot, 12, 2, 0, 3)
    S.watch(bot, None, S.blk(-2, 0, 3), mode="final")
    S.watch(bot, None, S.blk(2, 0, 3), mode="seq")
    S.watch(bot, "item#1", "present", mode="final")


def spawner_piston(S):
    """BLOCK-15/BLOCK-11k: a mob spawner with a pig spawn entity spawns a pig within its delay; a piston pushes a
    slime block carrying a NoAI pig (the pig moves with it)."""
    S.rules(**RULES)
    S.extent = (-32, -32, 32, 32)
    S.fill(-8, -1, -3, 8, -1, 12, "stone")
    bot = S.bot("Sp", 0.5, 0, 0.5, yaw=0)
    S.block(-4, 0, 3, 'spawner{SpawnData:{entity:{id:"minecraft:pig"}},SpawnCount:1,SpawnRange:2,Delay:2,'
                      'MinSpawnDelay:20,MaxSpawnDelay:20,RequiredPlayerRange:16,MaxNearbyEntities:6}')
    S.block(2, 0, 6, "piston[facing=east,extended=false]")
    S.block(3, 0, 6, "slime_block")
    pig = S.summon("pig", 3.5, 1, 6.5, NOAI)
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~2 ~-1 ~6 redstone_block", tick=4)
    S.watch(bot, "pig#1", "present", mode="final")
    S.record(pig, "Pos", mode="final", tol=0.3)
    S.watch(bot, None, S.blk(4, 0, 6), mode="final")


def azalea_bonemeal(S):
    """BLOCK-12s, BLOCK-12t: bone meal on an azalea (45% chance each): after 20 clicks the azalea has become a tree (the cell
    below the leaves changes). Random layout, so only the changed headline is compared."""
    S.rules(**RULES)
    S.extent = (-32, -32, 32, 32)
    S.fill(-3, -1, 1, 3, -1, 5, "grass_block")
    bot = S.bot("Az", 0.5, 0, 0.5, yaw=0)
    S.block(0, 0, 3, "azalea")
    give(S, bot, "hotbar.0", "bone_meal 64")
    for t in range(3, 23):
        use_on(S, bot, t, 0, 0, 3)
    S.watch(bot, None, S.blk(0, 0, 3), mode="changed")


SCENARIOS = [
    ("lever_button_door", lever_button_door, 40),
    ("break_drops", break_drops, 20),
    ("anvil_fall", anvil_fall, 40),
    ("dragon_egg", dragon_egg, 20),
    ("composter_jukebox", composter_jukebox, 30),
    ("spawner_piston", spawner_piston, 60),
    ("azalea_bonemeal", azalea_bonemeal, 40),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
