"""Villager / wandering trader trade MENU: vanilla MerchantMenu (MerchantContainer.updateSellItem with
MerchantOffers.getRecipeFor / MerchantOffer.satisfiedBy / getCostA price arithmetic, MerchantResultSlot mayPickup/onTake,
tryMoveItems + setSelectionHint trade selection, quickMoveStack, removed, canTakeItemForPickAll) driven through
AbstractContainerMenu.clicked against the Pumpkin MerchantScreenHandler. Same ClickOracle / `clicks` probe machinery.

The merchant is a stub on both sides: it records the notifyTrade calls (offer index, shouldRewardExp, whether the trade
levels the villager up per VillagerData.canLevelUp / getMaxXpPerLevel), the villager xp, the last notifyTradeUpdated
argument and whether the trading player was cleared on close. Result `x`: trades, vxp, uses, tp, tu + crafted /
traded_with_villager stats ("st").
Case extras: "offers" (cost a/b, result, uses, max, xp, price multiplier, special price, demand, reward flag), "level"
(villager level), "vxp" (villager xp). Click kinds besides the standard ones: ["i", 0, "TRADE"] = the select trade packet
(setSelectionHint + tryMoveItems).
Not compared (documented exclusions): the villager/trader sounds (notifyTradeUpdated is only compared by its last argument,
the number of intermediate recomputes differs), the random xp orb amount (3 + nextInt(4)), world side effects of
Villager.rewardTradeXp (orb spawn, career increase) which belong to the villager entity; the result slot is derived state
(it is never a valid setup fixture: updateSellItem owns it)."""
import json
import random
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
sys.path.insert(0, str(Path(__file__).resolve().parent))
import lab  # noqa: E402
import clicks  # noqa: E402
from clicks import stk  # noqa: E402

NAME = "merchant_menu"
AREA = "pumpkin-inventory merchant menu (MerchantMenu / MerchantContainer / MerchantOffer / MerchantResultSlot)"
ORACLE = "ClickOracle"
PROBE = "clicks"


def e(**kw):
    return {"minecraft:" + k: v for k, v in kw.items()}


def offer(a, r, b=None, uses=0, mx=7, xp=1, pm=0.05, sp=0, dem=0, rew=True):
    return {"a": a, "b": b, "r": r, "uses": uses, "max": mx, "xp": xp, "pm": pm, "sp": sp, "dem": dem, "rew": rew}


EM = lambda n=1: stk("emerald", n)
BOOK_A = stk("enchanted_book", 1, stored_enchantments=e(mending=1))
OFFERS = [
    offer(EM(1), stk("bread", 6)),
    offer(EM(3), stk("iron_sword", 1, damage=5, enchantments=e(sharpness=2)), xp=5, pm=0.2),
    offer(stk("paper", 24), EM(1), mx=16, xp=2),
    offer(EM(5), stk("enchanted_book", 1, stored_enchantments=e(sharpness=3)), b=stk("book"), xp=10, pm=0.2),
    offer(stk("wheat", 20), EM(1), mx=16, xp=2, dem=3),
    offer(EM(8), stk("diamond_pickaxe", 1, enchantments=e(efficiency=3)), b=stk("diamond", 2), mx=3, xp=15, pm=0.05, sp=-2),
    offer(EM(1), stk("arrow", 16), uses=7, mx=7),           # out of stock
    offer(EM(1), stk("arrow", 16), uses=3, mx=7),           # same cost, in stock
    offer(stk("coal", 15), EM(1), mx=16, xp=2, pm=0.05, dem=-5),
    offer(EM(40), stk("dirt", 64), pm=0.2, dem=4),          # cost count clamps at the max stack size 64
    offer(EM(64), stk("dirt", 3), pm=0.0, sp=30),
    offer(EM(2), stk("iron_ingot", 5), sp=-10, rew=False),  # discount clamps at 1
    offer(BOOK_A, EM(2), mx=12),                            # cost with a component predicate
    offer(stk("iron_sword", 1, damage=0), EM(1)),           # cost with damage component
    offer(stk("stick", 3), EM(1), b=stk("stick", 5), xp=1),  # same item in both costs
    offer(stk("ender_pearl", 4), stk("snowball", 16), pm=0.5, dem=12),  # 16-stack cost, big demand
    offer(EM(1), stk("cooked_beef", 6), mx=0),              # max_uses 0: always out of stock
    offer(EM(2), stk("golden_apple", 1), xp=0, rew=False, uses=1, mx=2),
    offer(stk("dirt", 10, custom_name={"text": "N"}), stk("coal", 2)),
    offer(EM(1), stk("compass"), b=stk("redstone", 4), pm=0.3, dem=7, sp=3),
]
MISC = [stk(i, n) for i, n in [("emerald", 1), ("emerald", 3), ("emerald", 5), ("emerald", 16), ("emerald", 64), ("paper", 24), ("paper", 30),
        ("wheat", 20), ("coal", 15), ("diamond", 2), ("diamond", 5), ("book", 1), ("book", 3), ("stick", 5), ("stick", 8), ("stick", 12),
        ("redstone", 4), ("iron_ingot", 4), ("dirt", 10), ("dirt", 64), ("ender_pearl", 16), ("ender_pearl", 4), ("bread", 6), ("arrow", 16)]]
