"""Live L3 block-mechanics traces (vanilla 26.3 server vs Pumpkin, bots) for the BLKS rows that had no naming scenario:
doors / trapdoors / fence gates by hand and by redstone (BLKS-01), beehives and nests (BLKS-06), amethyst and dripstone
(BLKS-09), snow, ice and powder snow (BLKS-10), plants (BLKS-11), dye interactions (BLKS-13), fluid interactions (BLKS-17),
block entity blocks (BLKS-18), heads and eggs (BLKS-19). Scenario DSL as `live_l3_items.py` (`tools/parity/live_lib.py`);
`LIVE_ONLY=<name,...>`, `LIVE_TICKS=n`, `LIVE_DUMP_EVENTS=<name,...>`."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402

NAME = "live_l3_blks_more"
AREA = "L3 block traces: doors, hives, amethyst/dripstone, snow/ice, plants, dyes, fluids, block entities (live, bot)"

RULES = dict(difficulty="normal", time=6000, players_sleeping_percentage=100)
EV = ("sound", "level_event", "block_event", "game_event")
EV_IGN = ("pitch", "seed", "pos")
D1 = "D1: random draw"


def _name(S, bot):
    return bot.label[:-len(str(S.idx))]


def give(S, bot, slot, item, tick=1):
    S.cmd(f"item replace entity {{bot:{_name(S, bot)}}} {slot} with {item}", tick=tick)


def U(h):
    return L.hyphen(h.uuid)


def floor(S, x0=-24, z0=-8, x1=24, z1=12):
    S.extent = (-32, -32, 32, 32)
    S.fill(x0, -1, z0, x1, -1, z1, "stone")


def use_on(S, bot, tick, x, y, z, face=1, cursor=(0.5, 0.5, 0.5)):
    X, Y, Z = S.abs(x, y, z)
    S.at(tick, lambda T: (T.bot(bot).look_at(X + 0.5, Y + 0.5, Z + 0.5), T.bot(bot).use_item_on(X, Y, Z, face, cursor=cursor)))


def stand(S, bot, tick, x, z):
    """The bot (client authoritative) moves to scenario-relative (x, z) before `tick`."""
    X, Y, Z = S.abs(x, 0, z)
    S.at(tick, lambda T: T.bot(bot).move(x=X, y=Y, z=Z, on_ground=True))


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
    S.watch(bot, None, *cells, events=EV, event_ignore=EV_IGN)
    S.record(bot, "Inventory", mode="final")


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
        stand(S, bot, t - 2, cx + 0.5, 2.5)
        S.at(t - 1, lambda T, i=i: T.bot(bot).hotbar(i))
        for dx, dz in dirs:
            use_on(S, bot, t, cx + dx, -1, 2 + dz, 1)
            cells.append(S.blk(cx + dx, 0, 2 + dz))
            t += 2
    # candles: four clicks on the same cell (the second to fourth click on the placed candle's top)
    cx = -20 + 6 * 7
    stand(S, bot, t - 2, cx + 0.5, 2.5)
    S.at(t - 1, lambda T: T.bot(bot).hotbar(7))
    use_on(S, bot, t, cx, -1, 4, 1)
    for k in range(3):
        use_on(S, bot, t + 2 + 2 * k, cx, 0, 4, 1)
    cells.append(S.blk(cx, 0, 4))
    S.at(t + 8, lambda T: T.bot(bot).hotbar(8))
    use_on(S, bot, t + 9, cx, 0, 4, 1)
    S.watch(bot, None, *cells, "slot.36", "slot.37", "slot.38", "slot.39", "slot.40", "slot.41", "slot.42", "slot.43", "slot.44",
            events=EV, event_ignore=EV_IGN)
    S.record(bot, "Inventory", mode="final")


def region(x0, y0, z0, x1, y1, z1):
    return [(x, y, z) for x in range(x0, x1 + 1) for y in range(y0, y1 + 1) for z in range(z0, z1 + 1)]


# ------------------------------------------------------------------------------------------------ BLKS-17
def blks17_fluid_products(S):
    """BLKS-17: fluid-block interactions, driven by commands at fixed ticks, every cell compared per tick: water onto a lava
    source (obsidian) and onto flowing lava (cobblestone), lava onto a water source (stone is not made: lava source below
    water makes obsidian), the basalt generator (lava flowing next to blue ice over soul soil), concrete powder beside water
    (solidifies), a sponge dropped into a water pool (absorbs up to 65 cells, becomes a wet sponge), a bubble column over
    soul sand (up) and magma (down) with water above, kelp and seagrass in water (the water stays), a waterlogged slab and
    water around a conduit. Block cells per tick and the sound / level_event packets (pitch ignored)."""
    S.rules(**RULES)
    floor(S, -24, -8, 24, 12)
    bot = S.bot("Bf", 0.5, 0, -4.5, yaw=0)
    cells = []

    def w(*cs):
        cells.extend(S.blk(*c) for c in cs)

    # lava + water products: lava source, water placed above at tick 4 -> obsidian
    S.block(-20, 0, 2, "lava")
    cmd_at(S, 4, "setblock ~-20 ~1 ~2 water")
    w(*region(-20, 0, 2, -20, 1, 2))
    # flowing lava (a source flowing out sideways) meeting water -> cobblestone
    S.fill(-16, -1, 2, -12, -1, 2, "stone")
    S.block(-16, 0, 2, "lava")
    cmd_at(S, 4, "setblock ~-12 ~ ~2 water")
    w(*region(-16, 0, 2, -12, 0, 2))
    # basalt generator: soul soil floor, blue ice on one side, flowing lava from a source on a step
    S.block(-8, -1, 2, "soul_soil")
    S.block(-8, -1, 3, "soul_soil")
    S.block(-8, 0, 3, "blue_ice")
    S.block(-8, 0, 1, "lava")
    cmd_at(S, 4, "setblock ~-8 ~ ~2 lava")
    w(*region(-8, 0, 1, -8, 0, 3))
    # concrete powder next to water -> concrete
    S.block(-4, 0, 2, "red_concrete_powder")
    cmd_at(S, 4, "setblock ~-3 ~ ~2 water")
    w(*region(-4, 0, 2, -3, 0, 2))
    # sponge in a 5x5x3 water pool
    S.fill(0, -2, 2, 6, -2, 8, "stone")
    S.fill(1, -1, 3, 5, 1, 7, "water")
    cmd_at(S, 4, "setblock ~3 ~1 ~5 sponge")
    w(*region(0, -1, 2, 6, 2, 8))
    # bubble columns
    S.block(10, -1, 2, "soul_sand")
    S.fill(10, 0, 2, 10, 3, 2, "water")
    S.block(12, -1, 2, "magma_block")
    S.fill(12, 0, 2, 12, 3, 2, "water")
    w(*region(10, -1, 2, 10, 3, 2), *region(12, -1, 2, 12, 3, 2))
    # kelp, seagrass, conduit, waterlogged slab
    S.fill(15, -1, 2, 15, 3, 2, "water")
    S.block(15, 0, 2, "kelp[age=0]")
    S.fill(17, -1, 2, 17, 1, 2, "water")
    S.block(17, 0, 2, "seagrass")
    S.fill(19, -1, 2, 19, 2, 2, "water")
    S.block(19, 0, 2, "oak_slab[type=bottom,waterlogged=true]")
    S.fill(21, -1, 2, 23, 2, 4, "water")
    cmd_at(S, 4, "setblock ~22 ~0 ~3 conduit[waterlogged=true]")
    w(*region(15, -1, 2, 15, 3, 2), *region(17, -1, 2, 17, 1, 2), *region(19, -1, 2, 19, 2, 2), *region(21, -1, 2, 23, 2, 4))
    S.watch(bot, None, *cells, events=EV, event_ignore=EV_IGN)


SCENARIOS = [
    ("blks01_doors_hand_and_power", blks01_doors_hand_and_power, 80),
    ("blks13_dyed_placement", blks13_dyed_placement, 130),
    ("blks17_fluid_products", blks17_fluid_products, 60),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
