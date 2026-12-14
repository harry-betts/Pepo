"""Live L2 traces for PROG (advancements, stats, teams, boss bars, tab list, chat, titles), STRU-12 (`/locate`), BIOM
(weather, lightning, fire/rain, snow golem, powder snow) and DATA (biome packets, tag packs). Vanilla 26.3 server vs
Pumpkin, bots. Written without being run: the coordinator debugs. Machinery: `tools/parity/live_lib.py`,
`tools/parity/l2_common.py` (RawBot exact packet bytes / parsed packets as events), METHODS.md "Writing a live scenario".

Exact bytes are compared where a packet is deterministic (titles, boss bars, teams, chat, particles, biome updates); the
advancement packet is parsed (the obtained timestamp is wall-clock time); award_stats is sorted and without time stats.
Scenarios that change server-global state (weather cycle, whitelist, ...) get their own server group through a distinct
gamerule/time set. The `DATAPACKS` below are installed on both servers: `l2_prog` (advancements on a fixed set of triggers
plus an impossible-trigger chain) and `l2_tags` (block, item and entity tags with optional and nested entries).

Structure generation hash comparisons (STRU-03/04/06/07/09/10/11/12) live in `l2_stru.py` (not live)."""
import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import l2_common as C  # noqa: E402
from l2_common import L, RawBot, W, rejoin, bn, give, probe, store, U, PNOAI  # noqa: E402

L.EVENT_WIDTH = 4000   # whole packets in the event diffs of this harness (chat / tab / advancement packets)
NAME = "l2_prog_stru_biom"
AREA = "L2 traces: advancements, stats, teams, boss bars, tab list, chat, titles, /locate, weather, lightning, fire/rain, freezing, biome packets, tag packs (live, bot)"

RULES = dict(difficulty="normal", time=6000)
NIGHT = dict(difficulty="normal", time=18000)
P = "PersistenceRequired:1b"
NOAI = P + ",NoAI:1b,Silent:1b,NoGravity:1b"
FACE = "Rotation:[180f,0f]"
# a helmet takes the sun's damage: at noon a 1-health NoAI zombie burns to death within a few ticks on one server and not
# on the other (random ignition), and the bot's attack on the vanished id kicked it (prog01 tick 70, prog02 tick 30)
SUN_SAFE = ',equipment:{head:{id:"minecraft:iron_helmet",count:1}}'



# ------------------------------------------------------------------------------------------------ data packs
def _adv(trigger, conditions=None, parent=None, title=None, announce=True):
    d = {"display": {"icon": {"id": "minecraft:stone"}, "title": title or "T", "description": "d",
                     "background": "minecraft:gui/advancements/backgrounds/stone" if parent is None else None,
                     "announce_to_chat": announce, "show_toast": False, "hidden": False},
         "criteria": {"c": {"trigger": trigger, **({"conditions": conditions} if conditions else {})}}}
    if parent is None:
        d["display"]["background"] = "minecraft:gui/advancements/backgrounds/stone"
    else:
        d["display"].pop("background")
        d["parent"] = parent
    return json.dumps(d)


def _ent(t):
    return {"type": "minecraft:entity_properties", "entity": "this", "predicate": {"minecraft:entity_type": t}}


ADV = {
    "root": _adv("minecraft:impossible", title="Root"),
    "chain_a": _adv("minecraft:impossible", parent="parity:root", title="ChainA"),
    "chain_b": _adv("minecraft:impossible", parent="parity:chain_a", title="ChainB"),
    "chain_c": _adv("minecraft:impossible", parent="parity:chain_b", title="ChainC"),
    "inv_diamond": _adv("minecraft:inventory_changed", {"items": [{"items": "minecraft:diamond"}]}, "parity:root", "Diamond"),
    "placed_stone": _adv("minecraft:placed_block", {"location": {"type": "minecraft:match_block", "blocks": "minecraft:stone"}},
                         "parity:root", "PlacedStone"),
    "ate_gapple": _adv("minecraft:consume_item", {"item": {"items": "minecraft:golden_apple"}}, "parity:root", "AteGapple"),
    "killed_zombie": _adv("minecraft:player_killed_entity", {"entity": _ent("minecraft:zombie")}, "parity:root", "KilledZombie"),
    "hurt_zombie": _adv("minecraft:player_hurt_entity", {"entity": _ent("minecraft:zombie"), "damage": {"dealt": {"min": 0.5}}},
                        "parity:root", "HurtZombie"),
    "hurt_by_generic": _adv("minecraft:entity_hurt_player", {"damage": {"taken": {"min": 1}}}, "parity:root", "HurtPlayer"),
    "got_speed": _adv("minecraft:effects_changed", {"effects": {"minecraft:speed": {}}}, "parity:root", "GotSpeed"),
    "in_cobweb": _adv("minecraft:enter_block", {"block": "minecraft:cobweb"}, "parity:root", "InCobweb"),
    "shovel_dirt": _adv("minecraft:item_used_on_block", {"location": {"type": "minecraft:match_tool",
                                                                        "predicate": {"items": "minecraft:iron_shovel"}}},
                        "parity:root", "ShovelDirt"),
    "poked_zombie": _adv("minecraft:player_interacted_with_entity", {"item": {"items": "minecraft:stick"}, "entity": _ent("minecraft:zombie")},
                         "parity:root", "PokedZombie"),
}
TAGS = {
    "data/parity/tags/block/pb.json": json.dumps({"values": ["minecraft:stone", "#minecraft:logs", {"id": "parity:not_there", "required": False}]}),
    "data/parity/tags/block/pb_nested.json": json.dumps({"values": ["#parity:pb", "minecraft:dirt"]}),
    "data/parity/tags/item/pi.json": json.dumps({"values": ["minecraft:iron_sword", "#minecraft:swords"]}),
    "data/parity/tags/entity_type/pe.json": json.dumps({"values": ["minecraft:pig", {"id": "parity:ghost", "required": False}]}),
}
DATAPACKS = {
    "l2_prog": {"pack.mcmeta": json.dumps({"pack": {"description": "l2_prog", "min_format": 121, "max_format": 121}}),
                **{f"data/parity/advancement/{k}.json": v for k, v in ADV.items()}},
    "l2_tags": {"pack.mcmeta": json.dumps({"pack": {"description": "l2_tags", "min_format": 121, "max_format": 121}}), **TAGS},
}

