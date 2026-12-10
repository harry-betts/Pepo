"""Live L3 traces for single row gaps (vanilla 26.3 server vs Pumpkin, bots): item-frame map marker removal (GAME-09), `/fillbiome`
(CMD-01), block update batching (CONN-08), fire support and extinguishing (BIOM-06), copper bulb / note block / powered rail inputs
(BLKS-03), end crystal placement (ITMS-09). Written code-only (2026-12-07, never run): expect harness tuning on the first run.
Scenario DSL as `live_l3_blks4.py`; `LIVE_ONLY=<name,...>`."""
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[0]))
sys.path.insert(0, str(HERE))
import live_lib as L  # noqa: E402
import live_l3_blks4 as B4  # noqa: E402
import live_l3_blks_more as M  # noqa: E402

NAME = "live_l3_rows5"
AREA = "L3 row gaps: frame map markers, fillbiome, block update batching, fire support, redstone inputs, end crystal (live)"

RULES = M.RULES
give, U, floor, use_on, cmd_at, store_probe = M.give, M.U, M.floor, M.use_on, M.cmd_at, B4.store_probe


def game09_frame_marker_removal(S):
    """GAME-09: the item-frame marker of a map goes away when the framed map is knocked out (`/damage`) and when the frame is
    `/kill`ed, as seen in the `map_item_data` decorations of a player holding the same map. Own server run (rules differ): the map
    made by the bot is map 0."""
    S.rules(**dict(RULES, random_tick_speed=0, players_sleeping_percentage=99))
    S.extent = (-64, -64, 64, 64)
    floor(S)
    bot = S.bot("Mf", 0.5, 0, 0.5, yaw=0)
    give(S, bot, "hotbar.0", "map", tick=1)
    S.at(3, lambda T: T.bot(bot).use_item())
    nbt = 'Facing:1b,Item:{id:"minecraft:filled_map",count:1,components:{"minecraft:map_id":0}}'
    first = S.summon("item_frame", 3.5, 0, 3.5, nbt, tick=8)
    S.cmd(f"damage {U(first)} 1 minecraft:generic", tick=34)
    second = S.summon("item_frame", -3.5, 0, 3.5, nbt, tick=50)
    S.cmd(f"kill {U(second)}", tick=76)
    S.watch(bot, None, events=("map_item_data",), event_ignore=("patch",), event_shift=1)
    S.ticks_override = 92


def cmd01_fillbiome(S):
    """CMD-01: `/fillbiome` plain, repeated (nothing changes), `replace <filter>`, an unloaded target and a bad biome; the stored
    results and `execute if biome` checks."""
    S.rules(**dict(RULES, random_tick_speed=0))
    floor(S)
    S.bot("Cb", 0.5, 0, -2.5)
    box = "~-4 ~ ~-4 ~4 ~4 ~4"
    store_probe(S, 4, "result", f"run fillbiome {box} minecraft:desert")
    store_probe(S, 6, "success", f"run fillbiome {box} minecraft:desert")
    store_probe(S, 8, "success", "if biome ~ ~1 ~ minecraft:desert")
    store_probe(S, 10, "result", f"run fillbiome {box} minecraft:jungle replace minecraft:plains")
    store_probe(S, 12, "result", f"run fillbiome {box} minecraft:jungle replace minecraft:desert")
    store_probe(S, 14, "success", "if biome ~ ~1 ~ minecraft:jungle")
    store_probe(S, 16, "success", "run fillbiome 100000 0 100000 100004 4 100004 minecraft:desert")
    store_probe(S, 18, "success", "run fillbiome ~ ~ ~ ~ ~ ~ minecraft:nothing")


def conn08_block_batching(S):
    """CONN-08: what a client receives for several block changes in one tick: one block, three blocks of one section, a fill that
    spans a section border, a chest and a sign (block entity data) and a light source."""
    S.rules(**dict(RULES, random_tick_speed=0))
    floor(S)
    bot = S.bot("Cn", 0.5, 0, -4.5, yaw=0, gamemode="spectator")
    cmd_at(S, 6, "setblock ~ ~ ~2 minecraft:stone")
    cmd_at(S, 10, "fill ~1 ~ ~2 ~3 ~ ~2 minecraft:stone")
    cmd_at(S, 14, "fill ~-8 ~ ~4 ~12 ~1 ~4 minecraft:glass")
    cmd_at(S, 18, 'setblock ~ ~ ~6 minecraft:oak_sign{front_text:{messages:["a","b","c","d"]}}')
    cmd_at(S, 22, "setblock ~2 ~ ~6 minecraft:chest")
    cmd_at(S, 26, "setblock ~4 ~ ~6 minecraft:glowstone")
    S.watch(bot, None, events=("block_update", "section_blocks_update", "block_entity_data"))
    # only the scenario's own cells: fluids flowing in the natural terrain around the arena (springs, waterfalls whose
    # phase depends on when each chunk loaded) are noise; the positions inside a section packet are compared as a set
    S.near_events = 16
    S.ticks_override = 34


