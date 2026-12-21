"""Server-mode compatibility matrix (E2EX-08): the same short bot session on real vanilla 26.3 and the real `pumpkin`
binary for each server-configuration variant, comparing what the client observes.

Variants (all offline mode, fixed seed, one session each per server):
  compress_-1 / _0 / _64 / _256   vanilla `network-compression-threshold` = Pumpkin `[networking.java.compression]`
                                  (-1 = `enabled = false`; otherwise `enabled = true`, `threshold = N`)
  status_off                      vanilla `enable-status=false` = Pumpkin `[networking.java] enable_status = false`: the server-list ping
                                  must go unanswered on both (`status_ping` check).
Skipped, never run (documented in the output): online-mode=true (needs Mojang session auth), BungeeCord / Velocity /
HAProxy forwarding (needs a proxy in front), `prevent-proxy-connections` (needs online mode).

Session: bot joins; waits 40 ticks (2 s); sends a chat line; the console does `setblock` next to the bot; bot disconnects.
Observables per server (a check is the same on both or a MISMATCH):
  joined                 the bot reached the play state
  compression_threshold  the threshold the server negotiated (-1 = no login_compression packet)
  play_packets           SET of clientbound play packet names seen in the first 40 ticks (keep_alive / ping / set_time and
                         entity movement removed as timing noise); a difference lists the names only one side sent
  chat_echo              a player_chat / disguised_chat / system_chat packet carrying the message text came back
  block_update           a block_update (or section_blocks_update) for the setblock position with the state id
  disconnect_clean       after the bot closes, `execute if entity @a[name=...]` reports no player
  status_ping            handshake + status request answered with a JSON document (True) or not (False)

Run: python3 tools/parity/parity.py e2e_modes     (about 3-4 minutes: 10 short server runs)
Env: PUMPKIN_BIN (default target/parity/pumpkin), PARITY_XMX, E2E_MODES_ONLY=<variant,...>
Result: .local/parity/e2e_modes/last.json
"""
import json
import os
import queue
import re
import socket
import struct
import sys
import time
from pathlib import Path

PARITY = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(PARITY / "bot"))
sys.path.insert(0, str(PARITY))
sys.path.insert(0, str(Path(__file__).resolve().parent))
from client import Bot  # noqa: E402
from proto import PROTOCOL, SB, CB_NAME, W, Buf, Framer, offline_uuid  # noqa: E402

NAME = "e2e_modes"
AREA = "server modes: compression thresholds, enable-status (vanilla vs Pumpkin, one bot session each)"

SEED = 12345
USER = "ModeBot"
MSG = "hello_e2e_modes_42"
NOISE = {"keep_alive", "ping", "set_time", "move_entity_pos", "move_entity_pos_rot", "move_entity_rot", "teleport_entity",
         "entity_position_sync", "rotate_head", "set_entity_motion", "update_attributes", "set_health", "award_stats"}

VARIANTS = [
    ("compress_-1", {"threshold": -1}),
    ("compress_0", {"threshold": 0}),
    ("compress_64", {"threshold": 64}),
    ("compress_256", {"threshold": 256}),
    ("status_off", {"threshold": 256, "enable_status": False}),
]
# L3: login-phase variants (no play session): what the server answers to a login start (`hello_probe`). `online_hello` = online-mode=true
# (vanilla) / `online_mode = true` + `encryption = true` (Pumpkin): the encryption request must carry the same fields; `encryption_offline` =
# offline mode, Pumpkin with its default `encryption = true` (vanilla sends no encryption request offline).
HELLO_VARIANTS = [
    ("online_hello", {"threshold": 256, "online": True}),
    ("encryption_offline", {"threshold": 256, "pumpkin_encryption": True}),
]
# Only variants that need a Mojang session or a proxy stay unrun. The 26.3 client sees nothing of the proxy modes (D187); online mode
# is covered up to the encryption request by `online_hello`.
SKIPPED = [
    ("online_mode_authentication", "the Mojang session server round trip (`hasJoined`) needs a real account; the login up to the encryption request is `online_hello` (D186)"),
    ("bungeecord_forwarding", "D187: vanilla 26.3 has no BungeeCord forwarding, there is nothing to compare; the 26.3 client sees no difference"),
    ("velocity_forwarding", "D187: vanilla 26.3 has no Velocity forwarding, there is nothing to compare; the 26.3 client sees no difference"),
    ("haproxy_protocol", "D187: vanilla 26.3 has no PROXY-protocol decoder, there is nothing to compare; the 26.3 client sees no difference"),
    ("prevent_proxy_connections", "D187: vanilla's `prevent-proxy-connections` is the `hasJoined` call with the client address: only reachable with a real Mojang account"),
]