def _parse_adv_no_xy(b):
    """`C.parse_adv` without the tree position (`xy`) of data pack advancements: vanilla lays the tree out per run from the
    iteration order of the loaded advancement map (a Java hash map of `Identifier`s), the order of sibling roots / children
    is not defined by the pack, so only the vanilla advancements keep their (extracted, fixed) positions."""
    out = C.parse_adv(b)
    for a in out.get("added", []):
        if isinstance(a, dict):
            # round 22: ALL positions are dropped. The vanilla layout of the vanilla tabs moves with the data pack too (the
            # same `minecraft:husbandry/balanced_diet` is at y 8.5, 11.0 ... in different vanilla runs: the children order
            # follows the Java hash-map iteration order of every loaded advancement id, data pack ones included); Pumpkin's
            # codegen positions are the pure-vanilla layout.
            a.pop("xy", None)
    try:   # round 10: the diff output cuts packets at 300 characters; keep the full parsed packets for comparison
        with open("/tmp/l2_adv_parse.log", "a") as fh:
            fh.write(json.dumps(out, sort_keys=True, default=str) + "\n")
    except OSError:
        pass
    return out


ADV_PARSE = {"update_advancements": _parse_adv_no_xy}


def _parse_stats_no_pickup(b):
    """`C.parse_award_stats` without the `picked_up` category (4): whether the mined block's drop (random velocity, 10 tick
    pickup delay) is collected before the bot's next action differs run to run on BOTH servers (r28: vanilla had `4:55`,
    then Pumpkin had it and vanilla not, with the bot standing next to the block)."""
    out = C.parse_award_stats(b)
    out["stats"] = [t for t in out["stats"] if t[0] != 4]
    return out


def hit(S, bot, target, tick):
    S.at(tick, lambda T: (T.bot(bot).look_at_entity(T.eid(target)), T.bot(bot).attack(T.eid(target))))


def poke(S, bot, target, tick):
    S.at(tick, lambda T: (T.bot(bot).look_at_entity(T.eid(target)), T.bot(bot).interact(T.eid(target))))


# ================================================================================================ PROG-01 advancements
def prog01_advancement_triggers(S):
    """PROG-01. Triggers fire the data pack's advancements and the client sees the same packets: inventory_changed
    (`item replace` of a diamond), consume_item (golden apple), placed_block (stone on the floor), effects_changed
    (speed), enter_block (teleport into a cobweb), item_used_on_block (iron shovel on dirt), player_hurt_entity and
    player_killed_entity (a zombie with 1 health), player_interacted_with_entity (stick on a zombie), entity_hurt_player
    (`/damage`). Compared per tick: the parsed update_advancements packets (progress as {criterion: obtained}, no
    timestamps; the first packet carries every vanilla advancement and stops the parse at an icon with components: both
    servers must stop at the same place) and the announcement chat messages (shift 1)."""
    S.rules(max_command_forks=65536, **RULES)  # sentinel rule (default value): own server run, other scenarios' bots join/leave and chat in the same run otherwise
    bot = S.bot("Pa", 0.5, 0, 0.5, yaw=0)
    S.block(4, 0, 0, "cobweb")
    S.block(-3, -1, 3, "dirt")
    z1 = S.summon("zombie", 0.5, 0, 2.0, f"{NOAI},Health:1f{SUN_SAFE}")
    z2 = S.summon("zombie", 2.5, 0, 2.0, NOAI + SUN_SAFE)
    z3 = S.summon("zombie", -1.5, 0, 2.0, NOAI + SUN_SAFE)
    S.at(2, lambda T: rejoin(T, bot, RawBot, parse=ADV_PARSE))
    S.cmd("effect give {bot:Pa} resistance 120 4 true", tick=3)
    give(S, bot, "hotbar.0", "golden_apple", tick=3)
    S.at(5, lambda T: (T.bot(bot).hotbar(0), T.bot(bot).use_item()))
    S.at(40, lambda T: T.bot(bot).release_use())
    S.cmd("item replace entity {bot:Pa} hotbar.3 with diamond", tick=42)
    give(S, bot, "hotbar.1", "stone 3", tick=43)
    S.at(45, lambda T: T.bot(bot).hotbar(1))
    F = S.abs(-2, -1, 3)
    S.at(46, lambda T: T.bot(bot).use_item_on(F[0], F[1], F[2], face=1))
    S.cmd("effect give {bot:Pa} speed 30 0 true", tick=48)
    give(S, bot, "hotbar.2", "iron_shovel", tick=49)
    S.at(51, lambda T: T.bot(bot).hotbar(2))
    D = S.abs(-3, -1, 3)
    S.at(52, lambda T: T.bot(bot).use_item_on(D[0], D[1], D[2], face=1))
    give(S, bot, "hotbar.4", "stick", tick=53)
    S.at(54, lambda T: T.bot(bot).hotbar(4))
    poke(S, bot, z3, 55)
    S.cmd("damage {bot:Pa} 2 minecraft:generic", tick=58)
    S.at(60, lambda T: T.bot(bot).hotbar(8))
    hit(S, bot, z2, 62)
    hit(S, bot, z1, 70)
    S.cmd("execute positioned {x0} {y0} {z0} run tp {bot:Pa} ~4 ~ ~", tick=76)
    S.watch(bot, None, events=("p:update_advancements", "system_chat"), event_shift=1)
    S.record(bot, "Health", mode="final")


def prog01_grant_revoke_commands(S):
    """PROG-01. `/advancement grant|revoke` with only, from, through, until on the impossible chain root -> chain_a -> chain_b
    -> chain_c (and a criterion form): the update_advancements packets (progress and removals) and announcements the bot
    gets, compared per tick with the timestamps dropped."""
    S.rules(max_command_sequence_length=65536, **RULES)  # sentinel rule (default value): own server run, other scenarios' bots join/leave and chat in the same run otherwise
    bot = S.bot("Pg", 0.5, 0, 0.5)
    S.at(2, lambda T: rejoin(T, bot, RawBot, parse=ADV_PARSE))
    for t, c in ((4, "advancement grant {bot:Pg} only parity:chain_b"),
                 (6, "advancement grant {bot:Pg} from parity:chain_b"),
                 (8, "advancement revoke {bot:Pg} only parity:chain_c"),
                 (10, "advancement revoke {bot:Pg} from parity:chain_a"),
                 (12, "advancement grant {bot:Pg} through parity:chain_b"),
                 (14, "advancement revoke {bot:Pg} until parity:chain_a"),
                 (16, "advancement grant {bot:Pg} until parity:chain_c"),
                 (18, "advancement revoke {bot:Pg} only parity:chain_a c"),
                 (20, "advancement grant {bot:Pg} only parity:chain_a c"),
                 (22, "advancement revoke {bot:Pg} from parity:root")):
        S.cmd(c, tick=t)
    S.watch(bot, None, events=("p:update_advancements", "system_chat"), event_shift=1)


