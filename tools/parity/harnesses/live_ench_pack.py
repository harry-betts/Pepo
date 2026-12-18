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


DATAPACKS = {"l1_ench": {
    "pack.mcmeta": json.dumps({"pack": {"description": "l1_ench", "min_format": 121, "max_format": 121}}),
    "data/minecraft/enchantment/depth_strider.json": json.dumps(_depth_strider()),
    "data/minecraft/enchantment/soul_speed.json": json.dumps(_soul_speed()),
}}


def ench10_pack_attribute_effects(S):
    """ENCH-10. See the module docstring."""
    E.ench01_attribute_enchants(S)


SCENARIOS = [("ench10_pack_attribute_effects", ench10_pack_attribute_effects, 30)]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
