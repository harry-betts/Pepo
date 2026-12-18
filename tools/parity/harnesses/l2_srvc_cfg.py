"""L3 evidence for SRVC-02..SRVC-10 options and behaviours that need their own server boot (vanilla 26.3 vs the real `pumpkin` binary,
offline mode, same seed, headless bot). Every key is one comparable value; `x_` keys of `l2_srvc` stay in that harness.

BOOTS
  opl1..opl4  `op-permission-level` = 1..4 / `op_permission_level`: level written to ops.json, the command list a bot is offered
              (`command_suggestions` for the empty line) before and after `/op`, and what a bot's `chat_command`s answer
              (SRVC-03 op-permission-level, SRVC-05 command permission levels). Extras per boot:
                opl1  `server-ip=127.0.0.1` (SRVC-04: another loopback address is refused), network-compression-threshold 256
                opl2  `network-compression-threshold=64`, `prevent-proxy-connections=true`, `log-ips=false`, `broadcast-console-to-ops=false`
                opl3  `log-ips=true`, `broadcast-console-to-ops=true`
                opl4  `network-compression-threshold=-1`
  misc        `level-name`, string `level-seed`, LAN broadcast after `/publish`, chat and `/say` in `logs/latest.log`, the disconnect text of a
              player online at `stop`, log rotation after a restart (SRVC-02, SRVC-04, SRVC-08, SRVC-09)
  border      a survival bot outside a 40 block border: whether it is hit and the size of each hit (0.3 and 2.3 blocks out), placing/breaking outside the border, an item thrown at
              the border, the border after save and restart (SRVC-10)
  range       item entities every chunk out from the bot: which of them tick (Age) with view-distance 6 / simulation-distance 3 (SRVC-06/07)
  status_off  `enable-status=false` / `enable_status = false`: a status handshake gets no reply, the legacy ping gets no reply either (measured on vanilla 26.3: it times out; Pumpkin gates it too), a login still works (SRVC-04, CONN-01)
  enforce_wl  `enforce-whitelist=true`: an unlisted player online is kicked by `whitelist on`, a listed player by `whitelist remove` (SRVC-03, SRVC-05)
  hardcore_login  (not run: the dying-bot flow is covered by l3_srvc_props `hardcore`)

Run: python3 tools/parity/parity.py l2_srvc_cfg  (vanilla cached by jar + source, --fresh reruns). Env L2CFG_ONLY=<boot,..> runs those boots,
L2CFG_SHOW_ALL=1 prints every check."""
import json
import os
import re
import socket
import struct
import subprocess
import sys
import threading
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent / "bot"))
import server_ops as so  # noqa: E402
import e2e_modes as em  # noqa: E402
import l2_srvc as L  # noqa: E402
from client import Bot  # noqa: E402
from proto import W  # noqa: E402

NAME = "l2_srvc_cfg"
AREA = "SRVC-02..10 L3: op-permission-level, compression threshold, log-ips, broadcast-console-to-ops, level-name/seed, logs, shutdown, border, entity ticking range"
SEED = so.SEED

# Differences that stay (key -> DEVIATIONS.md id and why); a difference without an entry fails the run.
DOCUMENTED = {"help_non_op": "D134/D193",
              # the disconnect reason in the line equals vanilla's; only the log line form differs
              "enforce_wl.on_console": "D31: console log wording of connection events", "enforce_wl.remove_console": "D31: console log wording of connection events"}


# ----------------------------------------------------------------------------------------------- boot helpers
def boot(perf, kind, workdir, vprops=None, pedits=None, vd=2, sd=2, gamemode="survival", seed=SEED):
    vprops = {"online-mode": "false", "enforce-secure-profile": "false", "spawn-protection": "0", **(vprops or {})}
    if kind == "vanilla":
        return perf.Server("vanilla", workdir, seed=seed, jvm=["-Xmx2g", "-XX:+UseG1GC", *so.NO_MOJANG_API], vd=vd, sd=sd, props=vprops, gamemode=gamemode)
    return perf.Server("pumpkin", workdir, seed=seed, vd=vd, sd=sd, gamemode=gamemode, extra_cfg={("", "spawn_protection"): "0", ("networking.java", "max_players"): "100", **(pedits or {})})




def grab(s, wait=1.0):
    out, end = [], time.time() + wait
    import queue
    while time.time() < end:
        try:
            line = s.q.get(timeout=0.15)
        except queue.Empty:
            continue
        t = so.clean(line).rstrip()
        if t:
            out.append(t)
    return out


