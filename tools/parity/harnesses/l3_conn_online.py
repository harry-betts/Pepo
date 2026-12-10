"""L3 evidence for CONN-02 online-mode login (encryption handshake, session-service verification, refusals) on vanilla 26.3 and the real
`pumpkin` binary, with a LOCAL FAKE SESSION SERVER (no Mojang service is contacted).

The stub is a thread with an HTTP server: `/hasjoined?username=&serverId=[&ip=]` answers 200 with a profile when the (name, serverId hash) pair was
registered by the scenario (what `session/minecraft/join` does for a real client) and 204 otherwise; the name `Err500` always gets a 500. Vanilla finds it
through the authlib discovery document (`-Dminecraft.api.discovery.host`, endpoints `session.verify` / `session.join`), Pumpkin through
`[networking.java.authentication] url`. The client is a raw socket that does the real handshake (RSA PKCS#1 v1.5 of the shared secret and verify token with the server's
public key, AES-128-CFB8 both ways through libcrypto, vanilla's signed SHA-1 server hash, zlib frames after `set_compression`).

CASES (each: the answer packets as names and decoded fields, the login disconnect text, the hasJoined query keys the server sent to the stub):
  ok                  the hash is registered: hello (empty server id, key length, token length, should_authenticate), set_compression, login_finished (uuid, name, properties)
  not_joined          nothing registered: `multiplayer.disconnect.unverified_username`
  wrong_hash          a hash for another server id registered: same refusal
  stub_500            the session server answers 500: authservers down
  bad_token           the verify token is wrong: disconnect text
  bad_secret          the shared secret is not a decryptable RSA block: disconnect text
  profile_name        the session server returns another name than the login name: which name login_finished carries
  profile_props       the session server returns two profile properties: login_finished property count and names
  proxy_ip            `prevent-proxy-connections=true`: the stub sees the `ip` query key and its value
  no_key_after_hello  the client sends a second login start instead of the key: closed or disconnect text

Run: python3 tools/parity/parity.py l3_conn_online   (vanilla cached by jar + harness source, --fresh reruns)"""
import base64
import ctypes
import hashlib
import http.server
import json
import os
import re
import socket
import struct
import sys
import threading
import time
import urllib.parse
import zlib
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent / "bot"))
import server_ops as so  # noqa: E402
from proto import PROTOCOL, SB, CB_NAME, Buf, W  # noqa: E402
from client import Bot  # noqa: E402

NAME = "l3_conn_online"
AREA = "CONN-02 L3: online-mode login, encryption handshake and session-service verification against a local fake session server"
SEED = so.SEED

_lib = ctypes.CDLL("libcrypto.so.3")
for _n in ("EVP_CIPHER_CTX_new", "EVP_aes_128_cfb8"):
    getattr(_lib, _n).restype = ctypes.c_void_p
for _n in ("EVP_EncryptInit_ex", "EVP_DecryptInit_ex", "EVP_EncryptUpdate", "EVP_DecryptUpdate"):
    getattr(_lib, _n).restype = ctypes.c_int


class Cfb8:
    def __init__(self, key, enc):
        self.ctx = ctypes.c_void_p(_lib.EVP_CIPHER_CTX_new())
        self.enc = enc
        init = _lib.EVP_EncryptInit_ex if enc else _lib.EVP_DecryptInit_ex
        init(self.ctx, ctypes.c_void_p(_lib.EVP_aes_128_cfb8()), None, key, key)

    def update(self, data):
        out = ctypes.create_string_buffer(len(data) + 16)
        n = ctypes.c_int(0)
        (_lib.EVP_EncryptUpdate if self.enc else _lib.EVP_DecryptUpdate)(self.ctx, out, ctypes.byref(n), data, len(data))
        return out.raw[:n.value]


def der_len(d, i):
    b = d[i]
    if b < 0x80:
        return b, i + 1
    n = b & 0x7F
    return int.from_bytes(d[i + 1:i + 1 + n], "big"), i + 1 + n


def tlv(d, i):
    """(tag, value start, value end) of the DER element at i."""
    ln, j = der_len(d, i + 1)
    return d[i], j, j + ln


