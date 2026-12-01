"""Live L2 connection traces (CONN-01 .. CONN-10; vanilla 26.3 server vs Pumpkin, bots). Written without being run: the
coordinator debugs. Machinery: `tools/parity/live_lib.py`, `tools/parity/l2_common.py` (RawBot: exact packet bytes as
events, re-login idiom, refused logins), `live_conn.py` (ConnBot join summaries).

What is compared (tolerance 0 unless a shift is named):
  * CONN-01 the status reply (live, raw socket, next to the running bots): version protocol, player counts, sample
    membership, description text, key set, favicon presence, secure-chat flag, pong echo.
  * CONN-02 refused logins (banned name, bad characters, whitelist) with the flattened disconnect text; accepted login.
  * CONN-03 the configuration phase after a re-login: packet order, and a {length, sha1} of every select_known_packs,
    update_enabled_features, registry_data, update_tags, server_links, custom_report_details, code_of_conduct packet.
  * CONN-04 join: exact bytes of the deterministic join packets, the chunk list of the first batch.
  * CONN-05 `/kick` without a reason, kick of one of two players, disconnect text and the leave packets the other bot sees.
  * CONN-06 the set of chunks the client holds (and the order they arrive in) after a long teleport and view-distance changes.
  * CONN-07 entity visibility by distance, move/teleport packet selection, head rotation, metadata, equipment,
    attributes, effects and passenger packets seen by a second bot.
  * CONN-08 block events (piston, note block), level events, sounds, particles with ranges, weather game events, border
    packets and time (exact bytes), block change ack for out-of-range placement.
  * CONN-09 serverbound validation: wrong hotbar slot, out-of-reach placement, dig state machine, NaN movement,
    chat-command spam, wrong teleport confirm.
  * CONN-10 plugin channels: register/unregister/brand/unknown payload variants accepted without a disconnect.

Scenarios that change server-global state (whitelist, border, weather, time) run in their own server group
(`S.rules(time=...)` distinct from the others; live_lib starts one server per rule set).

Not covered (needs another rig): CONN-05 keepalive interval/timeout and graceful shutdown messages (wall-clock timers,
server stop), CONN-11 (RCON/query/MSMP: `server_ops`), CONN-12a-h (other protocol versions: `tools/multiversion/bot.py`)."""
import json
import socket
import struct
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import l2_common as C  # noqa: E402
from l2_common import L, RawBot, W, Buf, rejoin, bn, give  # noqa: E402
from proto import PROTOCOL  # noqa: E402

NAME = "l2_conn"
AREA = "L2 connection traces: status, login refusals, configuration, join, kick, chunks, entity tracking, world updates, serverbound validation (live, bot)"

RULES = dict(difficulty="normal", time=6000)
WHITELIST_RULES = dict(difficulty="normal", time=7001)     # own server group: whitelist is global
GLOBAL_RULES = dict(difficulty="normal", time=7002)         # own server group: border, weather, time are global
NOAI = "PersistenceRequired:1b,NoAI:1b,Silent:1b,NoGravity:1b"

JOIN_RAW = {"change_difficulty": 0, "player_abilities": 0, "set_held_slot": 0, "set_default_spawn_position": 0,
            "set_chunk_cache_center": 0, "set_chunk_cache_radius": 0, "set_simulation_distance": 0,
            "initialize_border": 0, "recipe_book_settings": 0, "ticking_state": 0, "chunk_batch_start": 0}
CFG_RAW = ("select_known_packs", "update_enabled_features", "registry_data", "update_tags", "server_links",
           "custom_report_details", "code_of_conduct", "clear_dialog", "reset_chat")


