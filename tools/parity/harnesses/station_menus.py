"""Stonecutter / loom / smithing MENUS: slot rules (mayPlace), quick move from every slot, button selection, selected-recipe reset,
result take (input consumption, take sound, stats, level events), close handling, banner output (layers, 6-layer cap).

Same click machinery as the `clicks` harness (ClickOracle / clicks.rs: vanilla AbstractContainerMenu.clicked on the real
StonecutterMenu / LoomMenu / SmithingMenu vs the Pumpkin screen handlers). Extra ops: ["BUTTON": id], ["CLOSE"], ["TICK": n].
The result also carries `x`: selected index, offered list (stonecutter) / selectable patterns (loom) / recipe error flag
(smithing), the level sound / event log and the crafted-stat log.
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

NAME = "station_menus"
AREA = "pumpkin-inventory stonecutter / loom / smithing menus (clickMenuButton, slotsChanged, onTake, quickMoveStack, mayPlace)"
ORACLE = "ClickOracle"
PROBE = "clicks"



_STACK = {}


def stk(item, count=1, **comps):
    """Stack with the count clamped to the item's maximum stack size (the ItemStack codec does the same on the vanilla side)."""
    global _STACK
    if not _STACK:
        _STACK = anvil.universe()["stack"]
    item = item.removeprefix("minecraft:")
    count = min(count, _STACK.get("minecraft:" + item, 64))
    return clicks.stk(item, count, **comps)


COLORS = ["white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan", "purple",
          "blue", "brown", "green", "red", "black"]
PATTERNS_FREE = ["square_bottom_left", "stripe_bottom", "cross", "circle", "border", "gradient_up", "half_vertical",
                 "triangle_top", "rhombus", "small_stripes"]
PATTERN_ITEMS = ["flower", "creeper", "skull", "mojang", "globe", "piglin", "flow", "guster", "field_masoned",
                 "bordure_indented"]
# layout: (kind, inputs, result, inventory start, hotbar start, end)
LAYOUT = {
    "stonecutter": ([0], 1, 2, 29, 38),
    "loom": ([0, 1, 2], 3, 4, 31, 40),
    "smithing": ([0, 1, 2], 3, 4, 31, 40),
}


def case(menu, setup, cursor, clicks_, creative=False, custom=False):
    """`custom`: the level also holds data pack style recipes (StationFixtures.customRecipes / clicks.rs CustomRecipes): 1 = acme:zz_* (after every built-in), 2 = ids interleaved with / replacing built-ins."""
    c = {"menu": menu, "creative": creative, "setup": setup, "cursor": cursor, "clicks": clicks_}
    if custom:
        c["custom"] = 2 if custom == 2 else 1
    return json.dumps(c, separators=(",", ":"), sort_keys=True)


def S(pairs):
    return [{"m": m, "s": s} for m, s in pairs if s is not None]


def banner(color="white", layers=0, count=1):
    comps = {}
    if layers:
        comps["banner_patterns"] = [{"pattern": "minecraft:" + PATTERNS_FREE[i % len(PATTERNS_FREE)],
                                     "color": COLORS[(i * 5 + 3) % 16]} for i in range(layers)]
    return stk(color + "_banner", count, **comps)


def dye(color, count=1):
    return stk(color + "_dye", count)


def pick(slot, button=0):
    return [slot, button, "PICKUP"]


def quick(slot):
    return [slot, 0, "QUICK_MOVE"]


def button(i):
    return [i, 0, "BUTTON"]


CLOSE = [0, 0, "CLOSE"]


def tick(n=1):
    return [n, 0, "TICK"]


def items_universe():
    return anvil.universe()["items"]


def stonecutter_items():
    """Items with at least one stonecutting recipe (and the offered list length), via the vanilla oracle."""
    all_items = json.loads(lab.run_oracle("StonecutterOracle", _write("stonecutter_list.txt", "list\n")))
    path = _write("stonecutter_all.txt", "\n".join(all_items) + "\n")
    lines = lab.run_oracle("StonecutterOracle", path).splitlines()
    out = []
    for it, ln in zip(all_items, lines):
        offered = json.loads(ln)
        if offered:
            out.append((it, len(offered), offered))
    return out


