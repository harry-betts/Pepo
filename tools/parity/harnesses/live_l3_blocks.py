"""Live L3 block scenarios (vanilla 26.3 server vs Pumpkin, bot): full-scope, deterministic setups for the BLOCK rows that the
smoke scenarios of `live_blocks.py` / `live_blocks2.py` / `live_misc3.py` cover only by one headline (see
docs/parity/L3_BLOCKERS.md, family BLOCK, "needs coverage"). Written without being run: the coordinator debugs.
Method as in `live_blocks2.py` (`tools/parity/live_lib.py`): block states of every cell via `S.blk` compared every tick
(default `mode="tick"`), item entities as `item#n` watches, probes stored into invulnerable NoAI zombies for commands
that need `execute ... if block`. Where a draw is part of the vanilla rule (drop velocity, random bone meal layouts, dragon
egg target, anvil damage chance, coral death delay) the scenario compares the outcome set (final state, `changed`, a
shifted sequence) and the marker cites D1. Not covered here: BLOCK-07 (random tick RNG consumption is a production-order
deviation, D7) and the seeded fire corpus of BLOCK-18 (`random_tick_world`).
`LIVE_ONLY=<name,...>` selects. Rows: BLOCK-02, 03, 04m, 06c, 06e, 06l, 06q, 06r, 08k/08l/08m/08n, 11k, 12s, 12t, 12u, 12w,
12y, 13g, 13h, 13i, 14d, 14e, 14f, 15, 18."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402

NAME = "live_l3_blocks"
AREA = "BLOCK L3: placement/use, drops, shapes, fluids, falling blocks, pistons, bone meal, composter, portals, jukebox, spawners, fire (live, bot)"

RULES = dict(difficulty="normal", time=6000)
NOAI = "PersistenceRequired:1b,NoAI:1b,Silent:1b,Rotation:[0f,0f]"
BIG = NOAI + (',Health:100f,attributes:[{id:"minecraft:max_health",base:100d}],'
              'active_effects:[{id:"minecraft:fire_resistance",duration:100000,show_particles:0b}]')   # noon sun burn is a random draw (D1)
PROBE = NOAI + ",Invulnerable:1b"
D71 = ("D71: falling block tracker cadence: Pumpkin sends fewer position updates for a falling block than vanilla (the block lands in the "
       "same tick; the per-tick intermediate position a client reads differs)")
KD1 = "D1: random draw of the vanilla rule (drop velocity, bone meal layout, egg target, anvil damage, coral delay, spawn position)"


def _name(S, bot):
    return bot.label[:-len(str(S.idx))]


def give(S, bot, slot, item, tick=1):
    S.cmd(f"item replace entity {{bot:{_name(S, bot)}}} {slot} with {item}", tick=tick)


def use_on(S, bot, tick, x, y, z, face=1):
    X, Y, Z = S.abs(x, y, z)
    S.at(tick, lambda T: T.bot(bot).use_item_on(X, Y, Z, face))


def hb(S, bot, tick, n):
    S.at(tick, lambda T: T.bot(bot).hotbar(n))


def dig(S, bot, tick, x, y, z, face=1, hold=6):
    X, Y, Z = S.abs(x, y, z)
    S.at(tick, lambda T: T.bot(bot).dig(X, Y, Z, face, 0))
    S.at(tick + hold, lambda T: T.bot(bot).dig(X, Y, Z, face, 2))


def floor(S, x0=-8, z0=-4, x1=10, z1=12):
    S.extent = (-32, -32, 32, 32)
    S.fill(x0, -1, z0, x1, -1, z1, "stone")


def cells(S, bot, pts, **kw):
    for p in pts:
        S.watch(bot, None, S.blk(*p), **kw)


def probe(S, i):
    return S.summon("zombie", -6.5 + i % 14, 0, 9.5 + i // 14, PROBE, label=f"p{i}_{S.idx}")


def store(S, p, tick, expr, prefix=""):
    S.cmd(f"{prefix}execute store result entity {L.hyphen(p.uuid)} AbsorptionAmount float 1 {expr}", tick=tick)
    S.record(p, "AbsorptionAmount", mode="final")


# ------------------------------------------------------------------------------------------------------ BLOCK-02, 03
def l3_block02_use_and_place(S):
    """BLOCK-02: player placement and use callbacks, every tick. Placement by a survival bot: a slab on a bottom slab
    (double slab), a torch on the side of stone (wall torch), stairs (facing from the placer), stone onto short grass
    (replaceable), a snow layer on snow layers (layers 2 -> 3), a sign on the floor. Use: lever, stone button (release
    after 20 ticks), oak door, trapdoor, fence gate, note block (note +1 per click), a bell is left out (no state)."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Pl", 0.5, 0, 0.5, yaw=0)
    S.block(-4, 0, 3, "oak_slab[type=bottom]")
    S.block(-2, 0, 3, "stone")
    S.block(1, 0, 3, "short_grass")
    S.block(3, 0, 3, "snow[layers=2]")
    S.block(-5, 0, 6, "lever[face=floor,facing=north]")
    S.block(-3, 0, 6, "stone_button[face=floor,facing=north]")
    S.block(-1, 0, 6, "oak_door[half=lower,facing=south,hinge=left,open=false]")
    S.block(-1, 1, 6, "oak_door[half=upper,facing=south,hinge=left,open=false]")
    S.block(1, 0, 6, "oak_trapdoor[half=bottom,facing=north,open=false]")
    S.block(3, 0, 6, "oak_fence_gate[facing=south,open=false]")
    S.block(5, 0, 6, "note_block")
    items = ["oak_slab", "torch", "oak_stairs", "stone", "snow", "oak_sign"]
    for i, it in enumerate(items):
        give(S, bot, f"hotbar.{i}", it, tick=1)
    plan = [(-4, 0, 3, 1, 0), (-2, 0, 3, 2, 1), (0, -1, 3, 1, 2), (1, 0, 3, 1, 3), (3, 0, 3, 1, 4), (5, -1, 3, 1, 5)]
    for i, (x, y, z, face, slot) in enumerate(plan):
        hb(S, bot, 3 + 4 * i, slot)
        use_on(S, bot, 4 + 4 * i, x, y, z, face)
    for i, (x, y, z) in enumerate([(-5, 0, 6), (-3, 0, 6), (-1, 0, 6), (1, 0, 6), (3, 0, 6), (5, 0, 6), (5, 0, 6)]):
        use_on(S, bot, 30 + 2 * i, x, y, z)
    cells(S, bot, [(-4, 0, 3), (-2, 0, 2), (0, 0, 3), (1, 0, 3), (3, 0, 3), (5, 0, 3), (-5, 0, 6), (-3, 0, 6), (-1, 0, 6),
                   (-1, 1, 6), (1, 0, 6), (3, 0, 6), (5, 0, 6)])
    S.watch(bot, None, events=("sound", "level_event", "block_event"), event_ignore=("pitch", "seed"))


def l3_block03_break_drops(S):
    """BLOCK-03: break drops and harvest effects. `setblock ... destroy` of an oak log, dirt, grass block, cobblestone, a
    bookshelf (3 books), a plain stone (nothing without a tool) and an iron ore (nothing without a tool); a haste bot digs
    sand, a wheat crop (age 7), a farmland block and a pumpkin by hand. Item entities (`item#n` item stacks as sequence),
    block states every tick, the bot's inventory at the end. Random ticks are off: the farmland cells have no water and dry
    by one step on a random tick (a vanilla run did at tick 4)."""
    S.rules(random_tick_speed=0, **RULES)
    floor(S)
    bot = S.bot("Bd", 0.5, 0, 0.5, yaw=0)
    S.cmd("effect give {bot:Bd} minecraft:haste 999 255 true", tick=1)
    names = ["oak_log", "dirt", "grass_block", "cobblestone", "bookshelf", "stone", "iron_ore"]
    for i, b in enumerate(names):
        S.block(-6 + 2 * i, 0, 4, b)
        S.cmd("execute positioned {x0} {y0} {z0} run setblock ~%d ~ ~4 air destroy" % (-6 + 2 * i), tick=3 + i)
    S.block(-5, 0, 7, "sand")
    S.block(-3, -1, 7, "farmland[moisture=7]")
    S.block(-3, 0, 7, "wheat[age=7]")
    S.block(-1, 0, 7, "farmland[moisture=7]")
    S.block(1, 0, 7, "pumpkin")
    for i, p in enumerate([(-5, 0, 7), (-3, 0, 7), (-1, 0, 7), (1, 0, 7)]):
        dig(S, bot, 14 + 8 * i, *p)
    cells(S, bot, [(-6 + 2 * i, 0, 4) for i in range(7)] + [(-5, 0, 7), (-3, 0, 7), (-1, 0, 7), (1, 0, 7)])
    for n in range(1, 13):
        S.watch(bot, f"item#{n}", "present", "meta.DATA_ITEM", mode="seq", known=KD1)
    S.record(bot, "Inventory", mode="final", known=KD1)


