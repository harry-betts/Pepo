"""Minecraft Java protocol primitives for the parity bot (protocol of `assets/packets.json`, 26.4.1 = 779).

Only what the bot needs: framing (with optional zlib compression), VarInt/VarLong, strings, UUIDs, block positions,
network NBT (nameless root, skipped or decoded to Python values), `LpVec3` velocities and item stacks without data
components. Packet ids come from the repo's extracted `assets/packets.json`, so a protocol bump only needs new assets.
"""
import json
import struct
import uuid as uuidlib
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
PACKETS = json.loads((ROOT / "assets" / "packets.json").read_text())
PROTOCOL = PACKETS["version"]

SB = {state: ids for state, ids in PACKETS["serverbound"].items()}
CB_NAME = {state: {i: n for n, i in ids.items()} for state, ids in PACKETS["clientbound"].items()}
# 26.4 renamed two login packets; the harnesses keep using the older names
for _i, _n in CB_NAME["login"].items():
    CB_NAME["login"][_i] = {"setup_compression": "login_compression", "key": "hello"}.get(_n, _n)


class Short(Exception):
    pass


class Buf:
    def __init__(self, data, pos=0):
        self.d, self.i = data, pos

    def left(self):
        return len(self.d) - self.i

    def take(self, n):
        if self.i + n > len(self.d):
            raise Short(f"need {n} bytes at {self.i}/{len(self.d)}")
        b = self.d[self.i:self.i + n]
        self.i += n
        return b

    def rest(self):
        b = self.d[self.i:]
        self.i = len(self.d)
        return b

    def u8(self):
        return self.take(1)[0]

    def i8(self):
        return struct.unpack(">b", self.take(1))[0]

    def bool(self):
        return self.u8() != 0

    def i16(self):
        return struct.unpack(">h", self.take(2))[0]

    def u16(self):
        return struct.unpack(">H", self.take(2))[0]

    def i32(self):
        return struct.unpack(">i", self.take(4))[0]

    def i64(self):
        return struct.unpack(">q", self.take(8))[0]

    def f32(self):
        return struct.unpack(">f", self.take(4))[0]

    def f64(self):
        return struct.unpack(">d", self.take(8))[0]

    def varint(self):
        out = shift = 0
        while True:
            b = self.u8()
            out |= (b & 0x7F) << shift
            if not b & 0x80:
                break
            shift += 7
            if shift > 35:
                raise ValueError("varint too long")
        return out - (1 << 32) if out & (1 << 31) else out

    def varlong(self):
        out = shift = 0
        while True:
            b = self.u8()
            out |= (b & 0x7F) << shift
            if not b & 0x80:
                break
            shift += 7
        return out - (1 << 64) if out & (1 << 63) else out

    def string(self):
        return self.take(self.varint()).decode("utf-8")

    def uuid(self):
        return self.take(16).hex()

    def blockpos(self):
        v = self.i64()
        y, z = v & 0xFFF, (v >> 12) & 0x3FFFFFF
        return (v >> 38, y - (1 << 12) if y & 0x800 else y, z - (1 << 26) if z & 0x2000000 else z)

    def angle(self):
        return self.u8() * 360.0 / 256.0

    def lpvec3(self):
        """`LpVec3` (velocity): 0 byte = zero, else 48 bits of 3 x 15-bit quantised components + scale."""
        a = self.u8()
        if a == 0:
            return (0.0, 0.0, 0.0)
        b = self.u8()
        c = self.u32()
        packed = a | (b << 8) | (c << 16)
        scale = packed & 3
        if packed & 4:
            scale |= (self.varint() & 0xFFFFFFFF) << 2

        def comp(q):
            return (min(q & 0x7FFF, 32766) * 2.0 / 32766.0 - 1.0) * scale
        return (comp(packed >> 3), comp(packed >> 18), comp(packed >> 33))

    def u32(self):
        return struct.unpack(">I", self.take(4))[0]

    def nbt(self):
        """Network NBT: type byte + payload (no root name). -> Python value (compound = dict)."""
        t = self.u8()
        if t == 0:
            return None
        return self._nbt_payload(t)

    def _nbt_payload(self, t):
        if t == 1:
            return self.i8()
        if t == 2:
            return self.i16()
        if t == 3:
            return self.i32()
        if t == 4:
            return self.i64()
        if t == 5:
            return self.f32()
        if t == 6:
            return self.f64()
        if t == 7:
            return list(self.take(self.i32()))
        if t == 8:
            return self.take(self.u16()).decode("utf-8", "replace")
        if t == 9:
            et, n = self.u8(), self.i32()
            return [self._nbt_payload(et) for _ in range(max(n, 0))]
        if t == 10:
            d = {}
            while True:
                et = self.u8()
                if et == 0:
                    return d
                k = self.take(self.u16()).decode("utf-8", "replace")
                d[k] = self._nbt_payload(et)
        if t == 11:
            return [self.i32() for _ in range(self.i32())]
        if t == 12:
            return [self.i64() for _ in range(self.i32())]
        raise ValueError(f"bad nbt tag {t}")

    def item(self):
        """ItemStack.OPTIONAL_STREAM_CODEC: count, item id, component patch. Added components (id, value) are decoded
        with `COMPONENT_READERS` (debug19), sorted by id (vanilla writes them in identity-hash order) and unordered
        maps (enchantments) are sorted; the first component without a reader stops the decode and the rest of the
        buffer stays as `raw` hex (`components` is then a dict with a `_raw` key)."""
        count = self.varint()
        if count <= 0:
            return None
        item = self.varint()
        added, removed = self.varint(), self.varint()
        out = {"id": item, "count": count}
        if added or removed:
            comps = {}
            for k in range(added):
                start = self.i
                cid = self.varint()
                rd = COMPONENT_READERS.get(cid)
                name = COMPONENT_NAMES.get(cid, f"#{cid}")
                try:
                    if rd is None:
                        raise ValueError("no reader")
                    comps[name] = rd(self)
                except (ValueError, Short, IndexError, UnicodeDecodeError):
                    self.i = start
                    comps["_raw"] = f"+{added - k}-{removed}:" + self.rest().hex()
                    out["components"] = comps
                    return out
            rem = sorted(COMPONENT_NAMES.get(r, f"#{r}") for r in (self.varint() for _ in range(removed)))
            out["components"] = dict(sorted(comps.items()))
            if rem:
                out["components_removed"] = rem
        return out


