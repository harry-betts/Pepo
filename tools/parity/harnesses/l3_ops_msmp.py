"""OPS-03 L3: MSMP notifications (JSON-RPC server-to-client events) on real vanilla 26.3 vs the real `pumpkin` binary.

`server_ops` / `l2_srvc` compare every MSMP request/response, but never read the notifications the server pushes to a connected
management client (B61). This harness keeps one MSMP websocket open the whole run (a reader thread stores every frame) and, per
step, runs one action, waits, and records the notifications that arrived as (method, normalised params). The corpus:

  * the discovery document: the notification method set and each notification's params schema,
  * console commands: op / deop / whitelist add+remove / ban / pardon / ban-ip / pardon-ip, difficulty, defaultgamemode, gamerule,
    save-all, say, kick,
  * MSMP calls on a second view of the same state: allowlist / operators / bans / ip_bans add+remove, serversettings setters,
    gamerules/update, server/save, server/system_message,
  * a protocol bot joining and leaving (`players/joined`, `players/left`), a second bot to be kicked and banned while online,
  * the stop notification (`server/stopping`) when the console runs `stop`.

Run: python3 tools/parity/parity.py l3_ops_msmp   (vanilla cached by jar + harness source; --fresh reruns). Env: PUMPKIN_BIN,
L3MSMP_SHOW_ALL=1 prints every step, L3MSMP_ONLY=<prefix,..> limits the printed steps.
"""
import json
import os
import queue
import re
import sys
import threading
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent / "bot"))
import server_ops as so  # noqa: E402
from client import Bot  # noqa: E402

NAME = "l3_ops_msmp"
AREA = "OPS-03 L3: MSMP notifications (players joined/left, ops/allowlist/bans/ip bans, server status/settings/gamerules)"

SECRET = so.SECRET
STEP_WAIT = 1.2


class NWs(so.Ws):
    """MSMP client with a reader thread: responses by id, notifications kept in order with their full params."""

    def __init__(self, port, secret):
        super().__init__(port, secret)
        self.s.settimeout(None)
        self.responses = queue.Queue()
        self.notes = []
        self.dead = False
        threading.Thread(target=self._read, daemon=True).start()

    def _read(self):
        while True:
            try:
                m = json.loads(self.recv())
            except Exception:  # noqa: BLE001
                self.dead = True
                return
            if "id" in m and "method" not in m:
                self.responses.put(m)
            else:
                self.notes.append(m)

    def call(self, method, params=None):
        rid = self.next_id
        self.next_id += 1
        req = {"jsonrpc": "2.0", "id": rid, "method": method}
        if params is not None:
            req["params"] = params
        self.send(json.dumps(req))
        end = time.time() + 10
        while time.time() < end:
            try:
                r = self.responses.get(timeout=0.2)
            except queue.Empty:
                continue
            if r.get("id") == rid:
                return r
        raise TimeoutError(method)


def norm_note(m):
    """(method, params) of one notification; volatile values masked (ids, versions, timestamps, ports)."""
    return [m.get("method"), so.scrub_rpc(m.get("params"))]


def player(name):
    return {"name": name}