# ------------------------------------------------------------------------------------------------------ BLOCK-04m
def l3_block04m_shape_audit(S):
    """BLOCK-04m: `updateShape` / `canSurvive` of block families outside the main corpus, every tick: a neighbour is set at tick 3
    and the support is removed at tick 8. Pairs: iron bars + glass pane, vine on a stone wall, sugar cane next to water,
    cactus beside a block (pops), lily pad over water then over air, redstone torch on a wall, wall torch, lantern hanging
    from a chain then the chain removed, a tripwire hook with string, bamboo on dirt, a scaffolding block, a candle and a cake
    on a floor that is removed, a chorus plant with a chorus flower on end stone then the stone removed."""
    S.rules(**RULES)
    S.near_events = 20                 # snow of the natural terrain far below the arena settles with 2001 events in vanilla
    floor(S, -10, -4, 12, 10)
    bot = S.bot("Sh", 0.5, 0, -2.5, yaw=0)
    S.fill(-9, 0, 3, -9, 1, 3, "stone")
    S.block(-8, 0, 3, "iron_bars")
    S.block(-6, 0, 3, "glass_pane")
    S.block(-4, 0, 3, "stone")
    S.block(-3, 0, 3, "vine[south=false,west=true,north=false,east=false,up=false]")
    S.block(-1, -1, 3, "sand")
    S.block(-2, -1, 3, "water")
    S.block(-1, 0, 3, "sugar_cane[age=0]")
    S.block(1, -1, 3, "sand")
    S.block(1, 0, 3, "cactus[age=0]")
    S.block(3, -1, 3, "water")
    S.block(3, 0, 3, "lily_pad")
    S.block(5, 0, 3, "stone")
    S.block(5, 0, 2, "redstone_wall_torch[facing=north,lit=true]")
    S.block(7, 0, 3, "stone")
    S.block(7, 0, 2, "wall_torch[facing=north]")
    S.block(-8, 3, 6, "chain[axis=y]")
    S.block(-8, 2, 6, "lantern[hanging=true]")
    S.block(-6, 0, 6, "dirt")
    S.block(-6, 1, 6, "bamboo[age=0,leaves=none,stage=0]")
    S.block(-4, 0, 6, "end_stone")
    S.block(-4, 1, 6, "chorus_plant[up=true,down=true,north=false,south=false,east=false,west=false]")
    S.block(-4, 2, 6, "chorus_flower[age=0]")
    S.block(-2, 0, 6, "stone")
    S.block(-2, 1, 6, "cake[bites=0]")
    S.block(0, 0, 6, "stone")
    S.block(0, 1, 6, "white_candle[candles=1,lit=false,waterlogged=false]")
    S.block(2, 0, 6, "stone")
    S.block(2, 1, 6, "tripwire_hook[attached=false,facing=south,powered=false]")
    S.block(4, 0, 6, "scaffolding[bottom=false,distance=0,waterlogged=false]")
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~-7 ~ ~3 glass_pane", tick=3)
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~-4 ~ ~3 air", tick=8)       # vine support
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~-2 ~-1 ~3 air", tick=8)     # sugar cane water
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~2 ~ ~3 stone", tick=3)      # cactus neighbour
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~3 ~-1 ~3 air", tick=8)      # lily pad support
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~5 ~ ~3 air", tick=8)
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~7 ~ ~3 air", tick=8)
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~-8 ~3 ~6 air", tick=8)      # chain removed
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~-6 ~ ~6 air", tick=8)
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~-4 ~ ~6 air", tick=8)
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~-2 ~ ~6 air", tick=8)
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~0 ~ ~6 air", tick=8)
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~2 ~ ~6 air", tick=8)
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~4 ~-1 ~6 air", tick=8)
    pts = [(-8, 0, 3), (-7, 0, 3), (-6, 0, 3), (-3, 0, 3), (-1, 0, 3), (1, 0, 3), (3, 0, 3), (5, 0, 2), (7, 0, 2), (-8, 2, 6),
           (-8, 3, 6), (-6, 1, 6), (-4, 1, 6), (-4, 2, 6), (-2, 1, 6), (0, 1, 6), (2, 1, 6), (4, 0, 6)]
    cells(S, bot, pts)
    S.watch(bot, None, events=("level_event", "sound"), event_ignore=("pitch", "seed"),
            event_known=("entity.generic.splash", KD1))


# ------------------------------------------------------------------------------------------------------ BLOCK-06
def _fluid(S, fluid, rule, on):
    S.rules(**{**RULES, rule: on})
    floor(S)
    bot = S.bot("Fc", -7.5, 0, -2.5)
    S.fill(-5, 0, 2, 5, 0, 2, "stone")
    S.fill(-5, 0, 4, 5, 0, 4, "stone")
    S.fill(-5, -1, 3, 5, -1, 3, "stone")
    S.block(-5, 0, 3, "stone")
    S.block(5, 0, 3, "stone")
    S.fill(-5, 1, 3, 5, 1, 3, "stone")
    for x in (-3, 3):                                   # a one-gap pair and a two-gap pair
        S.cmd("setblock %d %d %d %s" % (*S.abs(x, 0, 3), fluid), tick=2)
    S.cmd("setblock %d %d %d %s" % (*S.abs(-1, 0, 3), fluid), tick=2)
    S.cmd("setblock %d %d %d %s" % (*S.abs(1, 0, 3), fluid), tick=2)
    cells(S, bot, [(x, 0, 3) for x in range(-4, 5)])


def l3_block06e_water_conversion_on(S):
    """BLOCK-06e: `water_source_conversion` true: sources at x=-3,-1,1,3 in a stone channel; the gaps at -2, 0, 2 become sources
    (every cell every tick for 60 ticks)."""
    _fluid(S, "water", "water_source_conversion", True)


def l3_block06e_water_conversion_off(S):
    """BLOCK-06e: `water_source_conversion` false: the same channel keeps the gaps as flowing water."""
    _fluid(S, "water", "water_source_conversion", False)


def l3_block06e_lava_conversion_on(S):
    """BLOCK-06e: `lava_source_conversion` true: the same channel with lava (30 tick spread)."""
    _fluid(S, "lava", "lava_source_conversion", True)


def l3_block06e_lava_conversion_off(S):
    """BLOCK-06e: `lava_source_conversion` false: the same channel with lava keeps flowing lava in the gaps."""
    _fluid(S, "lava", "lava_source_conversion", False)


def l3_block06c_nether_lava_speed(S):
    """BLOCK-06c: ultrawarm lava: a lava source on a stone floor in the Nether spreads every 10 ticks over 4 cells, the same
    in the overworld every 30 ticks over 2 cells. Probes `if block` at tick 20 (nether: 1 cell, overworld: 0) and at tick
    52 / 100 for the cells 1..5."""
    S.rules(**RULES)
    S.bot("Nl", 0.5, 0, 0.5)
    X, Y, Z = S.abs(0, 0, 0)
    N = "execute in minecraft:the_nether run "
    NY = 100
    S.setup.append(f"{N}forceload add {X} {Z} {X + 12} {Z + 4}")
    for t in (3, 8):
        S.cmd(f"{N}fill {X - 1} {NY - 1} {Z - 1} {X + 12} {NY - 1} {Z + 3} stone", tick=t)
        S.cmd(f"{N}fill {X - 1} {NY} {Z - 1} {X + 12} {NY + 3} {Z + 3} air", tick=t)
    S.cmd(f"{N}setblock {X} {NY} {Z + 1} lava", tick=12)
    S.fill(-1, -1, 4, 12, -1, 8, "stone")
    S.block(0, 0, 6, "lava")
    k = 0
    for tick, base in ((24, 0), (52, 1)):
        for d in range(1, 6):
            p = probe(S, k)
            k += 1
            store(S, p, tick, f"if block {X + d} {NY} {Z + 1} minecraft:lava", prefix=N)
    for d in range(1, 6):
        p = probe(S, k)
        k += 1
        store(S, p, 100, f"if block {X + d} {Y} {Z + 6} minecraft:lava")


