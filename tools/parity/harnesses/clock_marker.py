"""ClockTimeMarker arithmetic behind /time set <timemarker> and /time query <timeline> (repetition)."""
import random as pyrandom

NAME = "clock_marker"
AREA = "pumpkin-util math/clock_marker.rs"
ORACLE = "ClockMarkerOracle"
PROBE = "clock_marker"


def corpus():
    rng = pyrandom.Random(0xC10C)
    for _ in range(4000):
        ticks = rng.choice([0, 1000, 6000, 13000, 18000, 24000, rng.randrange(0, 30000)])
        period = rng.choice(["-", "24000", "24000", "168000", "8000", str(rng.randrange(1, 50000))])
        total = rng.choice([0, 1, 999, 1000, 1001, 23999, 24000, 24001, rng.randrange(0, 10**7), -rng.randrange(1, 10**6), 2**40])
        for op in ("repetitions", "resolve", "occurs"):
            yield f"{op} {ticks} {period} {total}"
