"""Server operations smoke/exact corpus: the same script against a real vanilla 26.3 dedicated server and a real
`pumpkin` binary (both headless, stdin console, offline mode, same seed), without a player.

Probes (one check = one comparable value, normalised; every check is listed with its row in CHECKS below):
  * status (server list ping, modern): handshake -> status JSON (version, players, description), ping/pong echo;
    status with an unknown protocol number; legacy (0xFE 0x01) ping.
  * query (GameSpy4 UDP): handshake challenge, basic stat, full stat key set and values.
  * MSMP (Minecraft server management protocol, JSON-RPC over a websocket): rpc.discover method set, server/status,
    allowlist/operators/bans/ip_bans add/list/remove, serversettings, gamerules.
  * console commands with feedback text (whitelist/op/deop/ban/ban-ip/pardon/banlist/list/seed/difficulty/forceload/
    time/weather/worldborder/scoreboard/version), and the JSON files they write (ops/whitelist/banned-*).
  * restart round trip: state set by commands, `save-all flush`, `stop`, restart, the same state queried again;
    `level.dat` top-level key set.

Run: `python3 tools/parity/parity.py server_ops` (env `SOPS_ONLY=<prefix,..>` limits the printed checks,
`SOPS_SHOW_ALL=1` prints every check with both values). Pumpkin binary: `PUMPKIN_BIN` (default
`target/parity/pumpkin`, build with `tools/parity/cargo_locked.sh build --profile parity -p pumpkin`).
Vanilla results are cached by (jar, harness source); `--fresh` reruns vanilla.
Clean console lines: vanilla `[hh:mm:ss] [Server thread/INFO]: text`, Pumpkin `[..] text` -> `text`.
"""
import base64
import gzip
import json
import os
import re
import socket
import struct
import sys
import time
from pathlib import Path

NAME = "server_ops"
AREA = "server lifecycle, status/query/MSMP interfaces, operator/allowlist/ban commands, restart persistence"

SEED = 424242
MOTD = "Parity ops server"
MAX_PLAYERS = 17
SECRET = "ParityOpsSecret0123456789abcdefABCDEFxyz"   # 40 alphanumeric characters (MSMP rule)
# Names resolved offline (both servers run online-mode=false): offline UUID = UUID v3 of "OfflinePlayer:<name>".
NAMES = ["Alice", "Bob", "Carol"]
# Vanilla resolves player names through the Mojang profile API even in offline mode; point authlib's service discovery
# at a closed local port so every lookup fails fast and the offline fallback is used (deterministic, no outside requests).
NO_MOJANG_API = ["-Dminecraft.api.discovery.host=http://127.0.0.1:9"]


# ----------------------------------------------------------------------------------------------- wire helpers
def varint(n):
    n &= 0xFFFFFFFF
    out = b""
    while True:
        b = n & 0x7F
        n >>= 7
        if n:
            out += bytes([b | 0x80])
        else:
            return out + bytes([b])


def read_varint(sock):
    n = shift = 0
    while True:
        b = sock.recv(1)
        if not b:
            raise EOFError("connection closed")
        n |= (b[0] & 0x7F) << shift
        shift += 7
        if not b[0] & 0x80:
            return n


def recv_exact(sock, n):
    buf = b""
    while len(buf) < n:
        part = sock.recv(n - len(buf))
        if not part:
            raise EOFError("connection closed")
        buf += part
    return buf


def packet(pid, payload=b""):
    body = varint(pid) + payload
    return varint(len(body)) + body


def mc_string(s):
    b = s.encode()
    return varint(len(b)) + b


def handshake(port, protocol, intent=1):
    return packet(0, varint(protocol) + mc_string("127.0.0.1") + struct.pack(">H", port) + varint(intent))


def status(port, protocol):
    """Return (status json dict, pong payload ok?)"""
    with socket.create_connection(("127.0.0.1", port), timeout=10) as s:
        s.sendall(handshake(port, protocol) + packet(0))
        n = read_varint(s)
        data = recv_exact(s, n)
        # packet id varint 0, then string
        p = 1
        ln = 0
        shift = 0
        while True:
            b = data[p]
            p += 1
            ln |= (b & 0x7F) << shift
            shift += 7
            if not b & 0x80:
                break
        js = json.loads(data[p:p + ln].decode())
        token = 0x1234_5678_9ABC_DEF0
        s.sendall(packet(1, struct.pack(">q", token)))
        n = read_varint(s)
        pong = recv_exact(s, n)
        return js, pong == b"\x01" + struct.pack(">q", token)