def l3_block06l_coral_dry(S):
    """BLOCK-06l: coral dies when out of water after a scheduled `60 + nextInt(40)` ticks: a coral plant, a coral fan, a wall
    fan and a coral block on stone without water (and a waterlogged control that stays alive). The state sequence is compared
    with a 40 tick shift (the delay is a random draw, D1) and the final state exactly."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Co", 0.5, 0, 0.5)
    # coral plants and fans default to `waterlogged=true`: placed bare they spill water that floods the arena from tick 5 and
    # keeps every coral (and the coral block next to it) alive, so the outcome was a race of the die tick against the flood
    S.block(-4, 0, 4, "brain_coral[waterlogged=false]")
    S.block(-2, 0, 4, "tube_coral_fan[waterlogged=false]")
    S.block(0, 0, 4, "fire_coral_block")
    S.block(2, 0, 3, "stone")
    S.block(2, 0, 4, "horn_coral_wall_fan[facing=south,waterlogged=false]")
    S.fill(3, 0, 3, 5, 0, 3, "stone")
    S.fill(3, 0, 5, 5, 0, 5, "stone")
    S.fill(5, 0, 4, 5, 0, 4, "stone")
    S.fill(3, 0, 4, 3, 0, 4, "stone")
    S.block(4, 0, 4, "bubble_coral[waterlogged=true]")
    for p in [(-4, 0, 4), (-2, 0, 4), (0, 0, 4), (2, 0, 4), (4, 0, 4)]:
        S.watch(bot, None, S.blk(*p), mode="shift", shift=40, known=KD1)
        S.watch(bot, None, S.blk(*p), mode="final")


def probe_coral_block_schedule(S):
    """PROBE (dry coral block): which placement path schedules the death tick of a dry coral block? Variants, 5 blocks apart:
    A `setblock` at tick 2; B `setblock` at tick 2 and a stone `setblock` next to it at tick 3; C `fill` of 1 block at tick 2;
    D placed in setup (before tick 0) and a stone next to it in setup; E setup only. `LIVE_SHOWALL=1` shows the death ticks
    (vanilla: 60..100 ticks after the schedule)."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Cq", 0.5, 0, 0.5)
    for k, name in enumerate("ABCDE"):
        x = -8 + 4 * k
        if name == "A":
            S.cmd(f"execute positioned {{x0}} {{y0}} {{z0}} run setblock ~{x} ~ ~4 fire_coral_block", tick=2)
        elif name == "B":
            S.cmd(f"execute positioned {{x0}} {{y0}} {{z0}} run setblock ~{x} ~ ~4 fire_coral_block", tick=2)
            S.cmd(f"execute positioned {{x0}} {{y0}} {{z0}} run setblock ~{x + 1} ~ ~4 stone", tick=3)
        elif name == "C":
            S.cmd(f"execute positioned {{x0}} {{y0}} {{z0}} run fill ~{x} ~ ~4 ~{x} ~ ~4 fire_coral_block", tick=2)
        elif name == "D":
            S.block(x, 0, 4, "fire_coral_block")
            S.block(x + 1, 0, 4, "stone")
        else:
            S.block(x, 0, 4, "fire_coral_block")
        S.watch(bot, None, S.blk(x, 0, 4), mode="tick", known="probe: timeline only")


def l3_block06q_dripstone_cauldron_water(S):
    """BLOCK-06q: pointed dripstone under an enclosed water source fills a cauldron below it (random ticks at 5000: the
    cauldron goes empty -> water level 1..3); a second line with a lava source fills a lava cauldron; a third without a
    source fluid stays empty."""
    S.rules(difficulty="normal", time=6000, random_tick_speed=5000)
    floor(S)
    bot = S.bot("Dw", 0.5, 0, -2.5)
    for x, fl in ((-3, "water[level=0]"), (0, "lava[level=0]"), (3, "stone")):
        S.fill(x - 1, 4, 2, x + 1, 7, 4, "stone")
        S.block(x, 4, 3, "dripstone_block")
        S.block(x, 5, 3, fl)
        S.block(x, 3, 3, "pointed_dripstone[thickness=tip,vertical_direction=down,waterlogged=false]")
        S.block(x, 0, 3, "cauldron")
        S.watch(bot, None, S.blk(x, 0, 3), mode="changed", known=KD1)
        S.watch(bot, None, S.blk(x, 0, 3), mode="final", known=KD1)


def l3_block06r_waterlogged_dripstone(S):
    """BLOCK-06r: waterlogged pointed dripstone: a supported waterlogged stalactite and stalagmite stay (and keep water), the
    unsupported ones break/fall when the support is removed at tick 4 (falling_block presence and the block states every
    tick, including the water left behind)."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Wd", 0.5, 0, -2.5)
    S.fill(-5, 5, 2, 5, 5, 4, "stone")
    for i, x in enumerate((-4, -1)):
        S.block(x, 4, 3, "pointed_dripstone[thickness=tip,vertical_direction=down,waterlogged=true]")
    S.block(2, 0, 3, "pointed_dripstone[thickness=tip,vertical_direction=up,waterlogged=true]")
    S.block(4, 0, 3, "pointed_dripstone[thickness=tip,vertical_direction=up,waterlogged=true]")
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~-4 ~5 ~3 air", tick=4)
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~4 ~-1 ~3 air", tick=4)
    cells(S, bot, [(-4, 4, 3), (-4, 3, 3), (-1, 4, 3), (2, 0, 3), (4, 0, 3), (4, -1, 3)])
    S.watch(bot, "falling_block#1", "present", mode="tick")
    S.watch(bot, "falling_block#1", "pos", mode="tick", known=D71)


# ------------------------------------------------------------------------------------------------------ BLOCK-08
def l3_block08_anvil_falling_damage(S):
    """BLOCK-08k/08m/08n: falling blocks hurting entities: anvils (HurtEntities, FallHurtAmount 2.0, FallHurtMax 40) land from
    8 blocks on a 100 HP NoAI zombie, one with FallHurtMax 6 (capped), one with HurtEntities 0 (no damage) and a sand block
    (no hurt) on a third zombie; landing sound/level events every tick. The landing block (anvil or damaged_anvil) is a draw
    (D1) and compared as the final state only."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Af", 0.5, 0, -3.5, yaw=0)
    specs = [(-6, "anvil", 'HurtEntities:1b,FallHurtMax:40,FallHurtAmount:2.0f'),
             (-3, "anvil", 'HurtEntities:1b,FallHurtMax:6,FallHurtAmount:2.0f'),
             (0, "anvil", 'HurtEntities:0b,FallHurtMax:40,FallHurtAmount:2.0f'),
             (3, "sand", 'HurtEntities:1b,FallHurtMax:40,FallHurtAmount:2.0f')]
    for x, blk, extra in specs:
        z = S.summon("zombie", x + 0.5, 0, 3.5, BIG)
        a = S.summon("falling_block", x + 0.5, 8, 3.5, f'BlockState:{{Name:"minecraft:{blk}"}},{extra},Time:1')
        S.record(z, "Health", "HurtTime")
        S.watch(bot, a, "present", mode="tick")
        S.watch(bot, a, "pos", mode="tick", known=D71)
        S.watch(bot, None, S.blk(x, 0, 3), mode="final", known=KD1)
    S.watch(bot, None, events=("sound", "level_event", "damage_event", "hurt_animation"), event_ignore=("pitch", "seed"))