# ================================================================================================ PROG-02 statistics
class StatsBot(RawBot):
    """Accumulates `award_stats` (vanilla answers every REQUEST_STATS with only the changed statistics and the answer tick
    depends on the round trip: the harness cadence differs from Pumpkin's, so the per-tick packets are not comparable).
    The last value of every (category, stat) is logged once as `p:stats_final` by `final()`."""

    def __init__(self, *a, **kw):
        super().__init__(*a, **kw)
        self.acc = {}

    def _syn(self, kind, d=None):
        if kind == "p:award_stats":
            for cat, stat, val in (d or {}).get("stats", []):
                self.acc[(cat, str(stat))] = val
            return None
        return super()._syn(kind, d)

    def final(self):
        super()._syn("p:stats_final", {"stats": sorted([c, s, v] for (c, s), v in self.acc.items())})


def request_stats(S, bot, ticks):
    """Pumpkin does not get vanilla's REQUEST_STATS sync round trips, so ask for the statistics every tick."""
    for t in ticks:
        S.at(t, lambda T: T.bot(bot).send("client_command", W().varint(1).bytes()) if T.run.d.side == "pumpkin" else None)


def prog02_stat_increments(S):
    """PROG-02. The statistics the server sends to a bot (`award_stats`, requested every tick by the harness) after
    walking 2 blocks (walk_one_cm in server-side centimetres), a jump (client leaves the ground upwards), mining a dirt
    block (mined), dropping an item (drop), taking damage (damage_taken), killing a 1-health zombie (mob_kills, killed),
    using an item (used) and dying (deaths). Time stats are dropped (join procedure differs); everything else is compared
    per tick as the sorted (category, stat, value) list."""
    S.rules(max_block_modifications=32768, **RULES)  # sentinel rule (default value): own server run, other scenarios' bots join/leave and chat in the same run otherwise
    bot = S.bot("Ps", 0.5, 0, 0.5, yaw=0)
    z = S.summon("zombie", 2.5, 0, 4.0, f"{NOAI},Health:1f{SUN_SAFE}")   # r28: 2.5 blocks from the bot's final spot (reach 3): the bot no longer walks away before the pickup
    S.block(2, 0, 2, "dirt")
    S.at(1, lambda T: rejoin(T, bot, StatsBot, parse={"award_stats": _parse_stats_no_pickup}))
    S.cmd("effect give {bot:Ps} haste 99 4 true", tick=2)
    give(S, bot, "hotbar.0", "stone 4", tick=2)
    give(S, bot, "hotbar.1", "iron_sword", tick=2)
    X, Y, Z = S.abs(0.5, 0, 0.5)
    for i in range(10):
        S.at(4 + i, lambda T, i=i: T.bot(bot).move(x=X + 0.2 * (i + 1), y=Y, z=Z, on_ground=True))
    # round 24: the bot ends the walk next to the dirt block (z + 1.0: at +1.4 the bot box overlapped the block, the move was rejected and the jump stat was lost; block at z 2..3) so the mined block's drop (random
    # velocity) is always inside the pickup box: vanilla picked it up (`picked_up` stat 4:55), Pumpkin's drop missed it
    S.at(15, lambda T: T.bot(bot).move(x=X + 2.0, y=Y + 0.42, z=Z + 1.0, on_ground=False))
    S.at(16, lambda T: T.bot(bot).move(x=X + 2.0, y=Y, z=Z + 1.0, on_ground=True))
    D = S.abs(2, 0, 2)
    S.at(18, lambda T: T.bot(bot).dig(D[0], D[1], D[2], 1, 0))
    S.at(19, lambda T: T.bot(bot).dig(D[0], D[1], D[2], 1, 3))
    S.at(21, lambda T: T.bot(bot).drop())
    S.at(23, lambda T: T.bot(bot).hotbar(1))
    S.cmd("damage {bot:Ps} 3 minecraft:generic", tick=26)
    # r28: no walk away at tick 28: the mined dirt's drop (pickup delay 10 ticks after tick 19) is collected at tick 29-30 on
    # vanilla (`picked_up` 4:55) and one tick later on Pumpkin (spawn-tick skip), after the bot had left the pickup box
    hit(S, bot, z, 30)
    S.cmd("kill {bot:Ps}", tick=36)
    S.at(40, lambda T: T.bot(bot).respawn())
    # registered last: the request of a tick must follow that tick's bot actions (vanilla answers the previous tick's
    # REQUEST_STATS after the same tick's packets)
    request_stats(S, bot, range(1, 46))
    # r28: no block watch of the dirt cell: Pumpkin's rejoined bot never decodes the setup block (only the break update), so the series differ from the first tick; the break is covered by the `mined` stat
    S.at(45, lambda T: T.bot(bot).final())
    S.watch(bot, None, events=("p:stats_final",))


# ================================================================================================ PROG-04 teams
def prog04_team_packets(S):
    """PROG-04. Every team command produces the same set_player_team packet bytes: create, display name, colour, prefix,
    suffix, friendly fire, see-friendly-invisibles, name tag visibility, collision rule, join (player and entity), leave,
    a second team, empty, remove."""
    S.rules(max_entity_cramming=24, **RULES)  # sentinel rule (default value): own server run, other scenarios' bots join/leave and chat in the same run otherwise
    bot = S.bot("Pt", 0.5, 0, 0.5)
    z = S.summon("zombie", 3.5, 0, 3.5, NOAI)
    S.at(1, lambda T: rejoin(T, bot, RawBot, raw={"set_player_team": 0}))
    cmds = ["team add t1", 'team modify t1 displayName {"text":"Team One"}', "team modify t1 color red",
            'team modify t1 prefix {"text":"[P] "}', 'team modify t1 suffix {"text":" (s)","color":"gray"}',
            "team modify t1 friendlyFire false", "team modify t1 seeFriendlyInvisibles false",
            "team modify t1 nametagVisibility hideForOtherTeams", "team modify t1 collisionRule pushOtherTeams",
            "team modify t1 deathMessageVisibility never", "team join t1 {bot:Pt}", f"team join t1 {U(z)}",
            "team leave {bot:Pt}", "team add t2", "team join t2 {bot:Pt}", "team empty t1", "team remove t1", "team remove t2"]
    for i, c in enumerate(cmds):
        S.cmd(c, tick=3 + i)
    S.watch(bot, None, events=("raw:set_player_team",))