def steps(srv_bot):
    """[(label, kind, arg)]: kind 'con' console command, 'rpc' (method, params), 'join', 'leave', 'noop'."""
    p = player
    return [
        ("n_op_console", "con", "op Alice"),
        ("n_op_console_l2", "con", "op Alice"),
        ("n_deop_console", "con", "deop Alice"),
        ("n_wl_add_console", "con", "whitelist add Alice"),
        ("n_wl_on_console", "con", "whitelist on"),
        ("n_wl_off_console", "con", "whitelist off"),
        ("n_wl_remove_console", "con", "whitelist remove Alice"),
        ("n_ban_console", "con", "ban Carol being rude"),
        ("n_pardon_console", "con", "pardon Carol"),
        ("n_banip_console", "con", "ban-ip 10.9.9.9 spam"),
        ("n_pardonip_console", "con", "pardon-ip 10.9.9.9"),
        ("n_difficulty_console", "con", "difficulty hard"),
        ("n_defaultgamemode_console", "con", "defaultgamemode creative"),
        ("n_gamerule_console", "con", "gamerule keep_inventory true"),
        ("n_gamerule_console_off", "con", "gamerule keep_inventory false"),
        ("n_gamerule_int_console", "con", "gamerule random_tick_speed 7"),
        ("n_save_all_console", "con", "save-all flush"),
        ("n_save_off_console", "con", "save-off"),
        ("n_save_on_console", "con", "save-on"),
        ("n_say_console", "con", "say hello"),
        ("n_rpc_allowlist_add", "rpc", ("minecraft:allowlist/add", [[p("Dave")]])),
        ("n_rpc_allowlist_remove", "rpc", ("minecraft:allowlist/remove", [[p("Dave")]])),
        ("n_rpc_allowlist_clear", "rpc", ("minecraft:allowlist/clear", None)),
        ("n_rpc_operators_add", "rpc", ("minecraft:operators/add", [[{"player": p("Erin"), "permissionLevel": 2, "bypassesPlayerLimit": False}]])),
        ("n_rpc_operators_remove", "rpc", ("minecraft:operators/remove", [[p("Erin")]])),
        ("n_rpc_bans_add", "rpc", ("minecraft:bans/add", [[{"player": p("Frank"), "reason": "rpc"}]])),
        ("n_rpc_bans_remove", "rpc", ("minecraft:bans/remove", [[p("Frank")]])),
        ("n_rpc_ip_bans_add", "rpc", ("minecraft:ip_bans/add", [[{"ip": "10.8.8.8", "reason": "rpc"}]])),
        ("n_rpc_ip_bans_remove", "rpc", ("minecraft:ip_bans/remove", [["10.8.8.8"]])),
        ("n_rpc_difficulty_set", "rpc", ("minecraft:serversettings/difficulty/set", ["peaceful"])),
        ("n_rpc_motd_set", "rpc", ("minecraft:serversettings/motd/set", ["Changed motd"])),
        ("n_rpc_max_players_set", "rpc", ("minecraft:serversettings/max_players/set", [9])),
        ("n_rpc_view_distance_set", "rpc", ("minecraft:serversettings/view_distance/set", [5])),
        ("n_rpc_autosave_set", "rpc", ("minecraft:serversettings/autosave/set", [False])),
        ("n_rpc_autosave_set_on", "rpc", ("minecraft:serversettings/autosave/set", [True])),
        ("n_rpc_use_allowlist_set", "rpc", ("minecraft:serversettings/use_allowlist/set", [True])),
        ("n_rpc_use_allowlist_unset", "rpc", ("minecraft:serversettings/use_allowlist/set", [False])),
        ("n_rpc_game_mode_set", "rpc", ("minecraft:serversettings/game_mode/set", ["survival"])),
        ("n_rpc_gamerule_update", "rpc", ("minecraft:gamerules/update", [{"key": "minecraft:keep_inventory", "value": True}])),
        ("n_rpc_server_save", "rpc", ("minecraft:server/save", [True])),
        ("n_rpc_system_message", "rpc", ("minecraft:server/system_message", [{"message": {"literal": "hi"}, "overlay": False}])),
        ("n_join_bot", "join", "Zed"),
        ("n_op_online", "con", "op Zed"),
        ("n_deop_online", "con", "deop Zed"),
        ("n_kick_online", "con", "kick Zed bye"),
        ("n_join_bot2", "join", "Yan"),
        ("n_ban_online", "con", "ban Yan banned live"),
        ("n_pardon_online", "con", "pardon Yan"),
        ("n_join_bot3", "join", "Xan"),
        ("n_leave_bot3", "leave", "Xan"),
        ("n_rpc_kick", "join", "Wil"),
        ("n_rpc_kick_call", "rpc", ("minecraft:players/kick", [[{"player": p("Wil"), "message": {"literal": "rpc kick"}}]])),
    ]


def run_side(lab, kind, workdir):
    import perf
    game_port, query_port, msmp_port = lab.free_port(), lab.free_port(), lab.free_port()
    props = {"motd": so.MOTD, "max-players": str(so.MAX_PLAYERS), "enable-query": "false", "query.port": str(query_port),
             "management-server-enabled": "true", "management-server-port": str(msmp_port), "management-server-host": "127.0.0.1",
             "management-server-secret": SECRET, "management-server-tls-enabled": "false", "difficulty": "normal",
             "white-list": "false", "enforce-whitelist": "false", "spawn-protection": "0", "online-mode": "false"}
    srv = so._start(perf, kind, workdir, game_port, query_port, msmp_port, props)
    res = {}
    bots = {}
    ws = None
    try:
        srv.ready(300)
        time.sleep(1.0)
        ws = NWs(msmp_port, SECRET)
        disc = ws.call("rpc.discover")
        notes = disc.get("result", {}).get("notifications", [])
        res["disc_notification_names"] = sorted(n.get("name") for n in notes if isinstance(n, dict))
        res["disc_notification_schema"] = {n.get("name"): so.scrub_rpc(n.get("params")) for n in notes if isinstance(n, dict)}
        srv.cmd("gamerule spawn_mobs false")
        time.sleep(0.5)
        srv.drain()
        for label, how, arg in steps(None):
            mark = len(ws.notes)
            if how == "con":
                srv.cmd(arg)
            elif how == "rpc":
                r = ws.call(*arg)
                res[label + "_response_ok"] = "error" not in r
            elif how == "join":
                try:
                    bots[arg] = Bot(arg).connect("127.0.0.1", srv.port, timeout=30)
                except Exception as e:  # noqa: BLE001
                    res[label + "_join_error"] = type(e).__name__
            elif how == "leave":
                b = bots.pop(arg, None)
                if b:
                    b.close()
            time.sleep(STEP_WAIT)
            res[label] = [norm_note(m) for m in ws.notes[mark:]]
            for nm in [n for n, b in bots.items() if b.closed]:
                bots.pop(nm)
        # stop: the server announces it
        mark = len(ws.notes)
        srv.cmd("stop")
        time.sleep(3)
        res["n_stop_console"] = [norm_note(m) for m in ws.notes[mark:]]
    finally:
        for b in bots.values():
            try:
                b.close()
            except Exception:  # noqa: BLE001
                pass
        if ws:
            ws.close()
        try:
            srv.stop()
        except Exception:  # noqa: BLE001
            pass
    return res


