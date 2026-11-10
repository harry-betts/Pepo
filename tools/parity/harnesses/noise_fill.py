"""Noise fill stage in isolation: interpolated final_density + aquifer/ore-vein substance for one chunk (no structures/surface/carvers)."""
import random as pyrandom

NAME = "noise_fill"
AREA = "pumpkin-world ProtoChunk::step_to_noise (chunk noise router, interpolation, aquifer, ore veins)"
ORACLE = "NoiseFillOracle"
PROBE = "noise_fill"

SEEDS = [12345, -4172144997902289642, 0, 1779920288596261407, -1, 987654321]
SETTINGS = {"overworld": 20, "amplified": 5, "large_biomes": 5, "nether": 10, "end": 8}


def corpus():
    rng = pyrandom.Random(0x4e46)
    for s, nchunks in SETTINGS.items():
        for seed in SEEDS:
            chunks = [(rng.randint(-40, 40), rng.randint(-40, 40)) for _ in range(nchunks)]
            if seed == SEEDS[0] and s == "overworld":
                chunks += [(0, 0), (-1, -1), (50000, -50000)]
            for cx, cz in chunks:
                for lz in range(16):
                    for lx in range(16):
                        yield f"{s} {seed} {cx} {cz} {lx} {lz}"
