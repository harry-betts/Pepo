"""Noise router / density functions: vanilla RandomState (uncached sampling) vs Pumpkin ProtoNoiseRouters."""
import random as pyrandom

NAME = "router"
AREA = "pumpkin-world/src/generation/noise/router (proto router, chunk router, multi-noise sampler)"
ORACLE = "RouterOracle"
PROBE = "router"

SETTINGS = ["overworld", "amplified", "large_biomes", "nether", "end"]
SEEDS = [0, 1, 12345, -4172144997902289642, 9223372036854775807, -1779920288596261407]
FIELDS = ["final_density", "erosion", "depth", "barrier", "floodedness", "spread", "lava"]


def corpus():
    rng = pyrandom.Random(0x524f55)
    for s in SETTINGS:
        for seed in SEEDS:
            ymin, ymax = (-64, 320) if s != "nether" and s != "end" else (0, 128)
            if s == "end":
                ymin, ymax = 0, 128
            for f in FIELDS + ["climate"]:
                n = 80
                for i in range(n):
                    k = rng.random()
                    if k < 0.5:
                        x, z = rng.randint(-200, 200), rng.randint(-200, 200)
                    elif k < 0.8:
                        x, z = rng.randint(-30000, 30000), rng.randint(-30000, 30000)
                    else:
                        x, z = rng.randint(-3000000, 3000000), rng.randint(-3000000, 3000000)
                    y = rng.randint(ymin, ymax)
                    if f == "climate":
                        x, y, z = x // 4, y // 4, z // 4
                    yield f"{s} {seed} {f} {x} {y} {z}"