def rsa_pub(der):
    """(n, e) of a SubjectPublicKeyInfo."""
    _, i, _ = tlv(der, 0)              # outer SEQUENCE
    _, _, end = tlv(der, i)            # algorithm identifier
    tag, i, _ = tlv(der, end)          # BIT STRING
    assert tag == 0x03
    i += 1                             # unused bits
    _, i, _ = tlv(der, i)              # SEQUENCE { n, e }
    _, s, e_ = tlv(der, i)
    n = int.from_bytes(der[s:e_], "big")
    _, s, e2 = tlv(der, e_)
    return n, int.from_bytes(der[s:e2], "big")


def rsa_encrypt(der, msg):
    n, e = rsa_pub(der)
    k = (n.bit_length() + 7) // 8
    ps = bytes(((x % 255) + 1) for x in os.urandom(k - 3 - len(msg)))
    return pow(int.from_bytes(b"\x00\x02" + ps + b"\x00" + msg, "big"), e, n).to_bytes(k, "big")


def server_hash(server_id, secret, pub):
    d = hashlib.sha1(server_id.encode() + secret + pub).digest()
    v = int.from_bytes(d, "big", signed=True)
    return format(v, "x") if v >= 0 else "-" + format(-v, "x")


def vi(n):
    out = b""
    n &= 0xFFFFFFFF
    while True:
        b = n & 0x7F
        n >>= 7
        out += bytes([b | 0x80]) if n else bytes([b])
        if not n:
            return out


def mcs(s):
    b = s.encode()
    return vi(len(b)) + b


class Conn:
    def __init__(self, port):
        self.s = socket.create_connection(("127.0.0.1", port), timeout=10)
        self.enc = self.dec = None
        self.buf = b""
        self.compress = False
        self.threshold = 256
        self.closed = False

    def send(self, pid, payload=b""):
        body = vi(pid) + payload
        if self.compress:
            body = (vi(len(body)) + zlib.compress(body)) if len(body) >= self.threshold else vi(0) + body
        data = vi(len(body)) + body
        self.s.sendall(self.enc.update(data) if self.enc else data)

    def _fill(self, timeout):
        self.s.settimeout(timeout)
        try:
            d = self.s.recv(65536)
        except socket.timeout:
            return False
        except OSError:
            self.closed = True
            return False
        if not d:
            self.closed = True
            return False
        self.buf += self.dec.update(d) if self.dec else d
        return True

    @staticmethod
    def _vi(b, i):
        n = sh = 0
        while True:
            if i >= len(b):
                return None
            x = b[i]
            i += 1
            n |= (x & 0x7F) << sh
            sh += 7
            if not x & 0x80:
                return n, i

    def recv(self, timeout=6.0):
        """-> (id, payload) or None (closed or timeout)."""
        end = time.time() + timeout
        while True:
            r = self._vi(self.buf, 0)
            if r and len(self.buf) >= r[1] + r[0]:
                ln, i = r
                body, self.buf = self.buf[i:i + ln], self.buf[i + ln:]
                if self.compress:
                    dl, j = self._vi(body, 0)
                    body = zlib.decompress(body[j:]) if dl else body[j:]
                pid, j = self._vi(body, 0)
                return pid, body[j:]
            left = end - time.time()
            if left <= 0 or not self._fill(min(left, 1.0)) and self.closed:
                return None


class Rd:
    def __init__(self, b):
        self.b, self.i = b, 0

    def vi(self):
        n, self.i = Conn._vi(self.b, self.i)
        return n

    def bytes(self, n):
        r = self.b[self.i:self.i + n]
        self.i += n
        return r

    def str(self):
        return self.bytes(self.vi()).decode(errors="replace")

    def byte(self):
        return self.bytes(1)[0]


class EncSock:
    """A socket whose bytes go through AES-128-CFB8 (the Minecraft stream cipher) in both directions."""

    def __init__(self, sock, secret):
        self.s = sock
        self.e, self.d = Cfb8(secret, True), Cfb8(secret, False)

    def sendall(self, b):
        self.s.sendall(self.e.update(b))

    def recv(self, n):
        d = self.s.recv(n)
        return self.d.update(d) if d else d

    def __getattr__(self, k):
        return getattr(self.s, k)


class OnlineBot(Bot):
    """The parity bot, answering the encryption request of an online-mode server: the session `join` is the stub's `joined` table entry."""
    stub = None
    profile_name = None

    def _handle(self, pid, payload):
        if self.state == "login" and CB_NAME["login"].get(pid) == "hello":
            b = Buf(payload)
            sid = b.string()
            pub = b.take(b.varint())
            tok = b.take(b.varint())
            secret = os.urandom(16)
            self.stub.joined[self.name] = server_hash(sid, secret, pub)
            self.stub.profiles[self.name] = (uuid_hex(self.name), self.profile_name or self.name, [])
            es, et = rsa_encrypt(pub, secret), rsa_encrypt(pub, tok)
            self.f.write(SB["login"]["key"], vi(len(es)) + es + vi(len(et)) + et)
            self.f.sock = EncSock(self.f.sock, secret)
            return
        super()._handle(pid, payload)


