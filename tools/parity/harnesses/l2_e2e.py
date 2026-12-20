"""L2 end-to-end evidence (E2E-01..03, E2EX-01..05, E2EX-07): the L1 smoke scenarios (e2e_smoke) compared only booleans
("did it work"). L2 (docs/parity/STRATEGY.md) needs the COMMON PATH TO MATCH EXACTLY, so every scenario here runs the same
bot session on real vanilla 26.3 and the real `pumpkin` binary and compares EXACT values read back through console
commands both servers share: `data get entity/block/storage` reply text (positions, health, inventory slot layout, owner
arrays, items of containers), full block-state tests, scoreboard values, console log lines ("X joined the game", chat
lines, command feedback), and raw/decoded clientbound packets the bot saw (login and respawn payload bytes, block updates,
block events, hurt packets, system chat NBT).

A check is one (row, name) -> value. Value types: str / bool / int / list / dict (compared with ==).
  SAME          equal on both servers
  DIFF          different: a mismatch, counted, unless DOCUMENTED below lists (row, check) with the reason (then printed as
                'documented' and not counted; every entry must also be in docs/parity/KNOWN_ISSUES.md or DEVIATIONS.md)
  NO ANSWER     both servers produced an error/empty reply for a console query (scenario flaw, reported, not counted;
                fix the scenario before using the row as evidence)
A scenario that raises (bot refused, server died) on either side is a failure and counted as a mismatch.

PASS MARK for raising a row to L2: 0 mismatches for its checks (documented differences allowed and cited in the row note),
and no NO-ANSWER check that is the only evidence of an outcome.

Rows: E2E-01 (join/move/relog exact state and join packet payload), E2E-02 (two players: block sync, PvP damage, chat),
E2E-03 (dimension trip and 1200-tick hopper/furnace run), E2EX-01 (survival start: pickup slot, crafted layout, bed spawn,
death drops and xp orbs), E2EX-02 (building/redstone full block states and block events), E2EX-03 (combat: sword damage
sequence, armour reduction, creeper explosion damage, wolf owner, breeding), E2EX-04 (nether portal and end trip: arrival
and dragon/crystal counts, end portal activation), E2EX-05 (multiplayer: hand-over, relog persistence, team/score
feedback, join/leave lines), E2EX-07 (datapack: functions, recipe/loot/advancement feedback, command block).
E2EX-06 and E2EX-08 have their own harnesses: `e2e_import` and `l2_e2e_modes`.
Rig notes: both servers run with allow-flight (the bot never simulates ground physics, vanilla would kick it for floating)
and max-players 200 (the login payload carries it), respawn_radius 0 and a fixed world spawn (the first-join position is
otherwise drawn from the world random), stray item entities from the vanilla terrain the platform fill clears are removed
before each measured drop, and natural regeneration / sunlight burning are off where a health value is compared.
L3 scenarios (second set, labels `<row>b`, `SCENARIOS_L3`): duplicate login / kick / creative and operator relog (E2E-01b), concurrent
placement, shared chest, sword PvP, friendly fire, spectator teleport (E2E-02b), crops / cane / cactus / wart under saturated random ticks,
night spawning, a furnace and hopper running while the player is away (E2E-03b), furnace menu run, bed spawn, respawn without bed,
keep_inventory (E2EX-01b), wall / door / observer clock / repeater line / dispenser (E2EX-02b), bow, shield, villager trade (E2EX-03b),
elytra flight and landing (E2EX-04b), operator commands sent by a client, whisper, sidebar packets, ender chest (E2EX-05b), dialog, custom click,
`tick step` function tag, schedule, macro (E2EX-07b). Fortress / bastion visits are not covered (D189).
Env: L2E2E_SET=l2|l3 (default both), L2E2E_ONLY=<row,...> (e.g. E2EX-03b).

Run: python3 tools/parity/parity.py l2_e2e        (about 12-15 minutes for the L2 set, 15-20 more for the L3 set: two sequential server runs)
Env: PUMPKIN_BIN (default target/parity/pumpkin), PARITY_XMX, L2E2E_ONLY=<row,...>, L2E2E_SERVERS=vanilla|pumpkin (raw
values only).
Result: .local/parity/l2_e2e/last.json
"""
import json
import os
import re
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parents[0] / "bot"))
import e2e_smoke as es  # noqa: E402
import server_ops as so  # noqa: E402
from proto import W, offline_uuid  # noqa: E402

NAME = "l2_e2e"
AREA = "L2 end-to-end: exact state/packet comparison of bot sessions (join, multiplayer, dimensions, survival, redstone, combat, datapack)"

Y = es.Y
NOISE = {"keep_alive", "ping", "set_time", "move_entity_pos", "move_entity_pos_rot", "move_entity_rot", "teleport_entity",
         "entity_position_sync", "rotate_head", "set_entity_motion", "update_attributes", "award_stats", "set_entity_data",
         "chunk_batch_start", "chunk_batch_finished"}

# (row, check) -> reason. Only differences understood and recorded in KNOWN_ISSUES.md / DEVIATIONS.md belong here.
DOCUMENTED = {
    ("E2E-01", "join_packet_order"): "D34: join packet order (l2_e2e): Pumpkin sends player_info_update/ticking_state/ticking_step early and set_health before player_position",
    ("E2E-01", "login_payload_after_entity_id"): "D35, D188: enforcesSecureChat in login (Pumpkin always sends true) and the order of the dimension names (vanilla set order end/nether, Pumpkin nether/end); the rest of the payload is identical",
    ("E2EX-07", "datapack_list"): "D15: command suggestions (CMD-09 / GAME-02): Pumpkin's own `pumpkin-unit-test` pack is enabled by default",
    ("E2E-02", "chat_console_lines"): "D184: console wording of chat lines (l2_e2e): Pumpkin logs chat as `<chat> Ann: text`, vanilla as `[Not Secure] <Ann> text`",
    ("E2E-02", "whisper_feedback"): "D38: console feedback of msg/say (l2_e2e): Pumpkin does not echo `/msg` and `/say` feedback to the console; players receive the messages",
    ("E2E-02", "say_feedback"): "D38: console feedback of msg/say (l2_e2e): Pumpkin does not echo `/msg` and `/say` feedback to the console; players receive the messages",
    ("E2EX-01", "death_packet_names"): "D39: experience sync on death (l2_e2e): Pumpkin resets experience on death and sends set_experience then; vanilla sends it with the respawn (same final state)",
    ("E2EX-01", "respawn_packets"): "D39: experience sync on death (l2_e2e): Pumpkin resets experience on death and sends set_experience then; vanilla sends it with the respawn (same final state)",
    ("E2EX-05", "tp_to_player_feedback"): "D40: vanilla movement log noise (l2_e2e): vanilla appends its own movement-validation log line `Player X standing on air - force-sending blocks below`; the command feedback is identical",
}

NO_ANSWER = re.compile(r"Unknown or incomplete|Incorrect argument|Unknown (command|rule|item|block|entity)|Expected|Invalid|Unrecognised|Unrecognized", re.I)
UUID = re.compile(r"[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}")


# ------------------------------------------------------------------------------------------------ helpers
def _sort_names(m):
    tail = ": " + ", ".join(sorted(m.group(5)[2:].split(", "))) if m.group(5) else ""
    return f"{m.group(1)} {m.group(2)} players{m.group(3)} team {m.group(4)}{tail}"


def norm(text):
    text = UUID.sub("<uuid>", text)
    text = text.replace("-0.0f", "0.0f")  # a respawn yaw of -0.0 vs 0.0 is not observable by a client
    text = re.sub(r"(Added|Removed) (\d+) players?( to| from) team (\w+)(: .*)?", _sort_names, text)
    return text.strip()


def q(c, cmd, settle=0.45):
    """Console reply text of one command (joined lines, normalised)."""
    c.alive()
    return norm(" | ".join(so.console(c.s, cmd, settle)))


def qs(c, cmd, settle=0.6):
    """Console reply lines of a command that prints one line per entity: sorted (entity order is not a parity target)."""
    c.alive()
    return sorted(norm(x) for x in so.console(c.s, cmd, settle))


def data_entity(c, who, path):
    return q(c, f"data get entity {who} {path}")


def grab(c, wait=0.6):
    """Clean console lines that arrived since the last drain (join/leave/chat lines)."""
    out, end = [], time.time() + wait
    while time.time() < end:
        try:
            line = c.s.q.get(timeout=0.15)
        except Exception:  # noqa: BLE001
            continue
        t = so.clean(line).removeprefix("System chat: ").rstrip()
        if t and not so.IGNORE.search(t):
            out.append(norm(t))
    return out


def count(c, sel):
    c.cmd("scoreboard objectives add l2n dummy")
    c.cmd(f"execute store result score #n l2n if entity {sel}")
    time.sleep(0.2)
    return q(c, "scoreboard players get #n l2n")


def dedupe(seq):
    """Consecutive duplicates removed: vanilla re-sends the clicked and the adjacent block after every use_item_on (ack
    updates), Pumpkin only sends changes; the state ids the client ends up with are what is compared."""
    out = []
    for x in seq:
        if not out or out[-1] != x:
            out.append(x)
    return out


def clear_items(c):
    """Remove stray item/xp entities (the vanilla terrain around the platform drops items when the fill clears it)."""
    c.cmd("kill @e[type=item]")
    c.cmd("kill @e[type=experience_orb]")
    time.sleep(0.4)


def packets(b, names, start=0):
    return [e for e in b.log[start:] if e[1] in names]


def names_seen(b, start=0, only=None):
    s = {e[1] for e in b.log[start:]} - NOISE
    return sorted(s if only is None else s & set(only))


def join_order(b):
    seen = []
    for e in b.log:
        if e[1] == "level_chunk_with_light":
            break
        if e[1] not in NOISE and e[1] not in seen:
            seen.append(e[1])
    return seen


def first_payload(b, name, skip=0):
    for e in b.log:
        if e[1] == name:
            raw = e[3]
            return raw[skip:] if isinstance(raw, str) else f"<{raw} bytes>"
    return None


def block_changes(b, pos, start=0):
    """State ids the bot received for a block position, in order (block_update and section_blocks_update)."""
    out = []
    for e in b.log[start:]:
        d = e[2] or {}
        if e[1] == "block_update" and tuple(d.get("pos", ())) == tuple(pos):
            out.append(d["state"])
        elif e[1] == "section_blocks_update":
            out += [st for p, st in d.get("blocks", []) if tuple(p) == tuple(pos)]
    return out


def block_events(b, pos, start=0):
    return [(e[2]["type"], e[2]["data"], e[2]["block"]) for e in b.log[start:] if e[1] == "block_event" and tuple(e[2]["pos"]) == tuple(pos)]


def state_is(c, x, y, z, state):
    return c.test(f"if block {x} {y} {z} {state}")


def connect_raw(c, name):
    """Join WITHOUT the teleport Ctx.bot does (the saved position must be the one compared)."""
    b = es.Bot(name).connect("127.0.0.1", c.s.port, timeout=90)
    c.bots.append(b)
    return b


def chat(b, msg):
    b.send("chat", W().string(msg).i64(int(time.time() * 1000)).i64(0).bool(False).varint(0).raw(b"\x00\x00\x00\x00").bytes())


