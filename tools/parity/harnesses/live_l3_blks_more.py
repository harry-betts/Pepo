"""Live L3 block-mechanics traces (vanilla 26.3 server vs Pumpkin, bots) for the BLKS rows that had no naming scenario:
doors / trapdoors / fence gates by hand and by redstone (BLKS-01), beehives and nests (BLKS-06), amethyst and dripstone
(BLKS-09), snow, ice and powder snow (BLKS-10), plants (BLKS-11), dye interactions (BLKS-13), fluid interactions (BLKS-17),
block entity blocks (BLKS-18), heads and eggs (BLKS-19). Scenario DSL as `live_l3_items.py` (`tools/parity/live_lib.py`);
`LIVE_ONLY=<name,...>`, `LIVE_TICKS=n`, `LIVE_DUMP_EVENTS=<name,...>`."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "bot"))
from proto import W  # noqa: E402

NAME = "live_l3_blks_more"
AREA = "L3 block traces: doors, hives, amethyst/dripstone, snow/ice, plants, dyes, fluids, block entities (live, bot)"

RULES = dict(difficulty="normal", time=6000, players_sleeping_percentage=100)
EV = ("sound", "level_event", "block_event", "game_event")
EV_IGN = ("pitch", "seed", "pos")
D1 = "D1: random draw"
D46 = ("D46: block-break level events (2001) of neighbouring scenarios: vanilla sends them to players within 64 blocks, Pumpkin's chunk "
       "broadcast reaches the whole view distance (performance/view distance deviation)")


def _name(S, bot):
    return bot.label[:-len(str(S.idx))]


def give(S, bot, slot, item, tick=1):
    S.cmd(f"item replace entity {{bot:{_name(S, bot)}}} {slot} with {item}", tick=tick)


def U(h):
    return L.hyphen(h.uuid)


def floor(S, x0=-24, z0=-8, x1=24, z1=12):
    S.extent = (-32, -32, 32, 32)
    S.fill(x0, -1, z0, x1, -1, z1, "stone")
    S.fill(x0, 0, z0, x1, 8, z1, "air")      # the natural vegetation differs between the two worlds (D3): clear it


def use_on(S, bot, tick, x, y, z, face=1, cursor=(0.5, 0.5, 0.5)):
    X, Y, Z = S.abs(x, y, z)
    S.at(tick, lambda T: (T.bot(bot).look_at(X + 0.5, Y + 0.5, Z + 0.5), T.bot(bot).use_item_on(X, Y, Z, face, cursor=cursor)))


def stand(S, bot, tick, x, z):
    """The bot (client authoritative) moves to scenario-relative (x, z) before `tick`."""
    X, Y, Z = S.abs(x, 0, z)
    S.at(tick, lambda T: T.bot(bot).move(x=X, y=Y, z=Z, on_ground=True))


def tp_to(S, name, tick, x, z):
    """A console `tp` of bot `name` to scenario-relative (x, z) at `tick` (a client move through placed blocks is "moved wrongly")."""
    S.cmd("execute positioned {x0} {y0} {z0} run tp {bot:%s} ~%s ~ ~%s" % (name, x, z), tick=tick)


def cmd_at(S, tick, text):
    """A console command at `tick` with scenario-relative `~` coordinates (relative to the scenario origin)."""
    S.cmd("execute positioned {x0} {y0} {z0} run " + text, tick=tick)


# ------------------------------------------------------------------------------------------------ BLKS-01
def blks01_doors_hand_and_power(S):
    """BLKS-01: doors, trapdoors and fence gates by hand and by redstone. A bot right-clicks an oak door, an iron door (refuses),
    a copper door, an oak trapdoor, an iron trapdoor (refuses), a copper trapdoor and an oak fence gate (open, then close again
    10 ticks later); redstone blocks open and close an oak door, an iron door, a trapdoor and a gate (power is removed 12 ticks
    later); a pair of oak doors with mirrored hinges is powered together; a waterlogged oak trapdoor keeps its water when
    opened. Every block cell (both door halves) is compared per tick with the sound / level_event packets (pitch ignored)."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Bd", 0.5, 0, 0.5, yaw=0)
    cells = []

    def door(x, kind, hinge="left", z=4):
        S.block(x, 0, z, f"{kind}_door[half=lower,facing=south,hinge={hinge},open=false,powered=false]")
        S.block(x, 1, z, f"{kind}_door[half=upper,facing=south,hinge={hinge},open=false,powered=false]")
        cells.extend([S.blk(x, 0, z), S.blk(x, 1, z)])

    def single(x, state, z=4):
        S.block(x, 0, z, state)
        cells.append(S.blk(x, 0, z))

    hand = [(-10, "oak"), (-8, "iron"), (-6, "copper")]
    for x, kind in hand:
        door(x, kind)
    single(-4, "oak_trapdoor[facing=south,half=bottom,open=false,powered=false,waterlogged=false]")
    single(-2, "iron_trapdoor[facing=south,half=bottom,open=false,powered=false,waterlogged=false]")
    single(0, "copper_trapdoor[facing=south,half=bottom,open=false,powered=false,waterlogged=false]")
    single(2, "oak_fence_gate[facing=south,open=false,powered=false,in_wall=false]")
    single(4, "oak_trapdoor[facing=south,half=bottom,open=false,powered=false,waterlogged=true]")
    for k, x in enumerate((-10, -8, -6, -4, -2, 0, 2, 4)):
        stand(S, bot, 2 + 2 * k, x + 0.5, 2.0)
        use_on(S, bot, 3 + 2 * k, x, 0, 4, 3)
        stand(S, bot, 24 + 2 * k, x + 0.5, 2.0)
        use_on(S, bot, 25 + 2 * k, x, 0, 4, 3)
    # redstone: row at z = 8, a redstone block beside each (south of it) powers it for 12 ticks
    door(-10, "oak", z=8)
    door(-8, "iron", z=8)
    single(-4, "oak_trapdoor[facing=south,half=bottom,open=false,powered=false,waterlogged=false]", z=8)
    single(-2, "iron_trapdoor[facing=south,half=bottom,open=false,powered=false,waterlogged=false]", z=8)
    single(2, "oak_fence_gate[facing=south,open=false,powered=false,in_wall=false]", z=8)
    for x in (-10, -8, -4, -2, 2):
        cmd_at(S, 50, f"setblock ~{x} ~ ~9 redstone_block")
        cmd_at(S, 62, f"setblock ~{x} ~ ~9 air")
    # a pair of doors powered together
    door(8, "oak", "left", z=8)
    door(9, "oak", "right", z=8)
    cmd_at(S, 50, "setblock ~8 ~ ~9 redstone_block")
    cmd_at(S, 62, "setblock ~8 ~ ~9 air")
    S.watch(bot, None, *cells, events=EV, event_ignore=EV_IGN,
            event_known=(('"event": 2001', D46),
                         ('"entity.generic.splash"', "D58: a naturally spawned entity of the shared vanilla world (a mineshaft minecart of the arena's chunks) splashes in water near the observer")))
    S.record(bot, "Inventory", mode="final")