def texts(bot, since):
    out = []
    for e in bot.log[since:]:
        if e[1] == "system_chat" and isinstance(e[2], dict):
            out.append(json.dumps(e[2].get("content"), sort_keys=True, default=str))
    return out


def suggestions(bot, tid, text=""):
    n0 = len(bot.log)
    bot.suggest(text, tid)
    end = time.time() + 5
    while time.time() < end:
        for e in bot.log[n0:]:
            if e[1] == "command_suggestions" and isinstance(e[2], dict) and e[2].get("id") == tid:
                # `n` (the number of root commands) is not compared: Pumpkin has extra roots (D5/D134 family); the first sorted names are.
                return {k: e[2].get(k) for k in ("start", "length", "first")}
        time.sleep(0.1)
    return "<no reply>"


def chat_command(bot, text, wait=1.0):
    n0 = len(bot.log)
    bot.send("chat_command", W().string(text).bytes())
    time.sleep(wait)
    return texts(bot, n0)


def finish(s, bots):
    for b in bots:
        try:
            b.close()
        except Exception:  # noqa: BLE001
            pass
    try:
        s.stop()
    except Exception:  # noqa: BLE001
        pass


# ----------------------------------------------------------------------------------------------- boot: op-permission-level
OPL_EXTRA = {
    1: ({"server-ip": "127.0.0.1"}, {("", "scrub_ips"): "false"}),
    2: ({"network-compression-threshold": "64", "prevent-proxy-connections": "true", "log-ips": "false", "broadcast-console-to-ops": "false"},
        {("networking.java.compression", "threshold"): "64", ("networking.java.authentication", "prevent_proxy_connections"): "true",
         ("", "scrub_ips"): "true", ("commands", "broadcast_console_to_ops"): "false"}),
    3: ({"log-ips": "true", "broadcast-console-to-ops": "true"}, {("", "scrub_ips"): "false", ("commands", "broadcast_console_to_ops"): "true"}),
    4: ({"network-compression-threshold": "-1"}, {("networking.java.compression", "enabled"): "false", ("", "scrub_ips"): "false"}),
}
OPL_COMMANDS = ["help", "list", "gamemode creative", "gamemode survival", "seed", "difficulty hard", "ban Foo", "op Foo", "kick Nobody", "tp @s 0 100 0",
                "give @s minecraft:stone", "time set 100", "whitelist list", "stop 1"]


def boot_opl(perf, kind, base, lvl):
    r = {}
    vp, pe = OPL_EXTRA[lvl]
    s = boot(perf, kind, base / f"opl{lvl}", {"op-permission-level": str(lvl), **vp}, {("", "op_permission_level"): str(lvl), **pe})
    bots = []
    try:
        s.ready(300)
        time.sleep(1.0)
        if lvl == 1:
            c = socket.socket()
            c.settimeout(3)
            r["server_ip_other_loopback"] = c.connect_ex(("127.0.0.2", s.port))
            c.close()
            c = socket.socket()
            c.settimeout(3)
            r["server_ip_bound_loopback"] = c.connect_ex(("127.0.0.1", s.port))
            c.close()
        s.drain()
        zed = Bot("Zed").connect("127.0.0.1", s.port, timeout=60)
        bots.append(zed)
        time.sleep(1.5)
        lines = grab(s, 1.0)
        r["compression_threshold"] = zed.f.threshold
        r["log_ip_visible"] = any(re.search(r"\d+\.\d+\.\d+\.\d+", l) for l in lines if "Zed" in l)
        r["suggest_non_op"] = suggestions(zed, 1)
        r["cmds_non_op"] = {c: chat_command(zed, c) for c in ("gamemode creative", "ban Foo", "seed", "list")}
        r["help_non_op"] = chat_command(zed, "help 1")  # D134: Pumpkin's /help is paginated and takes a page number
        s.cmd("gamemode survival Zed")
        time.sleep(0.5)
        s.drain()
        r["op_console"] = [so.clean(l) for l in so.console(s, "op Zed")]
        time.sleep(1.0)
        r["op_file"] = so.norm_json_file(s.dir / "ops.json" if kind == "vanilla" else s.dir / "data" / "ops.json", "ops.json")
        r["suggest_op"] = suggestions(zed, 2)
        res = {}
        for c in OPL_COMMANDS:
            if c.startswith("stop"):
                continue
            if c == "help":
                r["help_op"] = chat_command(zed, c, 0.8)  # D134: argument-less /help has another layout
                continue
            res[c] = chat_command(zed, c, 0.8)
        r["cmds_op"] = res
        r["banlist_after"] = [so.clean(l) for l in so.console(s, "banlist players")]
        r["gamemode_after"] = [so.clean(l) for l in so.console(s, "data get entity Zed playerGameType")]
        n0 = len(zed.log)
        s.cmd("time set 200")
        time.sleep(1.2)
        r["console_broadcast_to_op"] = texts(zed, n0)
        s.cmd("pardon Foo")
    except BaseException as e:  # noqa: BLE001
        r["_failure"] = f"{type(e).__name__}: {e}"
    finally:
        finish(s, bots)
    return r