def biom06_fire_support(S):
    """BIOM-06: fire needs support or a flammable neighbour: removed when its floor goes, put out by water, soul fire on soul
    soil, no fire left on a removed soul soil (spread is off: `random_tick_speed=0`)."""
    S.rules(**dict(RULES, random_tick_speed=0))
    floor(S)
    S.bot("Qf", 0.5, 0, -2.5)
    # a solid floor around the fires: a source over air only flows down, and a flow only heads for the nearest hole
    # (`FlowingFluid.getSpread`), so without it the water never reaches the fire next to it
    S.fill(-2, 0, 0, 8, 0, 6, "stone")
    for x, base, fire in ((0, "netherrack", "fire"), (3, "netherrack", "fire"), (6, "soul_soil", "soul_fire")):
        S.block(x, 0, 3, base)
        S.block(x, 1, 3, fire)
    cmd_at(S, 6, "setblock ~ ~ ~3 minecraft:air")
    cmd_at(S, 6, "setblock ~4 ~1 ~3 minecraft:water")
    cmd_at(S, 6, "setblock ~6 ~ ~3 minecraft:stone")
    for dx in (0, 3, 6):
        for tick in (8, 30):
            # only the netherrack fire next to the water is still there before the water arrives (tick 8)
            word = "if" if (dx, tick) == (3, 8) else "unless"
            B4.want(S, tick, f"{word} block ~{dx} ~1 ~3 #minecraft:fire")


def blks03_redstone_inputs(S):
    """BLKS-03: a copper bulb toggles on each rising edge (lit stays on the falling edge), a note block takes the instrument of the
    block below and the powered state, its note advances by one per `use`, a comparator reads the bulb."""
    S.rules(**dict(RULES, random_tick_speed=0))
    floor(S)
    bot = S.bot("Qr", 0.5, 0, 0.5, yaw=0)
    S.block(0, 0, 3, "copper_bulb")
    S.block(1, 0, 3, "comparator[facing=west]")
    S.block(4, -1, 3, "gold_block")
    S.block(4, 0, 3, "note_block")
    for n, t in enumerate((6, 14, 22, 30)):
        cmd_at(S, t, "setblock ~ ~ ~4 minecraft:redstone_block")
        cmd_at(S, t + 4, "setblock ~ ~ ~4 minecraft:air")
        word = "unless" if n % 2 else "if"          # the bulb toggles on every rising edge
        B4.want(S, t + 3, f"{word} block ~ ~ ~3 minecraft:copper_bulb[lit=true]")
        B4.want(S, t + 3, f"{word} block ~1 ~ ~3 minecraft:comparator[powered=true]")
    use_on(S, bot, 40, 4, 0, 3, 1)
    B4.want(S, 44, "if block ~4 ~ ~3 minecraft:note_block[note=1,instrument=bell]")
    cmd_at(S, 46, "setblock ~5 ~ ~3 minecraft:redstone_block")
    B4.want(S, 48, "if block ~4 ~ ~3 minecraft:note_block[powered=true]")
    S.watch(bot, None, events=("block_event",))


def itms09_end_crystal(S):
    """ITMS-09: an end crystal can be placed on obsidian and bedrock only, not where a block or an entity is in the way; the item
    is used up."""
    S.rules(**dict(RULES, random_tick_speed=0))
    floor(S)
    bot = S.bot("Qc", 0.5, 0, 0.5, yaw=0)
    S.block(0, 0, 3, "obsidian")
    S.block(2, 0, 3, "stone")
    S.block(-2, 0, 3, "obsidian")
    S.block(-2, 1, 3, "stone")
    give(S, bot, "hotbar.0", "end_crystal 4")
    use_on(S, bot, 5, 0, 0, 3, 1)
    use_on(S, bot, 9, 2, 0, 3, 1)
    use_on(S, bot, 13, -2, 0, 3, 1)
    use_on(S, bot, 17, 0, 0, 3, 1)
    store_probe(S, 20, "result", "if entity @e[type=end_crystal,distance=..8]")
    S.record(bot, "Inventory", mode="final")


SCENARIOS = [
    ("game09_frame_marker_removal", game09_frame_marker_removal, 94),
    ("cmd01_fillbiome", cmd01_fillbiome, 22),
    ("conn08_block_batching", conn08_block_batching, 36),
    ("biom06_fire_support", biom06_fire_support, 34),
    ("blks03_redstone_inputs", blks03_redstone_inputs, 52),
    ("itms09_end_crystal", itms09_end_crystal, 24),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
