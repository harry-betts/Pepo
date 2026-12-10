"""L3 gap coverage for SRVC-03/05/06/08/09/10 that `l2_srvc` / `l2_srvc_cfg` do not reach (vanilla 26.3 vs the real `pumpkin` binary,
offline mode, same seed, headless bots).

BOOTS
  access     `whitelist.json` edited on disk + `whitelist reload`; `ops.json` with `bypassesPlayerLimit` true / false under
             `max-players=1`; an operator joins a white-listed server without a list entry (SRVC-03, SRVC-05)
  transfer   `accepts-transfers=false`: a handshake with the transfer intent is refused; `true`: it logs in (SRVC-03)
  links      `bug-report-link`: the `server_links` configuration packet (SRVC-08)
  overload   the server process is stopped for 6 s: the "Can't keep up!" warning (SRVC-06)
  opslog     an operator's command in the console log, `/debug start|stop` and `/debug function` feedback (SRVC-09), also with `log_admin_commands` false (CMD-07)
  lerp       a tick-stepped world border lerp and an item entity beyond the border (SRVC-10)

Run: python3 tools/parity/parity.py l3_srvc_more   (vanilla cached by jar + source, --fresh reruns). Env L3SRVC_ONLY=<boot,..>."""
import json
import os
import queue
import re
import signal
import subprocess
import sys
import threading
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent / "bot"))
import server_ops as so  # noqa: E402
import l2_srvc_cfg as C  # noqa: E402
from client import Bot  # noqa: E402
from proto import offline_uuid  # noqa: E402

NAME = "l3_srvc_more"
AREA = "SRVC-03/05/06/08/09/10 L3: list reload, bypass rules, transfers, server links, overload warning, command log, debug, border lerp"
SEED = so.SEED
DOCUMENTED = {}


def lines(s, cmd, settle=0.6):
    """Console answer of `cmd`; the log lines of connections that end meanwhile (a refused login's `lost connection` line, its reason,
    vanilla's `handleDisconnection() called twice`) are not part of the answer."""
    return [t for t in (so.clean(l) for l in so.console(s, cmd, settle))
            if "lost connection" not in t and not t.startswith(("Reason:", "handleDisconnection", "Closing connection"))]


def join(s, name, bots, intent=2):
    try:
        b = Bot(name).connect("127.0.0.1", s.port, timeout=40, intent=intent)
    except Exception as e:  # noqa: BLE001 - the refusal payload is the result
        return re.sub(r"\s+", " ", str(e)).replace(name, "<name>")
    bots.append(b)
    time.sleep(0.8)
    return "joined" if not b.closed else str(b.closed)[:200]


def close(bots):
    for b in list(bots):
        try:
            b.close()
        except Exception:  # noqa: BLE001
            pass
    bots.clear()
    time.sleep(1.0)


def restart(s):
    s.cmd("stop")
    s.p.wait(timeout=120)
    s.q = queue.Queue()
    s.p = subprocess.Popen(s.p.args, cwd=s.dir, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, bufsize=1)
    threading.Thread(target=s._pump, daemon=True).start()
    s.ready(300)
    time.sleep(1.0)


def uid(name):
    h = str(offline_uuid(name)) if not isinstance(offline_uuid(name), (bytes, bytearray)) else offline_uuid(name).hex()
    h = h.replace("-", "")
    return f"{h[:8]}-{h[8:12]}-{h[12:16]}-{h[16:20]}-{h[20:]}"


def boot_access(perf, kind, base):
    r = {}
    s = C.boot(perf, kind, base / "access", {"max-players": "1"}, {("networking.java", "max_players"): "1"})
    bots = []
    data = s.dir if kind == "vanilla" else s.dir / "data"
    try:
        s.ready(300)
        time.sleep(1.0)
        (data / "whitelist.json").write_text(json.dumps([{"uuid": uid("Lee"), "name": "Lee"}]))
        r["reload"] = lines(s, "whitelist reload")
        r["list_after_file_edit"] = lines(s, "whitelist list")
        lines(s, "whitelist on")
        r["unlisted_after_reload"] = join(s, "Zed", bots)
        close(bots)
        r["listed_after_reload"] = join(s, "Lee", bots)
        close(bots)
        lines(s, "whitelist off")
        (data / "ops.json").write_text(json.dumps([
            {"uuid": uid("Opy"), "name": "Opy", "level": 4, "bypassesPlayerLimit": True},
            {"uuid": uid("Opn"), "name": "Opn", "level": 4, "bypassesPlayerLimit": False}]))
        (data / "banned-players.json").write_text(json.dumps([{"uuid": uid("Ben"), "name": "Ben", "created": "2026-01-01 00:00:00 +0000",
                                                               "source": "Server", "expires": "forever", "reason": "from file"}]))
        restart(s)
        r["banned_in_file"] = join(s, "Ben", bots)
        r["banlist_from_file"] = lines(s, "banlist players")
        close(bots)
        r["first_fills_server"] = join(s, "Zed", bots)
        r["op_without_bypass_when_full"] = join(s, "Opn", bots)
        r["op_with_bypass_when_full"] = join(s, "Opy", bots)
        r["list_when_over_full"] = lines(s, "list")
        close(bots)
        lines(s, "whitelist on")
        r["op_not_listed_with_whitelist"] = join(s, "Opn", bots)
        close(bots)
        r["non_op_not_listed_with_whitelist"] = join(s, "Zed", bots)
    except BaseException as e:  # noqa: BLE001
        r["_failure"] = f"{type(e).__name__}: {e}"
    finally:
        C.finish(s, bots)
    return r


