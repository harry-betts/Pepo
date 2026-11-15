"""Crafting grid result lifecycle (ITEM-08 / MENU-03): vanilla CraftingMenu / InventoryMenu with a real RecipeManager holding every jar
recipe (slotsChanged recompute through RecipeManager.getRecipeFor, ResultSlot.onTake with recipe remainders, quickMoveStack crafting loop)
against Pumpkin's crafting handlers. Grids are built from every shaped / shapeless / transmute / dye / imbue / decorated pot recipe of the jar
(items picked from tags with a seeded rng, per-slot counts varied) plus hand-built special recipe grids (armor dye, banner duplicate, firework
rocket / star / fade, repair item, shield decoration, book cloning). Excluded: map extending / cloning (need saved map data of a live level),
recipe book unlock (M4), the crafted-stat of a take (awardStat is recorded)."""
import json
import random
import sys
import zipfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
sys.path.insert(0, str(Path(__file__).resolve().parent))
import lab  # noqa: E402
import anvil  # noqa: E402
import clicks  # noqa: E402
import station_menus as sm  # noqa: E402

NAME = "crafting_menu"
AREA = "pumpkin-inventory crafting handlers: result slot lifecycle, remainders, shift-click crafting, special recipes"
ORACLE = "ClickOracle"
PROBE = "clicks"

_U = None


def universe():
    global _U
    if _U is None:
        _U = anvil.universe()
    return _U


def stk(item, count=1, **comps):
    item = item.removeprefix("minecraft:")
    count = max(1, min(count, universe()["stack"].get("minecraft:" + item, 64)))
    return clicks.stk(item, count, **comps)


def jar():
    z = zipfile.ZipFile(lab.jar())
    recipes, tags = {}, {}
    for n in sorted(z.namelist()):
        if n.startswith("data/minecraft/recipe/") and n.endswith(".json") and n.count("/") == 3:
            recipes[n[len("data/minecraft/recipe/"):-5]] = json.loads(z.read(n))
        elif n.startswith("data/minecraft/tags/item/") and n.endswith(".json"):
            tags["minecraft:" + n[len("data/minecraft/tags/item/"):-5]] = json.loads(z.read(n))["values"]
    return recipes, tags


def expand(tags, tag, seen=()):
    out = []
    for v in tags.get(tag, []):
        v = v if isinstance(v, str) else v["id"]
        if v.startswith("#"):
            out += expand(tags, v[1:], seen + (tag,))
        else:
            out.append(v)
    return out


def choices(ing, tags):
    """Concrete item ids an ingredient accepts."""
    if isinstance(ing, list):
        return [i for x in ing for i in choices(x, tags)]
    if ing.startswith("#"):
        return expand(tags, ing[1:])
    return [ing]


COUNTS = [1, 1, 1, 2, 3, 5, 16, 64]


def table_cells(r, rng, tags, width=3, height=3):
    """Cells (index -> item id) of a grid that satisfies recipe `r`, or None when it cannot be built / does not fit."""
    t = r["type"].replace("minecraft:", "")
    pick = lambda ing: rng.choice(choices(ing, tags))
    cells = {}
    if t == "crafting_shaped":
        pat = r["pattern"]
        h, w = len(pat), max(len(x) for x in pat)
        if h > height or w > width:
            return None
        dx, dy = rng.randint(0, width - w), rng.randint(0, height - h)
        chosen = {k: pick(v) for k, v in r["key"].items()}
        for y, row in enumerate(pat):
            for x, ch in enumerate(row):
                if ch != " ":
                    cells[(dy + y) * width + dx + x] = chosen[ch]
        return cells
    if t == "crafting_shapeless":
        ings = r["ingredients"]
        if len(ings) > width * height:
            return None
        slots = rng.sample(range(width * height), len(ings))
        return {s: pick(i) for s, i in zip(slots, ings)}
    if t == "crafting_transmute":
        mc = r.get("material_count", 1)
        lo = mc if isinstance(mc, int) else mc["min"]
        slots = rng.sample(range(width * height), 1 + lo)
        d = {slots[0]: pick(r["input"])}
        for s in slots[1:]:
            d[s] = pick(r["material"])
        return d
    if t == "crafting_dye":
        slots = rng.sample(range(width * height), 2)
        return {slots[0]: pick(r["target"]), slots[1]: pick(r["dye"])}
    if t == "crafting_imbue":
        m, s = pick(r["material"]), pick(r["source"])
        return {i: (s if i == 4 else m) for i in range(9)} if width == 3 else None
    if t == "crafting_decorated_pot":
        if width != 3:
            return None
        return {1: pick(r["back"]), 3: pick(r["left"]), 5: pick(r["right"]), 7: pick(r["front"])}
    return None