def prog04_friendly_fire(S):
    """PROG-04. Two survival bots on a team with friendlyFire false: the attacker's hit does no damage (victim health
    unchanged, no damage packet); after `friendlyFire true` the hits damage the victim. Health and damage events per tick."""
    S.rules(**RULES)
    a = S.bot("Fa", 0.5, 0, 0.5, yaw=0)
    v = S.bot("Fv", 0.5, 0, 1.8, yaw=0)
    S.cmd("team add ff", tick=1)
    S.cmd("team modify ff friendlyFire false", tick=2)
    S.cmd("team join ff {bot:Fa} {bot:Fv}", tick=3)
    hit(S, a, v, 10)
    hit(S, a, v, 20)
    S.cmd("team modify ff friendlyFire true", tick=25)
    hit(S, a, v, 30)
    hit(S, a, v, 40)
    S.watch(v, None, "health", mode="shift", shift=1, events=("damage_event", "hurt_animation"), event_self=True, event_shift=1)
    S.record(v, "Health", mode="final")
    # round 15 probe: the r11 final health differs (18.33 vs 19.04) and the first difference is at tick 20; saturation,
    # food and exhaustion per tick of both bots tell a regeneration difference from a damage difference
    S.record(v, "foodSaturationLevel", "foodLevel", "foodExhaustionLevel", mode="tick", tol=1e-4, known="D58: PROBE (round 15): food state around the hits")
    S.record(a, "foodSaturationLevel", "foodExhaustionLevel", mode="tick", tol=1e-4, known="D58: PROBE (round 15): attacker exhaustion")
    S.record(v, "Health", mode="tick", tol=1e-4, known="D58: PROBE (round 15): victim health per tick")


# ================================================================================================ PROG-05 boss bars
def prog05_bossbar_commands(S):
    """PROG-05. `/bossbar` add, name, players (add and clear), colour, style, value, max, visible off/on, remove: the
    boss_event packets as exact bytes (the bar's random uuid dropped)."""
    S.rules(**RULES)
    bot = S.bot("Pb", 0.5, 0, 0.5)
    S.at(1, lambda T: rejoin(T, bot, RawBot, raw={"boss_event": 16}))
    cmds = ['bossbar add parity:b1 "Title"', "bossbar set parity:b1 players {bot:Pb}", "bossbar set parity:b1 color blue",
            "bossbar set parity:b1 style notched_10", "bossbar set parity:b1 max 50", "bossbar set parity:b1 value 30",
            "bossbar set parity:b1 visible false", "bossbar set parity:b1 visible true",
            'bossbar set parity:b1 name {"text":"Renamed","color":"gold"}', "bossbar set parity:b1 style progress",
            "bossbar set parity:b1 players", "bossbar set parity:b1 players @a", "bossbar remove parity:b1"]
    for i, c in enumerate(cmds):
        S.cmd(c, tick=3 + i)
    S.watch(bot, None, events=("raw:boss_event",))


# ================================================================================================ PROG-06 tab list
def prog06_tab_updates(S):
    """PROG-06. What an observer's tab list gets: a player's game mode changes (player_info_update entries: game mode,
    count), a team join (set_player_team bytes), a leave (player_info_remove bytes) and the re-join (add-player update
    with its action mask and entry count) and the join/leave chat messages."""
    S.rules(random_tick_speed=3, **RULES)  # sentinel rule (default value): own server run, other scenarios' bots join/leave and chat in the same run otherwise
    a = S.bot("Ta", 0.5, 0, 0.5)
    o = S.bot("To", 4.5, 0, 0.5)
    S.cmd("team remove tab", tick=0)   # round 10: a team `tab` left by an earlier run showed up in the observer's join packets on Pumpkin
    S.at(1, lambda T: rejoin(T, o, RawBot, raw={"player_info_remove": 0, "set_player_team": 0}))
    for t, gm in ((3, "creative"), (5, "spectator"), (7, "adventure"), (9, "survival")):
        S.cmd(f"gamemode {gm} {{bot:Ta}}", tick=t)
    S.cmd("team add tab", tick=11)
    S.cmd("team modify tab color green", tick=12)
    S.cmd("team join tab {bot:Ta}", tick=13)
    S.at(16, lambda T: rejoin(T, a, RawBot))
    S.watch(o, None, events=("player_info_update", "raw:player_info_remove", "raw:set_player_team", "system_chat"), event_shift=1,
            # round 25: the live JSON of To6 shows ONE full-add of Ta per join on Pumpkin's code path (`spawn_java_player`:
            # own entry + one packet with the others); the extra one at tick 1 is the original join's last packet arriving
            # after the harness rejoin started (the bot logs it at tick 1, vanilla delivered it before)
            event_known=('only on pumpkin at tick 1: player_info_update {"_left": "eed531ff0efb3645a4706a9612df681f035461360000000100000001", "actions": 255',
                         "the first join's Ta add entry reaches the bot at the rejoin tick on Pumpkin"))


# ================================================================================================ PROG-07 chat
def prog07_chat_commands(S):
    """PROG-07, CMD-06. The chat packets (exact bytes) players get from `/say`, `/me`, `/msg`, `/tell`, `/teammsg` run by the console
    and by a player (`execute as`), and a `/tellraw` with click and hover events: disguised_chat (message, chat type id,
    sender and target names) and system_chat (component bytes, overlay flag) for both bots."""
    S.rules(players_sleeping_percentage=100, **RULES)  # sentinel rule (default value): own server run, other scenarios' bots join/leave and chat in the same run otherwise
    a = S.bot("Ca", 0.5, 0, 0.5)
    b = S.bot("Cb", 4.5, 0, 0.5)
    raw = {"disguised_chat": 0, "system_chat": 0}
    S.at(1, lambda T: rejoin(T, a, RawBot, raw=raw))
    S.at(1, lambda T: rejoin(T, b, RawBot, raw=raw))
    S.cmd("team remove chat", tick=0)
    S.cmd("team add chat", tick=3)
    S.cmd("team join chat {bot:Ca} {bot:Cb}", tick=4)
    cmds = ["say hello world", "execute as {bot:Ca} run say hi from a", "me waves", "execute as {bot:Ca} run me waves",
            "msg {bot:Cb} private text", "execute as {bot:Ca} run msg {bot:Cb} secret", "execute as {bot:Cb} run tell {bot:Ca} reply",
            "execute as {bot:Ca} run teammsg team text",
            'tellraw @a {"text":"raw","click_event":{"action":"run_command","command":"/say hi"},"hover_event":{"action":"show_text","value":"tip"}}',
            'tellraw {bot:Ca} [{"translate":"chat.type.text","with":["x","y"]},{"selector":"@s"},{"score":{"name":"@s","objective":"nope"}}]']
    for i, c in enumerate(cmds):
        S.cmd(c, tick=6 + 2 * i)
    S.watch(a, None, events=("raw:disguised_chat", "raw:system_chat"), event_shift=1)
    S.watch(b, None, events=("raw:disguised_chat", "raw:system_chat"), event_shift=1)