def legacy_ping(port):
    """1.6 style legacy ping (0xFE 0x01 0xFA MC|PingHost). Returns the decoded kick string or an error tag."""
    host = "127.0.0.1".encode("utf-16-be")
    ch = "MC|PingHost".encode("utf-16-be")
    rest = bytes([74]) + struct.pack(">h", len("127.0.0.1")) + host + struct.pack(">i", port)
    msg = b"\xfe\x01\xfa" + struct.pack(">h", len("MC|PingHost")) + ch + struct.pack(">h", len(rest)) + rest
    try:
        with socket.create_connection(("127.0.0.1", port), timeout=5) as s:
            s.sendall(msg)
            head = recv_exact(s, 3)
            if head[0] != 0xFF:
                return f"<not a kick packet: {head.hex()}>"
            n = struct.unpack(">h", head[1:3])[0]
            return recv_exact(s, 2 * n).decode("utf-16-be")
    except Exception as e:  # noqa: BLE001 - the error class is the observable result
        return f"<{type(e).__name__}>"


def query(port):
    """GameSpy4 query: returns dict with basic stat fields and full stat K/V + players, or {'error': ...}."""
    out = {}
    try:
        with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as s:
            s.settimeout(5)
            sid = 0x01020304 & 0x0F0F0F0F
            s.sendto(b"\xfe\xfd\x09" + struct.pack(">i", sid), ("127.0.0.1", port))
            d, _ = s.recvfrom(2048)
            out["handshake_type"] = d[0]
            out["handshake_sid"] = struct.unpack(">i", d[1:5])[0] == sid
            token = int(d[5:].split(b"\0")[0])
            s.sendto(b"\xfe\xfd\x00" + struct.pack(">i", sid) + struct.pack(">i", token), ("127.0.0.1", port))
            d, _ = s.recvfrom(4096)
            fields = d[5:].split(b"\0")
            # motd, gametype, map, numplayers, maxplayers, then hostport (LE short) + hostip
            out["basic"] = [f.decode("latin-1") for f in fields[:5]]
            tail = b"\0".join(fields[5:])
            out["basic_port"] = struct.unpack("<H", tail[:2])[0]
            out["basic_ip"] = tail[2:].split(b"\0")[0].decode()
            s.sendto(b"\xfe\xfd\x00" + struct.pack(">i", sid) + struct.pack(">i", token) + b"\0\0\0\0", ("127.0.0.1", port))
            d, _ = s.recvfrom(8192)
            body = d[5:]
            out["full_padding"] = body[:11].hex()
            kv_part, _, players_part = body[11:].partition(b"\0\0\x01player_\0\0")
            items = kv_part.split(b"\0")
            kv = {}
            for i in range(0, len(items) - 1, 2):
                kv[items[i].decode("latin-1")] = items[i + 1].decode("latin-1")
            out["full"] = kv
            out["players"] = [p.decode() for p in players_part.split(b"\0") if p]
    except Exception as e:  # noqa: BLE001
        out["error"] = type(e).__name__
    return out


class Ws:
    """Minimal RFC 6455 client (text frames, client masking) for MSMP."""

    def __init__(self, port, secret):
        self.s = socket.create_connection(("127.0.0.1", port), timeout=10)
        key = base64.b64encode(os.urandom(16)).decode()
        self.s.sendall((f"GET / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n"
                        f"Sec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\nAuthorization: Bearer {secret}\r\n\r\n").encode())
        head = b""
        while b"\r\n\r\n" not in head:
            c = self.s.recv(1)
            if not c:
                raise EOFError("handshake closed")
            head += c
        self.status_line = head.split(b"\r\n")[0].decode()
        if " 101 " not in self.status_line:
            raise ConnectionError(self.status_line)
        self.next_id = 1
        self.notifications = []

    def send(self, text):
        data = text.encode()
        mask = os.urandom(4)
        hdr = bytes([0x81])
        n = len(data)
        if n < 126:
            hdr += bytes([0x80 | n])
        elif n < 65536:
            hdr += bytes([0x80 | 126]) + struct.pack(">H", n)
        else:
            hdr += bytes([0x80 | 127]) + struct.pack(">Q", n)
        self.s.sendall(hdr + mask + bytes(b ^ mask[i % 4] for i, b in enumerate(data)))

    def recv(self):
        msg = b""
        while True:
            h = recv_exact(self.s, 2)
            op, n = h[0] & 0x0F, h[1] & 0x7F
            if n == 126:
                n = struct.unpack(">H", recv_exact(self.s, 2))[0]
            elif n == 127:
                n = struct.unpack(">Q", recv_exact(self.s, 8))[0]
            if h[1] & 0x80:
                recv_exact(self.s, 4)
            payload = recv_exact(self.s, n)
            if op == 9:   # ping -> pong
                continue
            msg += payload
            if h[0] & 0x80:
                return msg.decode()

    def call(self, method, params=None):
        rid = self.next_id
        self.next_id += 1
        req = {"jsonrpc": "2.0", "id": rid, "method": method}
        if params is not None:
            req["params"] = params
        self.send(json.dumps(req))
        end = time.time() + 10
        while time.time() < end:
            r = json.loads(self.recv())
            if r.get("id") == rid:
                return r
            self.notifications.append(r.get("method"))
        raise TimeoutError(method)

    def close(self):
        try:
            self.s.close()
        except OSError:
            pass