# ----------------------------------------------------------------------------------------------- the fake session server
class Stub:
    def __init__(self):
        self.joined = {}            # name -> server hash
        self.profiles = {}          # name -> (uuid hex, name, [props])
        self.queries = []           # (name, [query keys], ip)
        self.hits = []              # path prefixes the servers asked for (diagnostics)
        self.cert_der = None        # the player-certificate public key (DER) served at /publickeys
        stub = self

        class H(http.server.BaseHTTPRequestHandler):
            def log_message(self, *a):
                pass

            def _send(self, code, obj=None):
                body = json.dumps(obj).encode() if obj is not None else b""
                self.send_response(code)
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)

            def do_POST(self):
                self.do_GET()

            def do_GET(self):
                u = urllib.parse.urlparse(self.path)
                q = urllib.parse.parse_qs(u.query)
                stub.hits.append(u.path)
                if u.path.startswith("/hasjoined"):
                    name = q.get("username", [""])[0]
                    stub.queries.append((name, sorted(q), q.get("ip", [""])[0]))
                    if name == "Err500":
                        return self._send(500, {"error": "boom"})
                    if stub.joined.get(name) == q.get("serverId", [""])[0] and name in stub.profiles:
                        uid, pname, props = stub.profiles[name]
                        return self._send(200, {"id": uid, "name": pname, "properties": props})
                    return self._send(204)
                if u.path.startswith("/join"):
                    return self._send(204)
                if u.path.startswith("/publickeys"):
                    import base64
                    keys = [{"publicKey": base64.b64encode(stub.cert_der).decode()}] if stub.cert_der else []
                    return self._send(200, {"profilePropertyKeys": [], "playerCertificateKeys": keys})
                if u.path.startswith("/profile"):
                    return self._send(404, {"error": "NotFound"})
                host = f"http://127.0.0.1:{stub.port}"
                ep = lambda **kw: {"endpoints": {k: {"uri": v} for k, v in kw.items()}}   # noqa: E731
                doc = {"environment": "parity", "product": "minecraft",
                       "discovery": {"product": "minecraft", "authentication": ep(getPublicKeys=host + "/publickeys"), "player": ep(), "profiles": ep(), "telemetry": ep(),
                                     "session": ep(join=host + "/join", verify=host + "/hasjoined", getProfileById=host + "/profile/{profileId}")}}
                return self._send(200, doc)

        self.srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), H)
        self.port = self.srv.server_address[1]
        threading.Thread(target=self.srv.serve_forever, daemon=True).start()

    def stop(self):
        self.srv.shutdown()


TEXTURES_OK = base64.b64encode(json.dumps({"timestamp": 1, "profileId": "0" * 32, "profileName": "x", "textures": {}}).encode()).decode()


def uuid_hex(name):
    return hashlib.md5(("OnlinePlayer:" + name).encode()).hexdigest()


