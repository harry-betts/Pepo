"""Brigadier completion suggestions (replacement range, count, order, texts) at the end of a line: vanilla
`CommandDispatcher.getCompletionSuggestions` (all-permission source, same CommandBuildContext as command_parse) vs
Pumpkin `suggest_with_range`. The corpus is derived from the command_parse corpus: every line is cut at each token
boundary (empty last token after a space), plus the first one and two characters of every token (partial last token),
plus the full line. Registries that suggest thousands of ids are compared by count + digest + first 12 texts.
CS_LIMIT=<n> keeps only the first n corpus lines (smoke slice)."""
import os
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
sys.path.insert(0, str(Path(__file__).resolve().parent))
import command_parse  # noqa: E402

NAME = "command_suggest"
AREA = "pumpkin-command suggestions: range, order and texts (default dispatcher, console-like source)"
ORACLE = "CommandSuggestOracle"
PROBE = "command_suggest"

# Documented exclusion set (same unregistered commands as command_parse); see DEVIATIONS.md.
EXCLUSION_NOTE = (command_parse.EXCLUSION_NOTE + "; D131: oracle-stub limits for `recipe give|take @s <partial>` (no isSpecial recipes in the stub), "
                  "`execute if|unless predicate foo:bar ` (no data pack predicate registry) and D32 `gamerule <partial>` (max_minecart_speed feature flag)")


UNAVAILABLE_NOTE = ("suggestion providers that read ServerLevel/registry access/advancements/functions/loot tables of a running server; "
                    "the oracle source has a stub server with an empty player list, scoreboard and boss bars only")


def oracle_unavailable(vanilla_line):
    return vanilla_line.startswith("<throw")


ROOT_LIST_NOTE = ("completion lists of the root command names (a bare partial first token, `execute ... run <cmd>`, `return run <cmd>`) differ "
                  "by the documented command set deviation: Pumpkin-only plugin/plugins/pumpkin/raid, missing jfr/perf and /test subcommands")


def root_list(case):
    import re
    line = case.lstrip("/")
    return " " not in line or re.search(r"(^| )run [^ ]*$", line) is not None


# Narrow documented exclusions (DEVIATIONS D131, D132), counted in every run: the oracle stub's recipe manager lacks the 24 isSpecial recipes
# and its predicate registry parse, and its feature flags are all on (`datapack enable ` lists the three experimental feature packs a real server hides); `max_minecart_speed` is only a feature-flagged rule of the all-flags oracle (D32).
# The live equivalents (`live_l1_extra3` `cmd03c_recipe_predicate_suggestions`, CMD-03c) compare these against a real vanilla server.


def stub_limited(case):
    import re
    return re.fullmatch(r"(recipe (give|take) (@s|1)( \S*)?|datapack enable |execute (if|unless) predicate foo:bar |gamerule( \S*)?)", case.lstrip("/")) is not None


def excluded(case):
    return command_parse.excluded(case) or root_list(case) or case.startswith("test ") or stub_limited(case)


BLOCK_PREFIXES = ["setblock ~ ~ ~ ", "execute if block ~ ~ ~ ", "fill ~ ~ ~ ~ ~ ~ ", "fill ~ ~ ~ ~ ~ ~ stone replace ",
                  "clone ~ ~ ~ ~ ~ ~ ~ ~ ~ filtered "]
BLOCK_SUFFIXES = ["", "o", "minecraft:", "minecraft:o", "oak_log", "oak_log[", "oak_log[a", "oak_log[axis", "oak_log[axis=",
                  "oak_log[axis=x", "oak_log[axis=x,", "oak_log[axis=x]", "oak_log[axis=x]{", "oak_log[axis=q", "oak_log[bad=",
                  "oak_log[ ", "chest", "chest{", "chest[", "chest[facing=north]", "chest[facing=north]{", "stone[", "stone{", "stone",
                  "#", "#m", "#minecraft:", "#minecraft:planks", "#minecraft:planks[", "#minecraft:planks{", "oak_stairs[facing=",
                  "oak_stairs[half=top,", "oak_stairs[facing=north,facing=", "oak_stairs[facing=north,", "oak_stairs[waterlogged=",
                  "nosuch", "nosuch[", "#nosuch", "lever[", "lever[powered=", "lever[powered=t", "redstone_wire[north=",
                  "oak_sign[", "oak_sign{", "furnace{", "furnace[lit=true]{"]
