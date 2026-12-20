"""PROG-01 / D115: advancement entity, location, item and damage predicates evaluated against the live server (vanilla 26.4
vs Pumpkin, bot). Data pack advancements on `minecraft:tick` (whose only condition is the `player` predicate, so the
predicate under test is the whole condition) over every field of vanilla's entity predicate (flags, effects, equipment, slots,
team, nbt, type_specific/player with gamemode, level, recipes, advancements, looking_at), the entities the bot looks at
(`components` variants of a cat, frog, horse, wolf, axolotl, `type_specific` cube_mob size and sheep sheared, flags, effects,
equipment), and location checks (light, block, fluid, can_see_sky, smokey, biomes, dimension, position); then the triggers
that hand their live objects over (consume_item, placed_block, item_used_on_block, using_item with item components,
player_hurt_entity / player_killed_entity / entity_hurt_player with damage source predicates). A bot changes the state with
commands; the update_advancements packets (progress per criterion) and the announcement messages are compared per tick."""
import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
sys.path.insert(0, str(Path(__file__).resolve().parent))
import l2_prog_stru_biom as P  # noqa: E402
from l2_common import RawBot, rejoin, give  # noqa: E402

NAME = "live_adv_predicates"
AREA = "advancement entity / location / item / damage predicates against the live server (live, bot)"
RULES = P.RULES
NOAI = P.NOAI


def ep(predicate, entity="this"):
    return {"type": "minecraft:entity_properties", "entity": entity, "predicate": predicate}


def lc(predicate, **offset):
    return {"type": "minecraft:location_check", "predicate": predicate, **offset}


def player(condition):
    """A `tick` criterion (fires every tick on both servers; `location` fires every 20th tick of the player's own counter, whose
    origin differs between the servers): the player predicate (one loot condition in 26.x) is the whole condition."""
    return P._adv("minecraft:tick", {"player": condition}, "parity:root", "T")


def late(condition):
    """The location / light checks wait for the xp level the scenario sets at tick 6: at the join tick the chunk's sky light is
    not settled on either server (both grant `can_see_sky: false` there, or not, by luck)."""
    return {"type": "minecraft:all_of", "terms": [ep({"minecraft:type_specific/player": {"level": {"min": 1}}}), condition]}


def looking(predicate):
    return player(ep({"minecraft:type_specific/player": {"looking_at": predicate}}))


# ------------------------------------------------------------------------------------------------ entity predicates
ENTITY = {
    "e_fire": player(ep({"minecraft:flags": {"is_on_fire": True}})),
    "e_ground": player(ep({"minecraft:flags": {"is_on_ground": True}})),
    "e_effects": player(ep({"minecraft:effects": {"minecraft:speed": {"amplifier": {"min": 1}}}})),
    "e_effects_miss": player(ep({"minecraft:effects": {"minecraft:speed": {"amplifier": {"min": 3}}}})),
    "e_chest": player(ep({"minecraft:equipment": {"chest": {"items": "minecraft:iron_chestplate", "predicates": {
        "minecraft:enchantments": [{"enchantments": "minecraft:protection", "levels": {"min": 2}}]}}}})),
    "e_slots": player(ep({"minecraft:slots": {"hotbar.4": {"items": "minecraft:stick", "count": {"min": 2}}}})),
    "e_slots_any": player(ep({"minecraft:slots": {"hotbar.*": {"items": "minecraft:emerald"}}})),
    "e_gamemode": player(ep({"minecraft:type_specific/player": {"gamemode": ["creative", "spectator"]}})),
    "e_level": player(ep({"minecraft:type_specific/player": {"level": {"min": 5}}})),
    "e_team": player(ep({"minecraft:team": "parity_red"})),
    "e_nbt": player(ep({"minecraft:nbt": "{XpLevel:7}"})),
    "e_recipes": player(ep({"minecraft:type_specific/player": {"recipes": {"minecraft:cake": True}}})),
    "e_recipes_not": player(ep({"minecraft:type_specific/player": {"recipes": {"minecraft:cake": False}}})),
    "e_advancements": player(ep({"minecraft:type_specific/player": {"advancements": {"parity:granted": True}}})),
    "e_advancement_criteria": player(ep({"minecraft:type_specific/player": {"advancements": {"parity:granted": {"c": True}}}})),
    "e_food": player(ep({"minecraft:type_specific/player": {"food": {"level": {"max": 10}}}})),
    "e_distance": player(ep({"minecraft:distance": {"absolute": {"max": 1.0}}})),
    "e_stepping": player(ep({"minecraft:stepping_on": {"block": {"blocks": "minecraft:gold_block"}}})),
    "e_affected_by": player(ep({"minecraft:movement_affected_by": {"block": {"blocks": "minecraft:gold_block"}}})),
    "e_location_block": player(ep({"minecraft:location": {"block": {"blocks": "minecraft:poppy"}}})),
    "e_components": player(ep({"minecraft:components": {"minecraft:custom_name": "Pc"}})),
    "e_passenger": player(ep({"minecraft:passenger": {"minecraft:entity_type": "minecraft:chicken"}})),
}

