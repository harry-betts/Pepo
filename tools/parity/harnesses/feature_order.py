"""Per-step placed-feature order (FeatureSorter) and biome order, which seed every feature's RNG."""
NAME = "feature_order"
AREA = "pumpkin-world generation/feature_order.rs"
ORACLE = "FeatureOrderOracle"
PROBE = "feature_order"


def corpus():
    yield from ["overworld", "the_nether", "the_end"]
