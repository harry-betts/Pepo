"""Live block scenarios for the L1 -> L2 BLOCK sub-rows (vanilla vs Pumpkin, bot): `/setblock` and `/fill` hooks (BLOCK-04k),
unsupported pointed dripstone (BLOCK-04l), sponge absorption (BLOCK-06i), falling block onto tripwire (BLOCK-08b), falling
block entity NBT keys (BLOCK-08j), moved daylight detector (BLOCK-11h), moved trial spawner (BLOCK-11i). Same DSL as
live_blocks2 (`tools/parity/live_lib.py`; `LIVE_ONLY=<name,...>`, `LIVE_TICKS=n`). Written without a first run: the headline
outcome (block states via `S.blk`, mode `final`) is compared, the falling block scenario records the save keys per tick.
Row left out on purpose (random ticks, statistical): BLOCK-12x (turtle egg hatching)."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402

NAME = "live_l2_blocks_b"
AREA = "setblock hooks, dripstone, sponge, tripwire, falling block keys, moved detector/spawner (live, bot)"

RULES = dict(difficulty="normal", time=6000)
P = "execute positioned {x0} {y0} {z0} run "


def floor(S, x0=-8, z0=-8, x1=8, z1=8):
    S.extent = (-32, -32, 32, 32)
    S.fill(x0, -1, z0, x1, -1, z1, "stone")


def at(S, tick, cmd):
    S.cmd(P + cmd, tick=tick)


def block04k_setblock_hooks(S):
    """BLOCK-04k. `/setblock` of a lone upper door half, tall grass upper half and bed head, and a `/fill` of a fence line
    beside stone: the cells (and the cells where a lone half would have its partner) are compared as final block states."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Sb", 0.5, 0, -6.5)
    S.block(-3, 0, 6, "stone")
    at(S, 2, "setblock ~0 ~0 ~3 oak_door[half=upper]")
    at(S, 2, "setblock ~2 ~0 ~3 tall_grass[half=upper]")
    at(S, 2, "setblock ~4 ~0 ~3 red_bed[part=head,facing=north]")
    at(S, 2, "setblock ~-2 ~0 ~3 oak_door[half=lower]")
    at(S, 3, "fill ~-4 ~0 ~6 ~-1 ~0 ~6 oak_fence")
    for p in ((0, 0, 3), (0, -1, 3), (0, 1, 3), (2, 0, 3), (2, -1, 3), (4, 0, 3), (4, 0, 4), (4, 0, 2),
              (-2, 0, 3), (-2, 1, 3), (-4, 0, 6), (-3, 0, 6), (-2, 0, 6), (-1, 0, 6)):
        S.watch(bot, None, S.blk(*p), mode="final")


def block04l_unsupported_dripstone(S):
    """BLOCK-04l. `/setblock` of a floating pointed dripstone (tip down, nothing above it) and of a floating stalagmite
    (tip up, nothing below it, set at height 3): vanilla schedules the break through `updateShape`; the cells are compared
    as final block states after 40 ticks, plus the sequence of the first cell."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Sd", 0.5, 0, -6.5)
    at(S, 2, "setblock ~0 ~3 ~3 pointed_dripstone[thickness=tip,vertical_direction=down,waterlogged=false]")
    at(S, 2, "setblock ~3 ~3 ~3 pointed_dripstone[thickness=tip,vertical_direction=up,waterlogged=false]")
    for p in ((0, 3, 3), (3, 3, 3)):
        S.watch(bot, None, S.blk(*p), mode="final")
    S.watch(bot, None, S.blk(0, 3, 3), mode="seq")


def block06i_sponge(S):
    """BLOCK-06i. A 7x7 water pool (one deep) and a sponge placed at its middle at tick 2: the sponge absorbs the water
    around it (absorb set) and turns wet; the water cells and the sponge are compared as final block states after 40
    ticks (refill by neighbouring water included)."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Sp", 0.5, 0, -6.5)
    S.fill(-3, 0, 1, 3, 0, 7, "water[level=0]")
    at(S, 2, "setblock ~0 ~0 ~4 sponge")
    for p in ((0, 0, 4), (1, 0, 4), (-1, 0, 4), (0, 0, 5), (0, 0, 3), (2, 0, 4), (3, 0, 4), (-3, 0, 4), (0, 0, 1),
              (0, 0, 7), (2, 0, 6), (-2, 0, 2)):
        S.watch(bot, None, S.blk(*p), mode="final")


