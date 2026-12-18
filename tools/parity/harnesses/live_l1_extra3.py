"""Live L1 extra headline scenarios 3 (vanilla vs Pumpkin, bot): command suggestions (CMD-03c/03d), NBT selector predicates (CMD-11d), campfire water/rain (ITEM-09j). Same scenario DSL as
live_items.py (`tools/parity/live_lib.py`, METHODS.md "Writing a live scenario"); `LIVE_ONLY=<name,...>`, `LIVE_TICKS=n`."""
import json
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[0]))
sys.path.insert(0, str(HERE.parents[0] / "bot"))
import live_lib as L  # noqa: E402
import live_misc2 as M  # noqa: E402
import live_misc3 as M3  # noqa: E402

NAME = "live_l1_extra3"
AREA = "L1 extra live headline scenarios 3: command suggestions for time/place (live, bot)"

RULES = dict(difficulty="normal", time=6000)

# ITEM-08g: a data pack recipe with the id of a built-in one replaces it (`data/minecraft/recipe/crafting_table.json`)
DATAPACKS = {"l1_recipe": {"pack.mcmeta": json.dumps({"pack": {"description": "l1_recipe", "min_format": 121, "max_format": 121}}),
                           "data/minecraft/recipe/crafting_table.json": json.dumps(
                               {"type": "minecraft:crafting_shapeless", "category": "misc",
                                "ingredients": ["minecraft:stick"], "result": {"id": "minecraft:crafting_table", "count": 3}}),
                           # ITEM-08h: a result with a component value and a component removal ("!" = remove the item's default)
                           "data/l1/recipe/stripped_sword.json": json.dumps(
                               {"type": "minecraft:crafting_shapeless", "category": "misc", "ingredients": ["minecraft:coal"],
                                "result": {"id": "minecraft:iron_sword",
                                           "components": {"!minecraft:attribute_modifiers": {}, "minecraft:damage": 7}}})}}

SUGGEST = ["time set ", "time set n", "time of minecraft:overworld set ", "time query ",
           "time of minecraft:overworld query ", "place template minecraft:vil"]  # the full template list has 1514 ids in Pumpkin vs 1511 in vanilla (KNOWN_ISSUES)


def cmd03d_time_place_suggestions(S):
    """CMD-03d. An op bot asks for tab completions of `/time set <marker>`, `/time of <timeline> set|query`, `/time query
    <timeline>` and `/place template <id>`; the `command_suggestions` replies (transaction id, start, length, count, the 8
    alphabetically first texts, tooltip count) are compared per tick. Deterministic."""
    S.rules(**RULES)
    bot = S.bot("Sg", 0.5, 0, 0.5)
    S.cmd("op {bot:Sg}", tick=1)
    for i, text in enumerate(SUGGEST):
        S.at(5 + 3 * i, lambda T, text=text, i=i: T.bot(bot).suggest(text, 100 + i))
    S.watch(bot, None, "present", events=("command_suggestions",), event_shift=3)


SUGGEST_RECIPE = ["recipe give @s ", "recipe give @s minecraft:crafting_t", "recipe take @s minecraft:iron_",
                  "recipe give @s minecraft:acacia_", "advancement grant @s only minecraft:story/",
                  "execute if predicate ", "execute if predicate minecraft:"]