def grid_slots(width, height, cells):
    """Menu slot numbers of grid cells (slot 0 is the result, the grid follows)."""
    return {1 + c: v for c, v in cells.items()}


def with_counts(cells, rng, mode):
    out = []
    n = rng.choice(COUNTS) if mode == "same" else None
    for slot, item in sorted(cells.items()):
        cnt = n if mode == "same" else rng.choice(COUNTS)
        out.append((slot, stk(item, cnt)))
    return out


SCRIPTS = {
    "state": lambda inv0, hot0: [],
    "take": lambda inv0, hot0: [[0, 0, "PICKUP"]],
    "take_put": lambda inv0, hot0: [[0, 0, "PICKUP"], [inv0 + 2, 0, "PICKUP"]],
    "take_right": lambda inv0, hot0: [[0, 1, "PICKUP"]],
    "quick": lambda inv0, hot0: [[0, 0, "QUICK_MOVE"]],
    "quick2": lambda inv0, hot0: [[0, 0, "QUICK_MOVE"], [0, 0, "QUICK_MOVE"]],
    "take2": lambda inv0, hot0: [[0, 0, "PICKUP"], [0, 0, "PICKUP"]],
    "swap": lambda inv0, hot0: [[0, 0, "SWAP"]],
    "throw": lambda inv0, hot0: [[0, 0, "THROW"], [0, 1, "THROW"]],
    "take_then_grid": lambda inv0, hot0: [[0, 0, "PICKUP"], [1, 0, "PICKUP"], [0, 0, "PICKUP"]],
}


def case(menu, setup, cursor, clicks_, creative=False):
    c = {"menu": menu, "creative": creative, "setup": [{"m": m, "s": s} for m, s in setup if s is not None], "cursor": cursor, "clicks": clicks_}
    return json.dumps(c, separators=(",", ":"), sort_keys=True)