def sprint_wait(c, ticks):
    c.cmd(f"tick sprint {ticks}")
    time.sleep(0.5)
    t0 = time.time()
    while time.time() - t0 < 150:
        c.s.drain()
        c.cmd("tick query")
        time.sleep(1.0)
        txt = "".join(list(c.s.q.queue))
        if "sprinting" not in txt.lower() and "running" in txt.lower():
            break
    time.sleep(0.8)


def player_state(c, who, keys=("Pos", "Health", "foodLevel", "XpLevel", "Inventory", "playerGameType", "Dimension")):
    return {k: data_entity(c, who, k) for k in keys}


class _FlyPerf:
    """perf shim: the same Server with allow-flight (vanilla kicks a bot that stands without sending ground packets) and
    the same max-players on both servers."""

    def __init__(self, perf):
        self._perf = perf

    def Server(self, *a, **k):  # noqa: N802
        k["props"] = dict(k.get("props") or {}, **{"allow-flight": "true", "max-players": "200"})
        return self._perf.Server(*a, **k)

    def __getattr__(self, name):
        return getattr(self._perf, name)


class L2Ctx(es.Ctx):
    def __init__(self, perf, lab, kind):
        super().__init__(_FlyPerf(perf), lab, kind)
        self.cmd("gamerule respawn_radius 0")
        self.cmd("setworldspawn 0 100 0")
        time.sleep(0.5)


# ------------------------------------------------------------------------------------------------ scenarios
def e2e_01(c):
    """Join, move, relog: exact player state, join packet order and login payload, join/leave log lines."""
    out = {}
    c.s.drain()
    b = connect_raw(c, "Alice")
    time.sleep(3)
    out["join_lines"] = [l for l in grab(c, 0.8) if "joined the game" in l]
    out["join_packet_order"] = join_order(b)
    out["login_payload_after_entity_id"] = first_payload(b, "login", 8)
    out["chunks_vd6_after_3s"] = es.sent(b, "level_chunk_with_light")
    out["fresh_state"] = player_state(c, "Alice")
    c.cmd("tp Alice 10.5 100 10.5")
    time.sleep(1)
    b.move(x=11.5, y=100, z=10.5)
    time.sleep(0.6)
    out["after_move_pos"] = data_entity(c, "Alice", "Pos")
    out["after_move_on_ground"] = data_entity(c, "Alice", "OnGround")
    c.cmd("save-all flush")
    time.sleep(1.5)
    c.s.drain()
    c.drop_bot(b)
    out["leave_lines"] = [l for l in grab(c, 1.0) if "left the game" in l]
    out["gone"] = c.test("unless entity @a[name=Alice]")
    b = connect_raw(c, "Alice")
    time.sleep(2)
    out["relog_state"] = player_state(c, "Alice")
    out["relog_chunks_ok"] = es.sent(b, "level_chunk_with_light") >= 9
    c.drop_bot(b)
    return out


def e2e_02(c):
    """Two players: placed block seen by the other player with the same state id, exact PvP damage, chat and whisper text."""
    out = {}
    a = c.bot("Ann", 0.5, 0.5)
    b = c.bot("Ben", 2.5, 0.5)
    time.sleep(3)
    out["ann_add_entity_for_ben"] = es.sent(a, "add_entity") > 0
    out["ben_add_entity_for_ann"] = es.sent(b, "add_entity") > 0
    es.give(c, "Ann", "oak_planks", 8)
    a.hotbar(0)
    n0 = len(b.log)
    a.use_item_on(0, Y - 1, 3, face=1)
    time.sleep(1.2)
    out["ann_block_full_state"] = state_is(c, 0, Y, 3, "oak_planks")
    out["ben_saw_block_state_ids"] = block_changes(b, (0, Y, 3), n0)
    out["ann_inventory_after_place"] = data_entity(c, "Ann", "Inventory")
    c.s.drain()
    chat(a, "hello_l2_chat")
    time.sleep(1.0)
    out["chat_console_lines"] = [l for l in grab(c, 0.6) if "hello_l2_chat" in l]
    out["whisper_feedback"] = q(c, "msg Ben hello_l2_whisper")
    out["say_feedback"] = q(c, "say l2_say")
    time.sleep(2.5)
    ben_eid = next((e for e, p in a.entities.items() if abs(p[0] - 2.5) < 1.5 and abs(p[2] - 0.5) < 1.5), None)
    n1 = len(b.log)
    if ben_eid is not None:
        a.look_at_entity(ben_eid)
        a.attack(ben_eid)
    time.sleep(1.0)
    out["ben_found"] = ben_eid is not None
    out["ben_health_after_fist"] = data_entity(c, "Ben", "Health")
    out["ben_hurt_packets"] = names_seen(b, n1, ("hurt_animation", "damage_event", "set_health", "entity_event"))
    out["ben_set_health"] = [(round(e[2]["health"], 3), e[2]["food"]) for e in packets(b, ("set_health",), n1)]
    c.drop_bot(a)
    c.drop_bot(b)
    return out


def e2e_03(c):
    """Dimension trip with exact Dimension values and respawn payload, then 1200 ticks of hopper line and furnace."""
    out = {}
    b = c.bot("Dora", 0.5, 0.5)
    time.sleep(1)
    n0 = len(b.log)
    c.cmd("execute in minecraft:the_nether run tp Dora 0.5 100 0.5")
    time.sleep(3.5)
    out["nether_dimension"] = data_entity(c, "Dora", "Dimension")
    out["nether_respawn_payload"] = first_payload(b, "respawn")
    out["nether_packets"] = names_seen(b, n0, ("respawn", "player_position", "game_event", "initialize_border", "set_default_spawn_position"))
    c.cmd("execute in minecraft:the_end run tp Dora 0.5 70 0.5")
    time.sleep(4)
    out["end_dimension"] = data_entity(c, "Dora", "Dimension")
    c.cmd("execute in minecraft:overworld run tp Dora 0.5 100 0.5")
    time.sleep(3.5)
    out["overworld_dimension"] = data_entity(c, "Dora", "Dimension")
    out["overworld_pos"] = data_entity(c, "Dora", "Pos")
    out["inventory_after_trip"] = data_entity(c, "Dora", "Inventory")
    c.cmd(f"setblock 6 {Y} 6 chest")
    c.cmd(f"setblock 6 {Y + 1} 6 hopper[facing=down]")
    c.cmd(f"item replace block 6 {Y + 1} 6 container.0 with iron_ingot 7")
    c.cmd(f"setblock 9 {Y} 6 furnace")
    c.cmd(f"item replace block 9 {Y} 6 container.0 with raw_iron 4")
    c.cmd(f"item replace block 9 {Y} 6 container.1 with coal 4")
    sprint_wait(c, 1200)
    out["chest_items"] = q(c, f"data get block 6 {Y} 6 Items")
    out["hopper_items"] = q(c, f"data get block 6 {Y + 1} 6 Items")
    out["furnace_items"] = q(c, f"data get block 9 {Y} 6 Items")
    out["furnace_lit_or_not"] = [state_is(c, 9, Y, 6, "furnace[facing=north,lit=true]"), state_is(c, 9, Y, 6, "furnace[facing=north,lit=false]")]
    out["player_online_after_run"] = c.test("if entity @a[name=Dora]")
    c.cmd("save-all flush")
    time.sleep(3)
    out["health_after_save"] = data_entity(c, "Dora", "Health")
    c.drop_bot(b)
    return out


def e2ex_01(c):
    """Survival start with exact inventory layouts, bed spawn data, death drop entities and xp orb split."""
    out = {}
    c.cmd("gamemode survival Eve")
    b = c.bot("Eve", 0.5, 0.5)
    c.cmd("gamemode survival Eve")
    es.clear_inv(c, "Eve")
    out["start"] = player_state(c, "Eve", ("Health", "foodLevel", "foodSaturationLevel", "XpLevel", "Inventory", "playerGameType"))
    c.cmd("time set 6000")
    c.cmd(f"setblock 1 {Y - 1} 0 grass_block")
    c.cmd(f"setblock 1 {Y} 0 dandelion")
    clear_items(c)
    b.look_at(1.5, Y + 0.3, 0.5)
    b.dig(1, Y, 0, face=1, status=0)
    time.sleep(2.0)
    out["flower_gone"] = c.test(f"unless block 1 {Y} 0 dandelion")
    # the drop's random velocity can carry it out of the pickup box on either server: walk the player onto it first
    c.cmd("tp Eve @e[type=item,limit=1,sort=nearest]")
    time.sleep(1.0)
    out["inventory_after_pickup"] = data_entity(c, "Eve", "Inventory")
    es.clear_inv(c, "Eve")
    es.give(c, "Eve", "oak_planks", 4)
    c.cmd(f"setblock 0 {Y} 2 crafting_table")
    time.sleep(0.5)
    b.look_at(0.5, Y + 0.5, 2.5)
    b.use_item_on(0, Y, 2, face=1)
    time.sleep(1.0)
    cid = b.open_container_id()
    out["crafting_menu_opened"] = bool(cid)
    if cid:
        for slot, button in ((37, 0), (2, 1), (5, 1), (10, 0), (0, 0), (11, 0)):
            b.container_click(slot, button, 0)
            time.sleep(0.35)
        b.close_container()
        time.sleep(0.6)
    out["inventory_after_craft"] = data_entity(c, "Eve", "Inventory")
    es.clear_inv(c, "Eve")
    es.give(c, "Eve", "white_bed", 1)
    c.cmd("time set 13000")
    c.cmd("gamerule advance_time true")
    c.cmd(f"tp Eve 10.5 {Y} 10.5")
    time.sleep(1)
    b.hotbar(0)
    b.look(0, 60)
    b.use_item_on(10, Y - 1, 12, face=1)
    time.sleep(1.0)
    out["bed_foot_state"] = state_is(c, 10, Y, 12, "white_bed[facing=south,occupied=false,part=foot]")
    out["bed_head_state"] = state_is(c, 10, Y, 13, "white_bed[facing=south,occupied=false,part=head]")
    out["inventory_after_bed"] = data_entity(c, "Eve", "Inventory")
    b.use_item_on(10, Y, 12, face=1)
    time.sleep(2.0)
    out["sleeping_pos"] = data_entity(c, "Eve", "sleeping_pos")
    time.sleep(6)
    day = q(c, "time query day")
    m = re.search(r"at (\d+) tick", day)
    out["day_after_sleep"] = "morning" if m and int(m.group(1)) < 400 else day   # a few ticks of jitter in the wait
    out["spawn_data"] = [data_entity(c, "Eve", k) for k in ("SpawnX", "SpawnY", "SpawnZ", "respawn")]
    c.cmd("gamerule advance_time false")
    c.cmd("time set 6000")
    es.clear_inv(c, "Eve")
    es.give(c, "Eve", "cobblestone", 5)
    c.cmd("xp set Eve 5 levels")
    c.cmd("gamerule keep_inventory false")
    clear_items(c)
    n0 = len(b.log)
    out["kill_feedback"] = q(c, "kill Eve")
    time.sleep(0.8)
    out["death_item_drops"] = qs(c, 'execute as @e[type=item,nbt={Item:{id:"minecraft:oak_planks"}}] run data get entity @s Item')  # only the planks: kelp of the ocean world breaks and drops at random
    out["death_xp_orbs"] = qs(c, "execute as @e[type=experience_orb] run data get entity @s Value")
    out["death_packet_names"] = names_seen(b, n0, ("player_combat_kill", "set_health", "entity_event", "game_event", "set_experience"))
    out["death_message_nbt"] = [e[2]["message"] for e in packets(b, ("player_combat_kill",), n0)]
    c.cmd("kill @e[type=item]")
    c.cmd("kill @e[type=experience_orb]")
    time.sleep(0.3)
    n1 = len(b.log)
    b.respawn()
    time.sleep(2.2)
    out["respawn_packets"] = names_seen(b, n1, ("respawn", "player_position", "set_health", "set_experience", "set_default_spawn_position"))
    out["after_respawn"] = player_state(c, "Eve", ("Pos", "Health", "foodLevel", "XpLevel", "Score", "Inventory", "playerGameType"))
    c.drop_bot(b)
    return out


