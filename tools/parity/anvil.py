"""Minimal Anvil (.mca) + NBT reader for comparing vanilla and Pumpkin world output."""
import gzip
import struct
import zlib
from pathlib import Path


class Byte(int):
    """NBT byte (an int for every comparison; keeps the tag type for canonical dumps)"""


class Short(int):
    pass


class Long(int):
    pass


class Float(float):
    pass


class NbtReader:
    def __init__(self, data):
        self.d = data
        self.p = 0

    def read(self, fmt):
        v = struct.unpack_from(">" + fmt, self.d, self.p)
        self.p += struct.calcsize(">" + fmt)
        return v[0]

    def string(self):
        n = self.read("H")
        s = self.d[self.p:self.p + n].decode("utf-8", "surrogatepass")
        self.p += n
        return s

    def payload(self, t):
        if t == 1: return Byte(self.read("b"))
        if t == 2: return Short(self.read("h"))
        if t == 3: return self.read("i")
        if t == 4: return Long(self.read("q"))
        if t == 5: return Float(self.read("f"))
        if t == 6: return self.read("d")
        if t == 7:
            n = self.read("i"); v = list(self.d[self.p:self.p + n]); self.p += n; return v
        if t == 8: return self.string()
        if t == 9:
            it = self.read("b"); n = self.read("i")
            return [self.payload(it) for _ in range(n)]
        if t == 10:
            out = {}
            while True:
                it = self.read("b")
                if it == 0: return out
                k = self.string()
                out[k] = self.payload(it)
        if t == 11:
            n = self.read("i"); v = list(struct.unpack_from(f">{n}i", self.d, self.p)); self.p += 4 * n; return v
        if t == 12:
            n = self.read("i"); v = list(struct.unpack_from(f">{n}q", self.d, self.p)); self.p += 8 * n; return v
        raise ValueError(f"nbt tag {t}")


def parse_nbt(data):
    r = NbtReader(data)
    t = r.read("b")
    r.string()
    return r.payload(t)


