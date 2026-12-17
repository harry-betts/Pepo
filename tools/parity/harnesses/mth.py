"""Mth / math helpers: trig tables, atan2, angle wrapping, lerp family, integer helpers, hashes."""
import random as pyrandom
import struct

NAME = "mth"
AREA = "pumpkin-util/src/math/mod.rs (Mth)"
ORACLE = "MthOracle"
PROBE = "mth"


def f32h(x):
    return "0x%08x" % struct.unpack(">I", struct.pack(">f", x))[0]


def f64h(x):
    return "0x%016x" % struct.unpack(">Q", struct.pack(">d", x))[0]


# op -> signature string: f = f32, d = f64, i = i32
SIGS = {
    "sin": "f", "cos": "f", "atan2": "dd",
    "wrapDegF": "f", "wrapDegD": "d", "wrapDegI": "i", "packDegrees": "f", "wrapDeg90": "f",
    "degDiff": "ff", "degDiffAbs": "ff", "rotateIfNecessary": "fff", "approach": "fff", "approachDegrees": "fff",
    "fastInvSqrt": "d", "fastInvCubeRoot": "f",
    "ceillog2": "i", "log2": "i", "smallestPow2": "i", "floorDiv": "ii", "positiveModulo": "ii",
    "lerpD": "ddd", "lerpF": "fff", "inverseLerpD": "ddd", "inverseLerpF": "fff", "clampedLerpD": "ddd", "clampedLerpF": "fff",
    "mapD": "ddddd", "mapF": "fffff", "clampedMapD": "ddddd", "clampedMapF": "fffff",
    "lerp2D": "dddddd", "lerp3D": "ddddddddddd", "catmullrom": "fffff", "smoothstep": "f", "smoothstepDeriv": "f",
    "rotLerpF": "fff", "rotLerpD": "ddd", "rotLerpRad": "fff", "triangleWave": "ff",
    "positiveCeilDiv": "ii", "roundToward": "ii", "quantize": "di", "getSeed": "iii",
    "lengthSqD": "dd", "lengthD": "dd", "lengthSq3D": "ddd", "length3D": "ddd",
    "lengthSqF": "ff", "lengthF": "ff", "lengthSq3F": "fff", "length3F": "fff",
}

SPECIAL_F = [0.0, -0.0, 1.0, -1.0, 0.5, -0.5, 90.0, -90.0, 179.99, 180.0, -180.0, 181.0, 359.99, 360.0, 361.0, -361.0,
             720.5, 1e5, -1e5, 1e-7, 3.1415927, 6.2831855, 0.1, 0.9999999, 45.0, 44.999996, 89.99, 1e10, -1e10]


def corpus():
    rng = pyrandom.Random(0x4D7468)

    def rf(op, i):
        if i < len(SPECIAL_F) and rng.random() < 0.15:
            return rng.choice(SPECIAL_F)
        k = rng.random()
        if k < 0.4:
            return rng.uniform(-400, 400)
        if k < 0.7:
            return rng.uniform(-2, 2)
        if k < 0.85:
            return rng.uniform(-1e6, 1e6)
        return rng.choice(SPECIAL_F)

    def ri(op):
        k = rng.random()
        if k < 0.5:
            return rng.randint(0, 1000)
        if k < 0.8:
            return rng.randint(-100000, 100000)
        return rng.choice([0, 1, -1, 2**31 - 1, -2**31, 65535, 65536, 1 << 30, (1 << 30) + 1])

    for op, sig in SIGS.items():
        n = 60 if len(sig) <= 3 else 40
        for _ in range(n):
            args = []
            for j, t in enumerate(sig):
                if t == "f":
                    v = rf(op, j)
                    if op == "rotLerpRad":   # vanilla loops by 2pi: keep inputs small
                        v = max(-50.0, min(50.0, v))
                    if op == "rotateIfNecessary" and j == 2:   # 26.4 vanilla throws on a negative max angle (Math.clamp)
                        v = abs(v)
                    args.append(f32h(v))
                elif t == "d":
                    args.append(f64h(rf(op, j)))
                else:
                    v = ri(op)
                    if op in ("floorDiv", "positiveModulo", "positiveCeilDiv", "roundToward") and j == 1:
                        v = rng.choice([1, 2, 3, 5, 7, 16, 100, -3, -16, 4096])
                    if op in ("ceillog2", "log2", "smallestPow2"):
                        v = abs(v) % 100000 + (1 if op != "log2" else 1)
                    if op == "quantize":
                        v = rng.choice([1, 2, 4, 16, 3, 100])
                    args.append(str(v))
            yield op + " " + " ".join(args)