LAST_PING_ERROR = {}


def status_ping(port):
    """True when a status request is answered with a JSON document, False otherwise (closed / timeout / garbage)."""
    try:
        with socket.create_connection(("127.0.0.1", port), timeout=6) as s:
            s.settimeout(6)
            w = W().varint(PROTOCOL).string("127.0.0.1").u16(port).varint(1).bytes()
            out = b""
            for pid, body in ((0, w), (0, b"")):
                data = bytes([pid]) + body
                out += bytes([len(data)]) + data
            s.sendall(out)                                # one write, like a real client (vanilla drops the split form)
            buf = b""
            n = shift = 0
            while True:
                b = s.recv(1)
                if not b:
                    LAST_PING_ERROR[port] = "connection closed before the status response length"
                    return False
                buf += b
                n |= (b[0] & 0x7F) << shift
                shift += 7
                if not b[0] & 0x80:
                    break
            data = b""
            while len(data) < n:
                part = s.recv(n - len(data))
                if not part:
                    LAST_PING_ERROR[port] = "connection closed inside the status response"
                    return False
                data += part
            r = Buf(data)
            pid = r.varint()
            if pid != 0:
                LAST_PING_ERROR[port] = f"first packet id {pid} (hex {data[:24].hex()})"
                return False
            js = json.loads(r.string())
            if not (isinstance(js, dict) and "version" in js):
                LAST_PING_ERROR[port] = f"status JSON without version: {str(js)[:100]}"
            return isinstance(js, dict) and "version" in js
    except Exception as e:  # noqa: BLE001 - any failure = not answered
        LAST_PING_ERROR[port] = f"{type(e).__name__}: {str(e)[:120]}"
        return False


def drain(s):
    try:
        while True:
            s.q.get_nowait()
    except queue.Empty:
        pass


def test(s, what, timeout=6):
    drain(s)
    s.cmd(f"execute {what}")
    end = time.time() + timeout
    while time.time() < end:
        try:
            l = s.q.get(timeout=0.5)
        except queue.Empty:
            continue
        if "Test passed" in l:
            return True
        if "Test failed" in l:
            return False
    return None


def start(perf, lab, e2e_import, kind, var):
    """Boot the server of `kind` configured for the variant."""
    thr = var["threshold"]
    base = lab.LOCAL / "worlds" / f"modes-{kind}"
    if kind == "vanilla":
        props = {"network-compression-threshold": str(thr), "enforce-secure-profile": "false", "spawn-protection": "0"}
        # always written: the world dir is reused, so a previous status_off run would leave `false` behind
        props["enable-status"] = "true" if var.get("enable_status", True) else "false"
        props["online-mode"] = "true" if var.get("online") else "false"
        jvm = [f"-Xmx{os.environ.get('PARITY_XMX', '1536m')}", "-XX:+UseG1GC"]
        s = perf.Server("vanilla", base, seed=SEED, jvm=jvm, vd=4, sd=3, props=props)
    else:
        edits = [("networking.java.compression", "enabled", "false" if thr < 0 else "true")]
        if thr >= 0:
            edits.append(("networking.java.compression", "threshold", str(thr)))
        if not var.get("enable_status", True):
            edits.append(("networking.java", "enable_status", "false"))
        if var.get("online"):
            edits += [("networking.java", "online_mode", "true"), ("networking.java", "encryption", "true")]
        elif var.get("pumpkin_encryption"):
            edits.append(("networking.java", "encryption", "true"))
        s = e2e_import.launch_pumpkin(perf, lab, base, edits=edits, vd=4, sd=3)
    s.ready(timeout=240)
    return s