ITEM_PREFIXES = ["give @s ", "clear @s ", "item replace entity @s weapon.mainhand with "]
ITEM_SUFFIXES = ["", "d", "minecraft:d", "minecraft:", "diamond_sword", "diamond_sword[", "diamond_sword[d", "diamond_sword[damage",
                 "diamond_sword[minecraft:d", "diamond_sword[damage=", "diamond_sword[!", "diamond_sword[!d", "diamond_sword[damage=1,",
                 "diamond_sword[damage=1]", "diamond_sword[damage=1] ", "diamond_sword{", "nosuch", "nosuch[", "#", "#m", "#minecraft:",
                 "#minecraft:swords", "#minecraft:swords[", "#nosuch", "*", "*[", "*[d", "*[damage", "*[damage~", "*[damage=",
                 "diamond_sword[damage~", "diamond_sword[count"]
SOUND_LINES = ["playsound ", "playsound e", "playsound minecraft:", "playsound minecraft:entity.pig.", "playsound minecraft:entity.pig.ambient ",
               "playsound minecraft:entity.pig.ambient m", "playsound minecraft:entity.pig.ambient master ", "stopsound @s ", "stopsound @s master ",
               "stopsound @s master minecraft:", "stopsound @s master minecraft:e", "stopsound @s * ", "stopsound @s * minecraft:entity.pig",
               "playsound nosuch ", "playsound entity.pig.ambient master @s ~ ~ ~ 1 1 1"]
OTHER_LINES = ["effect give @s ", "effect give @s m", "effect give @s minecraft:s", "effect clear @s ", "attribute @s ", "attribute @s minecraft:m",
               "summon ", "summon m", "summon minecraft:pi", "particle ", "particle minecraft:fl", "enchant @s ", "enchant @s minecraft:s",
               "damage @s 1 ", "damage @s 1 minecraft:f", "execute if biome ~ ~ ~ ", "execute if biome ~ ~ ~ #", "execute if biome ~ ~ ~ minecraft:p",
               "locate structure ", "locate structure minecraft:v", "locate structure #", "locate biome ", "locate poi ", "fillbiome ~ ~ ~ ~ ~ ~ ",
               "fillbiome ~ ~ ~ ~ ~ ~ minecraft:plains replace ", "place feature ", "place structure ", "place template ", "place jigsaw ",
               "gamerule ", "gamerule m", "difficulty ", "gamemode ", "defaultgamemode ", "weather ", "time ", "time set ", "time of ",
               "tick ", "tick rate ", "tick step ", "tick sprint ", "teleport @s ", "tp @s ~ ~ ~ facing entity @s ", "data get ", "data modify ",
               "scoreboard objectives add o ", "scoreboard objectives setdisplay ", "scoreboard players ", "team ", "bossbar ", "bossbar set ",
               "advancement grant @s ", "recipe give @s ", "loot ", "loot give @s ", "xp add @s 1 ", "xp query @s ", "item ", "item replace entity @s ",
               "item modify ", "spawnpoint @s ~ ~ ~ ", "worldborder ", "kill ", "clear ", "give ", "swing ", "rotate @s ", "ride @s ", "dialog show @s ",
               "trigger ", "function ", "datapack enable ", "stopwatch ", "waypoint ", "version ", "help ", "help t", "pardon ", "whitelist ", "op ",
               "deop ", "ban ", "kick ", "list ", "save-all ", "setidletimeout ", "transfer ", "me ", "msg ", "tellraw ", "title ", "random ", "return "]


def corpus(fresh=False):
    seen, out = set(), []

    def add(s):
        if s not in seen:
            seen.add(s)
            out.append(s)

    for line in command_parse.corpus(fresh):
        if not line.strip() or len(line) > 160 or "\n" in line:
            continue
        add(line)
        i = 0
        while True:
            j = line.find(" ", i)
            if j < 0:
                break
            add(line[: j + 1])
            nxt = line.find(" ", j + 1)
            tok = line[j + 1 : nxt if nxt >= 0 else len(line)]
            for k in (1, 2):
                if len(tok) > k:
                    add(line[: j + 1] + tok[:k])
            i = j + 1
        first = line.split(" ")[0]
        for k in (1, 2):
            if len(first) > k:
                add(first[:k])
    for bp in BLOCK_PREFIXES:
        for bs in BLOCK_SUFFIXES:
            add(bp + bs)
    for ip in ITEM_PREFIXES:
        for isx in ITEM_SUFFIXES:
            add(ip + isx)
    for ln in SOUND_LINES + OTHER_LINES:
        add(ln)
    add("")
    add("/")
    lim = int(os.environ.get("CS_LIMIT", "0"))
    return out[:lim] if lim else out
