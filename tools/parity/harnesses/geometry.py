"""BlockBox (vanilla BoundingBox) and BoundingBox (vanilla AABB)."""
import random as pyrandom
import struct

NAME = "geometry"
AREA = "pumpkin-util math/block_box.rs, math/boundingbox.rs"
ORACLE = "GeometryOracle"
PROBE = "geometry"


def h(x):
    return "0x%016x" % struct.unpack(">Q", struct.pack(">d", x))[0]


def corpus():
    rng = pyrandom.Random(0x47454f)

    def box():
        x, y, z = (rng.randint(-300, 300) for _ in range(3))
        return [x, y, z, x + rng.randint(0, 40), y + rng.randint(0, 40), z + rng.randint(0, 40)]

    def S(v):
        return " ".join(map(str, v))

    for _ in range(300):
        yield "bb_new " + S(box())
    for _ in range(200):
        yield "bb_new " + S([rng.randint(-50, 50) for _ in range(6)])
    for _ in range(400):
        yield "bb_orient " + S([rng.randint(-100, 100) for _ in range(3)] + [rng.randint(-8, 8) for _ in range(3)]
                                + [rng.randint(1, 20) for _ in range(3)]) + " " + rng.choice("nsewud")
    for _ in range(150):
        b = box()
        yield f"bb {S(b)} center"
        yield f"bb {S(b)} spans"
        yield f"bb {S(b)} inside {S([rng.randint(-310, 350) for _ in range(3)])}"
        yield f"bb {S(b)} intersects {S(box())}"
        o = box()
        yield f"bb {S(b)} intersects {S([b[0] + rng.randint(-30, 30), b[1] + rng.randint(-30, 30), b[2] + rng.randint(-30, 30)] + [b[3] + rng.randint(-30, 30), b[4] + rng.randint(-30, 30), b[5] + rng.randint(-30, 30)])}"
        yield f"bb {S(b)} intersects_xz {o[0]} {o[2]} {o[3]} {o[5]}"
        yield f"bb {S(b)} encaps {S(o)}"
        yield f"bb {S(b)} encaps_pos {S([rng.randint(-300, 300) for _ in range(3)])}"
        yield f"bb {S(b)} move {S([rng.randint(-50, 50) for _ in range(3)])}"
        yield f"bb {S(b)} inflate {rng.randint(-3, 12)}"
        yield f"bb {S(b)} inflate3 {S([rng.randint(-3, 12) for _ in range(3)])}"

    def f():
        k = rng.random()
        return rng.choice([0.0, 1.0, -1.0, 0.5, 0.3]) if k < 0.2 else rng.uniform(-50, 50)

    def abx():
        x, y, z = (f() for _ in range(3))
        return [x, y, z, x + abs(f()), y + abs(f()), z + abs(f())]

    def H(v):
        return " ".join(h(x) for x in v)

    unit_box = [-1.0, -1.0, -1.0, 1.0, 1.0, 1.0]
    clip_cases = [
        ([0.0, 0.0, 0.0], [0.0, 0.0, 0.0]),       # degenerate inside
        ([2.0, 0.0, 0.0], [2.0, 0.0, 0.0]),       # degenerate outside
        ([-1.0, 0.0, 0.0], [-1.0, 0.0, 0.0]),     # degenerate on boundary
        ([0.0, 0.0, 0.0], [2.0, 0.0, 0.0]),       # starts inside, heads out
        ([0.0, 0.0, 0.0], [-2.0, 0.0, 0.0]),      # starts inside, heads out
        ([-2.0, 0.0, 0.0], [2.0, 0.0, 0.0]),      # crosses positive
        ([2.0, 0.0, 0.0], [-2.0, 0.0, 0.0]),      # crosses negative
        ([-1.0, 0.0, 0.0], [0.0, 0.0, 0.0]),      # starts on selected face
        ([1.0, 0.0, 0.0], [0.0, 0.0, 0.0]),       # starts on selected face inward
        ([1.0, 0.0, 0.0], [2.0, 0.0, 0.0]),       # starts on opposite face
        ([-2.0, 0.0, 0.0], [-1.0, 0.0, 0.0]),    # ends on selected face
        ([2.0, 0.0, 0.0], [1.0, 0.0, 0.0]),       # ends on selected face
        ([-2.0, 1.0, 0.0], [2.0, 1.0, 0.0]),      # runs along a box edge plane
    ]
    for start, end in clip_cases:
        yield f"ab {H(unit_box)} clip {H(start)} {H(end)}"

    for _ in range(300):
        b = abx()
        yield f"ab {H(b)} inflate3 {H([f(), f(), f()])}"
        yield f"ab {H(b)} inflate {H([f()])}"
        yield f"ab {H(b)} deflate {H([abs(f())])}"
        yield f"ab {H(b)} towards {H([f(), f(), f()])}"
        yield f"ab {H(b)} move {H([f(), f(), f()])}"
        yield f"ab {H(b)} minmax {H(abx())}"
        yield f"ab {H(b)} intersects {H(abx())}"
        yield f"ab {H(b)} dist {H([f(), f(), f()])}"
        yield f"ab {H(b)} clip {H([f(), f(), f()])} {H([f(), f(), f()])}"