def session(s):
    """One bot session; returns the observables dict."""
    obs = {}
    # vanilla builds its status (`MinecraftServer.status`) only after printing "Done": a ping in that window is closed
    obs["status_ping"] = False
    for _ in range(6):
        obs["status_ping"] = status_ping(s.port)
        if obs["status_ping"]:
            break
        time.sleep(0.7)
    if not obs["status_ping"]:
        obs["status_ping_error"] = LAST_PING_ERROR.get(s.port, "closed or not a JSON status document")
    for c in ("gamerule send_command_feedback false", "gamerule spawn_mobs false", "time set 6000", "gamerule advance_time false"):
        s.cmd(c)
    time.sleep(0.5)
    try:
        b = Bot(USER).connect("127.0.0.1", s.port, timeout=60)
    except Exception as e:  # noqa: BLE001
        obs["joined"] = False
        obs["join_error"] = f"{type(e).__name__}: {str(e)[:120]}"
        return obs
    obs["joined"] = True
    try:
        obs["compression_threshold"] = b.f.threshold
        time.sleep(2.0)                                   # 40 ticks
        names = {e[1] for e in b.log}
        obs["play_packets"] = sorted(names - NOISE)
        # diagnostics for a play_packets DIFF (not compared): how often each name came, and the samples of block_entity_data
        counts = {}
        for e in b.log:
            counts[e[1]] = counts.get(e[1], 0) + 1
        obs["_play_counts"] = {k: v for k, v in sorted(counts.items()) if k not in NOISE}
        obs["_bed_samples"] = [str(e[2])[:160] for e in b.log if e[1] == "block_entity_data"][:3]
        # chat: message, timestamp, salt, no signature, acknowledged offset 0, 20-bit ack bitset, checksum byte
        n0 = len(b.log)
        b.send("chat", W().string(MSG).i64(int(time.time() * 1000)).i64(0).bool(False).varint(0).raw(b"\x00\x00\x00\x00").bytes())
        time.sleep(1.2)
        needle = MSG.encode().hex()
        obs["chat_echo"] = any(e[1] in ("player_chat", "disguised_chat", "system_chat") and isinstance(e[3], str) and needle in e[3]
                               for e in b.log[n0:])
        # block update next to the bot, well above the terrain (inside the loaded chunk, empty air)
        x, z = int(b.pos[0] // 1) + 2, int(b.pos[2] // 1)
        n0 = len(b.log)
        s.cmd(f"setblock {x} 250 {z} minecraft:gold_block")
        time.sleep(1.0)
        got = None
        for e in b.log[n0:]:
            d = e[2] or {}
            if e[1] == "block_update" and tuple(d.get("pos", ())) == (x, 250, z):
                got = ("block_update", d["state"])
            elif e[1] == "section_blocks_update":
                for pos, st in d.get("blocks", []):
                    if tuple(pos) == (x, 250, z):
                        got = ("section_blocks_update", st)
        obs["block_update"] = got
        obs["block_update_packet_any"] = None if got is None else True
        obs["player_alive_in_world"] = test(s, f"if entity @a[name={USER}]")
    finally:
        try:
            b.close()
        except Exception:  # noqa: BLE001
            pass
    time.sleep(1.5)
    obs["disconnect_clean"] = test(s, f"unless entity @a[name={USER}]")
    return obs


def hello_probe(port, name="HelloProbe"):
    """Handshake (login intent) + login start on a raw socket; reads the server's first login packets until the encryption request
    (`hello`), `login_finished` or a disconnect. -> {packets_before_hello, hello_sent, server_id, public_key_len, verify_token_len,
    should_authenticate, first_final}; a socket error is reported as `error`."""
    out = {"hello_sent": False}
    try:
        with socket.create_connection(("127.0.0.1", port), timeout=10) as sock:
            sock.settimeout(10)
            f = Framer(sock)
            f.write(0, W().varint(PROTOCOL).string("127.0.0.1").u16(port).varint(2).bytes())
            f.write(SB["login"]["hello"], W().string(name).uuid(offline_uuid(name)).bytes())
            seen = []
            for _ in range(6):
                pid, payload = f.read()
                pname = CB_NAME["login"].get(pid, f"#{pid}")
                if pname == "login_compression":
                    Buf(payload).varint()   # 26.4: compression starts after login_acknowledged
                    seen.append(pname)
                    continue
                if pname == "hello":
                    r = Buf(payload)
                    r.take(8)   # 26.4: salt
                    out.update(hello_sent=True, server_id=r.string(), public_key_len=len(r.take(r.varint())),
                               verify_token_len=None, should_authenticate=r.bool())   # 26.4: no verify token
                out["first_final"] = pname
                break
            out["packets_before_hello"] = seen
    except Exception as e:  # noqa: BLE001 - reported, compared as a value
        out["error"] = f"{type(e).__name__}: {str(e)[:120]}"
    return out


def run_hello(perf, lab, e2e_import, kind, var):
    s = start(perf, lab, e2e_import, kind, var)
    try:
        time.sleep(0.5)
        return hello_probe(s.port)
    finally:
        s.stop()


def run_variant(perf, lab, e2e_import, kind, var):
    s = start(perf, lab, e2e_import, kind, var)
    try:
        return session(s), None
    finally:
        s.stop()


def run(lab, fresh=False, show=8):
    import perf
    import e2e_import
    perf.PUMPKIN_BIN = Path(os.environ.get("PUMPKIN_BIN") or str(lab.ROOT / "target" / "parity" / "pumpkin"))
    only = {x.strip() for x in os.environ.get("E2E_MODES_ONLY", "").split(",") if x.strip()}
    out = lab.LOCAL / "e2e_modes"
    out.mkdir(parents=True, exist_ok=True)
    results, cases, mism = {}, 0, 0
    CHECKS = ["joined", "compression_threshold", "play_packets", "chat_echo", "block_update", "disconnect_clean", "status_ping"]
    for name, var in VARIANTS:
        if only and name not in only:
            continue
        res = {}
        for kind in ("vanilla", "pumpkin"):
            t0 = time.time()
            try:
                res[kind], _ = run_variant(perf, lab, e2e_import, kind, var)
            except Exception as e:  # noqa: BLE001
                res[kind] = {"_failure": f"{type(e).__name__}: {str(e)[:300]}"}
            print(f"[e2e_modes] {name} {kind} done in {time.time() - t0:.0f}s", flush=True)
        results[name] = res
        v, p = res["vanilla"], res["pumpkin"]
        if "_failure" in v or "_failure" in p:
            cases += 1
            mism += 1
            print(f"  {name}: FAILURE vanilla={v.get('_failure')} pumpkin={p.get('_failure')}")
            continue
        for k in CHECKS:
            a, b = v.get(k), p.get(k)
            cases += 1
            if a == b:
                verdict = "same" if a not in (None, False) else "same (both not true)"
            else:
                mism += 1
                verdict = "DIFF"
                if k == "play_packets" and a is not None and b is not None:
                    verdict = f"DIFF only vanilla: {sorted(set(a) - set(b))}; only pumpkin: {sorted(set(b) - set(a))}"
                    print(f"    counts vanilla={v.get('_play_counts')}\n    counts pumpkin={p.get('_play_counts')}\n    block_entity_data pumpkin={p.get('_bed_samples')} vanilla={v.get('_bed_samples')}")
            shown = lambda x: x if k != "play_packets" else f"{len(x or [])} names"  # noqa: E731
            print(f"  {name:13} {k:22} vanilla={str(shown(a)):12} pumpkin={str(shown(b)):12} {verdict[:300]}")
        if v.get("join_error") or p.get("join_error"):
            print(f"  {name}: join errors vanilla={v.get('join_error')} pumpkin={p.get('join_error')}")
    for n, why in SKIPPED:
        print(f"[e2e_modes] SKIPPED {n}: {why}")
    (out / "last.json").write_text(json.dumps({"results": results, "skipped": dict(SKIPPED)}, indent=1, default=str))
    return {"cases": cases, "mismatches": mism}