def _comp_names():
    p = ROOT / "assets" / "data_component.json"
    try:
        return {v["id"]: k.replace("minecraft:", "") for k, v in json.loads(p.read_text()).items()}
    except OSError:
        return {}


COMPONENT_NAMES = _comp_names()


def _enchants(b):
    """Holder map: sorted (enchantment registry id, level) pairs (identity-hash order on vanilla)."""
    return sorted((b.varint(), b.varint()) for _ in range(b.varint()))


def _tooltip_display(b):
    return {"hide_tooltip": b.bool(), "hidden_components": sorted(b.varint() for _ in range(b.varint()))}


def _custom_model_data(b):
    return {"floats": [b.f32() for _ in range(b.varint())], "flags": [b.bool() for _ in range(b.varint())],
            "strings": [b.string() for _ in range(b.varint())], "colors": [b.i32() for _ in range(b.varint())]}


# keyed by 26.3 ids; `_current_ids` below moves them to the ids of assets/data_component.json (26.4 inserted
# `dispense_behavior` at 45)
COMPONENT_READERS = {
    0: lambda b: b.nbt(),                                   # custom_data
    1: lambda b: b.varint(),                                # max_stack_size
    2: lambda b: b.varint(),                                # max_damage
    3: lambda b: b.varint(),                                # damage
    4: lambda b: None,                                      # unbreakable (unit)
    6: lambda b: b.nbt(),                                   # custom_name
    9: lambda b: b.nbt(),                                   # item_name
    10: lambda b: b.string(),                               # item_model
    11: lambda b: [b.nbt() for _ in range(b.varint())],     # lore
    12: lambda b: b.varint(),                               # rarity
    13: _enchants,                                          # enchantments
    17: _custom_model_data,
    18: _tooltip_display,
    19: lambda b: b.varint(),                               # repair_cost
    20: lambda b: None,                                     # creative_slot_lock
    21: lambda b: b.bool(),                                 # enchantment_glint_override
    22: lambda b: None,                                     # intangible_projectile (empty tag)
    34: lambda b: None,                                     # glider
    45: _enchants,                                          # stored_enchantments
    47: lambda b: b.i32(),                                  # dyed_color
    48: lambda b: b.varint(),                               # map_id
    49: lambda b: b.nbt(),                                  # map_decorations (no stream codec: NBT)
    51: lambda b: [b.item() for _ in range(b.varint())],    # charged_projectiles
    54: lambda b: b.f32(),                                  # potion_duration_scale
    60: lambda b: b.nbt(),                                  # entity_data
    61: lambda b: b.nbt(),                                  # bucket_entity_data
    65: lambda b: b.varint(),                               # ominous_bottle_amplifier
    111: lambda b: b.varint(),                              # axolotl/variant
}