# ----------------------------------------------------------------------------------------------- normalisation
PREFIX = re.compile(r"^\[[^\]]*\] \[[^\]]*\]: |^\S*\s*\[?[0-9:T.\-+Z]*\]?\s*(INFO|WARN|ERROR)\s+[\w:]+:?\s*|^\x1b\[[0-9;]*m")
ANSI = re.compile(r"\x1b\[[0-9;]*m")


def clean(line):
    line = ANSI.sub("", line.rstrip("\n"))
    m = re.match(r"^\[\d\d:\d\d:\d\d\] \[[^\]]*\]: (.*)$", line)     # vanilla
    if m:
        return m.group(1)
    m = re.match(r"^\[?[0-9T:\-.+Z ]+\]?\s*\[?(INFO|WARN|ERROR|DEBUG)\]?\s*(?:[\w:]+:\s)?(.*)$", line)   # pumpkin
    if m:
        return m.group(2)
    return line.strip()


def norm_json_file(path, kind):
    """ops/whitelist/banned-* file -> sorted canonical rows (dates replaced)."""
    if not path.exists():
        return "<missing>"
    try:
        rows = json.loads(path.read_text() or "[]")
    except json.JSONDecodeError as e:
        return f"<bad json: {e}>"
    out = []
    for r in rows:
        r = dict(r)
        for k in ("created", "expires"):
            if k in r and r[k] != "forever":
                r[k] = "<date>"
        out.append(json.dumps(r, sort_keys=True))
    return sorted(out)


