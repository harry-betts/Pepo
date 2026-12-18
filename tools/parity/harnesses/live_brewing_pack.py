"""ITEM-10 / EFFX-08 data pack brewing: a data pack recipe with the id of a built-in brewing recipe replaces it, and a
`minecraft:brewing_fuel` component with its own `uses` / `speed_multiplier` drives the stand. Vanilla 26.4 vs Pumpkin.

The pack `l1_brew` replaces `minecraft:brewing/potion_water_nether_wart` (water bottle + nether wart gives a `thick`
potion instead of an `awkward` one); the splash / lingering variants stay built in. Three stands are set up with
`setblock` block entity data: water bottles + nether wart (replaced recipe), splash water bottles + nether wart
(untouched recipe) and water bottles + nether wart with a fuel stack `brewing_fuel{uses:5, speed_multiplier:2.0}`.
Per tick probes: `BrewTime`, `Fuel`, and the potion in slot 0 after the brew."""
import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
sys.path.insert(0, str(Path(__file__).resolve().parent))
import live_lib as L  # noqa: E402
import live_l3_blks3 as B  # noqa: E402

NAME = "live_brewing_pack"
AREA = "data pack brewing recipe replacement and brewing_fuel component values (live, bot)"
L.PHASE_ALIGN = 80
RULES = B.RULES

DATAPACKS = {"l1_brew": {
    "pack.mcmeta": json.dumps({"pack": {"description": "l1_brew", "min_format": 121, "max_format": 121}}),
    "data/minecraft/recipe/brewing/potion_water_nether_wart.json": json.dumps({
        "type": "minecraft:brewing",
        "input": {"item": "minecraft:potion", "potion_contents": {"potions": "minecraft:water"}},
        "reagent": {"item": "minecraft:nether_wart"},
        "output": {"id": "minecraft:potion", "components": {"minecraft:potion_contents": {"potion": "minecraft:thick"}}}}),
}}

WATER = '{"minecraft:potion_contents":{potion:"minecraft:water"}}'


def item(slot, name, count, comps=""):
    return f'{{Slot:{slot}b,id:"minecraft:{name}",count:{count}' + (f",components:{comps}" if comps else "") + "}"


def stand(items, extra=",Fuel:0b,BrewTime:0s"):
    return "brewing_stand{Items:[" + ",".join(items) + "]" + extra + "}"


def brew01_pack_replacement_and_fuel_component(S):
    """ITEM-10 / EFFX-08. See the module docstring."""
    S.rules(**RULES)
    S.block(-8, 0, 8, "air")
    stands = [
        (-8, stand([item(0, "potion", 1, WATER), item(1, "potion", 1, WATER), item(3, "nether_wart", 2),
                    item(4, "blaze_powder", 2)])),
        (-4, stand([item(0, "splash_potion", 1, WATER), item(1, "splash_potion", 1, WATER), item(3, "nether_wart", 2),
                    item(4, "blaze_powder", 2)])),
        (0, stand([item(0, "potion", 1, WATER), item(1, "potion", 1, WATER), item(3, "nether_wart", 2),
                   item(4, "stick", 2, '{"minecraft:brewing_fuel":{uses:5,speed_multiplier:2.0f}}')])),
    ]
    for x, text in stands:
        B.cmd_at(S, 4, f"setblock ~{x} ~ ~8 " + text)
    for x, _ in stands:
        for t in (10, 60, 120, 205, 420):
            B.block_number(S, t, x, 0, 8, "BrewTime")
            B.block_number(S, t, x, 0, 8, "Fuel")
        B.block_has(S, 420, x, 0, 8, 'Items[{Slot:0b,components:{"minecraft:potion_contents":{potion:"minecraft:thick"}}}]')
        B.block_has(S, 420, x, 0, 8, 'Items[{Slot:0b,components:{"minecraft:potion_contents":{potion:"minecraft:awkward"}}}]')
        B.block_number(S, 420, x, 0, 8, "Items[{Slot:4b}].count")


SCENARIOS = [("brew01_pack_replacement_and_fuel_component", brew01_pack_replacement_and_fuel_component, 430)]


def run(lab, fresh=False, show=8):
    return L.run_corpus(lab, sys.modules[__name__], fresh, show)