# ================================================================================================ PROG-08 titles/sounds/particles
def prog08_title_sound_particle(S):
    """PROG-08. `/title` times/title/subtitle/actionbar/clear/reset, `/playsound` (registered and inline sound names,
    volume, pitch, minimum volume), `/stopsound` and `/particle` (plain, dust with colour, block, item, count 0 velocity mode,
    `force`) as exact packet bytes: set_title_text, set_subtitle_text, set_titles_animation, clear_titles,
    set_action_bar_text, stop_sound, sound (decoded, random seed dropped) and level_particles."""
    S.rules(**RULES)
    bot = S.bot("Pp", 0.5, 0, 0.5)
    raw = {"set_title_text": 0, "set_subtitle_text": 0, "set_titles_animation": 0, "clear_titles": 0,
           "set_action_bar_text": 0, "stop_sound": 0, "level_particles": 0}
    S.at(1, lambda T: rejoin(T, bot, RawBot, raw=raw))
    H = "execute positioned {x0} {y0} {z0} run "
    cmds = ["title {bot:Pp} times 5 20 5", 'title {bot:Pp} title {"text":"Hello","color":"red","bold":true}',
            'title {bot:Pp} subtitle {"translate":"chat.type.text","with":["a","b"]}', 'title {bot:Pp} actionbar {"text":"Bar"}',
            "title {bot:Pp} clear", "title {bot:Pp} reset", 'title {bot:Pp} title ""',
            H + "playsound minecraft:block.note_block.harp master {bot:Pp} ~ ~ ~ 1 1 0",
            H + "playsound parity:custom.sound record {bot:Pp} ~ ~ ~ 2 0.5 0.1",
            H + "playsound minecraft:entity.pig.ambient neutral {bot:Pp} ~ ~ ~ 0.3 2",
            "stopsound {bot:Pp} master minecraft:block.note_block.harp", "stopsound {bot:Pp} *", "stopsound {bot:Pp} record",
            H + "particle minecraft:flame ~ ~1 ~ 0.5 0.5 0.5 0.01 4 normal {bot:Pp}",
            H + "particle minecraft:dust{color:[1.0,0.0,0.0],scale:1.5} ~ ~1 ~ 0 0 0 0 1 normal {bot:Pp}",
            H + 'particle minecraft:block{block_state:"minecraft:stone"} ~ ~1 ~ 0 0 0 0 2 force {bot:Pp}',
            H + 'particle minecraft:item{item:{id:"minecraft:diamond"}} ~ ~1 ~ 0 0 0 0 2 normal {bot:Pp}',
            H + "particle minecraft:cloud ~ ~1 ~ 1 0 0 1 0 normal {bot:Pp}"]
    for i, c in enumerate(cmds):
        S.cmd(c, tick=3 + i)
    S.watch(bot, None, events=tuple("raw:" + n for n in raw) + ("sound",), event_ignore=("seed",))


# ================================================================================================ STRU-12 /locate
def stru12_locate(S):
    """STRU-12. `/locate structure` and `/locate biome` from the scenario origin return the same distance (stored as the
    command result in probe entities) for a village tag, mansion, monument, stronghold, mineshaft tag, desert pyramid, trail
    ruins and a plains biome: the structure start positions the server derives from the seed agree. A structure that is
    not found stores 0."""
    S.rules(**RULES)
    S.bot("Sl", -7.5, 0, -7.5)
    H = "execute positioned {x0} {y0} {z0} run "
    qs = ["structure #minecraft:village", "structure minecraft:mansion", "structure minecraft:monument",
          "structure minecraft:stronghold", "structure #minecraft:mineshaft", "structure minecraft:desert_pyramid",
          "structure minecraft:trail_ruins", "biome minecraft:plains"]
    ps = [probe(S, i, z=6.5 + 0) for i in range(len(qs))]
    for i, q in enumerate(qs):
        store(S, ps[i], 3 + i, f"run locate {q}", prefix=H)
    # trilateration probes (round 6): the distance from two more origins pins the position of the found monument /
    # desert pyramid (n = 8..11), so the next run shows which candidate chunk each server picks
    n = len(qs)
    # biome of the two candidates only Pumpkin accepts (round 7 trace: monument chunk (138,-16), desert pyramid chunk (-188,76)):
    # does the structure's biome tag hold there on vanilla too (probes 12..)? absolute coordinates, bit-per-probe
    cands = [("minecraft:has_structure/ocean_monument", 2216, y, -248) for y in (30, 45, 62)] + \
            [("minecraft:has_structure/desert_pyramid", -3000, y, 1224) for y in (62, 70, 80)]
    # round 8: the first probes agreed on both servers (the centre biome is not the difference), so test the 59x59 surrounding
    # area `OceanMonumentStructure` requires (`required_ocean_monument_surrounding`) at the corners / edges, y = 34, 63, 92
    sur = [(2217 + dx, y, -247 + dz) for (dx, dz) in ((-29, -29), (29, -29), (-29, 29), (29, 29), (0, 0)) for y in (34, 92)] \
        + [(2217 + dx, 63, -247 + dz) for (dx, dz) in ((-29, 0), (29, 0), (0, -29), (0, 29))]
    for j, (cx, cy, cz) in enumerate(sur):
        pb = probe(S, 18 + j, z=6.5 + 0)
        store(S, pb, 6 + (j % 7), f"if biome {cx} {cy} {cz} #minecraft:required_ocean_monument_surrounding", how="success")
    # round 15: `/place structure` bypasses the start biome predicate (vanilla `PlaceCommand` passes `biome -> true`) but keeps the
    # structure's own validity checks (monument: `getBiomesWithin(centre, seaLevel, 29)` all in the surrounding tag): success
    # 0/1 at the two candidate chunks tells whether the start itself is rejected (both servers place into far chunks)
    for j, (q, px, pz) in enumerate((("minecraft:monument", 2216, -248), ("minecraft:desert_pyramid", -3000, 1224))):
        pq = probe(S, 40 + j, z=6.5 + 0)
        store(S, pq, 9 + j, f"run place structure {q} {px} 63 {pz}", how="success")
    for j, (tag, cx, cy, cz) in enumerate(cands):
        pb = probe(S, 12 + j, z=6.5 + 0)
        store(S, pb, 6 + j, f"if biome {cx} {cy} {cz} #{tag}", how="success")
    for j, q in enumerate(("structure minecraft:monument", "structure minecraft:desert_pyramid")):
        for k, off in enumerate(("~2048 ~ ~", "~ ~ ~2048")):
            pp = probe(S, n + 2 * j + k, z=6.5 + 0)
            store(S, pp, 3 + n + 2 * j + k, f"run locate {q}", prefix=H.replace("run ", f"positioned {off} run "))