def special_cases():
    """(setup cells as (slot, stack) lists for a 3x3 table grid)."""
    out = []
    boots = lambda d=0, **k: stk("leather_boots", 1, **({"damage": d} if d else {}), **k)
    dyes = ["red", "blue", "green", "yellow", "white", "black", "orange", "cyan"]
    for item in ("leather_boots", "leather_helmet", "leather_chestplate", "leather_leggings", "leather_horse_armor", "wolf_armor"):
        for combo in ([("red",)], [("red", "blue")], [("red", "blue", "yellow")], [("white", "black")], [("green",)], [("red", "red", "blue")]):
            ds = combo[0]
            cells = [(1, stk(item, 1))] + [(2 + i, stk(d + "_dye", 1)) for i, d in enumerate(ds)]
            out.append(cells)
            # already dyed target
            cells = [(1, stk(item, 1, dyed_color=0xA06540))] + [(2 + i, stk(d + "_dye", 1)) for i, d in enumerate(ds)]
            out.append(cells)
        out.append([(1, stk(item, 2)), (2, stk("red_dye"))])
        out.append([(1, stk(item)), (2, stk(item)), (3, stk("red_dye"))])
        out.append([(1, stk(item))])
    # banner duplicate
    for color in ("white", "red", "black", "blue"):
        for layers in (0, 1, 3, 6):
            src = sm.banner(color, layers)
            for other in (sm.banner(color), sm.banner(color, 2), sm.banner("green"), None):
                cells = [(1, src)] + ([(2, other)] if other else [])
                out.append(cells)
                out.append([(5, src)] + ([(8, other)] if other else []))
    # shield decoration
    for color in ("white", "red", "lime"):
        for layers in (0, 2, 5):
            for sh in (stk("shield"), stk("shield", 1, damage=20), stk("shield", 1, custom_name={"text": "S"})):
                out.append([(1, sh), (2, sm.banner(color, layers))])
                out.append([(2, sm.banner(color, layers)), (3, sh)])
    out.append([(1, stk("shield")), (2, sm.banner("red")), (3, sm.banner("blue"))])
    # repair item
    tools = ["diamond_pickaxe", "iron_sword", "wooden_axe", "diamond_chestplate", "iron_helmet", "bow", "shears", "elytra", "golden_boots", "turtle_helmet"]
    for t in tools:
        for d1, d2 in ((10, 20), (0, 0), (50, 1), (0, 30), (200, 200)):
            a = stk(t, 1, damage=d1) if d1 else stk(t)
            b = stk(t, 1, damage=d2) if d2 else stk(t)
            out.append([(1, a), (2, b)])
            out.append([(4, a), (9, b)])
        out.append([(1, stk(t, 1, damage=5)), (2, stk(tools[(tools.index(t) + 1) % len(tools)], 1, damage=5))])
        out.append([(1, stk(t, 1, damage=5, enchantments={"minecraft:unbreaking": 2})), (2, stk(t, 1, damage=7, enchantments={"minecraft:binding_curse": 1}))])
        out.append([(1, stk(t, 1, damage=5, enchantments={"minecraft:vanishing_curse": 1, "minecraft:mending": 1})), (2, stk(t, 1, damage=7))])
        out.append([(1, stk(t, 1, damage=5)), (2, stk(t, 1, damage=7)), (3, stk(t, 1, damage=8))])
    out.append([(1, stk("diamond_pickaxe", 1, damage=5)), (2, stk("diamond_pickaxe", 2))])
    # imbue (tipped arrows)
    lingering = lambda p: stk("lingering_potion", 1, potion_contents={"potion": "minecraft:" + p})
    for p in ("strength", "swiftness", "water", "healing"):
        out.append([(i + 1, stk("arrow", 3) if i != 4 else lingering(p)) for i in range(9)])
        out.append([(i + 1, stk("arrow", 1) if i != 4 else lingering(p)) for i in range(9)])
    out.append([(i + 1, stk("arrow", 3) if i != 4 else stk("potion", 1, potion_contents={"potion": "minecraft:strength"})) for i in range(9)])
    # firework rocket / star / fade
    star = lambda shape, colors, **k: stk("firework_star", 1, firework_explosion={"shape": shape, "colors": colors, **k})
    for g in (1, 2, 3):
        for stars in (0, 1, 2):
            cells = [(1, stk("paper"))] + [(2 + i, stk("gunpowder")) for i in range(g)] + [(5 + i, star("small_ball", [0xFF0000])) for i in range(stars)]
            out.append(cells)
            out.append([(1, stk("paper", 2))] + cells[1:])
    out.append([(1, stk("paper"))] + [(2 + i, stk("gunpowder")) for i in range(4)])
    out.append([(1, stk("paper")), (2, stk("gunpowder")), (3, stk("red_dye"))])
    for shape_item in (None, "fire_charge", "gold_nugget", "skeleton_skull", "creeper_head", "feather", "zombie_head"):
        for extra in ([], [("diamond",)], [("glowstone_dust",)], [("diamond",), ("glowstone_dust",)]):
            for dyes_ in (["red"], ["red", "blue"], ["red", "red"]):
                cells = [(1, stk("gunpowder"))]
                if shape_item:
                    cells.append((2, stk(shape_item)))
                for e in extra:
                    cells.append((len(cells) + 1, stk(e[0])))
                for d in dyes_:
                    cells.append((len(cells) + 1, stk(d + "_dye")))
                out.append(cells)
    out.append([(1, stk("gunpowder")), (2, stk("gunpowder")), (3, stk("red_dye"))])
    out.append([(1, stk("red_dye")), (2, stk("gunpowder"))])
    for colors in ([0xFF0000], [0x00FF00, 0x0000FF], []):
        for fades in ([0x808080], [0x111111, 0x222222]):
            s = star("large_ball", colors)
            out.append([(1, s), (2, stk("white_dye"))])
            out.append([(1, s), (2, stk("white_dye")), (3, stk("black_dye")), (4, stk("red_dye"))])
            s2 = stk("firework_star", 1, firework_explosion={"shape": "star", "colors": colors, "fade_colors": fades, "has_trail": True})
            out.append([(1, s2), (2, stk("blue_dye"))])
    out.append([(1, star("large_ball", [1])), (2, star("large_ball", [2])), (3, stk("white_dye"))])
    out.append([(1, stk("firework_star")), (2, stk("white_dye"))])
    # book cloning
    for gen in (0, 1, 2, 3):
        wb = stk("written_book", 1, written_book_content={"title": {"raw": "T"}, "author": "A", "generation": gen, "pages": [{"raw": "p1"}]})
        for n in (1, 2, 3, 6):
            out.append([(1, wb)] + [(2 + i, stk("writable_book")) for i in range(n)])
        out.append([(1, wb)])
        out.append([(1, wb), (2, stk("writable_book")), (3, stk("paper"))])
        out.append([(1, wb), (2, wb), (3, stk("writable_book"))])
    # banner / bundle / shulker dyes are covered by the jar transmute recipes
    return out


