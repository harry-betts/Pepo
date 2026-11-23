"""Live L3 traces for the connection family (vanilla 26.3 server vs Pumpkin, bots): CONN-01 status in depth (configured MOTD, max players,
player sample, unknown protocol, legacy ping), CONN-03 resource pack push and the client's responses (required pack).

Both servers get the same status/resource pack settings: vanilla through `SERVER_PROPS` (server.properties), Pumpkin through `PUMPKIN_ENV`
(read by `tools/pumpkin-parity/src/worldgen.rs`)."""
import json
import socket
import struct
import sys
import threading
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import l2_common as C  # noqa: E402
from l2_common import L, RawBot, W, Buf  # noqa: E402
from proto import PROTOCOL  # noqa: E402

NAME = "live_l3_conn"
AREA = "L3 connection traces: status in depth, legacy ping, resource pack push and responses (live, bot)"

PACK_URL = "http://127.0.0.1:9/parity-pack.zip"
PACK_SHA1 = "0123456789abcdef0123456789abcdef01234567"
PACK_PROMPT = "Install the parity pack"
SERVER_PROPS = {"enforce-secure-profile": "false", "motd": "\\u00a7aL3 \\u00a7lstatus test", "max-players": "7", "resource-pack": PACK_URL, "resource-pack-sha1": PACK_SHA1,
                "resource-pack-prompt": json.dumps({"text": PACK_PROMPT}), "require-resource-pack": "true"}
PUMPKIN_ENV = {"PARITY_MOTD": "\u00a7aL3 \u00a7lstatus test", "PARITY_MAX_PLAYERS": "7", "PARITY_RESOURCE_PACK": f"{PACK_URL}|{PACK_SHA1}|{PACK_PROMPT}|true"}
RULES = dict(difficulty="normal", time=6000)


def _varint(n):
    out = b""
    while True:
        b = n & 0x7F
        n >>= 7
        out += bytes([b | 0x80]) if n else bytes([b])
        if not n:
            return out


def _pkt(pid, payload=b""):
    body = _varint(pid) + payload
    return _varint(len(body)) + body


def _rv(s):
    n = sh = 0
    while True:
        b = s.recv(1)[0]
        n |= (b & 0x7F) << sh
        sh += 7
        if not b & 0x80:
            return n


def _rx(s, n):
    d = b""
    while len(d) < n:
        c = s.recv(n - len(d))
        if not c:
            raise ConnectionError("closed")
        d += c
    return d


def _status(port, protocol):
    host = b"127.0.0.1"
    with socket.create_connection(("127.0.0.1", port), timeout=10) as s:
        s.sendall(_pkt(0, _varint(protocol) + _varint(len(host)) + host + struct.pack(">H", port) + _varint(1)) + _pkt(0))
        data = _rx(s, _rv(s))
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
        s.sendall(_pkt(1, struct.pack(">q", token)))
        pong = _rx(s, _rv(s))
        return js, pong == b"\x01" + struct.pack(">q", token)


def _legacy(port, payload):
    with socket.create_connection(("127.0.0.1", port), timeout=10) as s:
        s.sendall(payload)
        s.settimeout(5)
        data = b""
        try:
            while True:
                c = s.recv(4096)
                if not c:
                    break
                data += c
        except OSError:
            pass
    return data


def _legacy_fields(data):
    if not data or data[0] != 0xFF:
        return {"raw": data.hex()}
    n = struct.unpack(">H", data[1:3])[0]
    txt = data[3:3 + 2 * n].decode("utf-16-be")
    return {"fields": txt.split("\x00")}