# ----------------------------------------------------------------------------------------------- script
def console_script():
    """(check name, command) pairs run on the live console; feedback text is compared."""
    s = [
        ("cmd_version", "version"),
        ("cmd_seed", "seed"),
        ("cmd_list_empty", "list"),
        ("cmd_list_uuids", "list uuids"),
        ("cmd_difficulty_query", "difficulty"),
        ("cmd_difficulty_set", "difficulty hard"),
        ("cmd_difficulty_same", "difficulty hard"),
        ("cmd_whitelist_list_empty", "whitelist list"),
        ("cmd_whitelist_add", "whitelist add Alice"),
        ("cmd_whitelist_add_again", "whitelist add Alice"),
        ("cmd_whitelist_add2", "whitelist add Bob"),
        ("cmd_whitelist_list", "whitelist list"),
        ("cmd_whitelist_remove", "whitelist remove Bob"),
        ("cmd_whitelist_remove_missing", "whitelist remove Bob"),
        ("cmd_whitelist_on", "whitelist on"),
        ("cmd_whitelist_on_again", "whitelist on"),
        ("cmd_whitelist_off", "whitelist off"),
        ("cmd_whitelist_reload", "whitelist reload"),
        ("cmd_op", "op Alice"),
        ("cmd_op_again", "op Alice"),
        ("cmd_op2", "op Carol"),
        ("cmd_deop", "deop Carol"),
        ("cmd_deop_missing", "deop Carol"),
        ("cmd_ban", "ban Bob Griefing"),
        ("cmd_ban_again", "ban Bob"),
        ("cmd_ban_noreason", "ban Carol"),
        ("cmd_banlist", "banlist"),
        ("cmd_banlist_players", "banlist players"),
        ("cmd_pardon", "pardon Carol"),
        ("cmd_pardon_missing", "pardon Carol"),
        ("cmd_banip", "ban-ip 10.1.2.3 Spam"),
        ("cmd_banip_again", "ban-ip 10.1.2.3"),
        ("cmd_banip_bad", "ban-ip not_an_ip"),
        ("cmd_banlist_ips", "banlist ips"),
        ("cmd_pardonip", "pardon-ip 10.1.2.3"),
        ("cmd_pardonip_missing", "pardon-ip 10.1.2.3"),
        ("cmd_pardonip_bad", "pardon-ip nope"),
        ("cmd_banip2", "ban-ip 10.9.9.9"),
        ("cmd_kick_missing", "kick Nobody"),
        ("cmd_forceload_add", "forceload add 0 0 31 31"),
        ("cmd_forceload_add_again", "forceload add 0 0"),
        ("cmd_forceload_query", "forceload query"),
        ("cmd_forceload_query_at", "forceload query 5 5"),
        ("cmd_forceload_query_not", "forceload query 100 100"),
        ("cmd_forceload_remove", "forceload remove 16 16"),
        ("cmd_forceload_query2", "forceload query"),
        ("cmd_gamerule_advance_time", "gamerule advance_time false"),
        ("cmd_gamerule_advance_weather", "gamerule advance_weather false"),
        ("cmd_time_set", "time set 1234"),
        ("cmd_time_query_daytime", "time query daytime"),
        ("cmd_time_add", "time add 100"),
        ("cmd_time_query_day", "time query day"),
        ("cmd_weather_rain", "weather rain 6000"),
        ("cmd_weather_thunder", "weather thunder"),
        ("cmd_weather_clear", "weather clear 12345"),
        ("cmd_worldborder_set", "worldborder set 2000"),
        ("cmd_worldborder_center", "worldborder center 10 20"),
        ("cmd_worldborder_damage", "worldborder damage amount 0.5"),
        ("cmd_worldborder_buffer", "worldborder damage buffer 7"),
        ("cmd_worldborder_warn", "worldborder warning distance 9"),
        ("cmd_worldborder_warn_time", "worldborder warning time 21"),
        ("cmd_worldborder_get", "worldborder get"),
        ("cmd_sb_add", "scoreboard objectives add ops dummy"),
        ("cmd_sb_set", "scoreboard players set #keep ops 77"),
        ("cmd_sb_add2", "scoreboard objectives add ops2 dummy \"Two\""),
        ("cmd_sb_display", "scoreboard objectives setdisplay sidebar ops"),
        ("cmd_team_add", "team add keepers"),
        ("cmd_team_join", "team join keepers #keep"),
        ("cmd_team_opt", "team modify keepers color red"),
        ("cmd_bossbar", "bossbar add parity:keep \"Keep\""),
        ("cmd_bossbar_max", "bossbar set parity:keep max 42"),
        ("cmd_setworldspawn", "setworldspawn 3 70 4"),
        ("cmd_defaultgamemode", "defaultgamemode creative"),
        ("cmd_storage", "data modify storage parity:keep v set value {a:1,b:\"x\"}"),
        ("cmd_setblock", "setblock 5 100 5 minecraft:gold_block"),
        ("cmd_summon", "summon minecraft:armor_stand 6.5 100 6.5 {NoGravity:1b,Tags:[\"keep\"],CustomName:\"Keep\"}"),
        # BLOCK-04j: scheduled ticks saved with the chunk. Ticks are frozen, so the water / sand ticks queued by the
        # setblocks below are still pending when the world is saved; after the restart they must run.
        ("cmd_ticks_freeze", "tick freeze"),
        ("cmd_ticks_floor", "fill 6 99 6 10 99 10 minecraft:stone"),
        ("cmd_ticks_clear", "fill 6 100 6 10 104 10 minecraft:air"),
        ("cmd_ticks_sand_column_clear", "fill 12 96 12 12 104 12 minecraft:air"),
        ("cmd_ticks_sand_floor", "setblock 12 95 12 minecraft:stone"),
        ("cmd_ticks_water", "setblock 8 100 8 minecraft:water"),
        ("cmd_ticks_sand", "setblock 12 101 12 minecraft:sand"),
        ("cmd_ticks_pre_water_e", "execute if block 9 100 8 minecraft:water"),
        ("cmd_ticks_pre_sand_still_up", "execute if block 12 101 12 minecraft:sand"),
        ("cmd_save_off", "save-off"),
        ("cmd_save_off_again", "save-off"),
        ("cmd_save_on", "save-on"),
        ("cmd_save_on_again", "save-on"),
        ("cmd_save_all", "save-all"),
        ("cmd_save_all_flush", "save-all flush"),
    ]
    return s