# ================================================================================================ BIOM weather
def biom01_weather_gradient(S):
    """BIOM-01. With `advance_weather` on, `/weather rain 50` then `/weather thunder 40` and `/weather clear`: the game
    events a client gets every tick (begin/end raining, rain level and thunder level gradients as floats) and the end of
    the timed rain, all per tick with shift 0. Own server group (the rule differs from the others)."""
    S.rules(difficulty="normal", time=6000, advance_weather=True)
    bot = S.bot("Bw", 0.5, 0, 0.5)
    S.cmd("weather rain 50", tick=2)
    S.cmd("weather thunder 40", tick=75)
    S.cmd("weather clear", tick=130)
    S.watch(bot, None, events=("game_event",))


def biom01_lightning_effects(S):
    """BIOM-01. `summon lightning_bolt` on: a pig (zombified piglin), a villager (witch), a creeper (powered), a red
    mooshroom (brown), a cow (damage and fire ticks), a block of planks (fire above it), a dropped item (survives) and an
    armor stand: results as probe counts/NBT after 40 ticks. Known open (KNOWN_ISSUES): a lightning-struck turtle is killed
    in vanilla and not in Pumpkin."""
    S.rules(**RULES)
    S.extent = (-40, -40, 40, 40)
    S.bot("Bl", -30.5, 0, -30.5)
    H = "execute positioned {x0} {y0} {z0} run "
    spots = {"pig": (-12, 0, "pig"), "villager": (-6, 0, "villager"), "creeper": (0, 0, "creeper"),
             "mooshroom": (6, 0, "mooshroom"), "cow": (12, 0, "cow")}
    cow = None
    for k, (x, z, t) in spots.items():
        h = S.summon(t, x + 0.5, 0, z + 5.5, NOAI + (",Type:\"red\"" if t == "mooshroom" else ""))
        if t == "cow":
            cow = h
        S.cmd(H + f"summon lightning_bolt ~{x} ~ ~{z + 5}", tick=4)
    S.block(-12, -1, -6, "oak_planks")
    S.cmd(H + "summon lightning_bolt ~-12 ~ ~-6", tick=4)
    dia = S.summon("item", 18.5, 0, 5.5, 'Item:{id:"minecraft:diamond",count:1},PickupDelay:32767s,Motion:[0.0d,0.0d,0.0d]')
    S.record(dia, "Health", "Fire", mode="seq", known="D182: (b) with D1: the item survives or burns by the 1..3 flash draw of `LightningBolt` (each flash is a new 5 damage hit on the item); the strict result is the envelope probe ps[8] / ps[9] below")
    S.cmd(H + "summon lightning_bolt ~18 ~ ~5", tick=4)
    S.record(cow, "Health", "Fire", mode="final", tol=0.01,
             known="D182: (b) with D1 (approved 2026-11-30): a bolt has 1..3 flashes (`random.nextInt(3) + 1`) separated by random delays; each flash after the 10-tick hurt window deals 5 again, so the 10-health cow dies only when the bolt flashes at least twice early enough. The strict check is the envelope probe ps[8] (cow not at full health) below")
    ps = [probe(S, i, x=-6.5, z=-1.5) for i in range(10)]
    store(S, ps[0], 30, "if entity @e[type=zombified_piglin,distance=..40]", how="success", prefix=H)
    store(S, ps[1], 30, "if entity @e[type=witch,distance=..40]", how="success", prefix=H)
    store(S, ps[2], 30, "if entity @e[type=creeper,nbt={powered:1b},distance=..40]", how="success", prefix=H)
    store(S, ps[3], 30, "if entity @e[type=mooshroom,nbt={Type:\"brown\"},distance=..40]", how="success", prefix=H)
    store(S, ps[4], 30, "if entity @e[type=pig,distance=..40]", how="success", prefix=H)
    store(S, ps[5], 30, "if entity @e[type=item,distance=..40]", how="success", prefix=H,
          known="D182: (b) with D1: any item left = the diamond surviving the 1..3 flash draws (same draw as ps[7]; failed 2026-12-11 integ run: vanilla burned, Pumpkin kept)")
    store(S, ps[6], 30, "if block ~-12 ~ ~-6 minecraft:fire", how="success", prefix=H)
    # round 25 diagnostic: is it the diamond that survives (vs another item entity of the scenario)?
    store(S, ps[7], 30, 'if entity @e[type=item,nbt={Item:{id:"minecraft:diamond"}},distance=..40]', how="success", prefix=H,
          known="D182: (b) with D1: the diamond item alone: it survives or burns by the flash draws")
    # strict envelope checks (written 2026-12-07, not yet run): every bolt hits for 5 on its first flash (`thunderHit` -> `hurt(lightning, 5)`),
    # so on BOTH servers the 10-health cow is no longer at full health (hurt or dead), and the first flash alone sets the planks' cell on
    # fire (`spawnFire` at the strike cell) whatever the later random flashes do. Both probes must read 1 on both servers.
    store(S, ps[8], 30, "unless entity @e[type=cow,nbt={Health:10.0f},distance=..40]", how="success", prefix=H)
    store(S, ps[9], 12, "if block ~-12 ~ ~-6 minecraft:fire", how="success", prefix=H)


def biom02d_fire_rain(S):
    """BIOM-02d. Fire at age 15 on netherrack in a plains biome is put out by rain within 250 ticks (probe: no fire
    block); an identical fire under a roof stays (probe: fire). Biome set with `fillbiome` so the precipitation does not
    depend on the world generator."""
    S.rules(**RULES)
    S.bot("Bf", -7.5, 0, -7.5)
    S.cmd("execute positioned {x0} {y0} {z0} run fillbiome ~-8 ~-2 ~-4 ~8 ~12 ~12 minecraft:plains", tick=0)
    S.block(0, -1, 3, "netherrack")
    S.block(0, 0, 3, "fire[age=15]")
    S.block(5, -1, 3, "netherrack")
    S.block(5, 0, 3, "fire[age=15]")
    S.fill(4, 3, 2, 6, 3, 4, "stone")
    S.cmd("weather rain", tick=2)
    ps = [probe(S, i, x=-6.5, z=8.5) for i in range(2)]
    X, Y, Z = S.abs(0, 0, 3)
    store(S, ps[0], 250, f"if block {X} {Y} {Z} minecraft:fire", how="success")
    store(S, ps[1], 250, f"if block {X + 5} {Y} {Z} minecraft:fire", how="success")