def boot_transfer(perf, kind, base):
    r = {}
    for flag in ("false", "true"):
        s = C.boot(perf, kind, base / f"transfer_{flag}", {"accepts-transfers": flag}, {("", "accepts_transfers"): flag})
        bots = []
        try:
            s.ready(300)
            time.sleep(1.0)
            r[f"transfer_join_{flag}"] = join(s, "Zed", bots, intent=3)
            close(bots)
            r[f"normal_join_{flag}"] = join(s, "Zed", bots)
        except BaseException as e:  # noqa: BLE001
            r["_failure"] = f"{type(e).__name__}: {e}"
        finally:
            C.finish(s, bots)
    return r


def boot_links(perf, kind, base):
    r = {}
    url = "https://example.invalid/bugs"
    s = C.boot(perf, kind, base / "links", {"bug-report-link": url}, {("server_links", "bug_report"): f'"{url}"'})
    bots, got = [], []
    orig = Bot._handle

    def handle(self, pid, payload):
        from proto import CB_NAME
        if self.state == "config" and CB_NAME["config"].get(pid) == "server_links":
            got.append(payload.hex())
        return orig(self, pid, payload)
    Bot._handle = handle
    try:
        s.ready(300)
        time.sleep(1.0)
        def players():
            js, _ = so.status(s.port, 0)
            p = js.get("players", {})
            return [p.get("online"), sorted(x["name"] for x in p.get("sample", [])), js.get("description") if kind == "vanilla" else
                    (js.get("description", {}).get("text") if isinstance(js.get("description"), dict) else js.get("description"))]
        r["status_before"] = players()[:2]
        r["join"] = join(s, "Zed", bots)
        r["server_links"] = got
        time.sleep(7.0)  # vanilla rebuilds the cached status every 5 s
        r["status_with_player"] = players()[:2]
        close(bots)
        time.sleep(7.0)
        r["status_after_leave"] = players()[:2]
    except BaseException as e:  # noqa: BLE001
        r["_failure"] = f"{type(e).__name__}: {e}"
    finally:
        Bot._handle = orig
        C.finish(s, bots)
    return r


def boot_overload(perf, kind, base):
    r = {}
    s = C.boot(perf, kind, base / "overload")
    try:
        s.ready(300)
        time.sleep(12.0)  # past the start-up catch-up and the 10 s + 100 tick warning interval
        C.grab(s, 1.0)
        os.kill(s.p.pid, signal.SIGSTOP)
        time.sleep(6.0)
        os.kill(s.p.pid, signal.SIGCONT)
        got = [so.clean(l) for l in C.grab(s, 3.0) if "keep up" in l]
        r["overload_warning"] = [re.sub(r"\d+", "#", g) for g in got]
        ms = [int(x) for g in got for x in re.findall(r"Running (\d+)ms", g)]
        r["overload_behind_in_range"] = bool(ms) and 4000 <= ms[0] <= 8000
    except BaseException as e:  # noqa: BLE001
        r["_failure"] = f"{type(e).__name__}: {e}"
    finally:
        C.finish(s, [])
    return r


def boot_opslog(perf, kind, base):
    r = {}
    s = C.boot(perf, kind, base / "opslog")
    bots = []
    try:
        s.ready(300)
        time.sleep(1.0)
        join(s, "Zed", bots)
        zed = bots[0]
        lines(s, "op Zed")
        C.grab(s, 0.5)
        r["op_reply_gamemode"] = C.chat_command(zed, "gamemode creative")
        got = [so.clean(l) for l in C.grab(s, 1.0)]
        r["log_admin_line"] = [g for g in got if "Zed:" in g]
        r["debug_stop_idle"] = C.chat_command(zed, "debug stop")
        r["debug_start"] = C.chat_command(zed, "debug start")
        r["debug_start_again"] = C.chat_command(zed, "debug start")
        r["debug_stop"] = [re.sub(r"\d+(\.\d+)?", "#", t) for t in C.chat_command(zed, "debug stop")]
        r["debug_function_unknown"] = C.chat_command(zed, "debug function minecraft:nothing")
        C.grab(s, 0.5)
        lines(s, "gamerule log_admin_commands false")
        C.chat_command(zed, "gamemode survival")
        r["log_admin_line_rule_off"] = [so.clean(l) for l in C.grab(s, 1.0) if "Zed:" in l]
        lines(s, "kick Zed done")
    except BaseException as e:  # noqa: BLE001
        r["_failure"] = f"{type(e).__name__}: {e}"
    finally:
        C.finish(s, bots)
    return r


