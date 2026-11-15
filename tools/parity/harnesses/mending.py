"""Mending xp repair (ITMS-11 / ITEM-04): ExperienceOrb.repairPlayerItems over the six equipment slots: candidate selection
(damaged + repair_with_xp enchantment, unbreakable excluded), the random pick (player random: both sides LegacyRandomSource(seed),
one nextInt(candidates) per pass), repair = min(2*amount, damage), remaining xp = amount - repair*amount/modified (integer math),
the recursion into further items, and the xp left over. The orb entity (merge/count/pickup delay) is another row."""
import json
import random
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

NAME = "mending"
AREA = "pumpkin-core EnchantmentHelper::repair_player_items (Mending xp repair)"
ORACLE = "MendingOracle"
PROBE = "mending"

ITEMS = [("iron_sword", 250), ("diamond_pickaxe", 1561), ("netherite_chestplate", 592), ("iron_helmet", 165), ("leather_boots", 65),
         ("shield", 336), ("elytra", 432), ("bow", 384), ("diamond_leggings", 495), ("trident", 250), ("fishing_rod", 64), ("turtle_helmet", 275)]
AMOUNTS = [0, 1, 2, 3, 4, 5, 7, 9, 11, 17, 37, 73, 149, 307, 1000, 2477, 100000, 2**30, 2**31 - 1, -1]


def stk(item, damage=None, **comps):
    c = {"minecraft:" + k: v for k, v in comps.items() if v is not None}
    if damage:
        c["minecraft:damage"] = damage
    o = {"id": "minecraft:" + item, "count": 1}
    if c:
        o["components"] = c
    return o


def corpus():
    rng = random.Random(0x3E4D)
    out = []

    def slot():
        if rng.random() < .22:
            return None
        item, mx = rng.choice(ITEMS)
        d = rng.choice([0, 1, 2, 3, 10, mx // 2, mx - 1, mx, rng.randrange(0, mx + 1)])
        r = rng.random()
        ench = {"minecraft:mending": 1} if r < .62 else {"minecraft:mending": 1, "minecraft:unbreaking": 3} if r < .72 else {"minecraft:unbreaking": 2} if r < .85 else None
        extra = {}
        if rng.random() < .08:
            extra["unbreakable"] = {}
        if rng.random() < .06:
            extra["max_damage"] = rng.choice([1, 2, 7, 50])
        return stk(item, d, enchantments=ench, **extra)

    for _ in range(40000):
        out.append(json.dumps({"slots": [slot() for _ in range(6)], "amount": rng.choice(AMOUNTS) if rng.random() < .6 else rng.randrange(0, 400),
                               "seed": rng.randrange(2**31)}, sort_keys=True))
    for item, mx in ITEMS:
        for d in (1, 2, 3, mx // 2, mx):
            for amt in AMOUNTS:
                one = stk(item, d, enchantments={"minecraft:mending": 1})
                out.append(json.dumps({"slots": [one, None, None, None, None, None], "amount": amt, "seed": rng.randrange(2**31)}, sort_keys=True))
    return out