MISC += [stk("enchanted_book", 1, stored_enchantments=e(mending=1)), stk("enchanted_book", 3, stored_enchantments=e(mending=1)),
         stk("enchanted_book", 1, stored_enchantments=e(mending=2)), stk("enchanted_book", 1),
         stk("enchanted_book", 2, stored_enchantments=e(mending=1), custom_name={"text": "x"}),
         stk("iron_sword", 1), stk("iron_sword", 1, damage=7), stk("dirt", 10, custom_name={"text": "N"}), stk("dirt", 12, custom_name={"text": "M"}),
         stk("emerald", 9, custom_name={"text": "extra"}), stk("emerald", 70, max_stack_size=99), stk("emerald", 1, max_stack_size=1),
         stk("diamond", 3, damage=0), stk("stick", 5, custom_name={"text": "q"})]
INV = list(MISC)


def sl(m, s):
    return {"m": m, "s": s}


def isl(i, s):
    return {"i": i, "s": s}


MAXSTACK = {"ender_pearl": 16, "snowball": 16, "iron_sword": 1, "enchanted_book": 1, "diamond_pickaxe": 1}


def fit(s):
    """Stack counts stay within the item's maximum: vanilla clamps only some setters (MerchantContainer.setItem), Pumpkin's
    inventories none (not reachable through clicks; see KNOWN_ISSUES)."""
    if s is None:
        return None
    mx = (s.get("components") or {}).get("minecraft:max_stack_size") or MAXSTACK.get(s["id"][10:], 64)
    return dict(s, count=min(s["count"], mx)) if s["count"] > mx else s


def case(offers, setup, cursor, clicks_, creative=False, level=1, vxp=0):
    setup = [dict(e, s=fit(e["s"])) for e in setup]
    cursor = fit(cursor)
    return json.dumps({"menu": "merchant", "creative": creative, "setup": setup, "cursor": cursor, "clicks": clicks_, "offers": offers,
                       "level": level, "vxp": vxp}, separators=(",", ":"), sort_keys=True)


def costs_of(o):
    out = [o["a"]]
    if o["b"]:
        out.append(o["b"])
    return out


def variants(c, rng):
    """Payment stacks around a cost: exact, one short, one more, extra component, other component, 64 stack."""
    n = c["count"]
    comps = c.get("components")
    yield dict(c)
    if n > 1:
        yield dict(c, count=n - 1)
    yield dict(c, count=n + 1)
    yield dict(c, count=min(64, n * 2))
    yield dict(c, count=64)
    yield dict(c, components=dict(comps or {}, **e(custom_name={"text": "extra"})))
    yield dict(c, components=dict(comps or {}, **e(repair_cost=3)))
    if comps:
        yield {k: v for k, v in c.items() if k != "components"}


