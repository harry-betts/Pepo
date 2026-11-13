"""Biome.getHeightAdjustedTemperature (temperature noise, frozen modifier, height falloff): snow/ice/rain decisions."""
import random as pyrandom

NAME = "biome_temperature"
AREA = "pumpkin-util biome.rs Weather::compute_temperature"
ORACLE = "BiomeTemperatureOracle"
PROBE = "biome_temperature"

BIOMES = ["plains", "snowy_slopes", "grove", "frozen_peaks", "jagged_peaks", "meadow", "windswept_hills", "taiga",
          "snowy_taiga", "frozen_ocean", "deep_frozen_ocean", "stony_shore", "desert", "old_growth_pine_taiga",
          "windswept_gravelly_hills", "cherry_grove", "frozen_river", "snowy_plains", "ice_spikes", "stony_peaks"]


def corpus():
    rng = pyrandom.Random(0x7E39)
    yield "meadow 400 88 567 63"
    yield "grove 400 88 567 63"
    yield "snowy_slopes 400 88 567 63"
    for b in BIOMES:
        for _ in range(400):
            yield f"{b} {rng.randrange(-4000, 4000)} {rng.randrange(-64, 320)} {rng.randrange(-4000, 4000)} 63"
        for _ in range(60):
            yield f"{b} {rng.randrange(-30000000, 30000000)} {rng.randrange(60, 320)} {rng.randrange(-30000000, 30000000)} {rng.choice([63, 32, 0])}"