def block08b_falling_onto_tripwire(S):
    """BLOCK-08b. A sand falling block (no item drop) summoned four blocks above a tripwire, another above a string, and gravel above an attached tripwire:
    the falling block lands on / breaks them (`FallingBlockEntity` replaceable check, tripwire `entityInside`); the cells
    are compared as final block states, with the landing sound events."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Sw", 0.5, 0, -6.5)
    S.block(-3, 0, 3, "tripwire")
    S.block(0, 0, 3, "string")
    S.block(3, 0, 3, "tripwire[attached=true]")
    at(S, 2, "summon falling_block ~-3 ~4 ~3 {BlockState:\"minecraft:sand\",DropItem:0b,Time:1}")
    at(S, 2, "summon falling_block ~0 ~4 ~3 {BlockState:\"minecraft:sand\",DropItem:0b,Time:1}")
    at(S, 2, "summon falling_block ~3 ~4 ~3 {BlockState:\"minecraft:gravel\",DropItem:0b,Time:1}")
    for p in ((-3, 0, 3), (-3, 1, 3), (0, 0, 3), (0, 1, 3), (3, 0, 3), (3, 1, 3)):
        S.watch(bot, None, S.blk(*p), mode="final")
    S.watch(bot, None, "present", events=("sound",), event_ignore=("seed",))


def block08j_falling_block_keys(S):
    """BLOCK-08j. A NoGravity falling block entity summoned with `BlockState`, `Time`, `DropItem`, `HurtEntities`,
    `FallHurtMax`, `FallHurtAmount`: the save keys of the entity are compared every tick (the key set is part of the
    `data get entity` subtree)."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Sk", 0.5, 0, -6.5)
    e = S.summon("falling_block", 0.5, 3, 4.5,
                 "BlockState:\"minecraft:gravel\",Time:5,DropItem:0b,HurtEntities:1b,"
                 "FallHurtMax:20,FallHurtAmount:1.5f,NoGravity:1b")
    for f in ("BlockState", "Time", "DropItem", "HurtEntities", "FallHurtMax", "FallHurtAmount", "NoGravity"):
        S.record(e, f)
    S.record(e, "Pos", tol=1e-6)


def block11h_moved_daylight_detector(S):
    """BLOCK-11h. A piston pushes a daylight detector (noon, power 15 on its own tick) one block; the moved block at its
    destination and the cell it left are compared as final block states and as a sequence."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Sm", 0.5, 0, -6.5)
    S.block(0, 0, 3, "piston[facing=east,extended=false]")
    S.block(1, 0, 3, "daylight_detector[power=0,inverted=false]")
    at(S, 4, "setblock ~0 ~0 ~2 redstone_block")
    for p in ((0, 0, 3), (1, 0, 3), (2, 0, 3)):
        S.watch(bot, None, S.blk(*p), mode="final")
    S.watch(bot, None, S.blk(2, 0, 3), mode="seq")


def block11i_moved_trial_spawner(S):
    """BLOCK-11i. A piston pushes a trial spawner one block while the only player is more than 14 blocks away (no player
    in the activation range): the moved spawner's block state (`trial_spawner_state`, `ominous`) is compared as the final
    block state of both cells and as a sequence."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("St", 0.5, 0, -8.5)
    S.block(0, 0, 5, "piston[facing=south,extended=false]")
    S.block(0, 0, 6, "trial_spawner[trial_spawner_state=inactive,ominous=false]")
    at(S, 4, "setblock ~-1 ~0 ~5 redstone_block")
    for p in ((0, 0, 5), (0, 0, 6), (0, 0, 7)):
        S.watch(bot, None, S.blk(*p), mode="final")
    S.watch(bot, None, S.blk(0, 0, 7), mode="seq")


def block12r_propagule_bonemeal(S):
    """BLOCK-12r. Bone meal on mangrove propagules (success chance 45% per click, as saplings): a hanging propagule under
    mangrove leaves reaches `age=4` after 25 clicks (the final state is deterministic, the number of successful clicks is
    random), and a standing propagule on mud grows into a mangrove tree (its own cell changes: `changed` headline, the tree
    layout is random)."""
    S.rules(**RULES)
    S.extent = (-32, -32, 32, 32)
    S.fill(-6, -1, 1, 6, -1, 6, "mud")
    bot = S.bot("Mp", 0.5, 0, 0.5, yaw=0)
    S.block(3, 3, 3, "mangrove_leaves[persistent=true]")
    S.block(3, 2, 3, "mangrove_propagule[hanging=true,age=0,stage=0,waterlogged=false]")
    S.block(-3, 0, 3, "mangrove_propagule[hanging=false,age=0,stage=0,waterlogged=false]")
    S.cmd("item replace entity {bot:Mp} hotbar.0 with bone_meal 64", tick=1)
    n = 0
    for _ in range(25):
        for x, y in ((3, 2), (-3, 0)):
            X, Y, Z = S.abs(x, y, 3)
            S.at(3 + n, lambda T, X=X, Y=Y, Z=Z: T.bot(bot).use_item_on(X, Y, Z, 1))
            n += 1
    S.watch(bot, None, S.blk(3, 2, 3), mode="final")
    S.watch(bot, None, S.blk(-3, 0, 3), mode="changed")


SCENARIOS = [
    ("block04k_setblock_hooks", block04k_setblock_hooks, 20),
    ("block04l_unsupported_dripstone", block04l_unsupported_dripstone, 50),
    ("block06i_sponge", block06i_sponge, 50),
    ("block08b_falling_onto_tripwire", block08b_falling_onto_tripwire, 40),
    ("block08j_falling_block_keys", block08j_falling_block_keys, 12),
    ("block11h_moved_daylight_detector", block11h_moved_daylight_detector, 30),
    ("block11i_moved_trial_spawner", block11i_moved_trial_spawner, 30),
    ("block12r_propagule_bonemeal", block12r_propagule_bonemeal, 70),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
