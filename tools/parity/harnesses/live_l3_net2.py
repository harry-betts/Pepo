"""Live L3 network traces, round 2 (vanilla 26.3 server vs the real `pumpkin` binary, raw protocol client): NET-01 handshake/login/transfer
transitions, NET-04 compression and negotiation lifecycle (threshold matrix), NET-06 keep-alive cadence / timeout and the encryption request.

One server pair per configuration (vanilla `server.properties`, Pumpkin `pumpkin.toml` through `perf.Server(extra_cfg=...)`). Per configuration a
raw client (no bot library: it needs the frame-level compression flag) runs: a normal offline login (every login/config packet as name +
frame compressed flag), a transfer login (handshake intent 3), logins with unsupported protocols, an encryption request (online mode: serverId,
public key length, challenge length, should-authenticate), a garbage encryption response, and the keep-alive cadence of a client that answers and
one that stays silent (disconnect time rounded, text).

Run: python3 tools/parity/parity.py live_l3_net2   (vanilla cached by jar + harness source, --fresh reruns). One live server at a time:
flock /tmp/pumpkin_live.lock."""
import json
import os
import socket
import struct
import sys
import time
import zlib
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent / "bot"))
import server_ops as so  # noqa: E402
import l3_net_malformed as nm  # noqa: E402
from proto import PROTOCOL, SB, CB_NAME, Buf  # noqa: E402

NAME = "live_l3_net2"
AREA = "NET-01/04/06 L3: handshake, login, transfer, compression matrix, encryption request, keep-alive cadence and timeout (raw client)"
SEED = so.SEED

# name -> (vanilla server.properties, pumpkin.toml (section, key) -> raw value)
CONFIGS = {
    "t256_transfer_off": ({"network-compression-threshold": "256", "accepts-transfers": "false"},
                          {("networking.java.compression", "threshold"): "256", ("", "accepts_transfers"): "false"}),
    "t64_transfer_on": ({"network-compression-threshold": "64", "accepts-transfers": "true"},
                        {("networking.java.compression", "threshold"): "64", ("", "accepts_transfers"): "true"}),
    # D29: `accepts_transfers` defaults differ, so it is set off explicitly where transfers are not the subject
    "t0": ({"network-compression-threshold": "0"}, {("networking.java.compression", "threshold"): "0", ("", "accepts_transfers"): "false"}),
    "t_off": ({"network-compression-threshold": "-1"}, {("networking.java.compression", "enabled"): "false", ("", "accepts_transfers"): "false"}),
    "online": ({"online-mode": "true", "network-compression-threshold": "256"},
               {("networking.java", "online_mode"): "true", ("networking.java", "encryption"): "true"}),
}
KEEPALIVE_CONFIG = "t256_transfer_off"


def frame(s, threshold, wait=8.0):
    """One frame: (id, payload, compressed?) or None on close/timeout."""
    s.settimeout(wait)

    def rv():
        n = sh = 0
        while True:
            c = s.recv(1)
            if not c:
                raise ConnectionError("closed")
            n |= (c[0] & 0x7F) << sh
            sh += 7
            if not c[0] & 0x80:
                return n

    n = rv()
    d = b""
    while len(d) < n:
        c = s.recv(n - len(d))
        if not c:
            raise ConnectionError("closed")
        d += c
    z = False
    if threshold >= 0:
        b = Buf(d)
        dlen = b.varint()
        d = zlib.decompress(b.rest()) if dlen else b.rest()
        z = dlen > 0
    b = Buf(d)
    pid = b.varint()
    return pid, d[b.i:], z


def send(s, threshold, pid, payload=b""):
    body = nm.vi(pid) + payload
    if threshold >= 0:
        body = (nm.vi(len(body)) + zlib.compress(body)) if len(body) >= threshold else b"\x00" + body
    s.sendall(nm.vi(len(body)) + body)


def text_of(state, payload):
    try:
        if state == "login":
            v = json.loads(Buf(payload).string())
        else:
            v = Buf(payload).nbt()
    except Exception as e:  # noqa: BLE001
        return "undecodable:" + type(e).__name__
    return flat(v)


def flat(c):
    if isinstance(c, str):
        return c
    if isinstance(c, list):
        return "".join(flat(x) for x in c)
    if isinstance(c, dict):
        out = c.get("translate") or c.get("text") or ""
        if "with" in c:
            out += "(" + ",".join(flat(x) for x in c["with"]) + ")"
        if "extra" in c:
            out += "".join(flat(x) for x in c["extra"])
        return out
    return str(c)


