"""Router fields sampled individually: raw temperature/humidity/continents/erosion/depth/ridges (f32) and aquifer surface estimate."""
import random as pyrandom

NAME = "router_fields"
AREA = "pumpkin-world noise router (multi-noise stack, surface estimator)"
ORACLE = "RouterOracle"
PROBE = "router"


def corpus():
    rng = pyrandom.Random(0x464c)
    for s in ("overworld", "amplified", "large_biomes", "nether", "end"):
        for seed in (0, 12345, -4172144997902289642, 987654321):
            for _ in range(80):
                r = rng.choice([100, 5000, 300000])
                x, z = rng.randint(-r, r), rng.randint(-r, r)
                y = rng.randint(-64, 320) if s in ("overworld", "amplified", "large_biomes") else rng.randint(0, 128)
                yield f"floats {s} {seed} {x} {y} {z}"
    for s in ("overworld", "amplified", "large_biomes"):
        for seed in (0, 12345, -4172144997902289642, 987654321):
            for _ in range(150):
                r = rng.choice([100, 5000, 300000])
                yield f"surf {s} {seed} {rng.randint(-r, r)} {rng.randint(-r, r)}"
