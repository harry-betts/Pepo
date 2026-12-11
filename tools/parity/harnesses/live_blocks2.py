"""Live block/item/menu smoke scenarios, pass C (L1 for the remaining BLOCK-/BLKS-/ITEM-/ITMS-/MENU- leaves): fluids,
shape/neighbor updates, redstone components, pistons, doors, crops, falling blocks, scaffolding, bed, cauldron, hopper,
dropper/dispenser, note block, sign editor, lectern, campfire, and the blast/smoker/stonecutter/loom/grindstone/smithing/
brewing menus. Same machinery as live_blocks/live_items (`tools/parity/live_lib.py`): the headline outcome (block states
via `S.blk` with mode `final`/`seq`, menu slots, `container_set_content`) is compared on both servers.
Menu slot numbers: furnace/blast/smoker 0 input, 1 fuel, 2 output, 3-29 main, 30-38 hotbar; stonecutter 0 input,
1 result, 2-28 main, 29-37 hotbar; loom 0 banner, 1 dye, 2 pattern, 3 result, 4-30 main, 31-39 hotbar; grindstone
0/1 input, 2 result, 3-29 main, 30-38 hotbar; smithing 0 template, 1 base, 2 addition, 3 result, 4-30 main, 31-39 hotbar."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402

NAME = "live_blocks2"
AREA = "fluids, shape updates, redstone, pistons, crops, falling blocks, cauldron, hopper, note block, station menus (live, bot)"

RULES = dict(difficulty="normal", time=6000)
EV = dict(events=("container_set_slot",), event_ignore=("state",))


def _name(S, bot):
    return bot.label[:-len(str(S.idx))]


def give(S, bot, slot, item, tick=1):
    S.cmd(f"item replace entity {{bot:{_name(S, bot)}}} {slot} with {item}", tick=tick)


def use_on(S, bot, tick, x, y, z, face=1):
    X, Y, Z = S.abs(x, y, z)
    S.at(tick, lambda T: T.bot(bot).use_item_on(X, Y, Z, face))


def click(S, bot, tick, slot, button=0, mode=0):
    S.at(tick, lambda T: T.bot(bot).container_click(slot, button, mode))


def hotbar(S, bot, tick, n):
    S.at(tick, lambda T: T.bot(bot).hotbar(n))


def close(S, bot, tick):
    S.at(tick, lambda T: T.bot(bot).close_container())


def button(S, bot, tick, btn):
    def go(T):
        from proto import W
        b = T.bot(bot)
        b.send("container_button_click", W().varint(b.open_container_id()).varint(btn).bytes())
    S.at(tick, go)


def floor(S, x0=-5, z0=-3, x1=6, z1=7):
    S.extent = (-32, -32, 32, 32)
    S.fill(x0, -1, z0, x1, -1, z1, "stone")


def power(S, tick, x, y, z, state="redstone_block"):
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~%d ~%d ~%d %s" % (x, y, z, state), tick=tick)


def water_flow(S):
    """BLOCK-06 (fluid flow): a water source on a flat floor spreads 7 cells (levels 1-7), and a source three blocks up
    falls as a waterfall and spreads on the floor; compared at several cells as final block states."""
    S.rules(**RULES)
    floor(S, -8, -9, 10, 9)
    bot = S.bot("Wf", 0.5, 0, -6.5)
    S.block(0, 0, 3, "water[level=0]")
    S.block(4, 3, 6, "water[level=0]")
    for p in ((1, 0, 3), (3, 0, 3), (5, 0, 3), (7, 0, 3), (8, 0, 3), (4, 0, 6), (4, 0, 7), (5, 0, 7)):
        S.watch(bot, None, S.blk(*p), mode="final")


def lava_flow_obsidian(S):
    """BLOCK-06/BLOCK-06c (overworld lava baseline; the Nether lava speed is in live_misc): a lava source spreads
    slowly (3 cells, 30 ticks per step); a lava source next to a water source turns into obsidian."""
    S.rules(**RULES)
    floor(S, -8, -9, 12, 9)
    bot = S.bot("Lf", 0.5, 0, -6.5)
    S.block(-3, 0, 3, "lava[level=0]")
    S.block(6, 0, 3, "lava[level=0]")
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~7 ~ ~3 water[level=0]", tick=2)
    for p in ((-2, 0, 3), (-1, 0, 3), (0, 0, 3), (6, 0, 3), (7, 0, 3), (5, 0, 3)):
        S.watch(bot, None, S.blk(*p), mode="final")
    S.watch(bot, None, S.blk(-2, 0, 3), mode="seq")


def dripstone_cauldron(S):
    """BLOCK-06q: pointed dripstone under an enclosed water source drips into a cauldron below it (random ticks sped up
    by the gamerule): the cauldron changes from empty to a water cauldron."""
    S.rules(difficulty="normal", time=6000, random_tick_speed=5000)
    floor(S)
    bot = S.bot("Dc", 0.5, 0, -2.5)
    S.fill(-1, 4, 2, 1, 7, 4, "stone")
    S.block(0, 4, 3, "dripstone_block")
    S.block(0, 5, 3, "water[level=0]")
    S.block(0, 3, 3, "pointed_dripstone[thickness=tip,vertical_direction=down,waterlogged=false]")
    S.block(0, 0, 3, "cauldron")
    S.watch(bot, None, S.blk(0, 0, 3), mode="changed")


def shape_families(S):
    """BLOCK-04m: `updateShape` of block families after a neighbor is placed: fence + stone (connects), fence + fence,
    glass pane + stone, cobblestone wall + wall (up post), iron bars + glass pane, stairs + perpendicular stairs
    (corner shape), redstone wire next to wire (connection sides)."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Sf", 0.5, 0, -2.5)
    S.block(-4, 0, 3, "oak_fence")
    S.block(-3, 0, 3, "stone")
    S.block(-4, 0, 4, "oak_fence")
    S.block(-2, 0, 3, "glass_pane")
    S.block(-1, 0, 3, "stone")
    S.block(0, 0, 3, "cobblestone_wall")
    S.block(1, 0, 3, "cobblestone_wall")
    S.block(0, 0, 5, "iron_bars")
    S.block(0, 0, 6, "glass_pane")
    S.block(3, 0, 3, "oak_stairs[facing=east,half=bottom,shape=straight]")
    S.block(3, 0, 4, "oak_stairs[facing=north,half=bottom,shape=straight]")
    S.block(5, 0, 5, "redstone_wire[power=0]")
    S.block(5, 0, 6, "redstone_wire[power=0]")
    for p in ((-4, 0, 3), (-4, 0, 4), (-2, 0, 3), (0, 0, 3), (1, 0, 3), (0, 0, 5), (0, 0, 6), (3, 0, 3), (3, 0, 4),
              (5, 0, 5), (5, 0, 6)):
        S.watch(bot, None, S.blk(*p), mode="final")


