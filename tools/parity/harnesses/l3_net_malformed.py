"""L3 evidence for NET-02 / CONN-09 semantic serverbound validation: a matrix of malformed and out-of-state packets against vanilla 26.3
and the real `pumpkin` binary (offline mode, same seed, no gameplay).

RAW cases (a socket, no bot): invalid handshake intent, oversized host string, 6-byte VarInt length, zero length, oversized declared length,
unknown ids in status/login, invalid user names, truncated packet, status ping without request, double status request. Recorded per case:
whether the server closed the connection within 4 s, the bytes it answered (hex, lengths only for status JSON), and whether a status ping
still works afterwards (server alive).
PLAY cases (a joined bot): oversized chat, invalid enum id (client_command), hotbar slot out of range, container click with an absurd slot
list, chat with invalid UTF-8, unknown packet id, truncated play packet. Recorded: the disconnect reason text (or `stayed`), and server alive.

Run: python3 tools/parity/parity.py l3_net_malformed   (vanilla cached by jar + harness source, --fresh reruns)"""
import json
import os
import socket
import struct
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent / "bot"))
import server_ops as so  # noqa: E402
from client import Bot  # noqa: E402
from proto import PROTOCOL, SB, W  # noqa: E402

NAME = "l3_net_malformed"
AREA = "NET-02 / CONN-09 L3: malformed and out-of-state serverbound packets (raw socket and bot), disconnect behaviour and survival"
SEED = so.SEED


def vi(n):
    out = b""
    n &= 0xFFFFFFFF
    while True:
        b = n & 0x7F
        n >>= 7
        out += bytes([b | 0x80]) if n else bytes([b])
        if not n:
            return out


def pkt(pid, payload=b""):
    body = vi(pid) + payload
    return vi(len(body)) + body


def mcs(s):
    b = s.encode()
    return vi(len(b)) + b


def hs(port, intent, host="127.0.0.1", proto=PROTOCOL):
    return pkt(0, vi(proto) + mcs(host) + struct.pack(">H", port) + vi(intent))


def exchange(port, chunks, wait=4.0, close_first=False):
    """Send chunks, read until the peer closes or `wait` s pass: (closed, bytes)."""
    s = socket.create_connection(("127.0.0.1", port), timeout=10)
    data, closed = b"", False
    try:
        for c in chunks:
            s.sendall(c)
            time.sleep(0.15)
        if close_first:
            s.shutdown(socket.SHUT_WR)
        s.settimeout(0.5)
        end = time.time() + wait
        while time.time() < end:
            try:
                d = s.recv(65536)
            except socket.timeout:
                continue
            except OSError:
                closed = True
                break
            if not d:
                closed = True
                break
            data += d
    finally:
        s.close()
    return closed, data


def alive(port):
    try:
        closed, d = exchange(port, [hs(port, 1), pkt(0), pkt(1, struct.pack(">q", 42))], wait=2.5)
        return b"\x09\x01" + struct.pack(">q", 42) in d or struct.pack(">q", 42) in d
    except OSError:
        return False


def shape(d):
    """Answer bytes without the status JSON body: packet ids and lengths only."""
    out, i = [], 0
    while i < len(d):
        try:
            n, sh, j = 0, 0, i
            while True:
                b = d[j]
                j += 1
                n |= (b & 0x7F) << sh
                sh += 7
                if not b & 0x80:
                    break
            pid = d[j]
            body = d[j + 1:j + n]
            out.append(f"id{pid}")
            i = j + n
        except IndexError:
            out.append("partial:" + d[i:].hex()[:40])
            break
    return out


