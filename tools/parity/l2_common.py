"""Shared helpers of the Pass B (L2) live harnesses `l2_conn`, `l2_prog_stru_biom`, `l2_effx_blks_itms`.

Written without being run (the coordinator debugs). Not a harness: no NAME/AREA/run, so `parity.py` never lists it.

* `RawBot`: a `live_conn.ConnBot` that also logs, as synthetic events, the raw payload (hex) of selected packets.
  `raw={"set_title_text": 0, "boss_event": 16}` logs `raw:<name>` events of the play packets with the first `skip`
  bytes dropped (16 = a random uuid prefix, entity ids and similar run specific leaders); `cfg=("registry_data", ...)`
  logs `cfg:<name>` events {len, sha1} of configuration packets. Watch them with
  `S.watch(bot, None, events=("raw:set_title_text",))`. Exact bytes are the strictest comparison available: the two
  servers must serialize the packet identically (field order, varint widths, component encoding).
* `rejoin(T, h, cls=..., **kw)`: the live_conn re-login idiom with a chosen bot class (the packets of the re-login, and
  everything after it, are logged by the new class). Do this early (tick 1-3) in a scenario that needs raw events.
* `refused_login(T, h, name)`: try to log in as `name`; a refusal (login_disconnect) becomes a `login_refused` event
  on `h`'s log with the flattened disconnect text, a success a `login_ok` event and the extra bot is closed again.
* small scenario helpers: `bn`, `give`, `U`, `probe`, `store`.
"""
import os
import ast
import hashlib
import json
import sys
import threading
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE / "bot"))
sys.path.insert(0, str(HERE / "harnesses"))
import live_lib as L  # noqa: E402,F401
import live_conn  # noqa: E402
from live_conn import ConnBot, tolerant, _wait_gone  # noqa: E402,F401
from proto import CB_NAME, Buf, W  # noqa: E402,F401


def _nbt_payload(t, b, p):
    """Canonical bytes of the payload of an NBT tag of type `t` at `b[p:]`, and the end offset (compounds sorted by key)."""
    def need(n):
        if p + n > len(b):
            raise ValueError("short")
    if t in (1, 2, 3, 4, 5, 6):
        n = {1: 1, 2: 2, 3: 4, 4: 8, 5: 4, 6: 8}[t]
        need(n)
        return b[p:p + n], p + n
    if t == 8:
        need(2)
        n = int.from_bytes(b[p:p + 2], "big")
        need(2 + n)
        return b[p:p + 2 + n], p + 2 + n
    if t in (7, 11, 12):
        need(4)
        n = int.from_bytes(b[p:p + 4], "big")
        if n > 1 << 20:
            raise ValueError("big")
        w = {7: 1, 11: 4, 12: 8}[t] * n
        need(4 + w)
        return b[p:p + 4 + w], p + 4 + w
    if t == 9:
        need(5)
        it, n = b[p], int.from_bytes(b[p + 1:p + 5], "big")
        if n > 1 << 16 or it > 12 or (it == 0 and n):
            raise ValueError("list")
        out, q = bytearray(b[p:p + 5]), p + 5
        for _ in range(n):
            part, q = _nbt_payload(it, b, q)
            out += part
        return bytes(out), q
    if t == 10:
        ents, q = [], p
        while True:
            need(1)
            it = b[q]
            q += 1
            if it == 0:
                break
            if it > 12:
                raise ValueError("tag")
            need(2)
            n = int.from_bytes(b[q:q + 2], "big")
            need(2 + n)
            name = b[q + 2:q + 2 + n]
            q += 2 + n
            part, q = _nbt_payload(it, b, q)
            ents.append((name, bytes([it]) + n.to_bytes(2, "big") + name + part))
        ents.sort(key=lambda e: e[0])
        return b"".join(e[1] for e in ents) + b"\0", q
    raise ValueError("type")


def canon_nbt(payload):
    """Re-emit every NBT compound found in a packet payload with its keys sorted. Vanilla writes compound entries in
    hash-map order, Pumpkin in insertion order: the client reads both the same, so only the key order is normalised
    (compounds are found by scanning for a TAG_Compound byte that parses as a complete compound)."""
    out, i = bytearray(), 0
    while i < len(payload):
        if payload[i] == 0x0A:
            try:
                body, end = _nbt_payload(10, payload, i + 1)
            except (ValueError, IndexError):
                body = None
            if body is not None and end > i + 2:
                out.append(0x0A)
                out += body
                i = end
                continue
        out.append(payload[i])
        i += 1
    return bytes(out)