def _write(name, text):
    p = lab.LOCAL / "corpus" / name
    p.parent.mkdir(parents=True, exist_ok=True)
    p.write_text(text)
    return p


def smithing_universe():
    path = _write("smithing_list2.txt", "list\n")
    return json.loads(lab.run_oracle("SmithingOracle", path))


# ---------------------------------------------------------------------------------------------------------------------
def generic_sweeps(menu, items):
    """mayPlace per input/result slot, quick move from inventory/hotbar for every item, quick move out of every slot."""
    ins, res, inv0, hot0, end = LAYOUT[menu]
    for it in items:
        s = stk(it)
        for slot in ins + [res]:
            yield case(menu, [], s, [pick(slot)])
        yield case(menu, S([(inv0 + 3, s)]), None, [quick(inv0 + 3)])
        yield case(menu, S([(hot0 + 2, s)]), None, [quick(hot0 + 2)])


def every_slot_quick_move(menu, items):
    """Shift-click from every slot of the menu (inputs, inventory rows, hotbar) for representative items, with other inputs empty/filled."""
    ins, res, inv0, hot0, end = LAYOUT[menu]
    reps = {
        "stonecutter": [stk("stone", 5), stk("dirt", 64), stk("oak_planks", 2), stk("diamond_sword")],
        "loom": [banner("red"), banner("blue", 6, 3), dye("green", 9), stk("flower_banner_pattern"), stk("stick", 3), stk("dirt", 64)],
        "smithing": [stk("netherite_upgrade_smithing_template", 3), stk("diamond_sword"), stk("netherite_ingot", 4), stk("dirt", 64),
                     stk("sentry_armor_trim_smithing_template"), stk("iron_chestplate"), stk("amethyst_shard", 9)],
    }[menu]
    fill = {
        "stonecutter": [[], [(0, stk("stone", 2))], [(0, stk("cobblestone", 60))]],
        "loom": [[], [(0, banner("white"))], [(0, banner("white")), (1, dye("red"))], [(1, dye("green", 60)), (2, stk("flower_banner_pattern"))]],
        "smithing": [[], [(0, stk("netherite_upgrade_smithing_template"))], [(1, stk("diamond_sword")), (2, stk("netherite_ingot", 60))]],
    }[menu]
    for slot in list(ins) + list(range(inv0, end)):
        for r in reps:
            for f in fill:
                if any(m == slot for m, _ in f):
                    continue
                yield case(menu, S(f + [(slot, r)]), None, [quick(slot)])
                yield case(menu, S(f + [(slot, r)]), None, [quick(slot), quick(slot)])


def stack_for_slot(menu, slot, items, rng):
    return stk(rng.choice(items), rng.choice([1, 1, 2, 16, 64]))


def random_case(menu, pool, rng, buttons):
    ins, res, inv0, hot0, end = LAYOUT[menu]
    setup = []
    for m in list(ins) + list(range(inv0, end)):
        if rng.random() < (0.55 if m in ins else 0.18):
            s = rng.choice(pool[m] if m in pool else pool["inv"])
            if s is not None:
                setup.append({"m": m, "s": s})
    cursor = rng.choice(pool["cursor"]) if rng.random() < 0.3 else None
    used = [e["m"] for e in setup]
    ops = []
    for _ in range(rng.randint(1, 8)):
        r = rng.random()
        slot = rng.choice(used) if used and rng.random() < 0.5 else rng.choice(ins + [res, res] + list(range(inv0, end)))
        if r < 0.22:
            ops.append(button(rng.choice(buttons)))
        elif r < 0.40:
            ops.append(pick(slot, rng.choice([0, 1])))
        elif r < 0.55:
            ops.append(pick(res, rng.choice([0, 1])))
        elif r < 0.70:
            ops.append(quick(rng.choice([res, res, slot])))
        elif r < 0.76:
            ops.append([slot, rng.choice([0, 3, 8, 40]), "SWAP"])
        elif r < 0.81:
            ops.append([slot, rng.choice([0, 1]), "THROW"])
        elif r < 0.86:
            ops.append([slot, rng.choice([0, 1]), "PICKUP_ALL"])
        elif r < 0.92:
            ops.append(tick(rng.choice([1, 1, 2])))
        elif r < 0.96:
            # closing clears the inputs without notifying the menu (removeItemNoUpdate): a closed menu is not clicked again
            ops.append(CLOSE)
            break
        else:
            t = rng.choice([0, 1])
            ops.append([-999, t << 2, "QUICK_CRAFT"])
            for sl in rng.sample(ins + list(range(inv0, end)), min(3, len(ins) + 3)):
                ops.append([sl, (t << 2) | 1, "QUICK_CRAFT"])
            ops.append([-999, (t << 2) | 2, "QUICK_CRAFT"])
    return case(menu, setup, cursor, ops, rng.random() < 0.1)