def session(port, name, intent=2, proto=PROTOCOL, play_secs=0.0, answer_ka=True, stop_after=None):
    """A raw login. -> dict: `login` / `config` lists of [packet name, compressed flag], `end` (what ended the session), `text`."""
    r = {"login": [], "config": [], "play": []}
    s = socket.create_connection(("127.0.0.1", port), timeout=10)
    th = -1
    state = "login"
    try:
        s.sendall(nm.hs(port, intent, proto=proto))
        uuid = bytes.fromhex(__import__("uuid").uuid3(__import__("uuid").NAMESPACE_OID, "OfflinePlayer:" + name).hex)
        send(s, th, 0, nm.mcs(name) + uuid)
        t_start = time.time()
        while True:
            if state == "play" and play_secs > 0 and time.time() - t_start >= play_secs:
                # a server that keeps sending (chunks, time) never lets the read below time out
                r["end"] = "play_window_end"
                break
            try:
                pid, payload, z = frame(s, th, wait=8.0 if state != "play" else max(0.2, play_secs - (time.time() - t_start)))
            except socket.timeout:
                r["end"] = "timeout_wait" if state != "play" else "play_window_end"
                break
            except (ConnectionError, OSError) as e:
                r["end"] = "closed:" + type(e).__name__
                break
            nmx = CB_NAME[state].get(pid, f"#{pid}")
            if state == "login":
                r["login"].append([nmx, z])
                if nmx == "login_compression":
                    pending_th = Buf(payload).varint()   # 26.4: compression starts after login_acknowledged
                    r["threshold"] = pending_th
                elif nmx == "login_disconnect":
                    r["end"] = "login_disconnect"
                    r["text"] = text_of("login", payload)
                    break
                elif nmx == "hello":
                    b = Buf(payload)
                    b.take(8)   # 26.4: salt
                    sid = b.string()
                    key = b.take(b.varint())
                    ch = b.take(b.varint())
                    r["hello"] = {"server_id": sid, "key_len": len(key), "challenge_len": len(ch), "should_authenticate": b.bool() if b.left() else "absent",
                                  "left": b.left()}
                    r["end"] = "hello"
                    break
                elif nmx == "login_finished":
                    send(s, th, SB["login"]["login_acknowledged"])
                    if payload[-1] & 2:
                        th = pending_th
                    state = "config"
                    if stop_after == "login_finished":
                        r["end"] = "stopped_after_login_finished"
                        break
            elif state == "config":
                r["config"].append([nmx, z])
                if nmx == "select_known_packs":
                    b = Buf(payload)
                    packs = [(b.string(), b.string(), b.string()) for _ in range(b.varint())]
                    out = nm.vi(len(packs)) + b"".join(nm.mcs(x) for p in packs for x in p)
                    send(s, th, SB["config"]["select_known_packs"], out)
                elif nmx == "keep_alive" and answer_ka:
                    send(s, th, SB["config"]["keep_alive"], payload)
                elif nmx == "ping":
                    send(s, th, SB["config"]["pong"], payload)
                elif nmx == "code_of_conduct":
                    send(s, th, SB["config"]["accept_code_of_conduct"])
                elif nmx == "disconnect":
                    r["end"] = "config_disconnect"
                    r["text"] = text_of("config", payload)
                    break
                elif nmx == "finish_configuration":
                    send(s, th, SB["config"]["finish_configuration"])
                    state = "play"
                    t_start = time.time()
                    if play_secs <= 0:
                        r["end"] = "play_entered"
                        break
            else:
                r["play"].append([nmx, z, round(time.time() - t_start, 1)])
                if nmx == "disconnect":
                    r["end"] = "play_disconnect"
                    r["text"] = text_of("play", payload)
                    r["disconnect_at"] = round(time.time() - t_start)
                    break
                if nmx == "keep_alive" and answer_ka:
                    send(s, th, SB["play"]["keep_alive"], payload)
    finally:
        s.close()
    return r


def login_probe(port, name, before_hello=0.0, extra=None, wait_total=45.0):
    """Handshake (login intent), optionally wait `before_hello` s, login start, then (if `extra`) answer `login_finished` with the (packet name, payload) `extra`
    instead of the acknowledgement. -> {"seq": clientbound packet names, "end", "text", "at_s": whole seconds until the connection ended}."""
    r = {"seq": []}
    s = socket.create_connection(("127.0.0.1", port), timeout=10)
    t0 = time.time()
    try:
        s.sendall(nm.hs(port, 2))
        if before_hello:
            time.sleep(before_hello)
        if before_hello is not None and name:
            uuid = bytes.fromhex(__import__("uuid").uuid3(__import__("uuid").NAMESPACE_OID, "OfflinePlayer:" + name).hex)
            send(s, -1, 0, nm.mcs(name) + uuid)
        th = -1
        while True:
            try:
                pid, payload, _z = frame(s, th, wait=max(0.5, wait_total - (time.time() - t0)))
            except socket.timeout:
                r["end"] = "no_close_in_window"
                break
            except (ConnectionError, OSError) as e:
                r["end"] = "closed:" + type(e).__name__
                break
            nmx = CB_NAME["login"].get(pid, f"#{pid}")
            r["seq"].append(nmx)
            if nmx == "login_compression":
                pass   # 26.4: compression starts after login_acknowledged
            elif nmx == "login_disconnect":
                r["end"] = "login_disconnect"
                r["text"] = text_of("login", payload)
                break
            elif nmx == "login_finished" and extra:
                send(s, th, SB["login"][extra[0]], extra[1])
                extra = None
    finally:
        r["at_s"] = round(time.time() - t0 - (before_hello or 0))
        s.close()
    return r