def canon_update_recipes(payload):
    b = Buf(payload)
    sets = {}
    for _ in range(b.varint()):
        key = b.take(b.varint()).decode()
        sets[key] = sorted(b.varint() for _ in range(b.varint()))
    rest = b.rest()
    return {"sets": {k: {"n": len(v), "sha1": hashlib.sha1(json.dumps(v).encode()).hexdigest()[:12]} for k, v in sorted(sets.items())},
            "stonecutter": {"len": len(rest), "sha1": hashlib.sha1(rest).hexdigest()[:16]}}


def canon_tags(p):
    """`update_tags` payload (registry -> [(tag id, [ids])]) as an order independent digest plus the tag counts: vanilla
    writes tags in hash-map order, Pumpkin in table order."""
    pos = 0

    def var():
        nonlocal pos
        v = sh = 0
        while True:
            b = p[pos]
            pos += 1
            v |= (b & 0x7F) << sh
            sh += 7
            if not b & 0x80:
                return v

    def string():
        nonlocal pos
        n = var()
        s = p[pos:pos + n].decode("utf-8", "replace")
        pos += n
        return s

    regs = {}
    try:
        for _ in range(var()):
            reg = string()
            tags = {}
            for _ in range(var()):
                tid = string()
                tags[tid] = sorted(var() for _ in range(var()))
            regs[reg] = tags
    except IndexError:
        return {"len": len(p), "parse_error": True}
    body = json.dumps(regs, sort_keys=True)
    return {"len": len(p), "sha1": hashlib.sha1(body.encode()).hexdigest()[:16],
            "tags": {r: len(t) for r, t in sorted(regs.items())},
            "parity": {r: sorted(k for k in t if not k.startswith("minecraft:")) for r, t in sorted(regs.items())
                       if any(not k.startswith("minecraft:") for k in t)}}