def raw_cases(port):
    p = port
    login = lambda name, uuid=b"\x00" * 16: pkt(0, mcs(name) + uuid)  # noqa: E731
    return {
        "hs_intent_0": [hs(p, 0)],
        "hs_intent_4": [hs(p, 4), pkt(0)],
        "hs_intent_99": [hs(p, 99), pkt(0)],
        "hs_host_300": [hs(p, 1, host="h" * 300), pkt(0)],
        "hs_host_255": [hs(p, 1, host="h" * 255), pkt(0)],
        "hs_host_1024": [hs(p, 1, host="h" * 1024), pkt(0)],
        "hs_host_1025": [hs(p, 1, host="h" * 1025), pkt(0)],
        "len_6byte_varint": [b"\xff\xff\xff\xff\xff\x01"],
        "len_zero": [vi(0)],
        "len_2mb_declared": [vi(2 * 1024 * 1024 + 1)],
        "status_unknown_id": [hs(p, 1), pkt(7)],
        "status_double_request": [hs(p, 1), pkt(0), pkt(0)],
        "status_ping_first": [hs(p, 1), pkt(1, struct.pack(">q", 5))],
        "status_ping_twice": [hs(p, 1), pkt(0), pkt(1, struct.pack(">q", 5)), pkt(1, struct.pack(">q", 6))],
        "login_unknown_id": [hs(p, 2), pkt(9)],
        "login_name_17": [hs(p, 2), login("N" * 17)],
        "login_name_space": [hs(p, 2), login("a b")],
        "login_name_empty": [hs(p, 2), login("")],
        "login_name_16": [hs(p, 2), login("N" * 16)],
        "login_truncated": [hs(p, 2), vi(40) + b"\x00\x05ab"],
        "login_trailing_bytes": [hs(p, 2), pkt(0, mcs("Trail") + b"\x00" * 16 + b"\x01\x02\x03")],
        "login_twice": [hs(p, 2), login("Twice"), login("Twice")],
        "play_id_in_login": [hs(p, 2), pkt(0x20)],
        "handshake_twice": [hs(p, 1), hs(p, 1)],
    }


def play_cases():
    def chat(n):
        return ("chat", W().string("x" * n).i64(int(time.time() * 1000)).i64(0).bool(False).varint(0).raw(b"\x00\x00\x00\x00").bytes())
    return {
        "chat_256": chat(256),
        "chat_257": chat(257),
        "client_command_bad_enum": ("client_command", W().varint(9).bytes()),
        "client_command_neg": ("client_command", vi(-1)),
        "carried_slot_9": ("set_carried_item", struct.pack(">h", 9)),
        "carried_slot_neg": ("set_carried_item", struct.pack(">h", -1)),
        "click_absurd_changes": ("container_click", W().varint(0).varint(0).u16(5).varint(100000).raw(b"").bytes()),
        "chat_command_invalid_utf8": ("chat_command", vi(3) + b"\xff\xfe\xfd"),
        "chat_command_long": ("chat_command", mcs("say " + "y" * 40000)),
        "custom_payload_big": ("custom_payload", mcs("minecraft:brand") + b"z" * 40000),
        "move_truncated": ("move_player_pos", b"\x00\x01\x02"),
        "move_infinite": ("move_player_pos", struct.pack(">dddB", float("inf"), 64.0, 0.0, 1)),
        "move_huge": ("move_player_pos", struct.pack(">dddB", 3.0e7 + 5, 64.0, 0.0, 1)),
        "unknown_play_id": (None, b"\x01"),
    }


