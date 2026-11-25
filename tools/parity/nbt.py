"""Minimal NBT reader (network/nameless root) used by the data harnesses. Returns tagged values:
(tag_id, value); compounds are dicts name -> (tag, value)."""
import struct


def read(b):
    tag = b[0]
    v, pos = _payload(tag, b, 1)
    if pos != len(b):
        raise ValueError(f"trailing {len(b) - pos} bytes")
    return (tag, v)


def _str(b, p):
    n = struct.unpack_from(">H", b, p)[0]
    return b[p + 2:p + 2 + n].decode("utf-8", "surrogatepass"), p + 2 + n


def _payload(t, b, p):
    if t == 1:
        return struct.unpack_from(">b", b, p)[0], p + 1
    if t == 2:
        return struct.unpack_from(">h", b, p)[0], p + 2
    if t == 3:
        return struct.unpack_from(">i", b, p)[0], p + 4
    if t == 4:
        return struct.unpack_from(">q", b, p)[0], p + 8
    if t == 5:
        return struct.unpack_from(">I", b, p)[0], p + 4      # raw float bits (exact compare)
    if t == 6:
        return struct.unpack_from(">Q", b, p)[0], p + 8      # raw double bits
    if t == 7:
        n = struct.unpack_from(">i", b, p)[0]
        return bytes(b[p + 4:p + 4 + n]), p + 4 + n
    if t == 8:
        return _str(b, p)
    if t == 9:
        et = b[p]
        n = struct.unpack_from(">i", b, p + 1)[0]
        p += 5
        out = []
        for _ in range(n):
            v, p = _payload(et, b, p)
            out.append((et, v))
        return (et, out), p
    if t == 10:
        d = {}
        while True:
            tt = b[p]
            p += 1
            if tt == 0:
                return d, p
            name, p = _str(b, p)
            v, p = _payload(tt, b, p)
            d[name] = (tt, v)
    if t == 11:
        n = struct.unpack_from(">i", b, p)[0]
        return list(struct.unpack_from(f">{n}i", b, p + 4)), p + 4 + 4 * n
    if t == 12:
        n = struct.unpack_from(">i", b, p)[0]
        return list(struct.unpack_from(f">{n}q", b, p + 4)), p + 4 + 8 * n
    raise ValueError(f"bad tag {t}")


_NUM = (1, 2, 3, 4, 5, 6)


def _num(v, as_f32=False):
    t, x = v
    if t == 5:
        return struct.unpack(">f", struct.pack(">I", x))[0]
    if t == 6:
        d = struct.unpack(">d", struct.pack(">Q", x))[0]
        if as_f32:
            try:
                d = struct.unpack(">f", struct.pack(">f", d))[0]
            except OverflowError:
                pass
        return d
    return x


def diff(a, b, path="", numeric=True):
    """First differences between two tagged values (list of strings)."""
    out = []
    if a[0] != b[0]:
        if numeric and a[0] in _NUM and b[0] in _NUM and _num(a) == _num(b, as_f32=a[0] == 5):
            return []
        return [f"{path}: tag {a[0]} vs {b[0]} ({_show(a)} vs {_show(b)})"]
    t = a[0]
    if t == 10:
        for k in sorted(set(a[1]) | set(b[1])):
            if k not in a[1]:
                out.append(f"{path}/{k}: missing in vanilla (pumpkin has {_show(b[1][k])})")
            elif k not in b[1]:
                out.append(f"{path}/{k}: missing in pumpkin (vanilla has {_show(a[1][k])})")
            else:
                out += diff(a[1][k], b[1][k], f"{path}/{k}", numeric)
    elif t == 9:
        (ea, la), (eb, lb) = a[1], b[1]
        if len(la) != len(lb):
            out.append(f"{path}: list len {len(la)} vs {len(lb)}")
        elif la and ea != eb and not (numeric and ea in _NUM and eb in _NUM):
            out.append(f"{path}: list elem tag {ea} vs {eb}")
        else:
            for i, (x, y) in enumerate(zip(la, lb)):
                out += diff((ea, x[1]) if False else x, y, f"{path}[{i}]", numeric)
    elif t in _NUM:
        if _num(a) != _num(b):
            out.append(f"{path}: {_show(a)} vs {_show(b)}")
    elif a[1] != b[1]:
        out.append(f"{path}: {_show(a)} vs {_show(b)}")
    return out


def _show(v):
    t, x = v
    if t == 5:
        return f"f32({struct.unpack('>f', struct.pack('>I', x))[0]})"
    if t == 6:
        return f"f64({struct.unpack('>d', struct.pack('>Q', x))[0]})"
    s = repr(x)
    return f"t{t}:{s[:60]}"


# ------------------------------------------------------------------------------------------------ writer / file helpers
def read_named(b):
    """Named-root NBT (level.dat / chunk payload): -> (root name, tagged value)."""
    tag = b[0]
    name, p = _str(b, 1)
    v, pos = _payload(tag, b, p)
    if pos != len(b):
        raise ValueError(f"trailing {len(b) - pos} bytes")
    return name, (tag, v)


def _wstr(s):
    e = s.encode("utf-8", "surrogatepass")
    return struct.pack(">H", len(e)) + e


