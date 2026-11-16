"""Block-entity container behaviour, the pure-logic part (MENU-06): comparator output of a container
(AbstractContainerMenu.getRedstoneSignalFromContainer) and container locks (LockCode.CODEC + unlocksWith: ItemPredicate
semantics, NO_LOCK handling, invalid predicates). Loot filling is the `container_fill` harness; the menus are `container_menus`.
Viewer counting, lid/open sounds and block events are traced by the redstone_world scenarios (see KNOWN_ISSUES / DEVIATIONS)."""
import json
import random
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from clicks import stk  # noqa: E402

NAME = "container_blocks"
AREA = "container comparator signal + LockCode (pumpkin-core block/mod.rs calculate_comparator_output, block/lock.rs)"
ORACLE = "ContainerBlocksOracle"
PROBE = "container_blocks"

STACKS = [
    stk("dirt", 1), stk("dirt", 17), stk("dirt", 64), stk("cobblestone", 33), stk("ender_pearl", 3), stk("ender_pearl", 16),
    stk("snowball", 9), stk("egg", 16), stk("diamond_sword"), stk("diamond_sword", 1, damage=100), stk("shulker_box"),
    stk("dirt", 10, max_stack_size=16), stk("dirt", 16, max_stack_size=16), stk("dirt", 1, max_stack_size=1),
    stk("dirt", 70, max_stack_size=99), stk("dirt", 99, max_stack_size=99), stk("stick", 1), stk("apple", 12),
    stk("bundle"), stk("totem_of_undying"), stk("water_bucket"), stk("oak_boat"), stk("white_banner", 2), stk("cake"),
    stk("potion"), stk("honey_bottle", 16), stk("written_book"), stk("sign" if False else "oak_sign", 16),
]


def signal_corpus():
    rng = random.Random(0x516A)
    out = []

    def case(size, slots):
        out.append(json.dumps({"k": "signal", "size": size, "slots": slots}, separators=(",", ":")))

    for size in (1, 3, 5, 9, 27, 54):
        case(size, [])
        for s in STACKS:
            case(size, [[0, s]])
            case(size, [[i, s] for i in range(size)])
            case(size, [[size - 1, s]])
    for size in (5, 9, 27, 54):
        for k in range(1, size + 1):
            case(size, [[i, stk("dirt", 64)] for i in range(k)])
            case(size, [[i, stk("dirt", 1)] for i in range(k)])
    for _ in range(6000):
        size = rng.choice((5, 9, 27, 54))
        n = rng.randint(0, size)
        slots = sorted(rng.sample(range(size), n))
        case(size, [[i, dict(rng.choice(STACKS))] for i in slots])
    return out


ITEMS_ONLY = [
    {}, {"items": "minecraft:stick"}, {"items": ["minecraft:stick", "minecraft:apple"]}, {"items": "#minecraft:logs"},
    {"items": "#minecraft:swords"}, {"count": 3}, {"count": {"min": 2, "max": 5}}, {"count": {"min": 10}},
    {"items": "minecraft:stick", "count": {"min": 2}},
    {"components": {"minecraft:custom_name": {"text": "Key"}}},
    {"components": {"minecraft:damage": 10}},
    {"predicates": {"minecraft:damage": {"damage": {"min": 5}}}},
    {"predicates": {"minecraft:damage": {"damage": {"max": 5}}}},
    {"predicates": {"minecraft:enchantments": [{"enchantments": "minecraft:sharpness", "levels": {"min": 2}}]}},
    {"predicates": {"minecraft:enchantments": [{"levels": {"min": 1}}]}},
    {"items": "minecraft:diamond_sword", "predicates": {"minecraft:damage": {"damage": {"min": 1}}}},
    {"unknown_key": 1}, {"items": "minecraft:nonexistent_item"}, {"count": "x"}, "stick", 5, [], {"items": 7},
    {"items": "#minecraft:no_such_tag"}, {"count": {"min": 5, "max": 2}}, {"components": {"minecraft:nope": 1}},
]
LOCK_STACKS = [
    None, stk("stick", 1), stk("stick", 3), stk("apple", 1), stk("oak_log", 4), stk("diamond_sword", 1),
    stk("diamond_sword", 1, damage=10), stk("diamond_sword", 1, damage=1),
    stk("stick", 1, custom_name={"text": "Key"}), stk("stick", 1, custom_name={"text": "Other"}),
    stk("diamond_sword", 1, enchantments={"minecraft:sharpness": 3}), stk("diamond_sword", 1, enchantments={"minecraft:sharpness": 1}),
    stk("diamond_sword", 1, enchantments={"minecraft:unbreaking": 2}), stk("stick", 12), stk("cake", 1),
]


def lock_corpus():
    out = []
    for lk in ITEMS_ONLY:
        for s in LOCK_STACKS:
            out.append(json.dumps({"k": "lock", "lock": lk, "stack": s}, separators=(",", ":")))
    return out


def corpus():
    return signal_corpus() + lock_corpus()