def boot_lerp(perf, kind, base):
    r = {}
    s = C.boot(perf, kind, base / "lerp", vd=4, sd=3, gamemode="creative")

    def cons(cmd, settle=0.5):
        return " | ".join(lines(s, cmd, settle))

    try:
        s.ready(300)
        for c in ("gamerule spawn_mobs false", "gamerule advance_time false", "forceload add -48 -48 48 48", "worldborder center 0 0",
                  "worldborder set 40", "tick freeze"):
            s.cmd(c)
        time.sleep(3.0)
        r["set_lerp"] = cons("worldborder set 80 10s")
        r["get_0"] = cons("worldborder get")
        for i, n in enumerate((20, 80, 60, 60)):
            s.cmd(f"tick step {n}")
            time.sleep(n / 20 + 1.5)
            r[f"get_{i + 1}"] = cons("worldborder get")
        r["shrink"] = cons("worldborder add -40 5s")
        s.cmd("tick step 50")
        time.sleep(4.0)
        r["get_shrink_mid"] = cons("worldborder get")
        s.cmd("tick step 60")
        time.sleep(4.5)
        r["get_shrink_end"] = cons("worldborder get")
        # an item entity outside the border (size 40, edge at 20) still ticks or not
        s.cmd('summon item 40.5 100 0.5 {Item:{id:"minecraft:stone",count:1},NoGravity:1b,PickupDelay:32767,Tags:["out"]}')
        s.cmd('summon item 2.5 100 0.5 {Item:{id:"minecraft:stone",count:1},NoGravity:1b,PickupDelay:32767,Tags:["in"]}')
        s.cmd("tick step 40")
        time.sleep(3.5)
        r["age_outside_border"] = cons("data get entity @e[tag=out,limit=1] Age")
        r["age_inside_border"] = cons("data get entity @e[tag=in,limit=1] Age")
        s.cmd("tick unfreeze")
    except BaseException as e:  # noqa: BLE001
        r["_failure"] = f"{type(e).__name__}: {e}"
    finally:
        C.finish(s, [])
    return r


BOOTS = {"access": boot_access, "transfer": boot_transfer, "links": boot_links, "overload": boot_overload, "opslog": boot_opslog, "lerp": boot_lerp}


def run(lab, fresh, show):
    import perf
    perf.PUMPKIN_BIN = Path(os.environ.get("PUMPKIN_BIN", lab.ROOT / "target" / "parity" / "pumpkin"))
    out = lab.LOCAL / NAME
    out.mkdir(parents=True, exist_ok=True)
    only = [x for x in os.environ.get("L3SRVC_ONLY", "").split(",") if x] or list(BOOTS)
    key = lab.sha(lab.jar_id(), Path(perf.__file__).read_text(), Path(so.__file__).read_text(), Path(C.__file__).read_text(), Path(__file__).read_text())[:16]
    cache = out / f"vanilla-{key}.json"
    vcache = json.loads(cache.read_text()) if cache.exists() and not fresh else {}
    pres, bad, doc, total = {}, [], [], 0
    for b in only:
        if b not in vcache:
            vcache[b] = BOOTS[b](perf, "vanilla", out / "vanilla")
            cache.write_text(json.dumps(vcache, indent=1, sort_keys=True, default=str))
        pres[b] = BOOTS[b](perf, "pumpkin", out / "pumpkin")
        v, p = vcache[b], pres[b]
        for k in sorted(set(v) | set(p)):
            total += 1
            a, c = (C._norm(json.loads(json.dumps(x.get(k, "<absent>"), default=str))) for x in (v, p))
            full = f"{b}.{k}"
            if a == c:
                if os.environ.get("L3SRVC_SHOW_ALL"):
                    print(f"  == {full}: {json.dumps(a)[:300]}")
                continue
            (doc if full in DOCUMENTED else bad).append(full)
            print(f"  {'~=' if full in DOCUMENTED else '!='} {full}\n      vanilla: {json.dumps(a)[:700]}\n      pumpkin: {json.dumps(c)[:700]}")
    (out / "pumpkin-last.json").write_text(json.dumps(pres, indent=1, sort_keys=True, default=str))
    print(f"[{NAME}] {total} checks, {len(doc)} documented, {len(bad)} undocumented: {', '.join(bad)}")
    return {"cases": total, "mismatches": len(bad)}
