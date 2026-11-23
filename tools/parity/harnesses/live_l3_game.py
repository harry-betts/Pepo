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
SERVER_PROPS = {"broadcast-console-to-ops": "false"}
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
            event_known=("commands.op.success", "D107: Pumpkin always relays console feedback (here the `/op` of the bot) to operators; the vanilla server runs with broadcast-console-to-ops=false"))
    S.ticks_override = 3 + len(seq) + 4


SCENARIOS = [("game11d_rule_commands", game11d_rule_commands, 3 + 7 * len(RULE_LIST) + 9 + 4)]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