def conn01_status_in_depth(S):
    """CONN-01: the status answer with two bots online and a configured MOTD / max players (7): MOTD text, `players.max`, `players.online`,
    the sample (names and ids, sorted), the key set, `enforcesSecureChat`, `version.protocol`; the same request with protocol 0 (an unknown version: same answer) and the pong token echo. The favicon is only checked for presence (D49) and `version.name` for being a string (D49: Pumpkin's name is a range). The legacy ping is compared by `server_ops` / `l2_srvc` (the live probe has no legacy listener)."""
    S.rules(**RULES)
    a = S.bot("Sa", 0.5, 0, 0.5)
    S.bot("Sb", 4.5, 0, 0.5)

    def ping(T):
        d = T.run.d
        b = T.bot(a)
        for tag, prot in (("known", PROTOCOL), ("unknown", 0)):
            k, v = C.run_blocking(T, lambda: _status(d.port, prot))
            if k != "ok":
                b.log.append((b.markv, "status_" + tag, {"error": v}, 0))
                continue
            js, pong = v
            pl = js.get("players", {})
            desc = js.get("description")
            b.log.append((b.markv, "status_" + tag, {
                "protocol": js.get("version", {}).get("protocol"), "name_is_str": isinstance(js.get("version", {}).get("name"), str),
                "max": pl.get("max"), "online": pl.get("online"), "sample": sorted([e.get("name"), e.get("id")] for e in pl.get("sample", [])),
                "description": C.flat_text(desc), "description_json": json.dumps(desc, sort_keys=True), "keys": sorted(k for k in js if k != "favicon"), "favicon_present": "favicon" in js,
                "secure_chat": js.get("enforcesSecureChat"), "prevents_chat_reports": js.get("preventsChatReports"), "pong": pong}, 0))
    S.at(3, ping)
    S.watch(a, None, events=("status_known", "status_unknown"),
            event_known=('"favicon_present"', "D49: a favicon is part of Pumpkin's default status (its own icon); the vanilla server without server-icon.png sends none"))


class PackBot(RawBot):
    """Answers a resource pack push with `responses` (status codes) and logs the parsed push."""

    def __init__(self, name, responses=(3, 4, 0), **kw):
        super().__init__(name, **kw)
        self.responses = responses

    def _handle(self, pid, payload):
        from client import CB_NAME  # noqa: PLC0415
        if self.state == "config" and CB_NAME["config"].get(pid) == "resource_pack_push":
            b = Buf(payload)
            u = b.take(16).hex()
            url, sha1, required = b.string(), b.string(), b.bool()
            prompt = None
            if b.bool():
                prompt = C.flat_nbt(b.nbt())
            self._syn("cfg:resource_pack_push", {"id_set": len(u) == 32, "url": url, "sha1": sha1, "required": required, "prompt": prompt})
            for code in self.responses:
                self.send("resource_pack", payload[:16] + W().varint(code).bytes())
            return
        if self.state == "config" and CB_NAME["config"].get(pid) == "resource_pack_pop":
            self._syn("cfg:resource_pack_pop", {"len": len(payload)})
            return
        super()._handle(pid, payload)


def _pack_login(T, h, name, responses):
    d = T.run.d
    old = T.run.bots[h.label]
    nb = PackBot(name, responses=responses)
    nb.log = old.log
    nb.mark(old.markv)
    box = {}

    def go():
        try:
            nb.connect("127.0.0.1", d.port, timeout=60)
            box["ok"] = True
        except Exception as e:  # noqa: BLE001
            box["err"] = str(e)
    th = threading.Thread(target=go, daemon=True)
    th.start()
    for _ in range(120):
        if not th.is_alive():
            break
        d.step(1)
        time.sleep(0.05)
    th.join(5)
    if box.get("ok"):
        old.log.append((old.markv, "pack_login", {"result": "joined"}, 0))
        nb.close()
        C._wait_gone(d, name)
        return
    err = box.get("err", "no answer")
    text = err
    for key in ("config disconnect: ", "login refused: "):
        if key in err:
            try:
                import ast  # noqa: PLC0415
                raw = ast.literal_eval(err.split(key, 1)[1])
                text = C.flat_nbt(Buf(raw).nbt())
            except Exception:  # noqa: BLE001
                text = err[-160:]
    old.log.append((old.markv, "pack_login", {"result": "refused", "text": text}, 0))


