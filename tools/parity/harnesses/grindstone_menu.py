"""Grindstone menu lifecycle: clicks through GrindstoneMenu (slot mayPlace, result onTake clearing both inputs,
slotsChanged recompute, quickMoveStack from result/input/inventory, close/removed) plus the xp orb amounts
(ceil(x/2)+Level.random.nextInt(ceil(x/2)), both sides draw from LegacyRandomSource(12345); the orb entity spawn itself
is not part of the comparison, the rolled amounts are). Reuses ClickOracle / the `clicks` probe."""
import json
import random
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
sys.path.insert(0, str(Path(__file__).resolve().parent))
import lab  # noqa: E402
import clicks  # noqa: E402
from clicks import stk, case  # noqa: E402

NAME = "grindstone_menu"
AREA = "pumpkin-inventory grindstone menu clicks + xp orb amount (GrindstoneMenu)"
ORACLE = "ClickOracle"
PROBE = "clicks"

SW = "diamond_sword"
BK = "enchanted_book"


def e(**kw):
    return {"minecraft:" + k: v for k, v in kw.items()}


POOL = [
    None,
    stk(SW), stk(SW, 1, damage=100), stk(SW, 1, damage=1500),
    stk(SW, 1, enchantments=e(sharpness=3)),
    stk(SW, 1, damage=40, enchantments=e(sharpness=5, unbreaking=3)),
    stk(SW, 1, enchantments=e(vanishing_curse=1)),
    stk(SW, 1, enchantments=e(sharpness=2, binding_curse=1, vanishing_curse=1), repair_cost=7),
    stk("stick", 2, enchantments=e(sharpness=1)), stk("stick", 1, enchantments=e(sharpness=2)),
    stk("iron_pickaxe", 1, damage=10), stk("iron_pickaxe", 1, damage=200, enchantments=e(efficiency=4, mending=1)),
    stk("iron_pickaxe", 1, enchantments=e(fortune=3)),
    stk("diamond_chestplate", 1, enchantments=e(protection=4, thorns=3, binding_curse=1)),
    stk("diamond_chestplate", 1, damage=200),
    stk(BK, 1, stored_enchantments=e(mending=1)), stk(BK, 1, stored_enchantments=e(sharpness=5, vanishing_curse=1)),
    stk(BK, 1, stored_enchantments=e(binding_curse=1)), stk(BK), stk("dirt", 2, enchantments=e(unbreaking=1)),
    stk("book"), stk("dirt", 5), stk("dirt", 1), stk("stick", 1, enchantments=e(sharpness=1)),
    stk("dirt", 64, enchantments=e(unbreaking=2)), stk("dirt", 1, enchantments=e(unbreaking=2)),
    stk(SW, 1, custom_name={"text": "N"}, enchantments=e(sharpness=4)),
    stk("bow", 1, damage=30, enchantments=e(infinity=1, power=5)), stk("bow", 1, damage=60),
    stk("shield", 1, damage=3), stk("elytra", 1, damage=20, enchantments=e(unbreaking=3)),
    stk("fishing_rod", 1, enchantments=e(lure=3, luck_of_the_sea=3)),
    stk(SW, 1, stored_enchantments=e(sharpness=2)),
    stk(BK, 1, enchantments=e(sharpness=2)),
    stk("diamond_sword", 1, damage=5, max_damage=100),
    stk("ender_pearl", 8, enchantments=e(unbreaking=1)),
]
# NOTE: counts stay within the item's max stack size: vanilla SimpleContainer.setItem clamps to it (setup via Slot.set),
# Pumpkin's SimpleInventory does not (not reachable through clicks; see KNOWN_ISSUES).
PINV = [s for s in POOL if s is not None]
DAMAGED_PAIRS = [(stk(SW, 1, damage=d1, enchantments=en1), stk(SW, 1, damage=d2, enchantments=en2))
                 for d1 in (0, 1, 300, 1560) for d2 in (0, 7, 800, 1561)
                 for en1 in (e(), e(sharpness=3), e(binding_curse=1)) for en2 in (e(), e(mending=1), e(vanishing_curse=1, sharpness=2))]
