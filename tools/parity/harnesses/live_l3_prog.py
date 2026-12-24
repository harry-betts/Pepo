"""Live L3 traces for the progression family (vanilla 26.3 server vs Pumpkin, bots): PROG-01 advancement triggers beyond the l2 traces,
PROG-02 statistics, PROG-03 scoreboard criteria.

Everything is read back through probes: `execute store success|result entity <probe> AbsorptionAmount float 1 <command>` (the probe is an
invulnerable NoAI zombie) and the probe's final value is compared. An advancement's state is read with the `advancements` selector option
(`execute if entity @a[advancements={parity3:name=true}]`), so one scenario checks dozens of triggers; the trigger conditions are part of
the data pack (`l3_prog`: one advancement per row of `TRIGGERS`, a single criterion `c`, no display so nothing is announced). Conditions
that must NOT match are in the pack too (their advancement has to stay ungranted on both servers)."""
import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import l2_common as C  # noqa: E402
from l2_common import L  # noqa: E402
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "bot"))
from proto import W  # noqa: E402

NAME = "live_l3_prog"
AREA = "L3 progression traces: advancement triggers, statistics, scoreboard criteria (live, bot)"

RULES = dict(difficulty="normal", time=18000, keep_inventory=True, respawn_radius=0, players_sleeping_percentage=100)
NOAI = "PersistenceRequired:1b,NoAI:1b,Silent:1b,NoGravity:1b,Rotation:[180f,0f]"


def U(h):
    return L.hyphen(h.uuid)


