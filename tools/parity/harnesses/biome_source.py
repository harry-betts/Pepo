"""Biome sources: Climate.ParameterList lookup (RTree), MultiNoiseBiomeSource and TheEndBiomeSource at quart positions."""
import random as pyrandom

NAME = "biome_source"
AREA = "pumpkin-world/src/biome (flat biome tree, multi-noise + end suppliers)"
ORACLE = "RouterOracle"
PROBE = "router"

SEEDS = [0, 1, 12345, -4172144997902289642, 9223372036854775807, 7777777]


def corpus():
    rng = pyrandom.Random(0xB10)
    # raw climate-point lookups (stateful lastResult cache: keep each preset contiguous and ordered)
    for preset in ("overworld", "nether"):
        for i in range(6000):
            k = rng.random()
            if k < 0.7:
                v = [rng.randint(-12000, 12000) for _ in range(6)]
            elif k < 0.9:
                v = [rng.randint(-1000, 1000) for _ in range(6)]
            else:  # clustered walk near the previous point (exercises the cached-leaf shortcut)
                base = [rng.randint(-8000, 8000) for _ in range(6)]
                v = [b + rng.randint(-50, 50) for b in base]
            yield f"lookup {preset} " + " ".join(map(str, v))
    for s in ("overworld", "amplified", "large_biomes", "nether", "end"):
        for seed in SEEDS:
            yb = (-16, 80) if s in ("overworld", "amplified", "large_biomes") else (0, 32)
            for i in range(250):
                k = rng.random()
                r = 50 if k < 0.4 else (2000 if k < 0.8 else 700000)
                x, z = rng.randint(-r, r), rng.randint(-r, r)
                if s == "end" and k < 0.4:
                    r = 800
                    x, z = rng.randint(-r, r), rng.randint(-r, r)
                yield f"biome {s} {seed} {x} {rng.randint(*yb)} {z}"
    # BiomeManager zoom (block coordinates)
    for s in ("overworld", "nether", "end"):
        for seed in SEEDS:
            for i in range(300):
                r = 40 if i < 100 else 4000
                yield f"zbiome {s} {seed} {rng.randint(-r, r)} {rng.randint(-60, 120) if s == 'overworld' else rng.randint(0, 120)} {rng.randint(-r, r)}"
