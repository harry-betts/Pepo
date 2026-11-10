"""WorldgenRandom seed helpers: decoration/population, feature, large-feature(+salt), slime chunk."""
import random as pyrandom

NAME = "seeds"
AREA = "pumpkin-util/src/random (population/decorator/large-feature/slime seeds)"
ORACLE = "SeedsOracle"
PROBE = "seeds"


def corpus():
    rng = pyrandom.Random(0x5EED5)
    seeds = [0, 1, -1, 12345, 2**63 - 1, -2**63, 1786192857164469025] + [rng.randrange(-2**63, 2**63) for _ in range(40)]
    coords = [0, 1, -1, 16, -16, 1000, -1000, 1875000, -1875000, 2**31 - 1, -2**31] + [rng.randrange(-1875000, 1875000) for _ in range(12)]
    for kind in ["legacy", "xoro"]:
        for s in seeds:
            for _ in range(8):
                x, z = rng.choice(coords), rng.choice(coords)
                yield f"pop {kind} {s} {x} {z}"
                if kind == "legacy":   # vanilla only uses the legacy source for large-feature / structure seeds
                    yield f"lf {kind} {s} {x} {z}"
                    yield f"lfs {kind} {s} {x} {z} {rng.choice([0, 1, 10387312, 14357620, 14357617, 2**31 - 1, -2**31])}"
                yield f"feat {kind} {s} {rng.randrange(0, 200)} {rng.randrange(0, 11)}"
    for s in seeds:
        for _ in range(10):
            yield f"slime legacy {rng.choice(coords)} {rng.choice(coords)} {s} {rng.choice([987234911, 0, 1])}"