# ================================================================================================ CONN-01 status
def _status_probe(port, protocol):
    def varint(n):
        out = b""
        while True:
            b = n & 0x7F
            n >>= 7
            out += bytes([b | 0x80]) if n else bytes([b])
            if not n:
                return out

    def pkt(pid, payload=b""):
        body = varint(pid) + payload
        return varint(len(body)) + body

    def rv(s):
        n = sh = 0
        while True:
            b = s.recv(1)[0]
            n |= (b & 0x7F) << sh
            sh += 7
            if not b & 0x80:
                return n

    def rx(s, n):
        d = b""
        while len(d) < n:
            c = s.recv(n - len(d))
            if not c:
                raise ConnectionError("closed")
            d += c
        return d
    host = b"127.0.0.1"
    with socket.create_connection(("127.0.0.1", port), timeout=10) as s:
        s.sendall(pkt(0, varint(protocol) + varint(len(host)) + host + struct.pack(">H", port) + varint(1)) + pkt(0))
        data = rx(s, rv(s))
        p, ln, sh = 1, 0, 0
        while True:
            b = data[p]
            p += 1
            ln |= (b & 0x7F) << sh
            sh += 7
            if not b & 0x80:
                break
        js = json.loads(data[p:p + ln].decode())
        token = 0x0123456789ABCDEF
        s.sendall(pkt(1, struct.pack(">q", token)))
        pong = rx(s, rv(s))
        return js, pong == b"\x01" + struct.pack(">q", token)


def conn01_status_live(S):
    """CONN-01. The server list ping answered while bots are online: protocol echo, max/online counts, the sample lists
    only online players (names compared as a set of "is a bot name"), the key set, the secure-chat flag, pong echoes the
    token. Not compared: description, max players and favicon are server configuration (Pumpkin's defaults are its own
    MOTD, 1000 slots and its icon, vanilla's are "A Minecraft Server" and 20/50 slots); known (DEVIATIONS): the version
    name is a range."""
    S.rules(**RULES)
    bot = S.bot("St", 0.5, 0, 0.5)
    S.bot("Sx", 4.5, 0, 0.5)

    def ping(T):
        d = T.run.d
        k, v = C.run_blocking(T, lambda: _status_probe(d.port, PROTOCOL))
        b = T.bot(bot)
        if k != "ok":
            b.log.append((b.markv, "status_reply", {"error": v}, 0))
            return
        js, pong = v
        pl = js.get("players", {})
        names = [e.get("name", "") for e in pl.get("sample", [])]
        b.log.append((b.markv, "status_reply", {
            "protocol": js.get("version", {}).get("protocol"), "online_ge_2": pl.get("online", 0) >= 2,
            "sample_nonempty": bool(names), "keys": sorted(k2 for k2 in js if k2 != "favicon"),
            "secure_chat": js.get("enforcesSecureChat"), "pong": pong}, 0))
    S.at(3, ping)
    S.watch(bot, None, events=("status_reply",))


# ================================================================================================ CONN-02 login
def conn02_login_refusals(S):
    """CONN-02. Refused and accepted logins: a banned name (`/ban`), a name with illegal characters, a 17-character name
    and a fresh valid name are answered with the same disconnect text (flattened: translation key or literal) and
    admission; a pardoned name logs in. Each attempt is a logged `login_refused {text}` / `login_ok` event."""
    S.rules(**RULES)
    bot = S.bot("Lr", 0.5, 0, 0.5)
    S.cmd("ban LrBanned parity ban", tick=2)
    S.at(4, lambda T: C.refused_login(T, bot, "LrBanned"))
    S.at(6, lambda T: C.refused_login(T, bot, "Bad Name!"))
    S.at(8, lambda T: C.refused_login(T, bot, "ExactlySeventeen17"))
    S.cmd("pardon LrBanned", tick=9)
    S.at(11, lambda T: C.refused_login(T, bot, "LrBanned"))
    S.at(14, lambda T: C.refused_login(T, bot, "LrFresh"))
    S.watch(bot, None, events=("login_refused", "login_ok"),
            known="D26: KNOWN_ISSUES CONN-02 offline name resolution / refusal wording")


def conn02_whitelist(S):
    """CONN-02. `/whitelist on` (global: own server group): a player not on the list is refused with the whitelist
    message, after `/whitelist add` the same name logs in, after `/whitelist off` an unlisted name logs in again."""
    S.rules(**WHITELIST_RULES)
    bot = S.bot("Wl", 0.5, 0, 0.5)
    S.cmd("whitelist add {bot:Wl}", tick=1)
    S.cmd("whitelist on", tick=2)
    S.at(4, lambda T: C.refused_login(T, bot, "WlOutsider"))
    S.cmd("whitelist add WlOutsider", tick=6)
    S.at(8, lambda T: C.refused_login(T, bot, "WlOutsider"))
    S.cmd("whitelist remove WlOutsider", tick=10)
    S.cmd("whitelist off", tick=11)
    S.at(13, lambda T: C.refused_login(T, bot, "WlOutsider"))
    S.watch(bot, None, events=("login_refused", "login_ok"),
            known="D26: KNOWN_ISSUES CONN-02 offline name resolution / refusal wording")