# ----------------------------------------------------------------------------------------------- boot: misc
def lan_listener(stop, got):
    try:
        sock = socket.socket(socket.AF_INET, socket.SOCK_DGRAM, socket.IPPROTO_UDP)
        sock.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        sock.bind(("", 4445))
        mreq = struct.pack("4s4s", socket.inet_aton("224.0.2.60"), socket.inet_aton("127.0.0.1"))
        sock.setsockopt(socket.IPPROTO_IP, socket.IP_ADD_MEMBERSHIP, mreq)
        sock.settimeout(0.5)
        while not stop.is_set():
            try:
                got.append(sock.recv(512).decode("utf-8", "replace"))
            except socket.timeout:
                pass
    except OSError as e:
        got.append(f"<listener failed: {e}>")


def log_summary(path):
    if not path.exists():
        return "<missing>"
    return path.read_text(errors="replace")


def boot_misc(perf, kind, base):
    r = {}
    vp = {"level-name": "parity_world", "level-seed": "parity seed"}
    pe = {("", "default_level_name"): '"parity_world"', ("", "seed"): '"parity seed"'}
    d = base / "misc"
    s = boot(perf, kind, d, vp, pe, seed="parity seed")
    bots = []
    stop = threading.Event()
    got = []
    t = threading.Thread(target=lan_listener, args=(stop, got), daemon=True)
    t.start()
    try:
        s.ready(300)
        time.sleep(1.0)
        # Pumpkin's lab boot primes the config with a first start whose latest.log is rotated by the real boot: drop it (vanilla has none).
        for g in (s.dir / "logs").glob("*.log.gz"):
            g.unlink()
        r["levelname_seed"] = [so.clean(l) for l in so.console(s, "seed")]
        s.cmd("save-all flush")
        time.sleep(3)
        r["levelname_dirs"] = sorted(p.name for p in s.dir.iterdir() if p.is_dir() and (p / "level.dat").exists())
        r["levelname_world_dir_absent"] = not (s.dir / "world" / "level.dat").exists()
        r["publish"] = [so.clean(l) for l in so.console(s, "publish")]
        time.sleep(4.0)
        lan = [g for g in got if not g.startswith("<listener")]
        r["lan_packets_after_publish"] = len(lan)
        if got and got[0].startswith("<listener"):
            r["info_lan"] = got[0]
        zed = Bot("Zed").connect("127.0.0.1", s.port, timeout=60)
        bots.append(zed)
        time.sleep(1.5)
        zed.send("chat", W().string("hello").i64(int(time.time() * 1000)).i64(0).bool(False).varint(0).raw(b"\x00\x00\x00\x00").bytes())
        time.sleep(0.8)
        s.cmd("say server_says_hi")
        time.sleep(0.8)
        s.drain()
        s.cmd("stop")
        end = time.time() + 20
        while time.time() < end and not zed.closed:
            time.sleep(0.2)
        r["shutdown_disconnect"] = re.sub(r"\s+", " ", str(zed.closed))
        s.p.wait(timeout=120)
        latest = s.dir / "logs" / "latest.log"
        txt = log_summary(latest)
        r["log_latest_exists"] = latest.exists()
        r["log_has_chat_line"] = bool(re.search(r"<Zed> hello|<chat> Zed: hello", txt))  # D184: console wording
        r["log_has_say_line"] = bool(re.search(r"\[Server\] server_says_hi", txt))
        r["log_has_join_line"] = bool(re.search(r"Zed joined the game", txt))
        r["log_has_stop_line"] = bool(re.search(r"Stopping (the )?server", txt, re.I))
        r["log_timestamped"] = all(re.match(r"\[\d\d:\d\d:\d\d\]", l) for l in txt.splitlines()[:20] if l.strip() and not l.startswith(("\t", " ")))
        r["info_log_head"] = txt.splitlines()[:3]
        # restart: the previous latest.log is rotated to a dated .log.gz
        cmdline = s.p.args
        import queue
        s.q = queue.Queue()
        s.p = subprocess.Popen(cmdline, cwd=s.dir, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, bufsize=1)
        threading.Thread(target=s._pump, daemon=True).start()
        s.ready(300)
        time.sleep(1.0)
        s.cmd("stop")
        s.p.wait(timeout=120)
        names = sorted(re.sub(r"\d{4}-\d\d-\d\d", "DATE", p.name) for p in (s.dir / "logs").iterdir())
        r["log_dir_after_restart"] = [n for n in names if not n.startswith("debug")]
    except BaseException as e:  # noqa: BLE001
        r["_failure"] = f"{type(e).__name__}: {e}"
    finally:
        stop.set()
        finish(s, bots)
    return r