def login_case(port, stub, name, mode):
    """Run one login; -> dict of what was observed."""
    r = {}
    stub.queries.clear()
    c = Conn(port)
    try:
        c.send(0, vi(PROTOCOL) + mcs("127.0.0.1") + struct.pack(">H", port) + vi(2))
        c.send(0, mcs(name) + bytes(16))
        p = c.recv()
        while p is not None and p[0] == 3:      # D186: Pumpkin sends the compression threshold before the encryption request
            c.threshold = Rd(p[1]).vi()
            r["_thr"] = c.threshold
            r["_compression_first"] = True
            c.compress = True
            p = c.recv()
        if p is None:
            r["hello"] = "none"
            return r
        if p[0] == 0:
            r["hello"] = "disconnect"
            r["text"] = Rd(p[1]).str()
            return r
        rd = Rd(p[1])
        sid = rd.str()
        pub = rd.bytes(rd.vi())
        tok = rd.bytes(rd.vi())
        auth = rd.byte()
        r["hello"] = {"id": p[0], "server_id": sid, "key_len": len(pub), "key_prefix": pub[:12].hex(), "token_len": len(tok), "auth": auth}
        if mode == "no_key_after_hello":
            c.send(0, mcs(name) + bytes(16))
            q = c.recv(5.0)
            r["after"] = "closed" if q is None else {"id": q[0], "text": Rd(q[1]).str() if q[0] == 0 else ""}
            return r
        secret = os.urandom(16)
        h = server_hash(sid, secret, pub)
        if mode in ("ok", "profile_name", "profile_props", "profile_bad_textures", "proxy_ip", "bad_token", "bad_secret"):
            stub.joined[name] = h
            props = ([{"name": "textures", "value": TEXTURES_OK}, {"name": "extra", "value": "eA=="}] if mode == "profile_props"
                     else [{"name": "textures", "value": "dGVzdA=="}] if mode == "profile_bad_textures" else [])
            stub.profiles[name] = (uuid_hex(name), "Aliased" if mode == "profile_name" else name, props)
        elif mode == "wrong_hash":
            stub.joined[name] = server_hash("other", secret, pub)
            stub.profiles[name] = (uuid_hex(name), name, [])
        elif mode == "stub_500":
            stub.joined[name] = h
        enc_secret = rsa_encrypt(pub, secret if mode != "bad_secret" else b"x" * 3)
        enc_tok = rsa_encrypt(pub, tok if mode != "bad_token" else bytes(x ^ 0xFF for x in tok))
        c.send(1, vi(len(enc_secret)) + enc_secret + vi(len(enc_tok)) + enc_tok)
        if mode not in ("bad_token", "bad_secret"):
            # a refused key exchange leaves the server side in plaintext: decrypting its answer with a random secret would only
            # produce per-run garbage (packet ids differed on every run), so the disconnect text is read as plain bytes
            c.enc, c.dec = Cfb8(secret, True), Cfb8(secret, False)
        names = []
        while True:
            q = c.recv(8.0)
            if q is None:
                names.append("closed" if c.closed else "silence")
                break
            pid, body = q
            if pid == 0:
                names.append("disconnect")
                r["text"] = Rd(body).str()
                break
            if pid == 3:
                rd = Rd(body)
                c.threshold = rd.vi()
                r["_thr"] = c.threshold
                c.compress = True
                continue
            if pid == 2:
                rd = Rd(body)
                uid = rd.bytes(16).hex()
                nm = rd.str()
                n = rd.vi()
                props = []
                for _ in range(n):
                    pn = rd.str()
                    rd.str()
                    if rd.byte():
                        rd.str()
                    props.append(pn)
                names.append("login_finished")
                r["profile"] = {"uuid_matches_stub": uid == uuid_hex(name), "name": nm, "props": props}
                break
            names.append(f"id{pid}")
        r["packets"] = names
        if "profile" in r:
            r["compression"] = r.get("_thr")
        r["queries"] = [[k, ks, ip if mode == "proxy_ip" else bool(ip)] for k, ks, ip in stub.queries]
    except Exception as e:  # noqa: BLE001
        r["error"] = f"{type(e).__name__}: {str(e)[:100]}"
        print(f"  debug login_case {name}: {r['error']} raw={locals().get('p')!r:.300}", file=sys.stderr)
    finally:
        try:
            c.s.close()
        except OSError:
            pass
    return r


# ----------------------------------------------------------------------------------------------- PROXY protocol (CONN-11): no vanilla counterpart (D187)
V2_SIG = b"\r\n\r\n\x00\r\nQUIT\n"
SPEC_HAPROXY = {"v1_tcp4_status": "status", "v1_unknown_status": "status", "v2_tcp4_status": "status", "v2_local_status": "status",
                "no_header_status": "closed", "v1_garbage_status": "closed", "v1_no_cr_status": "closed", "v1_tcp4_login_address": "203.0.113.9"}


def _status_after(port, pre):
    s = socket.create_connection(("127.0.0.1", port), timeout=10)
    try:
        body = vi(0) + vi(PROTOCOL) + mcs("127.0.0.1") + struct.pack(">H", port) + vi(1)
        s.sendall(pre + vi(len(body)) + body + vi(1) + b"\x00")
        s.settimeout(3.0)
        data = b""
        end = time.time() + 4
        while time.time() < end:
            try:
                d = s.recv(65536)
            except socket.timeout:
                break
            if not d:
                return "closed" if not data else "status"
            data += d
            if b"description" in data:
                return "status"
        return "status" if b"description" in data else "closed"
    finally:
        s.close()


