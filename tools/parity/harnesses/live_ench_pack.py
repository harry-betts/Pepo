"""ENCH-10 / D105: data pack definitions of built-in enchantments reach the attribute effects. The pack `l1_ench` replaces
`depth_strider` (`water_movement_efficiency` +0.5 +0.25 per level above the first, instead of +0.3333 per level) and
`soul_speed` (`movement_speed` +0.1 +0.05 per level, `movement_efficiency` +0.5); the vanilla scenario
`ench01_attribute_enchants` (depth strider III boots, swift sneak III leggings, soul speed III / I boots on soul sand, a control,
a bot walking off the soul sand) then runs against them: the bots' `attributes` and the client's attribute view are compared
per tick, with the attribute values read through `/attribute`. Vanilla 26.4 vs Pumpkin."""
import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
sys.path.insert(0, str(Path(__file__).resolve().parent))
import live_lib as L  # noqa: E402
import live_l3_ench as E  # noqa: E402

NAME = "live_ench_pack"
AREA = "data pack enchantment attribute effects (live, bot)"
RULES = E.RULES


def _vanilla(name):
    root = Path(__file__).resolve().parents[3] / "assets" / "datapack" / "data" / "minecraft" / "enchantment"
    return json.loads((root / f"{name}.json").read_text())


def _depth_strider():
    j = _vanilla("depth_strider")
    j["effects"]["minecraft:attributes"][0]["amount"] = {"type": "minecraft:linear", "base": 0.5, "per_level_above_first": 0.25}
    return j


def _soul_speed():
    j = _vanilla("soul_speed")
    effects = j["effects"]["minecraft:location_changed"][0]["effect"]["effects"]
    effects[0]["amount"] = {"type": "minecraft:linear", "base": 0.1, "per_level_above_first": 0.05}
    effects[1]["amount"] = 0.5
    return j


def _swift_boots():
    """An enchantment with an id the build does not have: it sorts into the registry (`aqua_affinity` .. `swift_sneak`) so the
    network ids of the built-in enchantments after it shift by one."""
    return {"description": {"text": "Swift Boots"}, "supported_items": "#minecraft:enchantable/foot_armor", "weight": 2,
            "max_level": 3, "min_cost": {"base": 5, "per_level_above_first": 8}, "max_cost": {"base": 25, "per_level_above_first": 8},
            "anvil_cost": 2, "slots": ["feet"],
            "effects": {"minecraft:attributes": [{"id": "parity:swift_boots", "attribute": "minecraft:movement_speed",
                                                    "amount": {"type": "minecraft:linear", "base": 0.02, "per_level_above_first": 0.01},
                                                    "operation": "add_value"}]}}


DATAPACKS = {"l1_ench": {
    "pack.mcmeta": json.dumps({"pack": {"description": "l1_ench", "min_format": 121, "max_format": 121}}),
    "data/minecraft/enchantment/depth_strider.json": json.dumps(_depth_strider()),
    "data/minecraft/enchantment/soul_speed.json": json.dumps(_soul_speed()),
    "data/parity/enchantment/swift_boots.json": json.dumps(_swift_boots()),
}}


def ench10_pack_attribute_effects(S):
    """ENCH-10. See the module docstring."""
    E.ench01_attribute_enchants(S)


def ench10_pack_new_id(S):
    """ENCH-10 / D105: an enchantment the pack adds with a new id (`parity:swift_boots`, `movement_speed` +0.02 +0.01 per level above
    the first on boots) sits on stacks: given with the `enchantments` component, added with `/enchant`, stored in a book, and a
    built-in enchantment (`sharpness`, whose network id moved because the new entry sorts before it) next to it. Compared: the bot's
    `attributes`, the client's `movement_speed`, the inventory items (components as the client decodes them) and the `/enchant`
    answers."""
    S.rules(**RULES)
    E.floor(S)
    b0 = S.bot("Nw0", 0.5, 0, 0.5)
    E.give(S, b0, "armor.feet", 'iron_boots[enchantments={"parity:swift_boots":2,"minecraft:unbreaking":1}]')
    b1 = S.bot("Nw1", 2.5, 0, 0.5)
    E.give(S, b1, "hotbar.0", "iron_boots")
    S.cmd("enchant {bot:Nw1} parity:swift_boots 3", tick=4)
    S.cmd("item replace entity {bot:Nw1} armor.feet from entity {bot:Nw1} weapon.mainhand", tick=6)
    b2 = S.bot("Nw2", 4.5, 0, 0.5)
    E.give(S, b2, "hotbar.0", 'enchanted_book[stored_enchantments={"parity:swift_boots":1,"minecraft:sharpness":4}]')
    E.give(S, b2, "hotbar.1", 'diamond_sword[enchantments={"minecraft:sharpness":5,"minecraft:smite":2}]')
    b3 = S.bot("Nw3", 6.5, 0, 0.5)
    E.give(S, b3, "hotbar.0", "diamond_sword")
    S.cmd("enchant {bot:Nw3} parity:swift_boots 1", tick=4)
    for b in (b0, b1, b2, b3):
        S.record(b, "attributes", tol=1e-9)
        S.watch(b, None, "attributes.minecraft:movement_speed", tol=1e-9)
        S.record(b, "Inventory", mode="final")


SCENARIOS = [("ench10_pack_attribute_effects", ench10_pack_attribute_effects, 30),
             ("ench10_pack_new_id", ench10_pack_new_id, 20)]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