def restart_script():
    """Queried after `save-all flush`, `stop` and a restart: everything must have survived."""
    return [
        ("re_difficulty", "difficulty"),
        ("re_whitelist_list", "whitelist list"),
        ("re_banlist", "banlist"),
        ("re_forceload_query", "forceload query"),
        ("re_time_query_daytime", "time query daytime"),
        ("re_gamerule_advance_time", "gamerule advance_time"),
        ("re_worldborder_get", "worldborder get"),
        ("re_sb_get", "scoreboard players get #keep ops"),
        ("re_sb_list", "scoreboard objectives list"),
        ("re_team_list", "team list keepers"),
        ("re_bossbar_get", "bossbar get parity:keep max"),
        ("re_storage", "data get storage parity:keep v"),
        ("re_block", "execute if block 5 100 5 minecraft:gold_block"),
        ("re_entity", "execute if entity @e[type=minecraft:armor_stand,tag=keep]"),
        ("re_seed", "seed"),
        ("re_defaultgamemode", "defaultgamemode creative"),
        ("re_entity_after_5s", "sleep:5"),
        ("re_entity_late", "execute if entity @e[type=minecraft:armor_stand,tag=keep]"),
        ("re_entity_data", "data get entity @e[type=minecraft:armor_stand,tag=keep,limit=1] CustomName"),
        # BLOCK-04j: ticks are not frozen after a restart; wait for the saved fluid / falling-block ticks to run. Wall-clock
        # wait: 5 s was too short once on a loaded machine (Pumpkin's east cell was still dry, the west / south / north cells
        # read a moment later were wet).
        ("re_ticks_wait", "sleep:15"),
        ("re_ticks_water_source", "execute if block 8 100 8 minecraft:water"),
        ("re_ticks_water_e", "execute if block 9 100 8 minecraft:water"),
        ("re_ticks_water_w", "execute if block 7 100 8 minecraft:water"),
        ("re_ticks_water_s", "execute if block 8 100 9 minecraft:water"),
        ("re_ticks_water_n", "execute if block 8 100 7 minecraft:water"),
        ("re_ticks_sand_fell", "execute if block 12 96 12 minecraft:sand"),
        ("re_ticks_sand_gone", "execute if block 12 101 12 minecraft:air"),
        ("re_ticks_water_data", "data get block 8 100 8"),
    ]


def msmp_script():
    p = lambda n: {"name": n}  # noqa: E731
    return [
        ("msmp_server_status", "minecraft:server/status", None),
        ("msmp_allowlist", "minecraft:allowlist", None),
        ("msmp_operators", "minecraft:operators", None),
        ("msmp_bans", "minecraft:bans", None),
        ("msmp_ip_bans", "minecraft:ip_bans", None),
        ("msmp_allowlist_add", "minecraft:allowlist/add", [[p("Carol")]]),
        ("msmp_allowlist_remove", "minecraft:allowlist/remove", [[p("Carol")]]),
        ("msmp_operators_add", "minecraft:operators/add", [[{"player": p("Bob"), "permissionLevel": 3, "bypassesPlayerLimit": True}]]),
        ("msmp_operators_remove", "minecraft:operators/remove", [[p("Bob")]]),
        ("msmp_bans_add", "minecraft:bans/add", [[{"player": p("Carol"), "reason": "msmp"}]]),
        ("msmp_bans_remove", "minecraft:bans/remove", [[p("Carol")]]),
        ("msmp_ip_bans_add", "minecraft:ip_bans/add", [[{"ip": "10.7.7.7", "reason": "msmp"}]]),
        ("msmp_ip_bans_remove", "minecraft:ip_bans/remove", [["10.7.7.7"]]),
        ("msmp_players", "minecraft:players", None),
        ("msmp_difficulty", "minecraft:serversettings/difficulty", None),
        ("msmp_max_players", "minecraft:serversettings/max_players", None),
        ("msmp_motd", "minecraft:serversettings/motd", None),
        ("msmp_motd_set", "minecraft:serversettings/motd/set", ["Changed motd"]),
        ("msmp_use_allowlist", "minecraft:serversettings/use_allowlist", None),
        ("msmp_view_distance", "minecraft:serversettings/view_distance", None),
        ("msmp_game_mode", "minecraft:serversettings/game_mode", None),
        ("msmp_spawn_protection", "minecraft:serversettings/spawn_protection_radius", None),
        ("msmp_gamerule_update", "minecraft:gamerules/update", [{"key": "minecraft:keep_inventory", "value": True}]),
        ("msmp_unknown", "minecraft:does/not/exist", None),
        ("msmp_bad_params", "minecraft:allowlist/add", ["not a list"]),
        ("msmp_system_message", "minecraft:server/system_message", [{"message": {"literal": "hi"}, "overlay": False}]),
        ("msmp_save", "minecraft:server/save", [True]),
    ]


def scrub_rpc(v):
    """Drop values that legitimately differ between implementations (version strings, uuids stay: offline uuids)."""
    if isinstance(v, dict):
        out = {}
        for k, x in v.items():
            if k in ("id",) and isinstance(x, int):
                continue
            out[k] = scrub_rpc(x)
        return out
    if isinstance(v, list):
        return [scrub_rpc(x) for x in v]
    return v


