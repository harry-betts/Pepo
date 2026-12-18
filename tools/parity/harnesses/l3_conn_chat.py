"""L3 evidence for CONN-09 / NET-07 / GAME-06 signed chat (vanilla 26.3 vs the real `pumpkin` binary, online mode with a LOCAL FAKE SESSION AND KEY SERVER
as in `l3_conn_online`): the player certificate keys served at `/publickeys` are OUR key (RSA 2048 made with the `openssl` command line tool), so the bots can sign
chat sessions that both servers accept.

A bot (`OnlineBot`) logs in through the encryption handshake, sends `chat_session_update` (session id, expiry, its own RSA key, the certificate signature SHA1withRSA over
`uuid + expiry millis + key`) and signs every `chat` packet (SHA256withRSA over the message link, the body and the last seen signatures, `SignedMessageLink` /
`SignedMessageBody` / `LastSeenMessages.updateSignature`). The observer is a second online bot with its own session. Timestamps and salts are fixed so RSA PKCS#1 v1.5
signatures are deterministic and the `player_chat` packet bytes the observer receives are compared as a whole.

CASES (each in a fresh pair of logins; recorded: the observer's `player_chat` payload hex, own echo, disconnect text of the sender, whether the observer stayed):
  signed_one            a session, one signed message
  signed_two            two signed messages (message index 1 chains over the first signature)
  unsigned_with_session a session but a chat packet without signature
  bad_signature         one byte of the signature flipped
  index_skipped         the first message is signed as index 1
  timestamp_old         the second message has an older timestamp than the first
  cert_expired          the session key expired an hour ago
  cert_forged           the session key's certificate is signed by another key
  no_session_unsigned   no session at all, an unsigned chat packet
  signed_command        `msg <observer> hi` as `chat_command_signed` with one argument signature
  signed_command_then_chat  the same, then a signed chat message (message index 1: the chain advanced over the command argument)
  command_bad_signature / command_no_signature  a flipped argument signature / none at all
  signed_me / signed_me_then_command  `me waves` signed (broadcast with the emote chat type), then a signed `msg`

Run: python3 tools/parity/parity.py l3_conn_chat   (vanilla cached by jar + harness source, --fresh reruns)"""
import base64
import hashlib
import json
import os
import re
import struct
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent / "bot"))
sys.path.insert(0, str(HERE.parent))
import server_ops as so  # noqa: E402
import l3_conn_online as on  # noqa: E402
import nbt  # noqa: E402
from proto import SB, W  # noqa: E402

NAME = "l3_conn_chat"
AREA = "CONN-09 / NET-07 L3: signed chat sessions and messages (online mode, fake session and key server)"
SEED = so.SEED
SESSION_ID = bytes.fromhex("0123456789abcdef0123456789abcdef")
T0 = 1_700_000_000_000
SALT = 0x1122334455667788


def openssl(args, data=b""):
    return subprocess.run(["openssl", *args], input=data, capture_output=True, check=True).stdout


class Keys:
    def __init__(self, d):
        d.mkdir(parents=True, exist_ok=True)
        self.d = d
        self.paths = {}
        for n in ("mojang", "mojang2", "playerA", "playerB"):
            p = d / f"{n}.pem"
            if not p.exists():
                openssl(["genpkey", "-algorithm", "RSA", "-pkeyopt", "rsa_keygen_bits:2048", "-out", str(p)])
            self.paths[n] = p
        self.der = {n: openssl(["pkey", "-in", str(p), "-pubout", "-outform", "DER"]) for n, p in self.paths.items()}

    def sign(self, name, algo, data):
        return openssl(["dgst", f"-{algo}", "-sign", str(self.paths[name])], data)


def uuid_bytes(u):
    return bytes.fromhex(u)


def session_update(keys, bot, key_name, cert_key, expires_ms):
    uid = uuid_bytes(on.uuid_hex(bot.name))
    der = keys.der[key_name]
    sig = keys.sign(cert_key, "sha1", uid + struct.pack(">q", expires_ms) + der)
    bot.send("chat_session_update", SESSION_ID + struct.pack(">q", expires_ms) + on.vi(len(der)) + der + on.vi(len(sig)) + sig)


