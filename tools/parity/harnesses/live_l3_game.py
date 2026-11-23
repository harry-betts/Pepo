"""Live L3 traces for the game-rule family (GAME-11) and related client-visible state (vanilla 26.3 server vs Pumpkin, bots).

`game11d_rule_commands` drives `/gamerule` for EVERY built-in rule through an operator bot's own `chat_command` packets, one command per tick,
so the command feedback and the errors reach the bot as `system_chat` packets (compared per tick, exact bytes of the decoded component)
together with `game_event` (rule-driven client updates)."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import l2_common as C  # noqa: E402
from l2_common import L  # noqa: E402

NAME = "live_l3_game"
AREA = "L3 game-rule traces: every rule's query/set/validation feedback (live, bot)"

# the vanilla console's own `tick step` feedback would reach the operator bot as `chat.type.admin` every tick
SERVER_PROPS = {"broadcast-console-to-ops": "false", "enable-command-block": "true"}
RULES = dict(difficulty="normal", time=18000, keep_inventory=True, respawn_radius=0, players_sleeping_percentage=100)

# rule -> (type, default) of vanilla 26.3 (game_rules_data oracle)
GAMERULES = """advance_time|bool|true
advance_weather|bool|true
allow_entering_nether_using_portals|bool|true
block_drops|bool|true
block_explosion_drop_decay|bool|true
command_blocks_work|bool|true
command_block_output|bool|true
drowning_damage|bool|true
elytra_movement_check|bool|true
ender_pearls_vanish_on_death|bool|true
entity_drops|bool|true
fall_damage|bool|true
fire_damage|bool|true
fire_spread_radius_around_player|int|128
forgive_dead_players|bool|true
freeze_damage|bool|true
global_sound_events|bool|true
immediate_respawn|bool|false
lava_source_conversion|bool|false
limited_crafting|bool|false
locator_bar|bool|true
log_admin_commands|bool|true
max_block_modifications|int|32768
max_command_forks|int|65536
max_command_sequence_length|int|65536
max_entity_cramming|int|24
max_minecart_speed|int|8
max_snow_accumulation_height|int|1
mob_drops|bool|true
mob_explosion_drop_decay|bool|true
mob_griefing|bool|true
natural_health_regeneration|bool|true
player_movement_check|bool|true
players_nether_portal_creative_delay|int|0
players_nether_portal_default_delay|int|80
players_sleeping_percentage|int|100
projectiles_can_break_blocks|bool|true
pvp|bool|true
raids|bool|true
random_tick_speed|int|3
reduced_debug_info|bool|false
respawn_radius|int|10
show_advancement_messages|bool|true
show_death_messages|bool|true
spawner_blocks_work|bool|true
spawn_mobs|bool|true
spawn_monsters|bool|true
spawn_patrols|bool|true
spawn_phantoms|bool|true
spawn_wandering_traders|bool|true
spawn_wardens|bool|true
spectators_generate_chunks|bool|true
spread_vines|bool|true
tnt_explodes|bool|true
tnt_explosion_drop_decay|bool|false
universal_anger|bool|false
water_source_conversion|bool|true
keep_inventory|bool|false
send_command_feedback|bool|true"""
RULE_LIST = [tuple(l.split("|")) for l in GAMERULES.splitlines()]


def game11d_rule_commands(S):
    """GAME-11: `/gamerule` for all 57 rules of 26.3 (`max_minecart_speed` is an experiment-only rule and unknown to the command) run by an operator bot (one `chat_command` per tick): the query, a value of the wrong type
    (`bad`), the opposite value (booleans) or 5 (integers), the query again, an out-of-range integer (`-3`), the wrong type for the other kind
    (`true` for integers, `7` for booleans), an unknown rule (with and without a value), and the restore of the default. The command feedback / error texts (`system_chat`)
    and the rule-driven `game_event` packets are compared per tick. `send_command_feedback` is last (its own feedback is suppressed when it is
    switched off)."""
    S.rules(**RULES)
    S.extent = (-32, -32, 32, 32)
    bot = S.bot("Gv", 0.5, 0, 0.5)
    S.cmd("op {bot:Gv}", tick=1)
    seq = []
    for r, kind, default in RULE_LIST:
        alt = ("false" if default == "true" else "true") if kind == "bool" else "5"
        wrong = "7" if kind == "bool" else "true"
        seq += [f"gamerule {r}", f"gamerule {r} bad", f"gamerule {r} {alt}", f"gamerule {r}", f"gamerule {r} -3", f"gamerule {r} {wrong}",
                f"gamerule {r} {default}"]
    seq += ["gamerule no_such_rule", "gamerule no_such_rule true", "gamerule max_entity_cramming 2147483647",
            "gamerule max_entity_cramming 2147483648", "gamerule max_entity_cramming 0", "gamerule max_entity_cramming 24",
            "gamerule respawn_radius 10", "gamerule random_tick_speed 4096", "gamerule random_tick_speed 3"]
    for i, c in enumerate(seq):
        S.at(3 + i, lambda T, c=c: T.bot(bot).send("chat_command", C.W().string(c).bytes()))
    S.watch(bot, None, events=("system_chat", "game_event"),
            event_known=("commands.op.success", "D113: Pumpkin always relays console feedback (here the `/op` of the bot) to operators; the vanilla server runs with broadcast-console-to-ops=false"))
    S.ticks_override = 3 + len(seq) + 4


NOAI = "PersistenceRequired:1b,NoAI:1b,Silent:1b,NoGravity:1b,Rotation:[180f,0f]"


def _probes(S, n):
    return [S.summon("zombie", -6.5 + i % 14, 0, 6.5 + i // 14, NOAI + ",Invulnerable:1b", label=f"gp{i}_{S.idx}") for i in range(n)]


def _put(S, p, tick, expr, how="result"):
    S.cmd(f"execute store {how} entity {L.hyphen(p.uuid)} AbsorptionAmount float 1 {expr}", tick=tick)
    S.record(p, "AbsorptionAmount", mode="final")


def game11e_rule_effects(S):
    """GAME-11 (effects, switched at run time): `block_drops` (3 dirt blocks removed with `fill ... destroy`: item entities with the rule on, none off),
    `entity_drops` (an armor stand killed), `mob_drops` (a cow killed: some item entity), `fire_damage` (two pigs set on fire 25 ticks each, health
    after), `natural_health_regeneration` (a hurt survival bot's health every tick across 80 ticks, the rule off for the second half), `tnt_explodes`
    (a primed tnt next to a stone column: blocks left), `command_blocks_work` (a repeating command block adding to a score), `show_death_messages`
    (a bot is killed, the other bot's death chat with the rule on and off). Probes hold item counts, health and block counts."""
    S.rules(**{**RULES, "time": 18020, "max_block_modifications": 100000})
    S.extent = (-32, -32, 32, 32)
    a = S.bot("Ga", 0.5, 0, 0.5)
    b = S.bot("Gb", 4.5, 0, 0.5)
    ps = _probes(S, 20)
    pos = "execute positioned {x0} {y0} {z0} run "
    items = "@e[type=item,distance=..40]"
    # block_drops
    S.cmd(pos + "fill ~-4 ~ ~4 ~-2 ~ ~4 dirt", tick=2)
    S.cmd(pos + "fill ~-4 ~ ~4 ~-2 ~ ~4 air destroy", tick=3)
    _put(S, ps[0], 6, pos + f"execute if entity {items}")
    S.cmd(f"kill {items}", tick=7)
    S.cmd("gamerule block_drops false", tick=8)
    S.cmd(pos + "fill ~-4 ~ ~4 ~-2 ~ ~4 dirt", tick=9)
    S.cmd(pos + "fill ~-4 ~ ~4 ~-2 ~ ~4 air destroy", tick=10)
    _put(S, ps[1], 13, pos + f"execute if entity {items}")
    S.cmd("gamerule block_drops true", tick=14)
    # entity_drops (armor stand), mob_drops (cow)
    S.cmd(pos + "summon armor_stand ~3 ~ ~4 {Tags:[\"gs\"]}", tick=15)
    S.cmd("kill @e[tag=gs]", tick=16)
    _put(S, ps[2], 19, pos + f"execute if entity @e[type=item,distance=..40]")
    S.cmd(f"kill {items}", tick=20)
    S.cmd("gamerule entity_drops false", tick=21)
    S.cmd(pos + "summon armor_stand ~3 ~ ~4 {Tags:[\"gs\"]}", tick=22)
    S.cmd("kill @e[tag=gs]", tick=23)
    _put(S, ps[3], 26, pos + f"execute if entity {items}")
    S.cmd("gamerule entity_drops true", tick=27)
    S.cmd(pos + "summon cow ~5 ~ ~4 {Tags:[\"gc\"],PersistenceRequired:1b,NoAI:1b}", tick=28)
    S.cmd("kill @e[tag=gc]", tick=29)
    _put(S, ps[4], 32, pos + f"execute if entity {items}")
    S.cmd(f"kill {items}", tick=33)
    S.cmd("gamerule mob_drops false", tick=34)
    S.cmd(pos + "summon cow ~5 ~ ~4 {Tags:[\"gc\"],PersistenceRequired:1b,NoAI:1b}", tick=35)
    S.cmd("kill @e[tag=gc]", tick=36)
    _put(S, ps[5], 39, pos + f"execute if entity {items}")
    S.cmd("gamerule mob_drops true", tick=40)
    # fire_damage: two pigs set on fire
    pig1 = S.summon("pig", -3.5, 0, 6.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Fire:600s", tick=42)
    S.record(pig1, "Health", mode="final", tol=0.01)
    S.cmd("gamerule fire_damage false", tick=44)
    pig2 = S.summon("pig", -1.5, 0, 6.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Fire:600s", tick=45)
    S.record(pig2, "Health", mode="final", tol=0.01)
    S.cmd("gamerule fire_damage true", tick=75)
    # natural_health_regeneration: bot health every tick
    S.cmd("damage {bot:Gb} 8 minecraft:generic", tick=2)
    S.cmd("gamerule natural_health_regeneration false", tick=50)
    S.record(b, "Health", tol=0.01)
    S.cmd("gamerule natural_health_regeneration true", tick=88)
    # tnt_explodes
    S.fill(-14, 0, -12, -14, 4, -12, "stone")
    S.cmd("gamerule tnt_explodes false", tick=90)
    S.cmd(pos + "summon tnt ~-15 ~ ~-12 {fuse:2}", tick=91)
    _put(S, ps[6], 98, pos + "fill ~-14 ~ ~-12 ~-14 ~4 ~-12 stone replace stone")
    S.cmd("gamerule tnt_explodes true", tick=99)
    S.cmd(pos + "summon tnt ~-15 ~ ~-12 {fuse:2}", tick=100)
    _put(S, ps[7], 108, pos + "fill ~-14 ~ ~-12 ~-14 ~4 ~-12 stone replace stone")
    S.cmd(pos + "setblock ~-12 ~ ~-6 repeating_command_block[facing=up]{auto:1b,Command:\"scoreboard players add #cb gs 1\"}", tick=2)
    S.cmd("scoreboard objectives add gs dummy", tick=1)
    S.cmd("gamerule command_blocks_work false", tick=109)
    S.cmd("scoreboard players set #cb gs 0", tick=110)
    _put(S, ps[8], 120, "run scoreboard players get #cb gs")
    S.cmd("gamerule command_blocks_work true", tick=121)
    S.cmd("scoreboard players set #cb gs 0", tick=122)
    _put(S, ps[9], 132, "run scoreboard players get #cb gs")
    # show_death_messages
    S.cmd("kill {bot:Ga}", tick=135)
    S.at(139, lambda T: T.bot(a).respawn())
    S.cmd("gamerule show_death_messages false", tick=141)
    S.cmd("kill {bot:Ga}", tick=142)
    S.at(146, lambda T: T.bot(a).respawn())
    # the Pumpkin world starts from the finished vanilla run's level.dat: every rule must be back at its default by the end
    S.cmd("gamerule show_death_messages true", tick=149)
    S.watch(b, None, events=("system_chat", "player_combat_kill"))
    S.watch(a, None, events=("system_chat", "player_combat_kill"))


SCENARIOS = [("game11d_rule_commands", game11d_rule_commands, 3 + 7 * len(RULE_LIST) + 9 + 4), ("game11e_rule_effects", game11e_rule_effects, 152)]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