def e2ex_02(c):
    """Building and redstone: full block states after bot actions, block updates/events the bot saw, hopper chest contents."""
    out = {}
    b = c.bot("Finn", 0.5, 0.5)
    c.cmd("gamemode survival Finn")
    es.clear_inv(c, "Finn")
    c.cmd(f"fill -10 {Y} -10 20 {Y + 6} 20 air")
    for item, n in (("oak_planks", 20), ("redstone_lamp", 1), ("lever", 1), ("hopper", 1)):
        es.give(c, "Finn", item, n)
    b.hotbar(0)
    for x in range(0, 4):
        b.look_at(x + 0.5, Y - 0.5, 5.5)
        b.use_item_on(x, Y - 1, 5, face=1)
        time.sleep(0.25)
    time.sleep(0.5)
    out["planks_row"] = [state_is(c, x, Y, 5, "oak_planks") for x in range(4)]
    out["inventory_after_planks"] = data_entity(c, "Finn", "Inventory")
    c.cmd(f"tp Finn 6.5 {Y} 3.5")
    time.sleep(0.8)
    n0 = len(b.log)
    b.hotbar(1)
    b.use_item_on(5, Y - 1, 5, face=1)
    time.sleep(0.5)
    out["lamp_state_off"] = state_is(c, 5, Y, 5, "redstone_lamp[lit=false]")
    b.hotbar(2)
    b.use_item_on(5, Y, 5, face=5)
    time.sleep(0.5)
    out["lever_state_off"] = state_is(c, 6, Y, 5, "lever[face=wall,facing=east,powered=false]")
    b.use_item_on(6, Y, 5, face=1)
    time.sleep(1.0)
    out["lever_state_on"] = state_is(c, 6, Y, 5, "lever[face=wall,facing=east,powered=true]")
    out["lamp_state_on"] = state_is(c, 5, Y, 5, "redstone_lamp[lit=true]")
    out["lamp_state_ids_seen"] = dedupe(block_changes(b, (5, Y, 5), n0))
    out["lever_state_ids_seen"] = dedupe(block_changes(b, (6, Y, 5), n0))
    c.cmd(f"setblock 8 {Y} 5 piston[facing=east]")
    n1 = len(b.log)
    c.cmd(f"setblock 8 {Y} 4 redstone_block")
    time.sleep(1.2)
    out["piston_base"] = state_is(c, 8, Y, 5, "piston[extended=true,facing=east]")
    out["piston_head"] = state_is(c, 9, Y, 5, "piston_head[facing=east,short=false,type=normal]")
    out["piston_block_event"] = block_events(b, (8, Y, 5), n1)
    out["piston_head_state_ids_seen"] = dedupe(block_changes(b, (9, Y, 5), n1))
    c.cmd(f"setblock 12 {Y} 5 chest")
    c.cmd(f"tp Finn 11.5 {Y} 3.5")
    time.sleep(0.8)
    b.hotbar(3)
    b.look_at(12.5, Y + 1, 5.5)
    b.sneak(True)
    b.use_item_on(12, Y, 5, face=1)
    time.sleep(0.6)
    b.sneak(False)
    out["hopper_state"] = state_is(c, 12, Y + 1, 5, "hopper[enabled=true,facing=down]")
    c.cmd(f"summon item 12.5 {Y + 3} 5.5 {{Item:{{id:\"minecraft:diamond\",count:3}}}}")
    time.sleep(5)
    out["chest_items"] = q(c, f"data get block 12 {Y} 5 Items")
    es.clear_inv(c, "Finn")
    clear_items(c)
    b.look_at(0.5, Y + 0.2, 5.5)
    b.dig(0, Y, 5, face=1, status=0)
    time.sleep(1.8)
    b.dig(0, Y, 5, face=1, status=2)
    time.sleep(1.0)
    out["planks_broken"] = c.test(f"unless block 0 {Y} 5 oak_planks")
    out["item_drops_after_break"] = qs(c, "execute as @e[type=item] run data get entity @s Item")
    c.drop_bot(b)
    return out


def e2ex_03(c):
    """Combat: exact sword damage sequence on a NoAI zombie, armour reduction, creeper explosion damage, wolf owner, breeding."""
    out = {}
    # night (no sunlight burning on the zombie) and no natural regeneration (health is compared 2 s after the damage)
    c.cmd("time set 18000")
    c.cmd("gamerule natural_health_regeneration false")
    b = c.bot("Gus", 0.5, 0.5)
    c.cmd("gamemode survival Gus")
    es.clear_inv(c, "Gus")
    c.cmd("kill @e[type=!player]")
    es.give(c, "Gus", "diamond_sword", 1)
    b.hotbar(0)
    time.sleep(1.0)
    ids0 = set(b.entities)
    c.cmd(f"summon zombie 0.5 {Y} 2.2 {{NoAI:1b,PersistenceRequired:1b,Silent:1b}}")
    time.sleep(1.5)
    eid = next((e for e in b.entities if e not in ids0), None)
    out["zombie_visible"] = eid is not None
    seq = []
    for i in range(3):
        if eid is None:
            break
        time.sleep(1.4)                       # full attack cooldown for the diamond sword
        n0 = len(b.log)
        b.look_at_entity(eid)
        b.attack(eid)
        time.sleep(0.7)
        seq.append(data_entity(c, "@e[type=zombie,limit=1]", "Health"))
        if i == 0:
            out["first_hit_packets"] = names_seen(b, n0, ("damage_event", "hurt_animation", "entity_event", "set_entity_data"))
    out["zombie_health_sequence"] = seq
    out["zombies_left_after_3_hits"] = count(c, "@e[type=zombie]")
    c.cmd("kill @e[type=!player]")
    c.cmd("effect clear Gus")
    c.cmd("effect give Gus instant_health 1 10")
    time.sleep(0.6)
    c.cmd(f"summon creeper 3.5 {Y} 0.5 {{NoAI:1b,Fuse:1,ignited:1b,Silent:1b}}")
    time.sleep(2.0)
    out["health_after_creeper"] = data_entity(c, "Gus", "Health")
    out["creeper_gone"] = count(c, "@e[type=creeper]")
    c.cmd("effect give Gus instant_health 1 10")
    time.sleep(0.6)
    for slot, item in (("head", "iron_helmet"), ("chest", "iron_chestplate"), ("legs", "iron_leggings"), ("feet", "iron_boots")):
        c.cmd(f"item replace entity Gus armor.{slot} with {item}")
    time.sleep(0.5)
    out["damage_armoured_feedback"] = q(c, "damage Gus 10 minecraft:mob_attack")
    out["health_after_armoured_damage"] = data_entity(c, "Gus", "Health")
    out["helmet_damage"] = q(c, "data get entity Gus equipment.head")
    c.cmd("clear Gus")
    c.cmd("effect give Gus instant_health 1 10")
    c.cmd("kill @e[type=!player]")
    es.give(c, "Gus", "bone", 16)
    b.hotbar(0)
    ids0 = set(b.entities)
    c.cmd(f"summon wolf 1.5 {Y} 2.2 {{NoAI:1b,PersistenceRequired:1b,Silent:1b}}")
    wid = None
    for _ in range(20):  # the spawn can take a while to reach the bot on a busy vanilla server
        time.sleep(0.5)
        wid = next((e for e in b.entities if e not in ids0), None)
        if wid is not None:
            break
    tamed = False
    if wid is not None:
        for _ in range(24):
            b.look_at_entity(wid)
            b.interact(wid)
            time.sleep(0.4)
            if c.test("if data entity @e[type=wolf,limit=1] Owner"):
                tamed = True
                break
    out["wolf_tamed"] = tamed
    if tamed:
        out["wolf_owner"] = data_entity(c, "@e[type=wolf,limit=1]", "Owner")
        out["wolf_health"] = data_entity(c, "@e[type=wolf,limit=1]", "Health")
    c.cmd("kill @e[type=!player]")
    c.cmd(f"summon cow 5.5 {Y} 5.5 {{NoAI:1b,PersistenceRequired:1b,Silent:1b,InLove:600}}")
    c.cmd(f"summon cow 6.5 {Y} 5.5 {{NoAI:1b,PersistenceRequired:1b,Silent:1b,InLove:600}}")
    time.sleep(0.5)
    c.cmd("data merge entity @e[type=cow,limit=1,sort=nearest] {NoAI:0b}")
    c.cmd("data merge entity @e[type=cow,limit=1,sort=furthest] {NoAI:0b}")
    time.sleep(9)
    out["cow_count_after_breed"] = count(c, "@e[type=cow]")
    out["baby_cow_present"] = c.test("if entity @e[type=cow,nbt={Age:-24000}]") or c.test("if entity @e[type=cow,nbt={Age:-23999}]")
    ages = []
    for line in qs(c, "execute as @e[type=cow,nbt=!{Age:-24000}] run data get entity @s Age"):
        m = re.search(r"data: (-?\d+)$", line)
        ages.append(int(m.group(1)) if m else line)
    # the breeding cooldown is 6000 ticks, counted down while the harness waits (a few ticks of jitter): bucketed
    out["parent_age_buckets"] = sorted("cooldown" if isinstance(a, int) and 5000 <= a <= 6000 else "baby" if isinstance(a, int) and a < 0 else a for a in ages)
    c.cmd("kill @e[type=!player]")
    c.cmd("gamerule natural_health_regeneration true")
    c.cmd("time set 6000")
    c.drop_bot(b)
    return out