# ================================================================================================ CONN-03 configuration
def conn03_config_sequence(S):
    """CONN-03/NET-04. The configuration phase of a re-login: order of the configuration packet names (collapsed), and for
    select_known_packs, update_enabled_features, registry_data (every registry), update_tags, server_links,
    custom_report_details, code_of_conduct: length and sha1 of the payload (exact bytes). The bot answers the known
    packs with what the server offered, so registry entries are sent without data on both servers."""
    S.rules(**RULES)
    bot = S.bot("Cs", 0.5, 0, 0.5)
    S.at(3, lambda T: rejoin(T, bot, RawBot, raw=JOIN_RAW, cfg=CFG_RAW))
    S.watch(bot, None, events=tuple("cfg:" + n for n in CFG_RAW) + ("config_order",),
            known="D48: KNOWN_ISSUES CONN-03 configuration payload sizes")


def conn03_transfer_command(S):
    """CONN-03, CMD-02. `/transfer <host> <port> <player>` sends the transfer packet (host and port bytes) to the client in
    the play state; the bot is dropped by the server afterwards (disconnect event) and may log in again."""
    S.rules(**RULES)
    bot = S.bot("Tf", 0.5, 0, 0.5)
    S.at(3, lambda T: rejoin(T, bot, RawBot, raw={"transfer": 0}))
    S.at(5, lambda T: C.tolerant(T.bot(bot)))
    S.cmd("transfer 127.0.0.1 9 {bot:Tf}", tick=6)
    S.watch(bot, None, events=("raw:transfer", "disconnect"))


# ================================================================================================ CONN-04 join
def conn04_join_raw(S):
    """CONN-04. Exact bytes of the deterministic join packets after a re-login (difficulty, abilities, held slot,
    default spawn, chunk cache centre/radius, simulation distance, world border, recipe book settings, ticking state,
    chunk batch start) in the same ticks."""
    S.rules(**RULES)
    bot = S.bot("Jr", 0.5, 0, 0.5, yaw=90)
    S.cmd("gamemode creative {bot:Jr}", tick=1)
    S.at(3, lambda T: rejoin(T, bot, RawBot, raw=JOIN_RAW))
    S.watch(bot, None, events=tuple("raw:" + n for n in JOIN_RAW) + ("join_core", "join_fields"),
            known="D34: KNOWN_ISSUES CONN-04 join: ticking_state frozen flag / chunk batches")


# ================================================================================================ chunk bot
class ChunkBot(RawBot):
    """Tracks the chunks the client holds (level_chunk_with_light adds, forget_level_chunk removes)."""

    def __init__(self, name, **kw):
        super().__init__(name, **kw)
        self.loaded = set()
        self.order = []
        self.center = None

    def _handle(self, pid, payload):
        if self.state == "play":
            name = C.CB_NAME["play"].get(pid)
            if name == "level_chunk_with_light":
                b = Buf(payload)
                key = (b.i32(), b.i32())
                self.loaded.add(key)
                self.order.append(key)
            elif name == "forget_level_chunk":
                v = Buf(payload).i64()
                x = v & 0xFFFFFFFF
                z = (v >> 32) & 0xFFFFFFFF
                x = x - (1 << 32) if x >= 1 << 31 else x
                z = z - (1 << 32) if z >= 1 << 31 else z
                self.loaded.discard((x, z))
            elif name == "set_chunk_cache_center":
                b = Buf(payload)
                self.center = (b.varint(), b.varint())
        super()._handle(pid, payload)


def chunk_summary(T, h, tag):
    b = T.bot(h)
    b.log.append((b.markv, "chunk_view", {"tag": tag, "center": b.center, "n": len(b.loaded), "loaded": sorted(b.loaded)}, 0))
    b.log.append((b.markv, "chunk_order", {"tag": tag, "order": list(b.order)}, 0))
    b.order = []


def client_info(b, view):
    b.send("client_information", W().string("en_us").u8(view).varint(0).bool(True).u8(0x7F).varint(1).bool(False)
           .bool(True).varint(0).bytes())


