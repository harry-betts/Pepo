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
Not covered (needs a richer bot): villager trading, bow/shield, elytra flight, dialogs.

Run: python3 tools/parity/parity.py l2_e2e        (about 12-15 minutes: two sequential server runs)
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
from proto import W  # noqa: E402

NAME = "l2_e2e"
AREA = "L2 end-to-end: exact state/packet comparison of bot sessions (join, multiplayer, dimensions, survival, redstone, combat, datapack)"

Y = es.Y
NOISE = {"keep_alive", "ping", "set_time", "move_entity_pos", "move_entity_pos_rot", "move_entity_rot", "teleport_entity",
         "entity_position_sync", "rotate_head", "set_entity_motion", "update_attributes", "award_stats", "set_entity_data",
         "chunk_batch_start", "chunk_batch_finished"}

# (row, check) -> reason. Only differences understood and recorded in KNOWN_ISSUES.md / DEVIATIONS.md belong here.
DOCUMENTED = {
    ("E2E-02", "ann_add_entity_for_ben"): "docs/parity/round/perf22.md: vanilla 26.3 does not send the first joiner's add_entity to the second joiner in this rig, Pumpkin does",
    ("E2E-01", "join_packet_order"): "DEVIATIONS.md 'join packet order (l2_e2e)': Pumpkin sends player_info_update/ticking_state/ticking_step early and set_health before player_position",
    ("E2E-01", "login_payload_after_entity_id"): "DEVIATIONS.md 'enforcesSecureChat in login (l2_e2e)': Pumpkin always sends true so the client does not show the unsigned-chat popup; the rest of the payload is identical",
    ("E2EX-04", "arrival_pos"): "KNOWN_ISSUES.md 'portals (BLOCK-13 / DIMN-01)': entity transfer / destination search (PortalForcer) is not compared and differs",
    ("E2EX-07", "datapack_list"): "DEVIATIONS.md 'command suggestions (CMD-09 / GAME-02)': Pumpkin's own `pumpkin-unit-test` pack is enabled by default",
    ("E2E-02", "chat_console_lines"): "DEVIATIONS.md 'console log wording (l2_srvc)': Pumpkin logs chat as `<chat> Ann: text`, vanilla as `[Not Secure] <Ann> text`",
    ("E2E-02", "whisper_feedback"): "DEVIATIONS.md 'console feedback of msg/say (l2_e2e)': Pumpkin does not echo `/msg` and `/say` feedback to the console; players receive the messages",
    ("E2E-02", "say_feedback"): "DEVIATIONS.md 'console feedback of msg/say (l2_e2e)': Pumpkin does not echo `/msg` and `/say` feedback to the console; players receive the messages",
    ("E2EX-01", "death_packet_names"): "DEVIATIONS.md 'experience sync on death (l2_e2e)': Pumpkin resets experience on death and sends set_experience then; vanilla sends it with the respawn (same final state)",
    ("E2EX-01", "respawn_packets"): "DEVIATIONS.md 'experience sync on death (l2_e2e)': Pumpkin resets experience on death and sends set_experience then; vanilla sends it with the respawn (same final state)",
    ("E2EX-05", "tp_to_player_feedback"): "DEVIATIONS.md 'console log wording (l2_srvc)': vanilla appends its own movement-validation log line `Player X standing on air - force-sending blocks below`; the command feedback is identical",
    ("E2EX-07", "advancement_revoke"): "DEVIATIONS.md 'advancement command and data pack advancements (l2_e2e)': /advancement only addresses the built-in advancements",
}

NO_ANSWER = re.compile(r"Unknown or incomplete|Incorrect argument|Unknown (command|rule|item|block|entity)|Expected|Invalid|Unrecognised|Unrecognized", re.I)
UUID = re.compile(r"[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}")


# ------------------------------------------------------------------------------------------------ helpers
def _sort_names(m):
    tail = ": " + ", ".join(sorted(m.group(5)[2:].split(", "))) if m.group(5) else ""
    return f"{m.group(1)} {m.group(2)} players{m.group(3)} team {m.group(4)}{tail}"


def norm(text):
    text = UUID.sub("<uuid>", text)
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
    out["dropped_item_entity"] = qs(c, "execute as @e[type=item] run data get entity @s Item")
    c.cmd("tp Jack 2.5 100 0.5")
    time.sleep(3.5)
    out["jack_after_pickup"] = data_entity(c, "Jack", "Inventory")
    out["items_left_in_world"] = count(c, "@e[type=item]")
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
    out["function_unknown"] = q(c, "function l2:nope")
    c.cmd("scoreboard players set #cb calc 0")
    c.cmd(f"setblock 36 {Y} 30 command_block[facing=up]{{Command:\"scoreboard players add #cb calc 1\",auto:0b}}")
    c.cmd(f"setblock 36 {Y} 31 redstone_block")
    time.sleep(1.5)
    out["command_block_ran"] = q(c, "scoreboard players get #cb calc")
    out["command_block_success_count"] = q(c, f"data get block 36 {Y} 30 SuccessCount")
    c.drop_bot(b)
    return out


SCENARIOS = [("E2E-01", e2e_01), ("E2E-02", e2e_02), ("E2E-03", e2e_03), ("E2EX-01", e2ex_01), ("E2EX-02", e2ex_02),
             ("E2EX-03", e2ex_03), ("E2EX-04", e2ex_04), ("E2EX-05", e2ex_05), ("E2EX-07", e2ex_07)]


# ------------------------------------------------------------------------------------------------ driver
def run_kind(perf, lab, kind, only):
    res, errs = {}, []
    c = L2Ctx(perf, lab, kind)
    try:
        for row, fn in SCENARIOS:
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
    for row, _ in SCENARIOS:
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