# the entities the bot looks at, one at a time
LOOK = {
    "la_cat": looking({"minecraft:components": {"minecraft:cat/variant": "minecraft:black"}}),
    "la_cat_miss": looking({"minecraft:components": {"minecraft:cat/variant": "minecraft:tabby"}}),
    "la_frog": looking({"minecraft:components": {"minecraft:frog/variant": "minecraft:cold"}}),
    "la_horse": looking({"minecraft:components": {"minecraft:horse/variant": "white"}}),
    "la_wolf": looking({"minecraft:components": {"minecraft:wolf/variant": "minecraft:ashen"}}),
    "la_axolotl": looking({"minecraft:components": {"minecraft:axolotl/variant": "blue"}}),
    "la_slime": looking({"minecraft:type_specific/cube_mob": {"size": {"min": 3}}}),
    "la_slime_miss": looking({"minecraft:type_specific/cube_mob": {"size": {"min": 5}}}),
    "la_sheep": looking({"minecraft:type_specific/sheep": {"sheared": True}}),
    "la_baby": looking({"minecraft:flags": {"is_baby": True}}),
    "la_zombie_effects": looking({"minecraft:effects": {"minecraft:slowness": {}}}),
    "la_zombie_head": looking({"minecraft:equipment": {"head": {"items": "minecraft:iron_helmet"}}}),
    "la_zombie_nbt": looking({"minecraft:nbt": "{Health:12.0f}"}),
    "la_distance": looking({"minecraft:distance": {"horizontal": {"min": 3.5}}}),
    "la_tag": looking({"minecraft:entity_tags": {"all_of": ["mark"]}}),
    "la_vehicle": looking({"minecraft:vehicle": {"minecraft:entity_type": "minecraft:pig"}}),
    "la_type_tag": looking({"minecraft:entity_type": "#minecraft:skeletons"}),
}

# ------------------------------------------------------------------------------------------------ location predicates
LOCATION = {
    "l_light": player(late(lc({"light": {"light": {"min": 15}}}))),
    "l_light_miss": player(late(lc({"light": {"light": {"max": 3}}}))),
    "l_block_below": player(late(lc({"block": {"blocks": "minecraft:stone"}}, offsetY=-1))),
    "l_block_state": player(late(lc({"block": {"blocks": "minecraft:lever", "state": {"powered": "true"}}}, offsetX=2))),
    "l_fluid": player(late(lc({"fluid": {"fluids": "minecraft:water"}}, offsetX=-2))),
    "l_fluid_tag": player(late(lc({"fluid": {"fluids": "#minecraft:water"}}, offsetX=-2))),
    "l_fluid_falling_false": player(late(lc({"fluid": {"fluids": "minecraft:water", "state": {"falling": "false"}}}, offsetX=-2))),
    "l_fluid_falling_true": player(late(lc({"fluid": {"fluids": "minecraft:water", "state": {"falling": "true"}}}, offsetX=-2))),
    "l_fluid_level": player(late(lc({"fluid": {"fluids": "minecraft:water", "state": {"level": "8"}}}, offsetX=-2))),
    "l_fluid_flowing": player(late(lc({"fluid": {"fluids": "minecraft:water", "state": {"level": "7"}}}, offsetX=-4))),
    "l_fluid_waterlogged": player(late(lc({"fluid": {"fluids": "minecraft:water"}}, offsetX=4))),
    "l_fluid_lava": player(late(lc({"fluid": {"fluids": "minecraft:lava"}}, offsetZ=-3))),
    "l_sky": player(late(lc({"can_see_sky": True}))),
    "l_sky_miss": player(late(lc({"can_see_sky": False}))),
    "l_smokey": player(late(lc({"smokey": True}, offsetX=-3))),
    "l_biome": player(late(lc({"biomes": "minecraft:plains"}))),
    "l_biome_miss": player(late(lc({"biomes": "minecraft:desert"}))),
    "l_dimension": player(late(lc({"dimension": "minecraft:overworld"}))),
    "l_position": player(late(lc({"position": {"y": {"min": -10, "max": 400}}}))),
    "l_structure": player(late(lc({"structures": "minecraft:village_plains"}))),
}