# ----------------------------------------------------------------------------------------------- boot: border
def boot_border(perf, kind, base):
    r = {}
    s = boot(perf, kind, base / "border", vd=4, sd=3, gamemode="creative")
    bots = []

    def cons(cmd, settle=0.5):
        return " | ".join(so.clean(l) for l in so.console(s, cmd, settle))

    try:
        s.ready(300)
        for c in ("gamerule spawn_mobs false", "gamerule send_command_feedback false", "gamerule advance_time false", "time set 6000",
                  "forceload add -40 -40 40 40"):
            s.cmd(c)
        time.sleep(3)
        # air in two fills: one 71x71x11 fill is over the 32768 block limit (both servers refuse it and the bot suffocated in the terrain).
        # `center 0 0` is block-centred: the border is centred on (0.5, 0.5), its +x edge is at x=20.5
        for c in ("fill -35 99 -35 35 99 35 stone", "fill -35 100 -35 35 105 35 air", "fill -35 106 -35 35 110 35 air", "setworldspawn 0 100 0",
                  "worldborder center 0 0",
                  "worldborder set 40", "worldborder damage amount 2", "worldborder damage buffer 0", "worldborder warning distance 0",
                  "difficulty normal"):
            s.cmd(c)
        time.sleep(1.0)
        zed = Bot("Zed").connect("127.0.0.1", s.port, timeout=60)
        bots.append(zed)
        time.sleep(1.5)
        s.cmd("gamemode survival Zed")
        s.cmd("tp Zed 0.5 100 0.5")
        s.cmd("effect give Zed minecraft:saturation 100 0 true")
        time.sleep(1.0)
        # collision: a client that reports a position beyond the border
        zed.move(x=30.5, y=100.0, z=0.5)
        zed.tick_end()  # one position per client tick: the teleport echo below sends another one (both servers kick otherwise)
        time.sleep(1.2)
        r["collision_pos_after_move_report"] = cons("data get entity Zed Pos")
        s.cmd("tp Zed 0.5 100 0.5")
        time.sleep(1.0)
        # damage: players are not frozen by `tick freeze` (vanilla ticks them from the connection), so the hits are timed by the wall
        # clock; what is compared is whether any hit lands and the size of each hit, max(1, floor(outside distance * 2)): 0.3 outside
        # (x=20.8, edge 20.5) -> 1, 2.3 outside -> 4. Natural regeneration and the saturation effect are off so every drop in health is one border hit.
        s.cmd("effect clear Zed")
        s.cmd("gamerule natural_health_regeneration false")
        for name, x in (("damage_0_3_out", 20.8), ("damage_2_3_out", 22.8)):
            s.cmd("tp Zed 18.5 100 0.5")
            s.cmd("effect give Zed minecraft:instant_health 1 5 true")
            time.sleep(1.5)
            start_h = cons("data get entity Zed Health", 0.25).split("data: ")[-1]
            s.cmd(f"tp Zed {x} 100 0.5")
            seen = []
            for _ in range(4):  # about 1.2 s: 2-3 hits (at 4 per hit the bot must not die)
                time.sleep(0.05)
                h = cons("data get entity Zed Health", 0.2).split("data: ")[-1]
                if not seen or seen[-1] != h:
                    seen.append(h)
            vals = [float(v.rstrip("f")) for v in [start_h, *seen] if re.fullmatch(r"[0-9.]+f", v)]
            drops = sorted({round(a - b, 2) for a, b in zip(vals, vals[1:]) if a > b})
            r[name] = {"start": start_h, "hit": bool(drops), "hit_sizes": drops}
        s.cmd("gamerule natural_health_regeneration true")
        s.cmd("tp Zed 18.5 100 0.5")
        s.cmd("effect clear Zed")
        s.cmd("effect give Zed minecraft:instant_health 1 5 true")
        time.sleep(1.5)
        # placing and breaking: inside (x=19) and outside (x=21) the edge at x=20
        s.cmd("gamemode survival Zed")
        s.cmd("clear Zed")  # vanilla's bot picked up pale moss carpet the air fills knocked off (slot 0 would not hold the planks)
        s.cmd("give Zed minecraft:oak_planks 16")
        time.sleep(1.0)
        s.cmd("setblock 21 99 0 minecraft:stone")
        s.cmd("setblock 21 100 0 minecraft:dirt")
        s.cmd("setblock 19 100 0 minecraft:dirt")
        time.sleep(0.5)
        zed.hotbar(0)
        zed.look_at(21.5, 100.5, 0.5)
        zed.use_item_on(21, 100, 0, face=1)  # onto the dirt outside the border (y=101)
        time.sleep(0.8)
        r["place_outside_border"] = em.test(s, "if block 21 101 0 minecraft:oak_planks")
        zed.look_at(19.5, 100.5, 0.5)
        zed.use_item_on(19, 100, 0, face=1)
        time.sleep(0.8)
        r["place_inside_border"] = em.test(s, "if block 19 101 0 minecraft:oak_planks")
        s.cmd("gamemode creative Zed")
        time.sleep(0.3)
        zed.look_at(21.5, 100.5, 0.5)
        zed.dig(21, 100, 0)
        time.sleep(0.8)
        r["break_outside_border"] = em.test(s, "if block 21 100 0 minecraft:dirt")
        zed.look_at(19.5, 100.5, 0.5)
        zed.dig(19, 100, 0)
        time.sleep(0.8)
        r["break_inside_border"] = em.test(s, "if block 19 100 0 minecraft:air")
        # an item thrown at the border stops at it
        s.cmd("tp Zed 0.5 100 8.5")
        s.cmd("kill @e[type=item]")
        s.cmd('summon item 18.5 100 0.5 {Item:{id:"minecraft:stone",count:1},Motion:[0.6,0.0,0.0],PickupDelay:32767}')
        time.sleep(3.0)
        r["item_at_border_pos"] = cons("data get entity @e[type=item,limit=1] Pos")
        # Resting item: vanilla moves it only on ticks where (tickCount + id) % 4 == 0 while gravity keeps adding to Motion.y, so the sampled y
        # (-0.04 .. -0.16) depends on the entity id and the tick phase: compare only x/z and the sign of y.
        # The x/z motion of a resting item decays by friction only on the ticks it moves (entity id phase), so its size (1e-7 .. 1e-6) is not a
        # property of the server: compare whether it is negligible (< 1e-3, the item stopped at the border), and the sign of y.
        m = [float(v) for v in re.findall(r"(-?\d+(?:\.\d+)?(?:E-?\d+)?)d", cons("data get entity @e[type=item,limit=1] Motion").split("data: ")[-1])]
        r["item_at_border_motion"] = [abs(m[0]) < 1e-3, abs(m[2]) < 1e-3, m[1] <= 0] if len(m) == 3 else m
        # a world border lerp and its save/load
        s.cmd("worldborder center 3 4")
        s.cmd("worldborder set 60")
        s.cmd("worldborder damage amount 1.5")
        s.cmd("worldborder damage buffer 2")
        s.cmd("worldborder warning distance 7")
        s.cmd("worldborder warning time 9")
        r["border_before_restart"] = cons("worldborder get")
        zed.close()
        bots.remove(zed)
        s.cmd("save-all flush")
        time.sleep(3)
        s.cmd("stop")
        s.p.wait(timeout=120)
        import queue
        s.q = queue.Queue()
        s.p = subprocess.Popen(s.p.args, cwd=s.dir, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, bufsize=1)
        threading.Thread(target=s._pump, daemon=True).start()
        s.ready(300)
        time.sleep(1.0)
        r["border_after_restart"] = cons("worldborder get")
        r["border_after_restart_damage"] = cons("worldborder damage amount")
        r["border_after_restart_buffer"] = cons("worldborder damage buffer")
        r["border_after_restart_warn"] = cons("worldborder warning distance") + " / " + cons("worldborder warning time")
    except BaseException as e:  # noqa: BLE001
        r["_failure"] = f"{type(e).__name__}: {e}"
    finally:
        finish(s, bots)
    return r