def support_loss(S):
    """BLOCK-04m: blocks whose support is removed pop off (updateShape/canSurvive): torch, rail, pressure plate,
    carpet, a sugar cane stack, a ladder and a wall-mounted torch; the blocks beside them stay."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Sl", 0.5, 0, -2.5)
    S.block(-4, -1, 3, "stone")
    S.block(-4, 0, 3, "torch")
    S.block(-3, 0, 3, "stone")
    S.block(-3, 0, 3, "rail[shape=north_south]")
    S.block(-2, 0, 3, "oak_pressure_plate")
    S.block(-1, 0, 3, "white_carpet")
    S.block(1, -1, 3, "sand")
    S.block(1, 0, 3, "sugar_cane[age=0]")
    S.block(1, 1, 3, "sugar_cane[age=0]")
    S.block(3, 0, 5, "stone")
    S.block(3, 0, 4, "ladder[facing=north]")
    S.block(4, 0, 3, "stone")
    S.block(5, 0, 3, "wall_torch[facing=east]")
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~-4 ~-1 ~3 air", tick=3)
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~-3 ~-1 ~3 air", tick=3)
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~-2 ~-1 ~3 air", tick=3)
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~-1 ~-1 ~3 air", tick=3)
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~1 ~-1 ~3 air", tick=3)
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~3 ~ ~5 air", tick=3)
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~4 ~ ~3 air", tick=3)
    for p in ((-4, 0, 3), (-3, 0, 3), (-2, 0, 3), (-1, 0, 3), (1, 0, 3), (1, 1, 3), (3, 0, 4), (5, 0, 3)):
        S.watch(bot, None, S.blk(*p), mode="final")


def placement_replace(S):
    """BLOCK-02: item placement rules by a player: a slab on top of a bottom slab becomes a double slab, a snow layer
    on a snow layer adds one, a torch on a stone side becomes a wall torch, stairs take the placer's facing, a stone
    replaces short grass (replaceable)."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Pr", 0.5, 0, 1.5, yaw=0)
    S.block(-3, 0, 3, "oak_slab[type=bottom,waterlogged=false]")
    S.block(-1, 0, 3, "snow[layers=1]")
    S.block(0, 0, 3, "stone")
    S.block(3, 0, 3, "short_grass")
    give(S, bot, "hotbar.0", "oak_slab 4")
    give(S, bot, "hotbar.1", "snow 4")
    give(S, bot, "hotbar.2", "torch 4")
    give(S, bot, "hotbar.3", "oak_stairs 4")
    give(S, bot, "hotbar.4", "stone 4")
    hotbar(S, bot, 3, 0)
    use_on(S, bot, 4, -3, 0, 3)
    hotbar(S, bot, 5, 1)
    use_on(S, bot, 6, -1, 0, 3)
    hotbar(S, bot, 7, 2)
    use_on(S, bot, 8, 0, 0, 3, 5)
    hotbar(S, bot, 9, 3)
    use_on(S, bot, 10, 2, -1, 3)
    hotbar(S, bot, 11, 4)
    use_on(S, bot, 12, 3, -1, 3)
    for p in ((-3, 0, 3), (-1, 0, 3), (1, 0, 3), (2, 0, 3), (3, 0, 3)):
        S.watch(bot, None, S.blk(*p), mode="final")
    S.watch(bot, None, "slot.36", "slot.37", "slot.38", "slot.39", "slot.40", "held", **EV)