def blks01_copper_and_sides(S):
    """BLKS-01: every copper door and trapdoor variant (four oxidation stages, waxed and unwaxed) opened and closed by a bot's
    hand and then by a redstone block; an oak door clicked on its upper half; a fence gate clicked from its facing side and from
    the opposite side (the facing flips to the player's direction) and a fence gate between walls. Block cells per tick with
    the sound / level_event packets (pitch ignored)."""
    S.rules(**dict(RULES, random_tick_speed=0))
    floor(S)
    bot = S.bot("Bc", 0.5, 0, 0.5, yaw=0)
    cells = []
    names = [w + s + "copper" for w in ("", "waxed_") for s in ("", "exposed_", "weathered_", "oxidized_")]
    for i, n in enumerate(names):
        x = -16 + 2 * i
        S.block(x, 0, 4, f"{n}_door[half=lower,facing=south]")
        S.block(x, 1, 4, f"{n}_door[half=upper,facing=south]")
        S.block(x, 0, 8, f"{n}_trapdoor[facing=south,half=bottom]")
        cells.extend([S.blk(x, 0, 4), S.blk(x, 1, 4), S.blk(x, 0, 8)])
    t = 2
    for z in (4, 8):
        for i in range(len(names)):
            x = -16 + 2 * i
            tp_to(S, "Bc", t, x + 0.5, z - 1.5)
            use_on(S, bot, t + 1, x, 0, z, 2)
            use_on(S, bot, t + 3, x, 0, z, 2)
            t += 5
    # redstone: a block south of each door / trapdoor for 6 ticks
    tp_to(S, "Bc", t, 0.5, 0.5)
    for i in range(len(names)):
        x = -16 + 2 * i
        for z in (4, 8):
            cmd_at(S, t + 2, f"setblock ~{x} ~ ~{z + 1} redstone_block")
            cmd_at(S, t + 8, f"setblock ~{x} ~ ~{z + 1} air")
    t += 12
    # upper half click
    S.block(2, 0, 4, "oak_door[half=lower,facing=south]")
    S.block(2, 1, 4, "oak_door[half=upper,facing=south]")
    cells.extend([S.blk(2, 0, 4), S.blk(2, 1, 4)])
    tp_to(S, "Bc", t, 2.5, 2.5)
    use_on(S, bot, t + 1, 2, 1, 4, 2)
    use_on(S, bot, t + 3, 2, 1, 4, 2)
    t += 5
    # gates: from the south side looking north (yaw 180) of a south-facing gate: facing flips to north; then from the north
    S.block(6, 0, 4, "oak_fence_gate[facing=south]")
    S.block(10, 0, 4, "oak_fence_gate[facing=south]")
    S.block(9, 0, 4, "cobblestone_wall")
    S.block(11, 0, 4, "cobblestone_wall")
    cells.extend([S.blk(6, 0, 4), S.blk(9, 0, 4), S.blk(10, 0, 4), S.blk(11, 0, 4)])
    for x in (6, 10):
        for z, face in ((6.5, 3), (2.5, 2)):
            tp_to(S, "Bc", t, x + 0.5, z)
            use_on(S, bot, t + 1, x, 0, 4, face)
            use_on(S, bot, t + 3, x, 0, 4, face)
            t += 5
    S.watch(bot, None, *cells, events=EV, event_ignore=EV_IGN, event_known=('"event": 2001', D46))
    return t + 5