def e2ex_04(c):
    """Nether portal build/use and an end trip: exact portal states, arrival, return, dragon fight start, end portal."""
    out = {}
    b = c.bot("Hana", 0.5, 0.5)
    c.cmd("gamemode survival Hana")
    es.clear_inv(c, "Hana")
    c.cmd("kill @e[type=!player]")
    c.cmd(f"fill 40 {Y} 10 43 {Y + 4} 10 obsidian")
    c.cmd(f"fill 41 {Y + 1} 10 42 {Y + 3} 10 air")
    es.give(c, "Hana", "flint_and_steel", 1)
    es.give(c, "Hana", "stick", 3)
    c.cmd(f"tp Hana 41.5 {Y} 7.5")
    time.sleep(1.5)
    b.hotbar(0)
    b.look_at(41.5, Y + 1, 10.5)
    b.use_item_on(41, Y, 10, face=1)
    time.sleep(1.0)
    out["portal_blocks"] = [state_is(c, x, y, 10, "nether_portal[axis=x]") for x in (41, 42) for y in (Y + 1, Y + 2, Y + 3)]
    out["inventory_after_ignite"] = data_entity(c, "Hana", "Inventory")
    n0 = len(b.log)
    c.cmd(f"tp Hana 41.5 {Y + 1} 10.5")
    time.sleep(11)
    out["nether_dimension"] = data_entity(c, "Hana", "Dimension")
    out["respawn_payload"] = first_payload(b, "respawn")
    out["arrival_pos"] = data_entity(c, "Hana", "Pos")
    out["inventory_in_nether"] = data_entity(c, "Hana", "Inventory")
    out["nether_packets"] = names_seen(b, n0, ("respawn", "player_position", "game_event"))
    c.cmd("execute in minecraft:overworld run tp Hana 0.5 100 0.5")
    time.sleep(3.5)
    out["return_dimension"] = data_entity(c, "Hana", "Dimension")
    # end portal: 12 frames, 11 eyes placed by command, the last one inserted by the bot with a real ender eye
    cx, cz, ey = 60, 60, Y
    c.cmd(f"forceload add {cx - 6} {cz - 6} {cx + 6} {cz + 6}")
    time.sleep(1.5)
    c.cmd(f"fill {cx - 6} {ey} {cz - 6} {cx + 6} {ey + 4} {cz + 6} air")
    c.cmd(f"fill {cx - 6} {ey - 1} {cz - 6} {cx + 6} {ey - 1} {cz + 6} stone")
    frames = []
    for d in (-1, 0, 1):
        frames += [(cx + d, cz - 2, "south"), (cx + d, cz + 2, "north"), (cx - 2, cz + d, "east"), (cx + 2, cz + d, "west")]
    lx, lz, lf = frames[-1]
    for x, z, f in frames[:-1]:
        c.cmd(f"setblock {x} {ey} {z} end_portal_frame[facing={f},eye=true]")
    c.cmd(f"setblock {lx} {ey} {lz} end_portal_frame[facing={lf},eye=false]")
    time.sleep(0.6)
    out["portal_before_last_eye"] = c.test(f"if block {cx} {ey} {cz} end_portal")
    es.clear_inv(c, "Hana")
    es.give(c, "Hana", "ender_eye", 1)
    c.cmd(f"tp Hana {cx + 0.5} {ey} {cz + 4.5}")
    time.sleep(1.0)
    b.hotbar(0)
    b.look_at(lx + 0.5, ey + 0.8, lz + 0.5)
    b.use_item_on(lx, ey, lz, face=1)
    time.sleep(1.5)
    out["portal_after_last_eye"] = c.test(f"if block {cx} {ey} {cz} end_portal")
    out["portal_interior_9"] = [c.test(f"if block {cx + dx} {ey} {cz + dz} end_portal") for dx in (-1, 0, 1) for dz in (-1, 0, 1)]
    out["last_frame_state"] = state_is(c, lx, ey, lz, f"end_portal_frame[eye=true,facing={lf}]")
    out["eye_inventory"] = data_entity(c, "Hana", "Inventory")
    c.cmd("gamemode creative Hana")
    c.cmd("execute in minecraft:the_end run tp Hana 0.5 70 0.5")
    time.sleep(8)
    out["end_dimension"] = data_entity(c, "Hana", "Dimension")
    out["dragon_count"] = count(c, "@e[type=ender_dragon]")
    out["crystal_count"] = count(c, "@e[type=end_crystal]")
    out["dragon_health"] = data_entity(c, "@e[type=ender_dragon,limit=1]", "Health")
    c.cmd("execute in minecraft:overworld run tp Hana 0.5 100 0.5")
    time.sleep(3)
    c.drop_bot(b)
    return out


def e2ex_05(c):
    """Multiplayer: exact inventories after hand-over and relog, team/score feedback, join/leave lines."""
    out = {}
    c.s.drain()
    a = c.bot("Iris", 0.5, 0.5)
    b = c.bot("Jack", 3.5, 0.5)
    out["join_lines"] = sorted(l for l in grab(c, 1.0) if "joined the game" in l)
    for n in ("Iris", "Jack"):
        c.cmd(f"gamemode survival {n}")
        es.clear_inv(c, n)
    clear_items(c)
    es.give(c, "Iris", "gold_ingot", 3)
    a.hotbar(0)
    a.look(-90, 0)
    a.drop(stack=True)
    time.sleep(0.5)
    out["iris_after_drop"] = data_entity(c, "Iris", "Inventory")
    # near the players only: the natural terrain drops items of its own (kelp)
    out["dropped_item_entity"] = qs(c, f"execute as @e[type=item,x=0,y={Y},z=0,distance=..16] run data get entity @s Item")
    c.cmd("tp Jack 2.5 100 0.5")
    time.sleep(3.5)
    out["jack_after_pickup"] = data_entity(c, "Jack", "Inventory")
    out["items_left_in_world"] = count(c, "@e[type=item,x=0,y=%d,z=0,distance=..16]" % Y)
    out["team_add"] = q(c, "team add reds")
    out["team_join"] = [q(c, "team join reds Iris"), q(c, "team join reds Jack")]
    out["team_list"] = q(c, "team list reds")
    out["sb_add"] = q(c, "scoreboard objectives add e2e dummy")
    out["sb_set"] = q(c, "scoreboard players set Iris e2e 7")
    out["sb_add_to"] = q(c, "scoreboard players add Iris e2e 5")
    out["sb_get"] = q(c, "scoreboard players get Iris e2e")
    c.cmd("gamemode spectator Jack")
    time.sleep(0.7)
    out["spectator_gamemode"] = data_entity(c, "Jack", "playerGameType")
    out["tp_to_player_feedback"] = q(c, "tp Jack Iris")
    out["jack_pos_after_tp"] = data_entity(c, "Jack", "Pos")
    out["iris_pos"] = data_entity(c, "Iris", "Pos")
    c.cmd("gamemode survival Jack")
    time.sleep(0.4)
    es.give(c, "Jack", "emerald", 9)
    c.cmd("save-all flush")
    time.sleep(2)
    before = data_entity(c, "Jack", "Inventory")
    c.s.drain()
    c.drop_bot(b)
    out["leave_lines"] = [l for l in grab(c, 1.2) if "left the game" in l]
    b = connect_raw(c, "Jack")
    time.sleep(1.5)
    out["relog_inventory"] = data_entity(c, "Jack", "Inventory")
    out["relog_inventory_equal_before"] = out["relog_inventory"] == before
    out["relog_gamemode"] = data_entity(c, "Jack", "playerGameType")
    out["relog_pos"] = data_entity(c, "Jack", "Pos")
    c.drop_bot(a)
    c.drop_bot(b)
    return out


def e2ex_07(c):
    """Datapack and command-heavy session: function chains, recipe/loot/advancement feedback, command block, storage."""
    out = {}
    b = c.bot("Kai", 0.5, 0.5)
    pack = c.s.dir / "world" / "datapacks" / "l2e2e"
    base = pack / "data" / "l2"
    for d in ("function", "recipe", "loot_table", "advancement"):
        (base / d).mkdir(parents=True, exist_ok=True)
    (pack / "pack.mcmeta").write_text(json.dumps({"pack": {"description": "l2", "min_format": 121, "max_format": 121}}))
    (base / "function" / "run.mcfunction").write_text(
        "scoreboard objectives add calc dummy\n"
        "scoreboard players set #a calc 6\n"
        "scoreboard players set #b calc 7\n"
        "scoreboard players operation #a calc *= #b calc\n"
        "scoreboard players operation #b calc %= #a calc\n"
        "execute if score #a calc matches 42 run setblock 30 100 30 gold_block\n"
        "execute as @e[type=armor_stand,tag=l2] at @s run setblock ~ ~1 ~ emerald_block\n"
        "data modify storage l2:s v set value {n:5,l:[1,2,3],s:\"x\"}\n"
        "data modify storage l2:s v.l append value 4\n"
        "execute store result score #c calc run data get storage l2:s v.n\n"
        "execute store result score #len calc run data get storage l2:s v.l\n"
        "function l2:loop\n")
    (base / "function" / "loop.mcfunction").write_text(
        "scoreboard players add #n calc 1\nexecute if score #n calc matches ..9 run function l2:loop\n")
    (base / "function" / "adv.mcfunction").write_text("scoreboard players add #adv calc 1\n")
    (base / "recipe" / "dirt_to_diamond.json").write_text(json.dumps(
        {"type": "minecraft:crafting_shapeless", "ingredients": ["minecraft:dirt"], "result": {"id": "minecraft:diamond", "count": 2}}))
    (base / "loot_table" / "fixed.json").write_text(json.dumps(
        {"pools": [{"rolls": 1, "entries": [{"type": "minecraft:item", "name": "minecraft:diamond",
                                              "modifier": [{"type": "minecraft:set_count", "count": 3}]}]}]}))
    (base / "loot_table" / "table_fn.json").write_text(json.dumps(
        {"pools": [{"rolls": 1, "entries": [{"type": "minecraft:item", "name": "minecraft:emerald"}]}],
         "modifier": [{"type": "minecraft:set_count", "count": 4}]}))
    (base / "advancement" / "tick.json").write_text(json.dumps(
        {"criteria": {"t": {"trigger": "minecraft:tick"}}, "rewards": {"function": "l2:adv"}}))
    c.cmd("reload")
    time.sleep(4)
    c.cmd("datapack enable \"file/l2e2e\"")
    time.sleep(3.5)
    out["datapack_list"] = q(c, "datapack list enabled")
    c.cmd("forceload add 30 30")
    time.sleep(1.5)
    c.cmd(f"fill 29 {Y - 1} 29 31 {Y - 1} 31 stone")
    c.cmd(f"summon armor_stand 33.5 {Y} 30.5 {{Tags:[\"l2\"],NoGravity:1b}}")
    time.sleep(0.5)
    c.cmd("function l2:run")
    time.sleep(1.5)
    for name in ("#a", "#b", "#c", "#len", "#n"):
        out[f"score{name}"] = q(c, f"scoreboard players get {name} calc")
    out["gold_block"] = c.test("if block 30 100 30 gold_block")
    out["emerald_block"] = c.test(f"if block 33 {Y + 1} 30 emerald_block")
    out["storage_v"] = q(c, "data get storage l2:s v")
    out["storage_list_index"] = q(c, "data get storage l2:s v.l[3]")
    clear_items(c)
    out["loot_spawn_feedback"] = q(c, f"loot spawn 20 {Y} 20 loot l2:fixed")
    time.sleep(0.5)
    out["loot_item"] = qs(c, "execute as @e[type=item,x=20,y=0,z=20,distance=..200] run data get entity @s Item")
    clear_items(c)
    out["loot_table_function_feedback"] = q(c, f"loot spawn 20 {Y} 20 loot l2:table_fn")
    out["recipe_give_feedback"] = q(c, "recipe give Kai l2:dirt_to_diamond")
    out["recipe_take_feedback"] = q(c, "recipe take Kai l2:dirt_to_diamond")
    out["advancement_done_selector"] = c.test("if entity Kai[advancements={l2:tick=true}]")
    time.sleep(0.6)
    c.s.drain()   # the parse error of the selector above reaches vanilla's console late and must not leak into the next reply
    out["advancement_reward_score"] = q(c, "scoreboard players get #adv calc")
    out["advancement_revoke"] = q(c, "advancement revoke Kai only l2:tick")
    out["advancement_grant"] = q(c, "advancement grant Kai only l2:tick")
    out["advancement_grant_again"] = q(c, "advancement grant Kai only l2:tick")
    out["advancement_revoke_through"] = q(c, "advancement revoke Kai through l2:tick")
    out["function_unknown"] = q(c, "function l2:nope")
    c.cmd("scoreboard players set #cb calc 0")
    c.cmd(f"setblock 36 {Y} 30 command_block[facing=up]{{Command:\"scoreboard players add #cb calc 1\",auto:0b}}")
    c.cmd(f"setblock 36 {Y} 31 redstone_block")
    time.sleep(1.5)
    out["command_block_ran"] = q(c, "scoreboard players get #cb calc")
    out["command_block_success_count"] = q(c, f"data get block 36 {Y} 30 SuccessCount")
    c.drop_bot(b)
    return out