# ------------------------------------------------------------------------------------------------ triggers
TOOL = {"type": "minecraft:match_tool", "predicate": {"items": "minecraft:golden_apple", "predicates": {
    "minecraft:custom_data": "{k:1}"}}}
STONE_K = {"type": "minecraft:match_tool", "predicate": {"items": "minecraft:stone", "predicates": {
    "minecraft:custom_data": "{k:1}"}}}
TRIGGER = {
    "t_consume": P._adv("minecraft:consume_item", {"item": {"items": "minecraft:golden_apple", "predicates": {
        "minecraft:custom_data": "{k:1}"}}}, "parity:root", "T"),
    "t_consume_components": P._adv("minecraft:consume_item", {"item": {"items": "minecraft:golden_apple", "components": {
        "minecraft:custom_name": "Special"}}}, "parity:root", "T"),
    "t_placed": P._adv("minecraft:placed_block", {"location": STONE_K}, "parity:root", "T"),
    "t_used_on": P._adv("minecraft:item_used_on_block", {"location": {"type": "minecraft:match_tool", "predicate": {
        "items": "minecraft:iron_shovel", "predicates": {"minecraft:enchantments": [
            {"enchantments": "minecraft:efficiency", "levels": {"min": 2}}]}}}}, "parity:root", "T"),
    "t_hurt": P._adv("minecraft:player_hurt_entity", {"entity": ep({"minecraft:equipment": {"head": {"items": "minecraft:iron_helmet"}}}),
                                                       "damage": {"type": {"tags": [{"id": "#minecraft:is_player_attack", "expected": True}]},
                                                                  "dealt": {"min": 0.5}}}, "parity:root", "T"),
    "t_hurt_source": P._adv("minecraft:player_hurt_entity", {"damage": {"source_entity": {"minecraft:entity_type": "minecraft:player"}}},
                            "parity:root", "T"),
    "t_killed": P._adv("minecraft:player_killed_entity", {"entity": ep({"minecraft:nbt": "{CustomName:\"Boss\"}"}),
                                                           "killing_blow": {"tags": [{"id": "#minecraft:is_player_attack", "expected": True}],
                                                                            "direct_entity": {"minecraft:entity_type": "minecraft:player"}}},
                       "parity:root", "T"),
    "t_hurt_player": P._adv("minecraft:entity_hurt_player", {"damage": {"source_entity": {"minecraft:entity_type": "minecraft:husk"},
                                                                         "type": {"tags": [{"id": "#minecraft:is_player_attack", "expected": False}]}}},
                            "parity:root", "T"),
    "t_using": P._adv("minecraft:using_item", {"item": {"items": "minecraft:bow", "predicates": {"minecraft:custom_data": "{k:1}"}}},
                      "parity:root", "T"),
}

# D36: the /advancement command on a data pack advancement whose criterion is granted by the first tick
CMD = {"tick_done": P._adv("minecraft:tick", None, "parity:root", "T")}

ADV = {**CMD, "root": P._adv("minecraft:impossible", title="Root"),
       "granted": P._adv("minecraft:impossible", parent="parity:root", title="Granted"),
       **ENTITY, **LOOK, **LOCATION, **TRIGGER}
DATAPACKS = {"l1_advp": {
    "pack.mcmeta": json.dumps({"pack": {"description": "l1_advp", "min_format": 121, "max_format": 121}}),
    **{f"data/parity/advancement/{k}.json": v for k, v in ADV.items()}}}


def _watch(S, bot):
    S.watch(bot, None, events=("p:update_advancements", "system_chat"), event_shift=1)