def canon_biomes(p):
    """`chunks_biomes` payload with every biome container rewritten canonically: entries that no cell uses are dropped
    (vanilla keeps the unused default plains entry of a generated section whose cells are all another biome, Pumpkin
    stores such a section single valued: wire equivalent), the used entries keep their order, bits per entry are the
    minimum. The chunk positions and the section count stay."""
    pos = 0

    def var():
        nonlocal pos
        v = sh = 0
        while True:
            b = p[pos]
            pos += 1
            v |= (b & 0x7F) << sh
            sh += 7
            if not b & 0x80:
                return v

    def enc(v):
        out = bytearray()
        while True:
            if v < 0x80:
                out.append(v)
                return bytes(out)
            out.append(v & 0x7F | 0x80)
            v >>= 7

    out = bytearray()
    try:
        n = var()
        out += enc(n)
        for _ in range(n):
            out += p[pos:pos + 8]
            pos += 8
            length = var()
            end = pos + length
            body = bytearray()
            while pos < end:
                bits = p[pos]
                pos += 1
                if bits == 0:
                    body += b"\0" + enc(var())
                    continue
                if bits <= 3:
                    pal = [var() for _ in range(var())]
                else:
                    pal = None                  # direct: the entries are registry ids
                per = 64 // bits
                longs = -(-64 // per)
                cells = []
                for i in range(longs):
                    w = int.from_bytes(p[pos:pos + 8], "big")
                    pos += 8
                    for j in range(per):
                        if len(cells) < 64:
                            cells.append(w >> (j * bits) & ((1 << bits) - 1))
                vals = [pal[c] if pal is not None else c for c in cells]
                used = []
                for v in vals:
                    if v not in used:
                        used.append(v)
                if pal is not None:             # keep the stored order of the used entries
                    used = [v for v in pal if v in used]
                if len(used) == 1:
                    body += b"\0" + enc(used[0])
                    continue
                nb = max(1, (len(used) - 1).bit_length())
                body += bytes([nb]) + enc(len(used)) + b"".join(enc(v) for v in used)
                per2 = 64 // nb
                for i in range(-(-64 // per2)):
                    w = 0
                    for j in range(per2):
                        k = i * per2 + j
                        if k < 64:
                            w |= used.index(vals[k]) << (j * nb)
                    body += w.to_bytes(8, "big")
            out += enc(len(body)) + body
    except (IndexError, ValueError):
        return p
    return bytes(out)


class RawBot(ConnBot):
    def __init__(self, name, raw=None, cfg=(), parse=None):
        super().__init__(name)
        self.raw = dict(raw or {})
        self.cfg = set(cfg)
        self.parse = dict(parse or {})      # play packet name -> fn(Buf) -> dict, logged as `p:<name>`

    def _handle(self, pid, payload):
        st = self.state
        name = CB_NAME[st].get(pid, f"#{pid}")
        if st == "play" and name in self.raw:
            skip = self.raw[name]
            if isinstance(skip, tuple) and skip[0] == "tags":   # update_tags: digest independent of the (hash map) order
                self._syn("raw:" + name, canon_tags(payload[skip[1]:]))
            elif isinstance(skip, tuple) and skip[0] == "biomes":   # chunks_biomes: unused palette entries dropped
                self._syn("raw:" + name, {"hex": canon_biomes(payload[skip[1]:]).hex()})
            elif isinstance(skip, tuple) and skip[0] == "recipes":   # update_recipes: property sets as {key: sorted item ids} (vanilla's map and set order vary per run) + the ordered stonecutter bytes
                self._syn("raw:" + name, canon_update_recipes(payload))
            elif isinstance(skip, tuple) and skip[0] == "attrs":     # update_attributes without the entity id, attributes sorted by id (vanilla: map order)
                b = Buf(payload)
                b.varint()
                items = []
                for _ in range(b.varint()):
                    aid, base = b.varint(), b.f64()
                    mods = sorted((b.string(), b.f64(), b.u8()) for _ in range(b.varint()))
                    items.append((aid, base, mods))
                self._syn("raw:" + name, {"attributes": sorted(items)})
            elif isinstance(skip, tuple) and skip[0] == "effect":    # update_mob_effect without the entity id and the (tick dependent) duration
                b = Buf(payload)
                b.varint()
                eid, amp = b.varint(), b.varint()
                b.varint()
                self._syn("raw:" + name, {"effect": eid, "amplifier": amp, "flags": b.u8()})
            elif isinstance(skip, tuple) and skip[0] == "auto":   # ("auto", skip): the bytes when short (<= 400), else the digest
                body = payload[skip[1]:]
                mode = skip[2] if len(skip) > 2 else ""
                if mode in ("v", "cv"):     # strip the leading VarInt (an entity id, or the container id) and for "cv" the next one (the state id)
                    b = Buf(body)
                    b.varint()
                    lead = body[:b.i] if mode == "cv" else b""
                    if mode == "cv":
                        b.varint()
                    body = lead + b.rest()
                elif mode == "i":           # strip the leading int (the entity id of `login`)
                    body = body[4:]
                self._syn("raw:" + name, {"hex": body.hex()} if len(body) <= 400 else {"len": len(payload), "sha1": hashlib.sha1(body).hexdigest()[:16]})
            elif isinstance(skip, tuple):       # ("sha", skip): digest instead of the bytes (large packets)
                self._syn("raw:" + name, {"len": len(payload), "sha1": hashlib.sha1(payload[skip[1]:]).hexdigest()[:16]})
            else:
                self._syn("raw:" + name, {"hex": canon_nbt(payload[skip:]).hex()})
        elif st == "play" and name in self.parse:
            try:
                d = self.parse[name](Buf(payload))
            except Exception as e:  # noqa: BLE001 - a layout surprise shows up as an event, not a crash
                d = {"parse_error": type(e).__name__ + ":" + str(e)[:60]}
            self._syn("p:" + name, d)
        elif st == "config" and name == "update_tags" and "canonical_cfg_tags" in self.raw:
            self._syn("cfg:update_tags", canon_tags(payload))
        elif st == "config" and name in self.cfg:
            self._syn("cfg:" + name, {"len": len(payload), "sha1": hashlib.sha1(payload).hexdigest()[:16], **({"hex": payload.hex()[:int(os.environ.get("PARITY_CFG_HEX", "0"))]} if os.environ.get("PARITY_CFG_HEX") else {})})
        super()._handle(pid, payload)


def rejoin(T, h, cls=RawBot, close_old=True, **kw):
    """Re-login `h` (same name) with a `cls(name, **kw)` bot; see `live_conn.rejoin`."""
    run, d = T.run, T.run.d
    old = run.bots[h.label]
    if close_old:
        old.close()
        _wait_gone(d, h.label)
    nb = cls(h.label, **kw)
    nb.log = old.log
    nb.mark(T.tick)
    th = threading.Thread(target=lambda: nb.connect("127.0.0.1", d.port, timeout=120), daemon=True)
    th.start()
    for _ in range(400):
        if nb.ready.is_set():
            break
        d.step(1)
        time.sleep(0.05)
    th.join(30)
    if not nb.ready.is_set() or nb.closed:
        raise RuntimeError(f"{d.side}: re-login of {h.label} failed: {nb.closed}")
    run.bots[h.label] = nb
    for _ in range(100):
        if nb.join_done:
            break
        d.step(1)
        time.sleep(0.05)
    time.sleep(0.3)
    d.settle_bot(nb)
    return nb


def run_blocking(T, fn, steps=120):
    """Run `fn()` (blocking network I/O against the server under test) in a thread while the server is stepped, so a
    Pumpkin run (ticks driven by the harness) answers too. Returns ("ok", value) or ("err", repr)."""
    d = T.run.d
    box = {}

    def go():
        try:
            box["v"] = fn()
        except Exception as e:  # noqa: BLE001
            box["e"] = repr(e)
    th = threading.Thread(target=go, daemon=True)
    th.start()
    for _ in range(steps):
        if not th.is_alive():
            break
        d.step(1)
        time.sleep(0.05)
    th.join(5)
    return ("ok", box["v"]) if "v" in box else ("err", box.get("e", "timeout"))


def flat_text(c):
    """Flatten a JSON text component (string / dict / list) to its translation keys and literal text."""
    if isinstance(c, str):
        return c
    if isinstance(c, list):
        return "".join(flat_text(x) for x in c)
    if isinstance(c, dict):
        out = c.get("translate") or c.get("text") or ""
        if "with" in c:
            out += "(" + ",".join(flat_text(x) for x in c["with"]) + ")"
        if "extra" in c:
            out += "".join(flat_text(x) for x in c["extra"])
        return out
    return str(c)


def refused_login(T, h, name):
    """Connect a fresh bot called `name` to the server being driven. Logs `login_refused {text}` / `login_ok {}` on h."""
    d = T.run.d
    old = T.run.bots[h.label]
    nb = ConnBot(name)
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
        old.log.append((old.markv, "login_ok", {"name": name}, 0))
        nb.close()
        _wait_gone(d, name)
        return
    err = box.get("err", "no answer")
    text = err
    if "login refused: " in err:
        try:
            raw = ast.literal_eval(err.split("login refused: ", 1)[1])
            text = flat_text(json.loads(Buf(raw).string()))
        except Exception:  # noqa: BLE001 - keep the raw text, a form difference shows up as a mismatch
            text = err[-160:]
    old.log.append((old.markv, "login_refused", {"text": text}, 0))


# ------------------------------------------------------------------------------------------------ packet parsers
def flat_nbt(v):
    """Flatten a component read with `Buf.nbt()` (string tag or compound)."""
    if isinstance(v, str):
        return v
    if isinstance(v, list):
        return "".join(flat_nbt(x) for x in v)
    if isinstance(v, dict):
        out = v.get("translate") or v.get("text") or ""
        if "with" in v:
            out += "(" + ",".join(flat_nbt(x) for x in v["with"]) + ")"
        if "extra" in v:
            out += "".join(flat_nbt(x) for x in v["extra"])
        return out
    return str(v)


def parse_adv(b):
    """update_advancements (26.3 layout, as written by Pumpkin and read by the vanilla client): reset flag, added
    advancements (id, parent, display summary, requirements, telemetry flag, x/y), removed ids, progress per advancement as
    {criterion: obtained?} (the obtained timestamp is wall-clock time and is dropped), show flag. Maps are sorted by id
    (vanilla writes them in hash-map order). Icons with data components stop the parse: `error` names what was read."""
    out = {"reset": b.bool(), "added": []}
    try:
        for _ in range(b.varint()):
            a = {"id": b.string(), "parent": b.string() if b.bool() else None}
            if b.bool():
                a["title"] = flat_nbt(b.nbt())
                a["description"] = flat_nbt(b.nbt())
                icon = [b.varint(), b.varint()]
                added, removed = b.varint(), b.varint()
                if added or removed:
                    raise ValueError("icon with components")
                a["icon"] = icon
                a["frame"] = b.varint()
                flags = b.i32()
                a["flags"] = flags
                if flags & 1:
                    a["background"] = b.string()
            a["requirements"] = [[b.string() for _ in range(b.varint())] for _ in range(b.varint())]
            a["telemetry"] = b.bool()
            a["xy"] = [round(b.f32(), 3), round(b.f32(), 3)]
            out["added"].append(a)
    except Exception as e:  # noqa: BLE001
        out["error"] = type(e).__name__ + ":" + str(e)[:40]
        out["added"] = sorted(x["id"] for x in out["added"] if "id" in x)
        return out
    out["added"].sort(key=lambda a: a["id"])
    out["removed"] = sorted(b.string() for _ in range(b.varint()))
    prog = {}
    for _ in range(b.varint()):
        aid = b.string()
        crit = {}
        for _ in range(b.varint()):
            c = b.string()
            has = b.bool()
            if has:
                b.i64()
            crit[c] = has
        prog[aid] = dict(sorted(crit.items()))
    out["progress"] = dict(sorted(prog.items()))
    out["show"] = b.bool()
    return out


def parse_text(b):
    return {"text": flat_nbt(b.nbt())}


def parse_titles_animation(b):
    return {"fade_in": b.i32(), "stay": b.i32(), "fade_out": b.i32()}


def _custom_stat_names():
    from proto import ROOT
    return json.loads((ROOT / "assets" / "custom_stats.json").read_text())


_TIME_STATS = {"play_time", "total_world_time", "time_since_death", "time_since_rest", "sneak_time", "leave_game"}


def parse_award_stats(b):
    """award_stats: sorted (category id, stat id or custom stat name, value) triples. Category 8 is `minecraft:custom`;
    its stat ids are named and the time based ones (play time, world time, time since death/rest) are dropped: they count
    ticks since the player joined, which differs between the servers' bot join procedures."""
    names = _custom_stat_names()
    out = []
    for _ in range(b.varint()):
        cat, sid, val = b.varint(), b.varint(), b.varint()
        if cat == 8:
            n = names[sid] if sid < len(names) else sid
            if n in _TIME_STATS:
                continue
            out.append((cat, n, val))
        else:
            out.append((cat, sid, val))
    return {"stats": sorted(out, key=lambda t: (t[0], str(t[1])))}


# ------------------------------------------------------------------------------------------------ scenario helpers
def bn(S, bot):
    return bot.label[:-len(str(S.idx))]


def give(S, bot, slot, item, tick=1):
    S.cmd("item replace entity {bot:%s} %s with %s" % (bn(S, bot), slot, item), tick=tick)


def U(h):
    return L.hyphen(h.uuid)


PNOAI = "PersistenceRequired:1b,NoAI:1b,Silent:1b,Rotation:[180f,0f],Invulnerable:1b"


def probe(S, n=0, x=-6.5, z=6.5):
    """A NoAI zombie whose AbsorptionAmount receives numeric command results (see `store`)."""
    return S.summon("zombie", x + n, 0, z, PNOAI, label=f"lp{n}_{S.idx}")


def store(S, p, tick, expr, how="result", prefix="", known=""):
    """`execute store <how> entity <p> AbsorptionAmount float 1 <expr>`; the probe's final value is compared."""
    S.cmd(f"{prefix}execute store {how} entity {U(p)} AbsorptionAmount float 1 {expr}", tick=tick)
    S.record(p, "AbsorptionAmount", mode="final", known=known)


def floor(S, half=30, z0=-8, z1=20):
    S.extent = (-32, -32, 32, 32)
    S.fill(-half, -1, z0, half, -1, z1, "stone")
