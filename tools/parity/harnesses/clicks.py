"""Inventory click arithmetic: AbstractContainerMenu.doClick on InventoryMenu (player) and ChestMenu (3 / 6 rows)."""
import json
import random
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import lab  # noqa: E402

NAME = "clicks"
AREA = "pumpkin-inventory click handling (AbstractContainerMenu.doClick) player + chest menus"
ORACLE = "ClickOracle"
PROBE = "clicks"


def stk(item, count=1, **comps):
    o = {"id": "minecraft:" + item, "count": count}
    c = {"minecraft:" + k: v for k, v in comps.items() if v is not None}
    if c:
        o["components"] = c
    return o


def bundle(*contents, item="bundle"):
    return stk(item, 1, bundle_contents=[dict(c) for c in contents])


# Pool of stacks: stackable 64 / 16 / custom max 16 / 1 / 99, damageable, armor and offhand candidates, named, bundles.
# Items are chosen so that no single stack (or small mix) in the 2x2 crafting grid matches a recipe.
POOL = [
    None,
    stk("dirt", 1), stk("dirt", 30), stk("dirt", 64),
    stk("dirt", 10, max_stack_size=16), stk("dirt", 16, max_stack_size=16), stk("dirt", 1, max_stack_size=1),
    stk("dirt", 70, max_stack_size=99),
    stk("cobblestone", 20), stk("dirt", 5, custom_name={"text": "A"}), stk("dirt", 64, custom_name={"text": "A"}),
    stk("ender_pearl", 9), stk("ender_pearl", 16), stk("egg", 3),
    stk("diamond_sword"), stk("diamond_sword", 1, damage=100), stk("iron_helmet"), stk("diamond_chestplate"),
    stk("elytra"), stk("diamond_leggings"), stk("iron_boots", 1, damage=5), stk("carved_pumpkin"), stk("shield"),
    stk("iron_helmet", 1, enchantments={"minecraft:binding_curse": 1}),
    bundle(), bundle(stk("dirt", 10)), bundle(stk("ender_pearl", 3), stk("diamond_sword")),
]
GRAVEL = stk("gravel", 12)

# menu -> (slot count, [slots probed exhaustively])
MENUS = {
    "player": (46, [0, 1, 4, 5, 6, 7, 8, 9, 35, 36, 44, 45]),
    "table": (46, [0, 1, 5, 9, 10, 36, 45]),
    "chest3": (63, [0, 26, 27, 53, 54, 62]),
    "chest6": (90, [0, 53, 54, 89]),
}


def same_stack(a, b):
    return a["id"] == b["id"] and a.get("components") == b.get("components")


def case(menu, setup, cursor, clicks, creative=False):
    return json.dumps({"menu": menu, "creative": creative, "setup": setup, "cursor": cursor, "clicks": clicks},
                      separators=(",", ":"), sort_keys=True)


def put(slot, s):
    return {"m": slot, "s": s} if s is not None else None


def setup_of(pairs):
    return [{"m": m, "s": s} for m, s in pairs if s is not None]