def advp01_entity_predicates(S):
    """The `player` predicate of a `location` criterion, field by field. The bot's state changes one step at a time; every step
    makes some advancements true (their packets) and leaves the near misses (`e_effects_miss`, `e_recipes_not` before the
    recipe, ...)."""
    S.rules(max_command_forks=65601, **RULES)
    S.block(0, -1, 0, "stone")
    S.block(3, -1, 0, "gold_block")
    bot = S.bot("Pc", 0.5, 0, 0.5, yaw=0)
    S.at(2, lambda T: rejoin(T, bot, RawBot, parse=P.ADV_PARSE))
    S.cmd("team add parity_red", tick=1)
    S.cmd("effect give {bot:Pc} speed 600 2 true", tick=6)
    S.cmd("item replace entity {bot:Pc} armor.chest with iron_chestplate[enchantments={protection:3}]", tick=9)
    S.cmd("item replace entity {bot:Pc} hotbar.4 with stick 3", tick=12)
    S.cmd("recipe give {bot:Pc} minecraft:cake", tick=15)
    S.cmd("advancement grant {bot:Pc} only parity:granted", tick=18)
    S.cmd("xp set {bot:Pc} 7 levels", tick=21)
    S.cmd("team join parity_red {bot:Pc}", tick=24)
    S.cmd("effect give {bot:Pc} hunger 5 250 true", tick=27)
    S.cmd("item replace entity {bot:Pc} hotbar.7 with emerald", tick=30)
    S.cmd("data merge entity {bot:Pc} {Fire:200s}", tick=33)
    S.cmd("gamemode creative {bot:Pc}", tick=40)
    S.cmd("gamemode survival {bot:Pc}", tick=44)
    _watch(S, bot)


def advp02_looked_at_entities(S):
    """`looking_at` an entity: its `components` variants, `type_specific` and the other entity predicate fields, with the bot
    turning from entity to entity (all `NoAI`, in a ring)."""
    S.rules(max_command_forks=65602, **RULES)
    bot = S.bot("Pl", 0.5, 0, 0.5, yaw=0)
    S.at(2, lambda T: rejoin(T, bot, RawBot, parse=P.ADV_PARSE))
    ents = [
        ("cat", 'variant:"minecraft:black"'),
        ("frog", 'variant:"minecraft:cold"'),
        ("horse", "Variant:0"),
        ("wolf", 'variant:"minecraft:ashen"'),
        ("axolotl", "Variant:2"),
        ("slime", "Size:3"),
        ("sheep", "Sheared:1b"),
        ("cow", "Age:-100"),
        ("zombie", 'active_effects:[{id:"minecraft:slowness",duration:99999}],equipment:{head:{id:"minecraft:iron_helmet",count:1}},Health:12f,Tags:["mark"]'),
        ("chicken", "Tags:[]"),
        ("skeleton", ""),
    ]
    import math
    handles = []
    for i, (kind, extra) in enumerate(ents):
        ang = 2 * math.pi * i / len(ents)
        x, z = 0.5 + 4.5 * math.sin(ang), 0.5 + 4.5 * math.cos(ang)
        handles.append(S.summon(kind, round(x, 2), 0, round(z, 2), NOAI + ("," + extra if extra else "")))
    for i, h in enumerate(handles):
        S.at(8 + 9 * i, lambda T, h=h: T.bot(bot).look_at_entity(T.eid(h)))
    _watch(S, bot)


def advp03_location_checks(S):
    """`location_check` conditions of the player predicate (light, block with state, fluid with state, can_see_sky, smokey,
    biomes, dimension, position, structures) with offsets around the bot."""
    S.rules(max_command_forks=65603, **RULES)
    S.block(0, -1, 0, "stone")
    S.block(2, 0, 0, "lever[powered=true,face=floor]")
    S.block(-2, 0, 0, "water")
    S.block(-3, -1, 0, "campfire[lit=true]")
    S.block(-4, 0, 0, "water[level=1]")
    S.block(4, 0, 0, "oak_slab[waterlogged=true]")
    S.block(0, 0, -3, "lava")
    bot = S.bot("Pk", 0.5, 0, 0.5, yaw=0)
    S.at(2, lambda T: rejoin(T, bot, RawBot, parse=P.ADV_PARSE))
    S.cmd("xp set {bot:Pk} 1 levels", tick=30)
    S.cmd("execute positioned {x0} {y0} {z0} run fill ~-1 ~3 ~-1 ~1 ~3 ~1 stone", tick=36)
    _watch(S, bot)