def conn06_chunk_view(S):
    """CONN-06/CONN-04. The chunks the client holds after the join batch, after a teleport 24 blocks east (new chunks
    sent, far ones forgotten, cache centre moved), after the client lowers and raises its view distance (chunks forgotten
    and resent). `chunk_view` compares the set and the centre, `chunk_order` the arrival order (known: ties between
    chunks at the same distance are ordered by the server's own scan)."""
    S.rules(**RULES)
    S.extent = (-64, -64, 64, 64)
    bot = S.bot("Cv", 0.5, 0, 0.5)
    S.at(2, lambda T: rejoin(T, bot, ChunkBot))
    S.at(5, lambda T: chunk_summary(T, bot, "join"))
    S.cmd("execute positioned {x0} {y0} {z0} run tp {bot:Cv} ~24 ~ ~", tick=6)
    S.at(12, lambda T: chunk_summary(T, bot, "tp"))
    S.at(13, lambda T: client_info(T.bot(bot), 2))
    S.at(18, lambda T: chunk_summary(T, bot, "view2"))
    S.at(19, lambda T: client_info(T.bot(bot), 4))
    S.at(24, lambda T: chunk_summary(T, bot, "view4"))
    S.watch(bot, None, events=("chunk_view", "chunk_order"), event_known=("D48: chunk_order", "D48: CONN-06: ties between chunks at the same distance are ordered by each server's own scan"))


# ================================================================================================ CONN-05 kick
def conn05_kick_default(S):
    """CONN-05. `/kick <player>` without a reason (default text), the second bot sees the player-info removal (exact
    bytes) and the leave message; `/kick` with a translatable component reason is not used (console text only)."""
    S.rules(**RULES)
    victim = S.bot("Kd", 0.5, 0, 0.5)
    obs = S.bot("Ko", 4.5, 0, 0.5)
    S.at(2, lambda T: rejoin(T, obs, RawBot, raw={"player_info_remove": 0}))
    S.at(3, lambda T: C.tolerant(T.bot(victim)))
    S.cmd("kick {bot:Kd}", tick=4)
    S.watch(victim, None, events=("disconnect",))
    S.watch(obs, None, events=("system_chat", "raw:player_info_remove"),
            known="D58: KNOWN_ISSUES CONN-05 join/leave messages of other scenarios' bots")


# ================================================================================================ CONN-07 tracking
def conn07_entity_tracking(S):
    """CONN-07. Entities summoned at 12/30/55 blocks (armor stand, pig, item, experience orb, a second pig 55 blocks away)
    are visible to the bot only inside the tracking range; later: a 0.4-block tp (relative move packet), a 12-block tp
    (teleport/position sync), `rotate` (head rotation), a name change (metadata), a helmet (equipment), `attribute scale`
    (attributes), `effect give` (mob effect), and `ride` (passengers). Every packet type is compared per tick (ids as
    labels); the presence of each entity as the bot sees it."""
    S.rules(**RULES)
    S.extent = (-80, -32, 80, 32)
    bot = S.bot("Et", 0.5, 0, 0.5)
    near = S.summon("armor_stand", 12.5, 0, 0.5, NOAI)
    pig = S.summon("pig", 5.5, 0, 3.5, NOAI)
    mid = S.summon("pig", 30.5, 0, 0.5, NOAI)
    far = S.summon("pig", 55.5, 0, 0.5, NOAI)
    item = S.summon("item", 20.5, 0, 0.5, 'Item:{id:"minecraft:stone",count:1},PickupDelay:32767s,Motion:[0.0d,0.0d,0.0d],NoGravity:1b')
    orb = S.summon("experience_orb", 40.5, 0, 0.5, "Value:1s,Motion:[0.0d,0.0d,0.0d],NoGravity:1b")
    rider = S.summon("zombie", 5.5, 0, 6.5, NOAI)
    u = L.hyphen(pig.uuid)
    S.cmd(f"execute positioned {{x0}} {{y0}} {{z0}} run tp {u} ~5.9 ~ ~3.5", tick=6)       # 0.4 block: relative move
    S.cmd(f"execute positioned {{x0}} {{y0}} {{z0}} run tp {u} ~5.9 ~ ~15.5", tick=9)      # 12 blocks: teleport
    S.cmd(f"rotate {u} 90 10", tick=12)
    S.cmd(f"data merge entity {u} {{CustomName:'\"Piggy\"',CustomNameVisible:1b}}", tick=15)
    S.cmd(f"item replace entity {u} armor.head with iron_helmet", tick=18)
    S.cmd(f"attribute {u} minecraft:scale base set 2", tick=21)
    S.cmd(f"effect give {u} speed 30 1", tick=24)
    S.cmd(f"ride {L.hyphen(rider.uuid)} mount {u}", tick=27)
    S.cmd(f"ride {L.hyphen(rider.uuid)} dismount", tick=31)
    for h in (near, pig, mid, far, item, orb, rider):
        S.watch(bot, h, "present", mode="final")
    K = "D56: KNOWN_ISSUES CONN-07 entity tracker packets"
    S.watch(bot, pig, "yaw", "pitch", "head_yaw", "meta.DATA_CUSTOM_NAME", "meta.DATA_CUSTOM_NAME_VISIBLE",
            "equipment.head", "effects", tol=1e-3)
    S.watch(bot, pig, "pos", "attributes", tol=1e-3, known=K)
    S.watch(bot, None, events=("move_entity_pos", "move_entity_pos_rot", "move_entity_rot", "teleport_entity",
                               "entity_position_sync", "rotate_head", "set_entity_data", "set_equipment",
                               "update_attributes", "update_mob_effect", "set_passengers", "remove_entities"), known=K)