# ------------------------------------------------------------------------------------------------ BLKS-13
def blks13_dyed_placement(S):
    """BLKS-13: dyed and coloured blocks placed by a bot standing at the centre of a cross and clicking the floor top of the four
    neighbours 3 blocks away in turn (so the bot's yaw is north, east, south and west): red, white and cyan glazed terracotta
    (facing = opposite of the player's horizontal direction), a blue shulker box (facing = clicked face: up), a standing red
    banner (rotation from the yaw), red wool, a light blue carpet and a candle (four clicks on the same cell give 4 candles,
    then flint and steel lights it). Block cells per tick, the sound / level_event packets (pitch ignored) and the inventory."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Bg", -20.5, 0, 2.5, yaw=0)
    items = ["red_glazed_terracotta 4", "white_glazed_terracotta 4", "cyan_glazed_terracotta 4", "blue_shulker_box 4", "red_banner 4",
             "red_wool 4", "light_blue_carpet 4"]
    for i, it in enumerate(items):
        give(S, bot, f"hotbar.{i}", it)
    give(S, bot, "hotbar.7", "candle 8")
    give(S, bot, "hotbar.8", "flint_and_steel")
    cells = []
    t = 3
    dirs = [(0, -3), (3, 0), (0, 3), (-3, 0)]
    for i in range(7):
        cx = -20 + 6 * i
        tp_to(S, "Bg", t - 2, cx + 0.5, 2.5)
        S.at(t - 1, lambda T, i=i: T.bot(bot).hotbar(i))
        for dx, dz in dirs:
            use_on(S, bot, t, cx + dx, -1, 2 + dz, 1)
            cells.append(S.blk(cx + dx, 0, 2 + dz))
            t += 2
    # candles: four clicks on the same cell (the second to fourth click on the placed candle's top)
    cx = -20 + 6 * 7
    tp_to(S, "Bg", t - 2, cx + 0.5, 2.5)
    S.at(t - 1, lambda T: T.bot(bot).hotbar(7))
    use_on(S, bot, t, cx, -1, 4, 1)
    for k in range(3):
        use_on(S, bot, t + 2 + 2 * k, cx, 0, 4, 1)
    cells.append(S.blk(cx, 0, 4))
    S.at(t + 8, lambda T: T.bot(bot).hotbar(8))
    use_on(S, bot, t + 9, cx, 0, 4, 1)
    S.watch(bot, None, *cells, "slot.36", "slot.37", "slot.38", "slot.39", "slot.40", "slot.41", "slot.42", "slot.43", "slot.44",
            events=EV, event_ignore=EV_IGN, event_known=('"event": 2001', D46))
    S.record(bot, "Inventory", mode="final")


def region(x0, y0, z0, x1, y1, z1):
    return [(x, y, z) for x in range(x0, x1 + 1) for y in range(y0, y1 + 1) for z in range(z0, z1 + 1)]


# ------------------------------------------------------------------------------------------------ BLKS-17
def blks17_fluid_products(S):
    """BLKS-17: fluid-block interactions, each experiment in its own closed stone box (no free spreading), driven by commands at fixed
    ticks, every cell compared per tick: water onto a lava source (obsidian), a water source next to flowing lava (cobblestone),
    lava flowing next to blue ice over soul soil (basalt), concrete powder beside water (solidifies), a sponge in a water
    box (absorbs, becomes a wet sponge; the box refills), a bubble column over soul sand (up) and over magma (down) with
    water above, kelp and seagrass in water (the water stays) and a conduit in water. Block cells per tick and the sound /
    level_event packets (pitch ignored)."""
    S.rules(**RULES)
    floor(S, -24, -8, 24, 12)
    bot = S.bot("Bf", 0.5, 0, -4.5, yaw=0)
    cells = []

    def box(x0, z0, x1, z1, y1, y0=0):
        """A stone shell around the interior (x0..x1, y0..y1, z0..z1), interior air; returns the interior cells."""
        S.fill(x0 - 1, y0 - 1, z0 - 1, x1 + 1, y1 + 1, z1 + 1, "stone")
        S.fill(x0, y0, z0, x1, y1, z1, "air")
        cs = [(x, y, z) for x in range(x0, x1 + 1) for y in range(y0, y1 + 1) for z in range(z0, z1 + 1)]
        cells.extend(S.blk(*c) for c in cs)

    box(-22, 2, -22, 2, 1)
    S.block(-22, 0, 2, "lava")
    cmd_at(S, 4, "setblock ~-22 ~1 ~2 water")
    box(-19, 2, -17, 2, 0)
    S.block(-19, 0, 2, "lava")
    cmd_at(S, 4, "setblock ~-17 ~0 ~2 water")
    box(-14, 2, -14, 4, 1)
    S.block(-14, -1, 3, "soul_soil")
    S.block(-14, 0, 2, "lava")
    S.block(-14, 0, 4, "blue_ice")
    cmd_at(S, 4, "setblock ~-14 ~0 ~3 lava")
    box(-10, 2, -9, 2, 0)
    S.block(-10, 0, 2, "red_concrete_powder")
    cmd_at(S, 4, "setblock ~-9 ~0 ~2 water")
    box(-5, 2, -1, 6, 2)
    S.fill(-5, 0, 2, -1, 1, 6, "water")
    cmd_at(S, 4, "setblock ~-3 ~2 ~4 sponge")
    box(3, 2, 3, 2, 3)
    S.block(3, -1, 2, "soul_sand")
    S.fill(3, 0, 2, 3, 3, 2, "water")
    box(6, 2, 6, 2, 3)
    S.block(6, -1, 2, "magma_block")
    S.fill(6, 0, 2, 6, 3, 2, "water")
    box(9, 2, 9, 2, 3)
    S.fill(9, 0, 2, 9, 3, 2, "water")
    S.block(9, 0, 2, "kelp[age=25]")  # full age: random-tick growth is a draw of its own
    box(12, 2, 12, 2, 2)
    S.fill(12, 0, 2, 12, 2, 2, "water")
    S.block(12, 0, 2, "seagrass")
    box(15, 2, 17, 4, 2)
    S.fill(15, 0, 2, 17, 2, 4, "water")
    cmd_at(S, 4, "setblock ~16 ~1 ~3 conduit[waterlogged=true]")
    S.watch(bot, None, *cells, events=EV, event_ignore=EV_IGN, event_known=('"event": 2001', D46))



def blks17_waterlogging(S):
    """BLKS-17: waterlogging transitions by a player and by a piston, each case in its own closed stone box: a bot places an oak slab
    into a water source (clicking the wall: the slab is waterlogged), uses a water bucket on a dry slab (waterlogged), an empty bucket
    on a waterlogged slab (water bucket, slab dry), places a second slab on a waterlogged bottom slab (double slab, dry), a piston
    pushes a waterlogged slab and a stone block into a water source cell (the pushed slab arrives dry, the water is replaced).
    Block cells per tick, hotbar slots and the sound / level_event packets."""
    S.rules(**RULES)
    floor(S, -24, -8, 24, 12)
    cells = []

    def box(x0, z0, x1, z1, y1, y0=0):
        S.fill(x0 - 1, y0 - 1, z0 - 1, x1 + 1, y1 + 1, z1 + 1, "stone")
        S.fill(x0, y0, z0, x1, y1, z1, "air")
        cells.extend(S.blk(x, y, z) for x in range(x0, x1 + 1) for y in range(y0, y1 + 1) for z in range(z0, z1 + 1))

    def look_use(S, bot, tick, x, y, z):
        X, Y, Z = S.abs(x, y, z)
        S.at(tick, lambda T: (T.bot(bot).look_at(X + 0.5, Y + 0.5, Z + 0.5), T.bot(bot).use_item()))

    # A: a slab placed into a water source (the wall cell west of the source is clicked on its east face)
    box(-20, 2, -20, 2, 1)
    S.block(-20, 0, 2, "water")
    ba = S.bot("Wa", -19.5, 0, -2.5)
    give(S, ba, "hotbar.0", "oak_slab")
    S.at(3, lambda T: T.bot(ba).hotbar(0))
    use_on(S, ba, 5, -21, 0, 2, 5)
    # B: a water bucket used on a dry slab (the bot stands inside the box next to the slab: no wall in the line of sight)
    box(-17, 2, -16, 2, 3)
    S.block(-16, 0, 2, "oak_slab[type=bottom,waterlogged=false]")
    # the bot hovers (client positions, no gravity step on either server) above the slab cell: the water of the waterlogged slab
    # spreads sideways only, so no bot is ever in water and no player swim / splash sound is produced
    bb = S.bot("Wb", -15.5, 1.0, 2.5, pitch=90)
    give(S, bb, "hotbar.0", "water_bucket")
    S.at(3, lambda T: T.bot(bb).hotbar(0))
    look_use(S, bb, 5, -16, 0, 2)
    # C: an empty bucket on a waterlogged slab
    box(-13, 2, -12, 2, 3)
    S.block(-12, 0, 2, "oak_slab[type=bottom,waterlogged=true]")
    bc = S.bot("Wc", -11.5, 1.0, 2.5, pitch=90)
    give(S, bc, "hotbar.0", "bucket")
    S.at(3, lambda T: T.bot(bc).hotbar(0))
    look_use(S, bc, 14, -12, 0, 2)
    # D: a second slab on a waterlogged bottom slab (double slab)
    box(-8, 2, -8, 2, 1)
    S.block(-8, 0, 2, "oak_slab[type=bottom,waterlogged=true]")
    bd = S.bot("Wd", -7.5, 0, -2.5)
    give(S, bd, "hotbar.0", "oak_slab")
    S.at(3, lambda T: T.bot(bd).hotbar(0))
    use_on(S, bd, 5, -8, 0, 2, 1)
    # E: a piston pushes a waterlogged slab and a stone block into water
    box(-4, 2, 0, 2, 1)
    S.block(-4, 0, 2, "piston[facing=east,extended=false]")
    S.block(-3, 0, 2, "oak_slab[type=bottom,waterlogged=true]")
    S.block(-2, 0, 2, "water")
    S.block(-4, 1, 2, "air")
    cmd_at(S, 5, "setblock ~-4 ~1 ~2 redstone_block")
    box(3, 2, 7, 2, 1)
    S.block(3, 0, 2, "piston[facing=east,extended=false]")
    S.block(4, 0, 2, "stone")
    S.block(5, 0, 2, "water")
    cmd_at(S, 5, "setblock ~3 ~1 ~2 redstone_block")
    S.watch(ba, None, *cells, "slot.36", events=EV, event_ignore=EV_IGN, event_known=[('"event": 2001', D46)])
    for b in (bb, bc, bd):
        S.watch(b, None, "slot.36", events=EV, event_ignore=EV_IGN, event_known=[('"event": 2001', D46)])


# ------------------------------------------------------------------------------------------------ BLKS-06
def blks17_bubble_column_entities(S):
    """BLKS-17 (bubble columns, entities): item entities, an armor stand, an empty oak boat and a minecart are dropped into a bubble column
    over soul sand (drag up) and one over magma (drag down), each column in its own closed stone shaft with a 6 deep water column, plus
    a control item in plain water. Pos and Motion of every entity per tick (tolerance 1e-6) and the column cells (the column keeps
    its `drag` state). A bot stands outside every shaft (no player is ever in water)."""
    # no random ticks: vanilla freezes the top water cell of a shaft at a random tick (tickPrecipitation, D1)
    S.rules(**dict(RULES, random_tick_speed=0))
    floor(S, -24, -8, 24, 14)
    bot = S.bot("Bb", 0.5, 0, -4.5, yaw=0)
    cells = []
    kinds = (("item", 'Item:{id:"minecraft:stick",count:1},PickupDelay:32767s'), ("armor_stand", "NoBasePlate:1b"),
             ("oak_boat", ""), ("item", 'Item:{id:"minecraft:cobblestone",count:3},PickupDelay:32767s'))
    for col, floor_block in enumerate(("soul_sand", "magma_block", "stone")):
        for k, (etype, extra) in enumerate(kinds):
            x = -20 + col * 14 + k * 3
            S.fill(x - 1, -1, 1, x + 1, 9, 3, "stone")
            S.fill(x, 0, 2, x, 9, 2, "air")
            S.block(x, -1, 2, floor_block)
            S.fill(x, 0, 2, x, 6, 2, "water")
            cells.extend(S.blk(x, y, 2) for y in range(0, 7))
            e = S.summon(etype, x + 0.5, 3.0, 2.5, extra, tick=8)
            S.record(e, "Pos", "Motion", tol=1e-6)
    S.watch(bot, None, *cells, events=EV, event_ignore=EV_IGN, event_known=('"event": 2001', D46))


def blks17_random_tick_fluids(S):
    """BLKS-17 (kelp growth, dripping fluids into cauldrons): `randomTickSpeed` 3000 so the random ticks of the 150 ticks run are many:
    kelp in an 8 deep closed water shaft grows up to the water surface (final cells: kelp plants and the top kelp age), a pointed
    dripstone tip under a dripstone block below a water source fills a cauldron to level 3, the same under a lava source turns a
    cauldron into a lava cauldron, a dripstone without a fluid above leaves the cauldron empty, and a stalactite above a cauldron
    that already holds lava is not changed by a water source. Final block states of the cauldrons and the kelp column."""
    S.rules(random_tick_speed=3000, **RULES)
    floor(S, -24, -8, 24, 14)
    S.bot("Br", 0.5, 0, -4.5, yaw=0)
    # kelp shaft
    S.fill(-21, -1, 1, -19, 10, 3, "stone")
    S.fill(-20, 0, 2, -20, 9, 2, "water")
    S.block(-20, 0, 2, "kelp[age=0]")
    ks = [S.blk(-20, y, 2) for y in range(0, 10)]
    cases = [("water", "water_cauldron[level=1]", -14), ("lava", "cauldron", -9), ("none", "cauldron", -4), ("water", "lava_cauldron", 1)]
    cells = []
    for fluid, cauldron, x in cases:
        S.fill(x - 1, -1, 1, x + 1, 9, 3, "stone")
        S.fill(x, 0, 2, x, 8, 2, "air")
        S.block(x, 0, 2, cauldron if cauldron != "water_cauldron[level=1]" else "cauldron")
        S.block(x, 4, 2, "pointed_dripstone[thickness=tip,vertical_direction=down]")
        S.block(x, 5, 2, "dripstone_block")
        if fluid != "none":
            S.block(x, 6, 2, fluid)
        cells.append(S.blk(x, 0, 2))
    bot = S.bot("Bs", 3.5, 0, -4.5, yaw=0)
    S.watch(bot, None, *ks, *cells, mode="final")
    S.record(bot, "Health", mode="final")


def blks13_banner_patterns(S):
    """BLKS-13 (banner patterns): a loom with a banner, red dye and each pattern item (creeper, flower, skull, mojang, globe, piglin,
    flow, guster, field masoned, bordure indented: button 0 is the item's pattern) and without a pattern item (buttons 0, 5 and 12
    of the plain list), the result taken by shift click (slot 3, banner / dye / pattern counts and the result's `banner_patterns`
    component per tick); a banner with three layers placed on the floor and on a wall (the block entity patterns copied into an
    item frame and compared) and washed in a water cauldron (the top layer is removed and the cauldron level drops, once per click
    until the banner is plain; a plain banner is left alone). Slots, menu packets, cauldron cells and the frame items."""
    S.rules(**RULES)
    floor(S, -24, -8, 24, 12)
    items = ("creeper", "flower", "skull", "mojang", "globe", "piglin", "flow", "guster", "field_masoned", "bordure_indented")
    bots = []
    for k in range(2):
        b = S.bot(f"Bl{k}", -20.5 + 6 * k, 0, 0.5, yaw=0)
        bots.append(b)
        S.block(-20 + 6 * k, 0, 3, "loom[facing=north]")
        give(S, b, "hotbar.0", "white_banner 12")
        give(S, b, "hotbar.1", "red_dye 12")
        for j in range(5):
            give(S, b, f"hotbar.{2 + j}", f"{items[5 * k + j]}_banner_pattern 2")
        use_on(S, b, 3, -20 + 6 * k, 0, 3, 2)
        t = 6
        for j in range(5):
            if j == 0:
                S.at(t, lambda T, b=b: T.bot(b).container_click(31, 0, 1))      # banner (hotbar 0) -> slot 0
                S.at(t + 1, lambda T, b=b: T.bot(b).container_click(32, 0, 1))  # dye -> slot 1
            S.at(t + 2, lambda T, b=b, j=j: T.bot(b).container_click(33 + j, 0, 1))   # pattern item -> slot 2
            S.at(t + 4, lambda T, b=b: T.bot(b).send("container_button_click", W().varint(T.bot(b).open_container_id()).varint(0).bytes()))
            S.at(t + 6, lambda T, b=b: T.bot(b).container_click(3, 0, 1))             # result -> inventory
            S.at(t + 8, lambda T, b=b: T.bot(b).container_click(2, 0, 1))             # pattern item back to the inventory
            t += 10
        S.at(t + 2, lambda T, b=b: T.bot(b).close_container())
        S.record(b, "Inventory", mode="final")
        S.watch(b, None, "held", *[f"slot.{n}" for n in range(36, 45)], events=("open_screen", "container_set_content", "container_set_slot", "container_close",
                                                                           "container_set_data"), event_ignore=("state",))
    # the plain list (no pattern item): buttons 0, 5, 12
    pb = S.bot("Bl2", 4.5, 0, 0.5, yaw=0)
    S.block(4, 0, 3, "loom[facing=north]")
    give(S, pb, "hotbar.0", "white_banner 12")
    give(S, pb, "hotbar.1", "blue_dye 12")
    use_on(S, pb, 3, 4, 0, 3, 2)
    S.at(6, lambda T: T.bot(pb).container_click(31, 0, 1))
    S.at(7, lambda T: T.bot(pb).container_click(32, 0, 1))
    for i, btn in enumerate((0, 5, 12)):
        S.at(9 + 4 * i, lambda T, btn=btn: T.bot(pb).send("container_button_click", W().varint(T.bot(pb).open_container_id()).varint(btn).bytes()))
        S.at(11 + 4 * i, lambda T: T.bot(pb).container_click(3, 0, 1))
    S.at(24, lambda T: T.bot(pb).close_container())
    S.record(pb, "Inventory", mode="final")
    S.watch(pb, None, "held", *[f"slot.{n}" for n in range(36, 45)], events=("open_screen", "container_set_content", "container_set_slot", "container_close",
                                                                        "container_set_data"), event_ignore=("state",))
    # a three layer banner: placed, copied to an item frame, washed in cauldrons
    layers = ("banner_patterns=[{pattern:'minecraft:stripe_bottom',color:'red'},{pattern:'minecraft:cross',color:'blue'},"
              "{pattern:'minecraft:border',color:'black'}]")
    wb = S.bot("Bw", 12.5, 0, 1.5, yaw=0)
    give(S, wb, "hotbar.0", f"white_banner[{layers}]")
    give(S, wb, "hotbar.1", f"white_banner[{layers}]")
    give(S, wb, "hotbar.2", f"white_banner[{layers}]")
    give(S, wb, "hotbar.3", "white_banner")
    S.block(10, 0, 4, "water_cauldron[level=3]")
    S.block(12, 0, 4, "water_cauldron[level=3]")
    S.block(8, 0, 4, "cauldron")
    S.at(3, lambda T: T.bot(wb).hotbar(0))
    use_on(S, wb, 4, 14, -1, 3, 1)          # placed on the floor east of the cauldrons
    S.at(6, lambda T: T.bot(wb).hotbar(1))
    use_on(S, wb, 7, 12, 0, 4, 1)           # water cauldron: wash a layer
    use_on(S, wb, 8, 12, 0, 4, 1)
    use_on(S, wb, 9, 12, 0, 4, 1)
    use_on(S, wb, 10, 12, 0, 4, 1)
    S.at(12, lambda T: T.bot(wb).hotbar(2))
    use_on(S, wb, 13, 10, 0, 4, 1)
    S.at(15, lambda T: T.bot(wb).hotbar(3))
    use_on(S, wb, 16, 10, 0, 4, 1)          # plain banner: nothing to wash
    use_on(S, wb, 17, 8, 0, 4, 1)           # empty cauldron: nothing happens
    fr = S.summon("item_frame", 16.5, 0, 6.5, 'Silent:1b,Facing:3b,Item:{id:"minecraft:white_banner",count:1}')
    S.cmd("execute positioned {x0} {y0} {z0} run data modify entity %s Item.components.\"minecraft:banner_patterns\" set from block ~14 ~0 ~3 patterns" % U(fr), tick=10)
    S.record(fr, "Item", mode="final")
    S.watch(wb, None, S.blk(14, 0, 3), S.blk(12, 0, 4), S.blk(10, 0, 4), S.blk(8, 0, 4), "held", *[f"slot.{n}" for n in range(36, 40)],
            events=("sound", "level_event", "block_event"), event_ignore=EV_IGN, event_known=('"event": 2001', D46))
    S.record(wb, "Inventory", mode="final")


def blks06_hives(S):
    """BLKS-06: beehives and bee nests (state and honey): a full bee nest (honey_level 5) and a full beehive, a bottle used on the nest
    (honey bottle, level 0), shears used on the hive (level 0, three honeycomb item entities counted by probes), a bottle used on
    a nest with honey_level 3 (refused), a comparator next to the full beehive driving a redstone lamp (output = honey level)
    and a campfire under a third hive (a shear / bottle use under a lit campfire calms the bees: there are none, the state
    still changes the same way). Block cells per tick, the bot's slots and the sound / level_event packets."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Bh", 0.5, 0, 0.5, yaw=0)
    cells = []

    def w(*cs):
        cells.extend(S.blk(*c) for c in cs)

    S.block(-6, 0, 3, "bee_nest[facing=south,honey_level=5]")
    S.block(-3, 0, 3, "beehive[facing=south,honey_level=5]")
    S.block(0, 0, 3, "bee_nest[facing=south,honey_level=3]")
    S.block(3, 0, 3, "beehive[facing=south,honey_level=5]")
    S.block(3, -1, 3, "campfire[lit=true]")
    S.block(6, 0, 3, "beehive[facing=south,honey_level=5]")
    S.block(7, 0, 3, "comparator[facing=east,mode=compare,powered=false]")
    S.block(8, 0, 3, "redstone_lamp[lit=false]")
    w((-6, 0, 3), (-3, 0, 3), (0, 0, 3), (3, 0, 3), (6, 0, 3), (7, 0, 3), (8, 0, 3))
    for i, it in enumerate(("glass_bottle 4", "shears")):
        give(S, bot, f"hotbar.{i}", it)
    # the first use waits for tick 7: vanilla ignores the bot's movement and interaction packets until the join teleport is
    # confirmed (a use at tick 3 after a 6 block move was refused there, the bot was still at its spawn)
    plan = [(7, 0, -6), (10, 0, 0), (13, 1, -3), (16, 1, 3), (19, 1, 6), (22, 0, 6)]
    for t, slot, x in plan:
        stand(S, bot, t - 2, x + 0.5, -1.0)  # 4 blocks away: the honeycomb must not reach the pickup range
        S.at(t - 1, lambda T, slot=slot: T.bot(bot).hotbar(slot))
        use_on(S, bot, t, x, 0, 3, 3)
    # honeycomb: the total number of items (the stacks merge and scatter at random, D1), not the number of item entities
    S.cmd("scoreboard objectives add l3hc dummy", tick=0)
    S.cmd("scoreboard players set #hc l3hc 0", tick=1)
    cmd_at(S, 2, "kill @e[type=item,distance=..40]")      # items of earlier runs in the persistent vanilla arena
    pr = S.summon("zombie", -22.5, 0, 13.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Invulnerable:1b")
    sel = "@e[type=item,distance=..16,nbt={Item:{id:\"minecraft:honeycomb\"}}]"
    cmd_at(S, 30, f"execute positioned ~0 ~ ~3 as {sel} store result score @s l3hc run data get entity @s Item.count")
    cmd_at(S, 30, f"execute positioned ~0 ~ ~3 as {sel} run scoreboard players operation #hc l3hc += @s l3hc")
    cmd_at(S, 31, f"execute store result entity {U(pr)} AbsorptionAmount float 1 run scoreboard players get #hc l3hc")
    S.record(pr, "AbsorptionAmount", mode="final")
    S.watch(bot, None, *cells, "slot.36", "slot.37", events=EV, event_ignore=EV_IGN, event_known=('"event": 2001', D46))
    S.record(bot, "Inventory", mode="final")


# ------------------------------------------------------------------------------------------------ BLKS-09
def blks09_dripstone_shapes(S):
    """BLKS-09: pointed dripstone placement shapes (thickness and direction follow the neighbours): a stalagmite stack of five placed
    from the ground up one block per tick (tip, frustum, middle and base states), a stalactite stack hanging from a dripstone
    ceiling placed from the ceiling down, a stalagmite and a stalactite whose tips meet one block apart (tip_merge), and
    the break of the middle of a stack. An amethyst cluster broken by hand, with an iron pickaxe and with a silk touch pickaxe
    (drops counted by probes), and calcite / tinted glass / budding amethyst blocks placed (the budding block cannot be pushed:
    a piston destroys it). Block cells per tick and the sound / level_event packets."""
    S.rules(**RULES)
    floor(S)
    bot = S.bot("Bi", 0.5, 0, -3.5, yaw=0)
    cells = []

    def w(*cs):
        cells.extend(S.blk(*c) for c in cs)

    # stalagmite: placed bottom first, then each next piece above one tick later
    S.block(-10, -1, 3, "dripstone_block")
    for k in range(5):
        cmd_at(S, 3 + k, f"setblock ~-10 ~{k} ~3 pointed_dripstone[vertical_direction=up,thickness=tip,waterlogged=false]")
    w(*[(-10, k, 3) for k in range(6)])
    # stalactite hanging from a dripstone ceiling at y=6
    S.fill(-6, 6, 3, -6, 6, 3, "dripstone_block")
    for k in range(5):
        cmd_at(S, 3 + k, f"setblock ~-6 ~{5 - k} ~3 pointed_dripstone[vertical_direction=down,thickness=tip,waterlogged=false]")
    w(*[(-6, 1 + k, 3) for k in range(6)])
    # a tip merge: stalagmite tip at y=0 and stalactite tip at y=1 on the same column
    S.block(-2, -1, 3, "dripstone_block")
    S.block(-2, 3, 3, "dripstone_block")
    cmd_at(S, 3, "setblock ~-2 ~0 ~3 pointed_dripstone[vertical_direction=up,thickness=tip]")
    cmd_at(S, 4, "setblock ~-2 ~2 ~3 pointed_dripstone[vertical_direction=down,thickness=tip]")
    cmd_at(S, 5, "setblock ~-2 ~1 ~3 pointed_dripstone[vertical_direction=up,thickness=tip]")
    w(*[(-2, k, 3) for k in range(5)])
    # break the middle of the first stack at tick 12
    cmd_at(S, 12, "setblock ~-10 ~2 ~3 air")
    # amethyst
    # clusters 6 blocks apart: the drops of one must not count for the probe of another (random scatter, D1)
    S.block(2, 0, 3, "amethyst_cluster[facing=up]")
    S.block(-20, 0, 3, "amethyst_cluster[facing=up]")
    S.block(-14, 0, 3, "amethyst_cluster[facing=up]")
    S.block(8, 0, 3, "calcite")
    S.block(9, 0, 3, "tinted_glass")
    S.block(10, 0, 3, "budding_amethyst")
    S.block(10, 0, 5, "sticky_piston[facing=north,extended=false]")
    cmd_at(S, 25, "setblock ~10 ~0 ~6 redstone_block")
    w((2, 0, 3), (-20, 0, 3), (-14, 0, 3), (8, 0, 3), (9, 0, 3), (10, 0, 3), (10, 0, 4), (10, 0, 5))
    give(S, bot, "hotbar.0", "iron_pickaxe")
    give(S, bot, "hotbar.1", "diamond_pickaxe[enchantments={silk_touch:1}]")
    # the vanilla arena keeps items of earlier runs (clusters replaced at setup drop shards): clear them, and give the bot haste so
    # the two tick dig really breaks the clusters (hand 0.022 / iron 0.13 progress per tick would not reach the 0.7 stop threshold)
    cmd_at(S, 2, "kill @e[type=item,distance=..40]")
    cmd_at(S, 2, "effect give {bot:Bi} minecraft:haste 1000 100 true")
    for k, (x, slot) in enumerate(((2, 8), (-20, 0), (-14, 1))):
        # 4 blocks from the cluster: the drops (random scatter, D1) must not reach the bot's pickup range on either server
        stand(S, bot, 14 + 4 * k, x + 0.5, -0.5)
        S.at(15 + 4 * k, lambda T, slot=slot: T.bot(bot).hotbar(slot if slot < 8 else 7))
        X, Y, Z = S.abs(x, 0, 3)
        S.at(16 + 4 * k, lambda T, X=X, Y=Y, Z=Z: (T.bot(bot).look_at(X + 0.5, Y + 0.5, Z + 0.5), T.bot(bot).dig(X, Y, Z, 3, 0)))
        S.at(18 + 4 * k, lambda T, X=X, Y=Y, Z=Z: T.bot(bot).dig(X, Y, Z, 3, 2))
    for k, x in enumerate((2, -20, -14)):
        for c, item in enumerate(("amethyst_shard", "amethyst_cluster")):
            pr = S.summon("zombie", -22.5 + 2 * k + c, 0, 13.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Invulnerable:1b")
            cmd_at(S, 40, f"execute positioned ~{x} ~ ~3 run execute store result entity {U(pr)} AbsorptionAmount float 1 "
                          f"if entity @e[type=item,distance=..2,nbt={{Item:{{id:\"minecraft:{item}\"}}}}]")
            S.record(pr, "AbsorptionAmount", mode="final", known=D1 if x == 6 and False else "")
    S.watch(bot, None, *cells, events=EV, event_ignore=EV_IGN, event_known=('"event": 2001', D46))


SCENARIOS = [
    ("blks01_doors_hand_and_power", blks01_doors_hand_and_power, 80),
    ("blks13_dyed_placement", blks13_dyed_placement, 130),
    ("blks13_banner_patterns", blks13_banner_patterns, 70),
    ("blks17_fluid_products", blks17_fluid_products, 60),
    ("blks17_waterlogging", blks17_waterlogging, 40),
    ("blks17_bubble_column_entities", blks17_bubble_column_entities, 70),
    ("blks17_random_tick_fluids", blks17_random_tick_fluids, 150),
    ("blks06_hives", blks06_hives, 40),
    ("blks01_copper_and_sides", blks01_copper_and_sides, 240),
    ("blks09_dripstone_shapes", blks09_dripstone_shapes, 50),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