def l3_block08l_dragon_egg(S):
    """BLOCK-08l: dragon egg: a floating egg falls as a falling block (gravity every tick) and lands; left-clicking an egg
    teleports it (its cell becomes air the same tick, a level_event 2003-style particle event is sent; the target cell is a
    random draw: only the number of eggs within 15 blocks afterwards is compared); an egg pushed by a piston."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Eg", 0.5, 0, 0.5, yaw=0)
    S.block(-3, 6, 4, "dragon_egg")
    S.block(0, 0, 3, "dragon_egg")
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~-3 ~5 ~4 air", tick=2)
    dig(S, bot, 4, 0, 0, 3, hold=1)
    cells(S, bot, [(-3, 6, 4), (-3, 0, 4), (0, 0, 3)])
    S.watch(bot, "falling_block#1", "present", "pos", mode="tick")
    S.watch(bot, None, events=("level_event", "sound"), event_ignore=("pitch", "seed", "pos"), known=KD1)


# ------------------------------------------------------------------------------------------------------ BLOCK-11k
def l3_block11k_piston_entities(S):
    """BLOCK-11k: entities pushed or carried by pistons, every tick (tolerance 1e-6): a slime block pushed east carrying a NoAI
    pig and a zombie on top, a honey block carrying a pig (honey sticks to the entity), an item entity on a pushed stone
    and a piston pushing a boat's passenger-free entity (armor stand) sideways; then a retraction pulling the slime back."""
    S.rules(**RULES)
    floor(S, -8, -4, 12, 12)
    bot = S.bot("Pe", 0.5, 0, -2.5, yaw=0)
    for i, (blk, ent, nbt) in enumerate((("slime_block", "pig", NOAI), ("honey_block", "pig", NOAI), ("stone", "armor_stand", ""))):
        z = 4 + 3 * i
        S.block(-1, 0, z, "sticky_piston[facing=east,extended=false]")
        S.block(0, 0, z, blk)
        e = S.summon(ent, 0.5, 1, z + 0.5, nbt)
        S.record(e, "Pos", "Motion", tol=1e-6)
        S.cmd("execute positioned {x0} {y0} {z0} run setblock ~-2 ~ ~%d redstone_block" % z, tick=4)
        S.cmd("execute positioned {x0} {y0} {z0} run setblock ~-2 ~ ~%d air" % z, tick=14)
        # the bot's view: vanilla syncs a piston-pushed position from whichever frozen loop pass comes first, so the same
        # server position reaches the client at tick 14 in one vanilla run and 15 in another (Pos above is exact per tick)
        S.watch(bot, e, "pos", mode="shift", shift=1, tol=1e-6)
        cells(S, bot, [(0, 0, z), (1, 0, z), (-1, 0, z)])
    item = S.summon("item", 0.5, 1, 13.5, 'Item:{id:"minecraft:stick",count:1},PickupDelay:32767s')
    S.block(-1, 0, 13, "piston[facing=east,extended=false]")
    S.block(0, 0, 13, "stone")
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~-2 ~ ~13 redstone_block", tick=4)
    S.record(item, "Pos", "Motion", tol=1e-6)


# ------------------------------------------------------------------------------------------------------ BLOCK-12
def l3_block12s_azalea_trees(S):
    """BLOCK-12s: azalea and flowering azalea on dirt with bone meal (45 % per click, 40 clicks): both become a tree (the log
    cell above the dirt appears: final state compared, the layout is random: `changed`)."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Za", 0.5, 0, 0.5)
    S.fill(-4, -1, 3, 4, -1, 6, "grass_block")
    S.block(-2, 0, 4, "azalea")
    S.block(2, 0, 4, "flowering_azalea")
    give(S, bot, "hotbar.0", "bone_meal 64")
    for t in range(3, 43):
        use_on(S, bot, t, -2 + 4 * (t % 2), 0, 4)
    for x in (-2, 2):
        S.watch(bot, None, S.blk(x, 0, 4), mode="changed", known=KD1)
        S.watch(bot, None, S.blk(x, 1, 4), mode="final", known=KD1)


def l3_block12t_bonemeal_crops(S):
    """BLOCK-12t: bone meal on growables with a deterministic end state: wheat, carrots, potatoes, beetroots, melon and pumpkin
    stems, sweet berry bush, cocoa, torchflower crop and pitcher crop: 26 clicks each bring every plant to its maximum age (the
    clicks needed are a random draw; the final block state is compared exactly) and the bone meal count used is not."""
    S.rules(random_tick_speed=0, **RULES)   # a mature stem / bush random-ticks into a fruit or a new age: the end state must come from bone meal only
    floor(S, -9, -2, 9, 8)
    bot = S.bot("Bm", 0.5, 0, 0.5)
    S.fill(-8, -1, 3, 8, -1, 4, "farmland[moisture=7]")
    crops = ["wheat[age=0]", "carrots[age=0]", "potatoes[age=0]", "beetroots[age=0]", "melon_stem[age=0]", "pumpkin_stem[age=0]",
             "torchflower_crop[age=0]", "pitcher_crop[age=0]"]
    for i, c in enumerate(crops):
        S.block(-7 + 2 * i, 0, 3, c)
    S.block(-7, 0, 5, "sweet_berry_bush[age=0]")
    S.block(-7, -1, 5, "grass_block")
    S.block(-5, 0, 5, "jungle_log")
    S.block(-5, 0, 6, "cocoa[age=0,facing=north]")
    # the sweet berry bush cycles (a ripe bush is harvested, not grown) and eats a bone meal per click: refill so the stack
    # never runs out (an empty stack made the late plants' end states depend on the random bone meal use of the others)
    for t in range(1, 263, 30):
        give(S, bot, "hotbar.0", "bone_meal 64", tick=t)
    pts = [(-7 + 2 * i, 0, 3) for i in range(8)] + [(-7, 0, 5), (-5, 0, 6)]
    for k in range(26):
        for j, p in enumerate(pts):
            use_on(S, bot, 3 + k * len(pts) + j, p[0], p[1], p[2], 1)
    for n, p in enumerate(pts):
        # torchflower/pitcher crops grow a random number of stages per bone meal and a stem reaching age 7 by bone meal
        # random-ticks at once (`StemBlock.performBonemeal`: maybe an attached stem and a fruit): their final state is a draw (D1)
        S.watch(bot, None, S.blk(*p), mode="final", known=(KD1 if n in (4, 5, 6, 7) else ""))
        S.watch(bot, None, S.blk(*p), mode="changed", known=KD1)


def l3_block12t_bonemeal_spread(S):
    """BLOCK-12t: bone meal on spreading growables (random layouts, headline `changed` and counts as probes): grass block (plants
    grow on neighbours), moss block (moss carpet/vegetation), a sapling and a brown mushroom on mycelium, glow lichen, nylium
    on netherrack, a sea pickle, a big dripleaf: the target or a neighbour cell changes within 30 clicks."""
    S.rules(**RULES)
    floor(S, -10, -2, 10, 10)
    bot = S.bot("Bs", 0.5, 0, 0.5)
    spec = [("grass_block", ""), ("moss_block", ""), ("mycelium", "brown_mushroom"), ("netherrack", "crimson_nylium"),
            ("dirt", "oak_sapling"), ("stone", "glow_lichen[down=true]"), ("clay", "big_dripleaf[facing=north]")]
    give(S, bot, "hotbar.0", "bone_meal 64")
    for i, (floor_b, top) in enumerate(spec):
        x = -9 + 3 * i
        S.block(x, -1, 4, floor_b if floor_b != "netherrack" else "crimson_nylium")
        if top and top != "crimson_nylium":
            S.block(x, 0, 4, top)
        for t in range(3, 33):
            use_on(S, bot, t + 0 * i, x, -1 if not top or top == "crimson_nylium" else 0, 4)
        S.watch(bot, None, S.blk(x, 0, 4), mode="changed", known=KD1)
        S.watch(bot, None, S.blk(x + 1, 0, 4), mode="changed", known=KD1)


def l3_block12u_composter(S):
    """BLOCK-12u: composter fill and output, every tick: an empty composter takes a pumpkin pie (chance 1.0; a cake stacks to 1) seven times (levels 1..7),
    the 8th item is accepted at level 7 (level 8 after the 20 tick ready delay: 'ready_to_empty' step), a non-compostable
    stick is refused, a full composter refuses, an empty hand takes the bone meal and resets to level 0; a second composter is
    filled by hopper input (an item above it)."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Cp", 0.5, 0, 0.5, yaw=0)
    S.block(0, 0, 3, "composter[level=0]")
    give(S, bot, "hotbar.0", "pumpkin_pie 64")
    give(S, bot, "hotbar.1", "stick")
    t = 3
    for i in range(9):
        use_on(S, bot, t + 2 * i, 0, 0, 3)
    hb(S, bot, 23, 1)
    use_on(S, bot, 25, 0, 0, 3)
    hb(S, bot, 26, 5)
    use_on(S, bot, 50, 0, 0, 3)
    S.block(4, 0, 3, "composter[level=0]")
    S.block(4, 1, 3, "hopper[facing=down]")
    S.cmd("execute positioned {x0} {y0} {z0} run summon item ~4.5 ~2.2 ~3.5 "
          '{Item:{id:"minecraft:pumpkin_pie",count:4},PickupDelay:0s,Motion:[0.0,0.0,0.0]}', tick=3)
    cells(S, bot, [(0, 0, 3), (4, 0, 3)])
    S.watch(bot, None, "slot.36", "slot.37", mode="tick")
    S.watch(bot, "item#1", "present", mode="seq")
    S.watch(bot, None, events=("sound", "level_event"), event_ignore=("pitch", "seed"))