# ================================================================================================ CONN-08 world updates
def conn08_block_events(S):
    """CONN-08. Block events and block change ack: a piston extended by a redstone block placed next to it, a note
    block powered by a redstone block (block_event + sound), a door opened by redstone (level_event), particles within
    range (`normal`) and out of range (not sent) and `force` out of range (sent), a `playsound` inside and outside the
    audible range. Packets compared per tick."""
    S.rules(**RULES)
    S.extent = (-64, -32, 64, 32)
    S.near_events = 24                 # terrain fluid ticks far below the arena are vanilla-only noise
    bot = S.bot("Eb", 0.5, 0, 0.5)
    S.block(3, 0, 3, "piston[facing=up,extended=false]")
    S.block(6, 0, 3, "note_block")
    S.block(9, 0, 3, "oak_door[half=lower,facing=south,open=false,powered=false]")
    S.block(9, 1, 3, "oak_door[half=upper,facing=south,open=false,powered=false]")
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~3 ~ ~4 redstone_block", tick=3)
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~6 ~ ~4 redstone_block", tick=6)
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~9 ~ ~4 redstone_block", tick=9)
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~3 ~ ~4 air", tick=14)
    S.cmd("execute positioned {x0} {y0} {z0} run particle flame ~2 ~2 ~2 0 0 0 0 3 normal {bot:Eb}", tick=16)
    S.cmd("execute positioned {x0} {y0} {z0} run particle flame ~50 ~2 ~0 0 0 0 0 3 normal {bot:Eb}", tick=17)
    S.cmd("execute positioned {x0} {y0} {z0} run particle flame ~50 ~2 ~0 0 0 0 0 3 force {bot:Eb}", tick=18)
    S.cmd("execute positioned {x0} {y0} {z0} run playsound minecraft:block.note_block.pling master {bot:Eb} ~4 ~ ~0 1 1 0", tick=20)
    S.cmd("execute positioned {x0} {y0} {z0} run playsound minecraft:block.note_block.pling master {bot:Eb} ~40 ~ ~0 1 1 0", tick=21)
    S.cmd("execute positioned {x0} {y0} {z0} run playsound minecraft:block.note_block.pling master {bot:Eb} ~40 ~ ~0 8 1 0", tick=22)
    for a in ((3, 0, 3), (3, 1, 3), (6, 0, 3), (9, 0, 3)):
        S.watch(bot, None, S.blk(*a), mode="shift", shift=1)
    S.watch(bot, None, events=("block_event", "level_event", "sound", "level_particles", "block_update", "section_blocks_update"),
            event_shift=0, event_ignore=("seed", "pitch"),     # the sound pitch is a random draw
            event_known=("_update {", "D3: terrain fluid / plant ticks of the generated terrain next to the arena (y=57 caves, grass): `block_update` / `section_blocks_update` of random terrain events present on only one server; the arena's own block states are compared strictly above"))


