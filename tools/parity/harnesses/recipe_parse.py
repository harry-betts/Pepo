"""Data pack recipe parsing: every recipe file of the 26.3 jar (all must load and give the same canonical form), plus
mutations (every key removed / replaced by junk, ingredient/result/pattern/cooking/trim variants, unknown types, broken JSON)
fed to vanilla's registry loader codec (StrictJsonParser + Recipe.DIRECT_CODEC) and to Pumpkin's recipe loader.
Compared: load/reject decision and the canonical parsed form (error text is never compared)."""
import copy
import json
import random
import zipfile
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import lab  # noqa: E402

NAME = "recipe_parse"
AREA = "pumpkin-core data pack recipe loader (recipe_loader.rs) vs vanilla Recipe.DIRECT_CODEC"
ORACLE = "RecipeParseOracle"
PROBE = "recipe_parse"


def line(text):
    return json.dumps({"text": text}, separators=(",", ":"), sort_keys=True)


def jar_recipes():
    z = zipfile.ZipFile(lab.jar())
    out = {}
    for n in sorted(z.namelist()):
        if n.startswith("data/minecraft/recipe/") and n.endswith(".json"):
            out[n[len("data/minecraft/recipe/"):-5]] = json.loads(z.read(n))
    return out


JUNK = [None, 1, -1, 2.5, "x", "", True, [], {}, ["minecraft:stone"], {"id": "minecraft:stone"}, "minecraft:stone", "#minecraft:logs"]

ING_VARIANTS = [
    "minecraft:stone", "stone", "Minecraft:Stone", "minecraft:nonexistent", "minecraft:air", "", "#minecraft:logs", "#minecraft:planks",
    "#logs", "#foo:bar", "#", "#minecraft:", "minecraft:", ":stone", "minecraft:stone ", " minecraft:stone",
    [], ["minecraft:stone"], ["minecraft:stone", "minecraft:dirt"], ["minecraft:stone", "minecraft:stone"], ["minecraft:stone", "#minecraft:logs"],
    ["#minecraft:logs"], ["minecraft:stone", "minecraft:nonexistent"], ["minecraft:stone", 1], [[]],
    {"item": "minecraft:stone"}, {"tag": "minecraft:logs"}, {"id": "minecraft:stone"}, {}, 1, True, None,
]

RES_VARIANTS = [
    "minecraft:stone", {"id": "minecraft:stone"}, {"id": "stone"}, {"id": "minecraft:stone", "count": 1}, {"id": "minecraft:stone", "count": 0},
    {"id": "minecraft:stone", "count": -1}, {"id": "minecraft:stone", "count": 64}, {"id": "minecraft:stone", "count": 99}, {"id": "minecraft:stone", "count": 100},
    {"id": "minecraft:stone", "count": 2.0}, {"id": "minecraft:stone", "count": 2.5}, {"id": "minecraft:stone", "count": "2"}, {"id": "minecraft:stone", "count": None},
    {"id": "minecraft:diamond_sword", "count": 2}, {"id": "minecraft:nonexistent"}, {"id": "minecraft:air"}, {"id": ""}, {"id": 1}, {"id": None}, {},
    {"item": "minecraft:stone"}, {"id": "minecraft:stone", "components": {}},
    {"id": "minecraft:stone", "components": {"minecraft:custom_name": "x"}},
    {"id": "minecraft:diamond_sword", "components": {"minecraft:damage": 5}},
    {"id": "minecraft:diamond_sword", "components": {"minecraft:damage": 5, "minecraft:custom_name": "x", "minecraft:unbreakable": {}}},
    {"id": "minecraft:stone", "components": {"minecraft:nonexistent": 1}},
    {"id": "minecraft:stone", "components": {"nonexistent": 1}},
    {"id": "minecraft:stone", "components": {"minecraft:damage": "x"}},
    {"id": "minecraft:stone", "components": []}, {"id": "minecraft:stone", "components": None},
    {"id": "minecraft:stone", "components": {"!minecraft:damage": {}}},
    {"id": "minecraft:stone", "extra": 1}, ["minecraft:stone"], 1, None, True, "", "#minecraft:logs", "minecraft:nonexistent",
]

CATEGORIES = ["building", "redstone", "equipment", "misc", "food", "blocks", "Building", "MISC", "tools", "", None, 1, []]
GROUPS = ["", "g", "minecraft:g", 1, None, [], True]