def conn03_resource_pack_responses(S):
    """CONN-03: a required resource pack. The push (id present, url, sha1, required flag, prompt text) is logged for every login; a client that
    answers accepted, downloaded, successfully loaded joins; one that declines (1), one whose download failed (2), one that reports an invalid url
    (5) or a failed reload (6) is disconnected with the same text; an extra `discarded` (7) after loading is accepted."""
    S.rules(**RULES)
    host = S.bot("Rp", 0.5, 0, 0.5)
    for i, (name, resp) in enumerate((("RpOk", (3, 4, 0)), ("RpNo", (1,)), ("RpFail", (3, 2)), ("RpBadUrl", (5,)), ("RpReload", (3, 4, 6)),
                                       ("RpLoadedTwice", (3, 4, 0, 7)))):
        S.at(3 + 12 * i, lambda T, name=name, resp=resp: _pack_login(T, host, name, resp))
    S.watch(host, None, events=("cfg:resource_pack_push", "cfg:resource_pack_pop", "pack_login"))


def parse_player_chat(b):
    """ClientboundPlayerChatPacket without the wall-clock timestamp: global index, sender, index, signature presence, content, salt,
    last-seen list, unsigned content, filter mask, chat type id with the sender/target components."""
    gi, sender, idx = b.varint(), b.uuid(), b.varint()
    sig = b.take(256).hex()[:8] if b.bool() else None
    content, _ts, salt = b.string(), b.i64(), b.i64()
    last = []
    for _ in range(b.varint()):
        i = b.varint()
        last.append(i if i else b.take(256).hex()[:8])
    unsigned = C.flat_nbt(b.nbt()) if b.bool() else None
    ft = b.varint()
    mask = [b.i64() for _ in range(b.varint())] if ft == 2 else None
    ctype = b.varint()
    name = C.flat_nbt(b.nbt())
    target = C.flat_nbt(b.nbt()) if b.bool() else None
    return {"global_index": gi, "sender": sender.hex() if hasattr(sender, "hex") else str(sender), "index": idx, "signed": sig is not None, "content": content,
            "salt_zero": salt == 0, "last_seen": last, "unsigned": unsigned, "filter": [ft, mask], "chat_type": ctype, "name": name, "target": target}


def conn09_player_chat_delivery(S):
    """CONN-09 / NET-07 / PROG-07: unsigned player chat (`enforce-secure-profile=false`): bot A says a plain line, a line of exactly 256 characters,
    a line with trailing spaces, an empty line (dropped), and two lines within one tick; bot B (and A itself) receive the `player_chat` packets: global
    index, sender index, content, filter mask, chat type and its name component, per tick."""
    S.rules(difficulty="normal", time=6003)
    a = S.bot("Ca", 0.5, 0, 0.5)
    b = S.bot("Cb", 4.5, 0, 0.5)
    kw = dict(parse={"player_chat": parse_player_chat}, raw={"disguised_chat": 0})
    S.at(1, lambda T: [C.rejoin(T, a, RawBot, **kw), C.rejoin(T, b, RawBot, **kw)])

    def say(msg):
        return lambda T: T.bot(a).send("chat", W().string(msg).i64(int(time.time() * 1000)).i64(0).bool(False).varint(0).raw(b"\x00\x00\x00\x00").bytes())
    S.at(4, say("hello there"))
    S.at(6, say("x" * 256))
    S.at(8, say("spaced   out  "))
    S.at(10, say(""))
    S.at(12, say("one"))
    S.at(12, say("two"))
    S.at(14, say("/not a command"))
    for h in (a, b):
        S.watch(h, None, events=("p:player_chat", "raw:disguised_chat", "system_chat"), event_shift=0,
                event_known=("chat", "D111: unsigned chat is delivered as a disguised_chat packet with the server-formatted line; vanilla sends player_chat; a '/'-prefixed chat packet runs as a command on Pumpkin"))


SCENARIOS = [
    ("conn01_status_in_depth", conn01_status_in_depth, 8),
    ("conn03_resource_pack_responses", conn03_resource_pack_responses, 80),
    ("conn09_player_chat_delivery", conn09_player_chat_delivery, 20),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