def redstone_chain(S):
    """BLOCK-04/redstone: a redstone block powers dust, a repeater (delay 2) and a lamp: the lamp lights and the
    repeater powers; removing the block turns them off again (sequence of states)."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Rc", 0.5, 0, -2.5)
    S.block(-3, -1, 3, "stone")
    S.block(-2, 0, 3, "redstone_wire[east=side,west=side,north=none,south=none,power=0]")
    S.block(-1, 0, 3, "redstone_wire[east=side,west=side,north=none,south=none,power=0]")
    S.block(0, 0, 3, "repeater[facing=west,delay=2,locked=false,powered=false]")
    S.block(1, 0, 3, "redstone_wire[east=side,west=side,north=none,south=none,power=0]")
    S.block(2, 0, 3, "redstone_lamp[lit=false]")
    power(S, 3, -3, 0, 3)
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~-3 ~ ~3 air", tick=20)
    for p in ((-1, 0, 3), (0, 0, 3), (1, 0, 3), (2, 0, 3)):
        S.watch(bot, None, S.blk(*p), mode="seq")


def observer_comparator(S):
    """BLOCK-04/redstone: an observer pulses (2 ticks) when the block it watches changes and lights the lamp behind
    it; a comparator reading a chest with stone lights a lamp in front of it (seq of states)."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Oc", 0.5, 0, -2.5)
    S.block(-3, 0, 3, "redstone_lamp[lit=false]")
    S.block(-2, 0, 3, "observer[facing=east,powered=false]")
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~-1 ~ ~3 stone", tick=3)
    S.block(2, 0, 6, 'chest[facing=south,type=single]{Items:[{Slot:0b,id:"minecraft:stone",count:64},'
                     '{Slot:1b,id:"minecraft:stone",count:64},{Slot:2b,id:"minecraft:stone",count:64}]}')
    S.block(3, 0, 6, "comparator[facing=east,mode=compare,powered=false]")
    S.block(4, 0, 6, "redstone_lamp[lit=false]")
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~2 ~ ~6 air destroy", tick=30)
    for p in ((-3, 0, 3), (-2, 0, 3), (3, 0, 6), (4, 0, 6)):
        S.watch(bot, None, S.blk(*p), mode="seq")


