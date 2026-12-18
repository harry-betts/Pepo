"""PROG-01 / D115: advancement item predicates with component predicates. Data pack advancements on `inventory_changed` whose
item predicates use `components` (exact value) and the typed `predicates` (`custom_data`, `potion_contents`, `bundle_contents`,
`container`, `attribute_modifiers`, `stored_enchantments`); a bot is given matching items and near misses (a different
`custom_data`, another potion) with `item replace`; the update_advancements packets (progress per criterion) and the
announcement messages are compared per tick against vanilla 26.4."""
import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
sys.path.insert(0, str(Path(__file__).resolve().parent))
import l2_prog_stru_biom as P  # noqa: E402
from l2_common import RawBot, rejoin, give  # noqa: E402

NAME = "live_adv_components"
AREA = "advancement item predicates with component predicates (live, bot)"
RULES = P.RULES


def inv(item_pred):
    return P._adv("minecraft:inventory_changed", {"items": [item_pred]}, "parity:root", "T")


ADV = {
    "root": P._adv("minecraft:impossible", title="Root"),
    "custom_data": inv({"items": "minecraft:stick", "predicates": {"minecraft:custom_data": "{k:1}"}}),
    "potion": inv({"items": "minecraft:potion", "predicates": {"minecraft:potion_contents": {"potions": "minecraft:healing"}}}),
    "bundle": inv({"items": "minecraft:bundle", "predicates": {"minecraft:bundle_contents": {
        "items": {"contains": [{"items": "minecraft:diamond"}], "size": {"min": 1}}}}}),
    "container": inv({"items": "minecraft:shulker_box", "predicates": {"minecraft:container": {
        "items": {"contains": [{"items": "minecraft:stick"}]}}}}),
    "attribute": inv({"items": "minecraft:iron_sword", "predicates": {"minecraft:attribute_modifiers": {
        "modifiers": {"contains": [{"attribute": "minecraft:attack_damage", "amount": {"min": 1.5}}]}}}}),
    "exact": inv({"items": "minecraft:stick", "components": {"minecraft:max_stack_size": 16}}),
    "stored": inv({"items": "minecraft:enchanted_book", "predicates": {"minecraft:stored_enchantments": [
        {"enchantments": "minecraft:sharpness", "levels": {"min": 2}}]}}),
}
DATAPACKS = {"l1_advc": {
    "pack.mcmeta": json.dumps({"pack": {"description": "l1_advc", "min_format": 121, "max_format": 121}}),
    **{f"data/parity/advancement/{k}.json": v for k, v in ADV.items()}}}

GIVES = [
    # near misses first: a different custom_data, another potion, an empty bundle
    "stick[custom_data={k:2}]",
    "potion[potion_contents={potion:\"minecraft:swiftness\"}]",
    "bundle",
    # matches
    "stick[custom_data={k:1,other:\"x\"}]",
    "potion[potion_contents={potion:\"minecraft:healing\"}]",
    "bundle[bundle_contents=[{id:\"minecraft:diamond\",count:2}]]",
    "shulker_box[container=[{slot:0,item:{id:\"minecraft:stick\",count:1}}]]",
    "iron_sword[attribute_modifiers=[{type:\"minecraft:attack_damage\",id:\"parity:x\",amount:2,operation:\"add_value\",slot:\"mainhand\"}]]",
    "enchanted_book[stored_enchantments={sharpness:3}]",
]


def advc01_component_predicates(S):
    """PROG-01 / D115. See the module docstring."""
    S.rules(max_command_forks=65536, **RULES)
    bot = S.bot("Pc", 0.5, 0, 0.5, yaw=0)
    S.at(2, lambda T: rejoin(T, bot, RawBot, parse=P.ADV_PARSE))
    for i, item in enumerate(GIVES):
        S.cmd("item replace entity {bot:Pc} hotbar.%d with %s" % (i % 9, item), tick=6 + 3 * i)
    # exact components: the max_stack_size component set explicitly
    S.cmd("item replace entity {bot:Pc} container.0 with stick[max_stack_size=16]", tick=40)
    S.watch(bot, None, events=("p:update_advancements", "system_chat"), event_shift=1)


SCENARIOS = [("advc01_component_predicates", advc01_component_predicates, 50)]


def run(lab, fresh=False, show=8):
    return P.L.run_corpus(lab, sys.modules[__name__], fresh, show)
