"""Item durability core (ITEM-04 / ITMS-11): ItemStack.hurtAndBreak / hurtWithoutBreaking / setDamageValue and the derived
predicates (isDamageableItem, isDamaged, nextDamageWillBreak, isBroken, getMaxDamage) for every damageable item x damage
values x Unbreaking levels (the armor / non-armor effect, binomial removal drawn from the seeded Level.random: both sides use
LegacyRandomSource(seed), the >128 normal approximation included) x amounts (zero, negative, huge, int max) x stack counts
(component max_stack_size override) x unbreakable / max_damage overrides / creative / non-player entity."""
import json
import random
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import lab  # noqa: E402

NAME = "durability"
AREA = "pumpkin-data item_stack hurt_and_break_with / hurt_without_breaking_with (ItemStack durability)"
ORACLE = "DurabilityOracle"
PROBE = "durability"

AMOUNTS = [1, 1, 1, 2, 3, 4, 5, 8, 16, 50, 100, 127, 128, 129, 200, 500, 1000, 5000, 100000, 2**31 - 1, 0, -1, -5, -100, -(2**31)]


def damageable_items():
    p = lab.LOCAL / "corpus" / "durability_items.txt"
    p.parent.mkdir(parents=True, exist_ok=True)
    p.write_text("list\n")
    names = lab.run_oracle("ItemDataOracle", p).strip().split(",")
    p.write_text("".join(f"item {n}\n" for n in names))
    out = []
    for n, l in zip(names, lab.run_oracle("ItemDataOracle", p).strip().split("\n")):
        f = l.split("|")
        if f[1] not in ("", "0", "-"):
            out.append((n, int(f[1])))
    return out


def stack(item, count=1, **comps):
    o = {"id": "minecraft:" + item, "count": count}
    c = {"minecraft:" + k: v for k, v in comps.items() if v is not None}
    if c:
        o["components"] = c
    return o


def case(st, seed, ops, player=True, creative=False):
    return json.dumps({"stack": st, "seed": seed, "ops": ops, "player": player, "creative": creative}, sort_keys=True)


def corpus():
    rng = random.Random(0xD0A8)
    items = damageable_items()
    out = []

    def ench(level):
        return {"minecraft:unbreaking": level} if level else None

    def ops_random(n):
        o = []
        for _ in range(n):
            r = rng.random()
            amt = rng.choice(AMOUNTS)
            if r < 0.75:
                o.append({"o": "hurt", "n": amt})
            elif r < 0.9:
                o.append({"o": "nobreak", "n": amt})
            else:
                o.append({"o": "set", "n": rng.choice([0, 1, 5, 100, 10**6, -3, 2**31 - 1])})
        return o

    for name, mx in items:
        dmgs = sorted({0, 1, 2, mx // 2, mx - 5, mx - 2, mx - 1, mx, mx + 7} - {None})
        for d in dmgs:
            for lvl in (0, 1, 2, 3, 255):
                st = stack(name, 1, damage=d if d else None, unbreaking=None, enchantments=ench(lvl))
                for amt in (1, 2, 3, 20, 129, 1000, 0, -1, mx - d, mx - d - 1, 100000):
                    out.append(case(st, rng.randrange(2**31), [{"o": "hurt", "n": amt}]))
                out.append(case(st, rng.randrange(2**31), [{"o": "nobreak", "n": rng.choice(AMOUNTS)}]))
                out.append(case(st, rng.randrange(2**31), [{"o": "hurt", "n": 1}] * 12))
        # counts > 1 (max_stack_size override so the stack is legal), unbreakable, max_damage override, creative, mob, no seed luck
        for cnt in (2, 3, 5):
            for d in (0, mx - 1, mx // 2):
                for lvl in (0, 3):
                    st = stack(name, cnt, max_stack_size=7, damage=d if d else None, enchantments=ench(lvl))
                    out.append(case(st, rng.randrange(2**31), ops_random(6)))
                    out.append(case(st, rng.randrange(2**31), [{"o": "hurt", "n": 2**31 - 1}, {"o": "hurt", "n": 1}, {"o": "set", "n": 0}, {"o": "hurt", "n": 5}]))
        out.append(case(stack(name, 1, damage=3, unbreakable={}), 5, ops_random(5)))
        out.append(case(stack(name, 1, damage=3, unbreakable={}, enchantments=ench(2)), 5, ops_random(5)))
        for nmd in (1, 2, 5, 100, 100000):
            for d in (0, 1, 3, 99):
                out.append(case(stack(name, 1, damage=d if d else None, max_damage=nmd), rng.randrange(2**31), ops_random(5)))
        out.append(case(stack(name, 1, damage=2), 9, ops_random(6), creative=True))
        out.append(case(stack(name, 1, damage=2, enchantments=ench(3)), 9, ops_random(6), player=False))
        for _ in range(60):
            lvl = rng.choice((0, 0, 1, 2, 3, 4, 255))
            d = rng.choice([0, 0, 1, mx // 3, mx - 3, rng.randrange(0, mx + 2)])
            out.append(case(stack(name, 1, damage=d if d else None, enchantments=ench(lvl)), rng.randrange(2**31), ops_random(rng.randint(1, 8)),
                            player=rng.random() < .8, creative=rng.random() < .1))
    # non-damageable items: no damage component / no max_damage / only one of them
    for name in ("dirt", "stick", "apple", "diamond"):
        for comps in ({}, {"max_damage": 10}, {"max_damage": 10, "damage": 3}, {"damage": 3}, {"max_damage": 10, "damage": 3, "unbreakable": {}},
                      {"max_damage": 10, "damage": 3, "enchantments": ench(3)}):
            for _ in range(4):
                out.append(case(stack(name, 1, **comps), rng.randrange(2**31), ops_random(5)))
    # long Unbreaking statistics: many hits on a big-durability item (the RNG stream stays aligned across ops)
    for lvl in (1, 2, 3):
        for item in ("netherite_chestplate", "netherite_pickaxe", "elytra"):
            out.append(case(stack(item, 1, enchantments=ench(lvl)), 42 + lvl, [{"o": "hurt", "n": rng.choice([1, 1, 2, 3, 7, 130, 400])} for _ in range(60)]))
    # seeds sweep on the normal-approximation branch (amount >128, binomial with n*p>=20 and n*(1-p)>=20)
    for lvl in (1, 2, 3):
        for amt in (129, 130, 200, 300, 500, 1000, 4000, 100000):
            for item in ("netherite_chestplate", "netherite_sword"):
                for _ in range(40):
                    out.append(case(stack(item, 1, enchantments=ench(lvl)), rng.randrange(2**31), [{"o": "hurt", "n": amt}]))
    return out