def read_region(path):
    """Yield (chunk_x, chunk_z, nbt_dict) for each chunk present in a region file."""
    path = Path(path)
    data = path.read_bytes()
    parts = path.stem.split(".")
    rx, rz = int(parts[1]), int(parts[2])
    for i in range(1024):
        loc = struct.unpack_from(">I", data, i * 4)[0]
        off, cnt = loc >> 8, loc & 0xFF
        if off == 0 or cnt == 0:
            continue
        pos = off * 4096
        length = struct.unpack_from(">I", data, pos)[0]
        comp = data[pos + 4]
        raw = data[pos + 5:pos + 4 + length]
        if comp == 2: raw = zlib.decompress(raw)
        elif comp == 1: raw = gzip.decompress(raw)
        elif comp == 3: pass
        elif comp == 4:
            try:
                import lz4.frame  # optional dependency
                raw = lz4.frame.decompress(raw)
            except ImportError:
                raw = _lz4_frame_decompress(raw)
        else: raise ValueError(f"compression {comp}")
        yield rx * 32 + (i % 32), rz * 32 + (i // 32), parse_nbt(raw)


def _lz4_block(src, out):
    i = 0
    n = len(src)
    while i < n:
        tok = src[i]
        i += 1
        lit = tok >> 4
        if lit == 15:
            while True:
                b = src[i]
                i += 1
                lit += b
                if b != 255:
                    break
        out += src[i:i + lit]
        i += lit
        if i >= n:
            break
        off = src[i] | (src[i + 1] << 8)
        i += 2
        ml = tok & 15
        if ml == 15:
            while True:
                b = src[i]
                i += 1
                ml += b
                if b != 255:
                    break
        ml += 4
        start = len(out) - off
        for k in range(ml):
            out.append(out[start + k])


def _lz4_frame_decompress(data):
    """Pure python LZ4 frame decoder (used when the optional `lz4` module is missing)."""
    if data[:8] == b"LZ4Block":        # lz4-java `LZ4BlockOutputStream` framing, which vanilla's region LZ4 uses
        out = bytearray()
        pos = 0
        while pos + 21 <= len(data):
            assert data[pos:pos + 8] == b"LZ4Block"
            token = data[pos + 8]
            clen, dlen = struct.unpack_from("<II", data, pos + 9)
            pos += 21
            if dlen == 0:
                break
            blk = data[pos:pos + clen]
            pos += clen
            if token & 0xF0 == 0x10:
                out += blk
            else:
                _lz4_block(blk, out)
        return bytes(out)
    if struct.unpack_from("<I", data, 0)[0] != 0x184D2204:
        raise ValueError("not an LZ4 frame")
    flg, bd = data[4], data[5]
    pos = 6
    if flg & 0x08:
        pos += 8
    if flg & 0x01:
        pos += 4
    pos += 1  # header checksum
    out = bytearray()
    while True:
        size = struct.unpack_from("<I", data, pos)[0]
        pos += 4
        if size == 0:
            break
        raw = size & 0x80000000
        size &= 0x7FFFFFFF
        blk = data[pos:pos + size]
        pos += size
        if flg & 0x10:
            pos += 4
        if raw:
            out += blk
        else:
            _lz4_block(blk, out)
    return bytes(out)


def read_dimension_chunks(region_dir):
    chunks = {}
    for f in sorted(Path(region_dir).glob("r.*.*.mca")):
        for cx, cz, nbt in read_region(f):
            chunks[(cx, cz)] = nbt
    return chunks


def unpack(longs, bits, count):
    """Unpack palette indices (entries do not span longs)."""
    per = 64 // bits
    mask = (1 << bits) - 1
    out = []
    for lv in longs:
        lv &= 0xFFFFFFFFFFFFFFFF
        for j in range(per):
            if len(out) == count: return out
            out.append((lv >> (j * bits)) & mask)
    return out


DEFAULTS = {}   # block id -> {prop: default}; vanilla omits default-valued properties when saving


def set_defaults(lines):
    """lines: output of oracle BlockDefaults ('<id> p=v,p=v,')."""
    for line in lines:
        name, _, rest = line.partition(" ")
        DEFAULTS[name] = dict(kv.split("=", 1) for kv in rest.split(",") if kv)


def state_str(entry):
    """Canonical 'name[prop=v,...]'. 26.x palette entries: bare string, {'': name}, {'id','properties'};
    older / Pumpkin style: {'Name','Properties'}."""
    if isinstance(entry, str):
        return entry
    name = entry.get("id") or entry.get("Name") or entry.get("")
    props = entry.get("properties") or entry.get("Properties")
    if props:
        d = DEFAULTS.get(name, {})
        items = [f"{k}={props[k]}" for k in sorted(props) if d.get(k) != str(props[k])]
        if items:
            return name + "[" + ",".join(items) + "]"
    return name


def section_blocks(sec):
    """-> list of 4096 state strings, index = y*256 + z*16 + x."""
    bs = sec.get("block_states")
    if not bs: return None
    pal = [state_str(e) for e in bs["palette"]]
    if len(pal) == 1: return pal * 4096
    bits = max(4, (len(pal) - 1).bit_length())
    idx = unpack(bs["data"], bits, 4096)
    return [pal[i] for i in idx]


def section_biomes(sec):
    """Biome of every cell of a section: 4096 block resolution entries (26.4 `biomes`) or 64 quart cells (older files and
    `noise_biomes`), in the order the file stores them."""
    bm = sec.get("biomes")
    if not bm: return None
    pal = bm["palette"]
    bits = max(1, (len(pal) - 1).bit_length())
    data = bm.get("data")
    count = 4096 if data is not None and len(data) > -(-64 // (64 // bits)) else 64
    if len(pal) == 1: return pal * count
    idx = unpack(data, bits, count)
    return [pal[i] for i in idx]


def canon(v):
    """Typed, order-independent text form of a parsed NBT value (byte 1b, short 1s, long 1L, float 1.0f, int array [I;..])."""
    if isinstance(v, Byte): return f"{int(v)}b"
    if isinstance(v, Short): return f"{int(v)}s"
    if isinstance(v, Long): return f"{int(v)}L"
    if isinstance(v, Float): return f"{float(v)!r}f"
    if isinstance(v, dict): return "{" + ",".join(f"{k}:{canon(x)}" for k, x in sorted(v.items())) + "}"
    if isinstance(v, list): return "[" + ",".join(canon(x) for x in v) + "]"
    return repr(v)


# ------------------------------------------------------------------------------------------------ region writer / patcher
def _decompress(comp, raw):
    if comp == 2:
        return zlib.decompress(raw)
    if comp == 1:
        return gzip.decompress(raw)
    if comp == 3:
        return raw
    if comp == 4:
        try:
            import lz4.frame
            return lz4.frame.decompress(raw)
        except ImportError:
            return _lz4_frame_decompress(raw)
    raise ValueError(f"compression {comp}")


def read_region_payloads(path):
    """-> {(chunk_x, chunk_z): (timestamp, uncompressed NBT bytes)} of a region file (external .mcc chunks are not supported)."""
    path = Path(path)
    data = path.read_bytes()
    parts = path.stem.split(".")
    rx, rz = int(parts[1]), int(parts[2])
    out = {}
    for i in range(1024):
        loc = struct.unpack_from(">I", data, i * 4)[0]
        off, cnt = loc >> 8, loc & 0xFF
        if off == 0 or cnt == 0:
            continue
        pos = off * 4096
        length = struct.unpack_from(">I", data, pos)[0]
        comp = data[pos + 4]
        if comp & 128:
            raise ValueError("external chunk (.mcc) not supported")
        ts = struct.unpack_from(">I", data, 4096 + i * 4)[0]
        out[(rx * 32 + (i % 32), rz * 32 + (i // 32))] = (ts, _decompress(comp, data[pos + 5:pos + 4 + length]))
    return out


def write_region(path, chunks):
    """Write {(chunk_x, chunk_z): (timestamp, NBT bytes)} as a zlib-compressed anvil region file."""
    path = Path(path)
    parts = path.stem.split(".")
    rx, rz = int(parts[1]), int(parts[2])
    header = bytearray(8192)
    body = bytearray()
    for (cx, cz), (ts, payload) in sorted(chunks.items()):
        i = (cx - rx * 32) + (cz - rz * 32) * 32
        comp = zlib.compress(payload, 6)
        rec = struct.pack(">IB", len(comp) + 1, 2) + comp
        rec += b"\0" * (-len(rec) % 4096)
        struct.pack_into(">I", header, i * 4, ((2 + len(body) // 4096) << 8) | (len(rec) // 4096))
        struct.pack_into(">I", header, 4096 + i * 4, ts)
        body += rec
    path.write_bytes(bytes(header) + bytes(body))


def patch_chunks(region_dir, edits):
    """edits: {(chunk_x, chunk_z): fn(tagged_root)} applied (nbt.py tagged values: compounds are dicts name -> (tag, value)) to every
    listed chunk found in the region files of `region_dir`; the files are rewritten (zlib). -> set of (cx, cz) patched."""
    import nbt
    done = set()
    by_region = {}
    for (cx, cz), fn in edits.items():
        by_region.setdefault((cx >> 5, cz >> 5), {})[(cx, cz)] = fn
    for (rx, rz), fns in by_region.items():
        f = Path(region_dir) / f"r.{rx}.{rz}.mca"
        if not f.exists():
            continue
        chunks = read_region_payloads(f)
        for key, fn in fns.items():
            if key in chunks:
                ts, raw = chunks[key]
                name, root = nbt.read_named(raw)
                fn(root)
                chunks[key] = (ts, nbt.write(root, name))
                done.add(key)
        write_region(f, chunks)
    return done