def cmd03c_recipe_predicate_suggestions(S):
    """CMD-03c. An op bot asks for tab completions of `/recipe give|take @s <recipe>` (recipe ids), `/advancement grant @s
    only <id>` and `/execute if predicate <id>` (no data pack predicate is loaded: nothing to suggest); the
    `command_suggestions` replies (start, length, count, the first texts, tooltip count) are compared per tick, then
    probes store the success of `/execute if predicate minecraft:not_there` and `/recipe give @s minecraft:not_there` (parse
    validation of an unknown id: the whole command fails on both servers, nothing is stored) and of `/recipe give|take` of two
    built-in ids (a recipe whose id differs from its result: `iron_ingot_from_nuggets`; a second give / take fails). Deterministic."""
    S.rules(**RULES)
    bot = S.bot("Sr", 0.5, 0, 0.5)
    S.cmd("op {bot:Sr}", tick=1)
    for i, text in enumerate(SUGGEST_RECIPE):
        S.at(5 + 3 * i, lambda T, text=text, i=i: T.bot(bot).suggest(text, 200 + i))
    S.watch(bot, None, "present", events=("command_suggestions",), event_shift=3)
    ps = [_probe(S, i) for i in range(7)]
    _store(S, ps[0], 30, "if predicate minecraft:not_there")
    _store(S, ps[1], 31, "run recipe give {bot:Sr} minecraft:not_there")
    # built-in recipes (not `crafting_table`: its `unlock_right_away` advancement gives it at join, at a tick that differs
    # between the servers): give (count 1), give again (nothing new: fails, 0), take (1), take again (fails, 0)
    _store(S, ps[2], 32, "run recipe give {bot:Sr} minecraft:acacia_boat")
    _store(S, ps[3], 33, "run recipe give {bot:Sr} minecraft:acacia_boat")
    _store(S, ps[4], 34, "run recipe take {bot:Sr} minecraft:acacia_boat")
    _store(S, ps[5], 35, "run recipe take {bot:Sr} minecraft:acacia_boat")
    _store(S, ps[6], 36, "run recipe give {bot:Sr} minecraft:iron_ingot_from_nuggets")


def _probe(S, n):
    return S.summon("zombie", -6.5 + n, 0, 6.5, "NoAI:1b,PersistenceRequired:1b,Silent:1b,Invulnerable:1b,Rotation:[180f,0f]",
                    label=f"dp{n}_{S.idx}")


def _store(S, p, tick, expr, how="result"):
    """Store a command result in the probe's pitch (`Rotation[1]`; AbsorptionAmount is clamped by mobs at random ticks)."""
    S.cmd(f"execute store {how} entity {M.U(p)} Rotation[1] float 1 {expr}", tick=tick)
    S.record(p, "Rotation[1]", mode="final")


def cmd11d_nbt_selector_predicates(S):
    """CMD-11d. `@e[nbt=...]` predicates on NoAI cows (Health 5f, Air 300s, Tags, Invulnerable 0b): float vs int vs double
    literals of the same value, short vs int, a list subset, an empty list, a boolean written as 0b / false / 1b, a value
    that differs, and a compound with a non-matching nested key; probes store `success` of `if entity @e[tag=c11,nbt=...]`
    (1 or 0). A malformed range-like compound stores nothing (0 on both). Deterministic."""
    S.rules(**RULES)
    S.bot("Sn", 0.5, 0, 0.5)
    S.summon("cow", 2.5, 0, 3.5, "NoAI:1b,PersistenceRequired:1b,Silent:1b,Health:5f,Tags:[\"c11\",\"c11b\"]")
    exprs = ["Health:5f", "Health:5", "Health:5d", "Health:5.0", "Health:4f", "Air:300s", "Air:300", "Tags:[\"c11\"]",
             "Tags:[]", "Invulnerable:0b", "Invulnerable:false", "Invulnerable:1b", "Health:{min:4f}", "Fire:-1s"]
    for i, e in enumerate(exprs):
        p = _probe(S, i)
        _store(S, p, 5 + i, "if entity @e[tag=c11,nbt={%s}]" % e, how="success")


def item09j_campfire_water(S):
    """ITEM-09j. Campfires (lit, with a log row set by `setblock`) next to a water source placed beside them, with water
    placed above, under rain, and a waterlogged one placed by `setblock`: the block states (lit, waterlogged, signal fire)
    at ticks 6, 12, 30 and 60 as the bot sees them. Water spreading from a waterlogged campfire is a known open
    difference (KNOWN_ISSUES 24 b), so the waterlogged cell only checks its own state. Unverified: whether the arena's
    biome rains."""
    S.rules(**RULES)
    bot = S.bot("Cf", 0.5, 0, 0.5)
    cells = [(-6, "campfire[lit=true]"), (-3, "campfire[lit=true]"), (0, "campfire[lit=true]"), (3, "campfire[lit=true,waterlogged=true]")]
    for x, st in cells:
        S.block(x, -1, 5, "stone")
        S.block(x, 0, 5, st)
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~-5 ~ ~5 minecraft:water", tick=4)     # water beside the first
    S.cmd("execute positioned {x0} {y0} {z0} run setblock ~-3 ~1 ~5 minecraft:water", tick=4)     # water above the second
    S.cmd("weather rain", tick=8)
    S.watch(bot, None, *[S.blk(x, 0, 5) for x, _ in cells], S.blk(-3, 1, 5), mode="shift", shift=1)