# ----------------------------------------------------------------------------------------------- driver
def run_side(lab, kind, workdir, protocol=None):
    import perf
    res = {}
    game_port = lab.free_port()
    query_port = lab.free_port()
    msmp_port = lab.free_port()
    props = {"motd": MOTD, "max-players": str(MAX_PLAYERS), "enable-query": "true", "query.port": str(query_port),
             "management-server-enabled": "true", "management-server-port": str(msmp_port), "management-server-host": "127.0.0.1",
             "management-server-secret": SECRET, "management-server-tls-enabled": "false", "difficulty": "normal",
             "white-list": "false", "enforce-whitelist": "false", "spawn-protection": "0", "online-mode": "false"}
    srv = _start(perf, kind, workdir, game_port, query_port, msmp_port, props)
    try:
        t0 = time.time()
        srv.ready(300)
        res["boot_done"] = True
        res["_boot_seconds"] = round(time.time() - t0, 1)
        time.sleep(1.0)
        # status
        try:
            js, pong = status(game_port, protocol or 0)
            protocol = protocol or js.get("version", {}).get("protocol")
            res["status_version"] = js.get("version")
            res["status_players"] = {k: js.get("players", {}).get(k) for k in ("max", "online")}
            res["status_sample"] = js.get("players", {}).get("sample", [])
            res["status_description"] = js.get("description")
            res["status_secure_chat"] = js.get("enforcesSecureChat")
            res["status_keys"] = sorted(js.keys())
            res["status_pong"] = pong
            js2, pong2 = status(game_port, 5)
            res["status_old_protocol_version"] = js2.get("version")
        except Exception as e:  # noqa: BLE001
            res["status_error"] = repr(e)
        res["legacy_ping"] = legacy_ping(game_port)
        q = query(query_port)
        for k, v in q.items():
            if k == "basic_ip":
                v = "<ip>" if v else v
            if k == "basic_port":
                v = "<game port>" if v == game_port else v
            if k == "full":
                v = dict(v)
                if v.get("hostip"):
                    v["hostip"] = "<ip>"
                if v.get("hostport") == str(game_port):
                    v["hostport"] = "<game port>"
                res["query_full_keys"] = sorted(v.keys())
            res["query_" + k] = v
        # MSMP
        try:
            ws = Ws(msmp_port, SECRET)
            res["msmp_handshake"] = "101"
            disc = ws.call("rpc.discover")
            methods = sorted(m.get("name") for m in disc.get("result", {}).get("methods", []))
            res["msmp_discover_methods"] = methods
            res["msmp_discover_notifications"] = sorted(n.get("name") for n in disc.get("result", {}).get("notifications", []) if isinstance(n, dict)) if "notifications" in disc.get("result", {}) else None
            for name, method, params in msmp_script():
                r = ws.call(method, params)
                if "error" in r:
                    res[name] = {"error_code": r["error"].get("code")}
                else:
                    res[name] = scrub_rpc(r.get("result"))
            ws.close()
        except Exception as e:  # noqa: BLE001
            res["msmp_handshake"] = repr(e)
        try:
            bad = Ws(msmp_port, "x" * 40)
            res["msmp_bad_secret"] = bad.status_line
            bad.close()
        except Exception as e:  # noqa: BLE001
            res["msmp_bad_secret"] = re.sub(r"HTTP/1\.1 (\d+).*", r"\1", str(e))
        # console
        for name, cmd in console_script():
            res[name] = console(srv, cmd)
        for f in ("ops.json", "whitelist.json", "banned-players.json", "banned-ips.json"):
            # Pumpkin keeps these files in `data/` (DEVIATIONS "server ops files"); the content is compared.
            path = srv.dir / f if kind == "vanilla" else srv.dir / "data" / f
            res["file_" + f] = norm_json_file(path, f)
        # stop + restart
        srv.drain()
        srv.cmd("stop")
        code = srv.p.wait(timeout=120)
        res["stop_exit_code"] = code
        res["level_dat_keys"] = level_dat_keys(srv.dir)
        srv = _restart(perf, kind, srv)
        srv.ready(300)
        res["restart_done"] = True
        for name, cmd in restart_script():
            if cmd.startswith("sleep:"):
                time.sleep(float(cmd[6:]))
                continue
            res[name] = console(srv, cmd)
    finally:
        try:
            srv.stop()
        except Exception:  # noqa: BLE001
            pass
    return res, protocol


def _start(perf, kind, workdir, game_port, query_port, msmp_port, props):
    if kind == "vanilla":
        return perf.Server("vanilla", workdir, seed=SEED, jvm=["-Xmx2g", "-XX:+UseG1GC", *NO_MOJANG_API], port=game_port, props=props)
    srv = _PumpkinOps(workdir, game_port, query_port, msmp_port)
    return srv