def piston_sticky(S):
    """BLOCK-11/BLOCK-04: a sticky piston pushes a stone block and pulls it back when the redstone block is removed;
    a normal piston pushes a chain of three blocks and cannot push obsidian (stays retracted)."""
    S.rules(**RULES)
    floor(S, -5, -3, 8, 9)
    bot = S.bot("Ps", 0.5, 0, -2.5)
    S.block(-3, 0, 3, "sticky_piston[facing=east,extended=false]")
    S.block(-2, 0, 3, "stone")
    S.block(-3, 0, 2, "air")
    S.block(1, 0, 6, "piston[facing=east,extended=false]")
    S.block(2, 0, 6, "dirt")
    S.block(3, 0, 6, "dirt")
    S.block(4, 0, 6, "dirt")
    S.block(1, 0, 8, "piston[facing=east,extended=false]")
    S.block(2, 0, 8, "obsidian")
    power(S, 3, -3, 0, 2)
    power(S, 3, 1, 0, 5)
    power(S, 3, 1, 0, 7)
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~-3 ~ ~2 air", tick=20)
    for p in ((-3, 0, 3), (-2, 0, 3), (-1, 0, 3), (1, 0, 6), (2, 0, 6), (3, 0, 6), (4, 0, 6), (5, 0, 6), (1, 0, 8)):
        S.watch(bot, None, S.blk(*p), mode="final")
    S.watch(bot, None, S.blk(-2, 0, 3), mode="seq")


def moving_piston_setblock(S):
    """BLOCK-11j: `setblock moving_piston` with no block entity data: vanilla keeps the (empty) moving piston block
    (`MovingPistonBlock.newBlockEntity` is null)."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Mp", 0.5, 0, -2.5)
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~0 ~ ~3 moving_piston[facing=east,type=normal]", tick=2)
    S.watch(bot, None, S.blk(0, 0, 3), mode="final")


def doors_by_redstone(S):
    """BLOCK-04/BLOCK-02: redstone-block power opens an iron door (both halves), a trapdoor and a fence gate; the
    open/powered states of every part are compared; removing the power closes them again."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Dr", 0.5, 0, -2.5)
    S.block(-2, 0, 3, "iron_door[half=lower,facing=south,hinge=left,open=false,powered=false]")
    S.block(-2, 1, 3, "iron_door[half=upper,facing=south,hinge=left,open=false,powered=false]")
    S.block(0, 0, 3, "oak_trapdoor[half=bottom,facing=north,open=false,powered=false]")
    S.block(2, 0, 3, "oak_fence_gate[facing=south,open=false,powered=false,in_wall=false]")
    power(S, 3, -3, 0, 3)
    power(S, 3, 0, 0, 4)
    power(S, 3, 2, 0, 4)
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~0 ~ ~4 air", tick=15)
    for p in ((-2, 0, 3), (-2, 1, 3), (0, 0, 3), (2, 0, 3)):
        S.watch(bot, None, S.blk(*p), mode="final")
    S.watch(bot, None, S.blk(0, 0, 3), mode="seq")


def crops_bonemeal(S):
    """BLOCK-12 (crops), BLOCK-12t: bone meal on wheat, carrots, beetroots and a sweet berry bush: 12 clicks each bring every
    plant to its maximum age (the number of clicks needed is random, the final age is not)."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Cb", 0.5, 0, 1.0, yaw=0)
    for i, plant in enumerate(("wheat[age=0]", "carrots[age=0]", "beetroots[age=0]")):
        S.block(-3 + 2 * i, -1, 3, "farmland[moisture=7]")
        S.block(-3 + 2 * i, 0, 3, plant)
    S.block(3, 0, 3, "sweet_berry_bush[age=0]")
    give(S, bot, "hotbar.0", "bone_meal 64")
    n = 0
    for _ in range(12):
        for x in (-3, -1, 1, 3):
            use_on(S, bot, 3 + n, x, 0, 3)
            n += 1
    for x, st in ((-3, 0), (-1, 0), (1, 0), (3, 0)):
        S.watch(bot, None, S.blk(x, 0, 3), mode="final")


def falling_blocks(S):
    """BLOCK-08/BLOCK-08n: floating sand and gravel fall to the floor, a column keeps its order, concrete powder
    placed next to water turns to concrete; the landing sound events are compared."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Fb", 0.5, 0, -2.5)
    S.block(-3, 6, 3, "sand")
    S.block(-1, 5, 3, "gravel")
    S.block(-1, 8, 3, "red_sand")
    S.block(2, 0, 3, "white_concrete_powder")
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~3 ~ ~3 water[level=0]", tick=2)
    for p in ((-3, 0, 3), (-3, 6, 3), (-1, 0, 3), (-1, 1, 3), (2, 0, 3)):
        S.watch(bot, None, S.blk(*p), mode="final")
    S.watch(bot, None, "present", events=("sound",), event_ignore=("seed",))


