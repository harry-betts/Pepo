"""Brewing stand MENU (MENU-05 brewing part, ITEM-10): slot rules (mayPlace of the potion / ingredient / fuel slots, per-slot max
stack), quick move from every slot, pickup/swap/throw/pickup-all clicks, for every registry item.

Same click machinery as `clicks` / `station_menus` (ClickOracle running the real `BrewingStandMenu` against a SimpleContainer(5),
`clicks.rs` running `BrewingScreenHandler` over a real `BrewingStandBlockEntity`). The recipe-dependent rules (`isPotionInput`,
`isPotionIngredient`) use the REAL recipe manager of the oracle (all 279 jar brewing recipes), so every reagent and input item is exercised.
Layout: 0-2 bottles, 3 ingredient, 4 fuel, 5-31 inventory, 32-40 hotbar.
"""
import json
import random
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
sys.path.insert(0, str(Path(__file__).resolve().parent))
import station_menus as sm  # noqa: E402
from station_menus import S, stk, pick, quick, CLOSE  # noqa: E402
import station_menus  # noqa: E402


def case(menu, setup, cursor, clicks_):
    """`custom` 200: the oracle level holds the jar's brewing recipes too (BREWING_INPUTS / BREWING_REAGENTS property sets)."""
    c = json.loads(station_menus.case(menu, setup, cursor, clicks_))
    c["custom"] = 200
    return json.dumps(c, separators=(",", ":"), sort_keys=True)

NAME = "brewing_menu"
AREA = "pumpkin-inventory brewing stand menu (slot rules, quickMoveStack)"
ORACLE = "ClickOracle"
PROBE = "clicks"

POTIONS = ["water", "mundane", "thick", "awkward", "healing", "strong_healing", "swiftness", "long_night_vision", "harming", "luck"]


def potion(kind="potion", name="water", count=1):
    return stk(kind, count, potion_contents={"potion": "minecraft:" + name})


def corpus():
    rng = random.Random(0xB2E3)
    items = sm.items_universe()
    interesting = ["glass_bottle", "potion", "splash_potion", "lingering_potion", "blaze_powder", "nether_wart", "gunpowder", "redstone", "glowstone_dust",
                   "dragon_breath", "sugar", "rabbit_foot", "magma_cream", "ghast_tear", "spider_eye", "fermented_spider_eye", "golden_carrot",
                   "glistering_melon_slice", "pufferfish", "phantom_membrane", "turtle_helmet", "breeze_rod", "slime_block", "stone", "cobweb", "tipped_arrow",
                   "dirt", "water_bucket", "ominous_bottle", "honey_bottle", "experience_bottle"]
    # mayPlace of every slot for every item and a few counts (cursor pickup onto an empty slot; the slot max stack applies)
    for it in items:
        for cnt in (1, 2, 64):
            s = stk(it, cnt)
            for slot in range(5):
                yield case("brewing", [], s, [pick(slot)])
                if cnt == 64:
                    yield case("brewing", [], s, [pick(slot, 1)])
    # shift-click from inventory and hotbar, empty stand / full stand
    for it in items:
        s = stk(it, 3)
        yield case("brewing", S([(8, s)]), None, [quick(8)])
        yield case("brewing", S([(34, s)]), None, [quick(34)])
        yield case("brewing", S([(8, s), (3, stk("nether_wart", 5)), (4, stk("blaze_powder", 7))]), None, [quick(8)])
    # potions of every container kind and potion type: placement, quick move, swaps
    for kind in ("potion", "splash_potion", "lingering_potion", "tipped_arrow"):
        for name in POTIONS:
            p = potion(kind, name)
            for slot in range(5):
                yield case("brewing", [], p, [pick(slot)])
                yield case("brewing", S([(slot, potion("potion", "awkward"))]), p, [pick(slot)])
            yield case("brewing", S([(9, p)]), None, [quick(9)])
            yield case("brewing", S([(9, p), (0, potion("potion", "water")), (1, potion("potion", "water")), (2, potion("potion", "water"))]), None, [quick(9)])
    # quick move out of every menu slot, with various inventory states
    fills = [[], [(5 + i, stk("dirt", 64)) for i in range(27)], [(32 + i, stk("stone", 64)) for i in range(9)],
             [(5 + i, stk("blaze_powder", 60)) for i in range(4)] + [(32, stk("nether_wart", 60))]]
    contents = [stk(i, c) for i in interesting for c in (1, 5)] + [potion(), potion("splash_potion", "healing")]
    for slot in range(5):
        for c in contents:
            for f in fills:
                yield case("brewing", S(f + [(slot, c)]), None, [quick(slot)])
    # fuel / ingredient / bottle slots already occupied: quick move merges / fills the right slot
    stand_states = [S([(3, stk("nether_wart", 3))]), S([(4, stk("blaze_powder", 60))]), S([(0, potion()), (1, potion())]),
                    S([(0, potion()), (1, potion()), (2, potion())]), S([(3, stk("nether_wart", 64)), (4, stk("blaze_powder", 64))]),
                    S([(3, stk("gunpowder", 2)), (4, stk("dirt", 1))])]
    for st in stand_states:
        for it in interesting:
            for cnt in (1, 3, 64):
                yield case("brewing", st + S([(10, stk(it, cnt))]), None, [quick(10)])
                yield case("brewing", st + S([(10, stk(it, cnt))]), None, [quick(10), quick(10)])
                yield case("brewing", st, stk(it, cnt), [pick(3)])
                yield case("brewing", st, stk(it, cnt), [pick(4)])
                yield case("brewing", st, stk(it, cnt), [pick(0), pick(1)])
    # random click sequences over a small pool
    pool = [stk(i, c) for i in interesting for c in (1, 3, 64)] + [potion(), potion("potion", "awkward"), potion("splash_potion", "water"),
                                                                    potion("lingering_potion", "healing"), None]
    for _ in range(4000):
        setup = []
        for m in list(range(5)) + list(range(5, 41)):
            if rng.random() < (0.5 if m < 5 else 0.12):
                s = rng.choice(pool)
                if s is not None:
                    setup.append({"m": m, "s": s})
        cursor = rng.choice(pool) if rng.random() < 0.3 else None
        ops = []
        for _ in range(rng.randint(1, 8)):
            slot = rng.randint(0, 40) if rng.random() < 0.4 else rng.randint(0, 4)
            r = rng.random()
            if r < 0.4:
                ops.append(pick(slot, rng.choice([0, 1])))
            elif r < 0.7:
                ops.append(quick(slot))
            elif r < 0.78:
                ops.append([slot, rng.choice([0, 3, 8, 40]), "SWAP"])
            elif r < 0.84:
                ops.append([slot, rng.choice([0, 1]), "THROW"])
            elif r < 0.9:
                ops.append([slot, rng.choice([0, 1]), "PICKUP_ALL"])
            else:
                ops.append(CLOSE)
                break
        yield case("brewing", setup, cursor, ops)