SHAPED_PATTERNS = [
    ["#"], ["##"], ["# ", "##"], ["###", "###", "###"], [" # ", "###", " # "], ["#", "#", "#", "#"], ["####"], ["###", "#"], ["#", "###"],
    [], [""], ["", ""], ["   "], ["   ", "   "], ["  #", "   ", "   "], ["   ", " # ", "   "], ["#  ", "   ", "  #"], ["# ", "  "], [" #", "# "],
    ["#", ""], "#", 1, None, [1], [None], ["#", 1], ["é"], ["# "], ["\t#"],
    ["#X", "X#"], ["#A"], ["A"], ["# "],
]
SHAPED_KEYS = [
    {"#": "minecraft:stick"}, {"#": "minecraft:stick", "X": "minecraft:dirt"}, {"X": "minecraft:dirt"}, {}, {" ": "minecraft:stick", "#": "minecraft:stick"},
    {"##": "minecraft:stick"}, {"": "minecraft:stick"}, {"#": "minecraft:stick", "A": "minecraft:stick"}, {"#": "#minecraft:logs"},
    {"#": ["minecraft:stick", "minecraft:dirt"]}, {"#": {"item": "minecraft:stick"}}, {"#": []}, {"#": ""}, {"#": None}, [], "x", None,
    {"é": "minecraft:stick"}, {"#": "minecraft:stick", "A": "minecraft:dirt", "X": "minecraft:dirt"},
]

COOK_NUMS = [0, 1, 200, 600, -1, 1.5, "200", None, 2147483647, 2147483648, 1e3]
XP_NUMS = [0, 0.0, 0.1, 1, 0.35, -0.1, -1, 100, 1e10, "0.1", None, True]

PATTERNS = ["minecraft:sentry", "sentry", "minecraft:nonexistent", "", "#minecraft:sentry", 1, None, [], "Minecraft:Sentry", "acme:custom"]


def base_recipes():
    """One representative file per recipe type (copied from the jar's own shapes)."""
    jr = jar_recipes()
    pick = {}
    for n, r in jr.items():
        pick.setdefault(r["type"], []).append((n, r))
    return jr, pick


def mutations(rng, name, r):
    """Yield mutated copies of recipe `r`."""
    for k in list(r.keys()):
        c = copy.deepcopy(r)
        del c[k]
        yield c
        for j in JUNK:
            c = copy.deepcopy(r)
            c[k] = copy.deepcopy(j)
            yield c
    c = copy.deepcopy(r)
    c["unknown_key"] = 1
    yield c
    c = copy.deepcopy(r)
    c["type"] = r["type"].replace("minecraft:", "")
    yield c
    c = copy.deepcopy(r)
    c["type"] = r["type"].upper()
    yield c
    for cat in CATEGORIES:
        c = copy.deepcopy(r)
        c["category"] = cat
        yield c
    for g in GROUPS:
        c = copy.deepcopy(r)
        c["group"] = g
        yield c
    t = r["type"]
    ingredient_keys = [k for k in ("ingredient", "input", "material", "template", "base", "addition", "target", "dye", "source", "banner", "map",
                                   "left", "right", "front", "back", "shell", "fuel", "star", "trail", "twinkle") if k in r]
    for k in ingredient_keys:
        for v in ING_VARIANTS:
            c = copy.deepcopy(r)
            c[k] = copy.deepcopy(v)
            yield c
    if "ingredients" in r:
        for v in ING_VARIANTS:
            for form in ("list", "single"):
                c = copy.deepcopy(r)
                c["ingredients"] = [copy.deepcopy(v)] if form == "list" else copy.deepcopy(v)
                yield c
            c = copy.deepcopy(r)
            c["ingredients"] = [copy.deepcopy(v)] + c["ingredients"][:1]
            yield c
        for n in (0, 1, 2, 9, 10):
            c = copy.deepcopy(r)
            c["ingredients"] = ["minecraft:stone"] * n
            yield c
    if "result" in r:
        for v in RES_VARIANTS:
            c = copy.deepcopy(r)
            c["result"] = copy.deepcopy(v)
            yield c
    if t == "minecraft:crafting_shaped":
        for p in SHAPED_PATTERNS:
            for kk in SHAPED_KEYS[:5] + [{"#": "minecraft:stick", "X": "minecraft:dirt", "A": "minecraft:dirt"}]:
                c = copy.deepcopy(r)
                c["pattern"] = copy.deepcopy(p)
                c["key"] = copy.deepcopy(kk)
                yield c
        for kk in SHAPED_KEYS:
            c = copy.deepcopy(r)
            c["key"] = copy.deepcopy(kk)
            yield c
        for v in (True, False, 1, "true", None):
            c = copy.deepcopy(r)
            c["show_notification"] = v
            yield c
    if t in ("minecraft:smelting", "minecraft:blasting", "minecraft:smoking", "minecraft:campfire_cooking"):
        for v in COOK_NUMS:
            c = copy.deepcopy(r)
            c["cookingtime"] = v
            yield c
        for v in XP_NUMS:
            c = copy.deepcopy(r)
            c["experience"] = v
            yield c
    if t == "minecraft:smithing_trim":
        for v in PATTERNS:
            c = copy.deepcopy(r)
            c["pattern"] = v
            yield c
    if t == "minecraft:crafting_transmute":
        for mc in (1, 2, 0, -1, {"min": 1, "max": 3}, {"min": 3, "max": 1}, {"min": 1}, [1, 2], "x", None):
            c = copy.deepcopy(r)
            c["material_count"] = mc
            yield c
        for v in (True, False, 1, None):
            c = copy.deepcopy(r)
            c["add_material_count_to_result"] = v
            yield c


