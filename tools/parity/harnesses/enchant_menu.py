"""Enchanting table MENU: EnchantmentMenu as a menu (slotsChanged recompute with bookshelf power, clickMenuButton validity
and result, lapis consumption, player level cost, enchantment seed reroll, book -> enchanted book, slot rules, quickMoveStack,
close) plus the bookshelf counting of EnchantingTableBlock.BOOKSHELF_OFFSETS / isValidBookShelf on a fixture block map.

Same click machinery as `clicks` / `station_menus` (ClickOracle on the real EnchantmentMenu vs the Pumpkin
EnchantingTableScreenHandler). Case extras: "xp" player level, "seed" player enchantment seed, "blocks" [[dx,dy,dz,block]]
around the table. Result `x`: costs / enchantClue / levelClue arrays, menu seed, player level, player seed, sound +
sound events ("ev"), stat log ("st"). Player.random is a LegacyRandomSource(777) on both sides (seed reroll); the sound
pitch (Level.random) is the only uncompared draw. The ENCHANTED_ITEM advancement trigger is not run by the oracle (no
advancement tracker; an empty PlayerAdvancements stub swallows it), so its level argument (= button + 1) is covered by a
unit test on the Pumpkin side only (M4 packet/advancement scope).
"""
import json
import random
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
sys.path.insert(0, str(Path(__file__).resolve().parent))
import lab  # noqa: E402
import anvil  # noqa: E402
import clicks  # noqa: E402

NAME = "enchant_menu"
AREA = "pumpkin-inventory enchanting table menu (EnchantmentMenu: slotsChanged, clickMenuButton, quickMoveStack, mayPlace) + bookshelf power"
ORACLE = "ClickOracle"
PROBE = "clicks"

_STACK = {}


def stk(item, count=1, **comps):
    global _STACK
    if not _STACK:
        _STACK = anvil.universe()["stack"]
    item = item.removeprefix("minecraft:")
    count = min(count, _STACK.get("minecraft:" + item, 64))
    return clicks.stk(item, count, **comps)


def offsets():
    return [(x, y, z) for x in range(-2, 3) for y in (0, 1) for z in range(-2, 3) if abs(x) == 2 or abs(z) == 2]


def trunc2(v):
    return int(v / 2)  # Java int division (towards zero)


def shelves(n, order=None, block="bookshelf"):
    o = offsets()
    if order:
        o = order
    return [[x, y, z, block] for (x, y, z) in o[:n]]


def case(setup, cursor, clicks_, creative=False, xp=0, seed=0, blocks=()):
    return json.dumps({"menu": "enchant", "creative": creative, "setup": setup, "cursor": cursor, "clicks": clicks_,
                       "xp": xp, "seed": seed, "blocks": [list(b) for b in blocks]}, separators=(",", ":"), sort_keys=True)


def S(pairs):
    return [{"m": m, "s": s} for m, s in pairs if s is not None]


def button(i):
    return [i, 0, "BUTTON"]


def e(**kw):
    return {"minecraft:" + k: v for k, v in kw.items()}


ITEMS = None


def enchantable():
    global ITEMS
    if ITEMS is None:
        p = lab.LOCAL / "corpus" / "enchmenu_list.txt"
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text("list\n")
        ITEMS = lab.run_oracle("EnchantingOracle", p).strip().split(",")
    return ITEMS


LAPIS = lambda n: stk("lapis_lazuli", n)  # noqa: E731
SEEDS = [0, 1, -1, 7, 12345, 2**31 - 1, -2**31, 987654321, -123456789, 42, 31337, 100000]
SPECIAL = [stk("book"), stk("enchanted_book"), stk("enchanted_book", 1, stored_enchantments=e(sharpness=2)),
           stk("book", 1, custom_name={"text": "N"}), stk("book", 3),
           stk("diamond_sword", 1, enchantments=e(sharpness=1)), stk("iron_pickaxe", 1, enchantments={}),
           stk("diamond_sword", 1, damage=40), stk("diamond_sword", 1, custom_name={"text": "X"}),
           stk("diamond_sword", 3), stk("dirt"), stk("stick"), stk("diamond"), stk("shield"), stk("elytra"),
           stk("flint_and_steel"), stk("shears"), stk("lapis_lazuli", 5), stk("compass"), stk("bundle"),
           stk("diamond_helmet", 1, enchantments=e(binding_curse=1)), stk("bow", 1, enchantments=e(power=2)),
           stk("netherite_sword", 1, damage=100), stk("golden_sword"), stk("wooden_sword"), stk("stone_sword")]


