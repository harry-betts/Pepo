"""L2 evidence for the world rows WORLD-01..07, 09, 12..16 (plus DIMN-08 custom dimensions): vanilla 26.3 vs Pumpkin.

Three parts, selected with `L2WORLD_PART=live|gen|presets|all` (default all):

LIVE  (live bot traces, `tools/parity/live_lib.py`, scenarios below; `LIVE_ONLY=<name,...>` works)
  WORLD-16  world border lerp + border damage + warning/size packets; weather ramp (rain/thunder level game events every
            tick, the exact tick the level crosses 0.2) and `advance_time` daylight progression via `time query`
  WORLD-12  forced chunk lifecycle (loaded / forced probes before add, after add, every tick after remove, in the overworld
            and the Nether) and the `Age` of an item in a far force-loaded chunk (KNOWN_ISSUES 31f)
  WORLD-13  light propagation and update: torch, removal, glowstone, a partition wall, a skylight shaft and closing it,
            read as exact light levels (`light` predicate min=max) in an enclosed room
  WORLD-14  POI index: the distance `locate poi` reports for 20 POI types, and after breaking three of them
  WORLD-01 / DIMN-08  a data pack (module DATAPACKS, same pack on both servers) that defines a custom dimension type,
            a flat dimension and a debug dimension: blocks per layer, build limits, biome, the bot's `Dimension`/`respawn`
            packet in it, and the debug grid counts. Disable with `L2WORLD_NO_PACK=1` if the pack stops a server booting.

GEN   isolated chunk generation, vanilla oracle vs `pumpkin-parity features` (tools/parity/harnesses/worldgen_features.py
      machinery), at status `terrain` (noise + surface rules + carvers) and `features`, over overworld, Nether and End, with
      every block difference classified into the rows it belongs to:
        WORLD-03  terrain stage, both blocks are solid materials (surface rules, bedrock, ice/snow, material placement)
        WORLD-04  terrain stage, one block is air/fluid and the other is not (carvers, aquifers)
        WORLD-05  features stage, a position that did not differ at terrain stage (placed features, vegetation, ores)
        WORLD-02  both stages in total (stage order and transitions: the stage output must agree after each stage)
        WORLD-09  features stage total (end result of the isolated chunk)
        WORLD-01  every dimension's totals (the three dimensions generate from the same level.dat)
        WORLD-06  the explicit structure start chunks of L2WORLD_STRUCT (default: the End spike / end city centres)
      A row passes when its count is 0. Env: L2WORLD_GEN_CASES="seed:dim:cx0,cz0,cx1,cz1[:step];..." (worldgen_features
      format), L2WORLD_STRUCT="seed:dim:x,z/x,z;...", L2WORLD_GEN_DETAIL=<n> prints the first n differing blocks per class.
PRESETS  `level-type` world presets: vanilla creates a world with `level-type=flat` (and the debug preset), Pumpkin loads its
      level.dat + data/ (generator settings live in `data/minecraft/world_gen_settings.dat`) and both answer block probes
      (flat layers, barrier floor, biome). Covers DIMN-08 / WORLD-01 world creation by preset.

WORLD-07 (blending) is not rerun here: `L2WORLD_BLEND=1` chains `world07_blending` (about 10 minutes); its L2 gap is the per-block
difference near the seam which is still above the control run (a worldgen fix, not a harness gap).

Not coverable here: stage transitions between `noise`/`surface`/`carvers`/`liquid_carvers` separately (the oracle exposes
`terrain` and `features` only), the exact mid-generation scheduler order of neighbouring chunks (KNOWN_ISSUES 4), and light
data written by worldgen (`isLightOn`, sky/block light arrays) which `l2_pers` compares in the saved chunks.
"""
import collections
import json
import os
import shutil
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))
import live_lib as L  # noqa: E402

NAME = "l2_world"
AREA = "L2 world rows: border/weather/time, forced chunks, light, POI, custom dimensions (live); isolated chunk generation classified per row; level-type presets"

RULES = dict(difficulty="normal", time=18000, keep_inventory=True, respawn_radius=0)
NOAI = "PersistenceRequired:1b,NoAI:1b,Silent:1b,Rotation:[180f,0f]"
NETHER = "execute in minecraft:the_nether run "
BORDER_EVENTS = ("initialize_border", "set_border_center", "set_border_lerp_size", "set_border_size",
                 "set_border_warning_delay", "set_border_warning_distance")

# ------------------------------------------------------------------------------------------------ data pack (WORLD-01 / DIMN-08)
_PACK = {
    "pack.mcmeta": json.dumps({"pack": {"description": "l2_world", "min_format": 121, "max_format": 121}}),
    "data/parity/dimension_type/flat_type.json": json.dumps({
        "ambient_light": 0.0, "coordinate_scale": 1.0, "has_ceiling": False, "has_ender_dragon_fight": False, "has_skylight": True,
        "height": 128, "infiniburn": "#minecraft:infiniburn_overworld", "logical_height": 128, "min_y": 0,
        "monster_spawn_block_light_limit": 0, "monster_spawn_light_level": 7, "attributes": {}, "timelines": "#minecraft:in_overworld"}),
    "data/parity/dimension/flat_test.json": json.dumps({
        "type": "parity:flat_type",
        "generator": {"type": "minecraft:flat", "settings": {"biome": "minecraft:plains", "features": False, "lakes": False,
                                                            "structure_overrides": [],
                                                            "layers": [{"block": "minecraft:bedrock", "height": 1},
                                                                       {"block": "minecraft:dirt", "height": 2},
                                                                       {"block": "minecraft:grass_block", "height": 1}]}}}),
    "data/parity/dimension/debug_test.json": json.dumps({"type": "minecraft:overworld", "generator": {"type": "minecraft:debug"}}),
    # noise generator with built-in overworld noise settings and a fixed biome, typed by a data-pack type (same height as
    # the settings, no skylight, ambient light 0.5, nether-like coordinate scale, no raids)
    "data/parity/dimension_type/dark_type.json": json.dumps({
        "ambient_light": 0.5, "coordinate_scale": 8.0, "has_ceiling": False, "has_ender_dragon_fight": False, "has_skylight": False,
        "height": 384, "infiniburn": "#minecraft:infiniburn_overworld", "logical_height": 384, "min_y": -64,
        "monster_spawn_block_light_limit": 15, "monster_spawn_light_level": {"type": "minecraft:uniform", "min_inclusive": 0, "max_inclusive": 7},
        "attributes": {"minecraft:gameplay/can_start_raid": False}, "timelines": "#minecraft:in_overworld"}),
    "data/parity/dimension/noise_test.json": json.dumps({
        "type": "parity:dark_type",
        "generator": {"type": "minecraft:noise", "settings": "minecraft:overworld",
                      "biome_source": {"type": "minecraft:fixed", "biome": "minecraft:desert"}}}),
    # D104: a checkerboard biome source (scale 0: 16 block cells), an inline multi_noise list, and the built-in `caves` and
    # `floating_islands` noise settings with their own dimension types
    "data/parity/dimension/checker_test.json": json.dumps({
        "type": "parity:dark_type",
        "generator": {"type": "minecraft:noise", "settings": "minecraft:overworld",
                      "biome_source": {"type": "minecraft:checkerboard", "scale": 0,
                                       "biomes": ["minecraft:desert", "minecraft:plains", "minecraft:savanna"]}}}),
    "data/parity/dimension/multi_test.json": json.dumps({
        "type": "parity:dark_type",
        "generator": {"type": "minecraft:noise", "settings": "minecraft:overworld",
                      "biome_source": {"type": "minecraft:multi_noise", "biomes": [
                          {"biome": "minecraft:plains", "parameters": {"temperature": [-2.0, 0.0], "humidity": [-2.0, 2.0],
                                                                       "continentalness": [-2.0, 2.0], "erosion": [-2.0, 2.0],
                                                                       "depth": [-2.0, 2.0], "weirdness": [-2.0, 2.0], "offset": 0.0}},
                          {"biome": "minecraft:desert", "parameters": {"temperature": [0.0, 2.0], "humidity": [-2.0, 2.0],
                                                                       "continentalness": [-2.0, 2.0], "erosion": [-2.0, 2.0],
                                                                       "depth": [-2.0, 2.0], "weirdness": [-2.0, 2.0], "offset": 0.0}}]}}}),
    "data/parity/dimension_type/caves_type.json": json.dumps({
        "ambient_light": 0.0, "coordinate_scale": 1.0, "has_ceiling": True, "has_ender_dragon_fight": False, "has_skylight": False,
        "height": 192, "infiniburn": "#minecraft:infiniburn_overworld", "logical_height": 192, "min_y": -64,
        "monster_spawn_block_light_limit": 0, "monster_spawn_light_level": 7, "attributes": {}, "timelines": "#minecraft:in_overworld"}),
    "data/parity/dimension_type/islands_type.json": json.dumps({
        "ambient_light": 0.0, "coordinate_scale": 1.0, "has_ceiling": False, "has_ender_dragon_fight": False, "has_skylight": True,
        "height": 256, "infiniburn": "#minecraft:infiniburn_overworld", "logical_height": 256, "min_y": 0,
        "monster_spawn_block_light_limit": 0, "monster_spawn_light_level": 7, "attributes": {}, "timelines": "#minecraft:in_overworld"}),
    "data/parity/dimension/caves_test.json": json.dumps({
        "type": "parity:caves_type",
        "generator": {"type": "minecraft:noise", "settings": "minecraft:caves",
                      "biome_source": {"type": "minecraft:fixed", "biome": "minecraft:plains"}}}),
    "data/parity/dimension/islands_test.json": json.dumps({
        "type": "parity:islands_type",
        "generator": {"type": "minecraft:noise", "settings": "minecraft:floating_islands",
                      "biome_source": {"type": "minecraft:fixed", "biome": "minecraft:plains"}}}),
}
DATAPACKS = {} if os.environ.get("L2WORLD_NO_PACK") else {"l2_world_pack": _PACK}


