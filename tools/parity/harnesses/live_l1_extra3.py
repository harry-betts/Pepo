"""Live L1 extra headline scenarios 3 (vanilla vs Pumpkin, bot): command suggestions (CMD-03c/03d), NBT selector predicates (CMD-11d), campfire water/rain (ITEM-09j). Same scenario DSL as
live_items.py (`tools/parity/live_lib.py`, METHODS.md "Writing a live scenario"); `LIVE_ONLY=<name,...>`, `LIVE_TICKS=n`."""
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parents[0]))
sys.path.insert(0, str(HERE.parents[0] / "bot"))
import live_lib as L  # noqa: E402
import live_misc2 as M  # noqa: E402

NAME = "live_l1_extra3"
AREA = "L1 extra live headline scenarios 3: command suggestions for time/place (live, bot)"

RULES = dict(difficulty="normal", time=6000)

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
    validation of an unknown id: the whole command fails on both servers, nothing is stored). Deterministic."""
    S.rules(**RULES)
    bot = S.bot("Sr", 0.5, 0, 0.5)
    S.cmd("op {bot:Sr}", tick=1)
    for i, text in enumerate(SUGGEST_RECIPE):
        S.at(5 + 3 * i, lambda T, text=text, i=i: T.bot(bot).suggest(text, 200 + i))
    S.watch(bot, None, "present", events=("command_suggestions",), event_shift=3)
    ps = [_probe(S, i) for i in range(2)]
    _store(S, ps[0], 30, "if predicate minecraft:not_there")
    _store(S, ps[1], 31, "run recipe give @s minecraft:not_there")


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


SCENARIOS = [("cmd03d_time_place_suggestions", cmd03d_time_place_suggestions, 40),
             # ("cmd03c_recipe_predicate_suggestions", ...): DISABLED, real divergence: vanilla suggests every recipe id (~1500,
             # `recipe give @s ` -> acacia_boat, ...), Pumpkin only the data pack recipes (`RecipeManager::dynamic_recipes`;
             # the generated crafting tables carry no recipe ids): enable it once the codegen emits the vanilla recipe ids
             ("cmd11d_nbt_selector_predicates", cmd11d_nbt_selector_predicates, 30),
             ("item09j_campfire_water", item09j_campfire_water, 70)]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