# Differences understood and recorded (D ids of DEVIATIONS.md). A step listed here may differ only by the player name case and the
# uuid derived from it (D26: vanilla offline-mode name resolution lowercases the name before the failed profile lookup and keys
# the offline UUID on it, Pumpkin keeps the typed case); everything else in the notification must be identical (`same_but_case`).
D26 = ("D26: vanilla offline-mode name resolution lowercases the name before the (failing) profile lookup and keys the offline UUID "
       "on it; Pumpkin keeps the typed case (the UUID the player logs in with)")
DOCUMENTED = {k: D26 for k in (
    "n_op_console", "n_deop_console", "n_wl_add_console", "n_wl_remove_console", "n_ban_console", "n_pardon_console",
    "n_rpc_allowlist_add", "n_rpc_allowlist_remove", "n_rpc_bans_add", "n_rpc_bans_remove", "n_rpc_operators_add",
    "n_rpc_operators_remove")}


def _case_free(v):
    if isinstance(v, dict):
        return {k: _case_free(x) for k, x in v.items() if k != "id"}
    if isinstance(v, list):
        return [_case_free(x) for x in v]
    if isinstance(v, str):
        return v.lower()
    return v


def same_but_case(a, b):
    return _case_free(a) == _case_free(b)


def run(lab, fresh, show):
    import perf
    out = lab.LOCAL / "l3_ops_msmp"
    out.mkdir(parents=True, exist_ok=True)
    perf.PUMPKIN_BIN = Path(os.environ.get("PUMPKIN_BIN", lab.ROOT / "target" / "parity" / "pumpkin"))
    key = lab.sha(lab.jar_id(), Path(perf.__file__).read_text(), Path(__file__).read_text(), Path(so.__file__).read_text())[:16]
    cache = out / f"vanilla-{key}.json"
    if cache.exists() and not fresh:
        v = json.loads(cache.read_text())
    else:
        v = run_side(lab, "vanilla", out / "vanilla")
        cache.write_text(json.dumps(v, indent=1, sort_keys=True, default=str))
    try:
        p = run_side(lab, "pumpkin", out / "pumpkin")
    except BaseException as e:  # noqa: BLE001
        p = {"failure": f"{type(e).__name__}: {e}"}
    (out / "pumpkin-last.json").write_text(json.dumps(p, indent=1, sort_keys=True, default=str))
    only = [x for x in os.environ.get("L3MSMP_ONLY", "").split(",") if x]
    keys = sorted(set(v) | set(p))
    bad, documented = [], []
    for k in keys:
        a, b = v.get(k, "<absent>"), p.get(k, "<absent>")
        if a != b:
            (documented if k in DOCUMENTED and same_but_case(a, b) else bad).append(k)
        if os.environ.get("L3MSMP_SHOW_ALL") or (a != b and (not only or any(k.startswith(o) for o in only))):
            mark = "==" if a == b else ("~=" if k in documented else "!=")
            print(f"  {mark} {k}\n      vanilla: {json.dumps(a, default=str)[:600]}\n      pumpkin: {json.dumps(b, default=str)[:600]}")
    same = len(keys) - len(bad) - len(documented)
    print(f"[l3_ops_msmp] {same}/{len(keys)} checks identical, {len(documented)} documented ({', '.join(documented)}), "
          f"{len(bad)} undocumented: {', '.join(bad)}")
    return {"cases": len(keys), "mismatches": len(bad)}