def l3_block12w_harvest_matrix(S):
    """BLOCK-12w: harvest drops by tool, final inventory per stage: a stone pickaxe on iron ore (raw iron), a wooden pickaxe on
    iron ore (nothing), an iron pickaxe on obsidian (nothing), a diamond pickaxe on obsidian (obsidian), a hoe on leaves,
    shears on vines, a sword on cobweb (string), silk touch on ice, glass, stone and a bookshelf, fortune 0 on coal ore. Item
    drops leave with a random velocity (D1): the inventory is compared as final value and the block cell exactly."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Hw", 0.5, 0, 0.5, yaw=0)
    S.cmd("effect give {bot:Hw} minecraft:haste 999 4 true", tick=1)
    tools = ["stone_pickaxe", "wooden_pickaxe", "iron_pickaxe", "diamond_pickaxe", "diamond_hoe", "shears", "iron_sword",
             "diamond_pickaxe[enchantments={silk_touch:1}]", "diamond_pickaxe[enchantments={silk_touch:1}]"]
    for i, tl in enumerate(tools):
        give(S, bot, f"hotbar.{i}", tl)
    stages = [("iron_ore", 0), ("iron_ore", 1), ("obsidian", 2), ("obsidian", 3), ("oak_leaves[persistent=true]", 4),
              ("vine[south=true]", 5), ("cobweb", 6), ("ice", 7), ("bookshelf", 8)]
    X, Y, Z = S.abs(0, 0, 1)
    for i, (blk, slot) in enumerate(stages):
        t = 3 + 24 * i
        S.cmd(f"setblock {X} {Y} {Z} {blk}", tick=t)
        S.at(t + 1, lambda T, s=slot: T.bot(bot).hotbar(s))
        S.at(t + 3, lambda T: T.bot(bot).dig(X, Y, Z, 1, 0))
        S.at(t + 14, lambda T: T.bot(bot).dig(X, Y, Z, 1, 2))
        S.watch(bot, None, S.blk(0, 0, 1), mode="final")
    S.record(bot, "Inventory", mode="final", known=KD1)
    S.watch(bot, None, "slot.0", "slot.1", "slot.2", "slot.3", "slot.4", mode="final", known=KD1)


def _eyeblossom(S):
    floor(S)
    bot = S.bot("Eb", 0.5, 0, 0.5)
    S.block(-3, -1, 4, "grass_block")
    S.block(-3, 0, 4, "closed_eyeblossom")
    S.block(0, -1, 4, "grass_block")
    S.block(0, 0, 4, "open_eyeblossom")
    S.block(3, -1, 4, "grass_block")
    S.block(3, 0, 4, "potted_open_eyeblossom")
    for x in (-3, 0, 3):
        S.watch(bot, None, S.blk(x, 0, 4), mode="shift", shift=60, known=KD1)
        S.watch(bot, None, S.blk(x, 0, 4), mode="final")


def l3_block12y_eyeblossom_night(S):
    """BLOCK-12y: eyeblossoms at night (time 18000, random ticks 3000): the closed plant opens, the open one stays open (final
    state exact, the tick of the change is a random-tick draw: shift 60)."""
    S.rules(difficulty="normal", time=18000, random_tick_speed=3000)
    _eyeblossom(S)


def l3_block12y_eyeblossom_day(S):
    """BLOCK-12y: eyeblossoms in daylight (time 6000, random ticks 3000): the open plant closes, the closed one stays closed
    (final state exact)."""
    S.rules(difficulty="normal", time=6000, random_tick_speed=3000)
    _eyeblossom(S)


# ------------------------------------------------------------------------------------------------------ BLOCK-13
def _frame(S, pre, y, x0, z, w, h, axis_x=True):
    X, _, Z = S.abs(0, 0, 0)
    if axis_x:
        S.cmd(f"{pre}fill {X + x0} {y} {Z + z} {X + x0 + w + 1} {y + h + 1} {Z + z} obsidian", tick=3)
        S.cmd(f"{pre}fill {X + x0 + 1} {y + 1} {Z + z} {X + x0 + w} {y + h} {Z + z} air", tick=3)
    else:
        S.cmd(f"{pre}fill {X + x0} {y} {Z + z} {X + x0} {y + h + 1} {Z + z + w + 1} obsidian", tick=3)
        S.cmd(f"{pre}fill {X + x0} {y + 1} {Z + z + 1} {X + x0} {y + h} {Z + z + w} air", tick=3)


def l3_block13g_nether_ignition(S):
    """BLOCK-13g: ignition inside the Nether dimension, probes: fire placed in a 2x3, a 3x4 and a z-axis frame in the Nether makes
    portal blocks with the right `axis`; a frame with an obstructed interior (stone in it) and an incomplete frame (missing
    corner is allowed, a missing side is not) stay fire; the same 2x3 frame in the End and in the overworld control."""
    S.rules(**RULES)
    S.bot("Ng", 0.5, 0, 0.5)
    X, Y, Z = S.abs(0, 0, 0)
    N = "execute in minecraft:the_nether run "
    NY = 100
    S.setup.append(f"{N}forceload add {X} {Z} {X + 20} {Z + 12}")
    S.cmd(f"{N}fill {X - 1} {NY - 1} {Z - 1} {X + 20} {NY - 1} {Z + 12} stone", tick=2)
    S.cmd(f"{N}fill {X - 1} {NY} {Z - 1} {X + 20} {NY + 6} {Z + 12} air", tick=2)
    _frame(S, N, NY, 0, 2, 2, 3)
    _frame(S, N, NY, 5, 2, 3, 4)
    _frame(S, N, NY, 11, 2, 2, 3, axis_x=False)
    _frame(S, N, NY, 15, 2, 2, 3)
    S.cmd(f"{N}setblock {X + 16} {NY + 1} {Z + 2} stone", tick=4)               # obstruction of the interior
    S.cmd(f"{N}setblock {X + 7} {NY + 4} {Z + 8} stone", tick=4)
    _frame(S, N, NY, 0, 8, 2, 3)
    S.cmd(f"{N}setblock {X + 2} {NY + 2} {Z + 8} air", tick=4)                   # a missing side block
    for x, z in ((1, 2), (6, 2), (11, 3), (16, 2), (1, 8)):
        S.cmd(f"{N}setblock {X + x} {NY + 1} {Z + z} fire", tick=6)
    k = 0
    for x, y, z in ((1, 1, 2), (2, 3, 2), (6, 1, 2), (8, 4, 2), (11, 1, 3), (11, 3, 4), (16, 1, 2), (1, 1, 8)):
        store(S, probe(S, k), 14, f"if block {X + x} {NY + y} {Z + z} minecraft:nether_portal", prefix=N)
        k += 1
    for x, y, z in ((1, 1, 2), (6, 1, 2), (11, 1, 3)):
        store(S, probe(S, k), 14, f"if block {X + x} {NY + y} {Z + z} minecraft:nether_portal[axis=%s]" % ("z" if x == 11 else "x"),
              prefix=N)
        k += 1


def l3_block13h_frames_at_height_limits(S):
    """BLOCK-13h: frames at the build-height limits in the overworld: a frame whose top obsidian is at y=319, one whose bottom
    obsidian is at y=-64, and a frame one block lower/higher as controls; fire in each interior: portal blocks (probes)."""
    S.rules(**RULES)
    S.bot("Hl", 0.5, 0, 0.5)
    X, _, Z = S.abs(0, 0, 0)
    S.setup.append(f"forceload add {X} {Z} {X + 20} {Z + 6}")
    cases = [(0, 319 - 4), (5, -64), (10, 319 - 5), (15, -63)]
    for x0, yb in cases:
        S.cmd(f"fill {X + x0} {yb} {Z + 2} {X + x0 + 3} {yb + 4} {Z + 2} obsidian", tick=3)
        S.cmd(f"fill {X + x0 + 1} {yb + 1} {Z + 2} {X + x0 + 2} {yb + 3} {Z + 2} air", tick=3)
        S.cmd(f"setblock {X + x0 + 1} {yb + 1} {Z + 2} fire", tick=6)
    for k, (x0, yb) in enumerate(cases):
        store(S, probe(S, k), 14, f"if block {X + x0 + 1} {yb + 1} {Z + 2} minecraft:nether_portal")
        store(S, probe(S, k + 4), 14, f"if block {X + x0 + 2} {yb + 3} {Z + 2} minecraft:nether_portal")


def l3_block13i_flint_and_steel_portal(S):
    """BLOCK-13i: the player flint-and-steel path (`BaseFireBlock.isPortal` through `FlintAndSteelItem.useOn`): the bot lights the
    inside of an obsidian frame (portal blocks every tick, durability of the flint), a frame it lights from outside the
    frame's bottom face (fire, no portal) and a fire charge on a second frame; the cells and the hotbar every tick."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Fs", 0.5, 0, 0.5, yaw=0)
    S.fill(-4, 0, 4, -1, 4, 4, "obsidian")
    S.fill(-3, 1, 4, -2, 3, 4, "air")
    S.fill(2, 0, 4, 5, 4, 4, "obsidian")
    S.fill(3, 1, 4, 4, 3, 4, "air")
    give(S, bot, "hotbar.0", "flint_and_steel")
    give(S, bot, "hotbar.1", "fire_charge")
    use_on(S, bot, 4, -3, 0, 4, 1)
    hb(S, bot, 10, 1)
    use_on(S, bot, 12, 3, 0, 4, 1)
    cells(S, bot, [(-3, 1, 4), (-2, 1, 4), (-3, 3, 4), (3, 1, 4), (4, 3, 4)])
    S.watch(bot, None, "slot.36", "slot.37", mode="tick")
    S.watch(bot, None, events=("sound", "level_event", "game_event"), event_ignore=("pitch", "seed"))