# ------------------------------------------------------------------------------------------------ L3 scenarios
# Second set of scenarios (labels `<row>b`): the parts of the rows that the first set could not reach ("Not covered": villager trading,
# bow/shield, elytra, dialogs) plus the multiplayer / long-run / lifecycle parts. Same rules as above: one dict of checks per scenario,
# `a == b` on both servers or a mismatch; a scenario that raises is a failure on its server. Select with L2E2E_SET=l3 or L2E2E_ONLY=E2E-01b,...
def _closed_text(b, wait=4.0):
    """Disconnect reason the bot was given (its reader stops with `closed` = repr of the ConnectionError); normalised."""
    end = time.time() + wait
    while not b.closed and time.time() < end:
        time.sleep(0.1)
    return norm(str(b.closed))


def _chat_command(b, cmd):
    """Unsigned command packet like the vanilla client sends for a command without signable arguments."""
    b.send("chat_command", W().string(cmd).bytes())


def _system_chat(b, start=0):
    """Decoded system chat contents the bot received since `start`."""
    return [(e[2] or {}).get("content") for e in b.log[start:] if e[1] == "system_chat"]


def _show_dialog_decoder(b, ctx):
    d = {"holder": b.varint(), "dialog": b.nbt()}
    left = b.rest()
    if left:
        d["_left"] = left.hex()
    return d


def _register_dialog_decoder():
    import decode as _d
    _d.DECODERS["show_dialog"] = _show_dialog_decoder


def e2e_01b(c):
    """E2E-01 (client lifecycle): a second login with the same name replaces the first, the old client's disconnect reason, `/kick` reason
    text, a creative player's login state and abilities packet after a relog, an operator's permission level event."""
    out = {}
    c.s.drain()
    a1 = connect_raw(c, "Dup")
    time.sleep(2)
    a2 = connect_raw(c, "Dup")
    time.sleep(3)
    out["dup_old_closed"] = _closed_text(a1)
    out["dup_new_alive"] = not a2.closed
    out["dup_online"] = count(c, "@a[name=Dup]")
    out["dup_lines"] = sorted(l for l in grab(c, 0.6) if "Dup" in l and ("joined the game" in l or "left the game" in l))
    c.drop_bot(a1)
    c.cmd("gamemode creative Dup")
    time.sleep(0.5)
    c.cmd("kick Dup l2_kick_reason")
    out["kick_closed"] = _closed_text(a2)
    c.drop_bot(a2)
    time.sleep(1.5)
    out["offline_after_kick"] = c.test("unless entity @a[name=Dup]")
    a3 = connect_raw(c, "Dup")
    time.sleep(2.5)
    out["relog_gamemode"] = data_entity(c, "Dup", "playerGameType")
    ab = data_entity(c, "Dup", "abilities")
    m = re.search(r"\{(.*)\}", ab or "")
    # compound key order is a hash-map detail on both servers: compare the sorted entries
    out["relog_abilities"] = ", ".join(sorted(m.group(1).split(", "))) if m else ab
    out["relog_abilities_packet"] = first_payload(a3, "player_abilities")
    out["relog_login_rest_len"] = next(((e[2] or {}).get("rest_len") for e in a3.log if e[1] == "login"), None)
    c.cmd("op Dup")
    time.sleep(0.6)
    c.drop_bot(a3)
    time.sleep(1.0)
    a4 = connect_raw(c, "Dup")
    time.sleep(2.0)
    out["op_entity_events"] = sorted(str(e[3])[-2:] for e in a4.log if e[1] == "entity_event")  # entity id differs per server, the event byte is the permission level
    c.cmd("deop Dup")
    c.cmd("gamemode survival Dup")
    c.drop_bot(a4)
    return out


def e2e_02b(c):
    """E2E-02 (two to three players interacting): a block placed where the other player already placed one, a chest two players have open
    (slot sync to the second viewer), sword PvP with the exact health sequence and the other player's hurt packets, friendly fire off inside
    a team, a spectator teleporting to a player with `teleport_to_entity`."""
    out = {}
    c.cmd("time set 18000")
    c.cmd("gamerule natural_health_regeneration false")
    a = c.bot("Ann2", 0.5, 0.5)
    b = c.bot("Ben2", 3.5, 0.5)
    s = c.bot("Spy2", 8.5, 8.5)
    for n in ("Ann2", "Ben2"):
        c.cmd(f"gamemode survival {n}")
        es.clear_inv(c, n)
    c.cmd("gamemode spectator Spy2")
    c.cmd("kill @e[type=!player]")
    clear_items(c)
    time.sleep(1.0)
    # (1) the second placement at an occupied position is refused and Ben is corrected
    es.give(c, "Ann2", "oak_planks", 4)
    es.give(c, "Ben2", "stone", 4)
    a.hotbar(0)
    b.hotbar(0)
    n0 = len(b.log)
    a.use_item_on(2, Y - 1, 2, face=1)
    time.sleep(0.8)
    b.use_item_on(2, Y - 1, 2, face=1)
    time.sleep(1.0)
    out["conflict_block"] = state_is(c, 2, Y, 2, "oak_planks")
    out["conflict_ben_inventory"] = data_entity(c, "Ben2", "Inventory")
    out["conflict_ben_saw"] = dedupe(block_changes(b, (2, Y, 2), n0))
    # (2) shared chest: both open it, Ann shift-clicks the diamond out
    c.cmd(f"setblock 2 {Y} 0 chest{{Items:[{{Slot:0b,id:\"minecraft:diamond\",count:5}}]}}")
    time.sleep(0.5)
    for who in (a, b):
        who.look_at(2.5, Y + 0.5, 0.5)
        who.use_item_on(2, Y, 0, face=1)
        time.sleep(0.8)
    out["both_opened_chest"] = bool(a.open_container_id()) and bool(b.open_container_id())
    n1 = len(b.log)
    a.container_click(0, 0, 1)
    time.sleep(1.0)
    out["chest_after_take"] = q(c, f"data get block 2 {Y} 0 Items")
    out["ann_inventory_after_take"] = data_entity(c, "Ann2", "Inventory")
    out["ben_view_packets"] = sorted(e[1] for e in b.log[n1:] if e[1] in ("container_set_slot", "container_set_content"))
    for who in (a, b):
        who.close_container()
    time.sleep(0.5)
    # (3) sword PvP: three hits, full cooldown between them
    c.cmd("item replace entity Ann2 hotbar.0 with iron_sword")
    a.hotbar(0)
    c.cmd("tp Ben2 0.5 100 2.5")
    time.sleep(2.0)
    ben_eid = next((e for e, p in a.entities.items() if abs(p[0] - 0.5) < 1.5 and abs(p[2] - 2.5) < 1.5), None)
    out["pvp_ben_visible"] = ben_eid is not None
    hp, n2 = [], len(b.log)
    for _ in range(3):
        if ben_eid is None:
            break
        time.sleep(1.1)
        a.look_at_entity(ben_eid)
        a.attack(ben_eid)
        time.sleep(0.7)
        hp.append(data_entity(c, "Ben2", "Health"))
    out["pvp_health_sequence"] = hp
    out["pvp_ben_packets"] = names_seen(b, n2, ("hurt_animation", "damage_event", "set_health", "entity_event", "set_entity_motion"))
    out["pvp_ben_hurt_count"] = len(packets(b, ("hurt_animation", "damage_event"), n2))
    # (4) friendly fire off: the same swings do nothing inside a team
    c.cmd("team add l2ff")
    c.cmd("team modify l2ff friendlyFire false")
    c.cmd("team join l2ff Ann2 Ben2")
    c.cmd("effect give Ben2 instant_health 1 10")
    time.sleep(0.8)
    h0 = data_entity(c, "Ben2", "Health")
    for _ in range(2):
        time.sleep(1.1)
        if ben_eid is not None:
            a.look_at_entity(ben_eid)
            a.attack(ben_eid)
    time.sleep(0.7)
    out["friendly_fire_health_unchanged"] = h0 == data_entity(c, "Ben2", "Health")
    out["friendly_fire_team"] = q(c, "team list l2ff")
    c.cmd("team remove l2ff")
    # (5) a spectator teleports to a player through the spectator menu packet
    s.send("teleport_to_entity", W().uuid(offline_uuid("Ann2")).bytes())
    time.sleep(1.2)
    out["spectator_pos_equals_target"] = data_entity(c, "Spy2", "Pos") == data_entity(c, "Ann2", "Pos")
    out["spectator_mode"] = data_entity(c, "Spy2", "playerGameType")
    c.cmd("gamerule natural_health_regeneration true")
    c.cmd("time set 6000")
    for who in (a, b, s):
        c.drop_bot(who)
    return out


