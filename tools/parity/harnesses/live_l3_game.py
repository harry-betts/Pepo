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
            event_known=[("chat.type.admin", "D113: Pumpkin always relays console feedback (the `/op` of the bot and every other console command of the scenario) to operators; the vanilla server runs with broadcast-console-to-ops=false"),
                         ("chat.type.advancement", "D58: advancement announcement of another scenario's bot in the same shared server run (its timing is compared by game11h_advancement_messages)")])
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


def game11f_more_rule_effects(S):
    """GAME-11 (effects, part 2, switched at run time): `pvp` (a bot hits another bot at full cooldown with the rule off, then on: the victim's health
    per tick), `drowning_damage` (a NoAI pig with no air in a water cell, rule off then on: health; `freeze_damage` of a mob in powder snow: see game11g)
    `lava_source_conversion` and `water_source_conversion` (two sources with a gap fed by a third: the gap becomes a source or not), `projectiles_can_break_blocks`
    (an arrow into a decorated pot: broken or not), `spawner_blocks_enabled` (a pig spawner with delay 1 near a bot: any pig at all, switched on at tick 60),
    `ender_pearls_vanish_on_death` (a pearl owned by a bot that dies: gone or kept) and `mob_griefing` (a primed creeper next to stone: any block lost).
    Probes hold booleans / counts / health read at the end of each experiment."""
    S.rules(**{**RULES, "time": 6000, "max_block_modifications": 100000})
    S.extent = (-32, -32, 32, 32)
    S.fill(-30, -1, -20, 30, -1, 14, "stone")
    a = S.bot("Ga", 0.5, 0, 0.5, yaw=0)
    b = S.bot("Gb", 0.5, 0, 2.5, yaw=180)
    ps = _probes(S, 24)
    pos = "execute positioned {x0} {y0} {z0} run "
    n = 0

    def hit(T):
        T.bot(a).look_at_entity(T.eid(b))
        T.bot(a).attack(T.eid(b))
    # pvp off then on (the hit at tick 20 does nothing, the hit at tick 60 hurts)
    S.cmd("gamerule pvp false", tick=2)
    S.at(20, hit)
    S.cmd("gamerule pvp true", tick=40)
    S.at(60, hit)
    S.record(b, "Health", tol=0.01)
    # drowning: pigs without air in water, rule off first
    S.fill(-24, 0, 6, -22, 3, 8, "water")
    pig_d = S.summon("pig", -23.5, 1, 7.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Air:-19s", tick=3)
    S.cmd("gamerule drowning_damage false", tick=2)
    S.cmd("gamerule drowning_damage true", tick=50)
    S.fill(-18, 0, 6, -16, 3, 8, "water")
    pig_d2 = S.summon("pig", -17.5, 1, 7.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b,Air:-19s", tick=52)
    S.record(pig_d, "Health", mode="final", tol=0.01)
    S.record(pig_d2, "Health", mode="final", tol=0.01)
    # source conversion: two sources with a one cell gap between them over solid ground; the rule is switched before each build
    conv = (("lava", "lava_source_conversion", 4, 8, 3, None), ("lava", "lava_source_conversion", 4, 13, 35, "true"),
            ("water", "water_source_conversion", 12, 8, 3, None), ("water", "water_source_conversion", 12, 13, 35, "false"))
    for fluid, rule, X, Z, t, val in conv:
        S.fill(X - 1, 0, Z - 1, X + 3, 1, Z + 1, "stone")
        S.fill(X, 0, Z, X + 2, 1, Z, "air")
        if val:
            S.cmd(f"gamerule {rule} {val}", tick=t - 1)
        S.cmd(pos + f"setblock ~{X} ~ ~{Z} {fluid}", tick=t)
        S.cmd(pos + f"setblock ~{X + 2} ~ ~{Z} {fluid}", tick=t)
    S.cmd("gamerule lava_source_conversion false", tick=70)
    S.cmd("gamerule water_source_conversion true", tick=70)
    # decorated pot hit by an arrow
    S.block(18, 0, -6, "decorated_pot")
    S.block(24, 0, -6, "decorated_pot")
    S.cmd("gamerule projectiles_can_break_blocks false", tick=2)
    S.cmd(pos + "summon arrow ~18.5 ~0.4 ~-10 {Motion:[0.0d,0.0d,1.0d],NoGravity:1b,pickup:0b}", tick=6)
    S.cmd("gamerule projectiles_can_break_blocks true", tick=20)
    S.cmd(pos + "summon arrow ~24.5 ~0.4 ~-10 {Motion:[0.0d,0.0d,1.0d],NoGravity:1b,pickup:0b}", tick=22)
    # spawner (rule off, then on)
    S.block(-20, 0, -10, 'spawner{Delay:1s,SpawnData:{entity:{id:"minecraft:pig",Tags:["sp"],Silent:1b}},SpawnPotentials:[{weight:1,data:{entity:{id:"minecraft:pig",Tags:["sp"],Silent:1b}}}],MinSpawnDelay:20s,MaxSpawnDelay:20s,SpawnCount:4s,MaxNearbyEntities:20s,RequiredPlayerRange:60s,SpawnRange:4s}')
    S.cmd("gamerule spawner_blocks_work false", tick=2)
    S.cmd("gamerule spawner_blocks_work true", tick=60)
    # ender pearl and a dying bot
    c = S.bot("Gc", 6.5, 0, -10.5, yaw=0)
    S.cmd("gamerule ender_pearls_vanish_on_death false", tick=2)
    S.cmd(pos + "summon ender_pearl ~6.5 ~3 ~-10.5 {Owner:[I;%s],NoGravity:1b,Motion:[0.0d,0.0d,0.0d],Tags:[\"pe\"]}" % _ints_g(c), tick=5)
    S.cmd("kill {bot:Gc}", tick=10)
    S.at(14, lambda T: T.bot(c).respawn())
    S.cmd("gamerule ender_pearls_vanish_on_death true", tick=20)
    S.cmd(pos + "summon ender_pearl ~6.5 ~3 ~-10.5 {Owner:[I;%s],NoGravity:1b,Motion:[0.0d,0.0d,0.0d],Tags:[\"pf\"]}" % _ints_g(c), tick=25)
    S.cmd("kill {bot:Gc}", tick=30)
    S.at(34, lambda T: T.bot(c).respawn())
    # mob griefing: creepers next to a stone wall
    S.fill(-30, 0, -16, -26, 3, -16, "stone")
    S.cmd("gamerule mob_griefing false", tick=2)
    S.cmd(pos + "summon creeper ~-28 ~ ~-14 {Fuse:1,ignited:1b,ExplosionRadius:3b,NoAI:1b,Silent:1b}", tick=40)
    S.cmd("gamerule mob_griefing true", tick=60)
    S.fill(-24, 0, -16, -20, 3, -16, "stone")
    S.cmd(pos + "summon creeper ~-22 ~ ~-14 {Fuse:1,ignited:1b,ExplosionRadius:3b,NoAI:1b,Silent:1b}", tick=62)
    # probes at the end (tick 110)
    T_END = 110
    put = lambda i, e, how="result": _put(S, ps[i], T_END, e, how)
    put(0, pos + "execute if entity @e[tag=sp,distance=..60]", "success")
    put(1, pos + "execute if block ~18 ~ ~-6 decorated_pot", "success")
    put(2, pos + "execute if block ~24 ~ ~-6 decorated_pot", "success")
    for k, (blk, X, Z) in enumerate((("lava", 4, 8), ("lava", 4, 13), ("water", 12, 8), ("water", 12, 13))):
        put(3 + k, pos + f"execute if block ~{X + 1} ~ ~{Z} {blk}[level=0]", "success")
    put(9, pos + "execute if entity @e[tag=pe]", "success")
    put(10, pos + "execute if entity @e[tag=pf]", "success")
    put(11, pos + "fill ~-30 ~ ~-16 ~-26 ~3 ~-16 stone replace stone", "result")
    put(12, pos + "fill ~-24 ~ ~-16 ~-20 ~3 ~-16 stone replace stone", "result")
    S.watch(b, None, "health")
    S.watch(a, None, events=("system_chat",))


def game11g_freeze_damage(S):
    """GAME-11 (`freeze_damage`): NoAI pigs standing in powder snow (3 ticks to the first frozen tick, fully frozen after 140, then one point every
    40 ticks), one with the rule off for the whole run and one with the rule on (vanilla only gates the damage of PLAYERS with the rule, a mob
    freezes either way), and a bot in the snow with the rule switched at run time. Health of every pig per tick."""
    S.rules(**{**RULES, "time": 6000, "freeze_damage": False})
    S.extent = (-32, -32, 32, 32)
    S.fill(-12, -1, -6, 12, -1, 10, "stone")
    pigs = []
    for i in range(2):
        x = -6 + 6 * i
        S.fill(x - 1, 0, 3, x + 1, 2, 5, "stone")
        S.fill(x, 0, 4, x, 2, 4, "powder_snow")
        pigs.append(S.summon("pig", x + 0.5, 0.01, 4.5, "PersistenceRequired:1b,NoAI:1b,Silent:1b", tick=3))
    # the rule is switched on after the first damage tick (162)
    S.cmd("gamerule freeze_damage true", tick=190)
    for pig in pigs:
        S.record(pig, "Health", "TicksFrozen", tol=0.01)
    S.watch(S.bot("Gf", 0.5, 0, 0.5, yaw=0), None, "health")


def game11h_advancement_messages(S):
    """GAME-11 / CMD-07 (`show_advancement_messages`, vanilla `PlayerAdvancements.award` announce gate): an announcing advancement
    (`story/mine_stone`) is granted with the rule off (no chat line to anyone), revoked, then granted again with the rule on (the
    `chat.type.advancement.task` line reaches both bots). The `/advancement` feedback to the operator is a separate line and is recorded
    too. Compared: `system_chat` of both bots per tick."""
    S.rules(**{**RULES, "time": 6000})
    a = S.bot("Ga", 0.5, 0, 0.5)
    b = S.bot("Gb", 2.5, 0, 0.5)
    S.cmd("gamerule show_advancement_messages false", tick=2)
    S.cmd("advancement grant {bot:Ga} only minecraft:story/mine_stone", tick=4)
    S.cmd("advancement revoke {bot:Ga} only minecraft:story/mine_stone", tick=8)
    S.cmd("gamerule show_advancement_messages true", tick=10)
    S.cmd("advancement grant {bot:Ga} only minecraft:story/mine_stone", tick=12)
    S.watch(a, None, events=("system_chat",))
    S.watch(b, None, events=("system_chat",))


def cmd07_rule_command_block_output(S):
    """CMD-07 (`command_block_output`, vanilla `BaseCommandBlock.shouldInformAdmins`): an operator bot watches the chat while an impulse
    command block set to `auto` runs `scoreboard players set` once per placement: with the rule off no `chat.type.admin` line reaches the
    operator, with the rule on the line does. Compared: `system_chat` of the operator per tick."""
    S.rules(**{**RULES, "time": 6000})
    S.extent = (-32, -32, 32, 32)
    a = S.bot("Ga", 0.5, 0, 0.5)
    S.cmd("op {bot:Ga}", tick=1)
    S.cmd("scoreboard objectives add gs dummy", tick=1)
    S.cmd("gamerule command_block_output false", tick=3)
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~5 ~ ~5 command_block{auto:1b,Command:\"scoreboard players set #cb gs 3\"}", tick=5)
    S.cmd("gamerule command_block_output true", tick=10)
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~7 ~ ~5 command_block{auto:1b,Command:\"scoreboard players set #cb gs 4\"}", tick=12)
    S.watch(a, None, events=("system_chat",),
            event_known=('"Server"', "D113: Pumpkin always relays console feedback (here the `/op` of the bot) to operators; the vanilla server runs with broadcast-console-to-ops=false"))


def cmd07_rule_forgive_dead_players(S):
    """CMD-07 (`forgive_dead_players`, vanilla `NeutralMob.playerDied` through `ServerPlayer.die`): a NoAI zombified piglin and a NoAI bee,
    each angry at the bot (`angry_at`, `anger_end_time`), next to it: the bot is killed (keepInventory) with the rule off (the grudge of the
    first pair stays), then the second pair gets its grudge and the bot dies again with the rule on (forgiven). The grudge fields of every
    mob are compared per tick."""
    S.rules(**{**RULES, "time": 6000})
    S.extent = (-32, -32, 32, 32)
    a = S.bot("Ga", 0.5, 0, 0.5)
    ints = _ints_g(a)
    nb = f"PersistenceRequired:1b,NoAI:1b,Silent:1b,Invulnerable:1b,angry_at:[I;{ints}],anger_end_time:900000L"
    m = [S.summon("zombified_piglin", 2.5, 0, 2.5, nb, tick=1), S.summon("bee", 3.5, 0, 2.5, nb, tick=1)]
    S.cmd("gamerule forgive_dead_players false", tick=3)
    S.cmd("kill {bot:Ga}", tick=8)
    S.at(14, lambda T: T.bot(a).respawn())
    S.cmd("gamerule forgive_dead_players true", tick=16)
    m2 = [S.summon("zombified_piglin", 2.5, 0, 4.5, nb, tick=18), S.summon("bee", 3.5, 0, 4.5, nb, tick=18)]
    S.cmd("kill {bot:Ga}", tick=22)
    S.at(28, lambda T: T.bot(a).respawn())
    for e in m + m2:
        S.record(e, "angry_at", "anger_end_time")


def cmd07_rule_mob_explosion_drop_decay(S):
    """CMD-07 (`mob_explosion_drop_decay`, vanilla `Explosion.getDestroyType`): a primed NoAI creeper next to a 7x5x7 stone cube. Vanilla
    drops every destroyed block with the rule off and 1 in 3 (radius 3) with the rule on. The explosion shape is a random draw (D1), so the
    probes hold the invariants: the item count (sum of `Item.count`) equals the number of destroyed blocks with the rule off, and is
    smaller with the rule on."""
    S.rules(**{**RULES, "time": 6000, "max_block_modifications": 100000})
    S.extent = (-32, -32, 32, 32)
    S.bot("Ga", 0.5, 0, 0.5)
    S.fill(-32, -1, -24, -8, -1, -8, "obsidian")
    S.fill(-30, 0, -20, -24, 4, -14, "stone")
    S.fill(-20, 0, -20, -14, 4, -14, "stone")
    ps = _probes(S, 2)
    pos = "execute positioned {x0} {y0} {z0} run "
    cre = "{Fuse:1,ignited:1b,ExplosionRadius:3b,NoAI:1b,Silent:1b}"
    S.cmd("scoreboard objectives add t dummy", tick=1)
    S.cmd("gamerule mob_explosion_drop_decay false", tick=2)
    S.cmd(pos + "summon creeper ~-27 ~ ~-13 " + cre, tick=10)
    S.cmd("scoreboard players set #d t 245", tick=30)
    S.cmd(pos + "execute store result score #r t run fill ~-30 ~ ~-20 ~-24 ~4 ~-14 air replace stone", tick=31)
    S.cmd("scoreboard players operation #d t -= #r t", tick=32)
    S.cmd(pos + "execute as @e[type=item,distance=..40] store result score @s t run data get entity @s Item.count", tick=33)
    S.cmd("scoreboard players set #tot t 0", tick=34)
    S.cmd(pos + "execute as @e[type=item,distance=..40] run scoreboard players operation #tot t += @s t", tick=35)
    _put(S, ps[0], 37, "run execute if score #tot t = #d t", "success")
    S.cmd(pos + "kill @e[type=item,distance=..40]", tick=40)
    S.cmd("gamerule mob_explosion_drop_decay true", tick=41)
    S.cmd(pos + "summon creeper ~-17 ~ ~-13 " + cre, tick=42)
    S.cmd("scoreboard players set #d t 245", tick=62)
    S.cmd(pos + "execute store result score #r t run fill ~-20 ~ ~-20 ~-14 ~4 ~-14 air replace stone", tick=63)
    S.cmd("scoreboard players operation #d t -= #r t", tick=64)
    S.cmd(pos + "execute as @e[type=item,distance=..40] store result score @s t run data get entity @s Item.count", tick=65)
    S.cmd("scoreboard players set #tot t 0", tick=66)
    S.cmd(pos + "execute as @e[type=item,distance=..40] run scoreboard players operation #tot t += @s t", tick=67)
    _put(S, ps[1], 69, "run execute if score #tot t < #d t", "success")


def cmd07_rule_global_sound_events(S):
    """CMD-07 (`global_sound_events`, vanilla `ServerLevel.globalLevelEvent`): a NoAI wither with a 5 tick invulnerability finishes its spawn
    (level event 1023) twice, once with the rule on and once with it off. A bot beside it hears both; a bot 150 blocks away hears the
    event only with the rule on (the global event reaches every player of the level, the local one only players within 64 blocks).
    Compared: `level_event` packets of both bots per tick."""
    S.rules(**{**RULES, "time": 6000})
    S.extent = (-32, -32, 32, 32)
    S.near_any = True
    a = S.bot("Ga", 0.5, 0, 0.5)
    f = S.bot("Gf", 150.5, 0, 0.5)
    pos = "execute positioned {x0} {y0} {z0} run "
    w = "{NoAI:1b,Silent:0b,Invul:5,PersistenceRequired:1b,Tags:[\"w\"]}"
    S.cmd(pos + "summon wither ~-10 ~ ~-10 " + w, tick=5)
    S.cmd(pos + "kill @e[type=wither,distance=..40]", tick=30)
    S.cmd("gamerule global_sound_events false", tick=32)
    S.cmd(pos + "summon wither ~-10 ~ ~-10 " + w, tick=35)
    S.cmd(pos + "kill @e[type=wither,distance=..40]", tick=60)
    S.cmd("gamerule global_sound_events true", tick=62)
    for h in (a, f):
        S.watch(h, None, events=("level_event",))


def cmd07_rule_player_movement_check(S):
    """CMD-07 (`player_movement_check`, vanilla `ServerGamePacketListenerImpl.shouldCheckPlayerMovement`): with the rule off a bot that
    reports a 14 block jump in one tick (refused with a teleport back when the rule is on, `l2_move_entity` `move03`) is accepted and its
    position stays; the new-collision test is not gated by the rule (wall case: `move03`). Compared: `Pos` and the `player_position` packets
    per tick. `elytra_movement_check` is the same gate for a gliding player and is not driven (D2: client-authoritative movement; a gliding
    bot cannot be scripted)."""
    S.rules(**{**RULES, "time": 6000, "player_movement_check": False})
    S.extent = (-32, -32, 32, 32)
    a = S.bot("Ma", -6.5, 0, -6.5, yaw=-90)

    def jump(T):
        x, y, z = T.bot(a).pos
        T.bot(a).move(x=x + 14.0, y=y, z=z, on_ground=True)
    S.at(5, jump)
    S.every(8, 22, lambda T: T.bot(a).move(x=T.bot(a).pos[0] + 0.2, y=T.bot(a).pos[1], z=T.bot(a).pos[2], on_ground=True))
    S.record(a, "Pos", tol=1e-3)
    S.watch(a, None, events=("player_position",))


def _ints_g(h):
    return ",".join(str(int(h.uuid[i:i + 8], 16) - (1 << 32) if int(h.uuid[i:i + 8], 16) >= 1 << 31 else int(h.uuid[i:i + 8], 16))
                    for i in range(0, 32, 8))


def cmd07_rule_block_explosion_drop_decay(S):
    """CMD-07 (`block_explosion_drop_decay`, vanilla `Explosion.getDestroyType` for `BLOCK` interactions): a charged respawn anchor used in the
    overworld explodes next to a stone block, once with the rule off (every destroyed block drops: item count equals destroyed count) and once
    with the rule on (fewer). Shape and drop draws are random (D1), the probes hold those invariants one tick after the blast."""
    S.rules(**{**RULES, "time": 6000, "max_block_modifications": 100000})
    S.extent = (-48, -32, 32, 32)
    a = S.bot("Ga", 0.5, 0, 0.5)
    b = S.bot("Gb", 14.5, 0, 0.5)
    S.fill(-6, -1, -6, 20, -1, 6, "obsidian")
    ps = _probes(S, 2)
    pos = "execute positioned {x0} {y0} {z0} run "
    S.cmd("effect give {bot:Ga} resistance 100 4 true", tick=1)
    S.cmd("effect give {bot:Gb} resistance 100 4 true", tick=1)
    S.cmd("scoreboard objectives add t dummy", tick=1)
    for i, (bot, x, rule) in enumerate(((a, 0, "false"), (b, 14, "true"))):
        t = 3 + 30 * i
        S.fill(x - 1, 0, 3, x + 1, 2, 4, "stone")
        S.block(x, 0, 2, "respawn_anchor[charges=1]")
        S.cmd("gamerule block_explosion_drop_decay " + rule, tick=t)
        S.at(t + 5, lambda T, bot=bot, x=x: T.bot(bot).use_item_on(*S.abs(x, 0, 2), face=1))
        S.cmd("scoreboard players set #d t 18", tick=t + 7)
        S.cmd(pos + "execute store result score #r t run fill ~%d ~ ~3 ~%d ~2 ~4 air replace stone" % (x - 1, x + 1), tick=t + 8)
        S.cmd("scoreboard players operation #d t -= #r t", tick=t + 9)
        S.cmd("scoreboard players set #tot t 0", tick=t + 10)
        sel = '@e[type=item,distance=..8,nbt={Item:{id:"minecraft:stone"}}]'
        at = "execute positioned {x0} {y0} {z0} positioned ~%d ~1 ~3 " % x
        S.cmd(at + "as " + sel + " store result score @s t run data get entity @s Item.count", tick=t + 11)
        S.cmd(at + "as " + sel + " run scoreboard players operation #tot t += @s t", tick=t + 12)
        _put(S, ps[i], t + 14, "run execute if score #d t matches 1.. if score #tot t %s #d t" % ("=" if rule == "false" else "<"), "success")
        S.cmd(at + "run kill @e[type=item,distance=..8]", tick=t + 16)


def cmd07_rule_universal_anger(S):
    """CMD-07 (`universal_anger`, vanilla `ResetUniversalAngerTargetGoal`): a zombified piglin hit by a player keeps `angry_at` that player with
    the rule off; with the rule on a hit makes it forget the specific player (`angry_at` gone) while its anger timer keeps running. Presence of
    both NBT keys probed 10 ticks after each hit (the anger duration is a random draw, D1)."""
    S.rules(**{**RULES, "time": 18000})
    S.extent = (-32, -32, 32, 32)
    S.bot("Ga", 0.5, 0, 0.5)
    S.cmd("effect give {bot:Ga} resistance 100 4 true", tick=1)
    ps = _probes(S, 4)
    nb = "PersistenceRequired:1b,Silent:1b,CanPickUpLoot:0b,attributes:[{id:\"minecraft:movement_speed\",base:0.0d}]"
    z0 = S.summon("zombified_piglin", -10.5, 0, 0.5, nb, tick=2, label="ua0_%d" % S.idx)
    z1 = S.summon("zombified_piglin", 10.5, 0, 0.5, nb, tick=2, label="ua1_%d" % S.idx)
    for i, (z, rule) in enumerate(((z0, "false"), (z1, "true"))):
        t = 6 + 24 * i
        S.cmd("gamerule universal_anger " + rule, tick=t)
        S.cmd("damage %s 1 minecraft:player_attack by {bot:Ga}" % L.hyphen(z.uuid), tick=t + 4)
        _put(S, ps[2 * i], t + 16, "if data entity %s angry_at" % L.hyphen(z.uuid), "success")
        _put(S, ps[2 * i + 1], t + 17, "if data entity %s anger_end_time" % L.hyphen(z.uuid), "success")
    S.cmd("gamerule universal_anger false", tick=52)


def cmd07_rule_spectators_generate_chunks(S):
    """CMD-07 (`spectators_generate_chunks`, vanilla `ChunkMap.skipPlayer`): a spectator teleported to far, unvisited ground loads no chunks with the
    rule off (`execute if loaded` fails 40 ticks later) and does with the rule on."""
    S.rules(**{**RULES, "time": 6000})
    S.extent = (-16, -16, 16, 16)
    a = S.bot("Ga", 0.5, 0, 0.5)
    ps = _probes(S, 2)
    S.cmd("forceload add {x0} {z0}", tick=1)
    S.cmd("gamemode spectator {bot:Ga}", tick=2)
    S.cmd("gamerule spectators_generate_chunks false", tick=3)
    S.cmd("tp {bot:Ga} 3000 100 3000", tick=5)
    _put(S, ps[0], 60, "if loaded 3000 100 3000", "success")
    S.cmd("gamerule spectators_generate_chunks true", tick=62)
    S.cmd("tp {bot:Ga} 3000 100 -3000", tick=64)
    _put(S, ps[1], 160, "if loaded 3000 100 -3000", "success")
    S.cmd("tp {bot:Ga} {x0} {y0} {z0}", tick=162)
    S.cmd("gamemode survival {bot:Ga}", tick=163)


def cmd07_rule_spawn_wardens(S):
    """CMD-07 (`spawn_wardens`, vanilla `SculkShriekerBlockEntity.canRespond`): a shrieker with `can_summon` next to a bot that keeps placing blocks
    summons no warden and gives no darkness with the rule off (the same layout with the rule on is `mob14cg_shrieker_summons_warden`)."""
    S.rules(**{**RULES, "time": 18000, "keep_inventory": True})
    S.extent = (-48, -48, 48, 48)
    bot = S.bot("Sh", 0.5, 0, 0.5, yaw=0)
    S.cmd("gamerule spawn_wardens false", tick=1)
    S.block(0, 0, -2, "sculk_shrieker[can_summon=true]")
    S.cmd("item replace entity {bot:Sh} hotbar.0 with stone 64", tick=1)
    for i, (x, z) in enumerate([(x, z) for z in (1, 2, 3, 4) for x in (-3, -2, -1, 1, 2, 3)]):
        X, Y, Z = S.abs(x, -1, z)
        S.at(10 + i * 40, lambda T, X=X, Y=Y, Z=Z: (T.bot(bot).look_at(X + 0.5, Y + 1.0, Z + 0.5), T.bot(bot).use_item_on(X, Y, Z, face=1)))
    S.watch(bot, "warden#1", "present", mode="ever")
    S.watch(bot, None, "effects", mode="ever")
    S.cmd("gamerule spawn_wardens true", tick=990)
    S.ticks_override = 995


def cmd07_rule_raids(S):
    """CMD-07 (`raids`, vanilla `BadOmenMobEffect.applyEffectTick`): Bad Omen in a claimed village does not turn into Raid Omen with the rule off;
    switching the rule on lets it turn."""
    S.rules(difficulty="normal", time=1000, keep_inventory=True, respawn_radius=0, spawn_mobs=False)
    S.extent = (-48, -48, 48, 48)
    S.fill(-40, -1, -40, 40, -1, 40, "stone")
    S.bot("Ra", 0.5, 0, -1.5)
    ps = _probes(S, 2)
    S.cmd("gamerule raids false", tick=1)
    S.block(0, 0, 3, "bell[attachment=floor,facing=north]")
    jobs = [("composter", "farmer", 3), ("lectern[facing=south]", "librarian", -3), ("loom[facing=south]", "shepherd", 6), ("blast_furnace[facing=south]", "armorer", -6)]
    for i, (blk, prof, x) in enumerate(jobs):
        S.block(x, 0, 3, blk)
        bx = -12 + 8 * i
        S.block(bx, 0, 12, "red_bed[facing=south,part=foot]")
        S.block(bx, 0, 13, "red_bed[facing=south,part=head]")
        S.summon("villager", x + 0.5, 0, 1.5, NOAI.replace("NoAI:1b", "NoAI:0b") + ',VillagerData:{profession:"minecraft:%s",level:1,type:"minecraft:plains"}' % prof,
                 label="rr%d_%d" % (i, S.idx))
    S.cmd("effect give {bot:Ra} minecraft:bad_omen 600 0 true", tick=120)
    _put(S, ps[0], 180, 'if entity @a[nbt={active_effects:[{id:"minecraft:raid_omen"}]}]', "success")
    S.cmd("gamerule raids true", tick=182)
    _put(S, ps[1], 220, 'if entity @a[nbt={active_effects:[{id:"minecraft:raid_omen"}]}]', "success")
    S.cmd("effect clear {bot:Ra}", tick=222)
    S.ticks_override = 226


SCENARIOS = [("game11d_rule_commands", game11d_rule_commands, 3 + 7 * len(RULE_LIST) + 9 + 4), ("game11e_rule_effects", game11e_rule_effects, 152),
             ("game11f_more_rule_effects", game11f_more_rule_effects, 112),
             ("game11g_freeze_damage", game11g_freeze_damage, 260), ("game11h_advancement_messages", game11h_advancement_messages, 24),
             ("cmd07_rule_command_block_output", cmd07_rule_command_block_output, 22),
             ("cmd07_rule_forgive_dead_players", cmd07_rule_forgive_dead_players, 36),
             ("cmd07_rule_mob_explosion_drop_decay", cmd07_rule_mob_explosion_drop_decay, 75),
             ("cmd07_rule_global_sound_events", cmd07_rule_global_sound_events, 70),
             ("cmd07_rule_player_movement_check", cmd07_rule_player_movement_check, 30),
             ("cmd07_rule_block_explosion_drop_decay", cmd07_rule_block_explosion_drop_decay, 66),
             ("cmd07_rule_universal_anger", cmd07_rule_universal_anger, 56),
             ("cmd07_rule_spectators_generate_chunks", cmd07_rule_spectators_generate_chunks, 168),
             ("cmd07_rule_spawn_wardens", cmd07_rule_spawn_wardens, 995),
             ("cmd07_rule_raids", cmd07_rule_raids, 226)]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