def _wpayload(t, v, out):
    if t == 1:
        out += struct.pack(">b", v)
    elif t == 2:
        out += struct.pack(">h", v)
    elif t == 3:
        out += struct.pack(">i", v)
    elif t == 4:
        out += struct.pack(">q", v)
    elif t == 5:
        out += struct.pack(">I", v)          # raw float bits (see _payload)
    elif t == 6:
        out += struct.pack(">Q", v)
    elif t == 7:
        out += struct.pack(">i", len(v)) + bytes(v)
    elif t == 8:
        out += _wstr(v)
    elif t == 9:
        et, items = v
        out += struct.pack(">bi", et, len(items))
        for _, x in items:
            _wpayload(et, x, out)
    elif t == 10:
        for k, (tt, x) in v.items():
            out += struct.pack(">b", tt) + _wstr(k)
            _wpayload(tt, x, out)
        out += b"\x00"
    elif t == 11:
        out += struct.pack(">i", len(v)) + struct.pack(f">{len(v)}i", *v)
    elif t == 12:
        out += struct.pack(f">i{len(v)}q", len(v), *v)
    else:
        raise ValueError(f"bad tag {t}")


def write(tagged, name=None):
    """Inverse of `read` (name=None, nameless network root) / `read_named` (name given, file root): bytes."""
    out = bytearray(struct.pack(">b", tagged[0]))
    if name is not None:
        out += _wstr(name)
    _wpayload(tagged[0], tagged[1], out)
    return bytes(out)


def read_gzip(path):
    """gzip NBT file (level.dat, playerdata) -> (root name, tagged value)."""
    import gzip
    return read_named(gzip.decompress(open(path, "rb").read()))


def write_gzip(path, tagged, name=""):
    import gzip
    with open(path, "wb") as f:
        f.write(gzip.compress(write(tagged, name), 6))


def find(tagged, *path):
    """Walk compounds by key: -> the tagged value at `path` (KeyError when missing)."""
    for k in path:
        tagged = tagged[1][k]
    return tagged


def put_long(compound, key, value):
    """Set `key` of a tagged compound to a long."""
    compound[1][key] = (4, int(value))


# ------------------------------------------------------------------------------------------------ SNBT (for authoring fixtures)
def parse_snbt(text):
    """SNBT -> tagged value (see `read`). Numbers: `1b` `1s` `1` `1L` `1.0f` `1.0d` / `1.0`; `true` / `false` are bytes; `[I; ..]` `[B; ..]` `[L; ..]` arrays; strings in '' or "" (backslash
    escapes) or unquoted. A list takes the tag of its first element (all elements must agree)."""
    p = [0]
    s = text

    def ws():
        while p[0] < len(s) and s[p[0]] in " \t\r\n":
            p[0] += 1

    def peek():
        ws()
        return s[p[0]] if p[0] < len(s) else ""

    def expect(c):
        ws()
        if s[p[0]] != c:
            raise ValueError(f"snbt: expected {c!r} at {p[0]}: {s[p[0]:p[0] + 20]!r}")
        p[0] += 1

    def string():
        q = s[p[0]]
        p[0] += 1
        out = []
        while s[p[0]] != q:
            if s[p[0]] == "\\":
                p[0] += 1
            out.append(s[p[0]])
            p[0] += 1
        p[0] += 1
        return "".join(out)

    def bare(colon=True):
        i = p[0]
        while p[0] < len(s) and (s[p[0]].isalnum() or s[p[0]] in "_-.+/" or (colon and s[p[0]] == ":")):
            p[0] += 1
        return s[i:p[0]]

    def value():
        c = peek()
        if c == "{":
            p[0] += 1
            d = {}
            while peek() != "}":
                k = string() if peek() in "'\"" else bare(False)
                expect(":")
                d[k] = value()
                if peek() == ",":
                    p[0] += 1
            p[0] += 1
            return (10, d)
        if c == "[":
            p[0] += 1
            ws()
            if s[p[0]] in "BIL" and s[p[0] + 1:p[0] + 2] == ";":
                kind = s[p[0]]
                p[0] += 2
                vals = []
                while peek() != "]":
                    v = bare()
                    vals.append(int(v.rstrip("bBlL")))
                    if peek() == ",":
                        p[0] += 1
                p[0] += 1
                return ({"B": 7, "I": 11, "L": 12}[kind], bytes(x & 255 for x in vals) if kind == "B" else vals)
            items = []
            while peek() != "]":
                items.append(value())
                if peek() == ",":
                    p[0] += 1
            p[0] += 1
            et = items[0][0] if items else 0
            if any(i[0] != et for i in items):
                raise ValueError("snbt: mixed list")
            return (9, (et, items))
        if c in "'\"":
            return (8, string())
        t = bare()
        low = t.lower()
        if low == "true":
            return (1, 1)
        if low == "false":
            return (1, 0)
        try:
            if low.endswith("b"):
                return (1, int(t[:-1]))
            if low.endswith("s"):
                return (2, int(t[:-1]))
            if low.endswith("l"):
                return (4, int(t[:-1]))
            if low.endswith("f"):
                return (5, struct.unpack(">I", struct.pack(">f", float(t[:-1])))[0])
            if low.endswith("d"):
                return (6, struct.unpack(">Q", struct.pack(">d", float(t[:-1])))[0])
            if "." in t or "e" in low:
                return (6, struct.unpack(">Q", struct.pack(">d", float(t)))[0])
            return (3, int(t))
        except ValueError:
            return (8, t)

    v = value()
    ws()
    if p[0] != len(s):
        raise ValueError(f"snbt: trailing text at {p[0]}")
    return v