PACK = [
    ["acme:t_blaze", {"type": "minecraft:crafting_transmute", "input": "minecraft:stick", "material": "minecraft:dirt",
                      "result": {"id": "minecraft:blaze_rod", "count": 2, "components": {"minecraft:custom_name": "B"}},
                      "material_count": {"min": 1, "max": 3}, "add_material_count_to_result": True}],
    ["acme:t_keep", {"type": "minecraft:crafting_transmute", "input": "minecraft:diamond_helmet", "material": "minecraft:gold_nugget",
                     "result": {}, "material_count": 2}],
    ["acme:t_keep_name", {"type": "minecraft:crafting_transmute", "input": "minecraft:diamond_boots", "material": "minecraft:gold_nugget",
                          "result": {"components": {"minecraft:custom_name": "Kept"}}}],
    ["acme:d_helmet", {"type": "minecraft:crafting_dye", "target": "minecraft:diamond_chestplate", "dye": "#minecraft:dyes",
                       "result": {"id": "minecraft:diamond_chestplate"}}],
    ["acme:i_bone", {"type": "minecraft:crafting_imbue", "material": "minecraft:bone", "source": "minecraft:lingering_potion",
                     "result": {"id": "minecraft:tipped_arrow", "count": 4}}],
    ["acme:p", {"type": "minecraft:crafting_decorated_pot", "back": "minecraft:diamond", "left": "minecraft:emerald", "right": "minecraft:gold_ingot",
                "front": "minecraft:iron_ingot", "result": {"id": "minecraft:decorated_pot", "components": {"minecraft:custom_name": "Pot"}}}],
    ["acme:s_sword", {"type": "minecraft:crafting_shaped", "pattern": ["##", "##"], "key": {"#": "minecraft:dirt"},
                      "result": {"id": "minecraft:diamond_sword", "components": {"minecraft:custom_name": "S", "minecraft:damage": 5,
                                                                              "minecraft:enchantments": {"minecraft:sharpness": 2}}}}],
    ["acme:sl", {"type": "minecraft:crafting_shapeless", "ingredients": ["minecraft:stone", "minecraft:dirt"],
                 "result": {"id": "minecraft:diamond_axe", "count": 1, "components": {"minecraft:custom_name": "Axe", "minecraft:repair_cost": 3}}}],
    ["acme:sd", {"type": "minecraft:crafting_special_shielddecoration", "banner": "minecraft:red_banner", "target": "minecraft:iron_ingot",
                 "result": {"id": "minecraft:iron_ingot"}}],
    ["acme:bc", {"type": "minecraft:crafting_special_bookcloning", "source": "minecraft:written_book", "material": "minecraft:book",
                 "result": {"id": "minecraft:written_book"}}],
]