# ----------------------------------------------------------------------------------------------- boot: ticking range
def boot_range(perf, kind, base):
    r = {}
    s = boot(perf, kind, base / "range", vd=6, sd=3, gamemode="creative")
    bots = []

    def cons(cmd, settle=0.5):
        return " | ".join(so.clean(l) for l in so.console(s, cmd, settle))

    try:
        s.ready(300)
        for c in ("gamerule spawn_mobs false", "gamerule send_command_feedback false", "gamerule advance_time false"):
            s.cmd(c)
        zed = Bot("Zed").connect("127.0.0.1", s.port, timeout=60)
        bots.append(zed)
        s.cmd("tp Zed 8.5 100 8.5")
        time.sleep(6.0)
        for dx in range(0, 7):
            s.cmd(f'summon item {8 + 16 * dx}.5 200 8.5 {{Item:{{id:"minecraft:stone",count:1}},NoGravity:1b,PickupDelay:32767,Tags:["r{dx}"]}}')
        time.sleep(0.5)
        s.cmd("tick freeze")
        time.sleep(0.5)
        s.cmd("tick step 60")
        time.sleep(3.0)
        for dx in range(0, 7):
            r[f"age_chunk_{dx}"] = cons(f"data get entity @e[tag=r{dx},limit=1] Age", 0.4)
        s.cmd("tick unfreeze")
    except BaseException as e:  # noqa: BLE001
        r["_failure"] = f"{type(e).__name__}: {e}"
    finally:
        finish(s, bots)
    return r