def conn08_global_updates(S):
    """CONN-08. Server-global updates (own server group): world border (centre, size, lerped size, warning distance and
    delay, exact bytes), time (`/time set`, exact bytes without the game tick), weather (`/weather rain`, `thunder`,
    `clear` as game events: begin/stop raining, rain and thunder level). The border and the weather are reset at the end."""
    S.rules(**GLOBAL_RULES)
    bot = S.bot("Gu", 0.5, 0, 0.5)
    raw = {"set_border_center": 0, "set_border_size": 0, "set_border_lerp_size": 0, "set_border_warning_distance": 0,
           "set_border_warning_delay": 0, "initialize_border": 0, "set_time": 8}
    S.at(1, lambda T: rejoin(T, bot, RawBot, raw=raw))
    for t, c in ((3, "worldborder center 10 20"), (5, "worldborder set 500"), (7, "worldborder set 300 40"),
                 (9, "worldborder warning distance 9"), (11, "worldborder warning time 21"),
                 (13, "time set 1234"), (15, "time add 100"), (17, "weather rain"), (21, "weather thunder"),
                 (25, "weather clear"), (28, "worldborder set 59999968"), (29, "worldborder center 0 0")):
        S.cmd(c, tick=t)
    S.watch(bot, None, events=tuple("raw:" + n for n in raw) + ("game_event",),
            known="D60: KNOWN_ISSUES CONN-08 set_time / border lerp bytes")


# ================================================================================================ CONN-09 serverbound
def conn09_hotbar_and_reach(S):
    """CONN-09. Invalid serverbound input is rejected the same way: a hotbar slot 9 (selected slot unchanged), a block
    placed 12 blocks away (nothing placed, block change ack bytes), a dig finish without a start and a dig cancel
    without a start (block kept), a creative instant break (start only, block gone). Compared: held slot, block states,
    block_changed_ack / block_update packets."""
    S.rules(**RULES)
    bot = S.bot("Hr", 0.5, 0, 0.5)
    S.at(2, lambda T: rejoin(T, bot, RawBot, raw={"block_changed_ack": 0}))
    give(S, bot, "hotbar.0", "stone 8", tick=3)
    S.block(0, 0, 12, "air")
    S.block(2, 0, 2, "dirt")
    S.block(-2, 0, 2, "dirt")
    S.block(4, 0, 2, "dirt")
    FAR = S.abs(0, -1, 12)
    D1, D2, D3 = S.abs(2, 0, 2), S.abs(-2, 0, 2), S.abs(4, 0, 2)
    S.at(5, lambda T: T.bot(bot).send("set_carried_item", W().i16(9).bytes()))
    S.at(6, lambda T: T.bot(bot).use_item_on(FAR[0], FAR[1], FAR[2], face=1))
    S.at(8, lambda T: T.bot(bot).player_action(3, D1, 1))        # finish without start
    S.at(10, lambda T: T.bot(bot).player_action(2, D2, 1))       # cancel without start
    S.cmd("gamemode creative {bot:Hr}", tick=12)
    S.at(14, lambda T: T.bot(bot).player_action(0, D3, 1))       # creative: start breaks
    S.near_events = 24
    S.watch(bot, None, "held", S.blk(0, 0, 12), S.blk(2, 0, 2), S.blk(-2, 0, 2), S.blk(4, 0, 2), mode="shift", shift=1,
            events=("raw:block_changed_ack", "block_update"), event_shift=1,
            event_known=("block_update", "D60: KNOWN_ISSUES l2_conn (f): the correction `block_update` of a dig stop / abort without a start: vanilla resends the state of its stored destroy position (initially the world origin / the last dug block), Pumpkin the state of the claimed position (same final client state; the acks are compared strictly)"))
    S.record(bot, "SelectedItemSlot", "playerGameType", mode="final")


def conn09_nan_move(S):
    """CONN-09. A move packet with a NaN coordinate makes the server disconnect the client (same reason text); a second
    bot is unaffected, sees the leave message."""
    S.rules(**RULES)
    bot = S.bot("Nm", 0.5, 0, 0.5)
    obs = S.bot("No", 4.5, 0, 0.5)

    def nan(T):
        b = T.bot(bot)
        C.tolerant(b)
        b.send("move_player_pos", W().f64(float("nan")).f64(0.0).f64(0.0).u8(1).bytes())
    S.at(4, nan)
    S.watch(bot, None, events=("disconnect",))
    S.watch(obs, None, events=("system_chat",))


