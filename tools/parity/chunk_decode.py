"""Decoder of the 26.4 `level_chunk_with_light` payload (NET-05): heightmaps, block / biome sections expanded to one global id per cell (palette
order and bit width are encoder choices, not content), block entities (with NBT) and the light masks and arrays. `decode(payload) -> dict`."""
import struct


class R:
    def __init__(self, b):
        self.b, self.i = b, 0

    def take(self, n):
        v = self.b[self.i:self.i + n]
        if len(v) != n:
            raise ValueError("payload ends early")
        self.i += n
        return v

    def u8(self):
        return self.take(1)[0]

    def i16(self):
        return struct.unpack(">h", self.take(2))[0]

    def i32(self):
        return struct.unpack(">i", self.take(4))[0]

    def i64(self):
        return struct.unpack(">q", self.take(8))[0]

    def varint(self):
        n = s = 0
        while True:
            c = self.u8()
            n |= (c & 0x7F) << s
            if not c & 0x80:
                return n
            s += 7

    def longs(self, n):
        return list(struct.unpack(">%dq" % n, self.take(8 * n))) if n else []


def nbt_tag(r, t):
    if t == 1: return r.u8()
    if t == 2: return r.i16()
    if t == 3: return r.i32()
    if t == 4: return r.i64()
    if t == 5: return struct.unpack(">f", r.take(4))[0]
    if t == 6: return struct.unpack(">d", r.take(8))[0]
    if t == 7: return list(r.take(r.i32()))
    if t == 8: return r.take(struct.unpack(">H", r.take(2))[0]).decode("utf8", "replace")
    if t == 9:
        it = r.u8()
        return [nbt_tag(r, it) for _ in range(r.i32())]
    if t == 10:
        out = {}
        while True:
            tt = r.u8()
            if tt == 0:
                return out
            k = r.take(struct.unpack(">H", r.take(2))[0]).decode("utf8", "replace")
            out[k] = nbt_tag(r, tt)
    if t == 11: return [r.i32() for _ in range(r.i32())]
    if t == 12: return r.longs(r.i32())
    raise ValueError("nbt tag %d" % t)


def container(r, cells, max_palette_bits):
    """-> list of `cells` global ids."""
    bits = r.u8()
    if bits == 0:
        return [r.varint()] * cells
    pal = None
    if bits <= max_palette_bits:
        pal = [r.varint() for _ in range(r.varint())]
    per = 64 // bits
    data = r.longs((cells + per - 1) // per)
    mask = (1 << bits) - 1
    out = []
    for i in range(cells):
        v = (data[i // per] >> ((i % per) * bits)) & mask
        out.append(pal[v] if pal is not None else v)
    return out


def bitset(r):
    """26.3 `ByteBufCodecs.BIT_SET`: a byte array (`BitSet.toByteArray`, little endian); returned as an int mask."""
    return int.from_bytes(bytes(r.take(r.varint())), "little")


def decode(payload, light=True):
    r = R(payload)
    d = {"x": r.i32(), "z": r.i32()}
    d["heightmaps"] = {}
    for _ in range(r.varint()):
        t = r.varint()
        d["heightmaps"][t] = r.longs(r.varint())
    buf = R(r.take(r.varint()))
    secs = []
    while buf.i < len(buf.b):
        ne, fl = buf.i16(), buf.i16()
        secs.append({"nonempty": ne, "fluids": fl, "blocks": container(buf, 4096, 8), "biomes": container(buf, 4096, 8)})
    d["sections"] = secs
    d["block_entities"] = []
    for _ in range(r.varint()):
        xz, y, ty = r.u8(), r.i16(), r.varint()
        t = r.u8()
        d["block_entities"].append({"x": xz >> 4, "z": xz & 15, "y": y, "type": ty, "nbt": nbt_tag(r, t) if t else None})
    if not light:       # content only: the light part is not read (and trailing bytes are not an error)
        return d
    d["sky_mask"], d["block_mask"], d["empty_sky"], d["empty_block"] = bitset(r), bitset(r), bitset(r), bitset(r)
    d["sky"] = [r.take(r.varint()) for _ in range(r.varint())]
    d["block"] = [r.take(r.varint()) for _ in range(r.varint())]
    if r.i != len(payload):
        raise ValueError("%d trailing bytes" % (len(payload) - r.i))
    return d