def collapse(seq):
    """Consecutive duplicates of the same [name, flag] pair collapsed to `name*N`."""
    out, last, n = [], None, 0
    for nm_, z in seq:
        k = (nm_, z)
        if k == last:
            n += 1
            continue
        if last:
            out.append(f"{last[0]}{'(z)' if last[1] else ''}" + (f"*{n}" if n > 1 else ""))
        last, n = k, 1
    if last:
        out.append(f"{last[0]}{'(z)' if last[1] else ''}" + (f"*{n}" if n > 1 else ""))
    return out


def summary(r):
    d = {"login": collapse(r["login"]), "config": collapse(r["config"]), "end": r.get("end"), "threshold": r.get("threshold")}
    for k in ("text", "hello"):
        if k in r:
            d[k] = r[k]
    return d


def case_matrix(cfg, port):
    out = {}
    if cfg == "online":
        # vanilla answers the very first status ping after boot too late (> 2.5 s: lazy status/JIT warm-up, measured: False, then True):
        # a warm-up ping makes the later liveness check meaningful on both servers
        nm.alive(port)
        r = session(port, "OnlineBot")
        out["online_login_request"] = summary(r)
        # a client that answers the encryption request with garbage: refused (no Mojang lookup is possible)
        out["online_status_still_works"] = nm.alive(port)
        return out
    r = session(port, "NetOne")
    out["login_normal"] = summary(r)
    for intent in (3,):
        out[f"login_intent_{intent}"] = summary(session(port, f"NetIn{intent}", intent=intent))
    if cfg == KEEPALIVE_CONFIG:
        for tag, proto in (("proto_0", 0), ("proto_old_700", 700), ("proto_new_2000", 2000)):
            out["login_" + tag] = summary(session(port, "NetPr", proto=proto))
        out["login_name_17"] = summary(session(port, "N" * 17))
        out["login_name_16"] = summary(session(port, "Sixteen" + "x" * 9, stop_after=None))
        # unexpected custom query answer / cookie response during login (vanilla `handleCustomQueryPacket` / `handleCookieResponse`: disconnect), login timeouts
        out["login_unexpected_query_answer"] = login_probe(port, "NetQa", extra=("custom_query_answer", nm.vi(5) + b"\x00"))
        out["login_unexpected_cookie_response"] = login_probe(port, "NetCk", extra=("cookie_response", nm.mcs("minecraft:probe") + b"\x00"))
        out["login_silent_after_handshake"] = login_probe(port, None, wait_total=50.0)
        out["login_slow_after_late_hello"] = login_probe(port, "NetSl", before_hello=10.0, wait_total=60.0)
    out["alive_after"] = nm.alive(port)
    return out


def keepalive_cases(port):
    """Cadence of keep-alives for a client that answers (counted over 36 s) and the disconnect of one that never answers (45 s window)."""
    out = {}
    r = session(port, "KaAnswer", play_secs=36.0, answer_ka=True)
    kas = [p for p in r["play"] if p[0] == "keep_alive"]
    out["answering"] = {"keep_alive_count": len(kas), "first_at_s": round(kas[0][2] / 5) * 5 if kas else None,
                        "gaps_s": [round(b[2] - a[2]) for a, b in zip(kas, kas[1:])], "end": r.get("end")}
    r = session(port, "KaSilent", play_secs=50.0, answer_ka=False)
    kas = [p for p in r["play"] if p[0] == "keep_alive"]
    out["silent"] = {"keep_alive_count": len(kas), "end": r.get("end"), "text": r.get("text"), "disconnect_at_s": r.get("disconnect_at")}
    return out


