"""Villager trade state: restock timing (Villager.shouldRestock / allowedToRestock / needsToRestock / restock / catchUpDemand /
updateDemand), MerchantOffer demand + price arithmetic (getCostA with demand, special price, price multiplier), the special price
update from gossip reputation and Hero of the Village (updateSpecialPrices), GossipContainer add / remove / decay /
getReputation (clamp at the type max, discard threshold, weights) and VillagerData xp thresholds / canLevelUp.
Vanilla runs on a Villager allocated without a constructor; Pumpkin on the pure RestockState / special_price_diff /
GossipContainer functions the Villager entity uses. Not covered here (separate rows): the random parts of Villager.gossip
transfers, trade generation, brain scheduling."""
import json
import random
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
sys.path.insert(0, str(Path(__file__).resolve().parent))
import lab  # noqa: E402
import merchant_menu as mm  # noqa: E402

NAME = "villager_trade"
AREA = "pumpkin-core villager restock / demand / special price / gossip / xp thresholds"
ORACLE = "VillagerTradeOracle"
PROBE = "villager"


def case(offers, restock, ops):
    return json.dumps({"offers": offers, "restock": restock, "ops": ops}, separators=(",", ":"), sort_keys=True)


def corpus():
    rng = random.Random(0xB111)
    out = []
    for lvl in range(-2, 9):
        out.append(case([], {"last": 0, "day": 0, "n": 0}, [["xp", lvl]]))
    pool = []
    for o in mm.OFFERS:
        for uses in (0, 1, 3, 7):
            for dem in (-9, 0, 4, 30):
                for sp in (0, -4, 6, -80):
                    pool.append(dict(o, uses=uses, dem=dem, sp=sp))
    for _ in range(30000):
        offers = [rng.choice(pool) for _ in range(rng.randint(0, 4))]
        rs = {"last": rng.choice([0, 100, 5000, 12000, 20000]), "day": rng.choice([0, 0, 1, 2, 5]), "n": rng.choice([0, 1, 2, 3])}
        ops = []
        t = rng.choice([0, 1000, 12001, 20000, 30000])
        for _ in range(rng.randint(1, 8)):
            r = rng.random()
            t += rng.choice([0, 1, 2400, 2401, 12000, 12001, 24000, 50000])
            if r < .3:
                ops.append(["should", t, t + rng.choice([0, 5000])])
            elif r < .45:
                ops.append(["restock", t])
            elif r < .55:
                ops.append(["demand"])
            elif r < .75:
                ops.append(["gadd", rng.randrange(2), rng.randrange(5), rng.choice([-5, 1, 2, 5, 20, 26, 50, 120, 250])])
            elif r < .8:
                ops.append(["grem", rng.randrange(2), rng.randrange(5), rng.choice([1, 2, 5, 30])])
            elif r < .85:
                ops.append(["gdecay"])
            else:
                ops.append(["prices", rng.choice([-1, -1, 0, 1, 2, 4])])
        ops.append(["prices", rng.choice([-1, 0, 1, 4])])
        out.append(case(offers, rs, ops))
    return out