def probes(S, n):
    return [S.summon("zombie", -6.5 + i % 14, 0, 6.5 + (i // 14), NOAI + ",Invulnerable:1b", label=f"dp{i}_{S.idx}") for i in range(n)]


def store(S, p, tick, expr, how="success", known=""):
    S.cmd(f"execute store {how} entity {U(p)} AbsorptionAmount float 1 {expr}", tick=tick)
    S.record(p, "AbsorptionAmount", mode="final", known=known)


def pl(**kw):
    """An entity_properties player predicate for the conditions' `player` field."""
    return {"type": "minecraft:entity_properties", "entity": "this", "predicate": kw}


# (name, trigger, conditions)
TRIGGERS = [
    ("tick", "minecraft:tick", {}),
    ("loc_high", "minecraft:location", {"player": pl(location={"position": {"y": {"min": 150}}})}),
    ("loc_low", "minecraft:location", {"player": pl(location={"position": {"y": {"max": 100}}})}),
    ("loc_dimension", "minecraft:location", {"player": pl(location={"dimension": "minecraft:overworld"})}),
    ("loc_nether", "minecraft:location", {"player": pl(location={"dimension": "minecraft:the_nether"})}),
    ("dim_to_nether", "minecraft:changed_dimension", {"to": "minecraft:the_nether"}),
    ("dim_from_nether", "minecraft:changed_dimension", {"from": "minecraft:the_nether", "to": "minecraft:overworld"}),
    ("dim_to_end", "minecraft:changed_dimension", {"to": "minecraft:the_end"}),
    ("dim_any", "minecraft:changed_dimension", {}),
    ("nether_any", "minecraft:nether_travel", {}),
    ("nether_start_hit", "minecraft:nether_travel", {"start_position": {"position": {"y": {"min": -64.0}}}}),
    ("nether_start_miss", "minecraft:nether_travel", {"start_position": {"position": {"y": {"min": 1000.0}}}}),
    ("recipe_stick", "minecraft:recipe_unlocked", {"recipes": ["minecraft:stick"]}),
    ("recipe_other", "minecraft:recipe_unlocked", {"recipes": ["minecraft:torch"]}),
    ("inv_count3", "minecraft:inventory_changed", {"items": [{"items": "minecraft:diamond", "count": {"min": 3}}]}),
    ("inv_count9", "minecraft:inventory_changed", {"items": [{"items": "minecraft:diamond", "count": {"min": 9}}]}),
    ("inv_empty_slots", "minecraft:inventory_changed", {"slots": {"empty": {"max": 30}}}),
    ("inv_full_slots", "minecraft:inventory_changed", {"slots": {"full": {"min": 1}}}),
    ("inv_occupied", "minecraft:inventory_changed", {"slots": {"occupied": {"min": 2, "max": 4}}}),
    ("inv_enchant", "minecraft:inventory_changed", {"items": [{"items": "minecraft:diamond_sword",
                                                             "predicates": {"minecraft:enchantments": [{"enchantments": "minecraft:sharpness", "levels": {"min": 2}}]}}]}),
    ("inv_enchant_hi", "minecraft:inventory_changed", {"items": [{"items": "minecraft:diamond_sword",
                                                                "predicates": {"minecraft:enchantments": [{"enchantments": "minecraft:sharpness", "levels": {"min": 4}}]}}]}),
    ("inv_name", "minecraft:inventory_changed", {"items": [{"items": "minecraft:stick", "components": {"minecraft:custom_name": "\"Rod\""}}]}),
    ("inv_name_wrong", "minecraft:inventory_changed", {"items": [{"items": "minecraft:stick", "components": {"minecraft:custom_name": "\"Nope\""}}]}),
    ("inv_dmg_low", "minecraft:inventory_changed", {"items": [{"items": "minecraft:iron_pickaxe", "predicates": {"minecraft:damage": {"damage": {"min": 50}}}}]}),
    ("inv_tag", "minecraft:inventory_changed", {"items": [{"items": "#minecraft:logs"}]}),
    ("inv_dmg", "minecraft:inventory_changed", {"items": [{"items": "minecraft:iron_pickaxe", "predicates": {"minecraft:damage": {"damage": {"min": 10}}}}]}),
    ("eff_speed1", "minecraft:effects_changed", {"effects": {"minecraft:speed": {"amplifier": {"min": 1}, "duration": {"min": 100}}}}),
    ("eff_speed3", "minecraft:effects_changed", {"effects": {"minecraft:speed": {"amplifier": {"min": 3}}}}),
    ("eff_dur", "minecraft:effects_changed", {"effects": {"minecraft:speed": {"duration": {"min": 5000}}}}),
    ("eff_two", "minecraft:effects_changed", {"effects": {"minecraft:speed": {}, "minecraft:haste": {}}}),
    ("eff_ambient", "minecraft:effects_changed", {"effects": {"minecraft:haste": {"ambient": True}}}),
    ("eff_visible", "minecraft:effects_changed", {"effects": {"minecraft:haste": {"visible": False}}}),
    ("hurt_fire", "minecraft:entity_hurt_player", {"damage": {"type": {"tags": [{"id": "#minecraft:is_fire", "expected": True}]}}}),
    ("hurt_fall", "minecraft:entity_hurt_player", {"damage": {"type": {"tags": [{"id": "#minecraft:is_fall", "expected": True}]}}}),
    ("hurt_taken4", "minecraft:entity_hurt_player", {"damage": {"taken": {"min": 4}}}),
    ("hurt_taken99", "minecraft:entity_hurt_player", {"damage": {"taken": {"min": 99}}}),
    ("hurt_blocked", "minecraft:entity_hurt_player", {"damage": {"blocked": True}}),
    ("hurt_notblocked", "minecraft:entity_hurt_player", {"damage": {"blocked": False}}),
    ("hurt_magic", "minecraft:entity_hurt_player", {"damage": {"type": {"direct_entity": {"entity_type": "minecraft:zombie"}}}}),
    ("hurt_source", "minecraft:entity_hurt_player", {"damage": {"source_entity": {"entity_type": "minecraft:zombie"}}}),
    ("totem", "minecraft:used_totem", {"item": {"items": "minecraft:totem_of_undying"}}),
    ("totem_other", "minecraft:used_totem", {"item": {"items": "minecraft:stick"}}),
    ("dur_helmet", "minecraft:item_durability_changed", {"item": {"items": "minecraft:iron_helmet"}, "delta": {"max": -1}}),
    ("dur_hi", "minecraft:item_durability_changed", {"item": {"items": "minecraft:iron_helmet"}, "durability": {"min": 1000}}),
    ("riding_boat", "minecraft:started_riding", {"player": pl(vehicle={"entity_type": "minecraft:oak_boat"})}),
    ("riding_pig", "minecraft:started_riding", {"player": pl(vehicle={"entity_type": "minecraft:pig"})}),
    ("beacon1", "minecraft:construct_beacon", {"level": {"min": 1}}),
    ("beacon2", "minecraft:construct_beacon", {"level": {"min": 2}}),
    ("lightning_near", "minecraft:lightning_strike", {}),
    ("lightning_bystander", "minecraft:lightning_strike", {"bystander": pl(entity_type="minecraft:pig")}),
    ("summoned_golem", "minecraft:summoned_entity", {"entity": pl(entity_type="minecraft:snow_golem")}),
    ("summoned_other", "minecraft:summoned_entity", {"entity": pl(entity_type="minecraft:iron_golem")}),
]


# player action triggers driven by the bots (second scenario family; the command scenario does not read these rows)
def _ep(**kw):
    return {"type": "minecraft:entity_properties", "entity": "this", "predicate": kw}


TRIGGERS_P = [
    ("pf_water", "minecraft:filled_bucket", {"item": {"items": "minecraft:water_bucket"}}),
    ("pf_lava", "minecraft:filled_bucket", {"item": {"items": "minecraft:lava_bucket"}}),
    ("pf_any", "minecraft:filled_bucket", {}),
    ("px_crossbow", "minecraft:shot_crossbow", {"item": {"items": "minecraft:crossbow"}}),
    ("px_bow", "minecraft:shot_crossbow", {"item": {"items": "minecraft:bow"}}),
    ("pk_arrow", "minecraft:killed_by_arrow", {}),
    ("pk_crossbow", "minecraft:killed_by_arrow", {"fired_from_weapon": {"items": "minecraft:crossbow"}}),
    ("pk_bow", "minecraft:killed_by_arrow", {"fired_from_weapon": {"items": "minecraft:bow"}}),
    ("pu_bow", "minecraft:using_item", {"item": {"items": "minecraft:bow"}}),
    ("pu_stick", "minecraft:using_item", {"item": {"items": "minecraft:stick"}}),
    ("pb_any", "minecraft:any_block_use", {}),
    ("pb_default", "minecraft:default_block_use", {}),
    ("pl_dungeon", "minecraft:player_generates_container_loot", {"loot_tables": "minecraft:chests/simple_dungeon"}),
    ("pl_other", "minecraft:player_generates_container_loot", {"loot_tables": "minecraft:chests/igloo_chest"}),
    ("pt_stick", "minecraft:thrown_item_picked_up_by_player", {"item": {"items": "minecraft:stick"}}),
    ("pt_dirt", "minecraft:thrown_item_picked_up_by_player", {"item": {"items": "minecraft:dirt"}}),
    ("ps_wolf_armor", "minecraft:player_sheared_equipment", {"item": {"items": "minecraft:wolf_armor"}}),
    ("pw_any", "minecraft:brewed_potion", {}),
    ("pe_any", "minecraft:enchanted_item", {}),
    ("pe_level1", "minecraft:enchanted_item", {"levels": {"min": 1, "max": 3}}),
    ("pe_sword", "minecraft:enchanted_item", {"item": {"items": "minecraft:diamond_sword"}}),
    ("pc_planks", "minecraft:recipe_crafted", {"recipes": "minecraft:oak_planks"}),
    ("pc_stick", "minecraft:recipe_crafted", {"recipes": "minecraft:stick"}),
    ("pv_trade", "minecraft:villager_trade", {}),
    ("pv_bread", "minecraft:villager_trade", {"item": {"items": "minecraft:bread"}}),
    ("pv_sword", "minecraft:villager_trade", {"item": {"items": "minecraft:iron_sword"}}),
    ("pz_cured", "minecraft:cured_zombie_villager", {}),
    ("pz_cured_villager", "minecraft:cured_zombie_villager", {"villager": _ep(entity_type="minecraft:villager")}),
    ("pq_catalyst", "minecraft:kill_mob_near_sculk_catalyst", {}),
    ("pn_nest", "minecraft:bee_nest_destroyed", {"blocks": "minecraft:bee_nest"}),
    ("pn_nest3", "minecraft:bee_nest_destroyed", {"blocks": "minecraft:bee_nest", "num_bees_inside": 3}),
    ("pn_hive", "minecraft:bee_nest_destroyed", {"blocks": "minecraft:beehive"}),
    ("pd_fall15", "minecraft:fall_from_height", {"distance": {"y": {"min": 15.0}}}),
    ("pd_fall40", "minecraft:fall_from_height", {"distance": {"y": {"min": 40.0}}}),
    # `start_position` is where the fall or the trip began: one that can hold and one that cannot
    ("pd_start_hit", "minecraft:fall_from_height", {"start_position": {"position": {"y": {"min": 100.0}}}}),
    ("pd_start_miss", "minecraft:fall_from_height", {"start_position": {"position": {"y": {"min": 1000.0}}}}),
    ("pg_levit", "minecraft:levitation", {"distance": {"y": {"min": 3.0}}}),
    ("pg_levit_far", "minecraft:levitation", {"distance": {"y": {"min": 80.0}}}),
    ("pr_cow", "minecraft:bred_animals", {"child": _ep(entity_type="minecraft:cow")}),
    ("pr_pig", "minecraft:bred_animals", {"child": _ep(entity_type="minecraft:pig")}),
]


# fourth family: triggers forced with commands and a few bot actions (`prog01_more_triggers`)
TRIGGERS_Q = [
    ("pm_killed", "minecraft:entity_killed_player", {}),
    ("pm_killed_zombie", "minecraft:entity_killed_player", {"entity": _ep(entity_type="minecraft:zombie")}),
    ("pm_killed_skeleton", "minecraft:entity_killed_player", {"entity": _ep(entity_type="minecraft:skeleton")}),
    ("pm_tame_wolf", "minecraft:tame_animal", {"entity": _ep(entity_type="minecraft:wolf")}),
    ("pm_tame_cat", "minecraft:tame_animal", {"entity": _ep(entity_type="minecraft:cat")}),
    ("pm_lava", "minecraft:ride_entity_in_lava", {}),
    ("pm_lava_strider", "minecraft:ride_entity_in_lava", {"player": pl(vehicle={"entity_type": "minecraft:strider"})}),
    ("pm_lava_boat", "minecraft:ride_entity_in_lava", {"player": pl(vehicle={"entity_type": "minecraft:oak_boat"})}),
    ("pm_lava_far", "minecraft:ride_entity_in_lava", {"distance": {"horizontal": {"min": 50.0}}}),
    ("pm_chan", "minecraft:channeled_lightning", {}),
    ("pm_chan_zombie", "minecraft:channeled_lightning", {"victims": [_ep(entity_type="minecraft:zombie")]}),
    ("pm_chan_pig", "minecraft:channeled_lightning", {"victims": [_ep(entity_type="minecraft:pig")]}),
]


# fifth family: crafting results outside the crafting table, and effects that no command gave (`prog01_result_triggers`)
def _rc(recipe, *ingredients):
    c = {"recipes": "minecraft:" + recipe}
    if ingredients:
        c["ingredients"] = [{"items": "minecraft:" + i} for i in ingredients]
    return c


TRIM = "coast_armor_trim_smithing_template_smithing_trim"
TRIGGERS_R = [
    ("rs_trim", "minecraft:recipe_crafted", _rc(TRIM)),
    ("rs_trim_has", "minecraft:recipe_crafted", _rc(TRIM, "iron_chestplate", "gold_ingot")),
    ("rs_trim_lacks", "minecraft:recipe_crafted", _rc(TRIM, "diamond_chestplate")),
    ("rs_cut_slab", "minecraft:recipe_crafted", _rc("stone_slab_from_stone_stonecutting", "stone")),
    ("rs_cut_stairs", "minecraft:recipe_crafted", _rc("stone_stairs_from_stone_stonecutting")),
    ("rs_cut_bricks", "minecraft:recipe_crafted", _rc("chiseled_stone_bricks_from_stone_stonecutting", "stone")),
    ("rs_smelt", "minecraft:recipe_crafted", _rc("stone")),
    ("rs_smelt_item", "minecraft:recipe_crafted", _rc("stone", "cobblestone")),
    ("rs_drunk", "minecraft:effects_changed", {"effects": {"minecraft:speed": {}}}),
    ("rs_axolotl", "minecraft:effects_changed", {"source": _ep(entity_type="minecraft:axolotl")}),
]


def _pack(trigs):
    return {f"data/parity3/advancement/{n}.json": json.dumps({"criteria": {"c": {"trigger": t, **({"conditions": c} if c else {})}}})
            for n, t, c in trigs}


DATAPACKS = {"l3_prog": {"pack.mcmeta": json.dumps({"pack": {"description": "l3_prog", "min_format": 121, "max_format": 121}}),
                         **_pack(TRIGGERS + TRIGGERS_P + TRIGGERS_Q + TRIGGERS_R)}}


def has(name, crit=None):
    if crit:
        return "if entity @a[advancements={parity3:%s={%s=true}}]" % (name, crit)
    return "if entity @a[advancements={parity3:%s=true}]" % name


def prog01_command_triggers(S):
    """PROG-01 (trigger conditions): the advancement state (granted or not) of each row of `TRIGGERS` after a run of command-driven actions:
    first-tick `tick`; `location` on y and dimension; `changed_dimension` to the Nether, back, to the End (not visited); `nether_travel` (no
    condition: the distance conditions of a command teleport are not compared, see KNOWN_ISSUES L3-PROG); `recipe_unlocked` through `/recipe give`; `inventory_changed` with counts, slot-count ranges,
    enchantment, name component, item tag and damage predicates; `effects_changed` with amplifier/duration/ambient/visible conditions;
    `entity_hurt_player` with damage type tags, taken range and blocked flags; `used_totem`; `item_durability_changed` of an armor piece
    through `/damage`; `started_riding` through `/ride`; `construct_beacon` for level 1 and 2; `lightning_strike`; `summoned_entity` is in the
    next scenario."""
    S.rules(**RULES)
    S.extent = (-32, -32, 32, 32)
    bot = S.bot("Pa", 0.5, 0, 0.5)
    nm = "Pa"
    # beacon with a level 1 pyramid 6 blocks east
    S.fill(5, -1, -1, 7, -1, 1, "iron_block")
    S.block(6, 0, 0, "beacon")
    S.block(6, 0, 3, "stone")
    pig = S.summon("pig", 3.5, 0, 3.5, NOAI + ",Invulnerable:1b")
    boat = S.summon("oak_boat", -3.5, 0, 3.5, "PersistenceRequired:1b,Invulnerable:1b")
    c = lambda t, s: S.cmd(s.replace("@P", "{bot:%s}" % nm), tick=t)
    c(2, "recipe give @P minecraft:stick")
    c(3, "item replace entity @P hotbar.0 with diamond 3")
    c(4, "item replace entity @P hotbar.1 with diamond_sword[enchantments={sharpness:3}]")
    c(5, "item replace entity @P hotbar.2 with stick[custom_name='\"Rod\"']")
    c(6, "item replace entity @P hotbar.3 with oak_log")
    c(7, "item replace entity @P hotbar.4 with iron_pickaxe[damage=20]")
    c(8, "effect give @P minecraft:speed 120 1 false")
    c(9, "effect give @P minecraft:haste 60 0 true")
    c(10, "damage @P 1 minecraft:on_fire")
    c(11, "damage @P 5 minecraft:generic")
    c(12, "item replace entity @P armor.head with iron_helmet")
    c(13, "damage @P 4 minecraft:mob_attack")
    c(14, "ride @P mount @e[type=oak_boat,limit=1]")
    c(16, "ride @P dismount")
    c(17, "ride @P mount @e[type=pig,limit=1]")
    c(18, "ride @P dismount")
    c(20, "item replace entity @P weapon.offhand with totem_of_undying")
    c(21, "damage @P 100 minecraft:generic")
    c(23, "execute positioned {x0} {y0} {z0} run summon lightning_bolt ~3 ~ ~3")
    c(26, "execute in minecraft:the_nether run tp @P 800 100 0")
    c(60, "execute in minecraft:overworld run tp @P {x0} {y0} {z0}")
    items = [(n, has(n)) for n, _, _ in TRIGGERS if n not in ("summoned_golem", "summoned_other")]
    ps = probes(S, len(items))
    for p, (n, expr) in zip(ps, items):
        store(S, p, 118, expr)
    S.at(1, lambda T: None)


def prog01_summoned_entities(S):
    """PROG-01: `summoned_entity` for a snow golem built from two snow blocks and a carved pumpkin by the bot's place action, and not for an
    iron golem. Granted or not per row, as probe results."""
    S.rules(**RULES)
    S.extent = (-32, -32, 32, 32)
    bot = S.bot("Ps", 0.5, 0, 0.5)
    S.block(4, 0, 4, "snow_block")
    S.block(4, 1, 4, "snow_block")
    S.cmd("item replace entity {bot:Ps} hotbar.0 with carved_pumpkin", tick=2)
    X, Y, Z = S.abs(4, 1, 4)
    S.at(4, lambda T: T.bot(bot).hotbar(0))
    S.at(5, lambda T: T.bot(bot).use_item_on(X, Y, Z, face=1))
    ps = probes(S, 3)
    store(S, ps[0], 30, has("summoned_golem"))
    store(S, ps[1], 30, has("summoned_other"))
    store(S, ps[2], 30, "if entity @e[type=snow_golem]")


# ------------------------------------------------------------------------------------------------ PROG-02 statistics
def _objectives(S, n, items, tick=0):
    """items: (objective, criterion). Probes copy every score at the end."""
    for obj, crit in items:
        S.cmd(f"scoreboard objectives add {obj} {crit}", tick=tick)
    ps = probes(S, len(items))
    return ps


def _read(S, ps, items, n, tick):
    for p, (obj, _) in zip(ps, items):
        store(S, p, tick, f"run scoreboard players get {{bot:{n}}} {obj}", how="result")


CUSTOM = "minecraft.custom:minecraft."

# (stat, block placed at relative (x, z), use with `hand item` or None)
BLOCK_STATS = [
    ("interact_with_crafting_table", "crafting_table", None), ("interact_with_furnace", "furnace", None),
    ("interact_with_blast_furnace", "blast_furnace", None), ("interact_with_smoker", "smoker", None),
    ("interact_with_anvil", "anvil", None), ("interact_with_grindstone", "grindstone", None),
    ("interact_with_loom", "loom", None), ("interact_with_stonecutter", "stonecutter", None),
    ("interact_with_cartography_table", "cartography_table", None), ("interact_with_smithing_table", "smithing_table", None),
    ("interact_with_brewingstand", "brewing_stand", None), ("interact_with_beacon", "beacon", None),
    ("interact_with_lectern", 'lectern[has_book=true]{Book:{id:"minecraft:writable_book",count:1}}', None),
    ("open_chest", "chest", None), ("open_barrel", "barrel", None), ("open_enderchest", "ender_chest", None),
    ("open_shulker_box", "shulker_box", None), ("trigger_trapped_chest", "trapped_chest", None),
    ("inspect_dispenser", "dispenser", None), ("inspect_dropper", "dropper", None), ("inspect_hopper", "hopper", None),
    ("tune_noteblock", "note_block", None), ("bell_ring", "bell[attachment=floor,facing=north]", None),
    ("eat_cake_slice", "cake", None),
]


def prog02_block_interaction_stats(S):
    """PROG-02: the custom statistics of right-clicking blocks, read as scoreboard stat criteria after a bot used each block once (menus
    closed the next tick): the interact_with_* family (crafting table, furnace, blast furnace, smoker, anvil, grindstone, loom, stonecutter,
    cartography table, smithing table, brewing stand, beacon, lectern), open_chest/barrel/enderchest/shulker_box, trigger_trapped_chest,
    inspect_dispenser/dropper/hopper, tune_noteblock, bell_ring and eat_cake_slice. A chest and a trapped chest both count open_chest."""
    S.rules(**RULES)
    S.extent = (-32, -32, 32, 32)
    bot = S.bot("Pb", 0.5, 0, 0.5)
    n = "Pb"
    stats = list(BLOCK_STATS) + [("open_chest", None, None)]
    items = [(f"b{i}", CUSTOM + s) for i, (s, _, _) in enumerate(BLOCK_STATS)]
    items = [(o, c) for o, c in items]
    # the open_chest objective is listed once; both chests increment it
    ps = _objectives(S, n, items)
    for i, (s, blk, _) in enumerate(BLOCK_STATS):
        x, z = -3 + i % 7, 2 + 1 * (i // 7)
        S.block(x, 0, z, blk)
    for i, (s, blk, _) in enumerate(BLOCK_STATS):
        x, z = -3 + i % 7, 2 + (i // 7)
        X, Y, Z = S.abs(x, 0, z)
        S.at(4 + 2 * i, lambda T, X=X, Y=Y, Z=Z: (T.bot(bot).use_item_on(X, Y, Z, face=1)))
        S.at(5 + 2 * i, lambda T: T.bot(bot).close_container())
    _read(S, ps, items, n, 4 + 2 * len(BLOCK_STATS) + 3)


# ------------------------------------------------------------------------------------------------ PROG-03 scoreboard criteria
SB_RAW = {"set_score": 0, "set_objective": 0, "set_display_objective": 0, "reset_score": 0, "set_player_team": 0}
SB_EVENTS = ("raw:set_score", "raw:set_objective", "raw:set_display_objective", "raw:reset_score", "raw:set_player_team")


def prog02_combat_trade_stats(S):
    """PROG-02 (combat, trade, enchant, bred, target, sleep statistics): scoreboard stat criteria read at the end. A bot takes `/damage` 7
    (`damage_taken`), then 8 with resistance II (`damage_resisted`) and with absorption (`damage_absorbed`), blocks `/damage` by a zombie
    with a raised shield (`damage_blocked_by_shield`) and dies once (`deaths`); a second bot hits a 100 HP zombie twice with an iron sword
    (`damage_dealt`), kills a 1 HP zombie (`mob_kills`) and kills the first scenario's third bot with `/damage .. player_attack by` (`player_kills`);
    a third bot trades with a villager (`traded_with_villager`), enchants a sword (`enchant_item`), feeds two cows (`animals_bred`, after the
    cows meet), shoots a target block (`target_hit`) and sleeps in a bed at night (`sleep_in_bed`). Final score of each objective."""
    S.rules(**{**RULES, "time": 18000})
    _flr(S)
    k = S.bot("Pk", -24.5, 0, 0.5)
    m = S.bot("Pm", -14.5, 0, 0.5)
    v = S.bot("Pv", -9.5, 0, 0.5)
    z = S.bot("Pz", 0.5, 0, 0.5, pitch=3)
    crit = [("sdt", CUSTOM + "damage_taken"), ("sdr", CUSTOM + "damage_resisted"), ("sda", CUSTOM + "damage_absorbed"),
            ("sdb", CUSTOM + "damage_blocked_by_shield"), ("sde", CUSTOM + "deaths"), ("sdd", CUSTOM + "damage_dealt"),
            ("smk", CUSTOM + "mob_kills"), ("spk", CUSTOM + "player_kills"), ("str", CUSTOM + "traded_with_villager"),
            ("sen", CUSTOM + "enchant_item"), ("sbr", CUSTOM + "animals_bred"), ("stg", CUSTOM + "target_hit"), ("ssl", CUSTOM + "sleep_in_bed")]
    ps = _objectives(S, "Pk", crit)
    # bot k
    zk = S.summon("zombie", -24.5, 0, 3.5, NOAI + ",Invulnerable:1b")
    _give(S, k, "weapon.offhand", "shield")
    S.cmd("damage {bot:Pk} 7 minecraft:generic", tick=3)
    S.cmd("effect give {bot:Pk} minecraft:resistance 30 1 true", tick=6)
    S.cmd("damage {bot:Pk} 8 minecraft:generic", tick=8)
    S.cmd("effect clear {bot:Pk}", tick=10)
    S.cmd("effect give {bot:Pk} minecraft:absorption 30 1 true", tick=12)
    S.cmd("damage {bot:Pk} 5 minecraft:generic", tick=14)
    S.cmd("effect clear {bot:Pk}", tick=16)
    S.at(18, lambda T: T.bot(k).use_item(hand=1))
    S.cmd("execute positioned {x0} {y0} {z0} run damage {bot:Pk} 4 minecraft:mob_attack by %s from %s" % (U(zk), U(zk)), tick=26)
    S.at(30, lambda T: T.bot(k).release_use())
    S.cmd("damage {bot:Pk} 100 minecraft:generic", tick=34)
    S.at(38, lambda T: T.bot(k).respawn())
    # bot m
    zd = S.summon("zombie", -14.5, 0, 2.5, NOAI + ",Health:100f,attributes:[{id:\"minecraft:max_health\",base:100d}]")
    zl = S.summon("zombie", -12.5, 0, 2.5, NOAI + ",Health:1f")
    _give(S, m, "hotbar.0", "iron_sword")
    S.at(3, lambda T: T.bot(m).hotbar(0))
    S.at(20, lambda T: (T.bot(m).look_at_entity(T.eid(zd)), T.bot(m).attack(T.eid(zd))))
    S.at(40, lambda T: (T.bot(m).look_at_entity(T.eid(zd)), T.bot(m).attack(T.eid(zd))))
    S.at(44, lambda T: (T.bot(m).look_at_entity(T.eid(zl)), T.bot(m).attack(T.eid(zl))))
    S.cmd("damage {bot:Pv} 100 minecraft:player_attack by {bot:Pm}", tick=48)
    # bot z: villager, enchanting table, cows, target, bed
    vl = S.summon("villager", -1.5, 0, 2.5, NOAI + ',VillagerData:{profession:"minecraft:farmer",level:1,type:"minecraft:plains"},Xp:0,'
                  'Offers:{Recipes:[{buy:{id:"minecraft:emerald",count:1},sell:{id:"minecraft:bread",count:2},maxUses:3,uses:0,xp:3,'
                  'priceMultiplier:0.05f,demand:0,specialPrice:0}]}')
    _give(S, z, "hotbar.0", "emerald 6")
    S.at(3, lambda T: (T.bot(z).look_at_entity(T.eid(vl)), T.bot(z).interact(T.eid(vl))))
    S.at(6, lambda T: T.bot(z).send("select_trade", W().varint(0).bytes()))
    S.at(8, lambda T: T.bot(z).container_click(2, 0, 1))
    S.at(11, lambda T: T.bot(z).close_container())
    S.block(2, 0, 2, "enchanting_table")
    _give(S, z, "hotbar.1", "diamond_sword", tick=12)
    _give(S, z, "hotbar.2", "lapis_lazuli 8", tick=12)
    S.cmd("xp set {bot:Pz} 30 levels", tick=12)
    _use_on(S, z, 14, 2, 0, 2)
    S.at(16, lambda T: T.bot(z).container_click(30, 0, 1))
    S.at(17, lambda T: T.bot(z).container_click(31, 0, 1))
    S.at(19, lambda T: T.bot(z).send("container_button_click", W().varint(T.bot(z).open_container_id()).varint(0).bytes()))
    S.at(22, lambda T: T.bot(z).close_container())
    c1 = S.summon("cow", 4.5, 0, 3.5, "PersistenceRequired:1b,Silent:1b")
    c2 = S.summon("cow", 5.5, 0, 3.5, "PersistenceRequired:1b,Silent:1b")
    # a fence pen around the two cows: free cows stroll for 26 ticks before they are fed, and the 60 love ticks then only just
    # fit before the score is read at tick 100 (one vanilla run ended with `animals_bred` 0)
    for fx, fz in [(3, 2), (4, 2), (5, 2), (6, 2), (3, 3), (6, 3), (3, 4), (4, 4), (5, 4), (6, 4)]:
        S.block(fx, 0, fz, "oak_fence")
    _give(S, z, "hotbar.3", "wheat 4", tick=23)
    S.at(24, lambda T: T.bot(z).hotbar(3))
    S.at(26, lambda T: (T.bot(z).look_at_entity(T.eid(c1)), T.bot(z).interact(T.eid(c1))))
    S.at(28, lambda T: (T.bot(z).look_at_entity(T.eid(c2)), T.bot(z).interact(T.eid(c2))))
    S.block(0, 1, 5, "target")
    _give(S, z, "hotbar.4", "bow", tick=30)
    _give(S, z, "hotbar.5", "arrow 4", tick=30)
    S.at(31, lambda T: (T.bot(z).hotbar(4), T.bot(z).look_at(*S.abs(0.5, 1.9, 5.5))))
    S.at(32, lambda T: T.bot(z).use_item())
    S.at(51, lambda T: T.bot(z).release_use())
    S.block(-4, 0, 0, "red_bed[facing=south,part=foot]")
    S.block(-4, 0, 1, "red_bed[facing=south,part=head]")
    _use_on(S, z, 60, -4, 0, 1, 1)
    owner = {"sdt": "Pk", "sdr": "Pk", "sda": "Pk", "sdb": "Pk", "sde": "Pk", "sdd": "Pm", "smk": "Pm", "spk": "Pm",
             "str": "Pz", "sen": "Pz", "sbr": "Pz", "stg": "Pz", "ssl": "Pz"}
    for p, (obj, _) in zip(ps, crit):
        store(S, p, 100, f"run scoreboard players get {{bot:{owner[obj]}}} {obj}", how="result")
    px = S.summon("zombie", 8.5, 0, 9.5, NOAI + ",Invulnerable:1b", label=f"dpx_{S.idx}")
    store(S, px, 100, "run scoreboard players get {bot:Pv} sde", how="result")


def prog03_builtin_criteria(S):
    """PROG-03: the built-in criteria update by themselves: `health` (damage, regeneration, healing), `xp` and `level` (`/xp`), `food` (hunger
    effect), `armor` (helmet, chestplate), `air` (head in water), `deathCount`, `playerKillCount`, `totalKillCount`, `teamkill.blue`,
    `killedByTeam.red` (bot A on team red kills bot B on team blue through `/damage ... by`, and a zombie), and the `trigger` criterion with
    `/scoreboard players enable` plus `/trigger`. The objectives are on the sidebar / list / below_name slots with hearts render type. Compared:
    the set_score / set_objective / set_display_objective / reset_score / set_player_team packets (exact bytes, per tick, both bots) and the
    final score of every (objective, player) pair."""
    S.rules(**{**RULES, "time": 18011})   # own server run: the sidebar/list objectives show every online player
    S.extent = (-32, -32, 32, 32)
    a = S.bot("Sa", 0.5, 0, 0.5)
    b = S.bot("Sb", 2.5, 0, 0.5)
    z = S.summon("zombie", -2.5, 0, 0.5, NOAI)
    S.at(1, lambda T: [C.rejoin(T, a, C.RawBot, raw=SB_RAW), C.rejoin(T, b, C.RawBot, raw=SB_RAW)])
    objs = [("hp", "health"), ("xpo", "xp"), ("lvl", "level"), ("fd", "food"), ("ar", "armor"), ("air", "air"), ("dth", "deathCount"),
            ("pk", "playerKillCount"), ("tk", "totalKillCount"), ("tmk", "teamkill.blue"), ("kbt", "killedByTeam.red"), ("trg", "trigger"),
            ("dm", "dummy")]
    na, nb = "Sa", "Sb"
    cs = {2: ["team add red", "team add blue", "team modify red color red", "team modify blue color blue",
              "team join red {bot:Sa}", "team join blue {bot:Sb}"]}
    cs[3] = [f"scoreboard objectives add {o} {c}" for o, c in objs[:7]]
    cs[4] = [f"scoreboard objectives add {o} {c}" for o, c in objs[7:]]
    cs[5] = ["scoreboard objectives setdisplay sidebar hp", "scoreboard objectives setdisplay list hp",
             "scoreboard objectives setdisplay below_name xpo",
             "scoreboard objectives setdisplay sidebar.team.red dm", "scoreboard players set {bot:Sa} dm 7"]
    cs[6] = ["scoreboard objectives modify hp rendertype hearts"]
    cs[7] = ["damage {bot:Sa} 3 minecraft:generic", "xp add {bot:Sa} 50 points"]
    cs[8] = ["xp add {bot:Sa} 4 levels", "effect give {bot:Sa} minecraft:regeneration 3 3 true", "scoreboard objectives modify hp rendertype integer"]
    cs[9] = ["item replace entity {bot:Sa} armor.head with iron_helmet", "item replace entity {bot:Sa} armor.chest with diamond_chestplate"]
    cs[10] = ["effect give {bot:Sa} minecraft:hunger 4 255 true"]
    cs[14] = ["execute positioned {x0} {y0} {z0} run setblock ~ ~1 ~ water"]
    cs[24] = ["execute positioned {x0} {y0} {z0} run setblock ~ ~1 ~ air"]
    cs[26] = ["effect give {bot:Sb} minecraft:resistance 1 0 true"]
    cs[27] = [f"damage {{bot:Sb}} 100 minecraft:player_attack by {{bot:Sa}}"]
    cs[30] = ["damage %s 100 minecraft:player_attack by {bot:Sa}" % U(z)]
    cs[32] = ["kill {bot:Sa}"]
    cs[34] = ["scoreboard players enable {bot:Sa} trg", "scoreboard players set {bot:Sb} dm 3", "scoreboard players add {bot:Sb} dm 9",
              "scoreboard players reset {bot:Sa} dm", "scoreboard objectives setdisplay sidebar"]
    cs[36] = ["team leave {bot:Sa}", "scoreboard objectives remove hp"]
    for t, lst in cs.items():
        for c in lst:
            S.cmd(c, tick=t)
    S.at(28, lambda T: T.bot(b).respawn())
    S.at(33, lambda T: T.bot(a).respawn())
    # `/trigger` from the bot itself is a chat command packet: send it once the trigger score is enabled
    S.at(36, lambda T: T.bot(a).send("chat_command", C.W().string("trigger trg add 5").bytes()))
    names = [na, nb]
    pairs = [(o, n_) for o, _ in objs for n_ in names]
    ps = probes(S, len(pairs))
    for p, (o, n_) in zip(ps, pairs):
        store(S, p, 40, f"run scoreboard players get {{bot:{n_}}} {o}", how="result")
    for h in (a, b):
        S.watch(h, None, events=SB_EVENTS, event_shift=1)


def prog03_stat_criteria_and_formats(S):
    """PROG-03 (stat criteria, number formats, display names): stat-backed criteria update by themselves (`minecraft.mined:minecraft.stone` while
    the bot digs two stone blocks, `minecraft.used:minecraft.stick` for a stick used twice, `minecraft.killed:minecraft.zombie` and
    `minecraft.killed_by:minecraft.zombie` through `/damage ... by`, `minecraft.custom:minecraft.damage_taken` for a `/damage`), then the
    presentation of an objective: `displayname`, `rendertype integer / hearts`, `numberformat blank / fixed / styled` and back to the default for
    the objective, `players display numberformat` and `players display name` for one entry, `setdisplay` of list / sidebar / below_name and
    the removal of an objective. The set_score / set_objective / set_display_objective / reset_score packets of both bots are compared exactly
    per tick (1 tick of shift), and the final score of every (objective, player) pair."""
    S.rules(**{**RULES, "time": 18012})   # own server run: the sidebar objectives show every online player
    S.extent = (-32, -32, 32, 32)
    a = S.bot("Sc", 0.5, 0, 0.5, pitch=40)
    b = S.bot("Sd", 2.5, 0, 0.5)
    z = S.summon("zombie", -2.5, 0, 0.5, NOAI)
    S.at(1, lambda T: [C.rejoin(T, a, C.RawBot, raw=SB_RAW), C.rejoin(T, b, C.RawBot, raw=SB_RAW)])
    objs = [("mn", "minecraft.mined:minecraft.stone"), ("us", "minecraft.used:minecraft.stick"), ("kz", "minecraft.killed:minecraft.zombie"),
            ("kb", "minecraft.killed_by:minecraft.zombie"), ("dt", "minecraft.custom:minecraft.damage_taken"), ("fm", "dummy"),
            ("sn", "minecraft.used:minecraft.snowball"), ("eg", "minecraft.used:minecraft.egg")]
    cs = {2: [f"scoreboard objectives add {o} {c}" for o, c in objs],
          3: ["scoreboard objectives setdisplay list dt", "scoreboard objectives setdisplay sidebar fm", "scoreboard objectives setdisplay below_name mn",
              "scoreboard players set {bot:Sc} fm 11", "scoreboard players set {bot:Sd} fm 22", "scoreboard players set #hidden fm 5"],
          4: ["scoreboard objectives modify fm displayname {\"text\":\"Formats\",\"color\":\"gold\"}"],
          6: ["scoreboard objectives modify fm rendertype hearts", "damage {bot:Sc} 4 minecraft:generic"],
          8: ["scoreboard objectives modify fm rendertype integer", "scoreboard objectives modify fm numberformat blank"],
          10: ["scoreboard objectives modify fm numberformat fixed {\"text\":\"many\",\"color\":\"aqua\"}"],
          12: ["scoreboard objectives modify fm numberformat styled {\"color\":\"red\",\"bold\":true}"],
          14: ["scoreboard players display numberformat {bot:Sd} fm fixed {\"text\":\"D!\"}", "scoreboard players display name {bot:Sc} fm {\"text\":\"Custom\",\"color\":\"green\"}"],
          16: ["scoreboard players display numberformat {bot:Sd} fm", "scoreboard players display name {bot:Sc} fm", "scoreboard objectives modify fm numberformat"],
          18: ["scoreboard players add {bot:Sc} fm 4", "scoreboard players remove {bot:Sd} fm 2", "scoreboard players reset #hidden fm"],
          20: ["damage %s 100 minecraft:player_attack by {bot:Sc}" % U(z)],
          24: ["scoreboard objectives setdisplay sidebar", "scoreboard objectives modify dt displayname {\"text\":\"Taken\"}"],
          28: ["scoreboard objectives remove fm", "scoreboard objectives setdisplay list"]}
    for t, lst in cs.items():
        for c in lst:
            S.cmd(c, tick=t)
    # two stone blocks dug by the bot, a stick used twice
    S.block(0, 0, 2, "stone")
    S.block(0, 1, 2, "stone")
    X, Y, Z = S.abs(0, 0, 2)
    _give(S, a, "hotbar.0", "diamond_pickaxe")
    _give(S, a, "hotbar.1", "stick")
    _give(S, a, "hotbar.2", "snowball 4")
    _give(S, a, "hotbar.3", "egg 4")
    S.at(4, lambda T: T.bot(a).hotbar(0))
    S.at(5, lambda T: (T.bot(a).look_at(X + 0.5, Y + 0.5, Z + 0.5), T.bot(a).dig(X, Y, Z, 1, 0)))
    S.at(9, lambda T: T.bot(a).dig(X, Y, Z, 1, 2))
    S.at(11, lambda T: T.bot(a).hotbar(1))
    S.at(12, lambda T: T.bot(a).use_item())
    S.at(15, lambda T: T.bot(a).use_item())
    S.at(17, lambda T: T.bot(a).hotbar(2))
    S.at(18, lambda T: T.bot(a).use_item())
    S.at(19, lambda T: T.bot(a).hotbar(3))
    S.at(20, lambda T: T.bot(a).use_item())
    S.at(21, lambda T: T.bot(a).use_item())
    S.cmd("damage {bot:Sd} 3 minecraft:mob_attack by %s from %s" % (U(z), U(z)), tick=22)
    pairs = [(o, n_) for o, _ in objs for n_ in ("Sc", "Sd")]
    ps = probes(S, len(pairs))
    for p, (o, n_) in zip(ps, pairs):
        store(S, p, 27, f"run scoreboard players get {{bot:{n_}}} {o}", how="result")
    for h in (a, b):
        S.watch(h, None, events=SB_EVENTS, event_shift=1)


# (item to give, kind, extra setup block at the target spot or None, hold ticks). kind: air = use_item; hold = use_item, release after `hold`
# ticks; block = use_item_on the spot in front of the bot (the floor / the placed block); entity = interact with a sheep.
USED_ITEMS = [
    ("stick", "air", None, 0), ("snowball", "air", None, 0), ("egg", "air", None, 0), ("ender_pearl", "air", None, 0),
    ("experience_bottle", "air", None, 0), ("splash_potion[potion_contents={potion:\"minecraft:water\"}]", "air", None, 0),
    ("lingering_potion[potion_contents={potion:\"minecraft:water\"}]", "air", None, 0), ("knowledge_book", "air", None, 0),
    ("writable_book", "air", None, 0), ("written_book[written_book_content={title:\"t\",author:\"a\",pages:[\"p\"]}]", "air", None, 0),
    ("spyglass", "hold", None, 4), ("fishing_rod", "air", None, 0), ("carrot_on_a_stick", "air", None, 0), ("wind_charge", "air", None, 0),
    ("goat_horn[instrument=\"minecraft:ponder_goat_horn\"]", "air", None, 0), ("map", "air", None, 0), ("ender_eye", "air", None, 0),
    ("firework_rocket", "air", None, 0), ("bundle", "air", None, 0), ("golden_apple", "hold", None, 34), ("apple", "air", None, 0),
    ("milk_bucket", "hold", None, 34), ("potion[potion_contents={potion:\"minecraft:water\"}]", "hold", None, 34),
    ("bow", "hold", None, 22), ("crossbow", "hold", None, 30), ("trident", "hold", None, 12), ("shield", "hold", None, 6),
    ("totem_of_undying", "air", None, 0), ("elytra", "air", None, 0), ("iron_helmet", "air", None, 0),
    ("water_bucket", "air", None, 0), ("lava_bucket", "air", None, 0), ("bucket", "air", "water", 0), ("flint_and_steel", "block", None, 0),
    ("oak_sign", "block", None, 0), ("pig_spawn_egg", "block", None, 0), ("cake", "block", None, 0), ("tnt", "block", None, 0),
    ("stone", "block", None, 0), ("diamond_axe", "block", "oak_log", 0), ("diamond_shovel", "block", "grass_block", 0),
    ("diamond_hoe", "block", "grass_block", 0), ("shears", "block", "pumpkin", 0), ("glass_bottle", "air", "water", 0),
    ("bone_meal", "block", "wheat[age=0]", 0), ("wheat", "block", "composter[level=0]", 0), ("book", "block", "chiseled_bookshelf", 0),
    ("brush", "block", "suspicious_sand", 0), ("honeycomb", "block", "oak_sign", 0), ("ink_sac", "block", "oak_sign", 0),
    ("lead", "block", "oak_fence", 0), ("name_tag", "air", None, 0), ("diamond_sword", "air", None, 0),
    ("bow", "hold", "arrows", 22), ("crossbow[charged_projectiles=[{id:\"minecraft:arrow\",count:1}]]", "air", None, 0),
    ("diamond_pickaxe", "dig", "stone", 0), ("diamond_shovel", "dig", "dirt", 0), ("diamond_axe", "dig", "oak_log", 0),
    ("stone", "dig", "stone", 0), ("diamond_sword", "attack", None, 0), ("shears", "interact", None, 0), ("diamond_hoe", "attack", None, 0),
    ("dirt 3", "block", None, 0), ("stone 3", "block", None, 0), ("cobblestone", "block", None, 0), ("oak_planks 2", "block", None, 0),
    ("dirt", "block", "dirt", 0),
]


def prog02_used_stat_matrix(S):
    """PROG-02 (`minecraft.used` per item): every item of a wide set is used once by a survival bot, in the air or on a block / entity, and the
    `minecraft.used:<item>` objective of that item is read at the end. Counts happen at different points in vanilla (when the use itself
    succeeds, when a thrown / shot / drunk item is released or finished, when a tool changes a block, when a sword hits, when the item is
    equipped or blocks): stick, snowball, egg, ender pearl, experience / splash / lingering / water potion bottles, books, spyglass, fishing
    rod, carrot on a stick, wind charge, goat horn, maps, ender eye, firework, bundle, golden apple, milk, potion, bow, crossbow, trident, shield,
    totem, elytra and helmet (equip), buckets, flint and steel, sign, spawn egg, cake, tnt, stone, axe, shovel, hoe, shears, glass bottle,
    bone meal, composter, bookshelf, brush, honeycomb, dye, lead, name tag and a sword swing. The final score of each objective is compared."""
    S.rules(**{**RULES, "time": 6000})   # normal difficulty: peaceful removes the probe zombies
    _flr(S)
    bot = S.bot("Ui", 0.5, 0, 0.5, pitch=35)
    cow = S.summon("cow", -2.5, 0, 1.5, NOAI)
    sheep = S.summon("sheep", 2.5, 0, 1.5, NOAI + ",Sheared:0b")
    S.cmd("effect give {bot:Ui} minecraft:haste 999 4 true", tick=1)
    names = []
    t = 4
    X, Y, Z = S.abs(0, -1, 3)
    for item, kind, setup, hold in USED_ITEMS:
        base = item.split("[")[0].split(" ")[0]
        names.append(base)
        S.cmd(f"scoreboard objectives add u{len(names) - 1} minecraft.used:minecraft.{base}", tick=2)
        # clear the spot and give the item
        S.cmd("execute positioned {x0} {y0} {z0} run fill ~-4 ~ ~1 ~4 ~3 ~5 air", tick=t - 3)
        S.cmd("execute positioned {x0} {y0} {z0} run fill ~-4 ~-1 ~1 ~4 ~-1 ~5 stone", tick=t - 3)
        S.cmd("execute positioned {x0} {y0} {z0} run kill @e[type=pig,distance=..10]", tick=t - 3)
        if setup == "arrows":
            _give(S, bot, "inventory.0", "arrow 8", tick=t - 2)
        elif setup and kind == "dig":
            S.cmd("execute positioned {x0} {y0} {z0} run setblock ~ ~ ~3 " + setup, tick=t - 2)
        elif setup:
            S.cmd("execute positioned {x0} {y0} {z0} run setblock ~ ~-1 ~3 " + setup, tick=t - 2)
        _give(S, bot, "hotbar.0", item if item not in ("elytra", "iron_helmet", "totem_of_undying") else item, tick=t - 2)
        S.at(t - 1, lambda T: T.bot(bot).hotbar(0))
        if kind == "block":
            S.at(t, lambda T, X=X, Y=Y, Z=Z: (T.bot(bot).look_at(X + 0.5, Y + 1.0, Z + 0.5), T.bot(bot).use_item_on(X, Y, Z, 1)))
        elif kind == "dig":
            S.at(t, lambda T, X=X, Y=Y, Z=Z: (T.bot(bot).look_at(X + 0.5, Y + 1.5, Z + 0.5), T.bot(bot).dig(X, Y + 1, Z, 1, 0)))
            S.at(t + 4, lambda T, X=X, Y=Y, Z=Z: T.bot(bot).dig(X, Y + 1, Z, 1, 2))
        elif kind == "attack":
            S.at(t, lambda T: (T.bot(bot).look_at_entity(T.eid(cow)), T.bot(bot).attack(T.eid(cow))))
        elif kind == "interact":
            S.at(t, lambda T: (T.bot(bot).look_at_entity(T.eid(sheep)), T.bot(bot).interact(T.eid(sheep))))
        else:
            S.at(t, lambda T, X=X, Y=Y, Z=Z: (T.bot(bot).look_at(X + 0.5, Y + 0.5, Z + 0.5), T.bot(bot).use_item()))
            if kind == "hold":
                S.at(t + hold, lambda T: T.bot(bot).release_use())
        t += max(6, hold + 4)
    for n in names:
        pass
    ps = probes(S, len(names))
    for i, p in enumerate(ps):
        store(S, p, t + 2, f"run scoreboard players get {{bot:Ui}} u{i}", how="result")
        S.record(p, "AbsorptionAmount", mode="tick")   # also per tick (the same value, makes LIVE_SHOWALL print the scores)
    S.ticks_override = t + 6


# ------------------------------------------------------------------------------------------------ PROG-04 team rules
def prog04_collision_rules(S):
    """PROG-04 (collisionRule): two overlapping zombies (0.3 blocks apart, no gravity, AI on, only pushing is compared: does `Motion` keep changing
    over ticks 3 to 12) in the same team or in two different teams, for each collision rule (always, never, pushOtherTeams, pushOwnTeam), and two
    zombies without any team. `Entity.push` / `getPushableEntities` decide through the team's collision rule whether the pair moves apart."""
    S.rules(**RULES)
    S.extent = (-32, -32, 32, 32)
    S.bot("Pc", 0.5, 0, -6.5)
    rules = ["always", "never", "pushOtherTeams", "pushOwnTeam"]
    cs = []
    pairs = []
    nb = "PersistenceRequired:1b,Silent:1b,NoGravity:1b,NoAI:1b,Rotation:[0f,0f],equipment:{head:{id:\"minecraft:iron_helmet\",count:1}}"
    k = 0
    for ri, r in enumerate(rules):
        for own in (True, False):
            x = -7.5 + k * 2.0
            a = S.summon("zombie", x, 0, 4.5, nb)
            b = S.summon("zombie", x + 0.3, 0, 4.5, nb)
            pairs.append((a, b))
            cs.append(f"team add ct{ri}")
            cs.append(f"team modify ct{ri} collisionRule {r}")
            cs.append(f"team join ct{ri} {U(a)}")
            if own:
                cs.append(f"team join ct{ri} {U(b)}")
            else:
                cs.append(f"team add cu{ri}")
                cs.append(f"team modify cu{ri} collisionRule {r}")
                cs.append(f"team join cu{ri} {U(b)}")
            k += 1
    a = S.summon("zombie", -7.5 + k * 2.0, 0, 4.5, nb)
    b = S.summon("zombie", -7.5 + k * 2.0 + 0.3, 0, 4.5, nb)
    pairs.append((a, b))
    for c in dict.fromkeys(cs):
        S.cmd(c, tick=1)
    for a, b in pairs:
        # (the first push lands on a different tick on the two servers, so the headline is whether the push keeps accelerating the pair)
        S.record(a, "Motion", mode="changed", tol=1e-3, window=(3, 12))
        S.record(b, "Motion", mode="changed", tol=1e-3, window=(3, 12))


# ------------------------------------------------------------------------------------------------ PROG-05 boss bars
def prog05_wither_bar(S):
    """PROG-05 (entity bars): the wither's boss bar for a creative bot 8 blocks away: add (name, colour, style, flags darken_screen and
    create_world_fog), progress while the wither charges up (`Invul` 40 ticks, health grows), the progress after `/damage`, a second add when
    the bot leaves and re-enters tracking range by `/tp`, and the removal when the wither dies. The boss_event packets as exact bytes (the
    bar's random uuid dropped), per tick."""
    S.rules(**{**RULES, "mob_griefing": False})
    S.extent = (-32, -32, 32, 32)
    bot = S.bot("Pw", 0.5, 0, 0.5, gamemode="creative")
    S.at(1, lambda T: C.rejoin(T, bot, C.RawBot, raw={"boss_event": 16}))
    w = S.summon("wither", 0.5, 2, 8.5, "PersistenceRequired:1b,Silent:1b,Invul:40,NoGravity:1b", tick=3)
    S.cmd("damage %s 30 minecraft:generic" % U(w), tick=30)
    S.cmd("damage %s 100 minecraft:generic" % U(w), tick=36)
    S.cmd("kill %s" % U(w), tick=50)
    S.watch(bot, None, events=("raw:boss_event",))


def prog05_bossbar_queries(S):
    """PROG-05 (command results): `/bossbar get` value/max/visible/players, `list`, `add` of an existing id, `set` of an unknown id, a value
    above max, max below value, colour/style names, `players` with an unknown selector, and `remove`; each result (and success) is stored in a
    probe zombie. Also the same bar persisting after `/save-all flush`."""
    S.rules(**RULES)
    S.extent = (-32, -32, 32, 32)
    S.bot("Pq", 0.5, 0, 0.5)
    items = [("run bossbar add parity:q1 \"Q\"", "result"), ("run bossbar add parity:q1 \"Q\"", "result"),
             ("run bossbar set parity:q1 max 40", "result"), ("run bossbar set parity:q1 value 55", "result"),
             ("run bossbar set parity:q1 value 25", "result"), ("run bossbar set parity:q1 max 20", "result"),
             ("run bossbar set parity:q1 max 0", "result"), ("run bossbar set parity:q1 visible false", "result"),
             ("run bossbar set parity:q1 visible false", "result"), ("run bossbar get parity:q1 value", "result"),
             ("run bossbar get parity:q1 max", "result"), ("run bossbar get parity:q1 visible", "result"),
             ("run bossbar get parity:q1 players", "result"), ("run bossbar set parity:q1 players @a", "result"),
             ("run bossbar get parity:q1 players", "result"), ("run bossbar set parity:q1 players @e[type=zombie,limit=1]", "result"),
             ("run bossbar set parity:q1 players @e[type=minecraft:nothing]", "result"), ("run bossbar list", "result"),
             ("run bossbar get parity:zz value", "result"), ("run bossbar set parity:q1 color purple", "result"),
             ("run bossbar set parity:q1 color purple", "result"), ("run bossbar set parity:q1 style notched_20", "result"),
             ("run bossbar set parity:q1 style notched_20", "result"), ("run bossbar add parity:q2 \"Q2\"", "result"),
             ("run bossbar list", "result"), ("run bossbar remove parity:q1", "result"), ("run bossbar remove parity:q1", "result"),
             ("run bossbar list", "result"), ("run bossbar add Bad:Id \"x\"", "result"), ("run bossbar add parity:q3 {\"text\":\"t\"}", "result")]
    ps = probes(S, len(items))
    for i, (e, how) in enumerate(items):
        store(S, ps[i], 3 + i, e, how)


def prog02_item_stats(S):
    """PROG-02: statistics of items and blocks as scoreboard stat criteria after a scripted run: `mined:dirt` (dig), `used:dirt` (place),
    `broken:iron_pickaxe` (a pickaxe at damage 249 breaks on the next block), `picked_up:apple`, `dropped:apple`, `crafted` (none),
    cauldron stats (`fill_cauldron` with a water bucket on an empty cauldron, `use_cauldron` / `clean_armor` washing a dyed leather cap,
    `clean_banner`, `clean_shulker_box`), `pot_flower` (poppy into a flower pot), `play_noteblock` (punching a note block), `play_record` (a
    disc into a jukebox) and `talked_to_villager` (interacting with a NoAI villager, menu closed the next tick). Final score of each objective."""
    S.rules(**{**RULES, "time": 18010})
    S.extent = (-32, -32, 32, 32)
    bot = S.bot("Pi", 0.5, 0, 0.5, gamemode="survival")
    n = "Pi"
    crit = [("mined", "minecraft.mined:minecraft.dirt"), ("used", "minecraft.used:minecraft.dirt"), ("broken", "minecraft.broken:minecraft.iron_pickaxe"),
            ("pick", "minecraft.picked_up:minecraft.apple"), ("drop", "minecraft.dropped:minecraft.apple"), ("fillc", CUSTOM + "fill_cauldron"),
            ("usec", CUSTOM + "use_cauldron"), ("cleana", CUSTOM + "clean_armor"), ("cleanb", CUSTOM + "clean_banner"),
            ("cleans", CUSTOM + "clean_shulker_box"), ("pot", CUSTOM + "pot_flower"), ("note", CUSTOM + "play_noteblock"),
            ("rec", CUSTOM + "play_record"), ("talk", CUSTOM + "talked_to_villager"), ("usedb", "minecraft.used:minecraft.water_bucket"),
            ("usedp", "minecraft.used:minecraft.iron_pickaxe"), ("jump", CUSTOM + "jump"), ("drops", CUSTOM + "drop"),
            ("killed", "minecraft.killed:minecraft.zombie"), ("mobk", CUSTOM + "mob_kills")]
    ps = _objectives(S, n, crit)
    S.block(0, -1, 3, "dirt")                         # mined and replaced
    S.block(-3, 0, 2, "cauldron")
    S.block(-2, 0, 2, "water_cauldron[level=3]")
    S.block(-1, 0, 2, "water_cauldron[level=3]")
    S.block(0, 0, 2, "water_cauldron[level=3]")
    S.block(1, 0, 2, "flower_pot")
    S.block(2, 0, 2, "note_block")
    S.block(3, 0, 2, "jukebox")
    S.block(-3, 0, -2, "dirt")
    vh = S.summon("villager", 0.5, 0, -2.5, NOAI + ",VillagerData:{profession:\"minecraft:librarian\",level:1,type:\"minecraft:plains\"}")
    def at(x, y, z):
        return S.abs(x, y, z)
    def use(tick, pos, face=1):
        X, Y, Z = pos
        S.at(tick, lambda T: T.bot(bot).use_item_on(X, Y, Z, face=face))
    t = 3
    give = lambda tick, slot, item: S.cmd("item replace entity {bot:%s} %s with %s" % (n, slot, item), tick=tick)
    give(t, "hotbar.0", "water_bucket")
    give(t, "hotbar.1", "leather_helmet[dyed_color=16711680]")
    give(t, "hotbar.2", "white_banner[banner_patterns=[{pattern:\"minecraft:stripe_top\",color:\"red\"}]]")
    give(t, "hotbar.3", "red_shulker_box")
    give(t, "hotbar.4", "poppy")
    give(t, "hotbar.5", "music_disc_cat")
    give(t, "hotbar.6", "iron_pickaxe[damage=249]")
    give(t, "hotbar.7", "apple 2")
    give(t, "hotbar.8", "dirt 3")
    for slot, tick, pos in ((0, 5, at(-3, 0, 2)), (1, 7, at(-2, 0, 2)), (2, 9, at(-1, 0, 2)), (3, 11, at(0, 0, 2)), (4, 13, at(1, 0, 2)), (5, 15, at(3, 0, 2))):
        S.at(tick - 1, lambda T, slot=slot: T.bot(bot).hotbar(slot))
        use(tick, pos)
    # punch the note block (start digging), mine the dirt below the bot's reach with the damaged pickaxe, drop and pick up the apple
    X, Y, Z = at(2, 0, 2)
    S.at(17, lambda T: T.bot(bot).dig(X, Y, Z, 1, 0))
    S.at(18, lambda T: T.bot(bot).dig(X, Y, Z, 1, 1))
    S.at(19, lambda T: T.bot(bot).hotbar(6))
    D = at(-3, 0, -2)
    S.at(20, lambda T: T.bot(bot).dig(D[0], D[1], D[2], 1, 0))
    S.at(21, lambda T: T.bot(bot).dig(D[0], D[1], D[2], 1, 2))
    S.at(23, lambda T: T.bot(bot).hotbar(7))
    S.at(24, lambda T: T.bot(bot).drop())
    S.at(26, lambda T: T.bot(bot).hotbar(8))
    P = at(0, -1, 3)
    S.at(27, lambda T: T.bot(bot).use_item_on(P[0], P[1], P[2], face=1))
    S.cmd("execute positioned {x0} {y0} {z0} run summon item ~0.5 ~ ~0.5 {Item:{id:\"minecraft:apple\",count:1},PickupDelay:0s,Motion:[0.0d,0.0d,0.0d]}", tick=28)
    S.at(32, lambda T: (T.bot(bot).look_at_entity(T.eid(vh)), T.bot(bot).interact(T.eid(vh))))
    S.at(34, lambda T: T.bot(bot).close_container())
    _read(S, ps, crit, n, 45)


def prog04_death_message_visibility(S):
    """PROG-04 (deathMessageVisibility): bot A (team red) dies four times, once for each value of `team modify red deathMessageVisibility`
    (always, never, hideForOtherTeams, hideForOwnTeam); B is on the same team, C on another team (blue), D has no team. The `system_chat`
    packets (the death message `death.attack.genericKill`) each of the four bots receives, per tick."""
    S.rules(**{**RULES, "time": 18013})
    S.extent = (-32, -32, 32, 32)
    bots = [S.bot("Ta", 0.5, 0, 0.5), S.bot("Tb", 3.5, 0, 0.5), S.bot("Tc", 6.5, 0, 0.5), S.bot("Td", 9.5, 0, 0.5)]
    for c in ("team add red", "team add blue", "team join red {bot:Ta} {bot:Tb}", "team join blue {bot:Tc}"):
        S.cmd(c, tick=2)
    for i, v in enumerate(("always", "never", "hideForOtherTeams", "hideForOwnTeam")):
        t = 4 + 8 * i
        S.cmd(f"team modify red deathMessageVisibility {v}", tick=t)
        S.cmd("kill {bot:Ta}", tick=t + 1)
        S.at(t + 4, lambda T: T.bot(bots[0]).respawn())
    for h in bots:
        S.watch(h, None, events=("system_chat",))


def _ints(h):
    return ",".join(str(int(h.uuid[i:i + 8], 16) - (1 << 32) if int(h.uuid[i:i + 8], 16) >= 1 << 31 else int(h.uuid[i:i + 8], 16))
                    for i in range(0, 32, 8))


def _flr(S, x0=-34, z0=-6, x1=34, z1=14):
    S.extent = (-40, -40, 40, 40)
    S.fill(x0, -1, z0, x1, -1, z1, "stone")


def _use_on(S, bot, tick, x, y, z, face=1):
    X, Y, Z = S.abs(x, y, z)
    S.at(tick, lambda T: (T.bot(bot).look_at(X + 0.5, Y + 0.5, Z + 0.5), T.bot(bot).use_item_on(X, Y, Z, face)))


def _give(S, bot, slot, item, tick=1):
    S.cmd("item replace entity {bot:%s} %s with %s" % (bot.label[:-len(str(S.idx))], slot, item), tick=tick)


def prog01_player_item_triggers(S):
    """PROG-01 (player action triggers, items): `filled_bucket` (a water bucket from a pool: the water and any-item rows are granted, the
    lava row is not), `shot_crossbow` (crossbow row, not the bow row) and `killed_by_arrow` of a 1 HP zombie shot with that crossbow (the
    any and crossbow rows, not the bow row), `using_item` for a drawn bow (not for a stick), `any_block_use` and `default_block_use` for a bot
    that right-clicks a lever and bare stone, `player_generates_container_loot` for a seeded simple dungeon chest (not the igloo table),
    `thrown_item_picked_up_by_player` for a stick thrown by another bot (and not the dirt row), `player_sheared_equipment` for a tamed wolf's
    armor cut off with shears, `brewed_potion` for an awkward potion taken from a brewing stand (not the water row), `enchanted_item` at
    an enchanting table (any, level range and sword rows), `recipe_crafted` for logs crafted into planks (not the stick row) and
    `villager_trade` for bread bought from a villager (not the sword row). Every row's granted state is read back with `@a[advancements=..]`."""
    S.rules(**RULES)
    _flr(S)
    bots = {}
    ps = probes(S, 40)
    names = [n for n, _, _ in TRIGGERS_P if n[:2] in ("pf", "px", "pk", "pu", "pb", "pl", "pt", "ps", "pw", "pe", "pc", "pv")]
    # bucket
    b = S.bot("Pf", -28.5, 0, 0.5, pitch=40)
    S.block(-28, 0, 3, "stone")
    S.fill(-29, -1, 2, -27, -1, 4, "stone")
    S.block(-28, 0, 3, "air")
    S.block(-28, -1, 3, "water")
    _give(S, b, "hotbar.0", "bucket")
    S.at(3, lambda T: T.bot(b).hotbar(0))
    X, Y, Z = S.abs(-28, -1, 3)
    S.at(6, lambda T: (T.bot(b).look_at(X + 0.5, Y + 1.0, Z + 0.5), T.bot(b).use_item()))
    # crossbow, 1 HP zombie
    cb = S.bot("Px", -23.5, 0, 0.5, pitch=3)
    _give(S, cb, "hotbar.0", "crossbow")
    _give(S, cb, "hotbar.1", "arrow 8")
    z1 = S.summon("zombie", -23.5, 0, 4.5, NOAI + ",Health:1f,Invulnerable:0b,CanPickUpLoot:0b,equipment:{head:{id:\"minecraft:stone\",count:1}}")
    S.at(3, lambda T: T.bot(cb).hotbar(0))
    S.at(4, lambda T: T.bot(cb).use_item())
    S.at(30, lambda T: T.bot(cb).release_use())
    S.at(36, lambda T: T.bot(cb).use_item())
    # bow draw (using_item) and a stick in the hand
    ub = S.bot("Pu", -18.5, 0, 0.5)
    _give(S, ub, "hotbar.0", "bow")
    _give(S, ub, "hotbar.1", "arrow 4")
    _give(S, ub, "hotbar.2", "stick")
    S.at(3, lambda T: T.bot(ub).hotbar(0))
    S.at(4, lambda T: T.bot(ub).use_item())
    S.at(16, lambda T: T.bot(ub).release_use())
    S.at(18, lambda T: T.bot(ub).hotbar(2))
    S.at(19, lambda T: T.bot(ub).use_item())
    # block use
    kb = S.bot("Pb", -13.5, 0, 0.5)
    S.block(-14, 0, 3, "lever[face=floor,facing=north,powered=false]")
    S.block(-12, 0, 3, "stone")
    _use_on(S, kb, 4, -14, 0, 3)
    _use_on(S, kb, 7, -12, 0, 3)
    # loot chest
    lb = S.bot("Pl", -8.5, 0, 0.5)
    S.block(-8, 0, 3, 'chest[facing=north]{LootTable:"minecraft:chests/simple_dungeon",LootTableSeed:42L}')
    _use_on(S, lb, 4, -8, 0, 3, 2)
    S.at(10, lambda T: T.bot(lb).close_container())
    # thrown stick picked up
    tb = S.bot("Pt", -3.5, 0, 0.5)
    thrower = S.bot("Pq", 0.5, 0, 0.5)
    S.cmd("execute positioned {x0} {y0} {z0} run summon item ~-3.5 ~ ~1.5 {Item:{id:\"minecraft:stick\",count:1},Thrower:[I;%s],PickupDelay:0s,Motion:[0.0d,0.0d,0.0d]}" % _ints(thrower), tick=3)
    # wolf armor shears
    wb = S.bot("Ps", 6.5, 0, 0.5)
    _give(S, wb, "hotbar.0", "shears")
    wolf = S.summon("wolf", 6.5, 0, 2.5, NOAI + ",Owner:[I;%s],equipment:{body:{id:\"minecraft:wolf_armor\",count:1}}" % _ints(wb))
    S.at(3, lambda T: T.bot(wb).hotbar(0))
    S.at(6, lambda T: (T.bot(wb).look_at_entity(T.eid(wolf)), T.bot(wb).interact(T.eid(wolf))))
    # brewing stand: take an awkward potion
    bb = S.bot("Pw", 11.5, 0, 0.5)
    S.block(11, 0, 3, 'brewing_stand{Items:[{Slot:0b,id:"minecraft:potion",count:1,components:{"minecraft:potion_contents":{potion:"minecraft:awkward"}}}]}')
    _use_on(S, bb, 4, 11, 0, 3)
    S.at(8, lambda T: T.bot(bb).container_click(0, 0, 1))
    S.at(11, lambda T: T.bot(bb).close_container())
    # enchanting table
    eb = S.bot("Pe", 16.5, 0, 0.5)
    S.block(16, 0, 3, "enchanting_table")
    _give(S, eb, "hotbar.0", "diamond_sword")
    _give(S, eb, "hotbar.1", "lapis_lazuli 8")
    S.cmd("xp set {bot:Pe} 30 levels", tick=2)
    _use_on(S, eb, 4, 16, 0, 3)
    S.at(6, lambda T: T.bot(eb).container_click(29, 0, 1))
    S.at(7, lambda T: T.bot(eb).container_click(30, 0, 1))
    S.at(9, lambda T: T.bot(eb).send("container_button_click", W().varint(T.bot(eb).open_container_id()).varint(0).bytes()))
    S.at(12, lambda T: T.bot(eb).close_container())
    # crafting table
    cr = S.bot("Pc", 21.5, 0, 0.5)
    S.block(21, 0, 3, "crafting_table")
    _give(S, cr, "hotbar.0", "oak_log 4")
    _use_on(S, cr, 4, 21, 0, 3)
    S.at(6, lambda T: T.bot(cr).container_click(37, 0, 1))
    S.at(8, lambda T: T.bot(cr).container_click(0, 0, 1))
    S.at(11, lambda T: T.bot(cr).close_container())
    # villager trade
    vb = S.bot("Pv", 26.5, 0, 0.5)
    v = S.summon("villager", 26.5, 0, 2.5, NOAI + ',VillagerData:{profession:"minecraft:farmer",level:1,type:"minecraft:plains"},Xp:0,'
                 'Offers:{Recipes:[{buy:{id:"minecraft:emerald",count:1},sell:{id:"minecraft:bread",count:2},maxUses:3,uses:0,xp:3,'
                 'priceMultiplier:0.05f,demand:0,specialPrice:0}]}')
    _give(S, vb, "hotbar.0", "emerald 6")
    S.at(3, lambda T: (T.bot(vb).look_at_entity(T.eid(v)), T.bot(vb).interact(T.eid(v))))
    S.at(6, lambda T: T.bot(vb).send("select_trade", W().varint(0).bytes()))
    S.at(8, lambda T: T.bot(vb).container_click(2, 0, 1))
    S.at(11, lambda T: T.bot(vb).close_container())
    for p, n in zip(ps, names):
        store(S, p, 60, has(n))
    S.record(z1, "Health", mode="final")


def prog01_world_triggers(S):
    """PROG-01 (player action triggers, world): `cured_zombie_villager` (a zombie villager with a conversion time and the bot as converting
    player; any row and the villager row), `kill_mob_near_sculk_catalyst` (a zombie killed with `/damage .. by <bot>` three blocks from a
    sculk catalyst), `bee_nest_destroyed` (a bee nest with three bees dug by the bot: any and three-bee rows, not the beehive row),
    `fall_from_height` (a bot positioned 18 blocks above the floor falls with client positions: the 15 block row is granted, the 40 block
    row is not), `levitation` (levitation for 30 ticks and a client that rises 0.2 per tick: the 3 block row, not the 80 block row) and
    `bred_animals` (two cows fed wheat by the bot next to each other: the cow row, not the pig row). Granted state of every row at the end."""
    S.rules(**RULES)
    _flr(S)
    ps = probes(S, 20)
    names = [n for n, _, _ in TRIGGERS_P if n[:2] in ("pz", "pq", "pn", "pd", "pg", "pr")]
    zb = S.bot("Pz", -26.5, 0, 0.5)
    S.summon("zombie_villager", -26.5, 0, 2.5, NOAI + ",ConversionTime:20,ConversionPlayer:[I;%s],VillagerData:{profession:\"minecraft:none\",level:1,type:\"minecraft:plains\"}" % _ints(zb))
    qb = S.bot("Pq", -20.5, 0, 0.5)
    S.block(-20, 0, 4, "sculk_catalyst")
    qz = S.summon("zombie", -20.5, 0, 2.5, NOAI + ",Health:5f,equipment:{head:{id:\"minecraft:stone\",count:1}}")
    S.cmd("damage %s 20 minecraft:player_attack by {bot:Pq}" % U(qz), tick=5)
    nb = S.bot("Pn", -14.5, 0, 0.5, pitch=35)
    S.block(-14, 0, 2, 'bee_nest{bees:[{entity_data:{id:"minecraft:bee"},min_ticks_in_hive:100,ticks_in_hive:0},{entity_data:{id:"minecraft:bee"},min_ticks_in_hive:100,ticks_in_hive:0},{entity_data:{id:"minecraft:bee"},min_ticks_in_hive:100,ticks_in_hive:0}]}')
    X, Y, Z = S.abs(-14, 0, 2)
    S.at(4, lambda T: (T.bot(nb).look_at(X + 0.5, Y + 0.5, Z + 0.5), T.bot(nb).dig(X, Y, Z, 3, 0)))
    S.at(30, lambda T: T.bot(nb).dig(X, Y, Z, 3, 2))
    fb = S.bot("Pd", -8.5, 0, 0.5)
    S.cmd("execute positioned {x0} {y0} {z0} run tp {bot:Pd} ~-8.5 ~18 ~0.5", tick=3)
    FX, FY, FZ = S.abs(-8.5, 0, 0.5)
    for k in range(19):
        S.at(5 + k, lambda T, k=k: T.bot(fb).move(x=FX, y=FY + 18 - (k + 1), z=FZ, on_ground=(k == 18)))
    lb = S.bot("Pg", -2.5, 0, 0.5)
    S.cmd("effect give {bot:Pg} minecraft:levitation 30 0 true", tick=3)
    LX, LY, LZ = S.abs(-2.5, 0, 0.5)
    for k in range(30):
        S.at(4 + k, lambda T, k=k: T.bot(lb).move(x=LX, y=LY + 0.2 * (k + 1), z=LZ, on_ground=False))
    rb = S.bot("Pr", 3.5, 0, 0.5)
    _give(S, rb, "hotbar.0", "wheat 4")
    c1 = S.summon("cow", 3.5, 0, 2.5, "PersistenceRequired:1b,Silent:1b")
    c2 = S.summon("cow", 4.5, 0, 2.5, "PersistenceRequired:1b,Silent:1b")
    S.at(3, lambda T: T.bot(rb).hotbar(0))
    S.at(5, lambda T: (T.bot(rb).look_at_entity(T.eid(c1)), T.bot(rb).interact(T.eid(c1))))
    S.at(8, lambda T: (T.bot(rb).look_at_entity(T.eid(c2)), T.bot(rb).interact(T.eid(c2))))
    for p, n in zip(ps, names):
        store(S, p, 118, has(n))
        S.record(p, "AbsorptionAmount", mode="tick")   # per tick as well: LIVE_SHOWALL then prints the granted state of every row


def prog01_more_triggers(S):
    """PROG-01 (player action triggers, forced): `entity_killed_player` (a bot killed with `/damage .. by <zombie>`: the any row and the
    zombie row, not the skeleton row), `tame_animal` (12 NoAI wolves given a bone each by one bot: taming is a 1 in 3 draw per wolf (D1), so
    the wolf row is granted on both servers with a 99 percent chance and the cat row is not), `ride_entity_in_lava` (a bot on a NoAI strider
    standing in a lava pool: every tick in lava after the first fires the trigger; the any row and the strider row, not the boat row and not
    the 50 block row) and `channeled_lightning` (a thrown channeling trident hits a NoAI zombie in thunder: the any row and the zombie row,
    not the pig row). Own server run (thunder). Every row's granted state is read back with `@a[advancements=..]`."""
    S.rules(max_command_forks=65536, **RULES)
    _flr(S)
    names = [n for n, _, _ in TRIGGERS_Q]
    ps = probes(S, len(names))
    # entity_killed_player
    kb = S.bot("Bk", -30.5, 0, 0.5)
    kz = S.summon("zombie", -30.5, 0, 2.5, NOAI + ",Invulnerable:1b")
    S.cmd("damage %s 100 minecraft:mob_attack by %s" % ("{bot:Bk}", U(kz)), tick=6)
    # tame_animal
    tb = S.bot("Bt", -24.5, 0, 0.5)
    _give(S, tb, "hotbar.0", "bone 16")
    wolves = [S.summon("wolf", -26.5 + 1.0 * (i % 6), 0, 1.5 + (i // 6), NOAI + ",Invulnerable:1b") for i in range(12)]
    S.at(3, lambda T: T.bot(tb).hotbar(0))
    for i, w in enumerate(wolves):
        S.at(5 + 2 * i, lambda T, w=w: (T.bot(tb).look_at_entity(T.eid(w)), T.bot(tb).interact(T.eid(w))))
    # ride_entity_in_lava
    rb = S.bot("Br", -18.5, 0, 0.5)
    S.fill(-21, -1, 1, -16, -1, 5, "stone")
    S.fill(-20, -1, 2, -17, -1, 4, "lava")
    st = S.summon("strider", -18.5, -0.5, 3.5, NOAI + ",Invulnerable:1b")
    S.cmd("ride {bot:Br} mount %s" % U(st), tick=8)
    # channeled_lightning (thunder)
    cb = S.bot("Bc", -10.5, 0, 0.5)
    cz = S.summon("zombie", -10.5, 0, 6.5, NOAI + ",Invulnerable:1b,equipment:{head:{id:\"minecraft:stone\",count:1}}")
    _give(S, cb, "hotbar.0", "trident[enchantments={channeling:1}]")
    S.cmd("weather thunder", tick=2)
    S.at(4, lambda T: T.bot(cb).hotbar(0))
    S.at(6, lambda T: (T.bot(cb).look_at_entity(T.eid(cz)), T.bot(cb).use_item()))
    S.at(28, lambda T: T.bot(cb).release_use())
    for p, n in zip(ps, names):
        store(S, p, 110, has(n))
    S.cmd("weather clear", tick=112)


def prog09_xp_and_food_sync(S):
    """PROG-09: experience and food display sync of a survival bot: `/xp add|set` in points and levels (crossing a level boundary, several
    levels at once, back down, set to zero), and the food state changing through `hunger`,
    `saturation` and `instant_health` effects and `/damage`. Every tick the bot's `XpTotal`, `XpLevel`, `XpP`, `foodLevel`, `foodSaturationLevel`
    and the received `set_experience`, `set_health` and `sound` packets (the level up sound) are compared."""
    S.rules(**RULES)
    bot = S.bot("Px", 0.5, 0, 0.5)
    T0 = 105   # the level up sound needs `tickCount - 100 > lastLevelUpTime (0)`
    seq = ["xp add {bot:Px} 7 points", "xp add {bot:Px} 3 levels", "xp add {bot:Px} 1 points", "xp add {bot:Px} 20 levels", "xp set {bot:Px} 5 levels",
           "xp add {bot:Px} -2 levels", "xp set {bot:Px} 0 points", "xp add {bot:Px} 1000 points", "xp set {bot:Px} 0 levels"]
    for i, c in enumerate(seq):
        S.cmd(c, tick=T0 + 3 + 2 * i)
    S.cmd("effect give {bot:Px} minecraft:hunger 5 9", tick=T0 + 30)
    S.cmd("effect give {bot:Px} minecraft:saturation 1 0", tick=T0 + 45)
    S.cmd("effect clear {bot:Px} minecraft:hunger", tick=T0 + 46)
    S.cmd("damage {bot:Px} 3 minecraft:generic", tick=T0 + 50)
    S.record(bot, "XpTotal", "XpLevel", "XpP", "foodLevel", "foodSaturationLevel", "foodExhaustionLevel", tol=1e-4)
    S.watch(bot, None, events=("set_experience", "set_health", "sound"), event_ignore=("pitch", "seed"))


def prog01_result_triggers(S):
    """PROG-01 (results and effect sources): `recipe_crafted` from the smithing table (an armor trim, with ingredient predicates), the
    stonecutter and a furnace result (which reports no ingredients), the built-in trim advancement, `effects_changed` from a drunk potion
    and the axolotl's regeneration as an effect `source` (data pack row and the built-in `husbandry/kill_axolotl_target`)."""
    S.rules(**RULES)
    _flr(S)
    ps = probes(S, len(TRIGGERS_R) + 2)
    # smithing: shift-click template, base and addition in, shift-click the result out
    sm = S.bot("Ps", -20.5, 0, 0.5)
    S.block(-21, 0, 3, "smithing_table")
    for i, item in enumerate(("coast_armor_trim_smithing_template", "iron_chestplate", "gold_ingot")):
        _give(S, sm, "hotbar.%d" % i, item)
    _use_on(S, sm, 4, -21, 0, 3, 2)
    for i in range(3):
        S.at(8 + 2 * i, lambda T, i=i: T.bot(sm).container_click(31 + i, 0, 1))
    S.at(16, lambda T: T.bot(sm).container_click(3, 0, 1))
    # stonecutter: the first offered recipe
    sc = S.bot("Pt", -12.5, 0, 0.5)
    S.block(-13, 0, 3, "stonecutter")
    _give(S, sc, "hotbar.0", "stone 2")
    _use_on(S, sc, 4, -13, 0, 3, 2)
    S.at(8, lambda T: T.bot(sc).container_click(29, 0, 1))

    def select(T):
        b = T.bot(sc)
        b.send("container_button_click", W().varint(b.open_container_id()).varint(0).bytes())

    S.at(12, select)
    S.at(16, lambda T: T.bot(sc).container_click(1, 0, 1))
    # furnace with a finished result
    fu = S.bot("Pv", -4.5, 0, 0.5)
    S.block(-5, 0, 3, 'furnace{RecipesUsed:{"minecraft:stone":1},Items:[{Slot:2b,id:"minecraft:stone",count:1}]}')
    _use_on(S, fu, 4, -5, 0, 3, 2)
    S.at(8, lambda T: T.bot(fu).container_click(2, 0, 1))
    # drink a potion of swiftness
    dr = S.bot("Pw", 4.5, 0, 0.5)
    _give(S, dr, "hotbar.0", 'potion[potion_contents={potion:"minecraft:swiftness"}]')
    S.at(4, lambda T: T.bot(dr).hotbar(0))
    S.at(6, lambda T: T.bot(dr).use_item())
    # axolotl hunting a fish that the bot finishes off
    ax = S.bot("Px", 14.5, 0, 0.5)
    S.fill(11, 0, 3, 17, 2, 9, "glass")
    S.fill(12, 0, 4, 16, 2, 8, "water")
    fish = S.summon("cod", 14.5, 0.5, 6.5, "PersistenceRequired:1b,Health:2000f,attributes:[{id:\"minecraft:max_health\",base:2000}]")
    S.summon("axolotl", 13.5, 0.5, 6.5, "PersistenceRequired:1b")
    S.cmd(f"damage {U(fish)} 5000 minecraft:player_attack by {{bot:Px}}", tick=80)
    rows = [has(n) for n, _, _ in TRIGGERS_R]
    rows += ["if entity @a[advancements={minecraft:adventure/trim_with_any_armor_pattern=true}]",
             "if entity @a[advancements={minecraft:husbandry/kill_axolotl_target=true}]"]
    for p, expr in zip(ps, rows):
        store(S, p, 138, expr)


SCENARIOS = [
    ("prog01_command_triggers", prog01_command_triggers, 125),
    ("prog01_summoned_entities", prog01_summoned_entities, 40),
    ("prog01_player_item_triggers", prog01_player_item_triggers, 64),
    ("prog01_world_triggers", prog01_world_triggers, 122),
    ("prog02_block_interaction_stats", prog02_block_interaction_stats, 70),
    ("prog02_item_stats", prog02_item_stats, 50),
    ("prog02_combat_trade_stats", prog02_combat_trade_stats, 105),
    ("prog02_used_stat_matrix", prog02_used_stat_matrix, 594),
    ("prog03_builtin_criteria", prog03_builtin_criteria, 45),
    ("prog03_stat_criteria_and_formats", prog03_stat_criteria_and_formats, 34),
    ("prog04_collision_rules", prog04_collision_rules, 14),
    ("prog04_death_message_visibility", prog04_death_message_visibility, 42),
    ("prog05_wither_bar", prog05_wither_bar, 60),
    ("prog05_bossbar_queries", prog05_bossbar_queries, 40),
    ("prog09_xp_and_food_sync", prog09_xp_and_food_sync, 165),
    ("prog01_more_triggers", prog01_more_triggers, 116),
    ("prog01_result_triggers", prog01_result_triggers, 142),
]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