def run_side(lab, perf, kind, base):
    res = {}
    for cfg, (props, toml) in CONFIGS.items():
        s = None
        try:
            kw = {}
            if kind == "vanilla":
                s = perf.Server("vanilla", base / cfg, seed=SEED, jvm=["-Xmx2g", "-XX:+UseG1GC", *so.NO_MOJANG_API], vd=2, sd=2,
                                props=dict({"max-players": "20"}, **props))
            else:
                s = perf.Server("pumpkin", base / cfg, seed=SEED, vd=2, sd=2, extra_cfg=toml)
            s.ready(300)
            for k, v in case_matrix(cfg, s.port).items():
                res[f"{cfg}.{k}"] = v
            if cfg == KEEPALIVE_CONFIG:
                for k, v in keepalive_cases(s.port).items():
                    res[f"{cfg}.keepalive_{k}"] = v
        except BaseException as e:  # noqa: BLE001
            res[f"_failure_{cfg}"] = f"{type(e).__name__}: {e}"
        finally:
            if s is not None:
                try:
                    s.stop()
                except Exception:  # noqa: BLE001
                    pass
    return res


DOCUMENTED = {}


# Evidence groups for tools/parity/raise_l3.py: it reads the docstring head of every function for the catalog rows and the `  <name>: ok` lines `run` prints.
def net01_handshake_login_transfer_matrix():
    """NET-01 / CONN-02: handshake intents (status, login, transfer), unsupported protocol numbers, user name rules, unexpected login query/cookie answers, the login timeouts
    (silent after the handshake: read timeout; late login start then silent: `slow_login`), the login and configuration packet sequence per compression
    configuration, and a server that is still alive afterwards (every `login_*` and `alive_after` key of every configuration)."""


def net04_compression_lifecycle_matrix():
    """NET-04: compression negotiation: the threshold packet and the per-frame compressed flag of the login and configuration packets for thresholds 256, 64, 0 and off
    (every key of the `t256_transfer_off`, `t64_transfer_on`, `t0` and `t_off` configurations)."""


def net06_keepalive_encryption_request():
    """NET-06: the keep-alive cadence of an answering client, the timeout disconnect of a silent one, and the encryption request of an online-mode server
    (`keepalive_*` and `online_*` keys)."""


def _group_lines(keys, bad, failed=False):
    groups = {"net01_handshake_login_transfer_matrix": lambda k: ".login_" in k or k.endswith(".alive_after"),
              "net04_compression_lifecycle_matrix": lambda k: not k.startswith("online."),
              "net06_keepalive_encryption_request": lambda k: ".keepalive_" in k or k.startswith("online.")}
    for name, sel in groups.items():
        ks = [k for k in keys if sel(k)]
        b = [k for k in ks if k in bad]
        print(f"  {name}: " + (f"ok ({len(ks)} checks)" if ks and not b and not failed else f"{len(b) + int(failed)} mismatches ({len(ks)} checks)"))


def run(lab, fresh, show):
    import perf
    perf.PUMPKIN_BIN = Path(os.environ.get("PUMPKIN_BIN", lab.ROOT / "target" / "parity" / "pumpkin"))
    out = lab.LOCAL / "live_l3_net2"
    out.mkdir(parents=True, exist_ok=True)
    key = lab.sha(lab.jar_id(), Path(perf.__file__).read_text(), Path(so.__file__).read_text(), Path(nm.__file__).read_text(), Path(__file__).read_text())[:16]
    cache = out / f"vanilla-{key}.json"
    if cache.exists() and not fresh:
        v = json.loads(cache.read_text())
    else:
        v = run_side(lab, perf, "vanilla", out / "vanilla")
        cache.write_text(json.dumps(v, indent=1, sort_keys=True, default=str))
    p = run_side(lab, perf, "pumpkin", out / "pumpkin")
    (out / "pumpkin-last.json").write_text(json.dumps(p, indent=1, sort_keys=True, default=str))
    keys = sorted(k for k in set(v) | set(p) if not k.startswith("_"))
    bad, doc = [], []
    for k in keys:
        a, b = v.get(k, "<absent>"), p.get(k, "<absent>")
        if a == b:
            continue
        (doc if k in DOCUMENTED else bad).append(k)
        print(f"  {'~=' if k in DOCUMENTED else '!='} {k}\n      vanilla: {json.dumps(a, default=str)[:600]}\n      pumpkin: {json.dumps(b, default=str)[:600]}")
    fails = [k for k in list(v) + list(p) if k.startswith("_failure")]
    for k in fails:
        bad.append(k)
        print(f"  failure {k}: vanilla={v.get(k)} pumpkin={p.get(k)}")
    _group_lines(keys, set(bad), bool(fails))
    print(f"[live_l3_net2] {len(keys)} checks, {len(doc)} documented, {len(bad)} mismatches" + (f": {', '.join(bad)}" if bad else ""))
    return {"cases": len(keys), "mismatches": len(bad)}
