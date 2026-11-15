"""Anvil result computation (AnvilMenu.createResult): repair, combine, enchant merge/conflicts, rename, cost cap."""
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


def case(a, b=None, name=None, creative=False):
    return json.dumps({"in": a, "add": b, "name": name, "creative": creative},
                      separators=(",", ":"), sort_keys=True)


def corpus():
    u = universe()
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
