"""BiomeManager fuzzy zoom (block position -> quart cell) and seed obfuscation."""
import random as pyrandom

NAME = "biome_zoom"
AREA = "pumpkin-world generation/biome.rs get_biome_blend + biome::hash_seed"
ORACLE = "BiomeZoomOracle"
PROBE = "biome_zoom"


def corpus():
    rng = pyrandom.Random(0xB10E)
    seeds = [0, 1, -1, 12345, -4172144997902289642, 987654321] + [rng.randrange(-2**63, 2**63) for _ in range(6)]
    for s in seeds:
        yield f"{s} 400 88 567"
        # dense columns (exercise the per-column cell cache in Pumpkin, top-down and bottom-up)
        for _ in range(12):
            x, z = rng.randrange(-3000, 3000), rng.randrange(-3000, 3000)
            ys = list(range(-64, 320, 3))
            if rng.random() < 0.5:
                ys.reverse()
            for y in ys:
                yield f"{s} {x} {y} {z}"
        for _ in range(1500):
            yield f"{s} {rng.randrange(-30000000, 30000000)} {rng.randrange(-80, 340)} {rng.randrange(-30000000, 30000000)}"
        for _ in range(1500):
            yield f"{s} {rng.randrange(-200, 200)} {rng.randrange(-64, 320)} {rng.randrange(-200, 200)}"
