"""Brigadier parse results (matched node chain, remaining input, per-node errors with cursor and translation key) of a
large generated command corpus: vanilla's dispatcher (all permissions, dedicated server commands) vs Pumpkin's default
dispatcher. Covers every command path of the vanilla tree with valid values, with one bad value per argument, with
trailing garbage, and a value-pool stress test per argument type."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import lab  # noqa: E402

NAME = "command_parse"
AREA = "pumpkin-command parsing, argument types and error keys (default dispatcher)"
ORACLE = "CommandParseOracle"
PROBE = "command_parse"

# Intentionally NOT registered in Pumpkin (DEVIATIONS.md, KNOWN_ISSUES #19): vanilla development/profiling commands.
# A mismatching case of these is reported under "documented exclusion set", never silently dropped.
EXCLUDED_COMMANDS = {"jfr", "perf"}
EXCLUDED_TEST_SUBCOMMANDS = {"create", "pos", "clearall", "clearthat", "clearthese", "resetclosest", "resetthat", "resetthese",
                             "runclosest", "runthat", "runthese", "runfailed", "runmultiple", "verify", "locate", "export",
                             "exportclosest", "exportthat", "exportthese", "stop-unregistered"}
EXCLUSION_NOTE = "/gamerule max_minecart_speed (D32), /jfr, /perf and the /test subcommands " + ", ".join(sorted(EXCLUDED_TEST_SUBCOMMANDS - {"stop-unregistered"})) + " (not registered)"


def excluded(case):
    t = case.lstrip("/").split()
    if not t:
        return False
    if t[0] == "gamerule" and len(t) > 1 and t[1].removeprefix("minecraft:") == "max_minecart_speed":
        return True  # D32: feature flagged rule, the oracle enables every flag
    return t[0] in EXCLUDED_COMMANDS or (t[0] == "test" and len(t) > 1 and t[1] in EXCLUDED_TEST_SUBCOMMANDS)


# value pools per argument type class: GOOD values first (the first one is used to fill paths), then edge/bad values
SEL = ["@a[distance=..5]", "@e[type=zombie,limit=1]", "@e[type=!player,sort=nearest]", "@a[x=1,y=2,z=3,dx=4]", "@e[scores={a=1..5}]",
       "@e[nbt={a:1b}]", "@e[tag=a,tag=!b]", "@e[team=red]", "@a[gamemode=creative]", "@a[level=3..]", "@e[predicate=foo:bar]",
       "@e[advancements={a=true}]", "@e[x_rotation=0..90]", '@a[name="x y"]', "@a[limit=0]", "@a[unknown=1]", "@a[", "@a[]",
       "@a[type=]", "@e[type=#minecraft:skeletons]", "Steve", "00000000-0000-0000-0000-000000000001", "@x", "@", "",
       "nobody at all", "@a[distance=5..1]", "@a[sort=bogus]", "@a[type=zombie,type=!zombie]", "@a[limit=1,limit=2]", "@p[distance=..1,x=0]",
       "@s[type=player]", "@n[type=zombie]", "@r[type=player]", "@e[dx=1.5,dy=2,dz=-3]", "@a[gamemode=!survival]", "@a[level=..5]",
       "@a[x_rotation=-90..90,y_rotation=0..]", "@e[scores={a=..1,b=2..}]", "@a[team=]", "@a[team=!]", "@e[tag=]", "@e[nbt={}]"]
POOLS = {
    "EntityArgument": ["@s", "@a", "@e", "@p", "@r", "@n", *SEL],
    "ScoreHolderArgument": ["Steve", "*", "@a", "#fake", "a b", "", "@e[type=zombie]", "@s", "@a[", "x", "**", "*a"],
    "GameProfileArgument": ["Steve", "@a", "@e", "00000000-0000-0000-0000-000000000001", "", "@a[limit=1]", "a b", "@s"],
    "BlockPosArgument": ["~ ~ ~", "1 2 3", "~1 ~-2 ~3", "^ ^ ^", "^1 ^2 ^3", "1 ~ ^", "~ ~", "1 2", "a b c", "1.5 2 3", "", "~ ~ ~ ~",
                         "99999999999 0 0", "~-1 ~ ~", "-0 -0 -0", "~.5 ~ ~", "1  2  3", "0 0 0x", "^ ~ ~", "^-1 ^ ^"],
    "Vec3Argument": ["1 2 3", "~ ~ ~", "1.5 2.5 3.5", "^1 ^ ^", "1 2", "~1.5 ~ ~", ".5 .5 .5", "1. 2. 3.", "1e2 0 0", "a b c", "~ ~ ^", "NaN 0 0"],
    "Vec2Argument": ["1 2", "~ ~", "~1.5 ~", "1", "^ ^", "a b", "1 2 3", ""],
    "ColumnPosArgument": ["1 2", "~ ~", "~1 ~-2", "^ ^", "1", "a b", ""],
    "RotationArgument": ["0 0", "~ ~", "90 -45", "~10 ~-10", "^ ^", "1", "a b", "999999999999 0", "0 0 0"],
    "NbtPathArgument": ["a", "a.b", "a[0]", "a[{b:1}]", "a{b:1}", "{a:1}", '"a b"', "a.", "a[", "a[]", "", "[0]", "a..b", "a[-1]", "a[0].b[1]", "{}", "a{}", "a[{}]"],
    "NbtTagArgument": ["{}", "{a:1}", '{a:1b,b:"x"}', "{a:[1,2,3]}", "{a:[I;1,2]}", "{a:}", "{", "1", '"s"', "[1,2]", "{a:1,a:2}", '{"a b":1}',
                       "{a:1.5f,b:2d,c:3L,d:4s,e:5b}", "{a:true}", "{a:1,}", "{,}", "[B;1b,2b]", "[I;1b]", "", "1b", "1.5", "true", "[]", "{a:[]}", "{a:{b:{c:1}}}", "{a:'x'}", "{a:\"\\n\"}", "0x10", "1_0"],
    "CompoundTagArgument": ["{}", "{a:1}", '{a:1b,b:"x"}', "{", "1", "[]", "", "{a:}", "{a:1 b:2}", "{a:1,b:2}"],
    "ComponentArgument": ['"text"', '{"text":"x"}', '["a","b"]', '{"translate":"k"}', "{", "bad", '{"text":1}', "'x'", "text",
                          '{"color":"red","text":"x"}', "true", "12", '{"text":"a","extra":["b"]}', '{"selector":"@a"}', '{"score":{"name":"a","objective":"b"}}',
                          '{"nbt":"a","entity":"@s"}', '{"keybind":"key.jump"}', "", '{"text":"x","bold":"yes"}', "[]", "[1]", '{"text":"x","clickEvent":{"action":"run_command","value":"/x"}}'],
    "StyleArgument": ["{}", '{"color":"red"}', "{color:red}", "{", "x", "", '{"bold":true}', '{"color":"#ff0000"}'],
    "MessageArgument": ["hello", "@a hi", "hello @e[type=", "@s", "", "  ", "@a @e @p", "x @a[distance=..1] y", "@"],
    "IdentifierArgument": ["minecraft:stone", "stone", "MINECRAFT:stone", "a:b:c", "a b", "foo/bar:baz", "a:", "#a:b", ":b", "a-b:c_d", "a:B", "é:x"],
    "ItemArgument": ["stone", "minecraft:stone[damage=1]", "stone{a:1}", 'diamond_sword[enchantments={levels:{"minecraft:sharpness":1}}]', "stone[", "bogus",
                     "stone[bogus=1]", "#minecraft:planks", "stone[!damage]", "stone[damage=abc]", "air", "stone[]", "stone[damage=1,damage=2]", "STONE", "minecraft:", "stone[max_stack_size=64]"],
    "ItemPredicateArgument": ["stone", "#minecraft:planks", "stone[damage=1]", "*", "stone[", "bogus", "stone[damage~1]", "stone[!damage]", "*[damage=1]", "", "stone[count=1..5]"],
    "BlockStateArgument": ["stone", "stone[]", "oak_log[axis=y]", "stone{a:1}", "chest{Items:[]}", "bogus", "stone[bogus=1]", "oak_log[axis=q]", "stone[", "lava[level=3]",
                           "oak_stairs[facing=north,half=top]", "#minecraft:logs", "air", "minecraft:oak_log[axis=x]", "oak_log[axis=x,axis=y]", "STONE"],
    "BlockPredicateArgument": ["stone", "#minecraft:logs", "stone[]", "oak_log[axis=y]", "stone{a:1}", "bogus", "#bogus:tag", "oak_log[axis=q]", "stone[", "", "#minecraft:logs[axis=y]", "stone[axis=x]"],
    "TimeArgument": ["1", "1t", "1s", "1d", "1.5s", "0", "-1", "1x", "t", "", "1d1s", "2147483647", "9999999999d", ".5d", "1.d", "1T"],
    "ObjectiveArgument": ["obj", "bad name!", "", "a.b", "a" * 20, "a+b", "é", "x-y_z", "a:b", "#a"],
    "SlotArgument": ["container.0", "hotbar.1", "weapon.mainhand", "armor.head", "bogus", "container.54", "horse.0", "player.crafting.0", "", "weapon", "container.-1", "contents", "enderchest.26", "villager.7"],
    "SlotSourceArgument": ["container.*", "hotbar.*", "container.0", "weapon.*", "armor.*", "*", "", "bogus.*", "container.1-3", "**"],
    "GameModeArgument": ["survival", "creative", "adventure", "spectator", "bogus", "0", "SURVIVAL", "", "s"],
    "TeamArgument": ["red", "a b", "", "x.y", "a" * 20, "é"],
    "TeamColorArgument": ["red", "dark_red", "reset", "bogus", "", "RED", "#ff0000"],
    "EntityAnchorArgument": ["feet", "eyes", "bogus", "", "FEET"],
    "SwizzleArgument": ["xyz", "xz", "zz", "abc", "", "x", "xx", "XYZ", "yxz"],
    "OperationArgument": ["=", "+=", "-=", "*=", "/=", "%=", "<", ">", "><", "x", "", "==", "+", "=="],
    "ScoreboardSlotArgument": ["sidebar", "list", "below_name", "sidebar.team.red", "bogus", "", "sidebar.team.bogus", "SIDEBAR"],
    "ObjectiveCriteriaArgument": ["dummy", "trigger", "health", "xp", "level", "food", "air", "armor", "deathCount", "playerKillCount", "totalKillCount",
                                  "teamkill.red", "killedByTeam.red", "minecraft.mined:minecraft.stone", "minecraft.custom:minecraft.jump", "bogus", "", "minecraft.mined:", "minecraft.killed:minecraft.zombie", "minecraft.crafted:minecraft.stick"],
    "DimensionArgument": ["overworld", "minecraft:the_nether", "the_end", "bogus", "", "OVERWORLD", "foo:bar"],
    "HeightmapTypeArgument": ["world_surface", "motion_blocking", "ocean_floor", "motion_blocking_no_leaves", "bogus", ""],
    "UuidArgument": ["00000000-0000-0000-0000-000000000001", "0-0-0-0-0", "bogus", "", "00000000-0000-0000-0000-00000000000g", "12345678-1234-1234-1234-123456789012"],
    "HexColorArgument": ["FF0000", "#ff0000", "XYZ", "", "FFF", "ff00ff00", "0"],
    "TemplateRotationArgument": ["none", "clockwise_90", "180", "counterclockwise_90", "bogus", ""],
    "TemplateMirrorArgument": ["none", "left_right", "front_back", "bogus", ""],
    "ParticleArgument": ["flame", "dust{color:[1.0,0.0,0.0],scale:1.0}", "minecraft:flame", "bogus", "", "block{block_state:{Name:'minecraft:stone'}}", "dust", "item{item:{id:'minecraft:stone',count:1}}", "entity_effect{color:[1.0,1.0,1.0,1.0]}"],
    "FunctionArgument": ["foo:bar", "#foo:bar", "foo", "", "foo:", "a b"],
    "LootTableArgument": ["minecraft:chests/simple_dungeon", "bogus", "", "foo:bar", "chests/x"],
    "LootModifierArgument": ["foo:bar", "", "bogus"],
    "LootPredicateArgument": ["foo:bar", "", "bogus", "{}"],
    "ResourceArgument": ["minecraft:plains", "plains", "bogus", "", "foo:bar", "#minecraft:x"],
    "ResourceKeyArgument": ["minecraft:plains", "bogus", "", "foo:bar", "#a:b"],
    "ResourceOrTagArgument": ["minecraft:plains", "#minecraft:is_forest", "bogus", "", "#", "foo:bar"],
    "ResourceOrTagKeyArgument": ["minecraft:village_plains", "#minecraft:village", "bogus", "", "#"],
    "ResourceSelectorArgument": ["minecraft:*", "*", "minecraft:stone", "", "bogus", "a:*"],
    "FeatureArgument": ["minecraft:oak", "bogus", ""],
    "DialogArgument": ["foo:bar", '{"type":"minecraft:notice"}', "", "bogus"],
    "SwingAnimationArgument": ["mainhand", "offhand", "bogus", ""],
    "StringArgumentTypeSINGLE_WORD": ["word", "a b", '"q"', "", "é", "a.b", "a_b-c+d"],
    "StringArgumentTypeQUOTABLE_PHRASE": ["word", '"a b"', "'a b'", '"unterminated', 'a\\"b', "", '"a\\\\b"', '"\\n"', "a b"],
    "StringArgumentTypeGREEDY_PHRASE": ["any text here", "", "  x", '"x"', "@a"],
    "ContextIntProviderArgument": ["1", "constant 1", "uniform 1 2", "{type:\"minecraft:constant\",value:1}", "x", "", "uniform 2 1", "binomial 5 0.5", "{}"],
    "ContextFloatProviderArgument": ["1.5", "constant 1.5", "1", "x", "", "{}", "uniform 1 2", "-1"],
}
GENERIC = ["1", "x", "", "minecraft:stone", "@s", "{}", "-1", "1.5", "abc def"]
INT_POOL = ["0", "1", "-1", "2147483647", "2147483648", "-2147483648", "1.5", "abc", "", "99", "100", "0x10", "+5", "1e3", "٣", "007", "-0"]
FLOAT_POOL = ["0", "1.5", ".5", "5.", "-0.0", "1e3", "NaN", "Infinity", "1.0f", "1d", "abc", "3.4028235E38", "-1", "1e400", "", "0.1", "1,5"]
BOOL_POOL = ["true", "false", "True", "1", "", "tru", "FALSE"]


def pool_for(t):
    if t in POOLS:
        return POOLS[t]
    if t.startswith("BoolArgumentType"):
        return BOOL_POOL
    if t.startswith(("IntegerArgumentType", "LongArgumentType")):
        return INT_POOL
    if t.startswith(("FloatArgumentType", "DoubleArgumentType")):
        return FLOAT_POOL
    return GENERIC


def good(t):
    return pool_for(t)[0] if t in POOLS else ("1" if not t.startswith(("Bool", "Int", "Float", "Double")) else ("true" if t.startswith("Bool") else "1"))


def bad(t):
    p = pool_for(t)
    # a value that is invalid for most types: pick the second pool entry that differs from the good one, else a letter
    return "zzz!" if t.startswith(("Bool", "Int", "Float", "Double", "Long")) else (p[min(7, len(p) - 1)] if len(p) > 3 else "zzz!")


def load_types(fresh):
    path = lab.LOCAL / "corpus" / "cp_types.txt"
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text("types\n")
    out = lab.run_oracle(ORACLE, path, "types", cache=not fresh)
    rows = []
    for l in out.splitlines():
        if l.strip():
            p, t, ex = l.split("\t")
            rows.append((p, t, ex == "1"))
    return rows


def fill(path, types, override=None):
    """/give/<targets>/<item> -> 'give <good targets> <good item>'; override={'<name>': value} for one argument"""
    parts = path.strip("/").split("/")
    out = []
    cur = ""
    for part in parts:
        cur += "/" + part
        if part.startswith("<"):
            t = types.get(cur, "-")
            out.append(override[cur] if override and cur in override else good(t))
        else:
            out.append(part)
    return " ".join(out)


def corpus(fresh=False):
    rows = load_types(fresh)
    types = {p: t for p, t, _ in rows if t != "-"}
    lines = []
    seen = set()

    def add(s):
        if s not in seen:
            seen.add(s)
            lines.append(s)

    for p, t, ex in rows:
        add(fill(p, types))
        if ex:
            add(fill(p, types) + " extra")
            add(fill(p, types) + "  ")
            add("/" + fill(p, types))
        args = [pre for pre in {"/" + "/".join(p.strip("/").split("/")[:i + 1]) for i in range(len(p.strip("/").split("/")))} if pre in types]
        if t != "-" and p in types:
            add(fill(p, types, {p: bad(t)}))
    # per-type stress on a representative path (shortest path whose last node has that type)
    rep = {}
    for p, t, ex in rows:
        if t != "-" and (t not in rep or len(p) < len(rep[t])):
            rep[t] = p
    for t, p in sorted(rep.items()):
        for v in pool_for(t):
            add(fill(p, types, {p: v}))
    # misc shapes
    for s in ["", " ", "/", "//", "help", "bogus", "bogus arg", "say", "say ", "say hi", "  say hi", "say  hi", "/say hi", "execute", "execute run",
              "execute run say hi", "execute as @a at @s run say hi", "execute if entity @a run execute as @s run say x", "tp 1 2 3", "tp @s 1 2 3 4 5",
              "give @s", "give @s stone 0", "give @s stone 100000", "give @s stone -1", "time set noon", "time set 6000", "time set bogus", "time add 1d",
              "gamerule", "gamerule doDaylightCycle false", "gamerule bogus 1", "fill 0 0 0 1 1 1 stone replace", "fill 0 0 0 1 1 1 stone replace stone",
              "setblock ~ ~ ~ stone destroy", "setblock ~ ~ ~ stone bogus", "data get entity @s", "data modify entity @s a set value 1",
              "scoreboard objectives add a dummy", "scoreboard objectives add a dummy \"x\"", "scoreboard players set @s a 1", "tellraw @a \"x\"", "tellraw @a {\"text\":\"x\"}",
              "title @a title {\"text\":\"x\"}", "effect give @s speed 10 1 true", "effect give @s bogus", "effect clear @s", "enchant @s sharpness 1", "enchant @s sharpness 6",
              "summon zombie ~ ~ ~ {NoAI:1b}", "summon bogus", "kill @e[type=item]", "xp add @s 5 levels", "xp add @s 5 bogus", "loot give @s loot minecraft:chests/simple_dungeon",
              "function a:b", "schedule function a:b 1t append", "bossbar add a:b \"x\"", "team add red", "team modify red color red", "weather clear 10", "worldborder set 100 5",
              "particle flame ~ ~ ~ 0 0 0 0 1", "playsound entity.pig.ambient master @a", "item replace entity @s weapon.mainhand with stone", "return 1", "return run say x",
              "tick rate 20", "tick step 5", "random value 1..6", "random roll 3", "dialog show @s foo:bar", "waypoint list", "version", "stopwatch create a:b", "clock list"]:
        add(s)
    return lines