# ----------------------------------------------------------------------------------------------- boot: enable-status
def boot_status_off(perf, kind, base):
    """`enable-status=false` / `[networking.java] enable_status = false`: a status handshake gets no reply (the
    observable result is the error class or an empty answer), the legacy ping gets no reply (times out on both) and a login still works."""
    r = {}
    s = boot(perf, kind, base / "status_off", {"enable-status": "false"}, {("networking.java", "enable_status"): "false"})
    bots = []
    try:
        s.ready(300)
        time.sleep(1.0)
        try:
            js, pong = so.status(s.port, 0)
            r["status_reply"] = {"json_keys": sorted(js), "pong": pong}
        except BaseException as e:  # noqa: BLE001 - the failure class is the observable result
            r["status_reply"] = f"<{type(e).__name__}>"
        r["legacy_ping"] = so.legacy_ping(s.port)
        zed = Bot("Zed").connect("127.0.0.1", s.port, timeout=60)
        bots.append(zed)
        time.sleep(1.0)
        r["login_works"] = True
    except BaseException as e:  # noqa: BLE001
        r["_failure"] = f"{type(e).__name__}: {e}"
    finally:
        finish(s, bots)
    return r


def boot_enforce_wl(perf, kind, base):
    """`enforce-whitelist=true`: (SRVC-03, SRVC-05) a connected player that is not on the list is kicked when `whitelist on` runs and when it
    is removed from the list; a listed player stays; the console feedback of each step is compared."""
    r = {}
    s = boot(perf, kind, base / "enforce_wl", {"enforce-whitelist": "true", "white-list": "false"}, {("", "enforce_whitelist"): "true"})
    bots = []

    def kicked(b):
        end = time.time() + 6
        while time.time() < end and not b.closed:
            time.sleep(0.2)
        return str(b.closed)[:200] if b.closed else "stayed"
    try:
        s.ready(300)
        time.sleep(1.0)
        zed = Bot("Zed").connect("127.0.0.1", s.port, timeout=60)
        bots.append(zed)
        time.sleep(1.0)
        r["on_console"] = [so.clean(l) for l in so.console(s, "whitelist on")]
        r["unlisted_kicked_on_enable"] = kicked(zed)
        r["off_console"] = [so.clean(l) for l in so.console(s, "whitelist off")]
        r["add_console"] = [so.clean(l) for l in so.console(s, "whitelist add Zed")]
        zed2 = Bot("Zed").connect("127.0.0.1", s.port, timeout=60)
        bots.append(zed2)
        time.sleep(1.0)
        r["on2_console"] = [so.clean(l) for l in so.console(s, "whitelist on")]
        r["listed_stays_on_enable"] = kicked(zed2) if False else ("stayed" if not zed2.closed else str(zed2.closed)[:200])
        r["remove_console"] = [so.clean(l) for l in so.console(s, "whitelist remove Zed")]
        r["listed_kicked_on_remove"] = kicked(zed2)
        r["list_after"] = [so.clean(l) for l in so.console(s, "list")]
    except BaseException as e:  # noqa: BLE001
        r["_failure"] = f"{type(e).__name__}: {e}"
    finally:
        finish(s, bots)
    return r