def corpus():
    rng = random.Random(0xE9C1)
    items = enchantable()
    # 1. every enchantable item: offers (3 costs / clues) for several seeds x shelf counts, plus all three buttons
    for it in items:
        for _ in range(6):
            seed = rng.choice(SEEDS) if rng.random() < .5 else rng.randrange(-2**31, 2**31)
            n = rng.choice([0, 1, 2, 4, 7, 8, 12, 15, 16, 20, 32])
            bl = shelves(n)
            yield case(S([(0, stk(it)), (1, LAPIS(3))]), None, [], xp=40, seed=seed, blocks=bl)
            for b in (0, 1, 2):
                yield case(S([(0, stk(it)), (1, LAPIS(3))]), None, [button(b)], xp=40, seed=seed, blocks=bl)
        # the whole button / xp / lapis grid on one seed
        seed = rng.randrange(-2**31, 2**31)
        for xp in (0, 1, 2, 3, 9, 15, 30):
            for lap in (0, 1, 2, 3, 5):
                for b in (0, 1, 2):
                    yield case(S([(0, stk(it)), (1, LAPIS(lap)) if lap else (1, None)]), None, [button(b)], xp=xp, seed=seed, blocks=shelves(15))
    # 2. special stacks (books, enchanted, named, damaged, not enchantable) x seeds x shelves x buttons x creative
    for s in SPECIAL:
        for seed in SEEDS:
            for n in (0, 5, 15):
                for cr in (False, True):
                    for xp in (0, 30):
                        yield case(S([(0, s), (1, LAPIS(3))]), None, [button(0), button(1), button(2)], creative=cr, xp=xp, seed=seed, blocks=shelves(n))
                        yield case(S([(0, s), (1, LAPIS(1))]), None, [button(1), button(0), button(0)], creative=cr, xp=xp, seed=seed, blocks=shelves(n))
    # 3. bookshelf counting: provider / transmitter combinations per offset
    base = stk("diamond_sword")
    names = ["bookshelf", "chiseled_bookshelf", "stone", "air", "short_grass", "water", "snow", "dirt", "torch", "glass", "oak_slab", "lava", "tall_grass", "vine", "white_carpet", "oak_planks", "enchanting_table", "lectern", "oak_sign"]
    for (x, y, z) in offsets():
        tx = (trunc2(x), y, trunc2(z))
        for tb in names:
            yield case(S([(0, base)]), None, [], seed=5, blocks=[[x, y, z, "bookshelf"], [tx[0], tx[1], tx[2], tb]])
            yield case(S([(0, base)]), None, [], seed=5, blocks=[[x, y, z, tb], [tx[0], tx[1], tx[2], "air"]])
    for _ in range(3000):
        bl = []
        for (x, y, z) in offsets():
            if rng.random() < rng.choice([.3, .6, .9]):
                bl.append([x, y, z, rng.choice(["bookshelf", "bookshelf", "bookshelf", "chiseled_bookshelf", "stone", "dirt"])])
        for (x, y, z) in [(a, b, c) for a in (-1, 0, 1) for b in (0, 1) for c in (-1, 0, 1) if (a, c) != (0, 0)]:
            if rng.random() < .25:
                bl.append([x, y, z, rng.choice(["stone", "short_grass", "water", "glass", "torch", "bookshelf"])])
        yield case(S([(0, stk(rng.choice(items))), (1, LAPIS(3))]), None, [button(rng.randrange(3))], xp=rng.choice([0, 9, 40]), seed=rng.randrange(-2**31, 2**31), blocks=bl)
    # 4. slot rules and quick move: every pool stack placed by click / quick move from the inventory and from the table
    pool = SPECIAL + [stk(i) for i in rng.sample(items, 20)] + [stk("lapis_lazuli", n) for n in (1, 40, 64)] + [stk("dirt", 64), None]
    for s in pool:
        if s is None:
            continue
        for slot in (0, 1):
            for btn in (0, 1):
                yield case([], s, [[slot, btn, "PICKUP"]], seed=9, blocks=shelves(8))
                yield case(S([(slot, stk("dirt", 3 if slot else 1))]), s, [[slot, btn, "PICKUP"]], seed=9)
        for inv_slot in (2, 20, 37):
            yield case(S([(inv_slot, s)]), None, [[inv_slot, 0, "QUICK_MOVE"]], seed=9, blocks=shelves(15))
            yield case(S([(inv_slot, s), (0, stk("diamond_sword"))]), None, [[inv_slot, 0, "QUICK_MOVE"]], seed=9)
            yield case(S([(inv_slot, s), (0, stk("iron_sword")), (1, LAPIS(10))]), None, [[inv_slot, 0, "QUICK_MOVE"], [0, 0, "QUICK_MOVE"], [1, 0, "QUICK_MOVE"]], seed=9)
        for slot in (0, 1):
            yield case(S([(slot, s)]), None, [[slot, 0, "QUICK_MOVE"]], seed=9, blocks=shelves(15))
            yield case(S([(slot, s)]), None, [[slot, 0, "QUICK_MOVE"], [slot, 0, "QUICK_MOVE"]], seed=9)
        for key in (0, 8, 40):
            for slot in (0, 1):
                yield case(S([(slot, s)]) + [{"i": key, "s": stk("lapis_lazuli", 4) if slot else stk("iron_helmet")}], None, [[slot, key, "SWAP"]], seed=11, blocks=shelves(6))
                yield case(S([(slot, stk("iron_helmet") if slot == 0 else LAPIS(2))]) + [{"i": key, "s": s}], None, [[slot, key, "SWAP"]], seed=11, blocks=shelves(6))
        yield case(S([(0, s), (1, LAPIS(5))]), None, [[-999, 0, "QUICK_CRAFT"], [0, 1, "QUICK_CRAFT"], [1, 1, "QUICK_CRAFT"], [-999, 2, "QUICK_CRAFT"]], seed=13)
        yield case([], s, [[-999, 0, "QUICK_CRAFT"], [0, 1, "QUICK_CRAFT"], [1, 1, "QUICK_CRAFT"], [-999, 2, "QUICK_CRAFT"]], seed=13)
        yield case(S([(0, stk("iron_sword")), (1, LAPIS(5))]), s, [[0, 0, "PICKUP"], [1, 1, "PICKUP"], [1, 0, "PICKUP_ALL"]], seed=13)
        yield case(S([(0, s), (1, LAPIS(5))]), None, [[0, 0, "THROW"], [1, 1, "THROW"], [0, 2, "CLONE"]], seed=13, creative=True)
        yield case(S([(0, s), (1, LAPIS(5))]), stk("dirt", 4), [[0, 0, "CLOSE"]], seed=13)
    # 5. random sequences: placing items, buttons, quick moves, swaps, drags, closes with changing shelves
    for _ in range(14000):
        it = rng.choice(items + [None, "book", "dirt"])
        setup = []
        if it and rng.random() < .8:
            setup.append((0, rng.choice([stk(it), stk(it), SPECIAL[rng.randrange(len(SPECIAL))]])))
        if rng.random() < .8:
            setup.append((1, LAPIS(rng.choice([1, 2, 3, 4, 10, 64]))))
        for m in rng.sample(range(2, 38), rng.randint(0, 4)):
            setup.append((m, rng.choice([stk(rng.choice(items)), LAPIS(rng.choice([1, 5, 30])), stk("dirt", 5), stk("book")])))
        cursor = rng.choice([None, None, stk(rng.choice(items)), LAPIS(rng.choice([1, 7])), stk("dirt", 2)])
        cl = []
        for _ in range(rng.randint(1, 7)):
            r = rng.random()
            if r < .35:
                cl.append(button(rng.randrange(-1, 4)))
            elif r < .5:
                cl.append([rng.choice([0, 1, 2, 5, 20, 37]), rng.choice([0, 1]), "PICKUP"])
            elif r < .65:
                cl.append([rng.choice([0, 1, 2, 5, 20, 37]), 0, "QUICK_MOVE"])
            elif r < .75:
                cl.append([rng.choice([0, 1, 2, 30]), rng.choice([0, 1, 8, 40]), "SWAP"])
            elif r < .85:
                cl.append([rng.choice([0, 1]), rng.choice([0, 1]), "THROW"])
            elif r < .92:
                cl += [[-999, 0, "QUICK_CRAFT"], [0, 1, "QUICK_CRAFT"], [1, 1, "QUICK_CRAFT"], [-999, 2, "QUICK_CRAFT"]]
            else:
                cl.append([0, 0, "CLOSE"])
        yield case(S(setup), cursor, cl, creative=rng.random() < .15, xp=rng.choice([0, 1, 2, 3, 5, 12, 25, 40]), seed=rng.choice(SEEDS),
                   blocks=shelves(rng.choice([0, 3, 9, 15, 20])))