KINDS = [(0, "PICKUP"), (1, "PICKUP"), (0, "QUICK_MOVE"), (0, "PICKUP_ALL"), (0, "THROW"), (1, "THROW")]


def sc(setup, cursor, clicks_, creative=False):
    return case("grindstone", setup, cursor, clicks_, creative)


def sl(m, s):
    return {"m": m, "s": s}


def corpus():
    rng = random.Random(0x6A1D)
    out = []
    # 1. single clicks: (slot 0 content, slot 1 content) x cursor, every click kind on slots 0,1,2 and inventory slots
    for a in POOL:
        for b in POOL:
            setup = [sl(0, a)] if a else []
            if b:
                setup.append(sl(1, b))
            for cur in (None, POOL[4], POOL[1], POOL[14], POOL[18]):
                for slot in (0, 1, 2):
                    for btn, t in KINDS:
                        out.append(sc(setup, cur, [[slot, btn, t]]))
            out.append(sc(setup, None, [[2, 0, "QUICK_MOVE"], [2, 0, "QUICK_MOVE"]]))
            out.append(sc(setup, None, [[2, 0, "PICKUP"], [0, 0, "PICKUP"]]))
            out.append(sc(setup, None, [[2, 0, "PICKUP"]], True))
            out.append(sc(setup, None, [[0, 0, "QUICK_MOVE"], [1, 0, "QUICK_MOVE"], [2, 0, "QUICK_MOVE"]]))
            out.append(sc(setup, None, [[0, 0, "PICKUP"], [1, 0, "CLOSE"]]))
            for cur in (None, POOL[4], POOL[18]):
                out.append(sc(setup, cur, [[-1, 0, "CLOSE"]]))
    # 2. inventory -> grindstone quick move (shift click from every inventory slot kind) and mayPlace via pickup/place
    for s in PINV:
        for other in (None, POOL[4], POOL[1], POOL[12]):
            for src in (3, 20, 29, 30, 38):
                setup = [sl(src, s)]
                if other:
                    setup.append(sl(0, other))
                out.append(sc(setup, None, [[src, 0, "QUICK_MOVE"]]))
                out.append(sc(setup + ([sl(1, other)] if other and src != 1 else []), None, [[src, 0, "QUICK_MOVE"], [src, 0, "QUICK_MOVE"]]))
            out.append(sc([sl(5, s)], None, [[5, 0, "PICKUP"], [0, 0, "PICKUP"]]))
            out.append(sc([sl(5, s)], None, [[5, 0, "PICKUP"], [1, 1, "PICKUP"]]))
            out.append(sc([sl(5, s)], None, [[5, 0, "PICKUP"], [2, 0, "PICKUP"]]))
            out.append(sc([sl(5, s)], None, [[5, 0, "PICKUP"], [0, 1, "PICKUP"], [0, 0, "PICKUP"]]))
            out.append(sc([], s, [[0, 0, "PICKUP"]]))
            out.append(sc([], s, [[1, 1, "PICKUP"]]))
            out.append(sc([], s, [[2, 0, "PICKUP"]]))
            out.append(sc([], s, [[-999, 0, "QUICK_CRAFT"], [0, 1, "QUICK_CRAFT"], [1, 1, "QUICK_CRAFT"], [-999, 2, "QUICK_CRAFT"]]))
            out.append(sc([], s, [[-999, 4, "QUICK_CRAFT"], [0, 5, "QUICK_CRAFT"], [1, 5, "QUICK_CRAFT"], [2, 5, "QUICK_CRAFT"], [-999, 6, "QUICK_CRAFT"]]))
            for key in (0, 8, 40):
                out.append(sc([sl(0, s)], None, [[0, key, "SWAP"]]))
                out.append(sc([sl(2, None)] if False else [sl(0, s)], None, [[2, key, "SWAP"]]))
                out.append(sc([sl(0, s), sl(1, POOL[4])], None, [[2, key, "SWAP"]]))
    # 3. damaged repair pairs: result values, take, shift take, orbs
    for a, b in DAMAGED_PAIRS:
        out.append(sc([sl(0, a), sl(1, b)], None, [[2, 0, "PICKUP"]]))
        out.append(sc([sl(0, a), sl(1, b)], None, [[2, 0, "QUICK_MOVE"]]))
        out.append(sc([sl(0, a), sl(1, b)], None, [[0, 0, "QUICK_MOVE"], [2, 0, "QUICK_MOVE"]]))
    # 3b. repeated take cycles: take the result (shift / pickup / throw), refill the inputs from the inventory, take again
    ench_items = [x for x in PINV if x.get("components") and ("minecraft:enchantments" in x["components"] or "minecraft:stored_enchantments" in x["components"])]
    for _ in range(9000):
        setup = [sl(m, rng.choice(ench_items if rng.random() < .8 else PINV)) for m in rng.sample(range(3, 39), rng.randint(3, 8))]
        if rng.random() < .5:
            setup.append(sl(0, rng.choice(ench_items)))
        if rng.random() < .3:
            setup.append(sl(1, rng.choice(ench_items)))
        cl = []
        for _ in range(rng.randint(2, 5)):
            cl.append([2, rng.choice([0, 0, 1]), rng.choice(["QUICK_MOVE", "QUICK_MOVE", "PICKUP", "THROW"])])
            for _ in range(rng.randint(0, 3)):
                cl.append([rng.randrange(3, 39), rng.choice([0, 0, 1]), rng.choice(["QUICK_MOVE", "QUICK_MOVE", "PICKUP"])])
            if cl[-1][2] == "PICKUP":
                cl.append([rng.choice([0, 1]), 0, "PICKUP"])
        if rng.random() < .15:
            cl.append([0, 0, "CLOSE"])
        out.append(sc(setup, None, cl))
    # 4. random click sequences (with orbs), 1-8 clicks, random inventory contents
    for _ in range(26000):
        setup = []
        for m in (0, 1):
            if rng.random() < .6:
                setup.append(sl(m, rng.choice(PINV)))
        for _ in range(rng.randint(0, 6)):
            setup.append(sl(rng.randrange(3, 39), rng.choice(PINV)))
        used = [s["m"] for s in setup]
        cursor = rng.choice(POOL) if rng.random() < .35 else None
        cl = []
        for _ in range(rng.randint(1, 8)):
            r = rng.random()
            slot = rng.choice([0, 1, 2, 2, rng.choice(used) if used else 0, rng.randrange(0, 39)])
            if r < .35:
                cl.append([rng.choice([slot, -999]), rng.choice([0, 1]), "PICKUP"])
            elif r < .6:
                cl.append([slot, rng.choice([0, 1]), "QUICK_MOVE"])
            elif r < .7:
                cl.append([slot, rng.choice([0, 1, 8, 40]), "SWAP"])
            elif r < .76:
                cl.append([slot, rng.choice([0, 1]), "THROW"])
            elif r < .82:
                cl.append([slot, rng.choice([0, 1]), "PICKUP_ALL"])
            elif r < .86:
                cl.append([slot, 2, "CLONE"])
            else:
                typ = rng.choice([0, 1, 2])
                cl.append([-999, typ << 2, "QUICK_CRAFT"])
                for x in [rng.choice([0, 1, 2, rng.randrange(0, 39)]) for _ in range(rng.randint(1, 4))]:
                    cl.append([x, (typ << 2) | 1, "QUICK_CRAFT"])
                cl.append([-999, (typ << 2) | 2, "QUICK_CRAFT"])
        if rng.random() < .08:
            # the menu is dead after removed(): CLOSE is only ever the last click
            cl.append([0, 0, "CLOSE"])
        out.append(sc(setup, cursor, cl, rng.random() < .15))
    return out