def pack_cases(rng):
    pack = [[i, json.dumps(r)] for i, r in PACK]
    grids = []
    for n in (1, 2, 3):
        grids.append([(1, stk("stick")), (2, stk("dirt", n))])
        grids.append([(5, stk("stick", 3)), (9, stk("dirt", 3)), (3, stk("dirt", 2)), (7, stk("dirt", 4))])
    grids.append([(1, stk("diamond_helmet")), (2, stk("gold_nugget")), (3, stk("gold_nugget"))])
    grids.append([(1, stk("diamond_helmet", 1, damage=4, custom_name={"text": "H"})), (2, stk("gold_nugget", 2)), (3, stk("gold_nugget"))])
    grids.append([(1, stk("diamond_helmet")), (2, stk("gold_nugget"))])
    grids.append([(1, stk("diamond_boots", 1, damage=4, custom_name={"text": "Old"})), (2, stk("gold_nugget"))])
    grids.append([(1, stk("diamond_boots")), (2, stk("gold_nugget", 5))])
    for combo in (["red"], ["red", "blue"], ["white", "black", "green"]):
        grids.append([(1, stk("diamond_chestplate"))] + [(2 + i, stk(d + "_dye")) for i, d in enumerate(combo)])
        grids.append([(1, stk("diamond_chestplate", 1, dyed_color=0x336699))] + [(2 + i, stk(d + "_dye")) for i, d in enumerate(combo)])
    for n in (1, 3):
        grids.append([(i + 1, stk("bone", n) if i != 4 else stk("lingering_potion", 1, potion_contents={"potion": "minecraft:strength"})) for i in range(9)])
    grids.append([(2, stk("diamond")), (4, stk("emerald")), (6, stk("gold_ingot")), (8, stk("iron_ingot"))])
    grids.append([(2, stk("diamond", 2)), (4, stk("emerald", 3)), (6, stk("gold_ingot")), (8, stk("iron_ingot", 5))])
    grids.append([(2, stk("diamond")), (4, stk("emerald")), (6, stk("gold_ingot")), (8, stk("iron_ingot")), (1, stk("dirt"))])
    grids.append([(1, stk("dirt", 3)), (2, stk("dirt", 3)), (4, stk("dirt", 2)), (5, stk("dirt", 5))])
    grids.append([(1, stk("dirt", 3)), (2, stk("dirt", 3)), (4, stk("dirt", 2))])
    grids.append([(5, stk("stone", 2)), (6, stk("dirt", 3))])
    grids.append([(1, stk("stone")), (2, stk("dirt")), (3, stk("dirt"))])
    for layers in (0, 2):
        grids.append([(1, stk("iron_ingot")), (2, sm.banner("red", layers))])
        grids.append([(1, stk("iron_ingot", 2)), (2, sm.banner("red", layers))])
    for gen in (0, 1, 2):
        wb = stk("written_book", 1, written_book_content={"title": {"raw": "T"}, "author": "A", "generation": gen, "pages": [{"raw": "p1"}]})
        grids.append([(1, wb), (2, stk("book")), (3, stk("book"))])
        grids.append([(1, wb), (2, stk("book")), (3, stk("writable_book"))])
    for cells in grids:
        for sname in ("state", "take", "quick", "quick2", "take_put", "take_right"):
            c = json.loads(case("craft3", cells, None, SCRIPTS[sname](10, 37)))
            c["pack"] = pack
            yield json.dumps(c, separators=(",", ":"), sort_keys=True)
        c = json.loads(case("craft2", [(s_, st) for s_, st in cells if s_ <= 4], None, SCRIPTS["take"](9, 36)))
        c["pack"] = pack
        yield json.dumps(c, separators=(",", ":"), sort_keys=True)


