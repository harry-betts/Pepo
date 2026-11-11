"""Structure-placement height sampler: vanilla NoiseBasedChunkGenerator.getBaseHeight/getBaseColumn vs NoiseHeightSampler."""
import random as pyrandom

NAME = "columns"
AREA = "pumpkin-world generation/structure/height_sampler.rs"
ORACLE = "ColumnOracle"
PROBE = "columns"


def corpus():
    rng = pyrandom.Random(0xC01)
    for s, n in (("overworld", 400), ("nether", 300), ("end", 150), ("amplified", 60)):
        for seed in (12345, -4172144997902289642, 987654321):
            for _ in range(n // 3):
                r = rng.choice([200, 3000, 30000])
                yield f"{s} {seed} {rng.randint(-r, r)} {rng.randint(-r, r)}"
