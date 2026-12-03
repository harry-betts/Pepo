"""Live L2 traces for the PLAYER, GAME and NET families (vanilla 26.3 server vs Pumpkin, bots). Pass B: full per-tick
comparison of player state (NBT every tick, the state each bot folds from its packets) and of the packets themselves
(multisets per tick, tolerance 0). New decoders in `tools/parity/bot/decode.py` back this file: `map_item_data` (map id,
scale, lock, decorations, md5 of the colour patch) and a raw byte-for-byte comparison of packets whose content is fixed by
the command or action that causes them (titles, action bar, dialogs, team/objective/score sync, tab list, abilities,
disguised chat, ...), plus decoded `boss_event` updates (progress, style, flags).

Scenarios that change game rules, make players join/leave (chat broadcasts to everybody) or skip the night put a
harmless sentinel game rule (its default value) in `S.rules`: the corpus runs scenarios with identical rules in one
server, so the sentinel gives them their own server run and keeps global effects away from other scenarios.

A data pack (`DATAPACKS`, identical on both servers) provides predicates, a loot table and advancements. Written
without being run: the coordinator debugs. Machinery: `tools/parity/live_lib.py`, METHODS.md "Writing a live
scenario"; `LIVE_ONLY=<name,...>`, `LIVE_TICKS=n`, `LIVE_DUMP=<file>`.

Scenario docstring heads name every row the scenario covers (`tools/parity/raise_l2.py` maps head -> rows)."""
import json
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[0]))
sys.path.insert(0, str(HERE.parents[0] / "bot"))
sys.path.insert(0, str(HERE))
import live_lib as L  # noqa: E402
import live_misc2 as M  # noqa: E402
import l2_common as C  # noqa: E402
from live_conn import rejoin, tolerant  # noqa: E402
from proto import W  # noqa: E402

import decode as _D  # noqa: E402


def _show_dialog(b, ctx):
    """`show_dialog`: Holder<Dialog> (varint 0 + inline NBT). Decoded to values instead of raw bytes: vanilla writes the
    compound keys in Java `HashMap` order, which no client can see, so the byte order is not compared."""
    d = {"holder": b.varint(), "dialog": b.nbt()}
    left = b.rest()
    if left:
        d["_left"] = left.hex()
    return d


_D.DECODERS["show_dialog"] = _show_dialog

NAME = "l2_player_game_net"
AREA = "L2 player state, game systems (predicates, advancements, chat, events, maps, boss bars, rules, dialogs) and network packets (live, bot)"

RULES = dict(difficulty="normal", time=6000)
P = "PersistenceRequired:1b"
NOAI = P + ",NoAI:1b,Silent:1b,Rotation:[0f,0f]"
HELM = ',equipment:{head:{id:"minecraft:stone",count:1}}'
NO_RANDOM = ("pitch", "seed")
PRE = "execute positioned {x0} {y0} {z0} run "


def bn(S, bot):
    return bot.label[:-len(str(S.idx))]


def give(S, bot, slot, item, tick=1):
    S.cmd("item replace entity {bot:%s} %s with %s" % (bn(S, bot), slot, item), tick=tick)


def U(h):
    return L.hyphen(h.uuid)