def run_side(lab, perf, kind, base):
    r = {}
    if kind == "vanilla":
        s = perf.Server("vanilla", base / "w", seed=SEED, jvm=["-Xmx2g", "-XX:+UseG1GC", *so.NO_MOJANG_API], vd=2, sd=2,
                        props={"max-players": "20"})
    else:
        s = perf.Server("pumpkin", base / "w", seed=SEED, vd=2, sd=2)
    try:
        s.ready(300)
        port = s.port
        # the first status request of a fresh vanilla server takes longer than `alive`'s 2.5 s window (JSON/icon warm-up):
        # without this the first case's `alive_after_*` reads False on vanilla alone
        for _ in range(10):
            if alive(port):
                break
            time.sleep(1.0)
        for name, chunks in raw_cases(port).items():
            try:
                closed, d = exchange(port, chunks, close_first=name == "login_truncated")
                r["raw_" + name] = {"closed": closed, "answer": shape(d)}
            except OSError as e:
                r["raw_" + name] = {"error": type(e).__name__}
            r["alive_after_raw_" + name] = alive(port)
            time.sleep(0.3)
        # idle timeouts (vanilla: Netty read timeout 30 s in every state, plus 600 login ticks): a client that goes silent
        for name, chunks in (("idle_after_handshake", [hs(port, 2)]), ("idle_in_status", [hs(port, 1)]),
                             ("idle_after_login_hello", [hs(port, 2), pkt(0, mcs("IdleBot") + b"\x00" * 16)])):
            closed, d = exchange(port, chunks, wait=40.0)
            r["idle_" + name] = {"closed": closed, "answer": shape(d)}
            r["alive_after_idle_" + name] = alive(port)
        for name, (pname, payload) in play_cases().items():
            try:
                b = Bot("Mal" + str(abs(hash(name)) % 1000)).connect("127.0.0.1", port, timeout=60)
            except Exception as e:  # noqa: BLE001
                r["play_" + name] = {"join_error": str(e)[:80]}
                continue
            try:
                if pname is None:
                    b.f.write(0x7F, payload)
                else:
                    b.send(pname, payload)
            except Exception as e:  # noqa: BLE001
                r["play_" + name] = {"send_error": type(e).__name__}
            time.sleep(3.0)
            r["play_" + name] = {"closed": "disconnected" if b.closed else "stayed"}
            r["_text_play_" + name] = (b.closed or "stayed")[:200]
            try:
                b.close()
            except Exception:  # noqa: BLE001
                pass
            r["alive_after_play_" + name] = alive(port)
            time.sleep(1.0)
    except BaseException as e:  # noqa: BLE001
        r["_failure"] = f"{type(e).__name__}: {e}"
    finally:
        try:
            s.stop()
        except Exception:  # noqa: BLE001
            pass
    return r


DOCUMENTED = {
    "play_chat_command_invalid_utf8": "D154: Pumpkin kicks a client whose string is not valid UTF-8; vanilla decodes it leniently and stays",
    "play_unknown_play_id": "D154: Pumpkin ignores a play packet id it does not know (warning in the log); vanilla disconnects",
    "raw_status_double_request": "D154: a second status request is answered/ignored by Pumpkin, vanilla closes the connection",
    "raw_login_truncated": "D154: Pumpkin sends a login disconnect before closing on a malformed login packet, vanilla closes silently",
    "raw_login_twice": "D154: Pumpkin sends a login disconnect for a duplicate login start, vanilla closes silently",
    "raw_login_name_empty": "D269: Pepo refuses an empty name, vanilla logs it in; no client sends one",
}


def run(lab, fresh, show):
    import perf
    perf.PUMPKIN_BIN = Path(os.environ.get("PUMPKIN_BIN", lab.ROOT / "target" / "parity" / "pumpkin"))
    out = lab.LOCAL / "l3_net_malformed"
    out.mkdir(parents=True, exist_ok=True)
    key = lab.sha(lab.jar_id(), Path(perf.__file__).read_text(), Path(so.__file__).read_text(), Path(__file__).read_text())[:16]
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
        print(f"  {'~=' if k in DOCUMENTED else '!='} {k}\n      vanilla: {json.dumps(a, default=str)[:300]}\n      pumpkin: {json.dumps(b, default=str)[:300]}")
    if "_failure" in v or "_failure" in p:
        bad.append("_failure")
        print(f"  failure: vanilla={v.get('_failure')} pumpkin={p.get('_failure')}")
    print(f"[l3_net_malformed] {len(keys)} checks, {len(doc)} documented, {len(bad)} mismatches" + (f": {', '.join(bad)}" if bad else ""))
    return {"cases": len(keys), "mismatches": len(bad)}