def scaffolding_ladder(S):
    """BLOCK-04/BLOCK-08: scaffolding distance: a column and an 8-block horizontal row; the row beyond distance 7
    collapses (the last block falls), distances of the rest are updated."""
    S.rules(**RULES)
    floor(S, -8, -3, 8, 7)
    bot = S.bot("Sc", 0.5, 0, -2.5)
    for y in range(3):
        S.block(-4, y, 3, "scaffolding")
    for x in range(-3, 5):
        S.block(x, 2, 3, "scaffolding")
    for p in ((-4, 0, 3), (-4, 2, 3), (-3, 2, 3), (0, 2, 3), (3, 2, 3), (4, 2, 3)):
        S.watch(bot, None, S.blk(*p), mode="final")


def bed_sleep(S):
    """BLOCK-04/BLOCK-02 (beds): at night the bot right-clicks a red bed head: the bed becomes occupied (and the bot
    sleeps), the bed state and the bot's sleeping pose are compared."""
    S.rules(difficulty="normal", time=14000)
    floor(S)
    bot = S.bot("Bd", 0.5, 0, 1.5, yaw=0)
    S.block(0, 0, 3, "red_bed[facing=south,part=foot,occupied=false]")
    S.block(0, 0, 4, "red_bed[facing=south,part=head,occupied=false]")
    use_on(S, bot, 3, 0, 0, 4)
    S.watch(bot, None, S.blk(0, 0, 4), S.blk(0, 0, 3), mode="seq")
    S.watch(bot, None, "meta.POSE", mode="final")


def cauldron_use(S):
    """BLOCK-12 (cauldron)/BLOCK-06q: a glass bottle on a full water cauldron lowers the level and returns a water
    bottle; a water bucket, a lava bucket and a powder snow bucket fill empty cauldrons (states and hotbar)."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Ca", 0.5, 0, 1.5, yaw=0)
    S.block(-3, 0, 3, "water_cauldron[level=3]")
    S.block(-1, 0, 3, "cauldron")
    S.block(1, 0, 3, "cauldron")
    S.block(3, 0, 3, "cauldron")
    give(S, bot, "hotbar.0", "glass_bottle 2")
    give(S, bot, "hotbar.1", "water_bucket")
    give(S, bot, "hotbar.2", "lava_bucket")
    give(S, bot, "hotbar.3", "powder_snow_bucket")
    for i, x in enumerate((-3, -1, 1, 3)):
        hotbar(S, bot, 3 + 2 * i, i)
        use_on(S, bot, 4 + 2 * i, x, 0, 3)
    hotbar(S, bot, 12, 0)
    use_on(S, bot, 13, -3, 0, 3)
    for x in (-3, -1, 1, 3):
        S.watch(bot, None, S.blk(x, 0, 3), mode="final")
    S.record(bot, "Inventory")
    S.watch(bot, None, "slot.36", "slot.37", "slot.38", "slot.39", "held", **EV)


def hopper_chain(S):
    """BLOCK-04/MENU-06: a hopper below a chest moves its stone into a chest beside it (8-tick cooldown per item); the
    bot then opens the destination chest and the container contents are compared."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Hp", 0.5, 0, 0.5, yaw=0)
    S.block(-1, 1, 3, 'chest[facing=south,type=single]{Items:[{Slot:0b,id:"minecraft:stone",count:3},'
                      '{Slot:1b,id:"minecraft:dirt",count:2}]}')
    S.block(-1, 0, 3, "hopper[facing=east,enabled=true]")
    S.block(0, 0, 3, "chest[facing=south,type=single]")
    use_on(S, bot, 50, 0, 0, 3)
    close(S, bot, 53)
    S.watch(bot, None, "held", events=("container_set_content",), event_ignore=("state",))