def _restart(perf, kind, old):
    import subprocess
    import threading
    import queue
    srv = old
    srv.q = queue.Queue()
    srv.log = []
    cmdline = srv.p.args
    srv.p = subprocess.Popen(cmdline, cwd=srv.dir, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                             stderr=subprocess.STDOUT, text=True, bufsize=1)
    threading.Thread(target=srv._pump, daemon=True).start()
    return srv


class _PumpkinOps:
    """perf.Server('pumpkin') with the ops settings (query, MSMP, MOTD, max players) patched into pumpkin.toml."""

    def __new__(cls, workdir, game_port, query_port, msmp_port):
        import perf
        orig = perf.Server._patch_config

        def patch(self, seed, vd, sd, gamemode):
            orig(self, seed, vd, sd, gamemode)
            path = self.dir / "pumpkin.toml"
            want = {("networking.java", "motd"): json.dumps(MOTD), ("networking.java", "max_players"): str(MAX_PLAYERS),
                    ("networking.query", "enabled"): "true", ("networking.query", "address"): f'"127.0.0.1:{query_port}"',
                    ("networking.management", "enabled"): "true", ("networking.management", "address"): f'"127.0.0.1:{msmp_port}"',
                    ("networking.management", "secret"): f'"{SECRET}"', ("", "use_favicon"): "false",
                    ("", "default_difficulty"): '"Normal"'}
            out, sec, seen = [], "", set()
            for line in path.read_text().splitlines():
                m = re.match(r"\[(.+)\]", line)
                if m:
                    sec = m.group(1)
                k = re.match(r"(\w+)\s*=", line)
                if k and (sec, k.group(1)) in want:
                    line = f"{k.group(1)} = {want[(sec, k.group(1))]}"
                    seen.add((sec, k.group(1)))
                out.append(line)
            if seen != set(want):
                raise SystemExit(f"pumpkin.toml keys not found: {set(want) - seen}")
            path.write_text("\n".join(out) + "\n")

        perf.Server._patch_config = patch
        try:
            return perf.Server("pumpkin", workdir, seed=SEED, port=game_port)
        finally:
            perf.Server._patch_config = orig


def console(srv, cmd, settle=0.6):
    """Run one console command, return its cleaned output lines (until the output is quiet)."""
    srv.drain()
    srv.cmd(cmd)
    lines = []
    end = time.time() + 8
    last = time.time()
    import queue
    while time.time() < end:
        try:
            line = srv.q.get(timeout=0.1)
        except queue.Empty:
            if lines and time.time() - last > settle:
                break
            if not lines and time.time() - last > 2.5:
                break
            continue
        c = clean(line).removeprefix("System chat: ").rstrip()   # Pumpkin's logger trims trailing blanks
        if not c or IGNORE.search(c):
            continue
        lines.append(c)
        last = time.time()
    return lines


IGNORE = re.compile(r"Can't keep up|^Saving \d+ chunks \(collected|Management connection (closed|opened)|RPC Connection|Saving chunks|ThreadedAnvilChunkStorage|Saving the game \(this may take|^>|"
                    r"GS4 status listener|Query running on|Query Listener|Preparing spawn|Time elapsed|Loading|took \d|^\s*$|autosave|\[parity|Serialization errors|"
                    # Pumpkin's start-up lines: they reach the console after `ready` on a loaded machine and landed in the first command's feedback
                    r"^Server is now running\. Connect using port|^The input is not a TTY|^Management server is listening on")


def _anvil():
    import importlib.util
    import lab
    spec = importlib.util.spec_from_file_location("anvil_nbt", lab.PARITY / "anvil.py")
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def level_dat_keys(d):
    anvil = _anvil()
    for p in (d / "world" / "level.dat",):
        if p.exists():
            try:
                data = anvil.parse_nbt(gzip.decompress(p.read_bytes()))
                root = data.get("Data", data)
                return sorted(root.keys())
            except Exception as e:  # noqa: BLE001
                return f"<{type(e).__name__}: {e}>"
    return "<missing>"


# Normalisations applied to both sides before comparing a check (documented, value-specific; never per side).
def normalise(name, v):
    if name in ("cmd_version",):
        # Server identity text differs by design; compared: the reply names protocol 777.
        return any("777" in x for x in v) if isinstance(v, list) else v
    if name.startswith("cmd_save") or name in ("stop_exit_code",):
        return v
    return v