# ------------------------------------------------------------------------------------------------------ BLOCK-14
def l3_block14d_jukebox_use(S):
    """BLOCK-14d: jukebox player use, every tick: a disc inserted (has_record), a second disc refused while full, a click with an
    empty hand ejects (the disc item entity), another disc inserted after the eject, a comparator reading the jukebox; the
    hotbar slots and block states every tick."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Jk", 0.5, 0, 0.5, yaw=0)
    S.cmd("setblock %d %d %d jukebox" % S.abs(0, 0, 3), tick=1)
    S.block(1, 0, 3, "comparator[facing=east,mode=compare,powered=false]")
    S.block(2, 0, 3, "redstone_lamp")
    give(S, bot, "hotbar.0", "music_disc_cat")
    give(S, bot, "hotbar.1", "music_disc_13")
    use_on(S, bot, 4, 0, 0, 3)
    hb(S, bot, 7, 1)
    use_on(S, bot, 8, 0, 0, 3)
    hb(S, bot, 11, 5)
    use_on(S, bot, 12, 0, 0, 3)
    hb(S, bot, 16, 1)
    use_on(S, bot, 17, 0, 0, 3)
    cells(S, bot, [(0, 0, 3), (1, 0, 3), (2, 0, 3)])
    S.watch(bot, None, "slot.36", "slot.37", mode="tick")


def l3_block14e_14f_jukebox_eject_events(S):
    """BLOCK-14e/14f: the ejected record item entity and the jukebox sounds and game events: insert (level_event 1010 with the disc
    id, game_event jukebox_play), eject (level_event 1011, game_event jukebox_stop_play), the item entity's stack, position
    (spawn offset above the block) and presence tick; `setblock ... destroy` of a loaded jukebox drops the disc. The random
    drop velocity of the item is not compared (D1)."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Je", 0.5, 0, 0.5, yaw=0)
    S.cmd("setblock %d %d %d jukebox" % S.abs(0, 0, 3), tick=1)
    S.cmd("setblock %d %d %d jukebox[has_record=true]{RecordItem:{id:\"minecraft:music_disc_pigstep\",count:1}}" % S.abs(3, 0, 3), tick=1)
    give(S, bot, "hotbar.0", "music_disc_cat")
    use_on(S, bot, 4, 0, 0, 3)
    hb(S, bot, 8, 5)
    use_on(S, bot, 9, 0, 0, 3)
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~3 ~ ~3 air destroy", tick=14)
    cells(S, bot, [(0, 0, 3), (3, 0, 3)])
    for n in (1, 2):
        S.watch(bot, f"item#{n}", "present", "pos", "meta.DATA_ITEM", mode="seq", known=KD1)
    S.watch(bot, None, events=("level_event", "game_event", "sound"), event_ignore=("pitch", "seed"))


# ------------------------------------------------------------------------------------------------------ BLOCK-15
def l3_block15_spawner_blocks(S):
    """BLOCK-15: spawner, trial spawner and vault block entities. A spawner with SpawnRange 0 (the spawn position is the block
    centre, no draw), Delay 10, two potentials with weights summing to one entry (a pig), MaxNearbyEntities 2: pig presence and
    position every tick (spawn tick, the limit stops it); a second spawner with RequiredPlayerRange 1 (the bot is far: nothing
    spawns); a trial spawner and a vault next to the bot: the block states (`trial_spawner_state`, `vault_state`) every tick
    for 80 ticks. The trial spawner's mob positions are random (D1) and only the state sequence is compared."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Sp", 0.5, 0, 0.5, yaw=0)
    S.block(-4, 0, 4, 'spawner{SpawnData:{entity:{id:"minecraft:pig",NoAI:1b,Silent:1b}},SpawnCount:1,SpawnRange:0s,Delay:10s,'
                      'MinSpawnDelay:20s,MaxSpawnDelay:20s,RequiredPlayerRange:16s,MaxNearbyEntities:2s}')
    S.block(-8, 0, 8, 'spawner{SpawnData:{entity:{id:"minecraft:pig",NoAI:1b}},SpawnCount:1,SpawnRange:0s,Delay:10s,'
                      'MinSpawnDelay:20s,MaxSpawnDelay:20s,RequiredPlayerRange:1s,MaxNearbyEntities:6s}')
    S.block(3, 0, 4, "trial_spawner")
    S.block(6, 0, 4, "vault")
    for n in (1, 2, 3):
        S.watch(bot, f"pig#{n}", "present", "pos", mode="tick", tol=1e-6, known=KD1)
    cells(S, bot, [(3, 0, 4), (6, 0, 4), (-4, 0, 4)])
    S.watch(bot, "zombie#1", "present", mode="ever", known=KD1)


# ------------------------------------------------------------------------------------------------------ BLOCK-18
def l3_block18_fire_lifecycle(S):
    """BLOCK-18: fire support, extinguishing and ticks (deterministic parts, every tick): fire on air above nothing is removed on the
    first neighbour update; fire on netherrack burns forever (no age change effect on the block: state kept); soul fire on soul
    sand stays, soul fire on stone is removed; fire with a water source placed beside it is extinguished by water flowing in;
    fire on a stone with `fire_tick` off (no spread, no burn-out) keeps its age; water poured on fire by a bucket (bot);
    a flint and steel on a netherrack top then punching the fire out (the bot breaks it, level_event 1009)."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Fi", 0.5, 0, 0.5, yaw=0)
    S.block(-6, -1, 4, "netherrack")
    S.block(-4, -1, 4, "stone")
    S.block(-2, -1, 4, "soul_sand")
    S.block(0, -1, 4, "stone")
    S.block(2, -1, 4, "netherrack")
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~-6 ~ ~4 fire[age=0]", tick=3)      # netherrack: burns on
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~-4 ~ ~4 soul_fire", tick=3)        # stone: removed
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~-2 ~ ~4 soul_fire", tick=3)        # soul sand: stays
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~0 ~ ~4 fire[age=5]", tick=3)       # stone, rain-free: burns out/removed by neighbour
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~0 ~ ~5 water", tick=9)             # water beside the fire
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~5 ~ ~4 fire", tick=3)              # fire over air with no support
    give(S, bot, "hotbar.0", "flint_and_steel")
    use_on(S, bot, 4, 2, -1, 4, 1)
    dig(S, bot, 16, 2, 0, 4, face=1, hold=2)
    cells(S, bot, [(-6, 0, 4), (-4, 0, 4), (-2, 0, 4), (0, 0, 4), (5, 0, 4), (2, 0, 4), (0, 0, 5)])
    S.watch(bot, None, events=("level_event", "sound"), event_ignore=("pitch", "seed"))


def l3_probe_powder_snow_replace(S):
    """ITMS-02 probe (B16): a powder snow bucket used on the floor below cells holding a water source, flowing water of level 1/7,
    flowing lava, short grass, a snow layer and air: which cells are replaced (block state of every cell, sounds)."""
    S.rules(**RULES)
    floor(S, -12, -4, 24, 8)
    bot = S.bot("Ps", 0.5, 0, 0.5, yaw=0)
    cells_ = [("water[level=0]", ), ("water[level=1]", ), ("water[level=7]", ), ("lava[level=3]", ), ("short_grass", ), ("snow[layers=2]", ), ("air", ),
              ("water[level=8]", ), ("water[level=11]", ), ("lava[level=8]", )]
    give(S, bot, "hotbar.0", "powder_snow_bucket 1")
    for i, (blk,) in enumerate(cells_):
        x = -9 + 3 * i
        S.block(x, 0, 3, blk)
        # fresh bucket per click
        S.cmd(f"item replace entity {{bot:Ps}} hotbar.0 with powder_snow_bucket", tick=2 + 4 * i)
        use_on(S, bot, 3 + 4 * i, x, -1, 3)
    cells(S, bot, [(-9 + 3 * i, 0, 3) for i in range(len(cells_))])
    S.watch(bot, None, events=("sound",), event_ignore=("pitch", "seed"))