def dropper_dispenser(S):
    """BLOCK-04/ITEM-09k: a powered dropper ejects an item into the air (the item entity exists), a dispenser with a
    water bucket places water in front of it and keeps an empty bucket (states compared)."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Dd", 0.5, 0, -2.5)
    S.block(-2, 0, 3, 'dropper[facing=east,triggered=false]{Items:[{Slot:0b,id:"minecraft:stone",count:1}]}')
    S.block(2, 0, 3, 'dispenser[facing=east,triggered=false]{Items:[{Slot:0b,id:"minecraft:water_bucket",count:1}]}')
    power(S, 3, -2, 0, 4)
    power(S, 3, 2, 0, 4)
    S.watch(bot, "item#1", "present", mode="final")
    for p in ((-2, 0, 3), (3, 0, 3), (2, 0, 3)):
        S.watch(bot, None, S.blk(*p), mode="final")


def note_block(S):
    """BLOCK-04/BLOCK-14 (note block): the bot right-clicks a note block twice (note 0 -> 1 -> 2, plays each time), a
    redstone block powers a second one (plays once); states and block_event/sound events are compared."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Nb", 0.5, 0, 1.5, yaw=0)
    S.block(-2, 0, 3, "note_block[instrument=harp,note=0,powered=false]")
    S.block(2, 0, 3, "note_block[instrument=harp,note=5,powered=false]")
    use_on(S, bot, 3, -2, 0, 3)
    use_on(S, bot, 5, -2, 0, 3)
    power(S, 8, 2, 0, 4)
    S.watch(bot, None, S.blk(-2, 0, 3), S.blk(2, 0, 3), mode="seq", events=("block_event", "sound"),
            event_ignore=("seed",))


def sign_edit(S):
    """MENU-08: right-clicking an oak sign opens the sign editor, `sign_update` writes four lines on the front; a
    second update after the sign is waxed (honeycomb) is rejected. Compared: open_sign_editor and block_entity_data."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Sg", 0.5, 0, 1.5, yaw=0)
    S.block(0, 0, 3, "oak_sign[rotation=8,waterlogged=false]")
    X, Y, Z = S.abs(0, 0, 3)

    def update(T, lines):
        from proto import W
        w = W().blockpos(X, Y, Z)
        for ln in lines:
            w.string(ln)
        T.bot(bot).send("sign_update", w.varint(1).bytes())   # 26.3: the SignTextSlot (1 = front) follows the lines

    use_on(S, bot, 3, 0, 0, 3)
    S.at(5, lambda T: update(T, ["Hello", "World", "", "x"]))
    give(S, bot, "hotbar.0", "honeycomb")
    use_on(S, bot, 8, 0, 0, 3)
    S.at(10, lambda T: update(T, ["No", "No", "No", "No"]))
    S.watch(bot, None, S.blk(0, 0, 3), mode="final",
            events=("open_sign_editor", "block_entity_data"), event_ignore=("state",),
            event_known=[("pumpkin at tick 1:", "D72: the initial update tag of a sign set at scenario setup arrives as a separate packet at tick 1 (vanilla: inside the chunk packet at tick 0)"),
                         ("NOTE", "D72: diagnostic")])


def lectern_menu(S):
    """MENU-08/ITMS-05: a written book is placed on a lectern (has_book), the lectern menu opens and the page is
    turned forward with the next button, then the book is taken with the take button; compared: block state,
    container data and the inventory."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Lc", 0.5, 0, 1.5, yaw=0)
    S.block(0, 0, 3, "lectern[facing=south,has_book=false,powered=false]")
    give(S, bot, "hotbar.0", 'written_book[written_book_content={title:"T",author:"a",pages:["One","Two","Three"]}]')
    use_on(S, bot, 3, 0, 0, 3)
    use_on(S, bot, 5, 0, 0, 3)
    button(S, bot, 8, 2)
    button(S, bot, 10, 3)
    close(S, bot, 12)
    S.record(bot, "Inventory")
    S.watch(bot, None, S.blk(0, 0, 3), "slot.36", "held",
            events=("container_set_data", "container_set_slot"), event_ignore=("state",))