def biom02h_snow_golem_series(S):
    """BIOM-02h. Snow golem health every tick (tolerance 0): in a desert it melts (`fillbiome`), in plains it does not, in
    plains standing in water it is hurt. NoAI, so only the melting and water damage tick."""
    S.rules(**RULES)
    S.bot("Bg", -7.5, 0, -7.5)
    S.cmd("execute positioned {x0} {y0} {z0} run fillbiome ~-4 ~-2 ~-4 ~4 ~4 ~4 minecraft:desert", tick=0)
    S.cmd("execute positioned {x0} {y0} {z0} run fillbiome ~6 ~-2 ~-4 ~14 ~4 ~4 minecraft:plains", tick=0)
    S.block(10, 0, 0, "water")
    d = S.summon("snow_golem", 0.5, 0, 0.5, f"{P},NoAI:1b,Silent:1b", tick=2)
    p = S.summon("snow_golem", 6.5, 0, 0.5, f"{P},NoAI:1b,Silent:1b", tick=2)
    w = S.summon("snow_golem", 10.5, 0, 0.5, f"{P},NoAI:1b,Silent:1b", tick=2)
    S.record(d, "Health")
    S.record(p, "Health")
    S.record(w, "Health")


def biom09_ice_snow_runtime(S):
    """BIOM-09 / BLKS-10. Ice and snow layers under block light at run time (`random_tick_speed` 3000, so every block is random ticked many
    times; final state read at the end). Ice melts to water when the block light inside it is above 8 (11 minus its
    light block 3, the ice itself dims the light by 3): ice 4 blocks (light 9) from a glowstone melts, ice 5 blocks away (light 8)
    and ice with no light nearby stay, packed ice next to the glowstone stays. A snow layer melts away when the block light is above
    11: 3 blocks from the glowstone (light 12) and next to it, and stays 4 blocks away (light 11). Probes read each position
    (`execute if block`)."""
    S.rules(difficulty="normal", time=6000, random_tick_speed=3000)
    S.bot("Bi", 0.5, 0, 0.5)
    S.block(-7, 0, 5, "glowstone")
    S.block(-3, 0, 5, "ice")       # distance 4: air 12 - 3 = light 9 > 8, melts
    S.block(-2, 0, 5, "ice")       # distance 5: light 8 (and less behind the first ice), stays
    S.block(7, 0, 5, "ice")        # far from any light, stays
    S.block(-7, 0, 4, "packed_ice")   # beside the glowstone: packed ice never melts
    S.block(-7, 0, -4, "glowstone")    # second light on the other side of the arena (the melt water of the ice must not reach the snow)
    S.block(-4, 0, -5, "snow[layers=1]")  # distance 4 from the glowstone (-7,0,-4): light 11, stays
    S.block(-5, 0, -5, "snow[layers=2]")  # distance 3: light 12 > 11, vanishes
    S.block(-6, 0, -4, "snow[layers=3]")  # next to the glowstone, vanishes
    S.block(7, 0, -4, "snow[layers=1]")   # far from any light, stays
    checks = [("minecraft:water", (-3, 0, 5)), ("minecraft:ice", (-2, 0, 5)), ("minecraft:ice", (7, 0, 5)), ("minecraft:packed_ice", (-7, 0, 4)),
              ("minecraft:snow", (-4, 0, -5)), ("minecraft:air", (-5, 0, -5)), ("minecraft:air", (-6, 0, -4)), ("minecraft:snow", (7, 0, -4))]
    for i, (blk, (x, y, z)) in enumerate(checks):
        p = probe(S, i)
        store(S, p, 40, "if block %d %d %d %s" % (*S.abs(x, y, z), blk), how="success")