def pick_offers(rng, n=None):
    return [rng.choice(OFFERS) for _ in range(n or rng.randint(1, 4))]


def corpus():
    rng = random.Random(0x7E4C)
    out = []
    # 1. every offer alone, payment variants in slot 0/1 (and swapped), then a result click of each kind
    for i, o in enumerate(OFFERS):
        cs = costs_of(o)
        for va in variants(cs[0], rng):
            for vb in (list(variants(cs[1], rng)) if len(cs) > 1 else [None, stk("stick", 2), stk("emerald", 3)]):
                for swap in (False, True):
                    a, b = (vb, va) if swap else (va, vb)
                    setup = [sl(0, a)] if a else []
                    if b:
                        setup.append(sl(1, b))
                    for kind in ([2, 0, "PICKUP"], [2, 1, "PICKUP"], [2, 0, "QUICK_MOVE"], [2, 0, "PICKUP_ALL"], [2, 0, "THROW"], [2, 1, "SWAP"]):
                        out.append(case([o], setup, None, [kind], level=rng.choice([1, 2, 5])))
    # 2. offers lists (2-5 offers, hint index), each result via PICKUP / QUICK_MOVE, payments drawn from MISC
    for _ in range(9000):
        offers = pick_offers(rng, rng.randint(2, 5))
        pay = rng.choice(offers)
        cs = costs_of(pay)
        setup = []
        pa, pb = rng.choice(list(variants(cs[0], rng))), None
        if len(cs) > 1:
            pb = rng.choice(list(variants(cs[1], rng)))
        elif rng.random() < .15:
            pb = rng.choice(MISC)
        if rng.random() < .3:
            pa, pb = pb, pa
        if pa:
            setup.append(sl(0, pa))
        if pb:
            setup.append(sl(1, pb))
        cl = []
        if rng.random() < .6:
            cl.append([rng.randrange(-1, len(offers) + 2), 0, "TRADE"])
        for _ in range(rng.randint(1, 3)):
            cl.append([2, rng.choice([0, 1]), rng.choice(["PICKUP", "QUICK_MOVE", "PICKUP", "QUICK_MOVE", "PICKUP_ALL", "THROW"])])
            if rng.random() < .3:
                cl.append([rng.randrange(3, 39), rng.choice([0, 1]), "PICKUP"])
        out.append(case(offers, setup, rng.choice([None, None, rng.choice(MISC)]), cl, level=rng.randint(0, 6), vxp=rng.choice([0, 5, 9, 10, 69, 70, 149, 150, 249, 250])))
    # 3. trade selection: payment items in the player inventory (+ leftovers in the payment slots), every index
    for o in OFFERS:
        cs = costs_of(o)
        for idx in range(-1, 4):
            for variant in range(14):
                offers = [OFFERS[(OFFERS.index(o) + k) % len(OFFERS)] for k in range(3)]
                if variant % 2 == 0:
                    offers[idx % 3 if idx >= 0 else 0] = o
                pa = list(variants(cs[0], rng))
                setup = [isl(rng.choice([0, 1, 8, 9, 20, 35]), rng.choice(pa))]
                if len(cs) > 1 or rng.random() < .3:
                    setup.append(isl(rng.choice([2, 3, 7, 10, 30]), rng.choice(list(variants(cs[-1], rng)))))
                for _ in range(rng.randint(0, 4)):
                    setup.append(isl(rng.randrange(0, 36), rng.choice(MISC)))
                if variant >= 7:
                    # leftover payments: moved back first (partially when the inventory is full)
                    if rng.random() < .7:
                        setup.append(sl(0, rng.choice(MISC)))
                    if rng.random() < .5:
                        setup.append(sl(1, rng.choice(MISC)))
                if variant == 13:
                    for s in range(36):
                        setup.append(isl(s, rng.choice(MISC)))
                cl = [[idx, 0, "TRADE"]]
                if rng.random() < .6:
                    cl.append([2, rng.choice([0, 1]), rng.choice(["PICKUP", "QUICK_MOVE"])])
                if rng.random() < .3:
                    cl.append([rng.choice([0, 1]), 0, rng.choice(["PICKUP", "QUICK_MOVE"])])
                out.append(case(offers, setup, None, cl, level=rng.randint(1, 5)))
    # 4. full-inventory quick-move of the result (partial inserts), close with payments, cursor on close
    for _ in range(2500):
        o = rng.choice(OFFERS)
        cs = costs_of(o)
        setup = [sl(0, dict(cs[0], count=rng.choice([cs[0]["count"], 64, 2 * cs[0]["count"]])))]
        if len(cs) > 1:
            setup.append(sl(1, dict(cs[1], count=rng.choice([cs[1]["count"], 64]))))
        filler = rng.choice([stk("cobblestone", 64), stk("dirt", 63), dict(o["r"], count=min(o["r"]["count"], 64)), dict(o["r"], count=1)])
        for s in range(rng.choice([36, 36, 30, 20])):
            if rng.random() < .8:
                setup.append(isl(s, dict(filler)))
        cl = [[2, 0, "QUICK_MOVE"]]
        for _ in range(rng.randint(0, 2)):
            cl.append([rng.choice([2, 0, 1, 3, 20, 38]), rng.choice([0, 1]), rng.choice(["QUICK_MOVE", "PICKUP", "THROW"])])
        if rng.random() < .5:
            cl.append([0, 0, "CLOSE"])
        out.append(case([o], setup, rng.choice([None, None, rng.choice(MISC)]), cl, level=rng.randint(1, 5)))
    # 5. random click sequences of 1-6 over every slot kind
    for _ in range(40000):
        offers = pick_offers(rng)
        setup = []
        pay = rng.choice(offers)
        cs = costs_of(pay)
        r = rng.random()
        if r < .8:
            setup.append(sl(0, rng.choice(list(variants(cs[0], rng)))))
        if (r < .6 and len(cs) > 1) or rng.random() < .15:
            setup.append(sl(1, rng.choice(list(variants(cs[-1], rng)))))
        for _ in range(rng.randint(0, 8)):
            setup.append(isl(rng.randrange(0, 36), rng.choice(INV)))
        cursor = rng.choice(MISC + [pay["a"]]) if rng.random() < .35 else None
        cl = []
        used = [s["m"] for s in setup if "m" in s] or [0]
        for _ in range(rng.randint(1, 6)):
            r = rng.random()
            slot = rng.choice([0, 1, 2, 2, 2, rng.choice(used), rng.randrange(0, 39)])
            if r < .3:
                cl.append([rng.choice([slot, -999]), rng.choice([0, 1]), "PICKUP"])
            elif r < .5:
                cl.append([slot, rng.choice([0, 1]), "QUICK_MOVE"])
            elif r < .58:
                cl.append([slot, rng.choice([0, 1, 8, 40]), "SWAP"])
            elif r < .63:
                cl.append([slot, rng.choice([0, 1]), "THROW"])
            elif r < .69:
                cl.append([slot, rng.choice([0, 1]), "PICKUP_ALL"])
            elif r < .72:
                cl.append([slot, 2, "CLONE"])
            elif r < .86:
                cl.append([rng.randrange(-2, len(offers) + 2), 0, "TRADE"])
            elif r < .92:
                typ = rng.choice([0, 1, 2])
                cl.append([-999, typ << 2, "QUICK_CRAFT"])
                for x in [rng.choice([0, 1, 2, rng.randrange(0, 39)]) for _ in range(rng.randint(1, 4))]:
                    cl.append([x, (typ << 2) | 1, "QUICK_CRAFT"])
                cl.append([-999, (typ << 2) | 2, "QUICK_CRAFT"])
            else:
                cl.append([slot, rng.choice([0, 1]), "PICKUP"])
        if rng.random() < .1:
            cl.append([0, 0, "CLOSE"])
        out.append(case(offers, setup, cursor, cl, rng.random() < .12, level=rng.randint(0, 6), vxp=rng.choice([0, 3, 9, 10, 69, 70, 149, 150, 249, 250, 1000])))
    return out