def campfire_cooking(S):
    """ITEM-09i/09k/09l (and MENU-04): the bot places raw beef on a lit campfire (the item goes into a slot, the
    campfire stays lit), a second piece is nearly done and pops out as cooked beef (item entity)."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Cf", 0.5, 0, -0.5, yaw=0)
    # the nearly done piece is loaded at tick 1: as part of the setup it finished cooking in the warm-up ticks before
    # tick 0, at a different moment on each server (the popped item was there at tick 0 in some runs only)
    X, Y, Z = S.abs(0, 0, 3)
    S.block(0, 0, 3, 'campfire[facing=north,lit=true,signal_fire=false,waterlogged=false]')
    S.cmd(f'data merge block {X} {Y} {Z} {{Items:[{{Slot:0b,id:"minecraft:beef",count:1}}],CookingTimes:[I;590,0,0,0],'
          'CookingTotalTimes:[I;600,600,600,600]}', tick=1)
    give(S, bot, "hotbar.0", "beef 3")
    use_on(S, bot, 3, 0, 0, 3)
    use_on(S, bot, 4, 0, 0, 3)
    # the popped item has a random drop velocity: the bot stands 3.5 blocks away (inside reach, outside any drift into
    # its pickup box) so the outcome is deterministic
    S.watch(bot, None, S.blk(0, 0, 3), "slot.36", "held", mode="final", **EV)
    S.watch(bot, "item#1", "present", mode="final")
    S.watch(bot, "item#1", "pos", mode="tick", known="D1: PROBE (round 8): per-tick view of the item, compare the vanishing tick and position with vanilla")


def blast_smoker_menu(S):
    """MENU-04: blast furnace and smoker menus: raw iron (blast, 10 ticks left) and raw beef (smoker) finish while the
    menu is open, the output is shift-clicked to the inventory; the fuel slot accepts coal and rejects planks."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Bs", 0.5, 0, 0.5)
    S.block(1, 0, 3, 'blast_furnace[facing=north,lit=true]{Items:[{Slot:0b,id:"minecraft:raw_iron",count:2},'
                     '{Slot:1b,id:"minecraft:coal",count:1}],cooking_time_spent:90,cooking_total_time:100,'
                     'lit_time_remaining:500,lit_total_time:1600}')
    S.block(-1, 0, 3, 'smoker[facing=north,lit=true]{Items:[{Slot:0b,id:"minecraft:beef",count:2},'
                      '{Slot:1b,id:"minecraft:coal",count:1}],cooking_time_spent:90,cooking_total_time:100,'
                      'lit_time_remaining:500,lit_total_time:1600}')
    give(S, bot, "hotbar.0", "oak_planks 4")
    use_on(S, bot, 3, 1, 0, 3, 2)
    click(S, bot, 18, 2, 0, 1)
    click(S, bot, 19, 30, 0, 1)
    close(S, bot, 21)
    use_on(S, bot, 23, -1, 0, 3, 2)
    click(S, bot, 25, 2, 0, 1)
    click(S, bot, 26, 30, 0, 1)
    close(S, bot, 28)
    why = ("D1: furnace recipe xp is rounded at random (`createExperience`: 0.7 / 0.35 per item, `nextFloat() < fraction` "
           "rounds up): the totals are a random draw per run")
    S.record(bot, "Inventory")
    S.record(bot, "XpLevel", "XpTotal", "XpP", known=why)
    S.watch(bot, None, "xp", mode="tick", known=why)
    S.watch(bot, None, "held", S.blk(1, 0, 3), S.blk(-1, 0, 3), **EV)


def stonecutter_menu(S):
    """MENU-02/MENU-05 (stonecutter): stone goes into the input, the first recipe button is chosen, the result is
    taken and placed in the inventory (input reduced by the craft); compared: inventory slots and slot packets."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("St", 0.5, 0, 0.5)
    S.block(2, 0, 2, "stonecutter[facing=north]")
    give(S, bot, "hotbar.0", "stone 4")
    use_on(S, bot, 3, 2, 0, 2)
    click(S, bot, 6, 29)
    click(S, bot, 7, 0)
    button(S, bot, 8, 0)
    click(S, bot, 10, 1)
    click(S, bot, 11, 30)
    close(S, bot, 13)
    S.record(bot, "Inventory")
    S.watch(bot, None, "slot.36", "slot.37", "held", **EV)


def loom_menu(S):
    """MENU-05 (loom): banner and dye are placed in the loom, the first pattern is selected, the patterned banner is
    taken; compared: inventory and slot packets."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Lm", 0.5, 0, 0.5)
    S.block(2, 0, 2, "loom[facing=north]")
    give(S, bot, "hotbar.0", "white_banner")
    give(S, bot, "hotbar.1", "red_dye 4")
    use_on(S, bot, 3, 2, 0, 2)
    click(S, bot, 6, 31)
    click(S, bot, 7, 0)
    click(S, bot, 8, 32)
    click(S, bot, 9, 1)
    button(S, bot, 10, 0)
    click(S, bot, 12, 3)
    click(S, bot, 13, 33)
    close(S, bot, 15)
    S.record(bot, "Inventory")
    S.watch(bot, None, "slot.36", "slot.37", "slot.38", "held", **EV)