def boot_border_edge(perf, kind, base):
    """SRVC-10 (and entity/border collision): a border whose edge lies exactly on a block boundary (`center 0.0 0.0`, size 40: edge at
    x=20) and one that does not (size 40.6: edge at 20.3, the collision shape is rounded outwards to 21). A survival bot places and
    breaks at x=19 (inside) and x=20 (outside); items pushed at the +x, -x, +z and -z edges stop with their box at the collision
    shape (as does an armor stand); an item that starts just outside the border but outside the collision shape enters, one inside the
    shape (`Level.noCollision` false: no physics) is pushed about and does not."""
    r = {}
    s = boot(perf, kind, base / "border_edge", vd=4, sd=3, gamemode="creative")
    bots = []

    def cons(cmd, settle=0.5):
        return " | ".join(so.clean(l) for l in so.console(s, cmd, settle))

    def pos(tag):
        return [round(float(v), 4) for v in re.findall(r"(-?\d+(?:\.\d+)?(?:E-?\d+)?)d", cons(f"data get entity @e[tag={tag},limit=1] Pos").split("data: ")[-1])]

    try:
        s.ready(300)
        for c in ("gamerule spawn_mobs false", "gamerule send_command_feedback false", "gamerule advance_time false", "time set 6000",
                  "forceload add -40 -40 40 40"):
            s.cmd(c)
        time.sleep(3)
        for c in ("fill -35 99 -35 35 99 35 stone", "fill -35 100 -35 35 105 35 air", "fill -35 106 -35 35 110 35 air", "setworldspawn 0 100 0",
                  "kill @e[type=item]", "worldborder center 0.0 0.0", "worldborder set 40", "worldborder damage amount 0", "difficulty peaceful"):
            s.cmd(c)
        time.sleep(1.0)
        r["border_center_feedback"] = cons("worldborder get")
        zed = Bot("Zed").connect("127.0.0.1", s.port, timeout=60)
        bots.append(zed)
        time.sleep(1.5)
        s.cmd("gamemode survival Zed")
        s.cmd("tp Zed 18.5 100 0.5")
        time.sleep(1.0)
        s.cmd("kill @e[type=item]")
        s.cmd("clear Zed")
        s.cmd("give Zed minecraft:oak_planks 16")
        time.sleep(1.0)
        for x in (19, 20):
            s.cmd(f"setblock {x} 100 0 minecraft:dirt")
        time.sleep(0.5)
        zed.hotbar(0)
        for x in (20, 19):
            zed.look_at(x + 0.5, 100.5, 0.5)
            zed.use_item_on(x, 100, 0, face=1)
            time.sleep(0.8)
            r[f"place_on_x{x}"] = em.test(s, f"if block {x} 101 0 minecraft:oak_planks")
        s.cmd("gamemode creative Zed")
        time.sleep(0.3)
        for x in (20, 19):
            zed.look_at(x + 0.5, 100.5, 0.5)
            zed.dig(x, 100, 0)
            time.sleep(0.8)
            r[f"break_x{x}"] = em.test(s, f"if block {x} 100 0 minecraft:air")
        s.cmd("fill 17 100 -2 21 102 2 air")
        s.cmd("tp Zed 0.5 100 8.5")
        for size, name in (("40", "whole"), ("40.6", "frac")):
            s.cmd("kill @e[type=item]")
            s.cmd("kill @e[type=armor_stand]")
            s.cmd(f"worldborder set {size}")
            time.sleep(0.5)
            item = 'Item:{id:"minecraft:stone",count:1},PickupDelay:32767'
            for tag, x, z, mx, mz in (("e", 18.5, 0.5, 0.6, 0.0), ("w", -18.5, 0.5, -0.6, 0.0), ("s", 0.5, 18.5, 0.0, 0.6), ("n", 4.5, -18.5, 0.0, -0.6)):
                s.cmd(f'summon item {x} 100 {z} {{{item},Motion:[{mx},0.0,{mz}],Tags:["{tag}"]}}')
            s.cmd('summon armor_stand 18.5 100 4.5 {Motion:[0.9,0.0,0.0],Tags:["a"]}')
            # an entity that starts outside the border is not stopped by it
            s.cmd(f'summon item 20.6 100 6.5 {{{item},Motion:[-0.6,0.0,0.0],Tags:["o"]}}')
            time.sleep(3.0)
            for tag, axis in (("e", 0), ("w", 0), ("s", 2), ("n", 2), ("a", 0)):
                p = pos(tag)
                r[f"{name}_stop_{tag}"] = p[axis] if len(p) == 3 else p
            p = pos("o")
            # inside the collision shape (whole: x >= 20) the item has no physics and is pushed by a random amount: only the side is compared
            r[f"{name}_outside_item_entered"] = (p[0] < 20.0) if len(p) == 3 else p
    except BaseException as e:  # noqa: BLE001
        r["_failure"] = f"{type(e).__name__}: {e}"
    finally:
        finish(s, bots)
    return r