def structural(rng):
    """Whole-file problems and hand-written recipes of every type."""
    texts = [
        "", " ", "{", "}", "[]", "null", "1", "\"x\"", "{}", "{\"type\":null}", "{\"type\":1}", "{\"type\":[]}", "{\"type\":\"\"}",
        "{\"type\":\"minecraft:nonexistent\"}", "{\"type\":\"nonexistent\"}", "{\"type\":\"minecraft:crafting_shaped\"}",
        "{\"type\":\"minecraft:stonecutting\",\"ingredient\":\"minecraft:stone\",\"result\":{\"id\":\"minecraft:stone_slab\",\"count\":2},}",
        "{\"type\":\"minecraft:stonecutting\",\"type\":\"minecraft:stonecutting\",\"ingredient\":\"minecraft:stone\",\"result\":{\"id\":\"minecraft:stone_slab\"}}",
        "{\"type\":\"minecraft:stonecutting\",\"ingredient\":\"minecraft:stone\",\"ingredient\":\"minecraft:dirt\",\"result\":{\"id\":\"minecraft:stone_slab\"}}",
        "// c\n{\"type\":\"minecraft:stonecutting\",\"ingredient\":\"minecraft:stone\",\"result\":{\"id\":\"minecraft:stone_slab\"}}",
        "{\"type\":\"minecraft:stonecutting\",\"ingredient\":\"minecraft:stone\",\"result\":{\"id\":\"minecraft:stone_slab\",\"count\":NaN}}",
        "{\"type\":\"minecraft:stonecutting\",\"ingredient\":\"minecraft:stone\",\"result\":{\"id\":\"minecraft:stone_slab\",\"count\":0x2}}",
        "{'type':'minecraft:stonecutting','ingredient':'minecraft:stone','result':{'id':'minecraft:stone_slab'}}",
        "﻿{\"type\":\"minecraft:stonecutting\",\"ingredient\":\"minecraft:stone\",\"result\":{\"id\":\"minecraft:stone_slab\"}}",
        "{\"type\":\"minecraft:stonecutting\",\"ingredient\":\"minecraft:stone\",\"result\":{\"id\":\"minecraft:stone_slab\"}} {}",
        "{\"type\":\"minecraft:stonecutting\",\"ingredient\":\"minecraft:stone\",\"result\":{\"id\":\"minecraft:stone_slab\"}}\n\n",
        "{\"type\":\"minecraft:stonecutting\",\"ingredient\":\"minecraft:stone\",\"result\":{\"id\":\"minecraft:stone_slab\",\"count\":2}}",
        "{\"type\":\"minecraft:stonecutting\",\"ingredient\":\"minecraft:stone\",\"result\":{\"id\":\"minecraft:stone_slab\",\"count\":2e0}}",
        "{\"type\":\"minecraft:stonecutting\",\"ingredient\":\"minecraft:stone\",\"result\":{\"id\":\"minecraft:stone_slab\",\"count\":1.0}}",
        "{\"type\":\"minecraft:stonecutting\",\"ingredient\":\"minecraft:stone\",\"result\":{\"id\":\"minecraft:stone_slab\",\"count\":4294967297}}",
        "{\"type\":\"minecraft:stonecutting\",\"ingredient\":\"minecraft:stone\",\"result\":{\"id\":\"minecraft:stone_slab\",\"count\":256}}",
        "{\"type\":\"minecraft:stonecutting\",\"ingredient\":\"minecraft:stone\",\"result\":{\"id\":\"minecraft:stone_slab\",\"count\":99}}",
    ]
    for t in texts:
        yield t
    # result components with typed values (valid and invalid)
    comps = [
        {"minecraft:enchantments": {"minecraft:sharpness": 3}}, {"minecraft:enchantments": {"minecraft:nonexistent": 1}},
        {"minecraft:enchantments": {"minecraft:sharpness": 99999}}, {"minecraft:enchantments": {"minecraft:sharpness": 0}},
        {"minecraft:custom_name": {"text": "x"}}, {"minecraft:custom_name": 5}, {"minecraft:custom_name": ""},
        {"minecraft:repair_cost": -1}, {"minecraft:repair_cost": 5}, {"minecraft:max_stack_size": 0}, {"minecraft:max_stack_size": 65},
        {"minecraft:max_stack_size": 100}, {"minecraft:damage": -1}, {"minecraft:damage": 3}, {"minecraft:damage": 2.5},
        {"minecraft:lore": ["a", "b"]}, {"minecraft:lore": "a"}, {"minecraft:rarity": "epic"}, {"minecraft:rarity": "bogus"},
        {"minecraft:unbreakable": {}}, {"minecraft:unbreakable": {"show_in_tooltip": False}}, {"minecraft:unbreakable": 1},
        {"minecraft:custom_data": {"a": 1}}, {"minecraft:custom_data": "x"}, {"minecraft:dyed_color": 255}, {"minecraft:dyed_color": {"rgb": 255}},
        {"minecraft:potion_contents": {"potion": "minecraft:water"}}, {"minecraft:potion_contents": {"potion": "minecraft:nonexistent"}},
        {"!minecraft:damage": {}}, {"!minecraft:nonexistent": {}}, {"minecraft:enchantment_glint_override": True},
        {"minecraft:enchantment_glint_override": "x"}, {"minecraft:fire_resistant": {}}, {"minecraft:item_name": {"text": "n"}},
        {"minecraft:custom_model_data": {"floats": [1.0]}}, {"minecraft:trim": {"material": "minecraft:copper", "pattern": "minecraft:sentry"}},
        {"minecraft:trim": {"material": "minecraft:nonexistent", "pattern": "minecraft:sentry"}},
    ]
    for kind in ("stonecutting", "shapeless", "smelting"):
        for cc in comps:
            r = {"id": "minecraft:diamond_sword", "count": 1, "components": cc}
            if kind == "stonecutting":
                yield json.dumps({"type": "minecraft:stonecutting", "ingredient": "minecraft:stone", "result": r})
            elif kind == "shapeless":
                yield json.dumps({"type": "minecraft:crafting_shapeless", "ingredients": ["minecraft:stone"], "result": r})
            else:
                yield json.dumps({"type": "minecraft:smelting", "ingredient": "minecraft:stone", "result": r, "cookingtime": 10})
    # smithing recipes with missing / optional template and addition, trim without template, transform with tag base
    for tmpl in (True, False):
        for add in (True, False):
            r = {"type": "minecraft:smithing_transform", "base": "minecraft:diamond_axe", "result": {"id": "minecraft:netherite_axe"}}
            if tmpl:
                r["template"] = "minecraft:netherite_upgrade_smithing_template"
            if add:
                r["addition"] = "#minecraft:netherite_tool_materials"
            yield json.dumps(r)
            r2 = {"type": "minecraft:smithing_trim", "base": "#minecraft:trimmable_armor", "pattern": "minecraft:sentry"}
            if tmpl:
                r2["template"] = "minecraft:sentry_armor_trim_smithing_template"
            if add:
                r2["addition"] = "#minecraft:trim_materials"
            yield json.dumps(r2)
    # cooking minimal
    for t in ("smelting", "blasting", "smoking", "campfire_cooking"):
        for extra in ({}, {"cookingtime": 100}, {"experience": 0.1}, {"cookingtime": 100, "experience": 0.1}):
            r = {"type": "minecraft:" + t, "ingredient": "minecraft:stone", "result": {"id": "minecraft:dirt"}}
            r.update(extra)
            yield json.dumps(r)
    # specials: every type with the data fields, with fields missing, and unknown specials
    for t in ("crafting_special_armordye", "crafting_special_bannerduplicate", "crafting_special_bookcloning", "crafting_special_firework_rocket",
              "crafting_special_firework_star", "crafting_special_firework_star_fade", "crafting_special_mapcloning", "crafting_special_mapextending",
              "crafting_special_repairitem", "crafting_special_shielddecoration", "crafting_special_tippedarrow", "crafting_special_suspiciousstew",
              "crafting_special_unknown", "crafting_special_", "crafting_special"):
        yield json.dumps({"type": "minecraft:" + t})
        yield json.dumps({"type": "minecraft:" + t, "category": "misc"})
        yield json.dumps({"type": "minecraft:" + t, "category": "bogus"})
        yield json.dumps({"type": "minecraft:" + t, "group": "g", "result": {"id": "minecraft:stone"}})


def corpus():
    rng = random.Random(0x5EC1)
    jr, pick = base_recipes()
    for name, r in jr.items():
        yield line(json.dumps(r))
    for t in sorted(pick):
        # the first two distinct files per type are mutated
        for name, r in pick[t][:2]:
            for m in mutations(rng, name, r):
                yield line(json.dumps(m))
    for t in structural(rng):
        yield line(t)