def e2e_03b(c):
    """E2E-03 (long-running world): crops, cane, cactus and nether wart under saturated random ticks reach their final state in the same
    number of ticks on both servers, hostile mobs spawn on a dark night around a player (types are all overworld mobs), a furnace and a
    hopper line keep running in forced chunks while the player is in another dimension."""
    out = {}
    b = c.bot("Lena", 0.5, 0.5)
    c.cmd("gamemode creative Lena")
    c.cmd("kill @e[type=!player]")
    fy = Y
    c.cmd(f"fill 4 {fy - 1} 14 20 {fy + 4} 22 air")
    c.cmd(f"fill 4 {fy - 1} 14 20 {fy - 1} 22 dirt")
    c.cmd(f"fill 5 {fy - 1} 15 7 {fy - 1} 17 farmland[moisture=7]")
    c.cmd(f"setblock 8 {fy - 1} 16 water")
    c.cmd(f"setblock 5 {fy} 15 wheat[age=0]")
    c.cmd(f"setblock 6 {fy} 15 carrots[age=0]")
    c.cmd(f"setblock 7 {fy} 15 potatoes[age=0]")
    c.cmd(f"setblock 5 {fy} 16 beetroots[age=0]")
    c.cmd(f"setblock 12 {fy - 1} 15 water")
    c.cmd(f"setblock 13 {fy - 1} 15 sand")
    c.cmd(f"setblock 13 {fy} 15 sugar_cane")
    c.cmd(f"setblock 17 {fy - 1} 15 sand")
    c.cmd(f"setblock 17 {fy} 15 cactus")
    c.cmd(f"setblock 17 {fy - 1} 20 soul_sand")
    c.cmd(f"setblock 17 {fy} 20 nether_wart[age=0]")
    c.cmd("gamerule random_tick_speed 4096")
    sprint_wait(c, 800)
    c.cmd("gamerule random_tick_speed 3")
    out["wheat"] = state_is(c, 5, fy, 15, "wheat[age=7]")
    out["carrots"] = state_is(c, 6, fy, 15, "carrots[age=7]")
    out["potatoes"] = state_is(c, 7, fy, 15, "potatoes[age=7]")
    out["beetroots"] = state_is(c, 5, fy, 16, "beetroots[age=3]")
    out["cane_height_3"] = c.test(f"if block 13 {fy + 2} 15 sugar_cane unless block 13 {fy + 3} 15 sugar_cane")
    out["cactus_height_3"] = c.test(f"if block 17 {fy + 2} 15 cactus unless block 17 {fy + 3} 15 cactus")
    out["nether_wart"] = state_is(c, 17, fy, 20, "nether_wart[age=3]")
    out["farmland_still_wet"] = state_is(c, 5, fy - 1, 15, "farmland[moisture=7]")
    # monsters on a dark night near a player
    c.cmd("gamemode survival Lena")
    c.cmd("kill @e[type=!player]")
    c.cmd("gamerule spawn_mobs true")
    c.cmd("time set 18000")
    c.cmd("difficulty normal")
    c.cmd("effect give Lena resistance 999 4 true")
    sprint_wait(c, 2400)
    c.cmd("effect clear Lena")
    lines = qs(c, "execute as @e[type=!player,type=!item,type=!experience_orb] run data get entity @s id")
    types = sorted(set(re.findall(r"minecraft:(\w+)", " ".join(lines))))
    allowed = {"zombie", "skeleton", "spider", "creeper", "enderman", "witch", "slime", "zombie_villager", "cow", "sheep", "pig", "chicken",
               "bat", "cave_spider", "drowned", "husk", "stray", "bogged", "horse", "donkey", "rabbit", "wolf", "fox", "cat", "squid", "parched"}
    out["mobs_spawned_in_run"] = bool(types)
    out["unexpected_mob_types"] = sorted(set(types) - allowed)
    c.cmd("gamerule spawn_mobs false")
    c.cmd("kill @e[type=!player]")
    c.cmd("time set 6000")
    # the player is away in the Nether while a furnace and a hopper line run in the overworld (forced chunks)
    c.cmd("forceload add 60 60 70 70")
    time.sleep(1.5)
    c.cmd(f"fill 60 {fy - 1} 60 70 {fy + 3} 70 air")
    c.cmd(f"fill 60 {fy - 1} 60 70 {fy - 1} 70 stone")
    c.cmd(f"setblock 62 {fy} 62 furnace")
    c.cmd(f"item replace block 62 {fy} 62 container.0 with raw_copper 6")
    c.cmd(f"item replace block 62 {fy} 62 container.1 with coal 2")
    c.cmd(f"setblock 66 {fy} 62 chest")
    c.cmd(f"setblock 66 {fy + 1} 62 hopper[facing=down]")
    c.cmd(f"item replace block 66 {fy + 1} 62 container.0 with gold_ingot 5")
    c.cmd("gamemode creative Lena")
    c.cmd("execute in minecraft:the_nether run tp Lena 0.5 100 0.5")
    time.sleep(3.5)
    sprint_wait(c, 1500)
    out["away_dimension"] = data_entity(c, "Lena", "Dimension")
    out["away_furnace_items"] = q(c, f"data get block 62 {fy} 62 Items")
    out["away_furnace_recipes_used"] = q(c, f"data get block 62 {fy} 62 RecipesUsed")
    out["away_chest_items"] = q(c, f"data get block 66 {fy} 62 Items")
    c.cmd("execute in minecraft:overworld run tp Lena 0.5 100 0.5")
    time.sleep(3.0)
    c.cmd("forceload remove 60 60 70 70")
    c.drop_bot(b)
    return out


def e2ex_01b(c):
    """E2EX-01 (survival start, second part): a furnace run with the bot's real menu clicks, the bed respawn point set by a bot click in
    daylight, the same player respawning after the bed was removed (world spawn plus the `no respawn block` game event), and a
    `keep_inventory` death with the respawned player's state."""
    out = {}
    b = c.bot("Sam", 0.5, 0.5)
    c.cmd("gamemode survival Sam")
    es.clear_inv(c, "Sam")
    clear_items(c)
    c.cmd(f"setblock 3 {Y} 1 furnace[facing=south]")
    es.give(c, "Sam", "raw_iron", 3)
    es.give(c, "Sam", "coal", 2)
    time.sleep(0.5)
    b.look_at(3.5, Y + 0.5, 1.5)
    b.use_item_on(3, Y, 1, face=1)
    time.sleep(1.0)
    out["furnace_menu_opened"] = bool(b.open_container_id())
    if b.open_container_id():
        # furnace menu: 0 input, 1 fuel, 2 result, 3..29 inventory, 30..38 hotbar
        for slot, button in ((30, 0), (0, 0), (31, 0), (1, 0)):
            b.container_click(slot, button, 0)
            time.sleep(0.3)
        time.sleep(0.5)
        sprint_wait(c, 700)
        b.container_click(2, 0, 1)
        time.sleep(0.8)
        b.close_container()
    time.sleep(0.5)
    out["furnace_items_after"] = q(c, f"data get block 3 {Y} 1 Items")
    out["furnace_recipes_used"] = q(c, f"data get block 3 {Y} 1 RecipesUsed")
    out["inventory_after_smelt"] = data_entity(c, "Sam", "Inventory")
    m = re.search(r"(-?\d+)$", data_entity(c, "Sam", "XpTotal"))
    out["xp_total_bucket"] = "2..3" if m and 2 <= int(m.group(1)) <= 3 else (m.group(1) if m else "none")   # floor(3 * 0.7) + a random 0.1 chance of one more
    # bed spawn point by a click in daylight
    es.clear_inv(c, "Sam")
    c.cmd("time set 6000")
    c.cmd(f"setblock 10 {Y} 12 white_bed[facing=south,part=foot]")
    c.cmd(f"setblock 10 {Y} 13 white_bed[facing=south,part=head]")
    c.cmd(f"tp Sam 10.5 {Y} 10.5")
    time.sleep(1.2)
    n0 = len(b.log)
    b.look_at(10.5, Y + 0.5, 12.5)
    b.use_item_on(10, Y, 12, face=1)
    time.sleep(1.2)
    out["bed_day_messages"] = _system_chat(b, n0)
    out["bed_spawn_data"] = [data_entity(c, "Sam", k) for k in ("SpawnX", "SpawnY", "SpawnZ", "respawn")]
    # the bed disappears; the next death respawns at the world spawn with the `no respawn block` event
    c.cmd(f"fill 10 {Y} 12 10 {Y} 13 air")
    c.cmd("gamerule keep_inventory false")
    es.give(c, "Sam", "cobblestone", 3)
    clear_items(c)
    c.cmd("kill Sam")
    time.sleep(0.8)
    n1 = len(b.log)
    b.respawn()
    time.sleep(2.2)
    out["respawn_no_bed_game_events"] = sorted(e[3] for e in packets(b, ("game_event",), n1))
    out["respawn_no_bed_pos"] = data_entity(c, "Sam", "Pos")
    out["respawn_no_bed_state"] = player_state(c, "Sam", ("Health", "foodLevel", "XpLevel", "Inventory"))
    # keep_inventory death
    c.cmd("gamerule keep_inventory true")
    es.give(c, "Sam", "diamond", 2)
    c.cmd("xp set Sam 3 levels")
    clear_items(c)
    c.cmd("kill Sam")
    time.sleep(0.8)
    out["keep_inventory_items_on_ground"] = count(c, "@e[type=item]")
    b.respawn()
    time.sleep(2.2)
    out["keep_inventory_state"] = player_state(c, "Sam", ("Inventory", "XpLevel", "Health"))
    c.cmd("gamerule keep_inventory false")
    c.drop_bot(b)
    return out


def e2ex_02b(c):
    """E2EX-02 (building and redstone, second part): a two-layer wall and a door opened and closed by bot clicks (state ids the bot saw), a
    two-observer clock (first state changes of both observers), a repeater delay line lit by a lever, and a dispenser fired by a button
    with the dispensed item entity."""
    out = {}
    b = c.bot("Fay", 0.5, 0.5)
    c.cmd("gamemode survival Fay")
    es.clear_inv(c, "Fay")
    c.cmd(f"fill -10 {Y} -10 24 {Y + 6} 24 air")
    clear_items(c)                      # after the fill: the lever of the previous row pops off as an item
    for item, n in (("oak_planks", 12), ("oak_door", 1)):
        es.give(c, "Fay", item, n)
    time.sleep(0.5)
    c.cmd(f"tp Fay 4.5 {Y} 4.5")
    time.sleep(0.8)
    b.hotbar(0)
    n0 = len(b.log)
    for x in range(2, 7):
        b.look_at(x + 0.5, Y + 0.5, 6.5)
        b.use_item_on(x, Y - 1, 6, face=1)
        time.sleep(0.25)
        b.use_item_on(x, Y, 6, face=1)
        time.sleep(0.25)
    time.sleep(0.5)
    out["wall_final_state_ids"] = [(block_changes(b, (x, Y + dy, 6), n0) or [None])[-1] for x in range(2, 7) for dy in range(2)]
    out["inventory_after_wall"] = data_entity(c, "Fay", "Inventory")
    # door (hotbar slot 1): placed on the floor, opened and closed by clicks
    b.hotbar(1)
    n1 = len(b.log)
    b.look_at(5.5, Y + 0.5, 3.5)
    b.use_item_on(5, Y - 1, 3, face=1)
    time.sleep(0.8)
    b.use_item_on(5, Y, 3, face=1)
    time.sleep(0.6)
    b.use_item_on(5, Y, 3, face=1)
    time.sleep(0.6)
    out["door_state_ids_lower"] = dedupe(block_changes(b, (5, Y, 3), n1))
    out["door_state_ids_upper"] = dedupe(block_changes(b, (5, Y + 1, 3), n1))
    out["door_block_events"] = block_events(b, (5, Y, 3), n1)
    # observers facing each other: the second placement starts the clock
    c.cmd(f"setblock 14 {Y} 14 observer[facing=east]")
    time.sleep(0.4)
    n2 = len(b.log)
    c.cmd(f"setblock 15 {Y} 14 observer[facing=west]")
    time.sleep(1.5)
    out["observer_a_first_states"] = block_changes(b, (14, Y, 14), n2)[:8]
    out["observer_b_first_states"] = block_changes(b, (15, Y, 14), n2)[:8]
    c.cmd(f"fill 14 {Y} 14 15 {Y} 14 air")
    # repeater delay line: lever -> 3 repeaters (4 redstone ticks each) -> lamp
    c.cmd(f"fill 18 {Y - 1} 18 26 {Y - 1} 18 stone")
    for x in (19, 20, 21):
        c.cmd(f"setblock {x} {Y} 18 repeater[facing=west,delay=4]")
    c.cmd(f"setblock 22 {Y} 18 lever[face=floor,facing=east,powered=false]")
    c.cmd(f"setblock 18 {Y} 18 redstone_lamp")
    time.sleep(0.8)
    n3 = len(b.log)
    c.cmd(f"setblock 22 {Y} 18 lever[face=floor,facing=east,powered=true]")
    time.sleep(2.5)
    out["lamp_state_ids"] = dedupe(block_changes(b, (18, Y, 18), n3))
    out["repeaters_powered"] = [state_is(c, x, Y, 18, "repeater[facing=west,delay=4,powered=true,locked=false]") for x in (19, 20, 21)]
    # dispenser fired by a button: one stone item drops (items popped by the earlier block edits of this scenario are not the subject)
    clear_items(c)
    c.cmd(f"setblock 20 {Y} 22 dispenser[facing=up]{{Items:[{{Slot:0b,id:\"minecraft:stone\",count:2}}]}}")
    c.cmd(f"setblock 20 {Y} 21 stone_button[face=wall,facing=north,powered=false]")
    time.sleep(0.5)
    c.cmd(f"setblock 20 {Y} 21 stone_button[face=wall,facing=north,powered=true]")
    time.sleep(1.5)
    out["dispenser_items"] = q(c, f"data get block 20 {Y} 22 Items")
    out["dispensed_item_entity"] = qs(c, "execute as @e[type=item] run data get entity @s Item")
    c.drop_bot(b)
    return out