def haproxy_cases(lab, perf, base):
    """Pumpkin with `[networking.proxy.haproxy]` enabled: the PROXY protocol v1/v2 headers of the haproxy specification; vanilla has no counterpart, so the expected
    answers are the specification's (SPEC_HAPROXY): a valid header (TCP4, UNKNOWN, v2 PROXY/LOCAL) is consumed and the connection is served, anything else is dropped."""
    r = {}
    s = perf.Server("pumpkin", base / "haproxy", seed=SEED, vd=2, sd=2,
                    extra_cfg={("networking.proxy", "enabled"): "true", ("networking.proxy.haproxy", "enabled"): "true", ("", "scrub_ips"): "false"})
    try:
        s.ready(300)
        port = s.port
        v2 = lambda cmd, fam, addr: V2_SIG[:12] + bytes([0x20 | cmd, fam]) + struct.pack(">H", len(addr)) + addr   # noqa: E731
        r["v1_tcp4_status"] = _status_after(port, b"PROXY TCP4 203.0.113.9 127.0.0.1 4444 25565\r\n")
        r["v1_unknown_status"] = _status_after(port, b"PROXY UNKNOWN\r\n")
        r["v2_tcp4_status"] = _status_after(port, v2(1, 0x11, bytes([203, 0, 113, 9, 127, 0, 0, 1]) + struct.pack(">HH", 4444, 25565)))
        r["v2_local_status"] = _status_after(port, v2(0, 0x00, b""))
        r["no_header_status"] = _status_after(port, b"")
        r["v1_garbage_status"] = _status_after(port, b"PROXY TCP4 not-an-address 127.0.0.1 4444 25565\r\n")
        r["v1_no_cr_status"] = _status_after(port, b"PROXY TCP4 203.0.113.9 127.0.0.1 4444 25565\n")
        # a login through a v1 header: the address the server logs
        import threading
        from proto import Framer
        import queue

        class HaBot(Bot):
            def connect(self, host, port, timeout=120):
                self.sock = socket.create_connection((host, port), timeout=timeout)
                self.sock.sendall(b"PROXY TCP4 203.0.113.9 127.0.0.1 4444 25565\r\n")
                self.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
                self.sock.settimeout(None)
                self.f = Framer(self.sock)
                self.f.write(0, W().varint(PROTOCOL).string(host).u16(port).varint(2).bytes())
                self.f.write(SB["login"]["hello"], W().string(self.name).uuid(self.uuid).bytes())
                self.thread = threading.Thread(target=self._run, daemon=True)
                self.thread.start()
                self.ready.wait(timeout)
                return self
        s.drain()
        hb = HaBot("HaProxyBot").connect("127.0.0.1", port, timeout=60)
        time.sleep(1.5)
        lines = []
        while True:
            try:
                lines.append(s.q.get_nowait())
            except queue.Empty:
                break
        hb.close()
        m = [re.search(r"203\.0\.113\.9", l) for l in lines if "HaProxyBot" in l and "logged in" in l]
        r["v1_tcp4_login_address"] = next((x.group(0) for x in m if x), "none")
    finally:
        try:
            s.stop()
        except Exception:  # noqa: BLE001
            pass
    return r


CASES = [("ok", "OnOk"), ("not_joined", "OnNo"), ("wrong_hash", "OnWrong"), ("stub_500", "Err500"), ("bad_token", "OnTok"), ("bad_secret", "OnSec"),
         ("profile_name", "OnName"), ("profile_props", "OnProps"), ("profile_bad_textures", "OnBadTex"), ("no_key_after_hello", "OnNokey")]


