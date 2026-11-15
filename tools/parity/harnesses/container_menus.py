"""Chest-like container MENUS: chest (3 rows) / double chest (6 rows) / ender chest / shulker box / hopper (5) / dispenser+dropper (3x3)
menus: slot layout, mayPlace (ShulkerBoxSlot refuses shulker boxes), quickMoveStack (container size split: 27 / 54 / 5 / 9),
every click type, drags, swaps, close. Barrel and trapped chest use the same ChestMenu class as the chest (3 rows) and are the
`chest3` cases of the `clicks` harness. Same machinery as `clicks` (ClickOracle vs the Pumpkin generic container handlers).
Container-block behaviour (viewer counting, lid animation, open/close sounds, comparator, loot, locks) is M2/M4, see the row."""
import json
import random
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
sys.path.insert(0, str(Path(__file__).resolve().parent))
import lab  # noqa: E402
import clicks  # noqa: E402
from clicks import stk, bundle, case, setup_of  # noqa: E402

NAME = "container_menus"
AREA = "pumpkin-inventory chest-like menus (ChestMenu ender/6 rows, ShulkerBoxMenu, HopperMenu, DispenserMenu): clicks, mayPlace, quickMove"
ORACLE = "ClickOracle"
PROBE = "clicks"

SHULKERS = [stk("shulker_box"), stk("white_shulker_box"), stk("black_shulker_box"), stk("lime_shulker_box", 1, custom_name={"text": "S"}),
            stk("blue_shulker_box", 1, container=[{"slot": 0, "item": {"id": "minecraft:dirt", "count": 3}}])]
POOL = clicks.POOL + SHULKERS + [stk("chest"), stk("barrel"), stk("hopper"), stk("dispenser"), stk("bundle", 1), stk("ender_chest"),
                                 stk("snowball", 16), stk("dirt", 99, max_stack_size=99), stk("totem_of_undying"), stk("diamond_sword", 1, damage=10)]

# menu -> (slot count, container slots, probed slots)
MENUS = {
    "chest3": (63, 27, [0, 13, 26, 27, 53, 54, 62]),
    "chest6": (90, 54, [0, 30, 53, 54, 89]),
    "ender": (63, 27, [0, 13, 26, 27, 62]),
    "shulker": (63, 27, [0, 13, 26, 27, 62]),
    "hopper": (41, 5, [0, 2, 4, 5, 6, 40]),
    "dispenser": (45, 9, [0, 4, 8, 9, 10, 44]),
}


def corpus():
    rng = random.Random(0xC0A7)
    out = []
    # 1. every probed slot x pool contents x pool cursor x click kind (+ creative clone)
    for menu, (n, csz, slots) in MENUS.items():
        for slot in slots:
            for s in POOL:
                for cur in POOL:
                    base = setup_of([(slot, s)])
                    for btn, t in [(0, "PICKUP"), (1, "PICKUP"), (0, "QUICK_MOVE"), (0, "PICKUP_ALL"), (1, "THROW")]:
                        out.append(case(menu, base, cur, [[slot, btn, t]]))
                    if cur is None:
                        out.append(case(menu, base, cur, [[slot, 2, "CLONE"]], creative=True))
    # 2. SWAP with hotbar / offhand keys
    for menu, (n, csz, slots) in MENUS.items():
        for slot in slots[:5]:
            for s in POOL[::2]:
                for h in POOL[::3]:
                    for key in (0, 8, 40):
                        setup = setup_of([(slot, s)])
                        if h is not None:
                            setup.append({"i": key, "s": h})
                        out.append(case(menu, setup, None, [[slot, key, "SWAP"]]))
    # 3. quick move: every container slot and every inventory slot with a few contents, into a partly filled container
    fills = [stk("dirt", 40), stk("dirt", 64), stk("ender_pearl", 16), stk("white_shulker_box"), stk("diamond_sword")]
    for menu, (n, csz, slots) in MENUS.items():
        for slot in range(n):
            for s in fills:
                for stuff in (0, 1, 2):
                    pairs = [(slot, s)]
                    if stuff == 1:
                        pairs += [(i, stk("dirt", 64)) for i in range(csz) if i != slot]
                    elif stuff == 2:
                        pairs += [(i, stk("dirt", 30)) for i in range(0, csz, 2) if i != slot]
                    out.append(case(menu, setup_of(pairs), None, [[slot, 0, "QUICK_MOVE"]]))
    # 4. random sequences incl. drags, bundles
    for _ in range(26000):
        menu = rng.choice(list(MENUS))
        n, csz, _s = MENUS[menu]
        setup = []
        fill = rng.choice([0.1, 0.3, 0.6])
        for m in range(n):
            if rng.random() < fill:
                s = rng.choice(POOL)
                if s:
                    setup.append({"m": m, "s": s})
        cursor = rng.choice(POOL) if rng.random() < .5 else None
        used = [e["m"] for e in setup]
        cl = []

        def ps():
            return rng.choice(used) if used and rng.random() < .6 else rng.randrange(n)

        for _ in range(rng.randint(1, 6)):
            r = rng.random()
            if r < .34:
                cl.append([rng.choice([ps(), ps(), -999]), rng.choice([0, 1]), "PICKUP"])
            elif r < .5:
                cl.append([ps(), 0, "QUICK_MOVE"])
            elif r < .6:
                cl.append([ps(), rng.choice([0, 1, 8, 40]), "SWAP"])
            elif r < .66:
                cl.append([ps(), rng.choice([0, 1]), "THROW"])
            elif r < .74:
                cl.append([ps(), rng.choice([0, 0, 1]), "PICKUP_ALL"])
            elif r < .78:
                cl.append([ps(), rng.randint(-1, 3), "SELECT"])
            elif r < .8:
                cl.append([ps(), 2, "CLONE"])
            elif r < .85:
                cl.append([0, 0, "CLOSE"])
            else:
                typ = rng.choice([0, 1, 2])
                cl.append([-999, typ << 2, "QUICK_CRAFT"])
                for _ in range(rng.randint(1, 5)):
                    cl.append([rng.randrange(n), (typ << 2) | 1, "QUICK_CRAFT"])
                cl.append([-999, (typ << 2) | 2, "QUICK_CRAFT"])
        out.append(case(menu, setup, cursor, cl, rng.random() < .15))
    for c in out:
        yield c