def item08g_datapack_recipe_override(S):
    """ITEM-08g. The data pack `l1_recipe` replaces the built-in recipe `minecraft:crafting_table` (four planks) by a
    shapeless one stick -> 3 crafting tables. A bot in the 2x2 inventory grid puts one stick into the grid (the result slot
    must show 3 crafting tables), takes it back, then lays four oak planks in the grid (the built-in recipe is gone: no
    result). The result slot (0), the grid slots and the cursor are compared per tick, and the recipe book after taking
    the result. Deterministic."""
    S.rules(**RULES)
    bot = S.bot("Ro", 0.5, 0, 0.5)
    M3.give(S, bot, "hotbar.0", "stick", tick=1)
    M3.give(S, bot, "hotbar.1", "oak_planks 4", tick=1)
    M3.click(S, bot, 4, 36)             # pick up the stick
    M3.click(S, bot, 5, 1)              # into grid slot 1: result appears
    M3.click(S, bot, 8, 1)              # back to the cursor
    M3.click(S, bot, 9, 36)             # and into the hotbar slot
    M3.click(S, bot, 10, 37)            # pick up the planks
    for i, slot in enumerate((1, 2, 3, 4)):
        M3.click(S, bot, 11 + i, slot, 1)   # one plank per grid slot: no recipe
    S.watch(bot, None, *[f"slot.{n}" for n in range(0, 5)], "slot.36", "slot.37", mode="tick",
            events=("container_set_slot",), event_ignore=("state",), event_shift=1,
            event_known=('"item": null, "slot": 0}',
                         "D126: vanilla `CraftingMenu.slotChangedCraftingGrid` sends the result slot packet on EVERY grid change, even an empty "
                         "result; Pumpkin sends the result slot only when it differs from what the client has (the slot values per tick agree)"))
    S.record(bot, "recipeBook", mode="final")


def item08h_recipe_result_component_removal(S):
    """ITEM-08h. The data pack recipe `l1:stripped_sword` (coal -> iron sword with `damage` 7 and the default
    `attribute_modifiers` removed by `"!minecraft:attribute_modifiers"`): a bot lays a coal into the 2x2 grid; the result
    slot (0) holds the sword as vanilla builds it (the removal is part of the item's component patch), then takes the
    result. Slot values and `container_set_slot` packets per tick. Deterministic."""
    S.rules(**RULES)
    bot = S.bot("Rr", 0.5, 0, 0.5)
    M3.give(S, bot, "hotbar.0", "coal", tick=1)
    M3.click(S, bot, 4, 36)             # pick up the coal
    M3.click(S, bot, 5, 1)              # into grid slot 1: the result appears
    M3.click(S, bot, 8, 0)              # take the result onto the cursor
    M3.click(S, bot, 10, 37)            # and into the hotbar
    S.watch(bot, None, *[f"slot.{n}" for n in range(0, 5)], "slot.36", "slot.37", mode="tick",
            events=("container_set_slot",), event_ignore=("state",), event_shift=1)


SCENARIOS = [("item08h_recipe_result_component_removal", item08h_recipe_result_component_removal, 20),
             ("cmd03d_time_place_suggestions", cmd03d_time_place_suggestions, 40),
             ("cmd03c_recipe_predicate_suggestions", cmd03c_recipe_predicate_suggestions, 45),
             ("cmd11d_nbt_selector_predicates", cmd11d_nbt_selector_predicates, 30),
             ("item09j_campfire_water", item09j_campfire_water, 70),
             ("item08g_datapack_recipe_override", item08g_datapack_recipe_override, 24)]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