def l3_probe_light_timeline(S):
    """WORLD-13 probe (B9): in a closed 5x5x5 room a torch is placed at tick 3 and removed at tick 8, then glowstone placed at
    tick 14; one probe per tick (4..20) reads whether the light level one block from the torch spot is >= 1 (a `light` predicate)."""
    S.rules(**RULES)
    floor(S)
    S.bot("Lt", 0.5, 0, 0.5)
    S.fill(-3, 0, 14, 3, 6, 20, "stone")
    S.fill(-2, 1, 15, 2, 5, 19, "air")
    S.cmd("setblock %d %d %d minecraft:torch" % S.abs(0, 1, 17), tick=3)
    S.cmd("setblock %d %d %d minecraft:air" % S.abs(0, 1, 17), tick=8)
    S.cmd("setblock %d %d %d minecraft:glowstone" % S.abs(0, 3, 17), tick=14)
    pred = 'if predicate {type:"minecraft:location_check",predicate:{light:{light:{min:1}}}}'
    X, Y, Z = S.abs(1, 1, 17)
    for i, t in enumerate(range(4, 21)):
        pr = probe(S, i)
        store(S, pr, t, pred, prefix=f"execute positioned {X} {Y} {Z} run ")
    n = 17
    for t in (2, 10):
        for k in (1, 5, 9, 13, 14):
            pr = probe(S, n)
            n += 1
            store(S, pr, t, 'if predicate {type:"minecraft:location_check",predicate:{light:{light:{min:%d}}}}' % k,
                  prefix=f"execute positioned {X} {Y} {Z} run ")