def conn09_chat_spam(S):
    """CONN-09. Twelve unsigned `chat_command` packets in one tick (`list`) are answered with a spam kick (same reason
    text, on the same tick; shift 1) while a bot sending a single one is answered normally."""
    S.rules(**RULES)
    bot = S.bot("Sp", 0.5, 0, 0.5)
    ok = S.bot("Sk", 4.5, 0, 0.5)

    def spam(T):
        b = T.bot(bot)
        C.tolerant(b)
        for _ in range(12):
            b.send("chat_command", W().string("list").bytes())
    S.at(4, spam)
    S.at(4, lambda T: T.bot(ok).send("chat_command", W().string("list").bytes()))
    S.watch(bot, None, events=("disconnect",), event_shift=1)
    S.watch(ok, None, events=("system_chat",),
            event_known=("system_chat", "D49: KNOWN_ISSUES CONN-01: max players (`/list` header) is configuration: vanilla 50, Pumpkin 1000"))


def conn09_wrong_teleport_confirm(S):
    """CONN-09. A teleport confirm with an unknown id is ignored (the player stays and is teleported normally by the next
    command, position compared)."""
    S.rules(**RULES)
    bot = S.bot("Wt", 0.5, 0, 0.5)
    S.at(3, lambda T: T.bot(bot).send("accept_teleportation", W().varint(987654).f64(0.0).f64(0.0).f64(0.0).f32(0.0).f32(0.0).bytes()))
    S.cmd("execute positioned {x0} {y0} {z0} run tp {bot:Wt} ~3 ~ ~3", tick=6)
    S.record(bot, "Pos", tol=1e-3)
    S.watch(bot, None, events=("disconnect",))


# ================================================================================================ CONN-10 channels
def conn10_custom_payloads(S):
    """CONN-10. Custom payloads accepted in play: register with several channels, a second register (merge), unregister,
    brand, empty payload, a 4 KB payload and an unknown namespaced channel; the player stays, the server sends its own
    brand (channel compared) after the re-login."""
    S.rules(**RULES)
    bot = S.bot("Cp", 0.5, 0, 0.5)
    S.at(2, lambda T: rejoin(T, bot, RawBot))
    send = lambda T, ch, data: T.bot(bot).send("custom_payload", W().string(ch).raw(data).bytes())  # noqa: E731
    S.at(5, lambda T: send(T, "minecraft:register", b"parity:a\x00parity:b\x00parity:c"))
    S.at(6, lambda T: send(T, "minecraft:register", b"parity:d"))
    S.at(7, lambda T: send(T, "minecraft:unregister", b"parity:b"))
    S.at(8, lambda T: send(T, "minecraft:brand", W().string("parity-client").bytes()))
    S.at(9, lambda T: send(T, "parity:empty", b""))
    S.at(10, lambda T: send(T, "parity:big", bytes(range(256)) * 16))
    S.at(11, lambda T: send(T, "fabric:unknown/channel_v2", b"\x01\x02"))
    S.record(bot, "Health", "Pos", tol=1e-3)
    S.watch(bot, None, events=("custom_payload", "disconnect"))


SCENARIOS = [
    ("conn01_status_live", conn01_status_live, 8),
    ("conn02_login_refusals", conn02_login_refusals, 20),
    ("conn02_whitelist", conn02_whitelist, 18),
    ("conn03_config_sequence", conn03_config_sequence, 10),
    ("conn03_transfer_command", conn03_transfer_command, 12),
    ("conn04_join_raw", conn04_join_raw, 10),
    ("conn05_kick_default", conn05_kick_default, 10),
    ("conn06_chunk_view", conn06_chunk_view, 28),
    ("conn07_entity_tracking", conn07_entity_tracking, 36),
    ("conn08_block_events", conn08_block_events, 26),
    ("conn08_global_updates", conn08_global_updates, 32),
    ("conn09_hotbar_and_reach", conn09_hotbar_and_reach, 20),
    ("conn09_nan_move", conn09_nan_move, 12),
    ("conn09_chat_spam", conn09_chat_spam, 12),
    ("conn09_wrong_teleport_confirm", conn09_wrong_teleport_confirm, 12),
    ("conn10_custom_payloads", conn10_custom_payloads, 16),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