def advp04_triggers(S):
    """Triggers that hand their live objects over: consume_item / placed_block / item_used_on_block / using_item with item
    components, and damage source predicates of player_hurt_entity, player_killed_entity and entity_hurt_player."""
    S.rules(max_command_forks=65604, **RULES)
    S.block(-3, -1, 3, "dirt")
    bot = S.bot("Pt", 0.5, 0, 0.5, yaw=0)
    z1 = S.summon("zombie", 0.5, 0, 2.0, f"{NOAI},Health:1f,CustomName:'\"Boss\"',equipment:{{head:{{id:\"minecraft:iron_helmet\",count:1}}}}")
    z2 = S.summon("zombie", 2.5, 0, 2.0, NOAI + P.SUN_SAFE)
    S.summon("husk", 4.5, 0, 0.5, NOAI + ",Tags:[\"husky\"]")
    S.at(2, lambda T: rejoin(T, bot, RawBot, parse=P.ADV_PARSE))
    S.cmd("effect give {bot:Pt} resistance 120 4 true", tick=3)
    # near miss first (another custom_data), then the matching ones
    give(S, bot, "hotbar.0", "golden_apple[custom_data={k:2}]", tick=3)
    S.at(5, lambda T: (T.bot(bot).hotbar(0), T.bot(bot).use_item()))
    S.at(40, lambda T: T.bot(bot).release_use())
    give(S, bot, "hotbar.0", "golden_apple[custom_data={k:1},custom_name='\"Special\"']", tick=42)
    S.at(44, lambda T: (T.bot(bot).hotbar(0), T.bot(bot).use_item()))
    S.at(80, lambda T: T.bot(bot).release_use())
    give(S, bot, "hotbar.1", "stone[custom_data={k:1}] 3", tick=82)
    S.at(84, lambda T: T.bot(bot).hotbar(1))
    F = S.abs(-2, -1, 3)
    S.at(85, lambda T: T.bot(bot).use_item_on(F[0], F[1], F[2], face=1))
    give(S, bot, "hotbar.2", "iron_shovel[enchantments={efficiency:3}]", tick=87)
    S.at(89, lambda T: T.bot(bot).hotbar(2))
    D = S.abs(-3, -1, 3)
    S.at(90, lambda T: T.bot(bot).use_item_on(D[0], D[1], D[2], face=1))
    give(S, bot, "hotbar.3", "bow[custom_data={k:1}]", tick=92)
    S.at(94, lambda T: (T.bot(bot).hotbar(3), T.bot(bot).use_item()))
    S.at(100, lambda T: T.bot(bot).release_use())
    S.at(102, lambda T: T.bot(bot).hotbar(8))
    P.hit(S, bot, z2, 104)
    P.hit(S, bot, z1, 110)
    S.cmd("damage {bot:Pt} 2 minecraft:mob_attack by @e[type=husk,limit=1]", tick=116)
    S.cmd("damage {bot:Pt} 2 minecraft:mob_attack by @e[type=zombie,limit=1]", tick=120)
    _watch(S, bot)


def advp05_command_on_pack_advancement(S):
    """D36: `/advancement revoke|grant` on a data pack advancement granted by the tick trigger, also after `/reload`:
    feedback and announcements (the tick trigger grants it again at once after a revoke on both servers)."""
    S.rules(max_command_forks=65605, **RULES)
    bot = S.bot("Pr", 0.5, 0, 0.5, yaw=0)
    S.at(2, lambda T: rejoin(T, bot, RawBot, parse=P.ADV_PARSE))
    S.cmd("reload", tick=6)
    for t, c in ((14, "revoke @s only parity:tick_done"), (18, "grant @s only parity:tick_done"),
                 (22, "grant @s only parity:tick_done"), (26, "revoke @s through parity:tick_done"),
                 (30, "revoke @s only parity:granted")):
        S.cmd("execute as {bot:Pr} run advancement " + c, tick=t)
    _watch(S, bot)


SCENARIOS = [
    ("advp01_entity_predicates", advp01_entity_predicates, 60),
    ("advp02_looked_at_entities", advp02_looked_at_entities, 120),
    ("advp03_location_checks", advp03_location_checks, 50),
    ("advp04_triggers", advp04_triggers, 130),
    ("advp05_command_on_pack_advancement", advp05_command_on_pack_advancement, 40),
]


def run(lab, fresh=False, show=8):
    return P.L.run_corpus(lab, sys.modules[__name__], fresh, show)
