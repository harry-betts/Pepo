"""Anvil result computation (AnvilMenu.createResult) plus the take lifecycle (onTake/mayPickup/quickMoveStack/
setItemName/validateName/removed): repair, combine, enchant merge/conflicts, rename, cost cap, level deduction,
input consumption, random click/name sequences."""
import json
import random
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import lab  # noqa: E402

NAME = "anvil"
AREA = "pumpkin-inventory anvil result (AnvilMenu.createResult)"
ORACLE = "AnvilOracle"
PROBE = "anvil"


def universe():
    p = lab.LOCAL / "corpus" / "anvil_list.txt"
    p.parent.mkdir(parents=True, exist_ok=True)
    p.write_text('{"list":1}\n')
    return json.loads(lab.run_oracle(ORACLE, p))


def stk(item, count=1, dmg=None, rc=None, ench=None, stored=None, name=None):
    comps = {}
    if dmg is not None:
        comps["minecraft:damage"] = dmg
    if rc is not None:
        comps["minecraft:repair_cost"] = rc
    if ench:
        comps["minecraft:enchantments"] = dict(ench)
    if stored:
        comps["minecraft:stored_enchantments"] = dict(stored)
    if name is not None:
        comps["minecraft:custom_name"] = {"text": name}
    o = {"id": item, "count": count}
    if comps:
        o["components"] = comps
    return o


def case(a, b=None, name=None, creative=False, perm=False):
    o = {"in": a, "add": b, "name": name, "creative": creative}
    if perm:
        o["perm"] = 1
    return json.dumps(o, separators=(",", ":"), sort_keys=True)


def corpus():
    u = universe()
    yield from corpus_main(u)
    yield from corpus_take(u)
    yield from corpus_perm(u)