BOOTS = {"border_edge": boot_border_edge, "opl1": lambda p, k, b: boot_opl(p, k, b, 1), "opl2": lambda p, k, b: boot_opl(p, k, b, 2),
         "opl3": lambda p, k, b: boot_opl(p, k, b, 3), "opl4": lambda p, k, b: boot_opl(p, k, b, 4),
         "misc": boot_misc, "border": boot_border, "range": boot_range, "status_off": boot_status_off, "enforce_wl": boot_enforce_wl}

ROWS = {"SRVC-02": ("opl1.", "misc.levelname"), "SRVC-03": ("opl1.", "opl2.", "opl3.", "opl4.", "enforce_wl."), "SRVC-04": ("misc.lan", "misc.publish", "opl", "status_off."),
        "SRVC-05": ("opl",), "SRVC-06": ("range.",), "SRVC-07": ("range.",), "SRVC-08": ("misc.shutdown", "misc.lan", "misc.publish"),
        "SRVC-09": ("misc.log",), "SRVC-10": ("border.", "border_edge.")}


def _help_line(v):
    """A `/help` usage line; the alternatives of `/gamerule` are sorted, because vanilla lists them in the order of a `HashMap` that changes
    on every run (the three vanilla boots here disagree with each other). Every other line is compared as it is."""
    if v.startswith('"/gamerule'):
        return re.sub(r"[(\[]([^()\[\]]*\|[^()\[\]]*)[)\]]", lambda m: m.group(0)[0] + "|".join(sorted(m.group(1).split("|"))) + m.group(0)[-1], v)
    return v


def _norm(v):
    if isinstance(v, str):
        return re.sub(r"\[/?\d+\.\d+\.\d+\.\d+:\d+\]", "[ip]", v)
    return v


def run(lab, fresh, show):
    import perf
    perf.PUMPKIN_BIN = Path(os.environ.get("PUMPKIN_BIN", lab.ROOT / "target" / "parity" / "pumpkin"))
    out = lab.LOCAL / "l2_srvc_cfg"
    out.mkdir(parents=True, exist_ok=True)
    only = [x for x in os.environ.get("L2CFG_ONLY", "").split(",") if x] or list(BOOTS)
    key = lab.sha(lab.jar_id(), Path(perf.__file__).read_text(), Path(so.__file__).read_text(), Path(L.__file__).read_text(), Path(__file__).read_text())[:16]
    cache = out / f"vanilla-{key}.json"
    vcache = json.loads(cache.read_text()) if cache.exists() and not fresh else {}
    pres = {}
    for b in only:
        if b not in vcache:
            vcache[b] = BOOTS[b](perf, "vanilla", out / "vanilla")
            cache.write_text(json.dumps(vcache, indent=1, sort_keys=True, default=str))
        pres[b] = BOOTS[b](perf, "pumpkin", out / "pumpkin")
    (out / "pumpkin-last.json").write_text(json.dumps(pres, indent=1, sort_keys=True, default=str))
    bad, doc, total = [], [], 0
    for b in only:
        v, p = vcache[b], pres[b]
        for k in sorted(set(v) | set(p)):
            if k.startswith("info_"):
                print(f"  info {b}.{k}: vanilla={json.dumps(v.get(k), default=str)[:300]} pumpkin={json.dumps(p.get(k), default=str)[:300]}")
                continue
            total += 1
            a, c = json.loads(json.dumps(v.get(k, "<absent>"), default=str)), json.loads(json.dumps(p.get(k, "<absent>"), default=str))
            a, c = _norm(a), _norm(c)
            if k == "help_op" and isinstance(a, list) and isinstance(c, list):
                # `/test` lists 17 subcommands in vanilla (game test framework), 4 here (documented below)
                a, c = [_help_line(x) for x in a if not x.startswith('"/test')], [_help_line(x) for x in c if not x.startswith('"/test')]
            full = f"{b}.{k}"
            if a == c:
                if os.environ.get("L2CFG_SHOW_ALL"):
                    print(f"  == {full}: {json.dumps(a, default=str)[:200]}")
                continue
            kind = "doc" if full in DOCUMENTED or k in DOCUMENTED else "bad"
            (doc if kind == "doc" else bad).append(full)
            print(f"  {'~=' if kind == 'doc' else '!='} {full}\n      vanilla: {json.dumps(a, default=str)[:600]}\n      pumpkin: {json.dumps(c, default=str)[:600]}")
    print(f"[l2_srvc_cfg] {total} checks, {len(doc)} documented, {len(bad)} undocumented: {', '.join(bad)}")
    return {"cases": total, "mismatches": len(bad)}