def biom09_snow_golem_trail(S):
    """BIOM-09. The snow golem's snow trail. A NoAI snow golem in plains is teleported one block along +x every 2 ticks (its
    `aiStep` places a snow layer on each air block it passes whose floor holds one, `mob_griefing` on); a second golem is
    walked the same way on the far side over a path whose middle block is already a stone block (nothing placed there) and a
    water block (no snow on water). Each cell is read at the end (`execute if block`)."""
    S.rules(difficulty="normal", time=6000)
    S.bot("Bt", 0.5, 0, 6.5)
    S.block(-1, 0, -3, "stone")      # occupied cell on the second path
    S.block(1, -1, -3, "water")      # water below the cell: no snow on water
    g1 = S.summon("snow_golem", -3.5, 0, 0.5, f"{P},NoAI:1b,Silent:1b,Invulnerable:1b", tick=1)
    g2 = S.summon("snow_golem", -3.5, 0, -2.5, f"{P},NoAI:1b,Silent:1b,Invulnerable:1b", tick=1)
    for k in range(1, 8):
        S.cmd("tp %s %f %f %f" % (U(g1), *S.abs(-3.5 + k, 0, 0.5)), tick=1 + 2 * k)
        S.cmd("tp %s %f %f %f" % (U(g2), *S.abs(-3.5 + k, 0, -2.5)), tick=1 + 2 * k)
    cells = [(x, 0, 0) for x in range(-4, 4)] + [(x, 0, -3) for x in range(-4, 4)]
    for i, (x, y, z) in enumerate(cells):
        p = probe(S, i % 16, z=6.5 + i // 16)
        store(S, p, 24, "if block %d %d %d minecraft:snow" % S.abs(x, y, z), how="success")


def biom09_powder_snow_freeze(S):
    """BIOM-09 / BLKS-10. Entities inside powder snow: a NoAI cow and two survival bots (one with a leather helmet, which makes it
    freeze immune). `TicksFrozen` and `Health` every tick for 200 ticks (freezing damage starts at 140 frozen ticks and
    repeats every 40)."""
    S.rules(**RULES)
    S.block(0, 0, 3, "powder_snow")
    cow = S.summon("cow", 0.5, 0, 3.5, NOAI)
    a = S.bot("Fz", 4.5, 0, 3.5)
    b = S.bot("Fy", -4.5, 0, 3.5)
    S.block(4, 0, 3, "powder_snow")
    S.block(-5, 0, 3, "powder_snow")
    give(S, b, "armor.head", "leather_helmet")
    S.cmd("execute positioned {x0} {y0} {z0} run tp {bot:Fz} ~4.5 ~ ~3.5", tick=2)
    S.cmd("execute positioned {x0} {y0} {z0} run tp {bot:Fy} ~-4.5 ~ ~3.5", tick=2)
    why = ("D58: KNOWN_ISSUES round 5 (biom09): TicksFrozen counts +1 per tick in powder snow on both servers; the entity / bot is in "
           "the snow a different number of setup ticks before tick 0 (vanilla 9 / 70 / 70, Pumpkin 11 / 73 / 71 at the first "
           "sample), so the damage ticks (140 + 40n) shift by that offset")
    S.record(cow, "TicksFrozen", "Health", known=why)
    S.record(a, "TicksFrozen", "Health", known=why)
    S.record(b, "TicksFrozen", "Health", known=why)


# ================================================================================================ DATA
def data07_biome_packets(S):
    """DATA-07/CONN-06. `/fillbiome` over a partial chunk area, across a chunk border and over a vertical range: the
    `chunks_biomes` packet bytes the client gets (chunk positions and the section biome palettes) and `execute if biome`
    results at nine points (probes). The biome data that reaches clients after a runtime change is identical."""
    S.rules(**RULES)
    bot = S.bot("Db", -7.5, 0, -7.5)
    S.at(1, lambda T: rejoin(T, bot, RawBot, raw={"chunks_biomes": ("biomes", 0)}))
    X, Y, Z = S.abs(0, 0, 0)
    S.cmd(f"fillbiome {X} {Y} {Z} {X + 7} {Y + 3} {Z + 7} minecraft:desert", tick=4)
    S.cmd(f"fillbiome {X + 12} {Y} {Z} {X + 21} {Y + 3} {Z + 3} minecraft:deep_ocean", tick=7)
    S.cmd(f"fillbiome {X} {Y + 8} {Z + 8} {X + 3} {Y + 40} {Z + 11} minecraft:badlands", tick=10)
    ps = [probe(S, i, x=-6.5, z=9.5) for i in range(9)]
    pts = [(0, 0, 0), (7, 3, 7), (8, 0, 0), (12, 0, 0), (21, 3, 3), (16, 0, 2), (0, 8, 8), (3, 30, 11), (4, 30, 11)]
    for p, (dx, dy, dz) in zip(ps, pts):
        store(S, p, 14, f"if biome {X + dx} {Y + dy} {Z + dz} #minecraft:is_overworld", how="success")
    S.watch(bot, None, events=("raw:chunks_biomes",), event_shift=1)


def data15_tag_pack_reload(S):
    """DATA-15. The data pack `l2_tags` (block tag with a nested tag and an optional missing entry, an item tag with a
    nested vanilla tag, an entity tag with an optional missing id): `if block #parity:pb`, `#parity:pb_nested`, `clear
    #parity:pi`, `@e[type=#parity:pe]` before, after `/reload`, after `/datapack disable file/l2_tags` (tags vanish) and
    after enabling it again; the update_tags digest each reload sends. Results stored in probes."""
    S.rules(**RULES)
    bot = S.bot("Dt", 0.5, 0, 0.5)
    # round 13: the Pumpkin world starts from the level.dat of the FINISHED vanilla run, where this scenario's
    # `datapack disable` left l2_tags in `DataPacks.Disabled` (no pack tags at all on Pumpkin, even at startup and
    # after /reload). Enable it again first (a no-op error on vanilla, where it is still enabled at the start).
    S.cmd('datapack enable "file/l2_tags"', tick=0)
    S.at(1, lambda T: rejoin(T, bot, RawBot, raw={"update_tags": ("tags", 0)}))
    X, Y, Z = S.abs(2, 0, 3)
    S.block(2, 0, 3, "oak_log")
    S.block(3, 0, 3, "stone")
    S.block(4, 0, 3, "dirt")
    S.block(5, 0, 3, "birch_planks")
    give(S, bot, "hotbar.0", "iron_sword", tick=2)
    S.summon("pig", -3.5, 0, 3.5, NOAI)
    # one probe per query (the old `i % 14` labels made the third pass overwrite the first, so the first-pass block
    # queries were never compared); 18..20 are controls with vanilla tags: they tell "the query path is broken" from
    # "the data pack tag overlay is empty"
    ps = [probe(S, i, x=-6.5 - 14 * (i // 14), z=8.5 + i // 14) for i in range(21)]
    H = "execute positioned {x0} {y0} {z0} run "
    store(S, ps[18], 5, f"if block {X} {Y} {Z} #minecraft:logs", how="success")
    store(S, ps[19], 6, "run clear @a #minecraft:swords 0", how="result")
    store(S, ps[20], 7, "if entity @e[type=#minecraft:undead]", how="success")

    def queries(t0, idx):
        qs = [(f"if block {X} {Y} {Z} #parity:pb", "success"), (f"if block {X + 1} {Y} {Z} #parity:pb", "success"),
              (f"if block {X + 2} {Y} {Z} #parity:pb_nested", "success"), (f"if block {X + 3} {Y} {Z} #parity:pb_nested", "success"),
              ("run clear @a #parity:pi 0", "result"), ("if entity @e[type=#parity:pe,distance=..8]", "success")]
        for i, (q, how) in enumerate(qs):
            store(S, ps[idx + i], t0 + i, q, how=how, prefix=H if "@e" in q else "")
    queries(4, 0)
    S.cmd("reload", tick=12)
    queries(24, 6)
    S.cmd('datapack disable "file/l2_tags"', tick=34)
    queries(46, 12)
    S.watch(bot, None, events=("raw:update_tags",), event_shift=2)


SCENARIOS = [
    ("prog01_advancement_triggers", prog01_advancement_triggers, 90),
    ("prog01_grant_revoke_commands", prog01_grant_revoke_commands, 28),
    ("prog02_stat_increments", prog02_stat_increments, 46),
    ("prog04_team_packets", prog04_team_packets, 26),
    ("prog04_friendly_fire", prog04_friendly_fire, 50),
    ("prog05_bossbar_commands", prog05_bossbar_commands, 20),
    ("prog06_tab_updates", prog06_tab_updates, 26),
    ("prog07_chat_commands", prog07_chat_commands, 32),
    ("prog08_title_sound_particle", prog08_title_sound_particle, 24),
    ("stru12_locate", stru12_locate, 14),
    ("biom01_weather_gradient", biom01_weather_gradient, 150),
    ("biom01_lightning_effects", biom01_lightning_effects, 36),
    ("biom02d_fire_rain", biom02d_fire_rain, 255),
    ("biom02h_snow_golem_series", biom02h_snow_golem_series, 100),
    ("biom09_powder_snow_freeze", biom09_powder_snow_freeze, 200),
    ("biom09_ice_snow_runtime", biom09_ice_snow_runtime, 44),
    ("biom09_snow_golem_trail", biom09_snow_golem_trail, 28),
    ("data07_biome_packets", data07_biome_packets, 18),
    ("data15_tag_pack_reload", data15_tag_pack_reload, 56),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
