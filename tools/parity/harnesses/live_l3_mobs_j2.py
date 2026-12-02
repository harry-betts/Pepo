"""Live L3 mob traces, set J2 (round 10): the wandering trader spawner (MOB-27a). A separate module because it presets level.dat
(`PRESET["level_ints"]`: both servers boot twice on the same world, `live_lib._patch_world`). Conventions as `live_l3_mobs_j.py`."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import live_lib as L  # noqa: E402
from live_l2_mobs_a import DAY, P, dash, floor, watcher  # noqa: E402,F401

NAME = "live_l3_mobs_j2"
AREA = "L3 mob traces set J2 (round 10): wandering trader spawn timing and chance (live, bot)"

# the spawner's delay counter is 1 (the first 1200 tick check spawns) and the chance is 100 percent
PRESET = {"level_ints": {"WanderingTraderSpawnDelay": 1, "WanderingTraderSpawnChance": 100}}


def _count(S, p, sel, tick):
    S.cmd(f"execute store result entity {dash(p)} AbsorptionAmount float 1 run execute if entity {sel}", tick=tick)


def mob27a_trader_spawn_timing(S):
    """MOB-27a: spawn timing and chance. The level's `WanderingTraderSpawnDelay` is 1 and its chance 100 (level.dat, both servers): the spawner's first
    check (every 1200 ticks, `WanderingTraderSpawner.tick`) spawns exactly one wandering trader near the bot together with two trader llamas
    (`wandering_trader#1` presence `ever`, the counts of traders and trader llamas probed at tick 1500); the second check (24000 ticks later) is
    out of range. The tick of the first check depends on the server's tick count since its boot (D58: both servers count their own ticks), so
    only the counts and the presence are compared."""
    S.rules(difficulty="normal", time=DAY, spawn_mobs=True, spawn_monsters=False)
    S.extent = (-32, -32, 32, 32)
    S.near_any = True
    floor(S)
    bot = S.bot("Wt", 0.5, 0, 0.5, yaw=0, gamemode="creative")
    p0 = S.summon("husk", -6.5, 0, -6.5, P + ",NoAI:1b,Silent:1b,Invulnerable:1b", label=f"tp0_{S.idx}")
    p1 = S.summon("husk", -5.5, 0, -6.5, P + ",NoAI:1b,Silent:1b,Invulnerable:1b", label=f"tp1_{S.idx}")
    _count(S, p0, "@e[type=minecraft:wandering_trader]", 1500)
    _count(S, p1, "@e[type=minecraft:trader_llama]", 1500)
    S.record(p0, "AbsorptionAmount", mode="final")
    S.record(p1, "AbsorptionAmount", mode="final")
    S.watch(bot, "wandering_trader#1", "present", mode="ever", known="D58: the spawner's 1200 tick counter starts at each server's boot")


def cmd07_rule_spawn_wandering_traders(S):
    """CMD-07 (`spawn_wandering_traders`, vanilla `WanderingTraderSpawner.tick` rule gate): the same preset as `mob27a_trader_spawn_timing`
    (delay counter 1, chance 100 percent: the first 1200 tick check would spawn a trader and two trader llamas) with the rule off for the whole
    run: no trader and no trader llama exists at tick 1500, the probes hold the counts."""
    S.rules(difficulty="normal", time=DAY, spawn_mobs=True, spawn_monsters=False, spawn_wandering_traders=False)
    S.extent = (-32, -32, 32, 32)
    S.near_any = True
    floor(S)
    bot = S.bot("Wt", 0.5, 0, 0.5, yaw=0, gamemode="creative")
    p0 = S.summon("husk", -6.5, 0, -6.5, P + ",NoAI:1b,Silent:1b,Invulnerable:1b", label=f"tp0_{S.idx}")
    p1 = S.summon("husk", -5.5, 0, -6.5, P + ",NoAI:1b,Silent:1b,Invulnerable:1b", label=f"tp1_{S.idx}")
    _count(S, p0, "@e[type=minecraft:wandering_trader]", 1500)
    _count(S, p1, "@e[type=minecraft:trader_llama]", 1500)
    S.record(p0, "AbsorptionAmount", mode="final")
    S.record(p1, "AbsorptionAmount", mode="final")
    S.watch(bot, None, "health", mode="final")


def cmd07_rule_spawn_patrols(S):
    """CMD-07 (`spawn_patrols`, vanilla `PatrolSpawner.tick` rule gate): in daylight on normal difficulty the spawner's first attempt (a 1 in 5
    draw, D1) would put a pillager patrol near the bot; with the rule off for the whole run no pillager exists at tick 400 (the probe holds the
    count). The rule-on side is a random draw and is not compared."""
    S.rules(difficulty="normal", time=DAY, spawn_mobs=True, spawn_monsters=True, spawn_patrols=False)
    S.extent = (-32, -32, 32, 32)
    S.near_any = True
    floor(S)
    bot = S.bot("Wt", 0.5, 0, 0.5, yaw=0, gamemode="creative")
    p0 = S.summon("husk", -6.5, 0, -6.5, P + ",NoAI:1b,Silent:1b,Invulnerable:1b", label=f"pp0_{S.idx}")
    _count(S, p0, "@e[type=minecraft:pillager]", 400)
    S.record(p0, "AbsorptionAmount", mode="final")
    S.watch(bot, None, "health", mode="final")


SCENARIOS = [
    ("mob27a_trader_spawn_timing", mob27a_trader_spawn_timing, 1510),
    ("cmd07_rule_spawn_wandering_traders", cmd07_rule_spawn_wandering_traders, 1510),
    ("cmd07_rule_spawn_patrols", cmd07_rule_spawn_patrols, 410),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
