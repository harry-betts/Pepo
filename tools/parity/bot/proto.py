"""Minecraft Java protocol primitives for the parity bot (protocol of `assets/packets.json`, 26.3 = 777).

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
        """ItemStack.OPTIONAL_STREAM_CODEC: count, item id, component patch. Components have no length prefix, so a
        stack with a non-empty patch is returned with `components: <raw>` and the rest of the buffer is consumed."""
        count = self.varint()
        if count <= 0:
            return None
        item = self.varint()
        added, removed = self.varint(), self.varint()
        out = {"id": item, "count": count}
        if added or removed:
            out["components"] = f"+{added}-{removed}:" + self.rest().hex()
        return out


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