# ---------------------------------------------------------------------------------------------------------------------
def stonecutter_corpus(rng):
    menu = "stonecutter"
    items = items_universe()
    sc = stonecutter_items()
    yield from generic_sweeps(menu, items)
    yield from every_slot_quick_move(menu, items)
    # every item with recipes: select every offered recipe (and invalid ids), take, shift take, repeat
    for it, n, offered in sc:
        for cnt in (1, 2, 64):
            for b in sorted({0, 1, n - 1, n // 2, n, n + 3, -1}):
                src = [(0, stk(it, cnt))]
                yield case(menu, S(src), None, [button(b)])
                yield case(menu, S(src), None, [button(b), pick(1)])
                yield case(menu, S(src), None, [button(b), pick(1, 1)])
                yield case(menu, S(src), None, [button(b), quick(1)])
                yield case(menu, S(src), None, [button(b), pick(1), pick(1), tick(), pick(1)])
                yield case(menu, S(src + [(29, stk("dirt", 64))]), None, [button(b), quick(1)])
                yield case(menu, S(src), None, [button(b), button(b), button(0)])
                yield case(menu, S(src), None, [button(b), CLOSE])
        # selected recipe resets when the input item changes, not when only the count changes
        other = sc[(sc.index((it, n, offered)) + 7) % len(sc)][0]
        yield case(menu, S([(0, stk(it, 5)), (2, stk(other, 3))]), None, [button(0), pick(0), pick(0), pick(2), pick(0), button(0)])
        yield case(menu, S([(0, stk(it, 5)), (2, stk(it, 3))]), None, [button(0), pick(2), pick(0, 1)])
        yield case(menu, S([(0, stk(it, 5))]), stk(it, 4), [button(0), pick(0, 1), pick(0)])
        yield case(menu, S([(0, stk(it, 2)), (3, stk(other, 9))]), None, [button(0), quick(3), quick(1)])
    # result bigger than the room left in the inventory: the remainder of a shift-clicked result is dropped
    for it, n, offered in sc:
        for b, o in enumerate(offered):
            rid, rc = o.rsplit("*", 1)
            if int(rc) < 2:
                continue
            for free in (1, 2):
                inv = [(2, stk(rid, 64 - free))] + [(m, stk("dirt", 64)) for m in range(3, 38)]
                yield case(menu, S([(0, stk(it, 3))] + inv), None, [button(b), quick(1)])
                yield case(menu, S([(0, stk(it, 3))] + inv), None, [button(b), quick(1), quick(1)])
            yield case(menu, S([(0, stk(it, 64))]), None, [button(b), quick(1)])
    # fresh menu: button 0 is the initial selection and returns false; no input
    for b in (0, 1, 2, -1, 5):
        yield case(menu, [], None, [button(b)])
        yield case(menu, [], None, [button(b), button(b)])
    # shift click inventory items into the input (acceptsInput), result slot overflow drops
    for it, n, offered in sc[::3]:
        inv = [(m, stk("dirt", 64)) for m in range(2, 38)]
        yield case(menu, S([(0, stk(it, 3))] + inv), None, [button(0), quick(1)])
        yield case(menu, S([(0, stk(it, 3))] + [(m, stk("dirt", 64)) for m in range(3, 38)]), None, [button(0), quick(1), quick(1)])
    # random sequences
    pool = {"inv": [stk("dirt", 64), stk("stone", 5), stk("cobblestone", 64), stk("oak_planks", 7), stk("diamond"),
                    stk("quartz_block", 2), stk("sandstone", 33), None] + [stk(i, rng.choice([1, 2, 30])) for i, _, _ in sc[:30]],
            "cursor": [stk("stone", 3), stk("dirt", 12), stk("cobblestone", 64), stk("stone_bricks", 1)],
            0: [stk("stone", 1), stk("stone", 2), stk("stone", 64), stk("cobblestone", 8), stk("oak_planks", 3),
                stk("quartz_block", 4), stk("dirt", 2), stk("sandstone", 5)] + [stk(i, rng.choice([1, 3, 64])) for i, _, _ in sc[:50]]}
    for _ in range(9000):
        yield random_case(menu, pool, rng, [-1, 0, 0, 1, 2, 3, 4, 8, 30])


def loom_corpus(rng):
    menu = "loom"
    items = items_universe()
    yield from generic_sweeps(menu, items)
    yield from every_slot_quick_move(menu, items)
    banners = [banner("white"), banner("red", 1), banner("blue", 5), banner("black", 6), banner("green", 7), banner("yellow", 3, 2),
               banner("pink", 0, 64), banner("gray", 5, 16)]
    dyes = [dye(c, rng.choice([1, 2, 64])) for c in COLORS] + [stk("stick", 3), stk("bone_meal", 2), stk("glow_ink_sac"), stk("ink_sac")]
    pats = [None] + [stk(p + "_banner_pattern", rng.choice([1, 1, 16])) for p in PATTERN_ITEMS] + [stk("paper"), stk("white_banner")]
    # exhaustive input combos: banner x dye x pattern, selection of several buttons, then take
    for b in banners:
        for d in dyes:
            for p in pats:
                setup = S([(0, b), (1, d), (2, p)])
                yield case(menu, setup, None, [])
                yield case(menu, setup, None, [button(0), pick(3)])
                yield case(menu, setup, None, [button(31), pick(3), tick(), quick(3)])
    # all selection ids on every banner (free pattern list: 32 entries; pattern items: 1)
    for b in banners:
        for pat in pats[:4]:
            for i in list(range(-2, 36)):
                setup = S([(0, b), (1, dye("red", 2)), (2, pat)])
                yield case(menu, setup, None, [button(i)])
                yield case(menu, setup, None, [button(i), pick(3, 1)])
    # selection survives pattern/dye/banner changes only when still valid
    for _ in range(3000):
        b, d = rng.choice(banners), rng.choice(dyes[:16])
        p = rng.choice(pats)
        ops = [button(rng.randint(-1, 33))]
        for _ in range(rng.randint(1, 5)):
            r = rng.random()
            if r < .25:
                ops.append(pick(0, rng.choice([0, 1])))
            elif r < .5:
                ops.append(pick(1, rng.choice([0, 1])))
            elif r < .7:
                ops.append(pick(2, rng.choice([0, 1])))
            elif r < .85:
                ops.append(button(rng.randint(-1, 33)))
            else:
                ops.append(pick(3, rng.choice([0, 1])))
        cursor = rng.choice([b, d, p, None] + banners)
        yield case(menu, S([(0, b), (1, d), (2, p)]), cursor, ops)
    # shift-click chains with a populated inventory
    for b in banners[:4]:
        inv = [(4, b), (5, dye("blue", 5)), (6, stk("flower_banner_pattern")), (7, stk("dirt", 8)), (31, banner("black")), (32, dye("lime"))]
        for slot in (4, 5, 6, 7, 31, 32):
            yield case(menu, S(inv), None, [quick(slot)])
        yield case(menu, S(inv), None, [quick(4), quick(5), button(2), quick(3), quick(3)])
        yield case(menu, S(inv), None, [quick(4), quick(5), quick(6), quick(3)])
    # random sequences
    pool = {"inv": banners + dyes + pats + [stk("dirt", 64), stk("stick", 9), None, None],
            "cursor": banners + dyes + [stk("flower_banner_pattern"), stk("creeper_banner_pattern", 2), stk("dirt", 4)],
            0: banners + [None], 1: dyes[:16] + [None], 2: pats}
    for _ in range(12000):
        yield random_case(menu, pool, rng, [-1, 0, 0, 1, 2, 5, 31, 32, 33])


def smithing_corpus(rng):
    menu = "smithing"
    items = items_universe()
    u = smithing_universe()
    T, B, A = u["t"], u["b"], u["a"]
    yield from generic_sweeps(menu, items)

    maxd = anvil.universe()["max_damage"]

    def base(it):
        r = rng.random()
        if r < .5:
            return stk(it)
        if r < .8:
            return stk(it, **({"damage": rng.randint(0, 5)} if it in maxd else {}), enchantments={"minecraft:unbreaking": 2}, repair_cost=3)
        return stk(it, repair_cost=7)

    # take lifecycle over recipe combinations (stack sizes of template/addition 1-3)
    combos = [(t, b, a) for t in T for b in B for a in A]
    rng.shuffle(combos)
    for t, b, a in combos[:6000]:
        tc, ac = rng.choice([1, 1, 2, 5]), rng.choice([1, 1, 2, 5])
        setup = S([(0, stk(t, tc)), (1, base(b)), (2, stk(a, ac))])
        k = rng.random()
        if k < .3:
            yield case(menu, setup, None, [])
        elif k < .6:
            yield case(menu, setup, None, [pick(3)])
        elif k < .75:
            yield case(menu, setup, None, [quick(3)])
        elif k < .85:
            yield case(menu, setup, None, [pick(3, 1), pick(3)])
        elif k < .92:
            yield case(menu, setup + [{"m": 4, "s": stk("dirt", 64)}], None, [quick(3), quick(0)])
        else:
            yield case(menu, setup, None, [pick(3), CLOSE])
    # shift-click inputs: every item from inventory with other slots filled / empty
    for it in items[::2]:
        filled = [(0, stk(T[0])), (1, stk(B[0])), (2, stk(A[0]))]
        yield case(menu, S(filled[:1] + [(4, stk(it, 2))]), None, [quick(4)])
        yield case(menu, S(filled[1:] + [(31, stk(it, 2))]), None, [quick(31)])
    # a full template/base/addition from the inventory in one go, then each take path
    for t in T:
        for b in B[:25]:
            for a in A[:6]:
                inv = [(4, stk(t, 2)), (5, base(b)), (6, stk(a, 3))]
                yield case(menu, S(inv), None, [quick(4), quick(5), quick(6), quick(3)])
                yield case(menu, S(inv), None, [quick(4), quick(5), quick(6), pick(3), pick(3)])
    # recipe error flag: three inputs without a result
    for _ in range(600):
        yield case(menu, S([(0, stk(rng.choice(T))), (1, stk(rng.choice(items))), (2, stk(rng.choice(items)))]), None, [])
    # trimmed base with the same / different trim
    for t in T:
        for b in B[:30]:
            bs = stk(b)
            bs.setdefault("components", {})["minecraft:trim"] = {"material": "minecraft:copper", "pattern": "minecraft:sentry"}
            for a in A[:12]:
                yield case(menu, S([(0, stk(t)), (1, bs), (2, stk(a))]), None, [])
                yield case(menu, S([(0, stk(t)), (1, bs), (2, stk(a))]), None, [quick(3)])
    # random sequences
    pool = {"inv": [stk(i, rng.choice([1, 2, 64])) for i in rng.sample(items, 60)] + [stk(i) for i in T + A[:10]] + [base(b) for b in B[:30]] + [None],
            "cursor": [stk(i) for i in rng.sample(T + A + B, 15)] + [stk("dirt", 3)],
            0: [stk(i, rng.choice([1, 2])) for i in T] + [None], 1: [base(b) for b in B[:40]] + [None], 2: [stk(i, rng.choice([1, 3])) for i in A] + [None]}
    for _ in range(12000):
        yield random_case(menu, pool, rng, [0])


def custom_corpus(rng):
    """Data pack recipes: stonecutting (item + tag ingredient, appended after the built-in ones), smithing transform and trim."""
    items = items_universe()
    for menu in ("stonecutter", "smithing"):
        for c in generic_sweeps(menu, items):
            d = json.loads(c)
            d["custom"] = 1
            yield json.dumps(d, separators=(",", ":"), sort_keys=True)
    menu = "stonecutter"
    for it in ("dirt", "stone", "oak_log", "spruce_log", "stripped_birch_log", "cobblestone", "paper", "oak_planks"):
        for cnt in (1, 3):
            for b in (-1, 0, 1, 2, 3, 5, 12, 20):
                src = S([(0, stk(it, cnt))])
                yield case(menu, src, None, [button(b)], custom=True)
                yield case(menu, src, None, [button(b), pick(1)], custom=True)
                yield case(menu, src, None, [button(b), quick(1)], custom=True)
                yield case(menu, src, None, [button(b), pick(1, 1), pick(1), tick(), pick(1)], custom=True)
    for _ in range(1500):
        pool = [stk(i, rng.choice([1, 2, 64])) for i in ("dirt", "stone", "oak_log", "birch_log", "cobblestone", "stick", "diamond")] + [None]
        setup = S([(0, rng.choice(pool))] + [(m, rng.choice(pool)) for m in range(2, 8)])
        yield case(menu, setup, rng.choice(pool), [button(rng.randint(-1, 6)), pick(1, rng.choice([0, 1])), quick(rng.choice([1, 2, 3, 29])),
                                                  button(rng.randint(-1, 6)), pick(0, rng.choice([0, 1])), pick(1)], custom=True)
    menu = "smithing"
    u = smithing_universe()
    T, B, A = u["t"], u["b"], u["a"]
    mats = [i for i in A if i != "minecraft:netherite_ingot"]
    armor = [b for b in B if "helmet" in b or "chestplate" in b or "leggings" in b or "boots" in b or "nautilus" in b]
    for t, b, a in [("paper", "dirt", "gold_nugget"), ("paper", "dirt", "diamond"), ("paper", "stone", "gold_nugget"), ("book", "dirt", "gold_nugget")]:
        for tc, ac in ((1, 1), (3, 2)):
            setup = S([(0, stk(t, tc)), (1, stk(b, 2)), (2, stk(a, ac))])
            for cl in ([], [pick(3)], [quick(3)], [pick(3), pick(3)]):
                yield case(menu, setup, None, cl, custom=True)
    for b in armor:
        for a in mats:
            for t in ("book", "paper"):
                setup = S([(0, stk(t)), (1, stk(b)), (2, stk(a))])
                yield case(menu, setup, None, [], custom=True)
                if t == "book":
                    yield case(menu, setup, None, [pick(3)], custom=True)
                    bs = stk(b)
                    bs.setdefault("components", {})["minecraft:trim"] = {"material": "minecraft:copper", "pattern": "minecraft:sentry"}
                    yield case(menu, S([(0, stk(t)), (1, bs), (2, stk(a))]), None, [], custom=True)
    for _ in range(1500):
        pool0 = [stk(i) for i in ("paper", "book", "netherite_upgrade_smithing_template", "sentry_armor_trim_smithing_template")] + [None]
        pool1 = [stk(i) for i in ("dirt", "diamond_helmet", "iron_boots", "netherite_chestplate", "diamond_sword")] + [None]
        pool2 = [stk(i, rng.choice([1, 2])) for i in ("gold_nugget", "gold_ingot", "copper_ingot", "netherite_ingot", "diamond")] + [None]
        yield case(menu, S([(0, rng.choice(pool0)), (1, rng.choice(pool1)), (2, rng.choice(pool2))]), rng.choice(pool0 + pool1 + pool2),
                   [pick(rng.choice([0, 1, 2, 3])), pick(3), quick(rng.choice([3, 4, 31]))], custom=True)


def order_corpus(rng):
    """Data pack recipes whose identifiers sort before/between/after built-ins, share a path with one in another namespace, or replace a built-in
    (same type or another type): vanilla orders the registry by (path, namespace)."""
    items = items_universe()
    for menu in ("stonecutter", "smithing"):
        for c in generic_sweeps(menu, items):
            d = json.loads(c)
            d["custom"] = 2
            yield json.dumps(d, separators=(",", ":"), sort_keys=True)
    menu = "stonecutter"
    ins = ("andesite", "stone", "cobblestone", "oak_planks", "birch_planks", "polished_andesite", "granite", "stone_bricks", "dirt")
    for it in ins:
        for cnt in (1, 3):
            for b in (-1, 0, 1, 2, 3, 4, 5, 6, 8, 12):
                src = S([(0, stk(it, cnt))])
                yield case(menu, src, None, [button(b)], custom=2)
                yield case(menu, src, None, [button(b), pick(1)], custom=2)
                yield case(menu, src, None, [button(b), quick(1)], custom=2)
    for b in (-1, 0, 1, 2):
        for cl in ([button(b)], [button(b), pick(1)], [button(b), quick(1)]):
            yield case(menu, S([(0, stk("granite", 2))]), None, cl, custom=2)
    for _ in range(1500):
        pool = [stk(i, rng.choice([1, 2, 64])) for i in ins] + [None]
        setup = S([(0, rng.choice(pool))] + [(m, rng.choice(pool)) for m in range(2, 8)])
        yield case(menu, setup, rng.choice(pool), [button(rng.randint(-1, 8)), pick(1, rng.choice([0, 1])), quick(rng.choice([1, 2, 3, 29])),
                                                  button(rng.randint(-1, 8)), pick(0, rng.choice([0, 1])), pick(1)], custom=2)
    menu = "smithing"
    tpl = ("netherite_upgrade_smithing_template", "coast_armor_trim_smithing_template", "sentry_armor_trim_smithing_template", "paper")
    bases = ("diamond_sword", "diamond_pickaxe", "diamond_axe", "diamond_helmet", "diamond_chestplate", "diamond_leggings", "diamond_boots", "iron_helmet")
    adds = ("netherite_ingot", "gold_ingot", "copper_ingot", "diamond", "amethyst_shard", "netherite_scrap")
    for t in tpl:
        for b in bases:
            for a in adds:
                setup = S([(0, stk(t)), (1, stk(b)), (2, stk(a))])
                yield case(menu, setup, None, [], custom=2)
                yield case(menu, setup, None, [pick(3)], custom=2)
                if t.startswith("coast") or t.startswith("netherite"):
                    yield case(menu, setup, None, [quick(3)], custom=2)
    # data pack transforms with absent template / addition (the slot must stay empty)
    for base_ in ("iron_pickaxe", "iron_axe", "iron_shovel", "iron_hoe"):
        for t_ in (None, "paper", "book"):
            for a_ in (None, "gold_ingot", "diamond"):
                setup = S([(0, stk(t_) if t_ else None), (1, stk(base_)), (2, stk(a_) if a_ else None)])
                for cl in ([], [pick(3)], [quick(3)], [pick(3), pick(3)]):
                    yield case(menu, setup, None, cl, custom=2)
        for slot in (0, 1, 2):
            for it_ in ("paper", "gold_ingot", base_, "dirt"):
                yield case(menu, [], stk(it_), [pick(slot)], custom=2)
                yield case(menu, S([(1, stk(base_))]), None, [quick(31)] if False else [], custom=2)
    # data pack transform whose result components override / join the base's components
    for t in ("paper",):
        for bc in ({}, {"custom_name": {"text": "Mine"}}, {"damage": 3, "repair_cost": 1}, {"custom_name": {"text": "Mine"}, "damage": 9, "enchantments": {"minecraft:unbreaking": 1}}):
            setup = S([(0, stk(t)), (1, stk("diamond_boots", 1, **bc)), (2, stk("gold_ingot"))])
            for cl in ([], [pick(3)], [quick(3)]):
                yield case(menu, setup, None, cl, custom=2)
    for _ in range(1500):
        pool0 = [stk(i) for i in tpl] + [None]
        pool1 = [stk(i) for i in bases] + [None]
        pool2 = [stk(i, rng.choice([1, 2])) for i in adds] + [None]
        yield case(menu, S([(0, rng.choice(pool0)), (1, rng.choice(pool1)), (2, rng.choice(pool2))]), rng.choice(pool0 + pool1 + pool2),
                   [pick(rng.choice([0, 1, 2, 3])), pick(3), quick(rng.choice([3, 4, 31]))], custom=2)


def corpus():
    rng = random.Random(0x57A7)
    yield from stonecutter_corpus(rng)
    yield from loom_corpus(rng)
    yield from smithing_corpus(rng)
    yield from custom_corpus(rng)
    yield from order_corpus(rng)