def corpus():
    rng = random.Random(0xC4A1)
    recipes, tags = jar()
    items = universe()["items"]
    inv0, hot0 = 10, 37  # CraftingMenu layout
    # all recipes with a built grid, in several count modes and click scripts
    for name, r in recipes.items():
        for width, menu, i0, h0 in ((3, "craft3", 10, 37), (2, "craft2", 9, 36)):
            reps = 3 if width == 3 else 1
            for rep in range(reps):
                try:
                    cells = table_cells(r, rng, tags, width, width)
                except (IndexError, KeyError, ValueError):
                    cells = None
                if not cells:
                    continue
                cells = {c: v for c, v in cells.items() if "minecraft:" + v.removeprefix("minecraft:") in set(items)} if False else cells
                for mode in ("same", "random"):
                    setup = with_counts(grid_slots(width, width, cells), rng, mode)
                    for sname in ("state", "take", "quick", "quick2", "take_put", "take2", "take_right", "swap", "throw", "take_then_grid"):
                        if rep and sname not in ("state", "take", "quick", "quick2"):
                            continue
                        yield case(menu, setup, None, SCRIPTS[sname](i0, h0))
    # special recipe grids on the table
    for cells in special_cases():
        setup = [(s, st) for s, st in cells]
        for sname in ("state", "take", "quick", "quick2", "take_put", "swap", "take_right"):
            yield case("craft3", setup, None, SCRIPTS[sname](inv0, hot0))
        for sname in ("state", "take", "quick"):
            yield case("craft2", [(s, st) for s, st in cells if s <= 4], None, SCRIPTS[sname](9, 36))
    # remainder recipes (buckets, bottles, honey) with full / partially filled inventories
    rem = [("cake", ["milk_bucket"] * 3 + ["sugar", "egg", "sugar"] + ["wheat"] * 3),
           ("honey_block", ["honey_bottle"] * 4), ("sugar", ["honey_bottle"]), ("bread", ["wheat"] * 3)]
    for name, ings in rem:
        cells = [(1 + i, stk(item, rng.choice([1, 2, 3]))) for i, item in enumerate(ings)]
        for fill in ("none", "partial", "full"):
            inv = []
            if fill == "partial":
                inv = [(inv0 + 5, stk("bucket", 15)), (inv0 + 6, stk("glass_bottle", 63)), (inv0 + 7, stk("cake", 1))]
            if fill == "full":
                inv = [(inv0 + i, stk("dirt", 64)) for i in range(36)]
            for sname in ("state", "take", "quick", "quick2", "take_put"):
                c = json.loads(case("craft3", cells, None, SCRIPTS[sname](inv0, hot0)))
                for i, st in inv:
                    c["setup"].append({"m": i, "s": st})
                yield json.dumps(c, separators=(",", ":"), sort_keys=True)
    yield from pack_cases(rng)
    # random junk grids (mostly no recipe) and random recipe mixtures
    pool = [i.removeprefix("minecraft:") for i in items]
    for _ in range(1500):
        menu, i0, h0, n = rng.choice((("craft3", 10, 37, 9), ("craft2", 9, 36, 4)))
        k = rng.randint(1, min(n, 4))
        cells = [(1 + s, stk(rng.choice(pool), rng.choice(COUNTS))) for s in rng.sample(range(n), k)]
        yield case(menu, cells, None, SCRIPTS[rng.choice(list(SCRIPTS))](i0, h0))
