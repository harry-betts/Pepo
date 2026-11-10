"""Player experience: progress/level/total accumulation (float), /xp set, enchant level payment."""
import random as pyrandom

NAME = "xp"
AREA = "pumpkin-util math/experience.rs ExperienceState + Player xp methods"
ORACLE = "XpOracle"
PROBE = "xp"


def corpus():
    rng = pyrandom.Random(0x7A9)
    for _ in range(5000):
        ops = []
        for _ in range(rng.randrange(1, 14)):
            r = rng.random()
            if r < 0.55:
                ops.append("pts %d" % rng.choice([0, 1, 2, 3, 5, 7, 9, 11, 17, 37, 100, 500, 1395, rng.randrange(0, 2000), rng.randrange(-60, 10), 20000, 2**31 - 1]))
            elif r < 0.7:
                ops.append("lvl %d" % rng.choice([1, 2, 5, -1, -3, 10, 30, rng.randrange(-40, 60), 2**31 - 1]))
            elif r < 0.8:
                ops.append("setpts %d" % rng.choice([0, 1, 5, 6, 7, 17, 100, rng.randrange(0, 300)]))
            elif r < 0.9:
                ops.append("setlvl %d" % rng.choice([0, 1, 14, 15, 16, 29, 30, 31, 50, rng.randrange(0, 100)]))
            else:
                ops.append("ench %d" % rng.choice([1, 2, 3, 30, rng.randrange(0, 40)]))
        yield ";".join(ops)