def corpus():
    rng = random.Random(0xC11C)
    out = []
    # 1. exhaustive single clicks: (slot content, cursor) over the pool for representative slots
    for menu, (n, slots) in MENUS.items():
        for slot in slots:
            result_slot = menu in ("player", "table") and slot == 0
            for s in (POOL if not result_slot else [None]):
                # a filled result slot only exists as the product of a recipe on the 2x2 grid (M4); the slot is probed empty
                for cur in POOL:
                    base = [(slot, s)]
                    kinds = [(0, "PICKUP"), (1, "PICKUP"), (0, "QUICK_MOVE"), (0, "PICKUP_ALL"), (1, "PICKUP_ALL"), (0, "THROW"), (1, "THROW")]
                    for btn, t in kinds:
                        if result_slot and s is not None and t in ("PICKUP", "QUICK_MOVE", "THROW"):
                            # taking from the result slot runs recipe/take side effects (M4); keep only the
                            # clicks that cannot take: a cursor holding a different stack (mayPlace is false)
                            if t != "PICKUP" or cur is None or cur["id"].endswith("bundle") or same_stack(s, cur):
                                continue
                        out.append(case(menu, setup_of(base), cur, [[slot, btn, t]]))
                    for cr in (False, True):
                        if cur is None:
                            out.append(case(menu, setup_of(base), cur, [[slot, 2, "CLONE"]], creative=cr))
    # 2. SWAP: slot content x hotbar stack, every hotbar key and the offhand key
    for menu, (n, slots) in MENUS.items():
        for slot in slots:
            if menu in ("player", "table") and slot == 0:
                continue
            for s in POOL:
                for h in POOL:
                    for key in (0, 3, 8, 40):
                        setup = setup_of([(slot, s)])
                        if slot not in (36 + key if menu == "player" else 54 + key,):
                            setup.append({"i": key, "s": h}) if h is not None else None
                        out.append(case(menu, setup, None, [[slot, key, "SWAP"]]))
    # 3. random sequences (1-6 clicks), including drags
    def rstack():
        return rng.choice(POOL)

    for i in range(24000):
        menu = rng.choice(["player", "player", "table", "chest3", "chest6"])
        n = MENUS[menu][0]
        setup = []
        fill = rng.choice([0.1, 0.3, 0.6])
        for m in range(1 if menu in ("player", "table") else 0, n):
            if rng.random() < fill:
                s = rstack()
                if s:
                    setup.append({"m": m, "s": s})
        # inventory slots 36-40 not covered by a chest menu
        if menu in ("chest3", "chest6") and rng.random() < 0.5:
            for ix in range(36, 41):
                s = rstack()
                if s and rng.random() < 0.5:
                    setup.append({"i": ix, "s": s})
        cursor = rstack() if rng.random() < 0.5 else None
        creative = rng.random() < 0.2
        used = [e["m"] for e in setup if "m" in e]
        clicks = []
        k = rng.randint(1, 6)
        lo = 1 if menu in ("player", "table") else 0

        def pick_slot():
            if used and rng.random() < 0.6:
                return rng.choice(used)
            return rng.randrange(lo, n)

        for _ in range(k):
            r = rng.random()
            if r < 0.32:
                clicks.append([rng.choice([pick_slot(), pick_slot(), -999]), rng.choice([0, 1]), "PICKUP"])
            elif r < 0.44:
                clicks.append([pick_slot(), rng.choice([0, 1]), "QUICK_MOVE"])
            elif r < 0.54:
                clicks.append([pick_slot(), rng.choice([0, 1, 2, 3, 4, 5, 6, 7, 8, 40]), "SWAP"])
            elif r < 0.56:
                clicks.append([pick_slot(), rng.choice([2, 3, 9, 41]), rng.choice(["PICKUP", "QUICK_MOVE", "SWAP"])])
            elif r < 0.60:
                clicks.append([pick_slot(), 2, "CLONE"])
            elif r < 0.64:
                clicks.append([pick_slot(), rng.randint(-1, 4), "SELECT"])
            elif r < 0.68:
                clicks.append([pick_slot(), rng.choice([0, 1]), "THROW"])
            elif r < 0.76:
                clicks.append([pick_slot(), rng.choice([0, 0, 1]), "PICKUP_ALL"])
            else:
                typ = rng.choice([0, 1, 2])  # left, right, middle
                slots = [rng.randrange(lo, n) for _ in range(rng.randint(1, 5))]
                if used and rng.random() < 0.5:
                    slots[0] = rng.choice(used)
                clicks.append([-999, (typ << 2) | 0, "QUICK_CRAFT"])
                for sl in slots:
                    clicks.append([sl, (typ << 2) | 1, "QUICK_CRAFT"])
                clicks.append([-999, (typ << 2) | 2, "QUICK_CRAFT"])
        out.append(case(menu, setup, cursor, clicks, creative))
    # 3b. bundle focused sequences: bundles in slots / on the cursor, item selection, insert and extract clicks
    inner = [stk("dirt", 20), stk("dirt", 64), stk("ender_pearl", 5), stk("diamond_sword"), stk("egg", 16), stk("dirt", 3, custom_name={"text": "A"})]
    for _ in range(12000):
        menu = rng.choice(["player", "chest3", "table"])
        n = MENUS[menu][0]
        lo = 1 if menu in ("player", "table") else 0
        setup = []
        used = []
        for _ in range(rng.randint(1, 4)):
            sl = rng.randrange(lo, n)
            if rng.random() < .55:
                setup.append({"m": sl, "s": bundle(*rng.sample(inner, rng.randint(0, 3)), item=rng.choice(["bundle", "bundle", "red_bundle"]))})
            else:
                setup.append({"m": sl, "s": rng.choice([stk("dirt", rng.randint(1, 64)), stk("ender_pearl", rng.randint(1, 16)), stk("diamond_sword"), stk("white_shulker_box"), stk("dirt", 40), stk("egg", 8)])})
            used.append(sl)
        cursor = None
        r = rng.random()
        if r < .35:
            cursor = bundle(*rng.sample(inner, rng.randint(0, 3)))
        elif r < .7:
            cursor = rng.choice([stk("dirt", rng.randint(1, 64)), stk("ender_pearl", rng.randint(1, 16)), stk("diamond_sword"), stk("white_shulker_box"), stk("dirt", 40), stk("egg", 8)])
        clicks = []
        for _ in range(rng.randint(2, 8)):
            sl = rng.choice(used) if rng.random() < .8 else rng.randrange(lo, n)
            r = rng.random()
            if r < .4:
                clicks.append([sl, rng.choice([0, 1, 1]), "PICKUP"])
            elif r < .65:
                clicks.append([sl, rng.randint(-1, 3), "SELECT"])
            elif r < .75:
                clicks.append([sl, rng.choice([0, 1]), "QUICK_MOVE"])
            elif r < .85:
                clicks.append([sl, rng.choice([0, 8, 40]), "SWAP"])
            elif r < .92:
                clicks.append([sl, rng.choice([0, 1]), "THROW"])
            else:
                clicks.append([-999, rng.choice([0, 1]), "PICKUP"])
        out.append(case(menu, setup, cursor, clicks, rng.random() < .1))
    # 4. exhaustive small drags: cursor stack over 2-3 slots with pool contents
    for menu in ("player", "table", "chest3"):
        n = MENUS[menu][0]
        a, b, c = (9, 10, 11) if menu == "player" else (10, 11, 12) if menu == "table" else (0, 1, 2)
        for cur in POOL[1:]:
            for sa in POOL:
                for sb in (None, POOL[1], POOL[3], POOL[9], POOL[14]):
                    for typ in (0, 1, 2):
                        for creative in (False, True):
                            clicks = [[-999, typ << 2, "QUICK_CRAFT"]] + \
                                     [[x, (typ << 2) | 1, "QUICK_CRAFT"] for x in (a, b, c)] + \
                                     [[-999, (typ << 2) | 2, "QUICK_CRAFT"]]
                            out.append(case(menu, setup_of([(a, sa), (b, sb)]), cur, clicks, creative))
    # 5. drag over armor / offhand / crafting grid / result slot restrictions (player menu)
    for cur in POOL[1:]:
        for typ in (0, 1):
            clicks = [[-999, typ << 2, "QUICK_CRAFT"]] + \
                     [[x, (typ << 2) | 1, "QUICK_CRAFT"] for x in (0, 1, 5, 6, 7, 8, 45)] + \
                     [[-999, (typ << 2) | 2, "QUICK_CRAFT"]]
            out.append(case("player", [], cur, clicks))
    return out