# Checks whose difference is understood and recorded (DEVIATIONS.md / KNOWN_ISSUES.md "server ops"). They are
# counted and printed as documented differences, never silently passed.
NAME_CASE = ("D26: vanilla offline-mode name resolution lowercases the name before the (failing) profile lookup and "
             "keys the offline UUID on it; Pumpkin keeps the typed case (the UUID the player logs in with)")
DOCUMENTED = {
    "cmd_ticks_clear": "D3: terrain at the fixed test spot differs between the two worldgens (46 vs 21 blocks cleared); not a command difference",
    "cmd_ticks_sand_column_clear": "D3: same: terrain at the test spot differs (7 vs 3 blocks)",
    "cmd_save_on": "D133: vanilla logs an authlib connection error line right after; log noise",
    "cmd_save_off_again": "D133: vanilla's asynchronous authlib connection error (an earlier name lookup) lands in this command's console capture; log noise (the answer line is identical)",
    "re_difficulty": "D133: Pumpkin prints startup log lines before the answer after a restart; log noise",
    **{k: NAME_CASE for k in ("cmd_ban", "cmd_ban_noreason", "cmd_banlist", "cmd_banlist_players", "cmd_deop", "cmd_op",
                              "cmd_op2", "cmd_pardon", "cmd_whitelist_add", "cmd_whitelist_add2", "cmd_whitelist_list",
                              "cmd_whitelist_remove", "re_banlist", "re_whitelist_list", "file_ops.json",
                              "file_whitelist.json", "file_banned-players.json", "msmp_allowlist_add", "msmp_bans_add",
                              "msmp_operators_add")},
    "cmd_setworldspawn": "D133: console text of keys renamed by lang/deprecated.json (Pumpkin renders the old text)",
    "level_dat_keys": "D133: Pumpkin writes the pre-26.x level.dat layout (Border*/Spawn*/Difficulty keys); round trip works",
    "status_version": "D28: native multi-version (MULTIVERSION.md): the status version name is the supported range (\"1.21.11-26.3\"), the protocol echoes the client's; vanilla names one version",
    "status_old_protocol_version": "D28: native multi-version (MULTIVERSION.md): the status version name is the supported range (\"1.21.11-26.3\"), the protocol echoes the client's; vanilla names one version",
    "status_description": "D133: Pumpkin sends the MOTD as {\"text\": ...}; vanilla as a plain string (same component)",
    "re_sb_list": "D130: objective list order (vanilla hash-map order)",
    "file_banned-ips.json": "D25: Pumpkin writes the default reason into the file; vanilla omits a missing reason",
}


def run(lab, fresh, show):
    out = lab.LOCAL / "server_ops"
    out.mkdir(parents=True, exist_ok=True)
    key = lab.sha(lab.jar_id(), (lab.PARITY / "perf.py").read_text(), Path(__file__).read_text())[:16]
    cache = out / f"vanilla-{key}.json"
    if cache.exists() and not fresh:
        v = json.loads(cache.read_text())
        protocol = v.get("status_version", {}).get("protocol") if isinstance(v.get("status_version"), dict) else None
    else:
        v, protocol = run_side(lab, "vanilla", out / "vanilla", None)
        cache.write_text(json.dumps(v, indent=1, sort_keys=True))
    import perf
    binp = Path(os.environ.get("PUMPKIN_BIN", lab.ROOT / "target" / "parity" / "pumpkin"))
    perf.PUMPKIN_BIN = binp
    p, _ = run_side(lab, "pumpkin", out / "pumpkin", protocol)
    (out / "pumpkin-last.json").write_text(json.dumps(p, indent=1, sort_keys=True))
    keys = sorted(k for k in set(v) | set(p) if not k.startswith("_"))
    only = [x for x in os.environ.get("SOPS_ONLY", "").split(",") if x]
    bad, documented = [], []
    for k in keys:
        a, b = normalise(k, v.get(k, "<absent>")), normalise(k, p.get(k, "<absent>"))
        if a != b:
            (documented if k in DOCUMENTED else bad).append(k)
        if os.environ.get("SOPS_SHOW_ALL") or (a != b and (not only or any(k.startswith(o) for o in only))):
            mark = "==" if a == b else ("~=" if k in DOCUMENTED else "!=")
            print(f"  {mark} {k}\n      vanilla: {json.dumps(a)[:400]}\n      pumpkin: {json.dumps(b)[:400]}")
    same = len(keys) - len(bad) - len(documented)
    print(f"[server_ops] {same}/{len(keys)} checks identical, {len(documented)} documented differences "
          f"({', '.join(documented)}), {len(bad)} undocumented: {', '.join(bad)}")
    for reason in sorted({DOCUMENTED[k] for k in documented}):
        print(f"  documented: {reason}")
    return {"cases": len(keys), "mismatches": len(bad)}