def e2ex_03b(c):
    """E2EX-03 (combat and trade, second part): a bow drawn and released by the bot (arrow added, zombie hit, arrow and bow damage), a shield
    raised against a mob attack (health and shield durability), and a villager trade through the merchant menu (offers packet, results,
    uses, xp, inventory)."""
    out = {}
    c.cmd("time set 18000")
    c.cmd("gamerule natural_health_regeneration false")
    b = c.bot("Rex", 0.5, 0.5)
    c.cmd("gamemode survival Rex")
    es.clear_inv(c, "Rex")
    c.cmd("kill @e[type=!player]")
    clear_items(c)
    # --- bow: full draw, zombie 10 blocks south
    es.give(c, "Rex", "bow", 1)
    es.give(c, "Rex", "arrow", 8)
    b.hotbar(0)
    ids0 = set(b.entities)
    c.cmd(f"summon zombie 0.5 {Y} 10.5 {{NoAI:1b,PersistenceRequired:1b,Silent:1b,Health:40f}}")
    time.sleep(1.5)
    zid = next((e for e in b.entities if e not in ids0), None)
    out["bow_target_visible"] = zid is not None
    if zid is not None:
        b.look_at_entity(zid)
        n0 = len(b.log)
        b.use_item()
        time.sleep(1.4)
        b.release_use()
        time.sleep(1.6)
        out["bow_entity_added"] = sum(1 for e in b.log[n0:] if e[1] == "add_entity") >= 1
        out["bow_zombie_hurt"] = c.test("unless entity @e[type=zombie,nbt={Health:40f}]")
        out["bow_inventory"] = data_entity(c, "Rex", "Inventory")
    c.cmd("kill @e[type=!player]")
    clear_items(c)
    # --- shield: raised for 16 ticks, then a 6 point melee damage from the zombie in front
    c.cmd("clear Rex")
    c.cmd("item replace entity Rex weapon.offhand with shield")
    time.sleep(0.5)
    b.look(0, 0)
    c.cmd(f"summon zombie 0.5 {Y} 2.5 {{NoAI:1b,PersistenceRequired:1b,Silent:1b}}")
    time.sleep(1.0)
    c.cmd("effect give Rex instant_health 1 10")
    time.sleep(0.6)
    b.use_item(hand=1)
    time.sleep(0.8)
    out["shield_damage_feedback"] = q(c, "damage Rex 6 minecraft:mob_attack by @e[type=zombie,limit=1]")
    out["shield_health"] = data_entity(c, "Rex", "Health")
    out["shield_offhand"] = data_entity(c, "Rex", "equipment.offhand")
    b.release_use()
    time.sleep(1.0)
    out["no_shield_damage_feedback"] = q(c, "damage Rex 6 minecraft:mob_attack by @e[type=zombie,limit=1]")
    out["no_shield_health"] = data_entity(c, "Rex", "Health")
    c.cmd("kill @e[type=!player]")
    c.cmd("effect give Rex instant_health 1 10")
    # --- trade: farmer with two offers (the second one exhausted)
    # the killed zombie drops 0-2 rotten flesh (a random draw) that the bot would pick up later and that the next `clear` may or may not catch:
    # remove the drops before they can be picked up
    c.cmd("kill @e[type=item]")
    c.cmd("clear Rex")
    es.give(c, "Rex", "emerald", 6)
    b.hotbar(0)
    ids1 = set(b.entities)
    c.cmd(f"summon villager 0.5 {Y} 2.5 {{NoAI:1b,PersistenceRequired:1b,Silent:1b,VillagerData:{{profession:\"minecraft:farmer\",level:1,type:\"minecraft:plains\"}},Xp:0,"
          f"Offers:{{Recipes:[{{buy:{{id:\"minecraft:emerald\",count:1}},sell:{{id:\"minecraft:bread\",count:2}},maxUses:3,uses:0,xp:3,priceMultiplier:0.05f,demand:0,specialPrice:0}},"
          f"{{buy:{{id:\"minecraft:emerald\",count:2}},sell:{{id:\"minecraft:iron_sword\",count:1}},maxUses:1,uses:1,xp:5,priceMultiplier:0.05f,demand:0,specialPrice:0}}]}}}}")
    time.sleep(1.5)
    vid = next((e for e in b.entities if e not in ids1), None)
    out["trade_villager_visible"] = vid is not None
    if vid is not None:
        n1 = len(b.log)
        b.look_at_entity(vid)
        b.interact(vid)
        time.sleep(1.0)
        out["trade_menu_opened"] = bool(b.open_container_id())
        out["trade_offers_packet"] = [e[3] for e in packets(b, ("merchant_offers",), n1)]
        for idx in (0, 0, 1):
            b.send("select_trade", W().varint(idx).bytes())
            time.sleep(0.4)
            b.container_click(2, 0, 1)
            time.sleep(0.5)
        b.close_container()
        time.sleep(0.8)
        out["trade_inventory"] = data_entity(c, "Rex", "Inventory")
        out["trade_villager"] = [data_entity(c, "@e[type=villager,limit=1]", k) for k in ("Xp", "Offers", "VillagerData")]
    c.cmd("kill @e[type=!player]")
    c.cmd("gamerule natural_health_regeneration true")
    c.cmd("time set 6000")
    c.drop_bot(b)
    return out


def e2ex_04b(c):
    """E2EX-04 (dimension trip, second part): elytra flight started with the `start_fall_flying` command (state seen by another player, the
    server's FallFlying flag, elytra durability), a flight that ends on landing (flag cleared), and a creative visit to the Nether and
    back (the worn elytra survives the trip). The fortress / bastion visit stays out (D189)."""
    out = {}
    pilot = c.bot("Pil", 0.5, 0.5)
    watch = c.bot("Obs", 6.5, 0.5)
    c.cmd("gamemode survival Pil")
    es.clear_inv(c, "Pil")
    c.cmd("item replace entity Pil armor.chest with elytra")
    c.cmd(f"tp Pil 0.5 {Y + 90} 0.5")
    c.cmd(f"tp Obs 6.5 {Y + 90} 0.5")
    time.sleep(1.5)
    n0 = len(watch.log)
    pilot.move(x=0.5, y=Y + 90.0, z=0.5, on_ground=False)
    time.sleep(0.2)
    pilot.send("player_command", W().varint(pilot.entity_id).varint(6).varint(0).bytes())
    time.sleep(0.3)
    for i in range(1, 30):
        pilot.move(x=0.5, y=Y + 90.0 - 0.15 * i, z=0.5 + 0.5 * i, on_ground=False)
        time.sleep(0.07)
    time.sleep(0.4)
    out["fall_flying_flag"] = data_entity(c, "Pil", "FallFlying")
    out["observer_names"] = names_seen(watch, n0, ("set_entity_data", "entity_event", "update_attributes"))
    m = re.search(r"(-?\d+)$", data_entity(c, "Pil", 'equipment.chest.components."minecraft:damage"'))
    out["elytra_damage_bucket"] = "worn" if m and int(m.group(1)) >= 1 else "none"        # one point per 20 flight ticks, timing jitter
    # landing: the client reports on_ground after hitting the floor
    c.cmd(f"tp Pil 0.5 {Y} 20.5")
    time.sleep(1.0)
    pilot.move(x=0.5, y=float(Y), z=20.5, on_ground=True)
    time.sleep(0.8)
    out["fall_flying_flag_after_landing"] = data_entity(c, "Pil", "FallFlying")
    out["pos_after_landing"] = data_entity(c, "Pil", "Pos")
    out["elytra_still_worn"] = data_entity(c, "Pil", "equipment.chest.id")
    c.cmd("gamemode creative Pil")
    c.cmd("execute in minecraft:the_nether run tp Pil 100.5 100 100.5")
    time.sleep(3.5)
    out["nether_dimension"] = data_entity(c, "Pil", "Dimension")
    out["nether_pos"] = data_entity(c, "Pil", "Pos")
    c.cmd("execute in minecraft:overworld run tp Pil 0.5 100 0.5")
    time.sleep(3.0)
    out["back_dimension"] = data_entity(c, "Pil", "Dimension")
    # the flight above is paced by real time, so the wear is one point per 20 flight ticks give or take a few: compare "worn" only
    m = re.search(r"(-?\d+)$", data_entity(c, "Pil", 'equipment.chest.components."minecraft:damage"'))
    out["elytra_after_trip"] = (data_entity(c, "Pil", "equipment.chest.id"), "worn" if m and int(m.group(1)) >= 1 else "none")
    c.drop_bot(pilot)
    c.drop_bot(watch)
    return out


