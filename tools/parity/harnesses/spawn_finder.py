"""World spawn search (NoiseSpawnFinder radial search over climate targets)."""
import random as pyrandom

NAME = "spawn_finder"
AREA = "pumpkin-world biome/position_finder.rs (SpawnFinder), VanillaGenerator::find_spawn_position"
ORACLE = "RouterOracle"
PROBE = "router"


def corpus():
    rng = pyrandom.Random(0x5350)
    seeds = [0, 1, 12345, -4172144997902289642, 987654321, 9223372036854775807, -1] + [rng.randint(-2**63, 2**63 - 1) for _ in range(25)]
    for s in ("overworld", "amplified", "large_biomes"):
        for seed in seeds:
            yield f"spawn {s} {seed}"
