"""Perlin / smeared Perlin / Simplex / NormalNoise (incl. legacy nether) sampling, bit-exact."""
import random as pyrandom
import struct

NAME = "noise_basic"
AREA = "pumpkin-util/src/noise"
ORACLE = "NoiseOracle"
PROBE = "noise"


def h(x):
    return format(struct.unpack(">Q", struct.pack(">d", x))[0], "x")


def points(rng, n, three=True):
    pts = []
    special = [0.0, -0.0, 1.0, -1.0, 0.5, 1e-9, 33554432.0, -33554432.0, 33554431.999, 1e7, -1e7, 3e7, 255.5, 256.0, 16.0, -16.0]
    for i in range(n):
        if i < len(special):
            x = special[i]; y = special[(i * 7 + 3) % len(special)]; z = special[(i * 5 + 1) % len(special)]
        else:
            scale = rng.choice([0.01, 0.1, 1.0, 10.0, 100.0, 1000.0, 1e5, 3e7])
            x, y, z = (rng.uniform(-1, 1) * scale for _ in range(3))
            if rng.random() < 0.15:
                x, y, z = float(int(x)), float(int(y)), float(int(z))
        pts.append(f"{h(x)}:{h(y)}:{h(z)}" if three else f"{h(x)}:{h(y)}")
    return pts


AMPS = [[1.0], [1.0, 1.0], [1.0, 0.5, 0.25], [0.0, 1.0], [1.0, 0.0, 1.0], [2.0, -1.0, 0.5, 0.25], [1.0] * 8, [1.0, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]]
OCTAVES = [0, -1, -3, -7, -10, -3, -8, -9]
SEEDS = [0, 1, -1, 42, 12345, 2**63 - 1, -2**63, 987654321987654321]


def corpus():
    rng = pyrandom.Random(0x4E4F495345)
    for seed in SEEDS:
        for r in ["xoro", "legacy"]:
            yield f"perlin {r} {seed} " + " ".join(points(rng, 80))
            for fudge in [0.5, 1.0, 8.0]:
                yield f"smeared:{h(fudge)} {r} {seed} " + " ".join(points(rng, 60))
            yield f"simplex {r} {seed} " + " ".join(points(rng, 60))
            yield f"simplex {r} {seed} " + " ".join(points(rng, 60, three=False))
            for amps, oct_ in zip(AMPS, OCTAVES):
                a = ",".join(h(x) for x in amps)
                for kind in ["normal", "normal_legacy"]:
                    yield f"{kind}:{oct_}:{a} {r} {seed} " + " ".join(points(rng, 40))