def e2ex_05b(c):
    """E2EX-05 (multiplayer, second part): operator commands sent by the client (`chat_command`): the same command as a non-operator
    (feedback text) and after `/op`, a whisper sent by a client and what both players received, the sidebar scoreboard and team packets a
    watching player receives, and the ender chest across a relog."""
    out = {}
    a = c.bot("Oli", 0.5, 0.5)
    b = c.bot("Pam", 3.5, 0.5)
    for n in ("Oli", "Pam"):
        c.cmd(f"gamemode survival {n}")
    c.cmd("deop Oli")
    time.sleep(0.5)
    n0 = len(a.log)
    _chat_command(a, "gamemode creative")
    time.sleep(1.0)
    out["nonop_gamemode_after"] = data_entity(c, "Oli", "playerGameType")
    out["nonop_feedback"] = _system_chat(a, n0)
    c.cmd("op Oli")
    time.sleep(0.6)
    n1 = len(a.log)
    _chat_command(a, "gamemode creative")
    time.sleep(1.0)
    out["op_gamemode_after"] = data_entity(c, "Oli", "playerGameType")
    out["op_feedback"] = _system_chat(a, n1)
    _chat_command(a, "gamemode survival")
    time.sleep(0.6)
    # whisper by a client command
    n2, n2a = len(b.log), len(a.log)
    _chat_command(a, "msg Pam l2_client_whisper")
    time.sleep(1.0)
    needle = "l2_client_whisper".encode().hex()
    chat_names = ("player_chat", "disguised_chat", "system_chat")
    out["whisper_target_packets"] = sorted(e[1] for e in b.log[n2:] if e[1] in chat_names and isinstance(e[3], str) and needle in e[3])
    out["whisper_sender_packets"] = sorted(e[1] for e in a.log[n2a:] if e[1] in chat_names and isinstance(e[3], str) and needle in e[3])
    # scoreboard sidebar + team packets for the other player
    n3 = len(b.log)
    c.cmd("scoreboard objectives add l2side dummy {\"text\":\"Side\"}")
    c.cmd("scoreboard objectives setdisplay sidebar l2side")
    c.cmd("scoreboard players set Oli l2side 4")
    c.cmd("scoreboard players set Pam l2side 9")
    c.cmd("team add l2team")
    c.cmd("team modify l2team color gold")
    c.cmd("team join l2team Oli")
    time.sleep(1.2)
    out["side_packets"] = names_seen(b, n3, ("set_objective", "set_display_objective", "set_score", "set_player_team", "reset_score"))
    out["side_packet_counts"] = {n: len(packets(b, (n,), n3)) for n in ("set_objective", "set_display_objective", "set_score", "set_player_team")}
    out["side_payloads"] = sorted(e[3] for e in packets(b, ("set_objective", "set_display_objective", "set_player_team"), n3))
    c.cmd("scoreboard objectives setdisplay sidebar")
    c.cmd("scoreboard objectives remove l2side")
    c.cmd("team remove l2team")
    # ender chest across a relog
    es.clear_inv(c, "Pam")
    c.cmd("item replace entity Pam enderchest.0 with diamond 4")
    c.cmd("save-all flush")
    time.sleep(1.5)
    c.drop_bot(b)
    b = connect_raw(c, "Pam")
    time.sleep(1.5)
    out["enderchest_after_relog"] = data_entity(c, "Pam", "EnderItems")
    c.cmd("deop Oli")
    c.drop_bot(a)
    c.drop_bot(b)
    return out


def e2ex_07b(c):
    """E2EX-07 (datapack and command-heavy session, second part): a dialog shown to a player (the decoded packet), a `custom_click_action`
    answer from the client and a command run from a dialog button as the client sends it, a tick function tag driven by `tick step` (exact
    tick count and per-player score), `schedule`, macros and an `execute store` chain."""
    _register_dialog_decoder()
    out = {}
    pack = c.s.dir / "world" / "datapacks" / "l2e2eb"
    base = pack / "data" / "l2"
    tick_tag = pack / "data" / "minecraft" / "tags" / "function"
    for d in (base / "function", tick_tag):
        d.mkdir(parents=True, exist_ok=True)
    (pack / "pack.mcmeta").write_text(json.dumps({"pack": {"description": "l2b", "min_format": 121, "max_format": 121}}))
    (base / "function" / "tick.mcfunction").write_text(
        "scoreboard players add #t l2m 1\n"
        "execute as @a at @s if block ~ ~-1 ~ gold_block run scoreboard players add @s l2m 1\n"
        "execute if score #t l2m matches 10 run schedule function l2:later 5t\n")
    (base / "function" / "later.mcfunction").write_text("scoreboard players set #later l2m 1\n")
    (base / "function" / "macro.mcfunction").write_text("$scoreboard players set #macro l2m $(n)\n")
    (base / "function" / "chain.mcfunction").write_text(
        "execute store result score #len l2m run data get storage l2:b list\n"
        "execute if score #len l2m matches 3 run function l2:macro with storage l2:b args\n"
        "execute unless score #len l2m matches 3 run scoreboard players set #macro l2m -1\n")
    (tick_tag / "tick.json").write_text(json.dumps({"values": ["l2:tick"]}))
    b = c.bot("Dan", 0.5, 0.5)
    c.cmd("gamemode survival Dan")
    c.cmd("scoreboard objectives add l2m dummy")
    c.cmd("reload")
    time.sleep(4)
    c.cmd("datapack enable \"file/l2e2eb\"")
    time.sleep(3.5)
    c.cmd("tick freeze")
    time.sleep(0.5)
    c.cmd("scoreboard players set #t l2m 0")
    c.cmd("scoreboard players set #later l2m 0")
    c.cmd("scoreboard players set Dan l2m 0")
    c.cmd(f"setblock 0 {Y - 1} 0 gold_block")
    c.cmd(f"tp Dan 0.5 {Y} 0.5")
    time.sleep(0.8)
    c.cmd("tick step 40")
    time.sleep(4.5)
    out["tick_count_after_step"] = q(c, "scoreboard players get #t l2m")
    out["player_standing_score"] = q(c, "scoreboard players get Dan l2m")
    out["scheduled_ran"] = q(c, "scoreboard players get #later l2m")
    c.cmd("tick unfreeze")
    time.sleep(0.5)
    c.cmd("data modify storage l2:b list set value [1,2,3]")
    c.cmd("data modify storage l2:b args set value {n:77}")
    c.cmd("function l2:chain")
    time.sleep(0.5)
    out["macro_chain"] = q(c, "scoreboard players get #macro l2m")
    out["len_score"] = q(c, "scoreboard players get #len l2m")
    # dialogs: a confirmation whose yes button runs a command; the client's answer is the command packet
    c.cmd("op Dan")
    time.sleep(0.5)
    n0 = len(b.log)
    c.cmd('dialog show Dan {type:"minecraft:confirmation",title:"Sure?",yes:{label:"Yes",action:{type:"minecraft:run_command",command:"scoreboard players set #dlg l2m 5"}},no:{label:"No"}}')
    time.sleep(1.2)
    shows = [(e[2] or {}) for e in b.log[n0:] if e[1] == "show_dialog"]
    out["dialog_show_count"] = len(shows)
    out["dialog_show_decoded"] = shows
    _chat_command(b, "scoreboard players set #dlg l2m 5")
    time.sleep(0.8)
    out["dialog_command_result"] = q(c, "scoreboard players get #dlg l2m")
    b.send("custom_click_action", W().string("l2:answer").varint(3).bool(True).raw(b"\x0a\x00").bytes())
    time.sleep(1.0)
    out["custom_click_still_online"] = c.test("if entity @a[name=Dan]") and not b.closed
    c.cmd("dialog clear Dan")
    time.sleep(0.6)
    out["dialog_clear_packets"] = len(packets(b, ("clear_dialog",), n0))
    c.cmd("deop Dan")
    c.cmd("datapack disable \"file/l2e2eb\"")
    time.sleep(1.5)
    c.drop_bot(b)
    return out


SCENARIOS_L3 = [("E2E-01b", e2e_01b), ("E2E-02b", e2e_02b), ("E2E-03b", e2e_03b), ("E2EX-01b", e2ex_01b), ("E2EX-02b", e2ex_02b),
                ("E2EX-03b", e2ex_03b), ("E2EX-04b", e2ex_04b), ("E2EX-05b", e2ex_05b), ("E2EX-07b", e2ex_07b)]


SCENARIOS = [("E2E-01", e2e_01), ("E2E-02", e2e_02), ("E2E-03", e2e_03), ("E2EX-01", e2ex_01), ("E2EX-02", e2ex_02),
             ("E2EX-03", e2ex_03), ("E2EX-04", e2ex_04), ("E2EX-05", e2ex_05), ("E2EX-07", e2ex_07)]


# ------------------------------------------------------------------------------------------------ driver
def _selected():
    sel = os.environ.get("L2E2E_SET", "").lower()
    return (SCENARIOS if sel != "l3" else []) + (SCENARIOS_L3 if sel != "l2" else [])


def run_kind(perf, lab, kind, only):
    res, errs = {}, []
    c = L2Ctx(perf, lab, kind)
    try:
        for row, fn in _selected():
            if only and row not in only:
                continue
            t0 = time.time()
            try:
                res[row] = fn(c)
                print(f"[l2_e2e] {kind} {row} done in {time.time() - t0:.0f}s ({len(res[row])} checks)", flush=True)
            except Exception as e:  # noqa: BLE001
                c.alive()
                errs.append(f"{kind} {row}: {type(e).__name__}: {e}")
                print(f"[l2_e2e] {kind} {row} ERROR {type(e).__name__}: {e}", flush=True)
                for bot in list(c.bots):
                    c.drop_bot(bot)
    finally:
        c.close()
    return res, errs


def no_answer(v):
    return isinstance(v, str) and bool(NO_ANSWER.search(v))


def short(v, n=260):
    s = v if isinstance(v, str) else json.dumps(v, default=str)
    return s if len(s) <= n else s[:n] + "..."


def run(lab, fresh, show):
    import perf
    perf.PUMPKIN_BIN = Path(os.environ.get("PUMPKIN_BIN") or str(lab.ROOT / "target" / "parity" / "pumpkin"))
    only = {x.strip() for x in os.environ.get("L2E2E_ONLY", "").split(",") if x.strip()}
    kinds = [k for k in ("vanilla", "pumpkin") if not os.environ.get("L2E2E_SERVERS") or os.environ["L2E2E_SERVERS"] == k]
    out = lab.LOCAL / "l2_e2e"
    out.mkdir(parents=True, exist_ok=True)
    results, errs = {}, []
    for kind in kinds:
        t0 = time.time()
        try:
            r, e = run_kind(perf, lab, kind, only)
        except Exception as ex:  # noqa: BLE001
            r, e = {}, [f"{kind}: {type(ex).__name__}: {ex}"]
        results[kind] = r
        errs += e
        print(f"[l2_e2e] {kind} finished in {time.time() - t0:.0f}s", flush=True)
    (out / "last.json").write_text(json.dumps({"results": results, "errors": errs}, indent=1, default=str))
    if len(kinds) < 2:
        print(json.dumps(results, default=str))
        return {"cases": 0, "mismatches": len(errs)}
    v, p = results["vanilla"], results["pumpkin"]
    cases = mism = doc = weak = 0
    per_row = {}
    for row, _ in _selected():
        if only and row not in only:
            continue
        if row not in v or row not in p:
            per_row[row] = "NOT RUN"
            continue
        s = {"same": 0, "diff": 0, "doc": 0, "weak": 0}
        for k in v[row]:
            a, b = v[row][k], p[row].get(k, "<absent>")
            cases += 1
            if a == b:
                if no_answer(a):
                    s["weak"] += 1
                    weak += 1
                    print(f"  {row:8} {k:34} NO ANSWER on both: {short(a, 120)}")
                else:
                    s["same"] += 1
                continue
            if (row, k) in DOCUMENTED:
                s["doc"] += 1
                doc += 1
                print(f"  {row:8} {k:34} documented: {DOCUMENTED[(row, k)]}")
                continue
            s["diff"] += 1
            mism += 1
            print(f"  {row:8} {k:34} DIFF\n      vanilla: {short(a)}\n      pumpkin: {short(b)}")
        per_row[row] = f"{s['same']} same, {s['diff']} DIFF, {s['doc']} documented, {s['weak']} no-answer"
    print("[l2_e2e] per row: " + "; ".join(f"{r}: {s}" for r, s in per_row.items()))
    print(f"[l2_e2e] {cases} checks, {mism} mismatches, {doc} documented, {weak} no-answer-on-both")
    for e in errs:
        print(f"  FAILURE: {e}")
    return {"cases": cases, "mismatches": mism + len(errs)}
