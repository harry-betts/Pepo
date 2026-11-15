"""Grindstone result (GrindstoneMenu.computeResult) and deterministic experience sum."""
import json
import random
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
sys.path.insert(0, str(Path(__file__).resolve().parent))
import lab  # noqa: E402
import anvil  # noqa: E402

NAME = "grindstone"
AREA = "pumpkin-inventory grindstone result + experience (GrindstoneMenu)"
ORACLE = "GrindstoneOracle"
PROBE = "grindstone"
stk = anvil.stk


def case(a, b=None):
    return json.dumps({"a": a, "b": b}, separators=(",", ":"), sort_keys=True)


def corpus():
    u = anvil.universe()
    rng = random.Random(0x6217)
    items, maxd, info, ench = u["items"], u["max_damage"], u["info"], u["ench"]
    book = "minecraft:enchanted_book"
    curses = [e for e in ench if "curse" in e]

    def lvl(e):
        return rng.randint(1, info[e]["max"])

    def some(n):
        return [(e, lvl(e)) for e in rng.sample(ench, n)]

    # every item alone, plain / enchanted / curse-only / stacked
    for it in items:
        yield case(stk(it))
        yield case(stk(it, ench=[("minecraft:sharpness", 2), ("minecraft:vanishing_curse", 1)]))
        yield case(stk(it, 2, ench=[("minecraft:unbreaking", 3)]))
        yield case(stk(it, rc=5, ench=[("minecraft:binding_curse", 1)]), None)
        yield case(None, stk(it, ench=[("minecraft:mending", 1)]))
    # every enchantment at every level, on item and on a book
    for e in ench:
        for l in range(1, info[e]["max"] + 1):
            yield case(stk("minecraft:diamond_sword", ench=[(e, l)]))
            yield case(stk(book, stored=[(e, l)]))
            yield case(stk("minecraft:diamond_sword", ench=[(e, l)]), stk("minecraft:diamond_sword", ench=[(e, l)]))
            yield case(stk(book, stored=[(e, l)]), stk(book, stored=[(e, l)]))
    # combining damageable items
    for it, m in maxd.items():
        for _ in range(8):
            yield case(stk(it, dmg=rng.randint(0, m), ench=some(rng.randint(0, 2)), rc=rng.choice([0, 3, 7])),
                       stk(it, dmg=rng.randint(0, m), ench=some(rng.randint(0, 2)), rc=rng.choice([0, 1, 15])))
        yield case(stk(it, dmg=0), stk(it, dmg=0))
        yield case(stk(it, dmg=m), stk(it, dmg=m))
        yield case(stk(it, dmg=1), stk(rng.choice(items), dmg=0))
    # combining stackables and mismatches
    for it in rng.sample(items, 300):
        yield case(stk(it, ench=some(1)), stk(it, ench=some(1)))
        yield case(stk(it, 1), stk(it, 1))
        yield case(stk(it, 2), stk(it, 1))
        yield case(stk(it), stk(rng.choice(items), ench=some(1)))
    # curses on both sides
    for c1 in curses:
        for c2 in curses:
            yield case(stk("minecraft:diamond_chestplate", ench=[(c1, 1), ("minecraft:protection", 3)]),
                       stk("minecraft:diamond_chestplate", ench=[(c2, 1), ("minecraft:thorns", 2)]))
            yield case(stk(book, stored=[(c1, 1)]), stk(book, stored=[(c2, 1)]))
    # random
    for _ in range(4000):
        base = rng.choice(items if rng.random() < .3 else list(maxd) + [book])
        def mk(b):
            if b == book:
                return stk(b, stored=some(rng.randint(0, 3)), rc=rng.choice([0, 1, 7]))
            return stk(b, rng.choice([1, 1, 1, 2]), dmg=rng.randint(0, maxd[b]) if b in maxd and rng.random() < .6 else None,
                       ench=some(rng.randint(0, 3)), rc=rng.choice([0, 1, 3, 7]))
        a = mk(base)
        r = rng.random()
        b = None if r < .2 else mk(base) if r < .8 else mk(rng.choice(items))
        yield case(a, b)
    # component-type quirks (ENCHANTMENTS vs STORED_ENCHANTMENTS chosen by item type; hasAnyEnchantments checks both)
    sw, bk = "minecraft:diamond_sword", book
    e1, e2 = [("minecraft:sharpness", 2), ("minecraft:vanishing_curse", 1)], [("minecraft:unbreaking", 3)]
    for a, b in [
        (stk(bk, ench=e1), None), (stk(bk, stored=e1), None), (stk(sw, stored=e1), None), (stk(sw, ench=e1), None),
        (stk(bk, ench=e1), stk(bk, stored=e2)), (stk(bk, stored=e1), stk(bk, ench=e2)),
        (stk(sw, stored=e1), stk(sw, ench=e2)), (stk(sw, stored=e1), stk(sw, stored=e2)),
        (stk(bk), None), (stk(bk), stk(bk)), (stk(bk, stored=e1), stk(bk)), (stk(sw, ench=e1, stored=e2), None),
        (stk(bk, ench=e1, stored=e2), None),
    ]:
        yield case(a, b)
        yield case(b, a)
    # items with different / extra components (ItemStack.isSameItemSameComponents for the stackable merge, component copy
    # from the first input, max_damage / max_stack_size overrides, damage clamp)
    def raw(item, count=1, **comps):
        o = {"id": "minecraft:" + item, "count": count}
        c = {"minecraft:" + k: v for k, v in comps.items() if v is not None}
        if c:
            o["components"] = c
        return o

    en = {"minecraft:sharpness": 2}
    for it in ("stick", "dirt", "diamond_sword", "iron_pickaxe", "bow"):
        for ca, cb in [
            ({"custom_name": {"text": "A"}}, {"custom_name": {"text": "B"}}),
            ({"custom_name": {"text": "A"}}, {"custom_name": {"text": "A"}}),
            ({"custom_name": {"text": "A"}}, {}),
            ({}, {"custom_name": {"text": "A"}}),
            ({"repair_cost": 3}, {"repair_cost": 9}),
            ({"max_stack_size": 16}, {}),
            ({"max_stack_size": 1}, {"max_stack_size": 1}),
            ({"max_damage": 50}, {"max_damage": 200}),
            ({"max_damage": 50, "damage": 49}, {"max_damage": 50, "damage": 49}),
            ({"max_damage": 50, "damage": 60}, {"damage": 100}),
            ({"damage": 0}, {"damage": 0, "max_damage": 1}),
            ({"unbreakable": {}}, {}),
        ]:
            for ea, eb in [(None, None), (en, None), (en, {"minecraft:unbreaking": 3}), (None, {"minecraft:mending": 1})]:
                a = dict(ca, **({"enchantments": ea} if ea else {}))
                b = dict(cb, **({"enchantments": eb} if eb else {}))
                yield case(raw(it, 1, **a), raw(it, 1, **b))
                yield case(raw(it, 2, **a), raw(it, 1, **b))
                yield case(raw(it, 1, **a), None)
    # repair durability bonus rounding: max(dmg) * 5 / 100 truncation, every small max_damage and damage combination
    for m in list(range(1, 60)) + [99, 100, 101, 250, 251, 1561, 2031]:
        for d1 in sorted({0, 1, m // 2, max(m - 1, 0), m}):
            for d2 in sorted({0, 1, m // 3, max(m - 1, 0), m}):
                yield case(raw("diamond_sword", 1, max_damage=m, damage=d1), raw("diamond_sword", 1, max_damage=m, damage=d2))
                yield case(raw("diamond_sword", 1, max_damage=m, damage=d1), raw("diamond_sword", 1, max_damage=m + 7, damage=d2))
