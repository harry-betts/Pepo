"""Vanilla codec and Pumpkin NBT round-trip for item container component slots."""
import json

NAME = "container_component"
AREA = "pumpkin-data ItemContainerContents component codec"
ORACLE = "ContainerComponentOracle"
PROBE = "container_component"


def entry(slot, item):
    return {"slot": slot, "item": item}


def stack(item="minecraft:stone", count=None, components=None):
    out = {"id": item}
    if count is not None:
        out["count"] = count
    if components is not None:
        out["components"] = components
    return out


def corpus():
    cases = [
        [],
        [entry(0, stack())],
        [entry(255, stack("minecraft:diamond", 3))],
        [entry(254, stack("minecraft:stone", 99))],
        [entry(17, stack("minecraft:air"))],
        [entry(9, stack("minecraft:stone", 2)), entry(1, stack("minecraft:dirt"))],
        [entry(1, stack("minecraft:stone")), entry(1, stack("minecraft:diamond", 2))],
        [entry(0, stack("minecraft:stone", 4, {"minecraft:damage": 17,
                                                     "minecraft:custom_data": {"marker": 23, "nested": {"ok": True}}}))],
        # Persistent stack components exercise their vanilla codecs, not just
        # the outer item-container record codec.
        [entry(4, stack("minecraft:diamond_pickaxe", 1, {"minecraft:damage": 0}))],
        [entry(4, stack("minecraft:diamond_pickaxe", 1, {"minecraft:damage": -1}))],
        [entry(4, stack("minecraft:stone", 1, {"minecraft:max_stack_size": 1}))],
        [entry(4, stack("minecraft:stone", 1, {"minecraft:max_stack_size": 0}))],
        [entry(4, stack("minecraft:stone", 1, {"minecraft:max_stack_size": 100}))],
        [entry(4, stack("minecraft:diamond_pickaxe", 1, {"minecraft:max_damage": -1}))],
        [entry(4, stack("minecraft:diamond_pickaxe", 1, {"minecraft:max_damage": 0}))],
        [entry(4, stack("minecraft:stone", 1, {"minecraft:unbreakable": {}}))],
        [entry(4, stack("minecraft:stone", 1, {"minecraft:unbreakable": {"extra": True}}))],
        [entry(4, stack("minecraft:stone", 1, {"minecraft:unbreakable": False}))],
        [entry(5, stack("minecraft:stone", 1, {"minecraft:custom_name": {"text": "tagged name"}}))],
        [entry(5, stack("minecraft:stone", 1, {"minecraft:custom_name": {"text": "red name", "color": "red", "italic": True}}))],
        [entry(5, stack("minecraft:stone", 1, {"minecraft:lore": [{"text": "first line"}, {"text": "second line"}]}))],
        [entry(5, stack("minecraft:stone", 1, {"minecraft:lore": [{"text": "underlined", "underlined": True}]}))],
        [entry(5, stack("minecraft:stone", 1, {"minecraft:lore": ["plain", 1]}))],
        [entry(5, stack("minecraft:stone", 1, {"minecraft:custom_name": 7}))],
        [entry(5, stack("minecraft:stone", 1, {"minecraft:item_name": {"text": "blue name", "color": "blue", "bold": True}}))],
        [entry(5, stack("minecraft:filled_map", 1, {"minecraft:item_name": {"translate": "filled_map.mansion"}}))],
        [entry(2, stack("minecraft:book", components={"minecraft:custom_data": {"label": "kept"}}))],
        # ItemStackTemplate defaults an absent count to one.
        [entry(3, stack("minecraft:stick"))],
        # Invalid slot bounds and wrong slot types.
        [entry(-1, stack())],
        [entry(256, stack())],
        [entry(2147483647, stack())],
        [{"slot": "1", "item": stack()}],
        [{"item": stack()}],
        # Invalid item records and stack counts.
        [entry(0, {"count": 1})],
        [entry(0, stack("minecraft:not_a_real_item", 1))],
        [entry(0, stack("minecraft:stone", 0))],
        [entry(0, stack("minecraft:stone", -1))],
        [entry(0, stack("minecraft:stone", 100))],
        [entry(0, stack("minecraft:stone", 256))],
        [entry(0, {"id": "minecraft:stone", "count": "one"})],
        [{"slot": 0, "item": "minecraft:stone"}],
        [{"slot": 0}],
        {"slot": 0, "item": stack()},
        "not a slot list",
        # The codec limits serialized records to 256, independently of slot indices.
        [entry(i, stack("minecraft:stone")) for i in range(256)],
        [entry(i, stack("minecraft:stone")) for i in range(257)],
    ]
    return (json.dumps(case, separators=(",", ":"), sort_keys=True) for case in cases)