def grindstone_smithing_menu(S):
    """MENU-05 (grindstone, smithing): an enchanted pickaxe is disenchanted in a grindstone (result taken), then a
    diamond pickaxe is upgraded in a smithing table with the netherite template and an ingot (all three inputs
    consumed, the netherite pickaxe appears); compared: inventory and slot packets."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Gs", 0.5, 0, 0.5)
    S.block(2, 0, 2, "grindstone[face=floor,facing=north]")
    S.block(-2, 0, 2, "smithing_table")
    give(S, bot, "hotbar.0", "iron_pickaxe[enchantments={efficiency:3},damage=10]")
    give(S, bot, "hotbar.1", "netherite_upgrade_smithing_template")
    give(S, bot, "hotbar.2", "diamond_pickaxe")
    give(S, bot, "hotbar.3", "netherite_ingot")
    use_on(S, bot, 3, 2, 0, 2)
    click(S, bot, 6, 30)
    click(S, bot, 7, 0)
    click(S, bot, 9, 2)
    click(S, bot, 10, 30)
    close(S, bot, 12)
    use_on(S, bot, 14, -2, 0, 2)
    click(S, bot, 17, 32)
    click(S, bot, 18, 0)
    click(S, bot, 19, 33)
    click(S, bot, 20, 1)
    click(S, bot, 21, 34)
    click(S, bot, 22, 2)
    click(S, bot, 24, 3)
    click(S, bot, 25, 35)
    close(S, bot, 27)
    S.record(bot, "Inventory")
    S.watch(bot, None, "slot.36", "slot.37", "slot.38", "slot.39", "slot.40", "held", **EV)


def brewing_menu(S):
    """MENU-05 (brewing stand): a stand with fuel brews three water bottles with nether wart (BrewTime short) into awkward
    potions; the bot opens it afterwards, shift-clicks one potion out and the container contents are compared."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Bw", 0.5, 0, 0.5)
    pot = '{id:"minecraft:potion",count:1,components:{"minecraft:potion_contents":{potion:"minecraft:water"}}}'
    items = ",".join('{Slot:%db,%s' % (s, pot[1:]) for s in range(3))
    S.block(2, 0, 3, 'brewing_stand[has_bottle_0=true,has_bottle_1=true,has_bottle_2=true]{Items:[%s,'
                     '{Slot:3b,id:"minecraft:nether_wart",count:1},{Slot:4b,id:"minecraft:blaze_powder",count:1}],'
                     'BrewTime:20s,Fuel:5b}' % items)
    use_on(S, bot, 30, 2, 0, 3, 2)
    click(S, bot, 33, 0, 0, 1)
    close(S, bot, 35)
    S.record(bot, "Inventory")
    S.watch(bot, None, "held", S.blk(2, 0, 3), events=("container_set_content", "container_set_slot"),
            event_ignore=("state",))


SCENARIOS = [
    ("water_flow", water_flow, 70),
    ("lava_flow_obsidian", lava_flow_obsidian, 170),
    ("dripstone_cauldron", dripstone_cauldron, 600),
    ("shape_families", shape_families, 20),
    ("support_loss", support_loss, 20),
    ("placement_replace", placement_replace, 24),
    ("redstone_chain", redstone_chain, 40),
    ("observer_comparator", observer_comparator, 45),
    ("piston_sticky", piston_sticky, 40),
    ("moving_piston_setblock", moving_piston_setblock, 12),
    ("doors_by_redstone", doors_by_redstone, 28),
    ("crops_bonemeal", crops_bonemeal, 60),
    ("falling_blocks", falling_blocks, 50),
    ("scaffolding_ladder", scaffolding_ladder, 40),
    ("bed_sleep", bed_sleep, 20),
    ("cauldron_use", cauldron_use, 24),
    ("hopper_chain", hopper_chain, 60),
    ("dropper_dispenser", dropper_dispenser, 20),
    ("note_block", note_block, 20),
    ("sign_edit", sign_edit, 16),
    ("lectern_menu", lectern_menu, 16),
    ("campfire_cooking", campfire_cooking, 30),
    ("blast_smoker_menu", blast_smoker_menu, 34),
    ("stonecutter_menu", stonecutter_menu, 18),
    ("loom_menu", loom_menu, 20),
    ("grindstone_smithing_menu", grindstone_smithing_menu, 32),
    ("brewing_menu", brewing_menu, 40),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