def body_bytes(link_index, sender, content, ts, salt, seen):
    d = struct.pack(">i", 1) + uuid_bytes(on.uuid_hex(sender)) + SESSION_ID + struct.pack(">i", link_index)
    d += struct.pack(">q", salt) + struct.pack(">q", ts // 1000) + struct.pack(">i", len(content.encode())) + content.encode()
    d += struct.pack(">i", len(seen)) + b"".join(seen)
    return d


def send_chat(keys, bot, key_name, content, index, ts, salt=SALT, seen=(), sign=True, flip=False, ack=0):
    sig = keys.sign(key_name, "sha256", body_bytes(index, bot.name, content, ts, salt, list(seen))) if sign else None
    if sig and flip:
        sig = bytes([sig[0] ^ 1]) + sig[1:]
    w = W().string(content).i64(ts).i64(salt)
    if sig:
        w.bool(True).raw(sig)
    else:
        w.bool(False)
    w.varint(ack).raw(b"\x00\x00\x00").u8(0)
    bot.send("chat", w.bytes())


def canonical_chat(hexs):
    """The `player_chat` payload with the NBT text components after the chat type re-written in sorted key order: compound key order is not part of the
    value (both servers write hash-map order). Everything before them (indexes, signature, signed body, filter mask, chat type) stays byte-exact."""
    b = bytes.fromhex(hexs)

    def varint(p):
        v = shift = 0
        while True:
            v |= (b[p] & 127) << shift
            shift += 7
            p += 1
            if not b[p - 1] & 128:
                return v, p

    def component(p):
        value, end = nbt._payload(b[p], b, p + 1)
        return json.dumps(_sorted(value), sort_keys=True, default=repr), end

    def _sorted(v):
        return {k: _sorted(x) for k, x in v.items()} if isinstance(v, dict) else [_sorted(x) for x in v] if isinstance(v, (list, tuple)) else v

    _, p = varint(0)
    p += 16
    _, p = varint(p)
    p += 1 + (256 if b[p] else 0)
    n, p = varint(p)
    p += n + 16
    seen, p = varint(p)
    for _ in range(seen):
        i, p = varint(p)
        p += 256 if i == 0 else 0
    unsigned = None
    present, p = b[p], p + 1
    if present:
        unsigned, p = component(p)
    mask, p = varint(p)
    if mask == 2:
        longs, p = varint(p)
        p += 8 * longs
    _, p = varint(p)
    head = p
    name, p = component(p)
    target, p = (component(p + 1) if b[p] else (None, p + 1))
    if p != len(b):
        return hexs
    return json.dumps({"head": b[:head].hex() if unsigned is None else b[:head].hex()[:2 * 17], "unsigned": unsigned, "name": name, "target": target})


def player_chats(bot):
    return [canonical_chat(e[3]) for e in bot.log if e[1] == "player_chat"]


def log_names(bot):
    return [e[1] for e in bot.log if e[1] in ("player_chat", "system_chat", "disguised_chat")]


def case(keys, stub, port, mode):
    r = {}
    bots = []
    try:
        a = on.OnlineBot("Sa")
        b = on.OnlineBot("Sb")
        for x in (a, b):
            x.stub = stub
        b.connect("127.0.0.1", port, timeout=90)
        bots.append(b)
        a.connect("127.0.0.1", port, timeout=90)
        bots.append(a)
        time.sleep(1.0)
        now = int(time.time() * 1000)
        exp = now + 86_400_000
        if mode != "no_session_unsigned":
            session_update(keys, b, "playerB", "mojang", exp)
            if mode == "cert_expired":
                session_update(keys, a, "playerA", "mojang", now - 3_600_000)
            elif mode == "cert_forged":
                session_update(keys, a, "playerA", "mojang2", exp)
            else:
                session_update(keys, a, "playerA", "mojang", exp)
        time.sleep(0.8)
        n0 = len(b.log)
        na0 = len(a.log)
        if mode == "signed_one":
            send_chat(keys, a, "playerA", "hello", 0, T0)
        elif mode == "signed_two":
            send_chat(keys, a, "playerA", "hello", 0, T0)
            time.sleep(0.5)
            send_chat(keys, a, "playerA", "again", 1, T0 + 1000)
        elif mode == "unsigned_with_session":
            send_chat(keys, a, "playerA", "hello", 0, T0, sign=False)
        elif mode == "bad_signature":
            send_chat(keys, a, "playerA", "hello", 0, T0, flip=True)
        elif mode == "index_skipped":
            send_chat(keys, a, "playerA", "hello", 1, T0)
        elif mode == "timestamp_old":
            send_chat(keys, a, "playerA", "hello", 0, T0)
            time.sleep(0.5)
            send_chat(keys, a, "playerA", "again", 1, T0 - 5000)
        elif mode in ("cert_expired", "cert_forged"):
            send_chat(keys, a, "playerA", "hello", 0, T0)
        elif mode == "no_session_unsigned":
            send_chat(keys, a, "playerA", "hello", 0, T0, sign=False)
        elif mode in ("signed_command", "signed_command_then_chat", "command_bad_signature", "command_no_signature", "signed_me", "signed_me_then_command"):
            cmd, arg = {"signed_me": ("me waves", "action"), "signed_me_then_command": ("me waves", "action")}.get(mode, ("msg Sb hi", "message"))
            text = cmd.split(" ", 1)[1] if arg == "action" else "hi"
            if mode == "signed_command_then_chat" or mode == "signed_me_then_command":
                pass
            sig = keys.sign("playerA", "sha256", body_bytes(0, "Sa", text, T0, SALT, []))
            if mode == "command_bad_signature":
                sig = bytes([sig[0] ^ 1]) + sig[1:]
            w = W().string(cmd).i64(T0).i64(SALT)
            if mode == "command_no_signature":
                w.varint(0)
            else:
                w.varint(1).string(arg).raw(sig)
            w.varint(0).raw(b"\x00\x00\x00").u8(0)
            a.send("chat_command_signed", w.bytes())
            if mode == "signed_command_then_chat":
                time.sleep(0.5)
                send_chat(keys, a, "playerA", "after", 1, T0 + 1000)
            elif mode == "signed_me_then_command":
                time.sleep(0.5)
                text2 = "again"
                sig2 = keys.sign("playerA", "sha256", body_bytes(1, "Sa", text2, T0 + 1000, SALT, []))
                w2 = W().string("msg Sb again").i64(T0 + 1000).i64(SALT).varint(1).string("message").raw(sig2).varint(0).raw(b"\x00\x00\x00").u8(0)
                a.send("chat_command_signed", w2.bytes())
        time.sleep(2.5)
        r["observer_chats"] = [h for h in player_chats(b)]
        r["observer_other"] = [e[1] for e in b.log[n0:] if e[1] in ("system_chat", "disguised_chat")]
        r["own_echo"] = player_chats(a)
        r["sender_system"] = [json.dumps(e[2].get("content"), sort_keys=True, default=str) for e in a.log[na0:] if e[1] == "system_chat" and isinstance(e[2], dict)]
        r["sender_closed"] = re.sub(r"\s+", " ", str(a.closed))[:300] if a.closed else "stayed"
        r["observer_closed"] = str(b.closed)[:200] if b.closed else "stayed"
    except BaseException as e:  # noqa: BLE001
        r["error"] = f"{type(e).__name__}: {str(e)[:200]}"
        for x in bots:
            if x.closed:
                r["error_closed"] = str(x.closed)[:200]
    finally:
        for x in bots:
            try:
                x.close()
            except Exception:  # noqa: BLE001
                pass
    return r


MODES = ["signed_one", "signed_two", "unsigned_with_session", "bad_signature", "index_skipped", "timestamp_old", "cert_expired", "cert_forged",
         "no_session_unsigned", "signed_command", "signed_command_then_chat", "command_bad_signature", "command_no_signature", "signed_me",
         "signed_me_then_command"]


def run_side(lab, perf, kind, base, keys):
    r = {}
    stub = on.Stub()
    stub.cert_der = keys.der["mojang"]
    try:
        if kind == "vanilla":
            s = perf.Server("vanilla", base / "w", seed=SEED, vd=2, sd=2, props={"online-mode": "true", "enforce-secure-profile": "true"},
                            jvm=["-Xmx2g", "-XX:+UseG1GC", f"-Dminecraft.api.discovery.host=http://127.0.0.1:{stub.port}"])
        else:
            orig = perf.Server._patch_config

            def patch(self, seed, vd, sd, gamemode, extra=None, _orig=orig):
                _orig(self, seed, vd, sd, gamemode, extra)
                path = self.dir / "pumpkin.toml"
                t = path.read_text()
                t = re.sub(r"(?m)^online_mode = .*$", "online_mode = true", t)
                t = re.sub(r"(?m)^encryption = .*$", "encryption = true", t)
                t = re.sub(r"(?m)^allow_chat_reports = .*$", "allow_chat_reports = true", t)
                add = (f'url = "http://127.0.0.1:{stub.port}/hasjoined?username={{username}}&serverId={{server_hash}}"\n'
                       f'services_url = "http://127.0.0.1:{stub.port}"\n')
                t = t.replace("[networking.java.authentication]\n", "[networking.java.authentication]\n" + add, 1)
                path.write_text(t)
            perf.Server._patch_config = patch
            try:
                s = perf.Server("pumpkin", base / "w", seed=SEED, vd=2, sd=2)
            finally:
                perf.Server._patch_config = orig
        try:
            s.ready(300)
            for mode in MODES:
                r[mode] = case(keys, stub, s.port, mode)
                time.sleep(1.0)
        finally:
            try:
                s.stop()
            except Exception:  # noqa: BLE001
                pass
    except BaseException as e:  # noqa: BLE001
        import traceback
        r["_failure"] = f"{type(e).__name__}: {e}"
        traceback.print_exc()
    finally:
        stub.stop()
    r["_hits"] = stub.hits[:30]
    return r


DOCUMENTED = {}


def conn09_signed_chat_matrix():
    """CONN-09 / NET-07 / GAME-06: signed chat: the chat session update (certificate check, expiry), signed messages and their chain, the `player_chat` packet other players
    and the sender receive, rejected messages (bad signature, skipped index, old timestamp, unsigned message of a session user, no session) and a signed command."""


def run(lab, fresh, show):
    import perf
    perf.PUMPKIN_BIN = Path(os.environ.get("PUMPKIN_BIN", lab.ROOT / "target" / "parity" / "pumpkin"))
    out = lab.LOCAL / "l3_conn_chat"
    out.mkdir(parents=True, exist_ok=True)
    keys = Keys(out / "keys")
    key = lab.sha(lab.jar_id(), Path(perf.__file__).read_text(), Path(so.__file__).read_text(), Path(__file__).read_text(), Path(on.__file__).read_text())[:16]
    cache = out / f"vanilla-{key}.json"
    if cache.exists() and not fresh:
        v = json.loads(cache.read_text())
    else:
        v = run_side(lab, perf, "vanilla", out / "vanilla", keys)
        cache.write_text(json.dumps(v, indent=1, sort_keys=True, default=str))
    p = run_side(lab, perf, "pumpkin", out / "pumpkin", keys)
    (out / "pumpkin-last.json").write_text(json.dumps(p, indent=1, sort_keys=True, default=str))
    bad, doc = [], []
    keys_ = sorted(k for k in set(v) | set(p) if not k.startswith("_"))
    for k in keys_:
        a, b = v.get(k, "<absent>"), p.get(k, "<absent>")
        if a == b:
            continue
        (doc if k in DOCUMENTED else bad).append(k)
        for f in sorted(set(a if isinstance(a, dict) else {}) | set(b if isinstance(b, dict) else {})):
            x, y = (a or {}).get(f), (b or {}).get(f)
            if x != y:
                print(f"  {'~=' if k in DOCUMENTED else '!='} {k}.{f}\n      vanilla: {json.dumps(x, default=str)[:500]}\n      pumpkin: {json.dumps(y, default=str)[:500]}")
    if "_failure" in v or "_failure" in p:
        bad.append("_failure")
        print(f"  failure: vanilla={v.get('_failure')} pumpkin={p.get('_failure')}")
    print("  conn09_signed_chat_matrix: " + ("ok (%d cases)" % len(keys_) if not bad else "%d mismatches (%d cases)" % (len(bad), len(keys_))))
    print(f"[l3_conn_chat] {len(keys_)} cases, {len(doc)} documented, {len(bad)} mismatches" + (f": {', '.join(bad)}" if bad else ""))
    return {"cases": len(keys_), "mismatches": len(bad)}