def run_side(lab, perf, kind, base):
    r = {}
    stub = Stub()
    try:
        for boot, cases in (("plain", CASES), ("proxy", [("proxy_ip", "OnProxy")])):
            if kind == "vanilla":
                props = {"online-mode": "true", "enforce-secure-profile": "false"}
                if boot == "proxy":
                    props["prevent-proxy-connections"] = "true"
                s = perf.Server("vanilla", base / boot, seed=SEED, vd=2, sd=2, props=props,
                                jvm=["-Xmx2g", "-XX:+UseG1GC", f"-Dminecraft.api.discovery.host=http://127.0.0.1:{stub.port}"])
            else:
                orig = perf.Server._patch_config

                def patch(self, seed, vd, sd, gamemode, extra=None, _orig=orig, _boot=boot):
                    _orig(self, seed, vd, sd, gamemode, extra)
                    path = self.dir / "pumpkin.toml"
                    t = path.read_text()
                    t = re.sub(r'(?m)^online_mode = .*$', "online_mode = true", t)
                    t = re.sub(r'(?m)^encryption = .*$', "encryption = true", t)
                    url = f'url = "http://127.0.0.1:{stub.port}/hasjoined?username={{username}}&serverId={{server_hash}}"\n'
                    extra_lines = url
                    if _boot == "proxy":
                        extra_lines += "prevent_proxy_connections = true\n" \
                                       f'prevent_proxy_connection_auth_url = "http://127.0.0.1:{stub.port}/hasjoined?username={{username}}&serverId={{server_hash}}&ip={{ip}}"\n'
                        t = t.replace("prevent_proxy_connections = false\n", "")
                    t = t.replace("[networking.java.authentication]\n", "[networking.java.authentication]\n" + extra_lines, 1)
                    path.write_text(t)
                perf.Server._patch_config = patch
                try:
                    s = perf.Server("pumpkin", base / boot, seed=SEED, vd=2, sd=2)
                finally:
                    perf.Server._patch_config = orig
            try:
                s.ready(300)
                for mode, name in cases:
                    res = login_case(s.port, stub, name, mode)
                    res.pop("_thr", None)
                    r[f"{boot}_{mode}_order"] = {"compression_before_hello": res.pop("_compression_first", False)}
                    r[f"{boot}_{mode}"] = res
                    time.sleep(0.5)
            finally:
                try:
                    s.stop()
                except Exception:  # noqa: BLE001
                    pass
        if kind == "vanilla":
            r.update({"spec_haproxy_" + k: v for k, v in SPEC_HAPROXY.items()})   # D187: vanilla has no PROXY protocol; the specification's answers
        else:
            r.update({"spec_haproxy_" + k: v for k, v in haproxy_cases(lab, perf, base).items()})
    except BaseException as e:  # noqa: BLE001
        import traceback
        r["_failure"] = f"{type(e).__name__}: {e}"
        traceback.print_exc()
    finally:
        stub.stop()
    r["_hits"] = stub.hits[:40]
    return r


DOCUMENTED = {"plain_bad_secret": "D252: wording of the disconnect after a refused encryption response", "plain_bad_token": "D252: wording of the disconnect after a refused encryption response",
              "plain_profile_name": "D245: a session profile named differently from the login name (not possible with Mojang's service)",
              "plain_no_key_after_hello": "D245: wording of the disconnect for a repeated login start",
              "plain_profile_bad_textures": "D246: Pumpkin validates the textures profile property", **{f"{b}_{m}_order": "D186: Pumpkin sends login_compression before the encryption request" for b, m in [("plain", c[0]) for c in CASES] + [("proxy", "proxy_ip")]}}


def conn02_online_login_encryption():
    """CONN-02 / NET-06 / SRVC-03: online-mode login: the encryption request, the RSA / AES handshake, the session-service verification (verified, not joined, wrong hash,
    service error, bad token, bad secret), the profile name and properties the login finishes with, `prevent-proxy-connections` (the `ip` query), and a repeated login start."""


def _group_line(keys, bad, failed):
    print("  conn02_online_login_encryption: " + (f"ok ({len(keys)} cases)" if not bad and not failed else f"{len(bad) + int(failed)} mismatches ({len(keys)} cases)"))


def run(lab, fresh, show):
    import perf
    perf.PUMPKIN_BIN = Path(os.environ.get("PUMPKIN_BIN", lab.ROOT / "target" / "parity" / "pumpkin"))
    out = lab.LOCAL / "l3_conn_online"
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
        print(f"  {'~=' if k in DOCUMENTED else '!='} {k}\n      vanilla: {json.dumps(a, default=str)[:400]}\n      pumpkin: {json.dumps(b, default=str)[:400]}")
    if "_failure" in v or "_failure" in p:
        bad.append("_failure")
        print(f"  failure: vanilla={v.get('_failure')} pumpkin={p.get('_failure')}")
    if show:
        print(f"  stub paths: vanilla={v.get('_hits')} pumpkin={p.get('_hits')}")
    _group_line(keys, bad, "_failure" in v or "_failure" in p)
    print(f"[l3_conn_online] {len(keys)} cases, {len(bad)} mismatches" + (f": {', '.join(bad)}" if bad else ""))
    return {"cases": len(keys), "mismatches": len(bad)}