def pr(S, k):
    """Probe zombie k (unique label) on a grid behind the bots; `M.store` writes a command result into its AbsorptionAmount."""
    return S.summon("zombie", -7.5 + k % 15, 0, 6.5 + 2 * (k // 15), NOAI, label=f"gp{k}_{S.idx}")


def away(S, label="Aw", x=-7.5, z=-7.5, mode="survival"):
    return S.bot(label, x, 0, z, gamemode=mode)


def adv(title, icon, criteria, parent=None, rewards=None, announce=True, requirements=None):
    d = {"display": {"icon": {"id": icon}, "title": title, "description": title, "announce_to_chat": announce,
                     "show_toast": False, "hidden": False}, "criteria": criteria}
    if not parent:  # 26.3: only advancement roots may have a background
        d["display"]["background"] = "minecraft:gui/advancements/backgrounds/stone"
    if parent:
        d["parent"] = parent
    if rewards:
        d["rewards"] = rewards
    if requirements:
        d["requirements"] = requirements
    return json.dumps(d)


def inv(item):
    return {"trigger": "minecraft:inventory_changed", "conditions": {"items": [{"items": item}]}}


def ent(flag_pred):
    # 26.3: the entity predicate is a map of entity sub-predicate ids (minecraft:flags, minecraft:equipment, ...)
    return json.dumps({"type": "minecraft:entity_properties", "entity": "this",
                       "predicate": {"minecraft:" + k: v for k, v in flag_pred.items()}})


REF = lambda n: "parity:" + n  # 26.3: a predicate reference is the plain resource location string  # noqa: E731

DATAPACKS = {
    "l2_pack": {
        "pack.mcmeta": json.dumps({"pack": {"description": "l2 player/game", "min_format": 121, "max_format": 121}}),
        "data/parity/predicate/p_sneak.json": ent({"flags": {"is_sneaking": True}}),
        "data/parity/predicate/p_sprint.json": ent({"flags": {"is_sprinting": True}}),
        "data/parity/predicate/p_fire.json": ent({"flags": {"is_on_fire": True}}),
        "data/parity/predicate/p_stick.json": ent({"equipment": {"mainhand": {"items": "minecraft:stick"}}}),
        "data/parity/predicate/p_stone.json": ent({"equipment": {"mainhand": {"items": "minecraft:stone"}}}),
        "data/parity/predicate/p_day.json": json.dumps({"type": "minecraft:time_check", "clock": "minecraft:overworld", "value": {"min": 0, "max": 11999}, "period": 24000}),
        "data/parity/predicate/p_night.json": json.dumps({"type": "minecraft:time_check", "clock": "minecraft:overworld", "value": {"min": 13000, "max": 23000}, "period": 24000}),
        "data/parity/predicate/p_high.json": json.dumps({"type": "minecraft:location_check", "predicate": {"position": {"y": {"min": 150}}}}),
        "data/parity/predicate/p_low.json": json.dumps({"type": "minecraft:location_check", "predicate": {"position": {"y": {"max": 100}}}}),
        "data/parity/predicate/p_overworld.json": json.dumps({"type": "minecraft:location_check", "predicate": {"dimension": "minecraft:overworld"}}),
        "data/parity/predicate/p_clear.json": json.dumps({"type": "minecraft:weather_check", "raining": False}),
        "data/parity/predicate/p_rain.json": json.dumps({"type": "minecraft:weather_check", "raining": True}),
        "data/parity/predicate/p_not_sneak.json": json.dumps({"type": "minecraft:inverted", "term": REF("p_sneak")}),
        "data/parity/predicate/p_any.json": json.dumps({"type": "minecraft:any_of", "terms": [REF("p_sneak"), REF("p_stick")]}),
        "data/parity/predicate/p_all.json": json.dumps({"type": "minecraft:all_of", "terms": [REF("p_sneak"), REF("p_stick")]}),
        "data/parity/predicate/p_score.json": json.dumps({"type": "minecraft:int_value_check", "value": {"type": "minecraft:score", "target": "this", "score": "ps", "fallback": 0},
                                                           "test": {"min": 5, "max": 10}}),
        "data/parity/predicate/p_score_hi.json": json.dumps({"type": "minecraft:int_value_check", "value": {"type": "minecraft:score", "target": "this", "score": "ps", "fallback": 0},
                                                              "test": {"min": 11}}),
        "data/parity/predicate/p_scores.json": json.dumps({"type": "minecraft:entity_scores", "entity": "this", "scores": {"ps": {"min": 7, "max": 7}}}),
        "data/parity/predicate/p_always.json": json.dumps({"type": "minecraft:random_chance", "chance": 1.0}),
        "data/parity/predicate/p_never.json": json.dumps({"type": "minecraft:random_chance", "chance": 0.0}),
        "data/parity/predicate/p_const_range.json": json.dumps({"type": "minecraft:int_value_check", "value": 5, "test": {"min": 5, "max": 5}}),
        "data/parity/loot_table/cond.json": json.dumps({"type": "minecraft:chest", "pools": [
            {"rolls": 1, "entries": [
                {"type": "minecraft:item", "name": "minecraft:stone", "condition": REF("p_sneak")},
                {"type": "minecraft:item", "name": "minecraft:dirt", "condition": REF("p_not_sneak")}]},
            {"rolls": 1, "condition": REF("p_stick"), "entries": [{"type": "minecraft:item", "name": "minecraft:diamond"}]},
            {"rolls": 2, "bonus_rolls": 0, "entries": [{"type": "minecraft:item", "name": "minecraft:apple",
                                                          "modifier": {"type": "minecraft:set_count", "count": 3}}]},
            {"rolls": 1, "entries": [{"type": "minecraft:alternatives", "children": [
                {"type": "minecraft:item", "name": "minecraft:emerald", "condition": REF("p_never")},
                {"type": "minecraft:item", "name": "minecraft:coal"}]}]}]}),
        "data/parity/advancement/a_root.json": adv("Root", "minecraft:stone", {"t": {"trigger": "minecraft:tick"}}),
        "data/parity/advancement/a_child.json": adv("Child", "minecraft:diamond", {"d": inv("minecraft:diamond")},
                                                    parent="parity:a_root", rewards={"experience": 5}),
        "data/parity/advancement/a_two.json": adv("Two", "minecraft:stick", {"a": inv("minecraft:stick"), "b": inv("minecraft:apple")},
                                                  parent="parity:a_root", rewards={"experience": 7}, requirements=[["a"], ["b"]]),
        "data/parity/advancement/a_any.json": adv("Any", "minecraft:coal", {"a": inv("minecraft:coal"), "b": inv("minecraft:charcoal")},
                                                  parent="parity:a_root", requirements=[["a", "b"]]),
        "data/parity/advancement/a_quiet.json": adv("Quiet", "minecraft:dirt", {"d": inv("minecraft:dirt")}, parent="parity:a_root", announce=False),
        "data/parity/advancement/a_imp.json": adv("Imp", "minecraft:barrier", {"i": {"trigger": "minecraft:impossible"}}, rewards={"experience": 3}),
    }
}


# ================================================================================================ PLAYER-01 / NET-01
def player01_net01_login_rejoin_state(S):
    """PLAYER-01/NET-01: login, configuration and join of four bots (creative, spectator, survival and adventure) that log out and in again. Every
    tick: abilities, game mode, health, food, xp, air, fire, invulnerable, dimension of the saved player data (NBT) and the
    play packets (`game_event` stream, `player_abilities`, `change_difficulty`, `set_default_spawn_position` raw); the
    login packet fields, join order, configuration packet order and the `login_finished` uuid/name of the new session
    (synthetic events from the connection bot)."""
    S.rules(max_block_modifications=32768, **RULES)
    a = S.bot("Lc", 0.5, 0, 0.5, gamemode="creative")
    b = S.bot("Ls", 3.5, 0, 0.5, gamemode="spectator")
    c = S.bot("Lv", -3.5, 0, 0.5, gamemode="survival")
    d = S.bot("La", -6.5, 0, 0.5, gamemode="adventure")
    S.at(5, lambda T: rejoin(T, a))
    S.at(9, lambda T: rejoin(T, b))
    S.at(13, lambda T: rejoin(T, c))
    S.at(17, lambda T: rejoin(T, d))
    for h in (a, b, c, d):
        S.record(h, "abilities", "playerGameType", "Health", "foodLevel", "foodSaturationLevel", "XpLevel", "XpTotal", "Air",
                 "Invulnerable", "Dimension", tol=1e-4)
        # tick 0 only, spectator bot only: vanilla has not run the first `baseTick` (-20 = `-getFireImmuneTicks`) yet
        S.record(h, "Fire", tol=1e-4, window=(2, 10**6), reason="first-tick fire counter of a spectator (vanilla idles at 0 for the first ticks)")
        S.record(h, "Pos", tol=1e-3)
        S.watch(h, None, "health", "food", "saturation", "xp", "held", events=(
            "game_event", "player_abilities", "change_difficulty", "set_default_spawn_position", "login_finished",
            "join_fields", "join_core", "join_order", "config_order") + tuple("join_order_%d" % i for i in range(12)))
        S.watch(h, None, "meta.DATA_SHARED_FLAGS_ID", "meta.DATA_POSE")


# ================================================================================================ PLAYER-02
def player02_look_sneak_tp_sync(S):
    """PLAYER-02: client-authoritative movement as other players see it, every tick. Bot A walks 0.15 per tick while
    turning 5 degrees per tick, sneaks (ticks 6-12), sprints (14-18), is teleported by `/tp` with relative position and
    absolute rotation (tick 22, teleport confirm) and walks on. The observer's entity packets (`move_entity_pos_rot`,
    `move_entity_pos`, `move_entity_rot`, `rotate_head`, `entity_position_sync`, `teleport_entity`) are compared as
    multisets with exact deltas, as are the tracked position, rotation, head yaw, pose and flags; A's own Pos/Rotation
    (NBT) and its `player_position` packets."""
    S.rules(**RULES)
    a = S.bot("Pa", 0.5, 0, 0.5, yaw=0)
    o = S.bot("Po", 4.5, 0, 2.5, yaw=90)

    def walk(T):
        c = T.bot(a)
        k = T.tick - 2
        X, Y, Z = S.abs(0.5 + 0.15 * k, 0, 0.5)
        c.move(x=X, y=Y, z=Z, yaw=5.0 * k, pitch=(k % 7) * 2.0, on_ground=True)
    # no walk packet around the `/tp` (tick 22): the bot answers the teleport with its own position packet and a second
    # position before the next `client_tick_end` disconnects it (vanilla `receivedPositionThisTick`), racily on either server
    S.every(3, 21, walk)
    S.every(25, 40, walk)
    S.at(6, lambda T: T.bot(a).sneak(True))
    S.at(12, lambda T: T.bot(a).sneak(False))
    S.at(14, lambda T: T.bot(a).sprint(True))
    S.at(18, lambda T: T.bot(a).sprint(False))
    S.cmd("execute as {bot:Pa} at @s run tp @s ~1 ~ ~ 90 10", tick=22)
    S.record(a, "Pos", "Rotation", tol=1e-4)
    S.watch(a, None, events=("player_position",))
    S.watch(o, a, "pos", "yaw", "pitch", "head_yaw", "meta.DATA_POSE", "meta.DATA_SHARED_FLAGS_ID", tol=1e-3,
            events=("move_entity_pos_rot", "move_entity_pos", "move_entity_rot", "rotate_head", "entity_position_sync", "teleport_entity"),
            # `steps`: 26.3 lerp-step list of the delta (vanilla `PositionPath`; Pumpkin sends the plain delta, same sum); entities
            # labelled `<type>@<id>` are naturally spawned mobs/items of the shared vanilla world, not scenario entities
            event_ignore=("steps",), event_known=[("@", "D58: naturally spawned entities (pigs, items) of the vanilla world"),
                         ('"delta": [0, 0, 0]', "D58: vanilla `ServerEntity.sendChanges` sends a zero-delta move_entity_pos when its own tickCount % 60 == 0 (`positionChanged`); that counter also advances in the oracle's idle loops between tick steps, so the phase is arbitrary (ticks 0/4/11/18/26/34/43). Pumpkin's tracker has the same rule for non-players")])


# ================================================================================================ PLAYER-04
def player04_xp_arithmetic_events(S):
    """PLAYER-04: xp progress side effects every tick. `/xp add` points and levels across the level 16 and 31 formula
    boundaries, `/xp add` negative points, `/xp set` levels (level-up sound), orbs picked up (pickup sound, score), a
    100-xp orb dropped on the bot. XpP, XpLevel, XpTotal and Score (NBT), the client `set_experience`, sounds and
    `take_item_entity` events compared every tick."""
    S.rules(**RULES)
    bot = S.bot("Xa", 0.5, 0, 0.5)
    for t, c in ((2, "xp add {bot:Xa} 30 points"), (4, "xp add {bot:Xa} 5 levels"), (6, "xp add {bot:Xa} -12 points"),
                 (8, "xp set {bot:Xa} 16 levels"), (9, "xp add {bot:Xa} 1 points"), (11, "xp add {bot:Xa} 14 levels"),
                 (13, "xp set {bot:Xa} 31 levels"), (15, "xp add {bot:Xa} 3 points"), (17, "xp set {bot:Xa} 0 points"),
                 (19, "xp add {bot:Xa} 2000 points")):
        S.cmd(c, tick=t)
    o1 = S.summon("experience_orb", 0.5, 0, 3.5, "Value:7s,Motion:[0.0d,0.0d,0.0d]", tick=21)
    o2 = S.summon("experience_orb", 0.5, 1.5, 0.5, "Value:100s,Motion:[0.0d,0.0d,0.0d]", tick=42)  # after the first orb is taken: with two in reach the pick is a random draw (vanilla and Pumpkin)
    S.record(o1, "Pos", "Motion", tol=1e-6)
    S.record(bot, "XpP", tol=1e-6)
    S.record(bot, "XpLevel", "XpTotal", "Score")
    S.watch(bot, None, "xp", events=("sound", "sound_entity", "take_item_entity"), event_ignore=NO_RANDOM,
            event_known=("entity.player.levelup", "D58: the level-up sound needs player tickCount > 100 since the last one: the server warm-up length before the scenario differs"))


# ================================================================================================ PLAYER-07
def player07_sleep_quorum_respawn(S):
    """PLAYER-07: two bots go to bed at night 26 ticks apart (`players_sleeping_percentage` 100): the night is skipped only
    once both are asleep long enough, both wake (pose, SleepTimer, spawn point set messages), then one is killed and
    respawns at its bed. Pos, Health, SleepTimer and `respawn` data (NBT every tick), poses, `player_combat_kill`,
    `system_chat` and `game_event` packets, and `time query daytime` probes before the skip, after it and at the end."""
    S.rules(difficulty="normal", time=14000, players_sleeping_percentage=100)
    a = S.bot("Q1", 0.5, 0, 0.5, yaw=0)
    b = S.bot("Q2", 5.5, 0, 0.5, yaw=0)
    for x in (1, 6):
        S.block(x, 0, 2, "red_bed[facing=south,part=foot]")
        S.block(x, 0, 3, "red_bed[facing=south,part=head]")
    A = S.abs(1, 0, 3)
    B = S.abs(6, 0, 3)
    S.at(4, lambda T: T.bot(a).use_item_on(A[0], A[1], A[2], 1))
    S.at(30, lambda T: T.bot(b).use_item_on(B[0], B[1], B[2], 1))
    S.cmd("kill {bot:Q1}", tick=145)
    S.at(150, lambda T: T.bot(a).respawn())
    ps = [M.probe(S, n) for n in range(3)]
    M.store(S, ps[0], 90, "run time query daytime")
    M.store(S, ps[1], 125, "run time query daytime")
    M.store(S, ps[2], 160, "run time query daytime")
    for h in (a, b):
        S.record(h, "Pos", "Health", "SleepTimer", tol=1e-3)
        S.record(h, "respawn", mode="final")
        S.watch(h, None, "meta.DATA_POSE", "meta.DATA_SHARED_FLAGS_ID", "health", events=("system_chat", "game_event", "player_combat_kill", "player_position"),
                event_ignore=("teleport",),
                event_known=("200.6875", "D60: vanilla 26.3 sends the sleep `player_position` twice in the tick a bot goes to bed (trigger of the second not identified); teleport ids ignored"))


def player07_bed_refusals(S):
    """PLAYER-07: the refusals of a bed, every tick. At night bot A uses a bed with a hostile (NoAI zombie) 3 blocks away
    (`block.minecraft.bed.not_safe`), bot C uses a bed with a solid block above its head half (`bed.obstructed`), bot D uses a
    bed 11 blocks from the zombie (sleeps normally); after `time set day` bot B uses a bed (`bed.no_sleep`, spawn point still set) and
    bot A uses its bed again. Pos, SleepTimer, `respawn` (NBT every tick), pose/flags, `system_chat`, `game_event`
    and `set_default_spawn_position` packets of every bot."""
    S.rules(difficulty="normal", time=14000, players_sleeping_percentage=100, max_command_forks=65536)   # sentinel: own server run (other sleepers would join the quorum)
    xs = (-6, -2, 2, 6)   # the arena is 16 blocks wide: a bot farther out floats and is kicked
    names = ("Rb1", "Rb2", "Rb3", "Rb4")
    bots = [S.bot(n, x - 0.5, 0, 0.5, yaw=0) for n, x in zip(names, xs)]
    for x in xs:
        S.block(x, 0, 2, "red_bed[facing=south,part=foot]")
        S.block(x, 0, 3, "red_bed[facing=south,part=head]")
    S.block(2, 1, 3, "stone")                      # bot 3: a solid block above the head half
    S.summon("zombie", -4.5, 0, 6.5, C.PNOAI, tick=1)    # bot 1: hostile near the bed
    P = [S.abs(x, 0, 3) for x in xs]
    for i in (0, 2, 3):
        S.at(4, lambda T, i=i: T.bot(bots[i]).use_item_on(P[i][0], P[i][1], P[i][2], 1))
    S.cmd("time set 1000", tick=40)
    S.at(44, lambda T: T.bot(bots[1]).use_item_on(P[1][0], P[1][1], P[1][2], 1))
    S.at(48, lambda T: T.bot(bots[0]).use_item_on(P[0][0], P[0][1], P[0][2], 1))
    for h in bots:
        S.record(h, "Pos", "SleepTimer", tol=1e-3)
        S.record(h, "respawn", mode="final")
        S.watch(h, None, "meta.DATA_POSE", "meta.DATA_SHARED_FLAGS_ID", events=("system_chat", "game_event", "set_default_spawn_position"))


# ================================================================================================ PLAYER-08
def player08_effect_state_ticks(S):
    """PLAYER-08: effects on player state, every tick. Poison (stops above 1 health), wither, regeneration II, an instant
    damage and an instant health, saturation, hunger III, absorption with resistance and a `/damage` hit, levitation,
    nausea, blindness, darkness, glowing, invisibility, night vision, slowness, jump boost, then `/effect clear`. Health,
    food, saturation, exhaustion and absorption (NBT) plus the client's health, food, effect durations/amplifiers/flags,
    attributes and shared flags per tick."""
    S.rules(**RULES)
    bot = S.bot("Ef", 0.5, 0, 0.5)
    seq = ((2, "poison 3 0"), (4, "wither 2 0"), (50, "regeneration 3 1"), (60, "instant_damage 1 0"), (62, "instant_health 1 0"),
           (64, "saturation 2 0"), (68, "hunger 2 3"), (80, "absorption 20 1"), (80, "resistance 20 1"),
           (84, "levitation 2 0"), (86, "nausea 3 0"), (88, "blindness 2 0"), (90, "darkness 2 0"), (92, "glowing 3 0"),
           (94, "invisibility 3 0"), (96, "night_vision 3 0"), (98, "slowness 3 2"), (100, "jump_boost 3 1"))
    for t, e in seq:
        S.cmd("effect give {bot:Ef} minecraft:%s true" % e, tick=t)
    S.cmd("damage {bot:Ef} 6 minecraft:generic", tick=82)
    S.cmd("effect clear {bot:Ef}", tick=108)
    S.record(bot, "Health", "foodLevel", "foodSaturationLevel", "AbsorptionAmount", tol=1e-4)
    S.record(bot, "foodExhaustionLevel", tol=1e-4)
    S.watch(bot, None, "health", "food", "saturation", "effects", "attributes", tol=1e-4, events=("damage_event", "hurt_animation"))
    S.watch(bot, bot, "meta.DATA_SHARED_FLAGS_ID", "meta.DATA_EFFECT_PARTICLES", "meta.DATA_EFFECT_AMBIENCE_ID", "meta.DATA_PLAYER_ABSORPTION_ID")


# ================================================================================================ PLAYER-09
def player09_stats_scores_recipes(S):
    """PLAYER-09: statistics and progression every tick, through objectives with statistic criteria (`walk_one_cm`, `jump`,
    `picked_up:stone`, `dropped:apple`). The bot walks 0.2 per tick, sprint-jumps once (airborne positions), picks up a
    stone and drops an apple; probes copy each objective into a zombie at several ticks. Giving iron ingots, planks and a
    diamond unlocks recipes through advancements: the bot's `recipeBook.recipes` list (sorted) and the `system_chat`
    announcements are compared every tick."""
    S.rules(**RULES)
    bot = S.bot("St", -6.5, 0, 0.5, yaw=-90)
    n = bn(S, bot)
    for obj, crit in (("sw", "minecraft.custom:minecraft.walk_one_cm"), ("sj", "minecraft.custom:minecraft.jump"),
                      ("sp", "minecraft.picked_up:minecraft.stone"), ("sd", "minecraft.dropped:minecraft.apple"),
                      # probe: where vanilla counts the bot's movement (its `walk_one_cm` stays 0)
                      ("sf", "minecraft.custom:minecraft.fall_one_cm"), ("sy", "minecraft.custom:minecraft.fly_one_cm"),
                      ("sc", "minecraft.custom:minecraft.crouch_one_cm"), ("sr", "minecraft.custom:minecraft.sprint_one_cm")):
        S.cmd(f"scoreboard objectives add {obj} {crit}", tick=0)
    give(S, bot, "hotbar.0", "apple 3", tick=1)
    S.summon("item", -2.5, 0, 0.5, 'Item:{id:"minecraft:stone",count:2},PickupDelay:0s,Motion:[0.0d,0.0d,0.0d]', tick=2)
    # invulnerable probes: a sunburning zombie loses stored absorption (459 -> 458, 1 or 2 -> 0)
    ps = [S.summon("zombie", -6.5 + i, 0, 6.5, M.NOAI + ",Invulnerable:1b", label=f"dp{i}_{S.idx}") for i in range(9)]
    arc = []
    vy, y = 0.42, 0.0
    while True:
        y += vy
        vy = (vy - 0.08) * 0.98
        if y <= 0:
            arc.append(0.0)
            break
        arc.append(y)

    def walk(T):
        X, Y, Z = S.abs(-6.5 + 0.2 * (T.tick - 2), 0.0, 0.5)
        T.bot(bot).move(x=X, y=Y, z=Z, on_ground=True)

    def jump(T):
        i = T.tick - 24
        c = T.bot(bot)
        if i == 0:
            c.jump_input(True)
        if i == 1:
            c.jump_input(False)
        h = arc[min(i, len(arc) - 1)]
        _, Y, Z = S.abs(0, h, 0.5)
        c.move(x=c.pos[0] + 0.2, y=Y, z=Z, on_ground=(h == 0.0))
    S.every(3, 23, walk)
    S.every(24, 24 + len(arc), jump)
    S.at(24 + len(arc) + 2, lambda T: T.bot(bot).drop())
    give(S, bot, "hotbar.1", "iron_ingot 2", tick=60)
    give(S, bot, "hotbar.2", "oak_planks 4", tick=62)
    give(S, bot, "hotbar.3", "diamond", tick=64)
    t = 24 + len(arc) + 6
    why = "D2: vanilla 26.3 never books the bot's packet movement as walk_one_cm (no score appears; fall/fly/crouch/sprint probes are 0 on both); Pumpkin counts it like `checkMovementStatistics`"
    for p, obj in zip(ps[:4], ("sw", "sj", "sp", "sd")):
        M.store(S, p, t, f"run scoreboard players get {{bot:{n}}} {obj}")
        if obj == "sw":
            S.records[-1][1].known = why
    M.store(S, ps[4], t + 30, f"run scoreboard players get {{bot:{n}}} sw")
    S.records[-1][1].known = why
    for p, obj in zip(ps[5:], ("sf", "sy", "sc", "sr")):
        M.store(S, p, t, f"run scoreboard players get {{bot:{n}}} {obj}")
    S.record(bot, "recipeBook.recipes", "Pos", "Health", "foodExhaustionLevel", "XpTotal", tol=1e-3)
    S.watch(bot, None, "xp", events=("system_chat", "take_item_entity", "recipe_book_remove"),
            event_known=("multiplayer.player.left", "D58: a bot of another scenario of the shared server run leaves during this one: teardown timing differs between the servers"))


# ================================================================================================ GAME-05
def game05_predicates_conditions(S):
    """GAME-05: predicate evaluation in the command condition context (`execute if predicate`, result stored into probe
    zombies): sneaking and sprinting flags, main-hand item, time of day, height, dimension, weather, inverted,
    any_of/all_of, score range and entity_scores, random_chance 1/0, constant value_check; then the `loot give` of
    a chest-type table whose pools use `reference` conditions (stone when sneaking else dirt, diamond only with a stick
    in hand, two rolls of 3 apples, an alternatives entry). Probe values and the bot's inventory every tick."""
    S.rules(**RULES)
    bot = S.bot("Gp", 0.5, 0, 0.5)
    n = bn(S, bot)
    S.cmd("scoreboard objectives add ps dummy", tick=0)
    S.cmd(f"scoreboard players set {{bot:{n}}} ps 7", tick=14)
    give(S, bot, "weapon.mainhand", "stick", tick=14)
    S.at(15, lambda T: T.bot(bot).sneak(True))
    S.at(16, lambda T: T.bot(bot).sprint(True))
    S.at(32, lambda T: T.bot(bot).sneak(False))
    S.at(33, lambda T: T.bot(bot).sprint(False))
    names = ("p_sneak", "p_sprint", "p_fire", "p_stick", "p_stone", "p_day", "p_night", "p_high", "p_low", "p_overworld", "p_clear",
             "p_rain", "p_not_sneak", "p_any", "p_all", "p_score", "p_score_hi", "p_scores", "p_always", "p_never", "p_const_range")
    ps = [pr(S, i) for i in range(len(names))]
    # first pass at tick 6 (sneaking, sprinting), second at tick 12 (neither)
    for i, (p, nm) in enumerate(zip(ps, names)):
        M.store(S, p, 24, f"as {{bot:{n}}} at @s if predicate parity:{nm}")
    ps2 = [pr(S, 30 + i) for i in range(len(names))]
    for i, (p, nm) in enumerate(zip(ps2, names)):
        M.store(S, p, 36, f"as {{bot:{n}}} at @s if predicate parity:{nm}")
    # probes of the suspicious predicates one tick earlier and later (tell a tick offset from a wrong evaluation)
    for j, nm in enumerate(("p_sneak", "p_sprint", "p_high", "p_always", "p_clear", "p_stick", "p_not_sneak", "p_all")):
        M.store(S, pr(S, 60 + j), 22, f"as {{bot:{n}}} at @s if predicate parity:{nm}")
        M.store(S, pr(S, 75 + j), 27, f"as {{bot:{n}}} at @s if predicate parity:{nm}")
    S.cmd(f"loot give {{bot:{n}}} loot parity:cond", tick=28)
    S.cmd(f"item replace entity {{bot:{n}}} weapon.mainhand with air", tick=38)
    S.cmd(f"loot give {{bot:{n}}} loot parity:cond", tick=39)
    S.record(bot, "Inventory", "Pos", tol=1e-3)
    S.watch(bot, bot, "meta.DATA_SHARED_FLAGS_ID", "meta.DATA_POSE")  # sneak / sprint timing of the bot's own flags
    S.watch(bot, None, "slot.36", "slot.37", "slot.38", "slot.39", "slot.40", "slot.41", "slot.42", "slot.43", "slot.44")


# ================================================================================================ GAME-06
def game06_chat_components(S):
    """GAME-06: chat components as the client receives them, every tick, for two bots: `/tellraw` with plain text, colours
    and decorations with `extra`, a translatable with arguments, a score component, a selector, a keybind, an NBT
    storage lookup, click and hover events, a font and shadow colour, `say` from the console, the title, subtitle, times and action
    bar packets (raw), `/title clear` and `/title reset`. Components and packets compared exactly (NBT form of the
    component, packet bytes). Signed player chat needs a chat session key (not coverable: see the report)."""
    S.rules(max_command_forks=65536, **RULES)
    a = S.bot("Ca", 0.5, 0, 0.5)
    b = S.bot("Cb", 4.5, 0, 0.5)
    S.cmd("scoreboard objectives add ps dummy", tick=0)
    S.cmd("scoreboard players set {bot:Ca} ps 12", tick=1)
    S.cmd('data modify storage parity:s a.b set value "stored"', tick=1)
    comps = ('{"text":"plain"}',
             '{"text":"colour","color":"red","bold":true,"italic":true,"underlined":true,"strikethrough":true,"obfuscated":true,"extra":[{"text":" more","color":"#00ff7f"},"tail"]}',
             '{"translate":"commands.tp.success.coordinates","with":["x",1,2.5,3]}',
             '{"score":{"name":"{bot:Ca}","objective":"ps"}}',
             '{"selector":"{bot:Cb}"}',
             '{"keybind":"key.jump"}',
             '{"nbt":"a.b","storage":"parity:s"}',
             '{"text":"click","click_event":{"action":"run_command","command":"/say hi"},"hover_event":{"action":"show_text","value":"tip"}}',
             '{"text":"font","font":"minecraft:uniform","shadow_color":-16777216}',
             '{"text":"url","click_event":{"action":"open_url","url":"https://example.com"}}',
             '[{"text":"list "},{"text":"of"},"parts"]',
             '"just a string"')
    for i, c in enumerate(comps):
        S.cmd("tellraw {bot:Cb} " + c, tick=2 + i)
    S.cmd('tellraw {bot:Ca} {"text":"to a"}', tick=15)
    S.cmd("say console says hi", tick=16)
    S.cmd("title {bot:Ca} times 3 12 4", tick=18)
    S.cmd('title {bot:Ca} title {"text":"T","color":"gold"}', tick=19)
    S.cmd('title {bot:Ca} subtitle {"text":"S","italic":true}', tick=19)
    S.cmd('title {bot:Ca} actionbar {"text":"AB"}', tick=20)
    S.cmd("title {bot:Ca} clear", tick=24)
    S.cmd("title {bot:Ca} reset", tick=26)
    for h in (a, b):
        S.watch(h, None, events=("system_chat", "set_title_text", "set_subtitle_text", "set_titles_animation", "clear_titles", "set_action_bar_text"),
                event_known=("_text", "D60: title/subtitle NBT compound key order of a two-key component (vanilla hash-map order, Pumpkin insertion order); wire-equivalent"))


# ================================================================================================ GAME-07
def game07_advancement_triggers_rewards(S):
    """GAME-07: criterion evaluation, trigger order and rewards with a data pack. The tick-trigger root is granted on the
    first tick; `inventory_changed` criteria (diamond, stick + apple with two requirement groups, coal or charcoal),
    a hidden-announcement advancement, an `impossible` one granted by command with a 3 xp reward, `/advancement revoke`
    of a criterion and a re-trigger. Announcements (`system_chat`, to the other bot too), XpTotal and XpLevel every tick;
    `@a[advancements=]` probes read the final states."""
    S.rules(max_command_sequence_length=65536, max_entity_cramming=24, **RULES)  # sentinels: own server run (other scenarios' leave chat)
    a = S.bot("Ad", 0.5, 0, 0.5)
    o = S.bot("Ao", 4.5, 0, 0.5)
    n = bn(S, a)
    for t, it in ((4, "diamond"), (6, "stick"), (8, "dirt"), (9, "charcoal"), (11, "apple")):
        give(S, a, "hotbar.%d" % (t % 9), it, tick=t)
    S.cmd(f"advancement grant {{bot:{n}}} only parity:a_imp", tick=13)
    S.cmd(f"advancement revoke {{bot:{n}}} only parity:a_child d", tick=15)
    give(S, a, "hotbar.8", "diamond", tick=17)
    S.cmd(f"advancement revoke {{bot:{n}}} only parity:a_two a", tick=19)
    # one probe per advancement, rewritten EVERY tick from tick 4 to 26 and compared per tick: the full time series shows
    # whether a read differs because of the grant tick, the selector or the probe timing (single reads were ambiguous)
    for k, adv_id in enumerate(("a_root", "a_child", "a_two", "a_any", "a_quiet")):
        p = M.probe(S, k)
        for t in range(4, 27):
            # round 26: the probe value lives in Rotation[1] (pitch), NOT AbsorptionAmount: a mob clamps its absorption to
            # `max_absorption` (0) on a periodic tick (net07 saw it vanish on vanilla at tick 28), and that showed up as a
            # one-tick `false` every ~11 ticks per probe on both servers, at different ticks (game07 r19..r24)
            S.cmd(f"{PRE}execute store result entity {M.U(p)} Rotation[1] float 1 "
                  f"if entity @a[name={{bot:{n}}},advancements={{parity:{adv_id}=true}}]", tick=t)
        S.record(p, "Rotation[1]", mode="tick")
    S.record(a, "XpTotal", "XpLevel", tol=0.0)
    for h in (a, o):
        S.watch(h, None, "xp", events=("system_chat",))


# ================================================================================================ GAME-08
def game08_events_sounds_particles(S):
    """GAME-08: world events, sounds and particles as clients receive them, every tick, for the actor and an observer:
    `/playsound` (volume, pitch, min volume, sources), `/stopsound`, `/particle` (flame, heart, happy villager, force
    and normal, count and speed), a chest opened and closed, a note block played, a door and a fence gate opened, a bell
    rung, a lever flipped, a piston pushed (block event), and a lightning-free explosion-like `/summon tnt` with a short
    fuse. `sound`, `sound_entity`, `level_particles`, `level_event`, `block_event`, `game_event`, `explode`
    compared (random pitch and seed ignored)."""
    S.rules(**RULES)
    bot = S.bot("We", 0.5, 0, 0.5, yaw=0)
    obs = S.bot("Wo", 6.5, 0, 0.5, yaw=0)
    for x, st in ((-4, "chest[facing=south]"), (-2, "note_block"), (0, "oak_door[half=lower,facing=south,open=false]"),
                  (2, "oak_fence_gate[facing=south,open=false]"), (4, "bell[facing=north,attachment=floor]")):
        S.block(x, 0, 3, st)
    S.block(0, 1, 3, "oak_door[half=upper,facing=south,open=false]")
    S.block(-4, 0, 6, "stone")
    S.block(-4, 0, 7, "lever[face=wall,facing=south,powered=false]")
    S.block(0, 0, 8, "piston[facing=east]")
    S.block(1, 0, 8, "stone")
    S.cmd("execute as {bot:We} at @s run playsound minecraft:block.note_block.harp master @s ~ ~ ~ 1 1", tick=2)
    S.cmd("execute as {bot:We} at @s run playsound minecraft:entity.experience_orb.pickup player @a[name={bot:Wo}] ~ ~ ~ 0.5 0.7 0.2", tick=3)
    S.cmd("playsound minecraft:ambient.cave ambient {bot:Wo}", tick=4)
    S.cmd("stopsound {bot:Wo} * minecraft:ambient.cave", tick=6)
    S.cmd("execute as {bot:We} at @s run particle minecraft:flame ~ ~1 ~ 0.1 0.2 0.1 0.01 5 force @s", tick=7)
    S.cmd("execute as {bot:We} at @s run particle minecraft:heart ~ ~2 ~ 0 0 0 0 1", tick=8)
    S.cmd("execute as {bot:We} at @s run particle minecraft:happy_villager ~ ~1 ~ 0.5 0.5 0.5 0 12 normal {bot:Wo}", tick=9)
    for t, (x, y, z), face in ((11, (-4, 0, 3), 1), (14, (-4, 0, 3), 1), (16, (-2, 0, 3), 1), (18, (0, 0, 3), 2), (20, (2, 0, 3), 2),
                               (22, (4, 0, 3), 5), (24, (-4, 0, 7), 2)):
        X, Y, Z = S.abs(x, y, z)
        S.at(t, lambda T, X=X, Y=Y, Z=Z, face=face: T.bot(bot).use_item_on(X, Y, Z, face))
    S.cmd("setblock %d %d %d redstone_block" % S.abs(-1, 0, 8), tick=26)
    S.cmd("summon tnt %d %d %d {fuse:12,Motion:[0.0d,0.0d,0.0d]}" % S.abs(2, 0, 10), tick=28)
    for h in (bot, obs):
        S.watch(h, None, events=("sound", "sound_entity", "level_particles", "level_event", "block_event", "game_event",
                                 "stop_sound"), event_ignore=NO_RANDOM, event_shift=0,
                event_known=('"event": 2001', "D1: the TNT explosion's destroyed-block level event names a randomly picked block (explosion rays are a random draw)"))
        S.watch(h, None, events=("explode",), event_ignore=NO_RANDOM, event_shift=0,
                event_known=("explode", "D1: destroyed block count of the TNT explosion: the ray directions are a random draw (1065 vs 1061 of ~1065)"))


# ================================================================================================ GAME-09
def game09_map_item_updates(S):
    """GAME-09: map data to the holder, every tick. The bot uses an empty map (becomes a filled map, scale 0, centred on the
    bot), walks 0.1 per tick and turns, a red wool block appears in the mapped area. `map_item_data` packets (map id, scale, lock,
    decoration list with the player marker, patch rectangle and digest of the colours) and the inventory every tick."""
    S.rules(**RULES)
    S.extent = (-64, -64, 64, 64)
    a = S.bot("Mp", 0.5, 0, 0.5, yaw=0)
    give(S, a, "hotbar.0", "map", tick=1)
    S.at(3, lambda T: T.bot(a).use_item())

    def walk(T):
        c = T.bot(a)
        k = T.tick - 5
        X, Y, Z = S.abs(0.5 + 0.1 * k, 0, 0.5)
        c.move(x=X, y=Y, z=Z, yaw=10.0 * k, on_ground=True)
    S.every(6, 60, walk)
    S.cmd("setblock %d %d %d red_wool" % S.abs(6, -1, 6), tick=20)
    S.cmd("setblock %d %d %d lime_wool" % S.abs(-8, -1, 3), tick=30)
    S.record(a, "Inventory", "Pos", tol=1e-3)
    S.watch(a, None, "slot.36", events=("map_item_data",),
            event_known=("map_item_data", "D3: the map covers 128x128 blocks of natural terrain around the arena; the colour runs differ where the two world generators differ (vanilla has plant-coloured leaves in the first rows where Pumpkin shows snow: a tree/snow-layer feature difference, not the map shading); the decoration list, patch rectangle and map id agree"))


# ================================================================================================ GAME-10
def game10_bossbar_team_playerlist(S):
    """GAME-10: boss bar lifecycle, team sync and player-list state, two bots. `/bossbar` add, name, players (one, then both,
    then the other only), value and max (progress updates), colour and style, visible false and true (remove/add), remove;
    teams: add, colour, prefix, suffix, friendly fire, name tag visibility, collision rule, join, leave, remove;
    sidebar objective with scores; a game mode change of one bot (player-list update). `boss_event` actions (progress,
    style, flags), `set_player_team`, `set_objective`, `set_score`, `set_display_objective` (raw bytes) and
    `player_info_update` compared per tick for both bots."""
    S.rules(max_command_sequence_length=65536, **RULES)
    a = S.bot("Ba", 0.5, 0, 0.5)
    b = S.bot("Bb", 4.5, 0, 0.5)
    cs = ((2, 'bossbar add parity:b1 {"text":"Boss"}'), (3, "bossbar set parity:b1 players {bot:Ba}"),
          (4, "bossbar set parity:b1 value 30"), (5, "bossbar set parity:b1 max 60"), (6, "bossbar set parity:b1 color red"),
          (7, "bossbar set parity:b1 style notched_10"), (8, "bossbar set parity:b1 visible false"),
          (9, "bossbar set parity:b1 visible true"), (10, 'bossbar set parity:b1 name {"text":"Renamed","color":"gold"}'),
          (11, "bossbar set parity:b1 players {bot:Ba} {bot:Bb}"), (12, "bossbar set parity:b1 value 60"),
          (13, "bossbar set parity:b1 players {bot:Bb}"), (15, "bossbar remove parity:b1"),
          (16, "team add pt"), (17, "team modify pt color red"), (18, 'team modify pt prefix {"text":"[P] "}'),
          (18, 'team modify pt suffix {"text":" [S]"}'), (19, "team modify pt friendlyFire false"),
          (19, "team modify pt seeFriendlyInvisibles false"), (20, "team modify pt nametagVisibility hideForOtherTeams"),
          (20, "team modify pt collisionRule pushOwnTeam"), (21, "team join pt {bot:Ba}"), (22, "team join pt {bot:Bb}"),
          (24, "team leave {bot:Ba}"), (25, "team modify pt displayName {\"text\":\"Pt\"}"), (26, "team remove pt"),
          (27, "scoreboard objectives add sb dummy {\"text\":\"SB\"}"), (28, "scoreboard objectives setdisplay sidebar sb"),
          (29, "scoreboard players set {bot:Ba} sb 5"), (30, "scoreboard players add {bot:Ba} sb 2"),
          (31, "scoreboard players reset {bot:Ba} sb"), (32, "scoreboard objectives remove sb"),
          (34, "gamemode creative {bot:Bb}"), (36, "gamemode survival {bot:Bb}"))
    for t, c in cs:
        S.cmd(c, tick=t)
    for h in (a, b):
        S.watch(h, None, events=("boss_event", "set_player_team", "set_objective", "set_score", "set_display_objective", "reset_score",
                                 "player_info_update", "player_info_remove"))


# ================================================================================================ GAME-11
def game11a_client_rules(S):
    """GAME-11: game rules that clients are told about, and keep_inventory. `immediate_respawn`, `limited_crafting` and
    `reduced_debug_info` flipped on and off (`game_event` 11 and 12, the player status `entity_event` 22/23, raw
    `game_rule_values`), then the bot dies with keep_inventory on (items kept, respawn) and off (items dropped, an item
    entity appears; velocity is random: presence as sequence). Inventory and Health (NBT, per tick), client slots,
    packets compared."""
    S.rules(max_entity_cramming=24, **RULES)
    bot = S.bot("Gr", 0.5, 0, 0.5)
    for t, r in ((3, "immediate_respawn true"), (5, "limited_crafting true"), (7, "reduced_debug_info true"),
                 (9, "immediate_respawn false"), (11, "limited_crafting false"), (13, "reduced_debug_info false"),
                 (15, "keep_inventory true"), (45, "keep_inventory false")):
        S.cmd("gamerule " + r, tick=t)
    give(S, bot, "hotbar.0", "diamond 5", tick=14)
    give(S, bot, "armor.head", "iron_helmet", tick=14)
    S.cmd("kill {bot:Gr}", tick=17)
    S.at(19, lambda T: T.bot(bot).respawn())
    give(S, bot, "hotbar.0", "gold_ingot 4", tick=40)
    S.cmd("kill {bot:Gr}", tick=47)
    S.at(52, lambda T: T.bot(bot).respawn())
    S.record(bot, "Inventory", "equipment", "Health", tol=1e-3)
    S.record(bot, "Pos", tol=1e-3, known="D1: a respawn lands at a random point around the world spawn (spawn radius draw)")
    S.watch(bot, None, "health", "slot.36", "slot.5", events=("game_event", "entity_event", "game_rule_values", "player_combat_kill", "player_position"),
            event_known=("player_position", "D1: a respawn lands at a random point around the world spawn (spawn radius draw)"))
    S.watch(bot, "item#1", "present", mode="seq", reason="drop velocity is a random draw")


def _fall_arc(h):
    y, vy, out = 0.0, 0.0, []
    while y > -h:
        vy = (vy - 0.08) * 0.98
        y += vy
        out.append(max(y, -h))
    return out


def game11b_damage_rules(S):
    """GAME-11: rules that change gameplay, switched at run time. `fall_damage` off then on while a bot reports two 10 block
    falls; `natural_health_regeneration` off then on for a damaged bot (regeneration only after it is back on); `pvp`
    off then on while one bot punches another at full cooldown (no damage, then damage and knockback); `fire_damage`
    and `drowning_damage` off then on with `/damage` of the on_fire and drown types (no damage, then damage). Health, fall_distance and
    food (NBT, per tick), client health and damage packets."""
    S.rules(max_command_forks=65536, players_sleeping_percentage=100, **RULES)
    f = S.bot("Df", 0.5, 0, 0.5)
    r = S.bot("Dr", -3.5, 0, 0.5)
    p1 = S.bot("Dp", 0.5, 0, 6.5, yaw=0)
    p2 = S.bot("Dq", 0.5, 0, 8.5, yaw=180)
    w = S.bot("Dw", 7.5, 0, 3.5)
    arc = _fall_arc(10.0)
    for t, rule in ((2, "fall_damage false"), (2, "natural_health_regeneration false"), (2, "pvp false"), (2, "fire_damage false"),
                    (2, "drowning_damage false"), (36, "fall_damage true"), (36, "natural_health_regeneration true"),
                    (36, "pvp true"), (36, "fire_damage true"), (36, "drowning_damage true")):
        S.cmd("gamerule " + rule, tick=t)
    S.cmd("damage {bot:Dr} 8 minecraft:generic", tick=3)
    for t in (4, 5, 40, 41):
        S.cmd("damage {bot:Dw} 3 minecraft:%s" % ("drown" if t % 2 == 0 else "on_fire"), tick=t)

    def fall(t0):
        def go(T):
            c = T.bot(f)
            if T.tick == t0:
                X, Y, Z = S.abs(0.5, 10, 0.5)
                c.pos = (X, Y, Z)
            k = T.tick - t0 - 1
            if k >= 0:
                y = 10.0 + arc[min(k, len(arc) - 1)]
                _, Y, _ = S.abs(0, y, 0)
                X, _, Z = S.abs(0.5, 0, 0.5)
                c.move(x=X, y=Y, z=Z, on_ground=(y <= 0.0))
        return go
    for t0, n in ((4, "1"), (38, "2")):
        S.cmd("tp {bot:Df} %s %s %s" % S.abs(0.5, 10, 0.5), tick=t0 - 1)
        S.every(t0, t0 + len(arc) + 2, fall(t0))
    S.at(6, lambda T: (T.bot(p1).look_at_entity(T.bot(p2).entity_id), T.bot(p1).attack(T.bot(p2).entity_id)))
    S.at(44, lambda T: (T.bot(p1).look_at_entity(T.bot(p2).entity_id), T.bot(p1).attack(T.bot(p2).entity_id)))
    for h in (f, r, p1, p2, w):
        S.record(h, "Health", "fall_distance", "foodLevel", "foodSaturationLevel", "Fire", "Air", tol=1e-4)
        # event_self: other bots' damage events depend on whether the server tells later joiners about earlier bots (debug25)
        S.watch(h, None, "health", events=("damage_event", "hurt_animation", "sound"), event_ignore=NO_RANDOM, event_self=True)
    S.record(p2, "Pos", tol=1e-3)


def game11c_time_tick_rules(S):
    """GAME-11: `advance_time` and `random_tick_speed` at run time. `advance_time` off for 20 ticks then on (`time query
    daytime` probes before, during and after: the day time stands still while off); `random_tick_speed` 0 keeps a
    wheat field at age 0 for 30 ticks, then 300 makes it grow (the crop's block state as the bot sees it, headline
    only: which crop grows when is a random draw). Probe values stored into zombies; crop state with `ever`."""
    S.rules(max_block_modifications=32768, difficulty="normal", time=1000)
    bot = S.bot("Gt", 0.5, 0, 0.5)
    S.fill(2, -1, 2, 4, -1, 4, "farmland[moisture=7]")
    S.fill(2, 0, 2, 4, 0, 4, "wheat[age=0]")
    S.cmd("gamerule random_tick_speed 0", tick=0)
    S.cmd("gamerule advance_time false", tick=5)
    S.cmd("gamerule advance_time true", tick=25)
    S.cmd("gamerule random_tick_speed 300", tick=30)
    ps = [M.probe(S, i) for i in range(3)]
    M.store(S, ps[0], 4, "run time query daytime")
    M.store(S, ps[1], 24, "run time query daytime")
    M.store(S, ps[2], 28, "run time query daytime")
    S.watch(bot, None, S.blk(3, 0, 3), S.blk(2, 0, 2), mode="ever",
            known="D1: whether a given crop's random tick grows it within the window is a random draw")


# ================================================================================================ GAME-13
def game13_dialog_packets(S):
    """GAME-13: dialog delivery, byte for byte (`show_dialog`, `clear_dialog` raw): `/dialog show` of a notice with title,
    external title, body list (plain message and item), an action label and tooltip, escape and pause flags; a
    confirmation with yes and no buttons; a multi-action dialog with columns; a notice with text, boolean, number range
    and single option inputs; an unknown dialog id (nothing sent, error text on the console); to one bot and to both; then
    `/dialog clear`. A command that fails to parse on both servers leaves both traces empty for that dialog."""
    S.rules(**RULES)
    a = S.bot("Dg", 0.5, 0, 0.5)
    b = S.bot("Dh", 4.5, 0, 0.5)
    shows = (
        '{type:"minecraft:notice",title:"Hello",external_title:"Ext",can_close_with_escape:false,pause:false,after_action:"none",'
        'body:[{type:"minecraft:plain_message",contents:"Body",width:150},{type:"minecraft:item",item:{id:"minecraft:stone",count:1},description:{contents:"hi"}}],'
        'action:{label:"Okay",tooltip:"tip",width:120}}',
        '{type:"minecraft:confirmation",title:"Sure?",yes:{label:"Yes"},no:{label:"No"}}',
        '{type:"minecraft:multi_action",title:"Pick",columns:2,actions:[{label:"A"},{label:"B"},{label:"C"}]}',
        '{type:"minecraft:notice",title:"Inputs",inputs:[{type:"minecraft:text",key:"t",label:"Text",width:200,max_length:40,initial:"x"},'
        '{type:"minecraft:boolean",key:"b",label:"Bool",initial:true},{type:"minecraft:number_range",key:"n",label:"Num",start:0.0f,end:10.0f,initial:5.0f,step:1.0f},'
        '{type:"minecraft:single_option",key:"s",label:"Opt",options:[{id:"x",display:"X",initial:true},{id:"y"}]}]}')
    for i, d in enumerate(shows):
        S.cmd("dialog show {bot:Dg} " + d, tick=3 + 3 * i)
    S.cmd("dialog show {bot:Dg} parity:nothing", tick=15)
    S.cmd("dialog show {bot:Dg} {bot:Dh} " + shows[1], tick=17)
    S.cmd("dialog clear {bot:Dg}", tick=20)
    S.cmd("dialog clear {bot:Dh}", tick=21)
    for h in (a, b):
        S.watch(h, None, events=("show_dialog", "clear_dialog"))


# ================================================================================================ NET-05
def net05_inventory_entity_payloads(S):
    """NET-05: inventory, equipment and entity payloads, per tick. The bot's menu with every slot (0-45) compared each tick
    through `container_set_slot`/`set_player_inventory`/`container_set_content` while it picks up, places, splits, swaps
    to hotbar, shift-clicks, throws and double-clicks stacks; `set_cursor_item` (raw) and the server's per-click slot
    answers as events; a zombie whose equipment, flags, name and health are changed by commands (`set_equipment`,
    `set_entity_data`, `entity_event`, `update_attributes`); a block fill across a chunk-section boundary (section
    updates) and the block states the bot sees. Chunk and light data (bulk) are not compared byte for byte."""
    S.rules(**RULES)
    bot = S.bot("Np", 0.5, 0, 0.5)
    z = S.summon("zombie", 0.5, 0, 4.5, NOAI + HELM, tick=1)  # inside the recorded window (a tick-0 summon is paired before it on Pumpkin)
    give(S, bot, "hotbar.0", "stone 40", tick=1)
    give(S, bot, "hotbar.1", "dirt 20", tick=1)
    give(S, bot, "hotbar.2", "iron_sword", tick=1)
    give(S, bot, "armor.chest", "iron_chestplate", tick=1)
    give(S, bot, "weapon.offhand", "shield", tick=1)
    steps = ((4, 36, 0, 0), (5, 12, 0, 0), (6, 37, 1, 0), (7, 13, 1, 0), (8, 12, 0, 0), (9, 36, 0, 1), (10, 38, 0, 2),
             (11, 38, 0, 4), (12, 13, 0, 6), (13, 5, 0, 0), (14, 0, 0, 0), (15, 37, 0, 2))
    for t, slot, btn, mode in steps:
        S.at(t, lambda T, slot=slot, btn=btn, mode=mode: T.bot(bot).container_click(slot, btn, mode, container=0))
    S.cmd(f"item replace entity {U(z)} weapon.mainhand with diamond_sword", tick=3)
    S.cmd(f"item replace entity {U(z)} armor.feet with iron_boots", tick=5)
    S.cmd(f"item replace entity {U(z)} weapon.mainhand with air", tick=9)
    S.cmd(f"data merge entity {U(z)} {{CustomName:'\"Z\"',CustomNameVisible:1b,Glowing:1b,Health:12f}}", tick=7)
    S.cmd(f"attribute {U(z)} minecraft:armor base set 9", tick=8)
    X, Y, Zz = S.abs(-2, 4, 2)
    S.cmd(f"fill {X} {Y} {Zz} {X + 3} {Y + 7} {Zz + 3} glass", tick=10)
    S.record(bot, "Inventory", "equipment", tol=0.0)
    S.record(z, "equipment", "Health", "CustomName", "attributes", tol=1e-5)
    # `state` is the menu's state id counter (server-internal; vanilla and Pumpkin resync at different rates)
    S.watch(bot, None, *[f"slot.{n}" for n in range(0, 46)], events=("set_cursor_item", "container_set_slot", "set_player_inventory"),
            event_ignore=("state",))
    S.watch(bot, z, "equipment.mainhand", "equipment.feet", "meta.DATA_SHARED_FLAGS_ID", "meta.DATA_CUSTOM_NAME", "meta.DATA_HEALTH_ID",
            "attributes", events=("set_equipment", "set_entity_data", "update_attributes"))
    S.near_events = 14                 # terrain fluid ticks far below the arena are vanilla-only noise; setup blocks at tick 0-1 on Pumpkin
    S.watch(bot, None, S.blk(-2, 4, 2), S.blk(1, 11, 5), mode="shift", shift=1, events=("section_blocks_update", "block_update"), event_ignore=("blocks",), event_shift=1)


# ================================================================================================ NET-06
def net06_kick_keepalive_duplicate(S):
    """NET-06: connection failure paths with recovery, each with an observer. A wrong keep-alive id disconnects bot A (timeout
    reason), `/kick` with a coloured component reason disconnects bot B, a second login under bot C's name replaces it
    (duplicate login). All three log in again. The observer's leave/join `system_chat`, `player_info_remove` and
    `player_info_update`, the disconnect reason of each old connection, the new `login_finished` and the restored
    positions are compared. Encryption and compression negotiation need online mode / thresholds the corpus does not set
    (not coverable)."""
    S.rules(max_command_sequence_length=65536, max_block_modifications=32768, **RULES)
    a = S.bot("Na", 0.5, 0, 0.5)
    b = S.bot("Nb", 2.5, 0, 0.5)
    c = S.bot("Nc", 4.5, 0, 0.5)
    o = S.bot("No", 6.5, 0, 0.5)

    def bad(T):
        x = T.bot(a)
        tolerant(x)
        x.send("keep_alive", W().i64(0x7654321).bytes())

    def kick(T):
        tolerant(T.bot(b))
        T.cmd('kick {bot:Nb} {"text":"bye","color":"red"}')

    def dup(T):
        tolerant(T.bot(c))
        rejoin(T, c, close_old=False)
    S.at(4, bad)
    S.at(8, lambda T: rejoin(T, a))
    S.at(12, kick)
    S.at(16, lambda T: rejoin(T, b))
    S.at(20, dup)
    for h in (a, b, c):
        S.record(h, "UUID", tol=0.0, window=(22, 26))
        S.record(h, "Pos", tol=1e-3, window=(22, 26))
        S.watch(h, None, events=("disconnect", "login_finished"))
    S.watch(o, None, events=("system_chat", "player_info_update", "player_info_remove"),
            event_known=('"actions": 0', "D58: vanilla broadcasts every player's latency (`player_info_update` UPDATE_LATENCY, decoded as actions 0) every 600 server ticks; its phase against the scenario differs between the runs"))


# ================================================================================================ NET-07
def net07_player_list_chat_sync(S):
    """NET-07: chat delivery and player-list synchronisation with three bots. Bot A is kicked and logs in again (leave and
    join messages, `player_info_remove`, `player_info_update` add), game modes and display changes update the list
    (`gamemode`), `/tellraw` to one bot and `/say` from the console reach the right clients, a `/team` message
    visibility change and a `/msg`-free direct component. The observers' `system_chat`, `disguised_chat` (raw),
    `player_info_update` and `player_info_remove` packets compared per tick (multisets)."""
    S.rules(max_command_forks=65536, max_entity_cramming=24, **RULES)
    a = S.bot("Ta", 0.5, 0, 0.5)
    b = S.bot("Tb", 3.5, 0, 0.5)
    c = S.bot("Tc", 6.5, 0, 0.5)

    def kick(T):
        tolerant(T.bot(a))
        T.cmd("kick {bot:Ta} bye")
    S.at(4, kick)
    S.at(9, lambda T: rejoin(T, a))
    S.cmd("gamemode creative {bot:Tb}", tick=16)
    S.cmd("gamemode spectator {bot:Tb}", tick=18)
    S.cmd("gamemode survival {bot:Tb}", tick=20)
    S.cmd('tellraw {bot:Tc} {"text":"for c only"}', tick=22)
    S.cmd("say console to all", tick=23)
    # probes: the command results (stored into zombies) tell whether `team add` / `modify` run at all on both servers
    ps = [M.probe(S, n) for n in range(3)]
    S.cmd(f"execute store result entity {M.U(ps[0])} AbsorptionAmount float 1 run team add tv", tick=24)
    S.record(ps[0], "AbsorptionAmount", mode="final", known="the stored result lives in AbsorptionAmount, which vanilla clamps to the max_absorption attribute (0) when an attribute update reaches the probe zombie (tick 28 here); the per-tick series below shows the stored 1.0 at tick 24 on both servers")
    S.cmd("team join tv {bot:Ta} {bot:Tb}", tick=25)
    M.store(S, ps[1], 26, "run team modify tv deathMessageVisibility hideForOtherTeams")
    M.store(S, ps[2], 27, "run team list tv")
    for q in ps:   # round 16 probe: the whole series shows when each result is stored (r13: ps[0] final 0 on vanilla, 1 on Pumpkin)
        S.record(q, "AbsorptionAmount", mode="tick", known="D58: PROBE (round 16): command result series")
    S.cmd("kill {bot:Ta}", tick=28)
    S.at(32, lambda T: T.bot(a).respawn())
    for h in (b, c):
        S.watch(h, None, events=("system_chat", "disguised_chat", "player_info_update", "player_info_remove", "player_combat_kill",
                                 "set_player_team"))
    S.record(a, "UUID", "Pos", tol=1e-3, window=(11, 15))


# ================================================================================================ NET-09
def net09_waypoint_lifecycle_exact(S):
    """NET-09: tracked waypoints of two bots, exact packet trace per tick (no timing shift, nothing ignored): bot B walks
    towards and away from A (12 down to 8 blocks and back), sneaks (hidden from the tracker), a colour and style are set
    with `/waypoint modify`, reset, and bot B logs out. Every `waypoint` packet (op track/update/untrack, id, style, color,
    payload) each bot receives is compared at its tick. KNOWN_ISSUES NET-09 documents the current difference; this
    scenario is the exact trace to close it."""
    # the Pumpkin world starts from the saved data of the finished vanilla run, where the rule is still off
    S.rules(max_entity_cramming=24, random_tick_speed=3, locator_bar=True, **RULES)
    a = S.bot("Wa", -6.5, 0, 0.5)
    b = S.bot("Wb", 5.5, 0, 0.5)

    def walk(sign):
        def f(T):
            c = T.bot(b)
            x, y, z = c.pos
            c.move(x=x + sign * 0.25, y=y, z=z, on_ground=True)
        return f
    S.every(10, 25, walk(-1))
    S.every(30, 45, walk(1))
    S.at(48, lambda T: T.bot(b).sneak(True))
    S.at(54, lambda T: T.bot(b).sneak(False))
    S.cmd("waypoint modify {bot:Wb} color red", tick=58)
    S.cmd("waypoint modify {bot:Wb} style set minecraft:default", tick=62)
    S.cmd("waypoint modify {bot:Wb} color reset", tick=66)
    S.cmd("waypoint modify {bot:Wb} style reset", tick=70)
    S.record(b, "Pos", tol=1e-3)
    for h in (a, b):
        S.watch(h, None, events=("waypoint",), event_shift=0)


def cmd07_rule_locator_bar(S):
    """CMD-07 (`locator_bar`, vanilla `ServerWaypointManager` / `ServerPlayer` `locator_bar` attribute gate): two bots 12 blocks apart; the rule is
    off from tick 2 (no `waypoint` packet at all while bot B walks to 8 blocks and sneaks), switched on at tick 40 (the entries track, update
    and, when B moves again, untrack as in NET-09) and off again at tick 60 (untrack of the tracked entries). Every `waypoint` packet of each bot
    is compared at its tick."""
    # the Pumpkin world starts from the saved data of the finished vanilla run, where the rule is still off
    S.rules(max_entity_cramming=24, random_tick_speed=3, locator_bar=True, **RULES)
    a = S.bot("Wa", -6.5, 0, 0.5)
    b = S.bot("Wb", 5.5, 0, 0.5)

    def walk(sign):
        def f(T):
            c = T.bot(b)
            x, y, z = c.pos
            c.move(x=x + sign * 0.25, y=y, z=z, on_ground=True)
        return f
    S.cmd("gamerule locator_bar false", tick=7)
    S.every(10, 25, walk(-1))
    S.at(30, lambda T: T.bot(b).sneak(True))
    S.at(36, lambda T: T.bot(b).sneak(False))
    S.cmd("gamerule locator_bar true", tick=40)
    S.every(44, 52, walk(1))
    S.cmd("gamerule locator_bar false", tick=60)
    S.record(b, "Pos", tol=1e-3)
    for h in (a, b):
        S.watch(h, None, events=("waypoint",), event_shift=0)


SCENARIOS = [
    ("player01_net01_login_rejoin_state", player01_net01_login_rejoin_state, 42),
    ("player02_look_sneak_tp_sync", player02_look_sneak_tp_sync, 50),
    ("player04_xp_arithmetic_events", player04_xp_arithmetic_events, 50),
    ("player07_sleep_quorum_respawn", player07_sleep_quorum_respawn, 165),
    ("player07_bed_refusals", player07_bed_refusals, 60),
    ("player08_effect_state_ticks", player08_effect_state_ticks, 125),
    ("player09_stats_scores_recipes", player09_stats_scores_recipes, 100),
    ("game05_predicates_conditions", game05_predicates_conditions, 20),
    ("game06_chat_components", game06_chat_components, 30),
    ("game07_advancement_triggers_rewards", game07_advancement_triggers_rewards, 24),
    ("game08_events_sounds_particles", game08_events_sounds_particles, 45),
    ("game09_map_item_updates", game09_map_item_updates, 65),
    ("game10_bossbar_team_playerlist", game10_bossbar_team_playerlist, 40),
    ("game11a_client_rules", game11a_client_rules, 60),
    ("game11b_damage_rules", game11b_damage_rules, 75),
    ("game11c_time_tick_rules", game11c_time_tick_rules, 70),
    ("game13_dialog_packets", game13_dialog_packets, 24),
    ("net05_inventory_entity_payloads", net05_inventory_entity_payloads, 20),
    ("net06_kick_keepalive_duplicate", net06_kick_keepalive_duplicate, 30),
    ("net07_player_list_chat_sync", net07_player_list_chat_sync, 40),
    ("net09_waypoint_lifecycle_exact", net09_waypoint_lifecycle_exact, 80),
    ("cmd07_rule_locator_bar", cmd07_rule_locator_bar, 75),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