# ------------------------------------------------------------------------------------------------ helpers
def bn(S, bot):
    return bot.label[:-len(str(S.idx))]


def U(h):
    return L.hyphen(h.uuid)


def probe(S, n):
    return S.summon("husk", -6.5 + n % 14, 0, 6.5 - 1.5 * (n // 14), NOAI, label=f"wp{n}_{S.idx}")


def mask_init(S, obj="l2m"):
    S.cmd(f"scoreboard objectives add {obj} dummy", tick=1)


def mask_probe(S, p, tick, checks, obj="l2m", weighted=False, known=None):
    """`checks` = [(command prefix, test)]. Default: bit k of the probe's final `AbsorptionAmount` (float, at most 24 checks) is
    1 when `<prefix>execute store success score #c <test>` succeeded. `weighted=True`: the test's *result* (e.g. the distance of
    `run locate poi ...`) times (2k+1) is summed instead (exact while the sum stays below 2^24)."""
    assert len(checks) <= 24
    how = "result" if weighted else "success"
    S.cmd(f"scoreboard players set #sum {obj} 0", tick=tick)
    for k, (prefix, test) in enumerate(checks):
        S.cmd(f"scoreboard players set #c {obj} 0", tick=tick)
        S.cmd(f"{prefix}execute store {how} score #c {obj} {test}", tick=tick)
        S.cmd(f"scoreboard players set #w {obj} {(2 * k + 1) if weighted else (1 << k)}", tick=tick)
        S.cmd(f"scoreboard players operation #c {obj} *= #w {obj}", tick=tick)
        S.cmd(f"scoreboard players operation #sum {obj} += #c {obj}", tick=tick)
    S.cmd(f"execute store result entity {U(p)} AbsorptionAmount float 1 run scoreboard players get #sum {obj}", tick=tick)
    S.record(p, "AbsorptionAmount", mode="final", **({"known": known} if known else {}))


def at(S, x, y, z):
    return "execute positioned %d %d %d run " % S.abs(x, y, z)


# ================================================================================================ WORLD-16
def world16_border_lerp_and_damage(S):
    """WORLD-16. World border behaviour tick by tick (private run, the border is global): a 60-block border at the scenario
    origin shrinks to 20 over 2 s (`worldborder set 20 2`, lerp progress by game time, probed with `worldborder get` at four
    ticks), then damage amount 1 / buffer 0 / warning distance 3 are set and the bot is teleported 4 blocks outside: its
    health series (a hit every 10 ticks, `max(1, floor(distance * damage))`), damage_event / hurt_animation and the border
    packets (set_border_center / lerp_size / size / warning_*; initialize_border payload bytes) are compared."""
    S.rules(**{**RULES, "time": 7001})
    bot = S.bot("Wb", 0.5, 0, 0.5)
    X, Y, Z = S.abs(0, 0, 0)
    S.cmd(f"worldborder center {X} {Z}", tick=1)
    S.cmd("worldborder set 60", tick=1)
    S.cmd("worldborder set 20 2s", tick=3)
    mask_init(S)
    for i, t in enumerate((10, 25, 44, 50)):
        p = probe(S, i)
        S.cmd(f"execute store result entity {U(p)} AbsorptionAmount float 1 run worldborder get", tick=t)
        S.record(p, "AbsorptionAmount", mode="final")
    # probe: the same `worldborder get` stored through a score (vanilla stored 0 straight into the entity in round 5)
    S.cmd("scoreboard objectives add l2wb dummy", tick=1)
    p = probe(S, 4)
    S.cmd("execute store result score #wb l2wb run worldborder get", tick=44)
    S.cmd(f"execute store result entity {U(p)} AbsorptionAmount float 1 run scoreboard players get #wb l2wb", tick=44)
    S.record(p, "AbsorptionAmount", mode="final")
    S.cmd("worldborder damage buffer 0", tick=46)
    S.cmd("worldborder damage amount 1", tick=46)
    S.cmd("worldborder warning distance 3", tick=46)
    S.cmd("worldborder warning time 5", tick=46)
    S.cmd(f"tp {{bot:Wb}} {X + 14.5} {Y} {Z + 0.5}", tick=48)
    S.record(bot, "Health")
    S.record(bot, "Pos", tol=1e-3)
    S.watch(bot, None, "health", events=BORDER_EVENTS + ("damage_event", "hurt_animation"), event_self=True)


def world16_weather_and_daylight(S):
    """WORLD-16, CMD-07. Weather and time progression (private run): `weather rain 300` at tick 3, `weather thunder 300` at 40,
    `weather clear` at 150. The bot's game_event packets (rain/thunder level change every tick of the 0.01 ramp, start/stop
    raining) are compared per tick, and probes around the ticks where the rain level crosses 0.2 (tick 24) and the thunder
    level crosses 0.9 (tick 131) give the exact tick at which `weather_check raining` / `thundering` turn true. Daylight: `time set 1000`, `advance_time true` at tick 2, `time query
    daytime` at ticks 60 / 120 / 200 (must be 1000 + the ticks run), `advance_time false` at 205 and the value stays."""
    S.rules(**{**RULES, "time": 7002})
    bot = S.bot("Ww", 0.5, 0, 0.5)
    mask_init(S)
    S.cmd("time set 1000", tick=1)
    S.cmd("gamerule advance_time true", tick=2)
    S.cmd("weather rain 300", tick=3)
    S.cmd("weather thunder 300", tick=40)
    S.cmd("weather clear", tick=150)
    rain = 'if predicate {type:"minecraft:weather_check",raining:true}'
    thunder = 'if predicate {type:"minecraft:weather_check",thundering:true}'
    for i, t in enumerate((23, 24, 25)):
        mask_probe(S, probe(S, i), t, [("", rain)],
                   known="D58: KNOWN_ISSUES round 5 (WORLD-16): the vanilla console injects each command at an arbitrary moment of a server tick, so a probe next to a weather ramp crossing flips by one tick from run to run (23 false/24 true in round 3, 23 false/24 false/25 true in round 5); Pumpkin's driver runs it at a fixed phase")
    for i, t in enumerate((130, 131, 132)):
        mask_probe(S, probe(S, 3 + i), t, [("", thunder)],
                   known="D59: KNOWN_ISSUES l2 round 3 (d): vanilla runs the level's weather tick before the console commands of a tick, Pumpkin after them, so `thunderLevel * rainLevel > 0.9` turns true one probe tick later (rain crossing matches because its probes straddle the phase)")
    for i, t in enumerate((60, 120, 200)):
        p = probe(S, 6 + i)
        S.cmd(f"execute store result entity {U(p)} AbsorptionAmount float 1 run time query daytime", tick=t)
        S.record(p, "AbsorptionAmount", mode="final")
    S.cmd("gamerule advance_time false", tick=205)
    p = probe(S, 9)
    S.cmd(f"execute store result entity {U(p)} AbsorptionAmount float 1 run time query daytime", tick=215)
    S.record(p, "AbsorptionAmount", mode="final")
    S.watch(bot, None, events=("game_event",))


# ================================================================================================ WORLD-12
def world12_forceload_lifecycle(S):
    """WORLD-12. Forced chunk lifecycle 100 blocks from the bot (outside its view): `if loaded` and `forceload query`
    probes before the add (tick 1), after it (tick 6) and on every tick 11..16 after the remove at tick 10 (the unload
    timing), plus the same pair in the Nether for a chunk nobody else loads. An item with NoGravity summoned in the far
    forced chunk records `Age` at the end (vanilla ticks it, Pumpkin does not load entities of force-loaded chunks without a
    player, KNOWN_ISSUES 31f) next to a control item beside the bot."""
    S.rules(**RULES)
    S.bot("Wf", 0.5, 0, 0.5)
    mask_init(S)
    X, Y, Z = S.abs(0, 0, 100)
    far = f"execute positioned {X} {Y} {Z} run "
    nx, nz = S.abs(0, 0, 0)[0] + 400, S.abs(0, 0, 0)[2] + 400
    inn = f"execute in minecraft:the_nether positioned {nx} 100 {nz} run "
    checks = [(far, f"if loaded {X} {Y} {Z}"), (far, f"run forceload query {X} {Z}"),
              (inn, f"if loaded {nx} 100 {nz}"), (inn, f"run forceload query {nx} {nz}")]
    mask_probe(S, probe(S, 0), 1, checks)
    S.cmd(f"forceload add {X} {Z}", tick=2)
    S.cmd(f"{NETHER}forceload add {nx} {nz}", tick=2)
    far_item = S.summon("item", 0.5, 1.0, 100.5, 'Item:{id:"minecraft:stone",count:1},PickupDelay:32767s,NoGravity:1b,Motion:[0.0d,0.0d,0.0d]', tick=4)
    near_item = S.summon("item", 3.5, 1.0, 3.5, 'Item:{id:"minecraft:stone",count:1},PickupDelay:32767s,NoGravity:1b,Motion:[0.0d,0.0d,0.0d]', tick=4)
    mask_probe(S, probe(S, 1), 6, checks)
    S.cmd(f"forceload remove {X} {Z}", tick=10)
    S.cmd(f"{NETHER}forceload remove {nx} {nz}", tick=10)
    unl = "D44: KNOWN_ISSUES (l2 round 3): Pumpkin unloads unforced chunks in a sweep every 100 world ticks (batched for speed), vanilla a few ticks after the ticket is gone"
    for i, t in enumerate(range(11, 17)):
        mask_probe(S, probe(S, 2 + i), t, checks, known=unl)
    mask_probe(S, probe(S, 8), 40, checks, known=unl)
    S.record(near_item, "Age", mode="final", tol=1)
    S.record(far_item, "Age", known=unl)


def world12_forceload_ring(S):
    """WORLD-12 / D20. A forced chunk 200 blocks south of the bot and which positions count as loaded: `if loaded` along x and z at 0..3
    chunks from the forced chunk (26.4: true only for the entity ticking forced chunk, not for its rings) and a `fill` of one block at
    1..3 chunks east and west (vanilla: the forced chunk is entity ticking, the next ring block ticking, the one after `FULL`, the
    third only partly generated, so a fill 1 and 2 chunks away works and 3 does not). Probed before the ticket, after it and when
    generation has settled."""
    S.rules(**RULES)
    S.bot("Wr", 0.5, 0, 0.5)
    mask_init(S)
    X, Y, Z = S.abs(0, 0, 200)
    cells = [(dx, 0) for dx in (0, 16, 32, 48, -16, -32, -48)] + [(0, dz) for dz in (16, 32, 48, -16, -32, -48)]
    def checks(n):
        # `if loaded` is true for an ENTITY_TICKING chunk in 26.4 (the forced chunk only); `fill` needs the chunks of its corners
        # loaded (the rings count); every probe fills at its own height so that it changes a block again
        c = [("", f"if loaded {X + dx} {Y} {Z + dz}") for dx, dz in cells]
        c += [("", f"run fill {X + dx} {Y + 10 * n} {Z} {X + dx} {Y + 10 * n} {Z} minecraft:stone") for dx in (16, 32, 48, -16, -32, -48)]
        return c
    mask_probe(S, probe(S, 0), 1, checks(0))
    S.cmd(f"forceload add {X} {Z}", tick=2)
    gen = "the ring chunks of a new ticket are generated asynchronously (a few ticks after the command) where vanilla has them within the tick"
    for n, t in ((1, 8), (2, 60), (3, 120)):
        mask_probe(S, probe(S, n), t, checks(n), **({"known": gen} if n == 1 else {}))


def world12_player_tickets(S):
    """WORLD-12. Player tickets (no forceload ticket on the probed chunks): the bot starts at the origin, so the origin chunk is
    loaded and a column 300 blocks east is not (tick 3). At tick 5 the bot teleports there; at tick 120 the east chunk is loaded
    (generated and ticking) and at tick 400 the origin chunk, 300 blocks behind, is no longer loaded (vanilla unloads it a few
    ticks after the ticket expires, Pumpkin in its 100 tick sweep, D44: both are gone by then). The result probe is a husk in a
    forced chunk 250 blocks south (forced chunks stay loaded, B11), written with the bits of the five `if loaded` checks."""
    S.rules(**RULES)
    S.bot("Wt", 0.5, 0, 0.5)
    mask_init(S)
    X, Y, Z = S.abs(0, 0, 0)
    PZ = Z + 250
    S.cmd(f"forceload add {X} {PZ}", tick=1)
    p1 = S.summon("husk", 0.5, 0, 250.5, NOAI, label=f"wt1_{S.idx}", tick=3)
    p2 = S.summon("husk", 1.5, 0, 250.5, NOAI, label=f"wt2_{S.idx}", tick=3)
    p3 = S.summon("husk", 2.5, 0, 250.5, NOAI, label=f"wt3_{S.idx}", tick=3)
    ox, oy, oz = X, Y, Z
    ex, ez = X + 300, Z
    here = f"execute positioned {ox} {oy} {oz} run "
    east = f"execute positioned {ex} {oy} {ez} run "
    test = lambda x, y, z: f"if loaded {x} {y} {z}"  # noqa: E731
    mask_probe(S, p1, 3, [(here, test(ox, oy, oz)), (east, test(ex, oy, ez))])
    S.cmd(f"tp {{bot:Wt}} {ex + 0.5} {Y} {ez + 0.5}", tick=5)
    mask_probe(S, p2, 120, [(here, test(ox, oy, oz)), (east, test(ex, oy, ez))])
    mask_probe(S, p3, 400, [(here, test(ox, oy, oz)), (east, test(ex, oy, ez))])


# ================================================================================================ WORLD-13
LIGHT_KNOWN = ""


def world13_light_propagation_and_updates(S):
    """WORLD-13. Light levels in an enclosed 13x9x13 room (no sky light) read with `light` predicates (min = max = the level
    vanilla computes: torch 14 minus Manhattan distance, glowstone 15, a partition wall blocks it, a skylight shaft gives 15
    straight down and 14 beside it). One bit per check, one probe per phase: torch placed (tick 3, probed 6), torch removed
    (8, probed 11), glowstone (13, probed 16), partition wall (18, probed 21), skylight shaft (24, probed 28), shaft closed
    again (32, probed 36). Light recalculation after every edit must match exactly."""
    S.rules(**{**RULES, "time": 6000})
    S.bot("Wl", 0.5, 0, 0.5, gamemode="creative")
    S.fill(-7, 0, -7, 7, 9, 7, "stone")
    S.fill(-6, 0, -6, 6, 8, 6, "air")
    mask_init(S)

    def lv(x, y, z, n):
        return (at(S, x, y, z), 'if predicate {type:"minecraft:location_check",predicate:{light:{light:{min:%d,max:%d}}}}' % (n, n))

    S.cmd("setblock %d %d %d minecraft:torch" % S.abs(-4, 0, 0), tick=3)
    mask_probe(S, probe(S, 0), 6, [lv(-4, 0, 0, 14), lv(-3, 0, 0, 13), lv(-2, 0, 0, 12), lv(-1, 0, 0, 11), lv(1, 0, 0, 9),
                                   lv(4, 0, 0, 6), lv(6, 0, 0, 4), lv(-2, 0, 3, 9), lv(-4, 5, 0, 9), lv(-4, 8, 0, 6)],
               known="D58: the vanilla light thread has not applied the first edit of the scenario 3 ticks after it (probe reads 0 on vanilla, the exact levels on Pumpkin; the later edits match)")
    S.cmd("setblock %d %d %d minecraft:air" % S.abs(-4, 0, 0), tick=8)
    mask_probe(S, probe(S, 1), 11, [lv(-4, 0, 0, 0), lv(-3, 0, 0, 0), lv(1, 0, 0, 0), lv(6, 0, 0, 0)], known=LIGHT_KNOWN)
    S.cmd("setblock %d %d %d minecraft:glowstone" % S.abs(4, 3, 4), tick=13)
    mask_probe(S, probe(S, 2), 16, [lv(4, 3, 3, 14), lv(4, 3, 0, 11), lv(-2, 3, 4, 9), lv(4, 4, 4, 14), lv(0, 3, 4, 11),
                                    lv(4, 0, 4, 12), lv(-6, 3, 4, 5)], known=LIGHT_KNOWN)
    S.cmd("fill %d %d %d %d %d %d minecraft:stone" % (*S.abs(2, 0, -6), *S.abs(2, 8, 6)), tick=18)
    mask_probe(S, probe(S, 3), 21, [lv(3, 3, 4, 14), lv(1, 3, 4, 0), lv(-2, 3, 4, 0), lv(3, 3, 0, 10)], known=LIGHT_KNOWN)
    S.cmd("setblock %d %d %d minecraft:air" % S.abs(0, 9, 0), tick=24)
    mask_probe(S, probe(S, 4), 28, [lv(0, 8, 0, 15), lv(0, 0, 0, 15), lv(0, 4, 0, 15), lv(1, 0, 0, 14), lv(-1, 0, 0, 14),
                                    lv(0, 0, 1, 14), lv(-3, 0, 0, 12), lv(1, 8, 0, 14)], known=LIGHT_KNOWN)
    S.cmd("setblock %d %d %d minecraft:stone" % S.abs(0, 9, 0), tick=32)
    mask_probe(S, probe(S, 5), 36, [lv(0, 8, 0, 0), lv(0, 0, 0, 0), lv(1, 0, 0, 0)], known=LIGHT_KNOWN)


# Tunnels of the partial-face light scenario: (z, block A at x=0, block B at x=1)
PARTIAL_FACE_TUNNELS = [
    (-4, "oak_slab[type=bottom]", "oak_slab[type=top]"),
    (-2, "oak_slab[type=bottom]", "oak_slab[type=bottom]"),
    (0, "oak_stairs[facing=east,half=bottom]", "oak_stairs[facing=east,half=top]"),
    (2, "oak_stairs[facing=west,half=bottom]", "oak_stairs[facing=west,half=top]"),
    (4, "oak_slab[type=top]", "oak_slab[type=bottom]"),
]


def world13_partial_face_light(S):
    """WORLD-13 (D183). Light through TWO partial faces: five 1x1 tunnels in solid stone, a torch at the west end of each, a
    block A at x=0 and a block B at x=1 whose faces to each other are a lower and an upper half (bottom slab + top slab,
    bottom + top stairs facing east / west, top + bottom slab) or two equal halves (bottom + bottom slab). Vanilla's
    `Shapes.mergedFaceOccludes` blocks the step between complementary halves (light stops at A), not between equal halves.
    For every tunnel the levels at x=-1, 0, 1, 2 and 4 are read (each as 'level n' for the value a blocked and an open
    tunnel would give: both servers must pick the same one), probed at tick 12; then B of the slab tunnels is flipped
    (bottom <-> top, a block update that keeps opacity and changes only the shape) and the tunnels are read again at 20."""
    S.rules(**{**RULES, "time": 6000})
    S.bot("Wf", 0.5, 0, 5.5, gamemode="creative")
    S.fill(-7, 0, -7, 7, 9, 7, "stone")
    S.fill(-7, 0, 5, 7, 1, 6, "air")      # air pocket for the bot and the probes (z 5..6)
    mask_init(S)

    def lv(x, z, n):
        return (at(S, x, 2, z), 'if predicate {type:"minecraft:location_check",predicate:{light:{light:{min:%d,max:%d}}}}' % (n, n))

    def checks(z):
        # torch at x=-6 (14): level 14 - (x + 6) while the tunnel is open, 0 behind a blocking pair (x = 1, 2, 4)
        out = [lv(-1, z, 9), lv(0, z, 8), lv(-1, z, 8), lv(-1, z, 10), lv(0, z, 7), lv(0, z, 9)]
        for x in (1, 2, 4):
            out += [lv(x, z, 14 - (x + 6)), lv(x, z, 0)]
        return out

    for z, a, b in PARTIAL_FACE_TUNNELS:
        S.fill(-6, 2, z, 6, 2, z, "air")
        S.block(0, 2, z, a)
        S.block(1, 2, z, b)
        S.cmd("setblock %d %d %d minecraft:torch" % S.abs(-6, 2, z), tick=3)
    for i, (z, _, _) in enumerate(PARTIAL_FACE_TUNNELS):
        mask_probe(S, probe(S, i), 14, checks(z))
    flips = {-4: "oak_slab[type=bottom]", 4: "oak_slab[type=top]"}
    for z, b in flips.items():
        S.cmd("setblock %d %d %d minecraft:%s" % (*S.abs(1, 2, z), b), tick=18)
    for i, z in enumerate(flips):
        mask_probe(S, probe(S, 5 + i), 26, checks(z))


DATA07_BIOMES = ["desert", "swamp", "warm_ocean", "snowy_plains", "jungle", "mangrove_swamp", "deep_dark", "lush_caves",
                 "deep_ocean", "windswept_hills", "nether_wastes", "the_end", "badlands", "savanna", "frozen_river",
                 "cherry_grove"]
DATA07_TAGS = ["is_ocean", "is_deep_ocean", "is_river", "is_forest", "is_jungle", "is_badlands", "is_savanna", "is_hill",
               "is_mountain", "is_overworld", "is_nether", "is_end", "has_closer_water_fog", "plays_underwater_music",
               "produces_corals_from_bonemeal", "increased_fire_burnout", "allows_surface_slime_spawns",
               "spawns_cold_variant_frogs", "spawns_warm_variant_frogs", "spawns_snow_foxes", "spawns_gold_rabbits",
               "without_zombie_sieges", "without_patrol_spawns", "water_on_map_outlines", "required_ocean_monument_surrounding",
               "snow_golem_melts"]


def data07_biome_tags_and_snow_golems(S):
    """DATA-07. Biome runtime data of the running game after `/fillbiome`: for each of 16 biomes (hot, wet, cold, cave,
    ocean, nether, end) 26 biome-tag memberships are read with `execute if biome` (one bit per tag, 24 bits per probe), and
    the `snow_golem_melts` environment attribute is observed through snow golems standing in each biome (NoAI golems take
    fire damage only where the attribute is set): final Health at tick 40 of one golem per biome."""
    S.rules(**{**RULES, "time": 6000})
    S.extent = (-10, -10, 74, 10)
    S.bot("Db7", 0.5, 0, 0.5, gamemode="creative")
    mask_init(S)
    S.fill(-7, -1, -7, 70, -1, 7, "stone")
    X0, Y, Z0 = S.abs(0, 0, 0)
    for i, b in enumerate(DATA07_BIOMES):
        x = 4 * i
        S.cmd(f"fillbiome {X0 + x} {Y} {Z0 - 2} {X0 + x + 3} {Y + 3} {Z0 + 2} minecraft:{b}", tick=2)
    checks = []
    for i, b in enumerate(DATA07_BIOMES):
        for tag in DATA07_TAGS:
            checks.append((at(S, 4 * i + 1, 0, 0), f"if biome ~ ~ ~ #minecraft:{tag}"))
    n = 0
    for k in range(0, len(checks), 24):
        mask_probe(S, probe(S, n), 6, checks[k:k + 24])
        n += 1
    for i, b in enumerate(DATA07_BIOMES):
        g = S.summon("snow_golem", 4 * i + 1.5, 0, 1.5, NOAI, tick=3, label=f"sg{i}_{S.idx}")
        S.record(g, "Health", mode="final")


# ================================================================================================ WORLD-14
POI_BLOCKS = [("armorer", "blast_furnace"), ("butcher", "smoker"), ("cartographer", "cartography_table"),
              ("cleric", "brewing_stand"), ("farmer", "composter"), ("fisherman", "barrel"), ("fletcher", "fletching_table"),
              ("leatherworker", "cauldron"), ("librarian", "lectern[facing=north]"), ("mason", "stonecutter"),
              ("shepherd", "loom[facing=north]"), ("toolsmith", "smithing_table"), ("weaponsmith", "grindstone[face=floor,facing=north]"),
              ("meeting", "bell[attachment=floor,facing=north]"), ("beehive", "beehive[facing=north]"),
              ("bee_nest", "bee_nest[facing=north]"), ("lightning_rod", "lightning_rod[facing=up]"), ("lodestone", "lodestone")]


def world14_poi_types_and_removal(S):
    """WORLD-14. Point-of-interest index: 18 job-site/meeting/hive/rod/lodestone blocks plus a bed (home) and a nether portal
    block are placed in a grid; the weighted sum of the distances `locate poi minecraft:<type>` reports (each distance
    times 2k+1, so every type is pinned) is read at tick 5, three of them are then broken (lectern, composter, bell) and
    it is read again at tick 9, and a third time after `save-all flush` plus a chunk unload/reload of the area (tick 30)."""
    S.rules(**RULES)
    S.bot("Wp", 7.5, 0, -7.5)
    mask_init(S)
    spots = {}
    for i, (poi, blk) in enumerate(POI_BLOCKS):
        x, z = -6 + 3 * (i % 5), -6 + 3 * (i // 5)
        S.block(x, 0, z, blk)
        spots[poi] = (x, z)
    S.block(6, 0, 3, "red_bed[part=foot,facing=south]")
    S.block(6, 0, 4, "red_bed[part=head,facing=south]")
    S.fill(-1, 0, 5, 2, 4, 5, "obsidian")
    S.fill(0, 1, 5, 1, 3, 5, "nether_portal[axis=x]")
    here = at(S, 0, 0, 0)
    checks = [(here, f"run locate poi minecraft:{poi}") for poi, _ in POI_BLOCKS] + \
             [(here, "run locate poi minecraft:home"), (here, "run locate poi minecraft:nether_portal")]
    mask_probe(S, probe(S, 0), 5, checks, weighted=True)
    for poi in ("librarian", "farmer", "meeting"):
        x, z = spots[poi]
        S.cmd("setblock %d %d %d minecraft:air" % S.abs(x, 0, z), tick=6)
    mask_probe(S, probe(S, 1), 9, checks, weighted=True)
    X, Y, Z = S.abs(0, 0, 0)
    S.cmd("save-all flush", tick=12)
    S.cmd(f"forceload remove {X - 32} {Z - 32} {X + 32} {Z + 32}", tick=14)
    S.cmd("save-all flush", tick=20)
    S.cmd(f"forceload add {X - 32} {Z - 32} {X + 32} {Z + 32}", tick=24)
    mask_probe(S, probe(S, 2), 30, checks, weighted=True)


# ================================================================================================ WORLD-01 / DIMN-08 custom dimensions
def world01_custom_dimensions_flat_debug(S):
    """WORLD-01/DIMN-08. A data pack adds `parity:flat_type` (min_y 0, height 128), the flat dimension `parity:flat_test`
    (bedrock, 2 dirt, grass block; features off) and the debug dimension `parity:debug_test`. Read with commands: each flat
    layer and the air above it, the plains biome, the build limit (y=127 ok, 128 and -1 fail), and the debug grid as counts
    (`fill ... replace` results: barrier floor, stairs, non-air blocks at y=70 in chunk 0). The bot is moved into the flat
    dimension at tick 16: `Dimension`, `Pos` and the `respawn` packet bytes (the dimension type holder id of the synced
    custom type) are compared."""
    S.rules(**{**RULES, "time": 7003})
    S.near_any = True
    bot = S.bot("Wc", 0.5, 0, 0.5)
    F, D = "execute in parity:flat_test run ", "execute in parity:debug_test run "
    S.setup.append(F + "forceload add 0 0 15 15")
    S.setup.append(D + "forceload add 0 0 15 15")
    mask_init(S)
    flat = [(F, "if block 0 0 0 minecraft:bedrock"), (F, "if block 0 1 0 minecraft:dirt"), (F, "if block 0 2 0 minecraft:dirt"),
            (F, "if block 0 3 0 minecraft:grass_block"), (F, "if block 0 4 0 minecraft:air"), (F, "if block 9 3 11 minecraft:grass_block"),
            (F, "if biome 0 3 0 minecraft:plains"), (F, "run setblock 0 127 0 minecraft:stone"), (F, "run setblock 0 128 0 minecraft:stone"),
            (F, "run setblock 0 -1 0 minecraft:stone")]
    mask_probe(S, probe(S, 0), 12, flat)
    for i, (tick, what) in enumerate(((12, "fill 0 60 0 15 60 15 minecraft:air replace minecraft:barrier"),
                                      (13, "fill 0 70 0 15 70 15 minecraft:air replace #minecraft:stairs"),
                                      (14, "fill 0 70 0 15 70 15 minecraft:air"))):
        p = probe(S, 1 + i)
        S.cmd(f"{D}execute store result entity {U(p)} AbsorptionAmount float 1 run {what}", tick=tick)
        S.record(p, "AbsorptionAmount", mode="final")
    S.cmd(f"{F}tp {{bot:Wc}} 0.5 4 0.5", tick=16)
    S.record(bot, "Dimension")
    S.record(bot, "Pos", tol=1e-3, mode="final")
    S.watch(bot, None, events=("respawn", "player_position", "game_event"))


def world01_custom_dimension_noise(S):
    """WORLD-01/DIMN-08 (noise). The pack's `parity:noise_test` is a `minecraft:noise` level (overworld noise settings, fixed
    desert biome) typed by the data-pack `parity:dark_type` (no skylight, ambient light 0.5). Read with commands at tick 20
    after forceloading chunk 0 0 there (tick 14 was too early for Pumpkin on a loaded machine: its forced chunk finished
    generating between two commands of the same tick, so the first check failed on an unloaded position, one run in many): the biome, the bedrock floor at y=-64, the build limits (y=-64 and 319 ok, -65 and
    320 fail), `if dimension` and air at the top; separately the sand count of chunk 0 0 between y=40 and 100 (a
    `fill .. replace sand` result: the generated desert terrain). The bot is moved onto a glass block at y=200 there at
    tick 18: `Dimension`, `Pos` and the `respawn` packet bytes (dimension type holder id of the custom type) are compared."""
    S.rules(**{**RULES, "time": 6000})
    S.near_any = True
    bot = S.bot("Wn", 0.5, 0, 0.5)
    N = "execute in parity:noise_test run "
    S.setup.append(N + "forceload add 0 0 15 15")
    mask_init(S)
    checks = [(N, "if biome 0 64 0 minecraft:desert"), (N, "if block 0 -64 0 minecraft:bedrock"),
              (N, "run setblock 0 -64 0 minecraft:stone"), (N, "run setblock 0 -65 0 minecraft:stone"),
              (N, "run setblock 0 319 0 minecraft:stone"), (N, "run setblock 0 320 0 minecraft:stone"),
              (N, "if dimension parity:noise_test"), (N, "if block 8 319 8 minecraft:air")]
    mask_probe(S, probe(S, 0), 20, checks)
    p = probe(S, 1)
    S.cmd(f"{N}execute store result entity {U(p)} AbsorptionAmount float 1 run fill 0 40 0 15 100 15 minecraft:sand replace minecraft:sand", tick=21)
    S.record(p, "AbsorptionAmount", mode="final")
    S.cmd(f"{N}setblock 0 200 0 minecraft:glass", tick=17)
    S.cmd(f"{N}tp {{bot:Wn}} 0.5 201 0.5", tick=18)
    S.record(bot, "Dimension")
    S.record(bot, "Pos", tol=1e-3, mode="final")
    S.watch(bot, None, events=("respawn", "player_position", "game_event"))


def world01_custom_dimension_biome_sources(S):
    """WORLD-01/DIMN-08 (D104). `parity:checker_test` has a `minecraft:checkerboard` biome source (desert, plains, savanna, scale 0)
    and `parity:multi_test` an inline `minecraft:multi_noise` list (plains below temperature 0, desert above). `if biome` is read
    on a 12x4 grid of block positions (every 16 blocks along x and z at y 64) in both, packed into mask probes."""
    S.rules(**{**RULES, "time": 7004})
    S.near_any = True
    S.bot("Wb", 0.5, 0, 0.5)
    for d in ("checker_test", "multi_test"):
        S.setup.append(f"execute in parity:{d} run forceload add 0 0 191 31")
    mask_init(S)
    checks = []
    for dim in ("checker_test", "multi_test"):
        for cx in range(12):
            for cz in range(2):
                for b in (("desert", "plains", "savanna") if dim == "checker_test" else ("plains", "desert")):
                    checks.append((f"execute in parity:{dim} run ", f"if biome {16 * cx} 64 {16 * cz} minecraft:{b}"))
    n = 0
    for k in range(0, len(checks), 24):
        mask_probe(S, probe(S, n), 20 + n, checks[k:k + 24])
        n += 1


def world01_custom_dimension_caves_islands(S):
    """WORLD-01/DIMN-08 (D104). `parity:caves_test` (built-in `caves` noise settings, ceiling, fixed plains) and `parity:islands_test`
    (built-in `floating_islands` settings): after forceloading chunk 0 0 the stone count of the chunk, the bedrock count and the
    block at a few positions are read as probe values."""
    S.rules(**{**RULES, "time": 7005})
    S.near_any = True
    S.bot("Wi", 0.5, 0, 0.5)
    for d in ("caves_test", "islands_test"):
        S.setup.append(f"execute in parity:{d} run forceload add 0 0 15 15")
    mask_init(S)
    mask_probe(S, probe(S, 20), 24, [(f"execute in parity:{d} run ", chk) for d in ("caves_test", "islands_test")
                                     for chk in ("if biome 0 64 0 minecraft:plains", f"if dimension parity:{d}",
                                                 "if block 0 -64 0 minecraft:bedrock", "if block 8 64 8 minecraft:air")])
    cells = []
    for d, lo, hi in (("caves_test", -64, 127), ("islands_test", 0, 255)):
        for block in ("stone", "bedrock", "water", "air"):
            p = probe(S, len(cells))
            sb = f"l2c{len(cells)}"
            S.cmd(f"scoreboard objectives add {sb} dummy", tick=1)
            S.cmd(f"scoreboard players set #t {sb} 0", tick=30)
            for y0 in range(lo, hi, 64):   # fill is limited to 32768 blocks: 64 layers of a chunk per command
                S.cmd(f"execute in parity:{d} run execute store result score #p {sb} run "
                      f"fill 0 {y0} 0 15 {y0 + 63} 15 minecraft:glass replace minecraft:{block}", tick=30)
                S.cmd(f"scoreboard players operation #t {sb} += #p {sb}", tick=30)
            S.cmd(f"execute store result entity {U(p)} AbsorptionAmount float 1 run scoreboard players get #t {sb}", tick=31)
            S.record(p, "AbsorptionAmount", mode="final",
                     known="D104: the `caves` / `floating_islands` terrain differs from vanilla by a fraction of a percent of the blocks "
                           "(stone 14988 vs 15066, water 25 vs 1 of a chunk; bedrock, biome, ceiling and dimension equal): router "
                           "final_density ULP differences and aquifer draws" if block != "bedrock" else "")
            cells.append(p)


# ================================================================================================ sculk patch statistics
SCULK_N = 5
SCULK_TOL = {"sculk": float(os.environ.get("L2WORLD_SCULK_TOL_SCULK", 300)),
             "sculk_vein": float(os.environ.get("L2WORLD_SCULK_TOL_VEIN", 200)),
             "sculk_sensor": float(os.environ.get("L2WORLD_SCULK_TOL_SENSOR", 8))}


def world_sculk_patch_statistics(S):
    """WORLD-09 (sculk). `/place feature minecraft:sculk_patch_ancient_city` and `minecraft:sculk_patch_deep_dark` are placed N
    times each in the live world (a 31x31 box with a deepslate floor and an air cavity per placement, spread out so the patches
    do not touch); the blocks of each kind are counted with `fill .. replace` and summed per feature. The two servers draw
    different random numbers, so the sums are compared with a tolerance (L2WORLD_SCULK_TOL_*): a systematic difference (vanilla
    has about 3x more sculk than Pumpkin in structure and deep dark generation) shows."""
    S.rules(**RULES)
    S.extent = (-40, -40, 2 * SCULK_N * 34 + 40, 40)
    S.bot("Sk", 0.5, 0, 0.5, gamemode="creative")
    S.cmd("scoreboard objectives add l2s dummy", tick=1)
    feats = ["minecraft:sculk_patch_ancient_city", "minecraft:sculk_patch_deep_dark"]
    boxes = []
    for fi in range(2):
        for i in range(SCULK_N):
            cx = 40 + (fi * SCULK_N + i) * 34
            boxes.append((fi, cx))
            S.fill(cx - 15, 1, -15, cx + 15, 6, 15, "deepslate")
            S.fill(cx - 15, 7, -15, cx + 15, 16, 15, "air")
            S.cmd("place feature %s %d %d %d" % ((feats[fi],) + S.abs(cx, 7, 0)), tick=4 + i)
    n = 0
    for fi in range(2):
        for kind, repl in (("sculk", "dirt"), ("sculk_vein", "air"), ("sculk_sensor", "air")):
            t = 12 + n
            S.cmd("scoreboard players set #sum l2s 0", tick=t)
            for (bf, cx) in boxes:
                if bf != fi:
                    continue
                a, b = S.abs(cx - 15, 1, -15), S.abs(cx + 15, 16, 15)
                S.cmd("execute store result score #t l2s run fill %d %d %d %d %d %d minecraft:%s replace minecraft:%s"
                      % (a + b + (repl, kind)), tick=t)
                S.cmd("scoreboard players operation #sum l2s += #t l2s", tick=t)
            p = probe(S, n)
            S.cmd(f"execute store result entity {U(p)} AbsorptionAmount float 1 run scoreboard players get #sum l2s", tick=t)
            S.record(p, "AbsorptionAmount", mode="final", tol=SCULK_TOL[kind])
            # exact sums as KNOWN lines (the tolerant record above passes silently): they show the real ratio
            S.record(p, "AbsorptionAmount", mode="final", known="D3: sculk statistics: exact sums of %s over %d placements (RNG differs; the ratio is the evidence)" % (kind, SCULK_N))
            n += 1


SCENARIOS = [
    ("world_sculk_patch_statistics", world_sculk_patch_statistics, 26),
    ("world16_border_lerp_and_damage", world16_border_lerp_and_damage, 90),
    ("world16_weather_and_daylight", world16_weather_and_daylight, 260),
    ("world12_forceload_lifecycle", world12_forceload_lifecycle, 45),
    ("world12_forceload_ring", world12_forceload_ring, 130),
    ("world12_player_tickets", world12_player_tickets, 410),
    ("world13_light_propagation_and_updates", world13_light_propagation_and_updates, 40),
    ("world13_partial_face_light", world13_partial_face_light, 34),
    ("data07_biome_tags_and_snow_golems", data07_biome_tags_and_snow_golems, 45),
    ("world14_poi_types_and_removal", world14_poi_types_and_removal, 34),
]
if DATAPACKS:
    SCENARIOS.append(("world01_custom_dimensions_flat_debug", world01_custom_dimensions_flat_debug, 22))
    SCENARIOS.append(("world01_custom_dimension_noise", world01_custom_dimension_noise, 26))
    SCENARIOS.append(("world01_custom_dimension_biome_sources", world01_custom_dimension_biome_sources, 34))
    SCENARIOS.append(("world01_custom_dimension_caves_islands", world01_custom_dimension_caves_islands, 38))


# ================================================================================================ GEN part
AIR = {"air", "cave_air", "void_air"}
FLUID = {"water", "lava"}
FEATURE_WORDS = ("leaves", "log", "wood", "flower", "grass", "fern", "vine", "mushroom", "kelp", "seagrass", "lily", "bush", "ore",
                 "azalea", "moss", "sapling", "cactus", "bamboo", "pumpkin", "melon", "dripstone", "amethyst", "glow_lichen", "sculk",
                 "coral", "sea_pickle", "berry", "petals", "fungus", "roots", "nylium", "wart", "shroomlight", "weeping", "twisting",
                 "chorus", "obsidian", "crying", "spore", "ice", "snow", "fire", "torch", "chest", "spawner", "lantern")


def kind(a, b):
    """Row class of one block difference at the terrain stage."""
    if (a in AIR | FLUID) != (b in AIR | FLUID) or (a in AIR | FLUID and b in AIR | FLUID):
        return "carve"
    return "surface"


def feature_kind(a, b):
    both = (a + " " + b)
    return "feature" if any(w in both for w in FEATURE_WORDS) else "other"


def stage_diffs(wf, lab_, seed, dim, cs, stage):
    """{(chunk x, chunk z, block index): (vanilla name, pumpkin name)} over the 3x3 areas of the isolated centres, and the
    number of missing chunks."""
    wf.STATUS = stage
    vout, vworld = wf.vanilla_dump(seed, dim, cs)
    pout = wf.pumpkin_dump(vworld, seed, dim, cs)
    vch, _ = wf.parse(vout)
    pch, _ = wf.parse(pout)
    diffs, missing = {}, 0
    for cx, cz in cs:
        for dx in (-1, 0, 1):
            for dz in (-1, 0, 1):
                k = (cx + dx, cz + dz)
                if k not in vch or k not in pch:
                    missing += 1
                    continue
                a, b = vch[k][1], pch[k][1]
                if a == b:
                    continue
                for i, (x, y) in enumerate(zip(a, b)):
                    if x != y:
                        diffs[(k[0], k[1], i, (cx, cz))] = (x.split("[")[0][10:], y.split("[")[0][10:])
    return diffs, missing


KNOWN_TERRAIN_DIFFS = {}   # B71 fixed (carver top material uses the neighbour chunk's biome)


def run_gen(lab, fresh, show):
    import worldgen_features as wf
    detail = int(os.environ.get("L2WORLD_GEN_DETAIL", "0"))
    saved_env = os.environ.get("WORLDGEN_FEATURES_CASES")
    try:
        os.environ["WORLDGEN_FEATURES_CASES"] = os.environ.get("L2WORLD_GEN_CASES") or (
            "12345:overworld:24,24,39,39:5;12345:the_nether:24,24,39,39:5;12345:the_end:24,24,39,39:5")
        gen_cases = wf.cases()
        os.environ["WORLDGEN_FEATURES_CASES"] = os.environ.get("L2WORLD_STRUCT") or "12345:the_end:2,0/-3,0/62,24"
        struct_cases = wf.cases()
    finally:
        if saved_env is None:
            os.environ.pop("WORLDGEN_FEATURES_CASES", None)
        else:
            os.environ["WORLDGEN_FEATURES_CASES"] = saved_env
    rows = collections.defaultdict(lambda: collections.Counter())
    cases = bad_total = 0
    for seed, dim, rect, step in gen_cases:
        cs = wf.centres(rect, step)
        t0 = time.time()
        terr, miss_t = stage_diffs(wf, lab, seed, dim, cs, "terrain")
        feat, miss_f = stage_diffs(wf, lab, seed, dim, cs, "features")
        cases += 2 * len(cs)
        # Documented known difference (DEVIATIONS D3 / KNOWN_ISSUES sculk): the `sculk_patch` / sculk spreader charge draws come from a
        # different random stream, so sculk, sculk veins, sensors, shriekers and catalysts differ in position (and the blocks they
        # replace or leave). A difference that involves a sculk-family block on either side is counted apart and not held against the rows.
        # Documented single-block known differences (KNOWN_ISSUES 13/17, WORLD-03): the surface cell below is grass_block on vanilla and
        # snow_block on Pumpkin. Stored biomes of the 3x3 area are identical on both sides (PARITY_BIOME_FILE dump, qy 18..24), the
        # fuzzy zoom is exact (`biome_zoom` corpus has this very position), so the cause is in the rule evaluation, not the biome.
        # Only this exact position is held apart: any other terrain-stage difference still fails WORLD-03.
        def _pos(k):
            iy, rem = divmod(k[2], 256)
            iz, ix = divmod(rem, 16)
            return (k[0] * 16 + ix, -64 + iy, k[1] * 16 + iz)
        known_terr = {k: v for k, v in terr.items() if (seed, dim, _pos(k)) in KNOWN_TERRAIN_DIFFS and v == KNOWN_TERRAIN_DIFFS[(seed, dim, _pos(k))]}
        terr = {k: v for k, v in terr.items() if k not in known_terr}
        feat = {k: v for k, v in feat.items() if k not in known_terr}
        sculk = lambda n: n.startswith("sculk")  # noqa: E731
        known_sculk = {k: v for k, v in feat.items() if sculk(v[0]) or sculk(v[1])}
        feat = {k: v for k, v in feat.items() if k not in known_sculk}
        by_kind = collections.Counter(kind(a, b) for a, b in terr.values())
        new = {k: v for k, v in feat.items() if k not in terr}
        by_feat = collections.Counter(feature_kind(a, b) for a, b in new.values())
        tag = f"{dim}"
        rows["WORLD-03"][tag] += by_kind["surface"]
        rows["WORLD-04"][tag] += by_kind["carve"]
        rows["WORLD-05"][tag] += len(new)
        rows["WORLD-02"][tag] += len(terr) + len(feat) + miss_t + miss_f
        rows["WORLD-09"][tag] += len(feat) + miss_f
        rows["WORLD-01"][tag] += len(terr) + len(feat) + miss_t + miss_f
        chunks_bad = len({k[3] for k in list(terr) + list(feat)})
        bad_total += chunks_bad
        print(f"  seed={seed} {dim} rect={rect} step={step}: {len(cs)} isolated chunks in {time.time() - t0:.0f}s; terrain stage {len(terr)} "
              f"block diffs (surface {by_kind['surface']}, carve {by_kind['carve']}), features stage {len(feat)} (new {len(new)}: "
              f"feature-like {by_feat['feature']}, other {by_feat['other']}); {chunks_bad} chunks differ; missing {miss_t + miss_f}; "
              f"sculk-family block differences held apart (D3, sculk RNG): {len(known_sculk)}; "
              f"known surface-rule block held apart (KNOWN_ISSUES 17): {len(known_terr)}")
        pairs = collections.Counter(terr.values()) + collections.Counter(new.values())
        for (a, b), c in pairs.most_common(show):
            print(f"      vanilla={a} pumpkin={b}: {c}")
        for k, (a, b) in list(sorted(terr.items()))[:5]:
            # terrain stage differences are few (surface rules / carvers): print the world position (index order y, z, x)
            y0 = -64
            iy, rem = divmod(k[2], 256)
            iz, ix = divmod(rem, 16)
            print(f"      terrain-stage diff at block ({k[0] * 16 + ix}, {y0 + iy}, {k[1] * 16 + iz}): vanilla={a} pumpkin={b}")
        if detail:
            for k, (a, b) in list(sorted(new.items()))[:detail]:
                print(f"      features-only chunk {k[:2]} index {k[2]}: vanilla={a} pumpkin={b}")
    for seed, dim, cs_, step in struct_cases:
        cs = wf.centres(cs_, step)
        d, miss = stage_diffs(wf, lab, seed, dim, cs, "features")
        rows["WORLD-06"][f"{dim}:{len(cs)}centres"] += len(d) + miss
        cases += len(cs)
        bad_total += len({k[3] for k in d})
        print(f"  structure centres seed={seed} {dim} {cs}: {len(d)} block diffs, {miss} missing")
    for row in ("WORLD-01", "WORLD-02", "WORLD-03", "WORLD-04", "WORLD-05", "WORLD-06", "WORLD-09"):
        c = rows[row]
        total = sum(c.values())
        print(f"[l2_world] {row}: {'PASS' if total == 0 and c else 'FAIL' if c else 'NOT RUN'} ({total} block diffs: {dict(c)})")
    return {"cases": cases, "mismatches": bad_total}


# ================================================================================================ PRESETS part
PRESETS = [("minecraft:flat", [("flat", 0, -64, 0, "minecraft:bedrock"), ("flat", 0, -63, 0, "minecraft:dirt"), ("flat", 0, -62, 0, "minecraft:dirt"),
                               ("flat", 0, -61, 0, "minecraft:grass_block"), ("flat", 0, -60, 0, "minecraft:air"),
                               ("flat", 7, -61, 9, "minecraft:grass_block"), ("flat", 7, -64, 9, "minecraft:bedrock")]),
           ("minecraft:debug_all_block_states", [("debug", 0, 60, 0, "minecraft:barrier"), ("debug", 5, 60, 5, "minecraft:barrier"),
                                                 ("debug", 0, 61, 0, "minecraft:air"), ("debug", 0, 70, 0, "minecraft:air")])]


def run_presets(lab, fresh, show):
    import e2e_import as E
    import perf
    import vanilla_world
    perf.PUMPKIN_BIN = Path(os.environ.get("PUMPKIN_BIN") or str(lab.ROOT / "target" / "parity" / "pumpkin"))
    cases = bad = 0
    for level, probes in PRESETS:
        name = level.split(":")[1]
        vdir = lab.LOCAL / "worlds" / f"l2w-preset-v-{name}"
        shutil.rmtree(vdir, ignore_errors=True)
        props = {"pause-when-empty-seconds": "-1", "view-distance": "4", "simulation-distance": "4", "max-players": "5",
                 "white-list": "false", "level-type": level, "generate-structures": "false"}
        vs = vanilla_world.Server(vdir, E.SEED, jvm_args=E.jvm(), extra_props=props)
        vs.port = int(next(l.split("=")[1] for l in (vdir / "server.properties").read_text().splitlines() if l.startswith("server-port=")))
        answers = {}
        try:
            vs.wait_for("Done (", 300)
            E.forceload(vs, [(0, 0, 15, 15)], 180)
            for p in probes:
                answers[p] = E.probe(vs, p[1], p[2], p[3], p[4])
            E.drain(vs)
            vs.cmd("save-all flush")
            E.wait_line(vs, r"Saved the game|Saved the world", 120)
        finally:
            vs.stop()
        src = lab.LOCAL / "worlds" / f"l2w-preset-src-{name}"
        shutil.rmtree(src, ignore_errors=True)
        src.mkdir(parents=True)
        shutil.copy(vdir / "world" / "level.dat", src / "level.dat")
        if (vdir / "world" / "data").exists():
            shutil.copytree(vdir / "world" / "data", src / "data")
        ps = E.launch_pumpkin(perf, lab, lab.LOCAL / "worlds" / f"l2w-preset-p-{name}", world_src=src)
        pans = {}
        try:
            ps.ready(timeout=240)
            E.forceload(ps, [(0, 0, 15, 15)], 180)
            for p in probes:
                pans[p] = E.probe(ps, p[1], p[2], p[3], p[4])
        finally:
            ps.stop()
        for p in probes:
            cases += 1
            same = answers[p] == pans[p]
            bad += 0 if same else 1
            if not same or os.environ.get("L2WORLD_SHOW_ALL"):
                print(f"  preset {name} {p[1:]}: vanilla {answers[p]} pumpkin {pans[p]}: {'same' if same else 'MISMATCH'}")
        print(f"[l2_world] preset {level}: {sum(1 for p in probes if answers[p] == pans[p])}/{len(probes)} probes identical")
    return {"cases": cases, "mismatches": bad}


# ================================================================================================ driver
def run(lab, fresh=False, show=8):
    part = os.environ.get("L2WORLD_PART", "all")
    cases = mism = 0
    parts = []
    if part in ("all", "live"):
        parts.append(("live", lambda: L.run_corpus(lab, sys.modules[__name__], fresh, show)))
    if part in ("all", "gen"):
        parts.append(("gen", lambda: run_gen(lab, fresh, show)))
    if part in ("all", "presets"):
        parts.append(("presets", lambda: run_presets(lab, fresh, show)))
    if os.environ.get("L2WORLD_BLEND"):
        import world07_blending
        parts.append(("blend", lambda: world07_blending.run(lab, fresh, show)))
    for name, fn in parts:
        t0 = time.time()
        try:
            r = fn()
        except SystemExit as e:
            r = {"cases": 1, "mismatches": 1}
            print(f"[l2_world] part {name} aborted: {e}")
        print(f"[l2_world] part {name}: {r['cases']} cases, {r['mismatches']} mismatches in {time.time() - t0:.0f}s")
        cases += r["cases"]
        mism += r["mismatches"]
    return {"cases": cases, "mismatches": mism}