def corpus_main(u):
    rng = random.Random(0xA117)
    items = u["items"]
    maxd = u["max_damage"]
    repair = u["repair"]
    info = u["info"]
    ench = u["ench"]
    book = "minecraft:enchanted_book"

    def lvl(e):
        return rng.randint(1, info[e]["max"])

    # 1. every item alone: rename-only / nothing, with and without an existing custom name.
    for it in items:
        yield case(stk(it))
        yield case(stk(it), name="Renamed")
        yield case(stk(it, name="Old"), name="")
        yield case(stk(it, name="Old"), name="Old")
    # 2. material repair for every (item, material), several damage levels and material counts.
    for it, mats in repair.items():
        m = maxd[it]
        for mat in mats:
            for d in (1, m // 4, m // 4 + 1, m // 2, m - 1, m):
                for cnt in (1, 2, 5, 64):
                    yield case(stk(it, dmg=d), stk(mat, cnt))
            yield case(stk(it), stk(mat, 3))
            yield case(stk(it, dmg=m // 2, rc=7, ench=[(ench[0], 1)]), stk(mat, 4), name="Fixed")
    # 3. combining two damageable items of the same / different kind.
    dam = sorted(maxd)
    for it in dam:
        m = maxd[it]
        for _ in range(6):
            yield case(stk(it, dmg=rng.randint(0, m), rc=rng.choice([0, 1, 3, 7, 15, 31])),
                       stk(it, dmg=rng.randint(0, m), rc=rng.choice([0, 1, 3, 7, 15, 31])),
                       name=rng.choice([None, None, "N"]), creative=rng.random() < .2)
        other = rng.choice(dam)
        yield case(stk(it, dmg=1 if m > 1 else 0), stk(other, dmg=0))
    # 4. enchanting with books: every enchantment on every item it supports and on a few that do not.
    for e in ench:
        can = info[e]["can"]
        sample = can if len(can) <= 6 else rng.sample(can, 6)
        others = rng.sample(items, 4)
        for it in sample + others:
            for l in sorted({1, info[e]["max"], lvl(e)}):
                yield case(stk(it), stk(book, stored=[(e, l)]))
                yield case(stk(it), stk(book, stored=[(e, l)]), creative=True)
            # same enchantment on both (level equality bump, cap at max)
            l = lvl(e)
            yield case(stk(it, ench=[(e, l)]), stk(book, stored=[(e, l)]))
            yield case(stk(it, ench=[(e, info[e]["max"])]), stk(book, stored=[(e, info[e]["max"])]))
            # stacked item (count > 1) forces price 40
            if u["stack"][it] > 1:
                yield case(stk(it, 2), stk(book, stored=[(e, 1)]))
    # 5. conflicts between existing and added enchantments (book and item), exclusivity in both directions.
    for e in ench:
        for x in info[e]["excl"]:
            it = rng.choice(info[e]["can"] or items)
            yield case(stk(it, ench=[(x, lvl(x))]), stk(book, stored=[(e, lvl(e))]))
            yield case(stk(it, ench=[(x, lvl(x))]), stk(book, stored=[(e, lvl(e))]), creative=True)
            yield case(stk(it, ench=[(x, lvl(x))]), stk(it, ench=[(e, lvl(e))]))
            yield case(stk(book, stored=[(x, lvl(x))]), stk(book, stored=[(e, lvl(e))]))
    # 6. random combinations (the addition never holds two mutually exclusive enchantments: vanilla then
    # depends on identity-hash iteration order of its Holder map, see KNOWN_ISSUES).
    def compat_set(n):
        chosen = []
        for e in rng.sample(ench, len(ench)):
            if len(chosen) >= n:
                break
            if all(c not in info[e]["excl"] for c in chosen):
                chosen.append(e)
        return chosen
    def cnt_pre(b):
        return 2 if u["stack"][b] > 1 and rng.random() < .25 else 1

    for _ in range(6000):
        kind = rng.randrange(5)
        base = rng.choice(items if rng.random() < .3 else dam + ["minecraft:enchanted_book", "minecraft:book"])
        n1, n2 = rng.randint(0, 3), rng.randint(1, 3)
        cnt = cnt_pre(base)
        e1 = [(e, lvl(e)) for e in compat_set(n1)]
        e2 = [(e, lvl(e)) for e in compat_set(n2)]
        if cnt > 1:
            # stacked input: vanilla resets the price to 40 inside the per-enchantment loop, so a conflict
            # penalty (+1) is added before or after the reset depending on Holder-hash iteration order
            # (not reproducible). Keep the addition conflict-free against the input in that case.
            e2 = [x for x in e2 if all(x[0] not in info[y[0]]["excl"] for y in e1)]
            if not e2:
                continue
        rc1 = rng.choice([0, 0, 1, 3, 7, 15, 31, 63, 1000])
        rc2 = rng.choice([0, 0, 1, 3, 7, 15, 31, 63])
        if base == book:
            a = stk(base, 1, rc=rc1, stored=e1)
        else:
            a = stk(base, cnt, dmg=rng.randint(0, maxd[base]) if base in maxd and rng.random() < .6 else None,
                    rc=rc1, ench=e1)
        if kind == 0:
            b = stk(book, rc=rc2, stored=e2)
        elif kind == 1:
            b = stk(base, rc=rc2, ench=e2,
                    dmg=rng.randint(0, maxd[base]) if base in maxd and rng.random() < .6 else None)
        elif kind == 2:
            b = stk(base if base != book else rng.choice(items), rc=rc2, ench=e2)
        elif kind == 3 and base in repair:
            b = stk(rng.choice(repair[base]), rng.randint(1, 9), rc=rc2)
        else:
            b = stk(book, rc=rc2, stored=e2)
        yield case(a, b, name=rng.choice([None, None, "", "  ", "Name", "A b", "x" * 50]),
                   creative=rng.random() < .25)
    # 7. repair cost growth chains and the 40 cap (rc values around the boundary, both creative states).
    for rc in list(range(0, 70)) + [127, 255, 1000, 2**30 - 1, 2**30, 2**31 - 2, 2**31 - 1]:
        for creative in (False, True):
            yield case(stk("minecraft:diamond_sword", rc=rc), stk(book, stored=[("minecraft:sharpness", 1)]),
                       creative=creative)
            yield case(stk("minecraft:diamond_sword", rc=rc), name="Nm", creative=creative)
            yield case(stk("minecraft:diamond_sword", rc=rc, dmg=100), stk("minecraft:diamond", 2),
                       creative=creative)
            yield case(stk("minecraft:diamond_sword", rc=rc, dmg=100), stk("minecraft:diamond_sword", rc=rc),
                       name="Both", creative=creative)
    # 8. names: blank / whitespace / unicode / equal to the default item name.
    for nm in ["", " ", "\t", " ", "a", "Diamond Sword", "diamond sword", "é", " "]:
        yield case(stk("minecraft:diamond_sword"), name=nm)
        yield case(stk("minecraft:diamond_sword", name="X"), name=nm)
        yield case(stk("minecraft:stone"), name=nm)
    # 9. empty / missing slots.
    yield case(None, stk("minecraft:diamond"))
    yield case(None, None)
    yield case(None, None, name="x")
    # 10. component-type quirks: vanilla picks ENCHANTMENTS vs STORED_ENCHANTMENTS purely by item type, and the
    # "using a book" test is "has STORED_ENCHANTMENTS" (even empty), so cross-wired stacks must agree too.
    sw, bk = "minecraft:diamond_sword", book
    e1, e2 = [("minecraft:sharpness", 2)], [("minecraft:unbreaking", 3)]
    for a, b in [
        (stk(bk, ench=e1), stk(bk, stored=e2)), (stk(bk, stored=e1), stk(bk, ench=e2)),
        (stk(bk, ench=e1), stk(bk, ench=e2)), (stk(sw, stored=e1), stk(bk, stored=e2)),
        (stk(sw, stored=e1), stk(sw, stored=e2)), (stk(sw, ench=e1), stk(sw, stored=e2)),
        (stk(sw), stk(sw, stored=[])), (stk(sw), stk(bk, ench=e2)), (stk(sw, dmg=50), stk(sw, stored=e2)),
        (stk(bk), stk(bk)), (stk(bk), stk(sw, ench=e2)), (stk(bk, stored=e1), stk(sw, ench=e2)),
        (stk(sw, ench=e1), stk(sw, ench=e1)), (stk(bk, stored=e1), stk(bk, stored=e1)),
    ]:
        for creative in (False, True):
            yield case(a, b, creative=creative)
            yield case(a, b, name="Q", creative=creative)


# ---------------------------------------------------------------------------------------------------------------
# Take lifecycle (AnvilMenu.onTake / mayPickup / ItemCombinerMenu.quickMoveStack / setItemName / validateName).
# Not compared (explicit exclusions, see AREA_CATALOG ITEM-11): the 12% anvil block damage roll and the use sound/
# level event (player.getRandom() draw and world block state, not reachable without a level).
def take_case(a, b, level, creative, ops, inv=None):
    return json.dumps({"in": a, "add": b, "level": level, "creative": creative, "ops": ops, "inv": inv or {}},
                      separators=(",", ":"), sort_keys=True)


NAMES = ["", " ", "A", "Foo", "x" * 50, "x" * 51, "\u00a7aGreen", "a\u00a7b", "\u00e9" * 50, "\U0001F600" * 25,
         "\U0001F600" * 26, "\U0001F600" * 25 + "a", "\u0085", "\u00a0", "\u2007", "\u202f", "\u3000", "\u180e",
         "a\nb", "\u007f", "tab\t", "  lead", "trail  ", "Diamond Sword", "diamond_sword", "\u001cx", "\u0000",
         "\u00a7", "\ud7ff", "\u2028"]


def corpus_take(u):
    rng = random.Random(0x7A4E)
    maxd, repair, info, ench, items = u["max_damage"], u["repair"], u["info"], u["ench"], u["items"]
    book = "minecraft:enchanted_book"
    sw = "minecraft:diamond_sword"
    stackable = [i for i in u["storable"] if u["stack"][i] > 1]
    full = {str(i): stk("minecraft:stick", 64) for i in range(36)}
    half = {str(i): stk("minecraft:stick", 64) for i in range(0, 36, 2)}
    sharp = stk(book, stored=[("minecraft:sharpness", 3)])
    scenarios = [
        (stk(sw), None, [("name", "Excalibur")]),
        (stk(sw, name="Old"), None, [("name", "")]),
        (stk("minecraft:iron_sword", dmg=100), stk("minecraft:iron_ingot", 5), []),
        (stk("minecraft:iron_sword", dmg=200), stk("minecraft:iron_ingot", 3), []),
        (stk("minecraft:iron_sword", dmg=200), stk("minecraft:iron_ingot", 64), [("name", "Fixed")]),
        (stk(sw, dmg=500, rc=3), stk(sw, dmg=300, rc=1), []),
        (stk(sw), sharp, []),
        (stk(sw, ench=[("minecraft:unbreaking", 2)], rc=7), stk(sw, ench=[("minecraft:sharpness", 4)], rc=3), [("name", "Both")]),
        (stk(book, stored=[("minecraft:sharpness", 2)]), stk(book, stored=[("minecraft:sharpness", 2)]), []),
        (stk(sw, rc=31), sharp, []),
        (stk("minecraft:bow", dmg=10), stk("minecraft:string", 2), []),
        (stk(sw, dmg=1), stk("minecraft:diamond", 1), []),
    ]
    if stackable:
        scenarios.append((stk(stackable[0], 2), stk(book, stored=[("minecraft:unbreaking", 1)]), []))
        scenarios.append((stk(stackable[0], 3), None, [("name", "Stack")]))
    n = 0
    for a, b, pre in scenarios:
        for creative in (False, True):
            for lvl in range(0, 46):
                for ops in ([("click", 2, 0, "PICKUP")], [("click", 2, 0, "QUICK_MOVE")]):
                    yield take_case(a, b, lvl, creative, pre + list(ops))
            for lvl in (0, 1, 3, 7, 15, 39, 60):
                for ops in [
                    [("click", 2, 0, "PICKUP"), ("click", 2, 0, "PICKUP")],
                    [("click", 2, 0, "QUICK_MOVE"), ("click", 2, 0, "QUICK_MOVE")],
                    [("click", 2, 0, "PICKUP"), ("close",)], [("click", 2, 1, "PICKUP")],
                    [("click", 2, 0, "SWAP")], [("click", 2, 3, "SWAP")], [("click", 2, 0, "THROW")],
                    [("click", 2, 1, "THROW")], [("click", 2, 0, "PICKUP_ALL")], [("click", 2, 0, "CLONE")],
                    [("close",)], [("click", 0, 0, "QUICK_MOVE")], [("click", 1, 0, "QUICK_MOVE")],
                    [("click", 0, 0, "PICKUP"), ("click", 3, 0, "PICKUP")], [("click", 1, 1, "PICKUP"), ("close",)],
                    [("carry", stk("minecraft:stick", 3)), ("click", 2, 0, "PICKUP")],
                    [("carry", stk("minecraft:diamond_sword")), ("click", 2, 0, "PICKUP")],
                    [("click", 2, 0, "QUICK_MOVE"), ("click", 3, 0, "QUICK_MOVE"), ("click", 4, 0, "QUICK_MOVE")],
                ]:
                    for inv in (None, full, half):
                        yield take_case(a, b, lvl, creative, pre + list(ops), inv)
    # name validation and set-name flow on every kind of input
    for nm in NAMES:
        for a, b in [(stk(sw), None), (stk(sw, name="Foo"), None), (stk("minecraft:stone"), None),
                     (stk(sw, dmg=10), stk("minecraft:diamond", 1)), (stk(sw), sharp)]:
            for creative in (False, True):
                yield take_case(a, b, 30, creative, [("name", nm)])
                yield take_case(a, b, 30, creative, [("name", nm), ("name", nm)])
                yield take_case(a, b, 30, creative, [("name", nm), ("click", 2, 0, "PICKUP")])
                yield take_case(a, b, 30, creative, [("name", "Zed"), ("name", nm), ("click", 2, 0, "QUICK_MOVE")])
    # random sequences
    def rstack():
        r = rng.random()
        if r < .25:
            it = rng.choice(list(maxd))
            return stk(it, 1, dmg=rng.randint(0, maxd[it]), rc=rng.choice([0, 0, 1, 3, 7, 15]),
                       ench=[(e, 1 + rng.randrange(info[e]["max"])) for e in rng.sample(ench, rng.randint(0, 2))
                             if True][:1] if rng.random() < .3 else None)
        if r < .45:
            return stk(book, stored=[(e, rng.randint(1, info[e]["max"])) for e in rng.sample(ench, 1)])
        if r < .6:
            it = rng.choice(list(repair))
            return stk(rng.choice(repair[it]), rng.randint(1, 64))
        if r < .7 and stackable:
            it = rng.choice(stackable)
            return stk(it, min(u["stack"][it], rng.randint(1, 3)))
        if r < .8:
            it = rng.choice(items)
            return stk(it, min(u["stack"][it], rng.randint(1, 4)), name=rng.choice([None, "Nm"]))
        return stk("minecraft:diamond", rng.randint(1, 64))
    for _ in range(12000):
        a = rstack() if rng.random() < .9 else None
        b = rstack() if rng.random() < .75 else None
        ops = []
        for _ in range(rng.randint(1, 6)):
            r = rng.random()
            if r < .2:
                ops.append(("name", rng.choice(NAMES)))
            elif r < .4:
                ops.append(("click", 2, rng.randint(0, 1), rng.choice(["PICKUP", "QUICK_MOVE", "QUICK_MOVE", "PICKUP"])))
            elif r < .5:
                ops.append(("click", rng.randint(0, 38), 0, "QUICK_MOVE"))
            elif r < .6:
                ops.append(("click", rng.randint(0, 38), rng.randint(0, 1), "PICKUP"))
            elif r < .65:
                ops.append(("click", rng.randint(0, 38), rng.choice([0, 1, 2, 8, 40]), "SWAP"))
            elif r < .7:
                ops.append(("click", rng.randint(0, 38), rng.randint(0, 1), rng.choice(["THROW", "PICKUP_ALL", "CLONE"])))
            elif r < .8:
                ops.append(("put", rng.randint(0, 1), rstack() if rng.random() < .8 else None))
            elif r < .85:
                ops.append(("carry", rstack() if rng.random() < .7 else None))
            elif r < .9:
                ops.append(("close",))
                break
            else:
                ops.append(("click", rng.randint(0, 38), 0, "QUICK_MOVE"))
        inv = {str(rng.randrange(36)): rstack() for _ in range(rng.choice([0, 0, 2, 36]))}
        yield take_case(a, b, rng.choice([0, 1, 2, 5, 10, 20, 30, 39, 40, 100]), rng.random() < .25, ops, inv)


def corpus_perm(u):
    """Order-dependent cases (KNOWN_ISSUES #20): vanilla iterates the addition's Holder map in identity-hash order.
    A `perm` case makes the oracle run vanilla's createResult under EVERY iteration order of the addition (forced
    through a substituted fastutil map) and print the sorted set of distinct outcomes; the probe does the same with
    every stored order of Pumpkin's addition. Equal sets prove the per-order logic matches vanilla for all orders,
    so Pumpkin's single (stored-order) result is always one of the outcomes a vanilla JVM can produce. Which one
    vanilla produces on a given JVM run is identity-hash luck (documented exclusion)."""
    rng = random.Random(0x0DE7)
    items, maxd, info, ench = u["items"], u["max_damage"], u["info"], u["ench"]
    book = "minecraft:enchanted_book"
    dam = sorted(maxd)
    pairs = [(e, x) for e in ench for x in info[e]["excl"] if e < x]

    def lvl(e):
        return rng.randint(1, info[e]["max"])

    def mk_add(kind, es, rc):
        if kind == 0:
            return stk(book, rc=rc, stored=es)
        return stk(rng.choice(items) if kind == 2 else base_item, rc=rc, ench=es)

    # 1. every mutually exclusive pair in one addition, with and without a third compatible enchantment, against
    # an empty / compatible / conflicting input, stacked and single, creative and not.
    for e, x in pairs:
        can = info[e]["can"] or items
        for it in rng.sample(can, min(3, len(can))) + [book]:
            third = [c for c in rng.sample(ench, len(ench))
                     if c not in (e, x) and c not in info[e]["excl"] and c not in info[x]["excl"]][:1]
            for ae in ([(e, lvl(e)), (x, lvl(x))], [(e, lvl(e)), (x, lvl(x))] + [(t, lvl(t)) for t in third]):
                for cnt in (1, 2):
                    if cnt > 1 and (it == book or u["stack"][it] == 1):
                        continue
                    for inp in ([], [(e, lvl(e))], [(x, lvl(x))], [(third[0], lvl(third[0]))] if third else []):
                        if it == book:
                            a = stk(book, stored=inp)
                        else:
                            a = stk(it, cnt, ench=inp)
                        for creative in (False, True):
                            yield case(a, stk(book, stored=ae), creative=creative, perm=True)
    # 2. stacked input whose addition mixes compatible and conflicting enchantments (the price reset to 40 inside
    # the loop makes the +1 conflict penalty order dependent).
    n = 0
    while n < 3000:
        it = rng.choice([i for i in u["storable"] if u["stack"][i] > 1] or items)
        e1 = [(e, lvl(e)) for e in rng.sample(ench, rng.randint(1, 3))]
        e1 = [x for i, x in enumerate(e1) if all(x[0] not in info[y[0]]["excl"] for y in e1[:i])]
        e2 = [(e, lvl(e)) for e in rng.sample(ench, rng.randint(2, 4))]
        if len({x[0] for x in e2}) != len(e2):
            continue
        a = stk(it, rng.choice([2, 2, 3, 64 if u["stack"][it] >= 64 else 2]), ench=e1,
                rc=rng.choice([0, 0, 1, 3, 7]))
        kind = rng.randrange(3)
        b = stk(book, rc=rng.choice([0, 1, 3]), stored=e2) if kind != 1 else stk(it, rc=rng.choice([0, 1]), ench=e2)
        yield case(a, b, name=rng.choice([None, None, "N"]), creative=rng.random() < .25, perm=True)
        n += 1
    # 3. random additions of 2-5 arbitrary (possibly exclusive) enchantments on arbitrary inputs.
    n = 0
    while n < 4000:
        k = rng.randint(2, 5)
        e2 = [(e, lvl(e)) for e in rng.sample(ench, k)]
        base_item = rng.choice(dam + [book, "minecraft:book"])
        cnt = 2 if base_item not in (book,) and u["stack"][base_item] > 1 and rng.random() < .3 else 1
        e1 = [(e, lvl(e)) for e in rng.sample(ench, rng.randint(0, 3))]
        if base_item == book:
            a = stk(book, stored=e1, rc=rng.choice([0, 1, 7]))
        else:
            a = stk(base_item, cnt, ench=e1, rc=rng.choice([0, 0, 1, 3, 7, 15]),
                    dmg=rng.randint(0, maxd[base_item]) if base_item in maxd and rng.random() < .5 else None)
        kind = rng.randrange(3)
        b = mk_add(kind, e2, rng.choice([0, 0, 1, 3]))
        yield case(a, b, name=rng.choice([None, None, "N"]), creative=rng.random() < .25, perm=True)
        n += 1
