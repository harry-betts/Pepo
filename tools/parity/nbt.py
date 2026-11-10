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