def _current_ids(readers):
    by_name = {n: i for i, n in COMPONENT_NAMES.items()}
    old = lambda i: i if i < 45 else i + 1  # noqa: E731
    out = {old(i): rd for i, rd in readers.items()}
    assert not by_name or COMPONENT_NAMES.get(old(111)) == "axolotl/variant"
    return out


COMPONENT_READERS = _current_ids(COMPONENT_READERS)


class W:
    def __init__(self):
        self.b = bytearray()

    def bytes(self):
        return bytes(self.b)

    def raw(self, b):
        self.b += b
        return self

    def u8(self, v):
        self.b += struct.pack(">B", v & 0xFF)
        return self

    def bool(self, v):
        return self.u8(1 if v else 0)

    def i16(self, v):
        self.b += struct.pack(">h", v)
        return self

    def u16(self, v):
        self.b += struct.pack(">H", v)
        return self

    def i32(self, v):
        self.b += struct.pack(">i", v)
        return self

    def i64(self, v):
        self.b += struct.pack(">q", v)
        return self

    def f32(self, v):
        self.b += struct.pack(">f", v)
        return self

    def f64(self, v):
        self.b += struct.pack(">d", v)
        return self

    def varint(self, v):
        v &= 0xFFFFFFFF
        while True:
            if v & ~0x7F == 0:
                self.b.append(v)
                return self
            self.b.append((v & 0x7F) | 0x80)
            v >>= 7

    def varlong(self, v):
        v &= 0xFFFFFFFFFFFFFFFF
        while True:
            if v & ~0x7F == 0:
                self.b.append(v)
                return self
            self.b.append((v & 0x7F) | 0x80)
            v >>= 7

    def string(self, s):
        e = s.encode("utf-8")
        self.varint(len(e))
        self.b += e
        return self

    def uuid(self, hexstr):
        self.b += bytes.fromhex(hexstr)
        return self

    def blockpos(self, x, y, z):
        v = ((x & 0x3FFFFFF) << 38) | ((z & 0x3FFFFFF) << 12) | (y & 0xFFF)
        self.b += struct.pack(">Q", v)
        return self


def varint_bytes(v):
    return W().varint(v).bytes()


def offline_uuid(name):
    """Offline-mode player UUID (`UUIDUtil.createOfflinePlayerUUID`): UUID v3 of "OfflinePlayer:<name>"."""
    import hashlib
    h = bytearray(hashlib.md5(f"OfflinePlayer:{name}".encode()).digest())
    h[6] = (h[6] & 0x0F) | 0x30
    h[8] = (h[8] & 0x3F) | 0x80
    return bytes(h).hex()


def hyphen(h):
    return str(uuidlib.UUID(hex=h))


class Framer:
    """Packet framing: [len][(dataLen)][id + payload], zlib when compression is enabled."""

    def __init__(self, sock):
        self.sock = sock
        self.threshold = -1
        self.buf = bytearray()

    def _recv_exact(self, n):
        while len(self.buf) < n:
            chunk = self.sock.recv(1 << 16)
            if not chunk:
                raise ConnectionError("server closed the connection")
            self.buf += chunk
        out = bytes(self.buf[:n])
        del self.buf[:n]
        return out

    def _read_varint(self):
        out = shift = 0
        while True:
            b = self._recv_exact(1)[0]
            out |= (b & 0x7F) << shift
            if not b & 0x80:
                return out
            shift += 7

    def read(self):
        """-> (packet id, payload bytes)."""
        n = self._read_varint()
        data = self._recv_exact(n)
        if self.threshold >= 0:
            b = Buf(data)
            dlen = b.varint()
            data = zlib.decompress(b.rest()) if dlen else b.rest()
        b = Buf(data)
        pid = b.varint()
        return pid, data[b.i:]

    def write(self, pid, payload=b""):
        body = varint_bytes(pid) + payload
        if self.threshold >= 0:
            if len(body) >= self.threshold:
                body = varint_bytes(len(body)) + zlib.compress(body)
            else:
                body = b"\x00" + body
        self.sock.sendall(varint_bytes(len(body)) + body)