def l3_block12w_fortune(S):
    """BLOCK-12w/ENCH-03: fortune on ore and crops: a fortune III pickaxe mines 12 coal ores (each drop is 1..4 coal: fortune draws are D1,
    the minimum of 12 and the final cell states are compared), a fortune III pickaxe on diamond ore, and a fortune 0 pickaxe on
    12 coal ores (exactly 12 coal: no draw)."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Hf", 0.5, 0, 0.5, yaw=0)
    S.cmd("effect give {bot:Hf} minecraft:haste 999 4 true", tick=1)
    give(S, bot, "hotbar.0", "diamond_pickaxe[enchantments={fortune:3}]")
    give(S, bot, "hotbar.1", "diamond_pickaxe")
    for k, (slot, blk) in enumerate(((0, "coal_ore"), (0, "diamond_ore"), (1, "coal_ore"))):
        for j in range(12 if blk == "coal_ore" else 1):
            t = 3 + 120 * k + 8 * j
            x = -6 + j
            z = 2 + k * 2
            X, Y, Z = S.abs(x, 0, z)
            S.cmd(f"setblock {X} {Y} {Z} {blk}", tick=t)
            S.at(t + 1, lambda T, s=slot: T.bot(bot).hotbar(s))
            S.at(t + 2, lambda T, X=X, Y=Y, Z=Z: (T.bot(bot).look_at(X + 0.5, Y + 0.5, Z + 0.5), T.bot(bot).dig(X, Y, Z, 1, 0)))
            S.at(t + 6, lambda T, X=X, Y=Y, Z=Z: T.bot(bot).dig(X, Y, Z, 1, 2))
            S.watch(bot, None, S.blk(x, 0, z), mode="final")
    S.record(bot, "Inventory", mode="final", known=KD1)


WOODS = ("oak", "spruce", "birch", "jungle", "acacia", "dark_oak", "mangrove", "cherry", "pale_oak", "bamboo", "crimson", "warped")


def l3_blks12_wood_variants(S):
    """BLKS-12: wood-type variant blocks of all 12 wood types used by two bots: doors (both halves, clicked open then closed),
    trapdoors and fence gates (clicked open), a boat of each overworld wood type floating on a pool 4 blocks apart (position at rest), and
    bamboo mosaic stairs/slab placed by the bot (stairs facing from the placer, slab double on slab). Block states of every cell
    per tick."""
    S.rules(**RULES)
    floor(S, -9, -2, 9, 12)
    a = S.bot("Wa", -3.5, 0, 5.5, yaw=0)
    b = S.bot("Wb", 2.5, 0, 5.5, yaw=0)
    cells_ = []
    for i, w in enumerate(WOODS):
        x = -6 + i
        bot = a if x < 0 else b
        S.block(x, 0, 3, f"{w}_door[half=lower,facing=south,open=false,hinge=left,powered=false]")
        S.block(x, 1, 3, f"{w}_door[half=upper,facing=south,open=false,hinge=left,powered=false]")
        S.block(x, 0, 8, f"{w}_trapdoor[half=bottom,facing=north,open=false,powered=false]")
        S.block(x, 0, 9, f"{w}_fence_gate[facing=south,open=false,powered=false,in_wall=false]")
        S.block(x, 0, 6, f"{w}_sign[rotation=4,waterlogged=false]")
        S.block(x, 3, 6, f"{w}_hanging_sign[attached=false,rotation=4,waterlogged=false]")
        S.block(x, 0, 7, f"{w}_wall_sign[facing=south,waterlogged=false]")
        for (yy, zz) in ((0, 3), (1, 3), (0, 8), (0, 9), (0, 6), (3, 6), (0, 7)):
            cells_.append(S.blk(x, yy, zz))
        for k, (zz, face) in enumerate(((3, 3), (8, 1), (9, 3))):
            use_on(S, bot, 4 + 2 * i + 30 * k, x, 0, zz, face)
    S.watch(a, None, *cells_)
    S.fill(-8, -2, 10, 8, -2, 24, "stone")
    S.fill(-8, -1, 10, 8, -1, 24, "water")
    for i, w in enumerate(("oak", "spruce", "birch", "jungle", "acacia", "dark_oak", "mangrove", "cherry", "pale_oak", "bamboo")):
        e = S.summon(f"{w}_{'raft' if w == 'bamboo' else 'boat'}", -6.5 + 4 * (i % 4), -0.5, 12.5 + 3 * (i // 4), "NoGravity:0b")
        S.record(e, "Pos", mode="final", tol=1e-3)
    for i in range(3):                     # overlapping boats push each other apart (`AbstractBoat.tick` push)
        e = S.summon("oak_boat", -1.5 + i * 0.9, -0.5, 22.5, "NoGravity:0b")
        S.record(e, "Pos", mode="final", tol=1e-3)
    give(S, a, "hotbar.0", "bamboo_mosaic_stairs")
    give(S, a, "hotbar.1", "bamboo_mosaic_slab 2")
    S.block(-8, 0, 5, "bamboo_mosaic_slab[type=bottom]")
    hb(S, a, 94, 0)
    use_on(S, a, 96, -7, -1, 5, 1)
    hb(S, a, 98, 1)
    use_on(S, a, 100, -8, 0, 5, 1)
    S.watch(a, None, S.blk(-7, 0, 5), S.blk(-8, 0, 5))


def l3_blks12_leaves(S):
    """BLKS-12: leaves decay distance and persistence: an oak log with a row of 8 leaves (default distance 7) beside it: every
    neighbour update lowers the distance (1..6, the 7th and 8th stay 7), a persistent leaf and a leaf placed by the bot
    (persistent) stay; then the log is removed (distances rise again; decay of the non-persistent leaves at random ticks 3000 is a
    draw: D1, the persistent ones and the cell states up to the removal compare exactly). Block states per tick."""
    S.rules(**{**RULES, "random_tick_speed": 3000})
    floor(S)
    bot = S.bot("Lv", 0.5, 0, 0.5, yaw=0)
    S.block(-5, 0, 3, "oak_log[axis=y]")
    for i in range(8):
        S.block(-4 + i, 0, 3, "oak_leaves[distance=7,persistent=false]")
    S.block(-5, 0, 5, "oak_leaves[distance=7,persistent=true]")
    give(S, bot, "hotbar.0", "oak_leaves 2")
    hb(S, bot, 3, 0)
    use_on(S, bot, 5, 3, -1, 5, 1)
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~-5 ~ ~3 air", tick=12)
    pts = [(-4 + i, 0, 3) for i in range(8)] + [(-5, 0, 5), (3, 0, 5)]
    for n, pt in enumerate(pts[:8]):
        # the 7th/8th leaves have distance 7 and decay at random ticks (D1)
        S.watch(bot, None, S.blk(*pt), mode="tick", window=(1, 12), known=(KD1 if n >= 6 else ""))
        S.watch(bot, None, S.blk(*pt), mode="tick", window=(0, 0),
                known="D60: spawn-time block states reach the vanilla bot as block updates (the pre-update leaf), Pumpkin sends the settled state in the chunk")
    for pt in pts[8:]:
        S.watch(bot, None, S.blk(*pt), mode="tick", window=(1, 60))
        S.watch(bot, None, S.blk(*pt), mode="tick", window=(0, 0),
                known="D60: spawn-time block states reach the vanilla bot as block updates (the pre-update leaf), Pumpkin sends the settled state in the chunk")
    for pt in pts[:8]:
        S.watch(bot, None, S.blk(*pt), mode="changed", known=KD1)


def l3_block09_block_entity_updates(S):
    """BLOCK-09: network updates of block entities (`block_entity_data` packets with the update NBT) and ticking: `data merge block`
    on a sign (text, colour, wax), a banner (patterns), a command block, a spawner, a lectern (book, page), a skull (profile) and
    a decorated pot; a furnace smelting 3 raw iron (progress and the lit state per tick), a campfire cooking a steak (the item
    and the cooking time), a brewing stand brewing a potion (the brew time) and a hopper moving an item into a chest every 8
    ticks. Block states per tick and the update packets (position, type, NBT) of the observing bot."""
    S.rules(**RULES)
    floor(S, -9, -2, 9, 12)
    bot = S.bot("Bu", 0.5, 0, 0.5, yaw=0)
    spec = [("oak_sign[rotation=4]", '{front_text:{messages:[\'"a"\',\'"b"\',\'""\',\'""\'],color:"red"},is_waxed:1b}'),
            ("white_banner[rotation=2]", '{patterns:[{pattern:"minecraft:stripe_top",color:"red"}]}'),
            ("command_block[facing=north]", '{Command:"say hi",auto:1b}'),
            ("spawner", '{SpawnCount:3s,MaxNearbyEntities:9s}'),
            ("lectern[facing=north,has_book=true]", '{Page:2}'),
            ("player_head[rotation=3]", '{profile:{name:"Notch"}}'),
            ("decorated_pot", '{sherds:{back:{id:"minecraft:brick"},left:{id:"minecraft:angler_pottery_sherd"},right:{id:"minecraft:arms_up_pottery_sherd"},front:{id:"minecraft:brick"}}}')]
    for i, (blk, nbt) in enumerate(spec):
        x = -8 + 2 * i
        S.block(x, 0, 3, blk)
        X, Y, Z = S.abs(x, 0, 3)
        S.cmd(f"data merge block {X} {Y} {Z} {nbt}", tick=4 + 2 * i)
        S.watch(bot, None, S.blk(x, 0, 3), window=(1, 90))
    S.block(-6, 0, 6, 'furnace[facing=north,lit=false]{Items:[{Slot:0b,id:"minecraft:raw_iron",count:3},{Slot:1b,id:"minecraft:coal",count:1}]}')
    S.block(-4, 0, 6, 'campfire[lit=true,facing=north]{Items:[{Slot:0b,id:"minecraft:beef",count:1}]}')
    S.block(-2, 0, 6, 'brewing_stand{Items:[{Slot:0b,id:"minecraft:potion",count:1},{Slot:3b,id:"minecraft:nether_wart",count:1}],Fuel:20b}')
    S.block(2, 1, 6, "hopper[facing=down]{Items:[{Slot:0b,id:\"minecraft:apple\",count:3}]}")
    S.block(2, 0, 6, "chest[facing=north]")
    for x in (-6, -4, -2, 2):
        S.watch(bot, None, S.blk(x, 0, 6), window=(1, 90))
    S.watch(bot, None, S.blk(2, 1, 6), window=(1, 90))
    # the update packets are compared by tick, position and type (the tag's form differs in places: D72); the content of the
    # block entities is compared with `data get` probes below
    S.watch(bot, None, events=("block_entity_data",), event_ignore=("pitch", "seed"), event_shift=1,
            event_known=[("\"type\": 9", "D1: a spawner's update tag is re-sent on every delay roll (the Delay draw and its timing are random) by vanilla"),
                         ("pumpkin at tick 1:", "D72: the initial update tag of a block entity set at scenario setup arrives as a separate packet at tick 1 (vanilla: inside the chunk packet at tick 0)")])
    checks = [(-8, '{front_text:{color:"red"},is_waxed:1b}'), (-6, '{patterns:[{pattern:"minecraft:stripe_top",color:"red"}]}'),
              (-4, '{Command:"say hi",auto:1b}'), (-2, '{SpawnCount:3s,MaxNearbyEntities:9s}'), (0, '{Page:2}'),
              (2, '{profile:{name:"Notch"}}')]
    for k, (x, snippet) in enumerate(checks):
        X, Y, Z = S.abs(x, 0, 3)
        pr = S.summon("zombie", -6.5 + k, 0, 14.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Invulnerable:1b")
        S.cmd(f"execute store success entity {L.hyphen(pr.uuid)} AbsorptionAmount float 1 if data block {X} {Y} {Z} {snippet}", tick=70)
        S.record(pr, "AbsorptionAmount", mode="final")


SCENARIOS = [
    ("l3_block02_use_and_place", l3_block02_use_and_place, 70),
    ("l3_block03_break_drops", l3_block03_break_drops, 60),
    ("l3_block04m_shape_audit", l3_block04m_shape_audit, 20),
    ("l3_block06c_nether_lava_speed", l3_block06c_nether_lava_speed, 110),
    ("l3_block06e_water_conversion_on", l3_block06e_water_conversion_on, 40),
    ("l3_block06e_water_conversion_off", l3_block06e_water_conversion_off, 40),
    ("l3_block06e_lava_conversion_on", l3_block06e_lava_conversion_on, 100),
    ("l3_block06e_lava_conversion_off", l3_block06e_lava_conversion_off, 100),
    ("l3_block06l_coral_dry", l3_block06l_coral_dry, 115),
    ("probe_coral_block_schedule", probe_coral_block_schedule, 130),
    ("l3_block06q_dripstone_cauldron_water", l3_block06q_dripstone_cauldron_water, 600),
    ("l3_block06r_waterlogged_dripstone", l3_block06r_waterlogged_dripstone, 30),
    ("l3_block08_anvil_falling_damage", l3_block08_anvil_falling_damage, 40),
    ("l3_probe_powder_snow_replace", l3_probe_powder_snow_replace, 60),
    ("l3_probe_light_timeline", l3_probe_light_timeline, 24),
    ("l3_block08l_dragon_egg", l3_block08l_dragon_egg, 30),
    ("l3_block11k_piston_entities", l3_block11k_piston_entities, 30),
    ("l3_block12s_azalea_trees", l3_block12s_azalea_trees, 50),
    ("l3_block12t_bonemeal_crops", l3_block12t_bonemeal_crops, 275),
    ("l3_block12t_bonemeal_spread", l3_block12t_bonemeal_spread, 40),
    ("l3_block12u_composter", l3_block12u_composter, 60),
    ("l3_block12w_harvest_matrix", l3_block12w_harvest_matrix, 230),
    ("l3_block12w_fortune", l3_block12w_fortune, 380),
    ("l3_blks12_wood_variants", l3_blks12_wood_variants, 110),
    ("l3_blks12_leaves", l3_blks12_leaves, 60),
    ("l3_block09_block_entity_updates", l3_block09_block_entity_updates, 90),
    ("l3_block12y_eyeblossom_night", l3_block12y_eyeblossom_night, 100),
    ("l3_block12y_eyeblossom_day", l3_block12y_eyeblossom_day, 100),
    ("l3_block13g_nether_ignition", l3_block13g_nether_ignition, 20),
    ("l3_block13h_frames_at_height_limits", l3_block13h_frames_at_height_limits, 20),
    ("l3_block13i_flint_and_steel_portal", l3_block13i_flint_and_steel_portal, 30),
    ("l3_block14d_jukebox_use", l3_block14d_jukebox_use, 30),
    ("l3_block14e_14f_jukebox_eject_events", l3_block14e_14f_jukebox_eject_events, 30),
    ("l3_block15_spawner_blocks", l3_block15_spawner_blocks, 90),
    ("l3_block18_fire_lifecycle", l3_block18_fire_lifecycle, 30),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
