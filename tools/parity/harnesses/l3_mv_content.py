"""Content an older client's version lacks or names differently (row CONN-12h), for 26.2, 26.1.2 and 1.21.11.

`pumpkin-parity mv_content` writes, with Pumpkin's own packet writers in the client's version, one packet per current
(26.3) block state (`block_update`), item (`container_set_slot`), entity type (`add_entity`) and sound event (`sound`).
The client version's vanilla decoder reads every one (`MvWireOracle show`). Expectations come from the vanilla data of
both versions (`assets/multiversion/<v>.json.gz`), not from Pumpkin's tables:
  conn12h_<v>_blocks    every state of a block the client has decodes as that block with the same property values (for
                        the properties both versions have); every state of a block it lacks decodes as the block listed in
                        FALLBACK_BLOCKS (reviewed table), never air unless the current block is air-like.
  conn12h_<v>_items     every item the client has decodes as itself; every item it lacks as FALLBACK_ITEMS (never air).
  conn12h_<v>_entities  every entity type the client has spawns as itself; a type it lacks spawns as the stand-in of
                        FALLBACK_ENTITIES or is not sent (NOT_SENT).
  conn12h_<v>_sounds    every sound event the client has is sent by its id; one it lacks by name (the client looks the name
                        up in its resource packs: silent unless a pack provides it).
Every packet must decode completely (a decode error is a mismatch). Needs target/parity/pumpkin-parity and java.
Run: python3 tools/parity/parity.py l3_mv_content"""
import gzip
import json
import os
import re
import subprocess
import sys
from collections import defaultdict
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import lab  # noqa: E402

NAME = "l3_mv_content"
AREA = "older-protocol fallbacks: blocks, items, entity types and sounds a client's version lacks (26.2, 26.1.2, 1.21.11)"

MV = lab.ROOT / "tools" / "multiversion"
sys.path.insert(0, str(MV))
PROBE = Path(os.environ.get("CARGO_TARGET_DIR", lab.ROOT / "target")) / "parity" / "pumpkin-parity"
VERSIONS = ["26.3", "26.2", "26.1.2", "1.21.11"]
AIR_LIKE = {"air", "cave_air", "void_air"}

# Reviewed fallbacks (2026-12-11): current name -> the name the client of that version sees. Reviewed against the
# current block's kind and collision: poplar -> oak family, coloured wool/concrete slabs and stairs -> the oak (or, for
# red, red sandstone) shape, cinnabar/sulfur -> the tuff family (codegen BLOCK_OVERRIDES: the name heuristic picked
# slippery ice), explorer maps -> map, music_disc_bounce -> another disc, cushions (an entity item) -> stone, the sulfur
# cube -> a slime. Regenerate the candidate tables with `python3 tools/parity/harnesses/l3_mv_content.py`.
FALLBACK_BLOCKS = {
    '26.2': {   'black_concrete_slab': 'oak_slab',
        'black_concrete_stairs': 'oak_stairs',
        'black_wool_slab': 'oak_slab',
        'black_wool_stairs': 'oak_stairs',
        'blue_concrete_slab': 'oak_slab',
        'blue_concrete_stairs': 'oak_stairs',
        'blue_wool_slab': 'oak_slab',
        'blue_wool_stairs': 'oak_stairs',
        'brown_concrete_slab': 'oak_slab',
        'brown_concrete_stairs': 'oak_stairs',
        'brown_wool_slab': 'oak_slab',
        'brown_wool_stairs': 'oak_stairs',
        'cyan_concrete_slab': 'oak_slab',
        'cyan_concrete_stairs': 'oak_stairs',
        'cyan_wool_slab': 'oak_slab',
        'cyan_wool_stairs': 'oak_stairs',
        'gray_concrete_slab': 'oak_slab',
        'gray_concrete_stairs': 'oak_stairs',
        'gray_wool_slab': 'oak_slab',
        'gray_wool_stairs': 'oak_stairs',
        'green_concrete_slab': 'oak_slab',
        'green_concrete_stairs': 'oak_stairs',
        'green_wool_slab': 'oak_slab',
        'green_wool_stairs': 'oak_stairs',
        'light_blue_concrete_slab': 'oak_slab',
        'light_blue_concrete_stairs': 'oak_stairs',
        'light_blue_wool_slab': 'oak_slab',
        'light_blue_wool_stairs': 'oak_stairs',
        'light_gray_concrete_slab': 'oak_slab',
        'light_gray_concrete_stairs': 'oak_stairs',
        'light_gray_wool_slab': 'oak_slab',
        'light_gray_wool_stairs': 'oak_stairs',
        'lime_concrete_slab': 'oak_slab',
        'lime_concrete_stairs': 'oak_stairs',
        'lime_wool_slab': 'oak_slab',
        'lime_wool_stairs': 'oak_stairs',
        'magenta_concrete_slab': 'oak_slab',
        'magenta_concrete_stairs': 'oak_stairs',
        'magenta_wool_slab': 'oak_slab',
        'magenta_wool_stairs': 'oak_stairs',
        'orange_concrete_slab': 'oak_slab',
        'orange_concrete_stairs': 'oak_stairs',
        'orange_poplar_leaves': 'oak_leaves',
        'orange_wool_slab': 'oak_slab',
        'orange_wool_stairs': 'oak_stairs',
        'pink_concrete_slab': 'oak_slab',
        'pink_concrete_stairs': 'oak_stairs',
        'pink_wool_slab': 'oak_slab',
        'pink_wool_stairs': 'oak_stairs',
        'poplar_button': 'oak_button',
        'poplar_door': 'oak_door',
        'poplar_fence': 'oak_fence',
        'poplar_fence_gate': 'oak_fence_gate',
        'poplar_hanging_sign': 'oak_hanging_sign',
        'poplar_log': 'oak_log',
        'poplar_planks': 'oak_planks',
        'poplar_pressure_plate': 'oak_pressure_plate',
        'poplar_sapling': 'oak_sapling',
        'poplar_shelf': 'oak_shelf',
        'poplar_sign': 'oak_sign',
        'poplar_slab': 'oak_slab',
        'poplar_stairs': 'oak_stairs',
        'poplar_trapdoor': 'oak_trapdoor',
        'poplar_wall_hanging_sign': 'oak_wall_hanging_sign',
        'poplar_wall_sign': 'oak_wall_sign',
        'poplar_wood': 'oak_wood',
        'potted_poplar_sapling': 'potted_oak_sapling',
        'purple_concrete_slab': 'oak_slab',
        'purple_concrete_stairs': 'oak_stairs',
        'purple_wool_slab': 'oak_slab',
        'purple_wool_stairs': 'oak_stairs',
        'red_concrete_slab': 'red_sandstone_slab',
        'red_concrete_stairs': 'red_sandstone_stairs',
        'red_poplar_leaves': 'oak_leaves',
        'red_shrub': 'red_tulip',
        'red_wool_slab': 'red_sandstone_slab',
        'red_wool_stairs': 'red_sandstone_stairs',
        'shelf_mushroom': 'cocoa',
        'straw_bed': 'red_bed',
        'stripped_poplar_log': 'stripped_oak_log',
        'stripped_poplar_wood': 'stripped_oak_wood',
        'white_concrete_slab': 'oak_slab',
        'white_concrete_stairs': 'oak_stairs',
        'white_wool_slab': 'oak_slab',
        'white_wool_stairs': 'oak_stairs',
        'yellow_concrete_slab': 'oak_slab',
        'yellow_concrete_stairs': 'oak_stairs',
        'yellow_poplar_leaves': 'oak_leaves',
        'yellow_wool_slab': 'oak_slab',
        'yellow_wool_stairs': 'oak_stairs'},
    '26.1.2': {   'black_concrete_slab': 'oak_slab',
        'black_concrete_stairs': 'oak_stairs',
        'black_wool_slab': 'oak_slab',
        'black_wool_stairs': 'oak_stairs',
        'blue_concrete_slab': 'oak_slab',
        'blue_concrete_stairs': 'oak_stairs',
        'blue_wool_slab': 'oak_slab',
        'blue_wool_stairs': 'oak_stairs',
        'brown_concrete_slab': 'oak_slab',
        'brown_concrete_stairs': 'oak_stairs',
        'brown_wool_slab': 'oak_slab',
        'brown_wool_stairs': 'oak_stairs',
        'chiseled_cinnabar': 'chiseled_tuff',
        'chiseled_sulfur': 'chiseled_tuff',
        'cinnabar': 'tuff',
        'cinnabar_brick_slab': 'brick_slab',
        'cinnabar_brick_stairs': 'brick_stairs',
        'cinnabar_brick_wall': 'brick_wall',
        'cinnabar_bricks': 'bricks',
        'cinnabar_slab': 'tuff_slab',
        'cinnabar_stairs': 'tuff_stairs',
        'cinnabar_wall': 'tuff_wall',
        'cyan_concrete_slab': 'oak_slab',
        'cyan_concrete_stairs': 'oak_stairs',
        'cyan_wool_slab': 'oak_slab',
        'cyan_wool_stairs': 'oak_stairs',
        'gray_concrete_slab': 'oak_slab',
        'gray_concrete_stairs': 'oak_stairs',
        'gray_wool_slab': 'oak_slab',
        'gray_wool_stairs': 'oak_stairs',
        'green_concrete_slab': 'oak_slab',
        'green_concrete_stairs': 'oak_stairs',
        'green_wool_slab': 'oak_slab',
        'green_wool_stairs': 'oak_stairs',
        'light_blue_concrete_slab': 'oak_slab',
        'light_blue_concrete_stairs': 'oak_stairs',
        'light_blue_wool_slab': 'oak_slab',
        'light_blue_wool_stairs': 'oak_stairs',
        'light_gray_concrete_slab': 'oak_slab',
        'light_gray_concrete_stairs': 'oak_stairs',
        'light_gray_wool_slab': 'oak_slab',
        'light_gray_wool_stairs': 'oak_stairs',
        'lime_concrete_slab': 'oak_slab',
        'lime_concrete_stairs': 'oak_stairs',
        'lime_wool_slab': 'oak_slab',
        'lime_wool_stairs': 'oak_stairs',
        'magenta_concrete_slab': 'oak_slab',
        'magenta_concrete_stairs': 'oak_stairs',
        'magenta_wool_slab': 'oak_slab',
        'magenta_wool_stairs': 'oak_stairs',
        'orange_concrete_slab': 'oak_slab',
        'orange_concrete_stairs': 'oak_stairs',
        'orange_poplar_leaves': 'oak_leaves',
        'orange_wool_slab': 'oak_slab',
        'orange_wool_stairs': 'oak_stairs',
        'pink_concrete_slab': 'oak_slab',
        'pink_concrete_stairs': 'oak_stairs',
        'pink_wool_slab': 'oak_slab',
        'pink_wool_stairs': 'oak_stairs',
        'polished_cinnabar': 'polished_tuff',
        'polished_cinnabar_slab': 'polished_tuff_slab',
        'polished_cinnabar_stairs': 'polished_tuff_stairs',
        'polished_cinnabar_wall': 'polished_tuff_wall',
        'polished_sulfur': 'polished_tuff',
        'polished_sulfur_slab': 'polished_tuff_slab',
        'polished_sulfur_stairs': 'polished_tuff_stairs',
        'polished_sulfur_wall': 'polished_tuff_wall',
        'poplar_button': 'oak_button',
        'poplar_door': 'oak_door',
        'poplar_fence': 'oak_fence',
        'poplar_fence_gate': 'oak_fence_gate',
        'poplar_hanging_sign': 'oak_hanging_sign',
        'poplar_log': 'oak_log',
        'poplar_planks': 'oak_planks',
        'poplar_pressure_plate': 'oak_pressure_plate',
        'poplar_sapling': 'oak_sapling',
        'poplar_shelf': 'oak_shelf',
        'poplar_sign': 'oak_sign',
        'poplar_slab': 'oak_slab',
        'poplar_stairs': 'oak_stairs',
        'poplar_trapdoor': 'oak_trapdoor',
        'poplar_wall_hanging_sign': 'oak_wall_hanging_sign',
        'poplar_wall_sign': 'oak_wall_sign',
        'poplar_wood': 'oak_wood',
        'potent_sulfur': 'tuff',
        'potted_poplar_sapling': 'potted_oak_sapling',
        'purple_concrete_slab': 'oak_slab',
        'purple_concrete_stairs': 'oak_stairs',
        'purple_wool_slab': 'oak_slab',
        'purple_wool_stairs': 'oak_stairs',
        'red_concrete_slab': 'red_sandstone_slab',
        'red_concrete_stairs': 'red_sandstone_stairs',
        'red_poplar_leaves': 'oak_leaves',
        'red_shrub': 'red_tulip',
        'red_wool_slab': 'red_sandstone_slab',
        'red_wool_stairs': 'red_sandstone_stairs',
        'shelf_mushroom': 'cocoa',
        'straw_bed': 'red_bed',
        'stripped_poplar_log': 'stripped_oak_log',
        'stripped_poplar_wood': 'stripped_oak_wood',
        'sulfur': 'tuff',
        'sulfur_brick_slab': 'brick_slab',
        'sulfur_brick_stairs': 'brick_stairs',
        'sulfur_brick_wall': 'brick_wall',
        'sulfur_bricks': 'bricks',
        'sulfur_slab': 'tuff_slab',
        'sulfur_spike': 'pointed_dripstone',
        'sulfur_stairs': 'tuff_stairs',
        'sulfur_wall': 'tuff_wall',
        'white_concrete_slab': 'oak_slab',
        'white_concrete_stairs': 'oak_stairs',
        'white_wool_slab': 'oak_slab',
        'white_wool_stairs': 'oak_stairs',
        'yellow_concrete_slab': 'oak_slab',
        'yellow_concrete_stairs': 'oak_stairs',
        'yellow_poplar_leaves': 'oak_leaves',
        'yellow_wool_slab': 'oak_slab',
        'yellow_wool_stairs': 'oak_stairs'},
    '1.21.11': {   'black_concrete_slab': 'oak_slab',
        'black_concrete_stairs': 'oak_stairs',
        'black_wool_slab': 'oak_slab',
        'black_wool_stairs': 'oak_stairs',
        'blue_concrete_slab': 'oak_slab',
        'blue_concrete_stairs': 'oak_stairs',
        'blue_wool_slab': 'oak_slab',
        'blue_wool_stairs': 'oak_stairs',
        'brown_concrete_slab': 'oak_slab',
        'brown_concrete_stairs': 'oak_stairs',
        'brown_wool_slab': 'oak_slab',
        'brown_wool_stairs': 'oak_stairs',
        'chiseled_cinnabar': 'chiseled_tuff',
        'chiseled_sulfur': 'chiseled_tuff',
        'cinnabar': 'tuff',
        'cinnabar_brick_slab': 'brick_slab',
        'cinnabar_brick_stairs': 'brick_stairs',
        'cinnabar_brick_wall': 'brick_wall',
        'cinnabar_bricks': 'bricks',
        'cinnabar_slab': 'tuff_slab',
        'cinnabar_stairs': 'tuff_stairs',
        'cinnabar_wall': 'tuff_wall',
        'cyan_concrete_slab': 'oak_slab',
        'cyan_concrete_stairs': 'oak_stairs',
        'cyan_wool_slab': 'oak_slab',
        'cyan_wool_stairs': 'oak_stairs',
        'golden_dandelion': 'dandelion',
        'gray_concrete_slab': 'oak_slab',
        'gray_concrete_stairs': 'oak_stairs',
        'gray_wool_slab': 'oak_slab',
        'gray_wool_stairs': 'oak_stairs',
        'green_concrete_slab': 'oak_slab',
        'green_concrete_stairs': 'oak_stairs',
        'green_wool_slab': 'oak_slab',
        'green_wool_stairs': 'oak_stairs',
        'light_blue_concrete_slab': 'oak_slab',
        'light_blue_concrete_stairs': 'oak_stairs',
        'light_blue_wool_slab': 'oak_slab',
        'light_blue_wool_stairs': 'oak_stairs',
        'light_gray_concrete_slab': 'oak_slab',
        'light_gray_concrete_stairs': 'oak_stairs',
        'light_gray_wool_slab': 'oak_slab',
        'light_gray_wool_stairs': 'oak_stairs',
        'lime_concrete_slab': 'oak_slab',
        'lime_concrete_stairs': 'oak_stairs',
        'lime_wool_slab': 'oak_slab',
        'lime_wool_stairs': 'oak_stairs',
        'magenta_concrete_slab': 'oak_slab',
        'magenta_concrete_stairs': 'oak_stairs',
        'magenta_wool_slab': 'oak_slab',
        'magenta_wool_stairs': 'oak_stairs',
        'orange_concrete_slab': 'oak_slab',
        'orange_concrete_stairs': 'oak_stairs',
        'orange_poplar_leaves': 'oak_leaves',
        'orange_wool_slab': 'oak_slab',
        'orange_wool_stairs': 'oak_stairs',
        'pink_concrete_slab': 'oak_slab',
        'pink_concrete_stairs': 'oak_stairs',
        'pink_wool_slab': 'oak_slab',
        'pink_wool_stairs': 'oak_stairs',
        'polished_cinnabar': 'polished_tuff',
        'polished_cinnabar_slab': 'polished_tuff_slab',
        'polished_cinnabar_stairs': 'polished_tuff_stairs',
        'polished_cinnabar_wall': 'polished_tuff_wall',
        'polished_sulfur': 'polished_tuff',
        'polished_sulfur_slab': 'polished_tuff_slab',
        'polished_sulfur_stairs': 'polished_tuff_stairs',
        'polished_sulfur_wall': 'polished_tuff_wall',
        'poplar_button': 'oak_button',
        'poplar_door': 'oak_door',
        'poplar_fence': 'oak_fence',
        'poplar_fence_gate': 'oak_fence_gate',
        'poplar_hanging_sign': 'oak_hanging_sign',
        'poplar_log': 'oak_log',
        'poplar_planks': 'oak_planks',
        'poplar_pressure_plate': 'oak_pressure_plate',
        'poplar_sapling': 'oak_sapling',
        'poplar_shelf': 'oak_shelf',
        'poplar_sign': 'oak_sign',
        'poplar_slab': 'oak_slab',
        'poplar_stairs': 'oak_stairs',
        'poplar_trapdoor': 'oak_trapdoor',
        'poplar_wall_hanging_sign': 'oak_wall_hanging_sign',
        'poplar_wall_sign': 'oak_wall_sign',
        'poplar_wood': 'oak_wood',
        'potent_sulfur': 'tuff',
        'potted_golden_dandelion': 'potted_dandelion',
        'potted_poplar_sapling': 'potted_oak_sapling',
        'purple_concrete_slab': 'oak_slab',
        'purple_concrete_stairs': 'oak_stairs',
        'purple_wool_slab': 'oak_slab',
        'purple_wool_stairs': 'oak_stairs',
        'red_concrete_slab': 'red_sandstone_slab',
        'red_concrete_stairs': 'red_sandstone_stairs',
        'red_poplar_leaves': 'oak_leaves',
        'red_shrub': 'red_tulip',
        'red_wool_slab': 'red_sandstone_slab',
        'red_wool_stairs': 'red_sandstone_stairs',
        'shelf_mushroom': 'cocoa',
        'straw_bed': 'red_bed',
        'stripped_poplar_log': 'stripped_oak_log',
        'stripped_poplar_wood': 'stripped_oak_wood',
        'sulfur': 'tuff',
        'sulfur_brick_slab': 'brick_slab',
        'sulfur_brick_stairs': 'brick_stairs',
        'sulfur_brick_wall': 'brick_wall',
        'sulfur_bricks': 'bricks',
        'sulfur_slab': 'tuff_slab',
        'sulfur_spike': 'pointed_dripstone',
        'sulfur_stairs': 'tuff_stairs',
        'sulfur_wall': 'tuff_wall',
        'white_concrete_slab': 'oak_slab',
        'white_concrete_stairs': 'oak_stairs',
        'white_wool_slab': 'oak_slab',
        'white_wool_stairs': 'oak_stairs',
        'yellow_concrete_slab': 'oak_slab',
        'yellow_concrete_stairs': 'oak_stairs',
        'yellow_poplar_leaves': 'oak_leaves',
        'yellow_wool_slab': 'oak_slab',
        'yellow_wool_stairs': 'oak_stairs'},
}
FALLBACK_ITEMS = {
    '26.2': {   'abandoned_camp_map': 'map',
        'black_concrete_slab': 'oak_slab',
        'black_concrete_stairs': 'oak_stairs',
        'black_cushion': 'stone',
        'black_wool_slab': 'oak_slab',
        'black_wool_stairs': 'oak_stairs',
        'blue_concrete_slab': 'oak_slab',
        'blue_concrete_stairs': 'oak_stairs',
        'blue_cushion': 'stone',
        'blue_wool_slab': 'oak_slab',
        'blue_wool_stairs': 'oak_stairs',
        'brown_concrete_slab': 'oak_slab',
        'brown_concrete_stairs': 'oak_stairs',
        'brown_cushion': 'stone',
        'brown_wool_slab': 'oak_slab',
        'brown_wool_stairs': 'oak_stairs',
        'buried_ancient_city_map': 'map',
        'buried_mineshaft_map': 'map',
        'buried_treasure_map': 'map',
        'buried_trial_chambers_map': 'map',
        'cyan_concrete_slab': 'oak_slab',
        'cyan_concrete_stairs': 'oak_stairs',
        'cyan_cushion': 'stone',
        'cyan_wool_slab': 'oak_slab',
        'cyan_wool_stairs': 'oak_stairs',
        'desert_pyramid_map': 'map',
        'desert_village_map': 'map',
        'gray_concrete_slab': 'oak_slab',
        'gray_concrete_stairs': 'oak_stairs',
        'gray_cushion': 'stone',
        'gray_wool_slab': 'oak_slab',
        'gray_wool_stairs': 'oak_stairs',
        'green_concrete_slab': 'oak_slab',
        'green_concrete_stairs': 'oak_stairs',
        'green_cushion': 'stone',
        'green_wool_slab': 'oak_slab',
        'green_wool_stairs': 'oak_stairs',
        'jungle_pyramid_map': 'map',
        'light_blue_concrete_slab': 'oak_slab',
        'light_blue_concrete_stairs': 'oak_stairs',
        'light_blue_cushion': 'stone',
        'light_blue_wool_slab': 'oak_slab',
        'light_blue_wool_stairs': 'oak_stairs',
        'light_gray_concrete_slab': 'oak_slab',
        'light_gray_concrete_stairs': 'oak_stairs',
        'light_gray_cushion': 'stone',
        'light_gray_wool_slab': 'oak_slab',
        'light_gray_wool_stairs': 'oak_stairs',
        'lime_concrete_slab': 'oak_slab',
        'lime_concrete_stairs': 'oak_stairs',
        'lime_cushion': 'stone',
        'lime_wool_slab': 'oak_slab',
        'lime_wool_stairs': 'oak_stairs',
        'magenta_concrete_slab': 'oak_slab',
        'magenta_concrete_stairs': 'oak_stairs',
        'magenta_cushion': 'stone',
        'magenta_wool_slab': 'oak_slab',
        'magenta_wool_stairs': 'oak_stairs',
        'ocean_monument_map': 'map',
        'orange_concrete_slab': 'oak_slab',
        'orange_concrete_stairs': 'oak_stairs',
        'orange_cushion': 'stone',
        'orange_poplar_leaves': 'oak_leaves',
        'orange_wool_slab': 'oak_slab',
        'orange_wool_stairs': 'oak_stairs',
        'pink_concrete_slab': 'oak_slab',
        'pink_concrete_stairs': 'oak_stairs',
        'pink_cushion': 'stone',
        'pink_wool_slab': 'oak_slab',
        'pink_wool_stairs': 'oak_stairs',
        'plains_village_map': 'map',
        'poplar_boat': 'oak_boat',
        'poplar_button': 'oak_button',
        'poplar_chest_boat': 'oak_chest_boat',
        'poplar_door': 'oak_door',
        'poplar_fence': 'oak_fence',
        'poplar_fence_gate': 'oak_fence_gate',
        'poplar_hanging_sign': 'oak_hanging_sign',
        'poplar_log': 'oak_log',
        'poplar_planks': 'oak_planks',
        'poplar_pressure_plate': 'oak_pressure_plate',
        'poplar_sapling': 'oak_sapling',
        'poplar_shelf': 'oak_shelf',
        'poplar_sign': 'oak_sign',
        'poplar_slab': 'oak_slab',
        'poplar_stairs': 'oak_stairs',
        'poplar_trapdoor': 'oak_trapdoor',
        'poplar_wood': 'oak_wood',
        'purple_concrete_slab': 'oak_slab',
        'purple_concrete_stairs': 'oak_stairs',
        'purple_cushion': 'stone',
        'purple_wool_slab': 'oak_slab',
        'purple_wool_stairs': 'oak_stairs',
        'red_concrete_slab': 'red_sandstone_slab',
        'red_concrete_stairs': 'red_sandstone_stairs',
        'red_cushion': 'stone',
        'red_poplar_leaves': 'oak_leaves',
        'red_shrub': 'red_tulip',
        'red_wool_slab': 'red_sandstone_slab',
        'red_wool_stairs': 'red_sandstone_stairs',
        'savanna_village_map': 'map',
        'shelf_mushroom': 'red_mushroom',
        'snowy_village_map': 'map',
        'straw_bed': 'red_bed',
        'stripped_poplar_log': 'stripped_oak_log',
        'stripped_poplar_wood': 'stripped_oak_wood',
        'swamp_hut_map': 'map',
        'taiga_village_map': 'map',
        'warm_ocean_ruins_map': 'map',
        'white_concrete_slab': 'oak_slab',
        'white_concrete_stairs': 'oak_stairs',
        'white_cushion': 'stone',
        'white_wool_slab': 'oak_slab',
        'white_wool_stairs': 'oak_stairs',
        'woodland_mansion_map': 'map',
        'yellow_concrete_slab': 'oak_slab',
        'yellow_concrete_stairs': 'oak_stairs',
        'yellow_cushion': 'stone',
        'yellow_poplar_leaves': 'oak_leaves',
        'yellow_wool_slab': 'oak_slab',
        'yellow_wool_stairs': 'oak_stairs'},
    '26.1.2': {   'abandoned_camp_map': 'map',
        'black_concrete_slab': 'oak_slab',
        'black_concrete_stairs': 'oak_stairs',
        'black_cushion': 'stone',
        'black_wool_slab': 'oak_slab',
        'black_wool_stairs': 'oak_stairs',
        'blue_concrete_slab': 'oak_slab',
        'blue_concrete_stairs': 'oak_stairs',
        'blue_cushion': 'stone',
        'blue_wool_slab': 'oak_slab',
        'blue_wool_stairs': 'oak_stairs',
        'brown_concrete_slab': 'oak_slab',
        'brown_concrete_stairs': 'oak_stairs',
        'brown_cushion': 'stone',
        'brown_wool_slab': 'oak_slab',
        'brown_wool_stairs': 'oak_stairs',
        'buried_ancient_city_map': 'map',
        'buried_mineshaft_map': 'map',
        'buried_treasure_map': 'map',
        'buried_trial_chambers_map': 'map',
        'chiseled_cinnabar': 'chiseled_tuff',
        'chiseled_sulfur': 'chiseled_tuff',
        'cinnabar': 'tuff',
        'cinnabar_brick_slab': 'brick_slab',
        'cinnabar_brick_stairs': 'brick_stairs',
        'cinnabar_brick_wall': 'brick_wall',
        'cinnabar_bricks': 'bricks',
        'cinnabar_slab': 'tuff_slab',
        'cinnabar_stairs': 'tuff_stairs',
        'cinnabar_wall': 'tuff_wall',
        'cyan_concrete_slab': 'oak_slab',
        'cyan_concrete_stairs': 'oak_stairs',
        'cyan_cushion': 'stone',
        'cyan_wool_slab': 'oak_slab',
        'cyan_wool_stairs': 'oak_stairs',
        'desert_pyramid_map': 'map',
        'desert_village_map': 'map',
        'gray_concrete_slab': 'oak_slab',
        'gray_concrete_stairs': 'oak_stairs',
        'gray_cushion': 'stone',
        'gray_wool_slab': 'oak_slab',
        'gray_wool_stairs': 'oak_stairs',
        'green_concrete_slab': 'oak_slab',
        'green_concrete_stairs': 'oak_stairs',
        'green_cushion': 'stone',
        'green_wool_slab': 'oak_slab',
        'green_wool_stairs': 'oak_stairs',
        'jungle_pyramid_map': 'map',
        'light_blue_concrete_slab': 'oak_slab',
        'light_blue_concrete_stairs': 'oak_stairs',
        'light_blue_cushion': 'stone',
        'light_blue_wool_slab': 'oak_slab',
        'light_blue_wool_stairs': 'oak_stairs',
        'light_gray_concrete_slab': 'oak_slab',
        'light_gray_concrete_stairs': 'oak_stairs',
        'light_gray_cushion': 'stone',
        'light_gray_wool_slab': 'oak_slab',
        'light_gray_wool_stairs': 'oak_stairs',
        'lime_concrete_slab': 'oak_slab',
        'lime_concrete_stairs': 'oak_stairs',
        'lime_cushion': 'stone',
        'lime_wool_slab': 'oak_slab',
        'lime_wool_stairs': 'oak_stairs',
        'magenta_concrete_slab': 'oak_slab',
        'magenta_concrete_stairs': 'oak_stairs',
        'magenta_cushion': 'stone',
        'magenta_wool_slab': 'oak_slab',
        'magenta_wool_stairs': 'oak_stairs',
        'music_disc_bounce': 'music_disc_cat',
        'ocean_monument_map': 'map',
        'orange_concrete_slab': 'oak_slab',
        'orange_concrete_stairs': 'oak_stairs',
        'orange_cushion': 'stone',
        'orange_poplar_leaves': 'oak_leaves',
        'orange_wool_slab': 'oak_slab',
        'orange_wool_stairs': 'oak_stairs',
        'pink_concrete_slab': 'oak_slab',
        'pink_concrete_stairs': 'oak_stairs',
        'pink_cushion': 'stone',
        'pink_wool_slab': 'oak_slab',
        'pink_wool_stairs': 'oak_stairs',
        'plains_village_map': 'map',
        'polished_cinnabar': 'polished_tuff',
        'polished_cinnabar_slab': 'polished_tuff_slab',
        'polished_cinnabar_stairs': 'polished_tuff_stairs',
        'polished_cinnabar_wall': 'polished_tuff_wall',
        'polished_sulfur': 'polished_tuff',
        'polished_sulfur_slab': 'polished_tuff_slab',
        'polished_sulfur_stairs': 'polished_tuff_stairs',
        'polished_sulfur_wall': 'polished_tuff_wall',
        'poplar_boat': 'oak_boat',
        'poplar_button': 'oak_button',
        'poplar_chest_boat': 'oak_chest_boat',
        'poplar_door': 'oak_door',
        'poplar_fence': 'oak_fence',
        'poplar_fence_gate': 'oak_fence_gate',
        'poplar_hanging_sign': 'oak_hanging_sign',
        'poplar_log': 'oak_log',
        'poplar_planks': 'oak_planks',
        'poplar_pressure_plate': 'oak_pressure_plate',
        'poplar_sapling': 'oak_sapling',
        'poplar_shelf': 'oak_shelf',
        'poplar_sign': 'oak_sign',
        'poplar_slab': 'oak_slab',
        'poplar_stairs': 'oak_stairs',
        'poplar_trapdoor': 'oak_trapdoor',
        'poplar_wood': 'oak_wood',
        'potent_sulfur': 'tuff',
        'purple_concrete_slab': 'oak_slab',
        'purple_concrete_stairs': 'oak_stairs',
        'purple_cushion': 'stone',
        'purple_wool_slab': 'oak_slab',
        'purple_wool_stairs': 'oak_stairs',
        'red_concrete_slab': 'red_sandstone_slab',
        'red_concrete_stairs': 'red_sandstone_stairs',
        'red_cushion': 'stone',
        'red_poplar_leaves': 'oak_leaves',
        'red_shrub': 'red_tulip',
        'red_wool_slab': 'red_sandstone_slab',
        'red_wool_stairs': 'red_sandstone_stairs',
        'savanna_village_map': 'map',
        'shelf_mushroom': 'red_mushroom',
        'snowy_village_map': 'map',
        'straw_bed': 'red_bed',
        'stripped_poplar_log': 'stripped_oak_log',
        'stripped_poplar_wood': 'stripped_oak_wood',
        'sulfur': 'tuff',
        'sulfur_brick_slab': 'brick_slab',
        'sulfur_brick_stairs': 'brick_stairs',
        'sulfur_brick_wall': 'brick_wall',
        'sulfur_bricks': 'bricks',
        'sulfur_cube_bucket': 'bucket',
        'sulfur_cube_spawn_egg': 'magma_cube_spawn_egg',
        'sulfur_slab': 'tuff_slab',
        'sulfur_spike': 'pointed_dripstone',
        'sulfur_stairs': 'tuff_stairs',
        'sulfur_wall': 'tuff_wall',
        'swamp_hut_map': 'map',
        'taiga_village_map': 'map',
        'warm_ocean_ruins_map': 'map',
        'white_concrete_slab': 'oak_slab',
        'white_concrete_stairs': 'oak_stairs',
        'white_cushion': 'stone',
        'white_wool_slab': 'oak_slab',
        'white_wool_stairs': 'oak_stairs',
        'woodland_mansion_map': 'map',
        'yellow_concrete_slab': 'oak_slab',
        'yellow_concrete_stairs': 'oak_stairs',
        'yellow_cushion': 'stone',
        'yellow_poplar_leaves': 'oak_leaves',
        'yellow_wool_slab': 'oak_slab',
        'yellow_wool_stairs': 'oak_stairs'},
    '1.21.11': {   'abandoned_camp_map': 'map',
        'black_concrete_slab': 'oak_slab',
        'black_concrete_stairs': 'oak_stairs',
        'black_cushion': 'stone',
        'black_wool_slab': 'oak_slab',
        'black_wool_stairs': 'oak_stairs',
        'blue_concrete_slab': 'oak_slab',
        'blue_concrete_stairs': 'oak_stairs',
        'blue_cushion': 'stone',
        'blue_wool_slab': 'oak_slab',
        'blue_wool_stairs': 'oak_stairs',
        'brown_concrete_slab': 'oak_slab',
        'brown_concrete_stairs': 'oak_stairs',
        'brown_cushion': 'stone',
        'brown_wool_slab': 'oak_slab',
        'brown_wool_stairs': 'oak_stairs',
        'buried_ancient_city_map': 'map',
        'buried_mineshaft_map': 'map',
        'buried_treasure_map': 'map',
        'buried_trial_chambers_map': 'map',
        'chiseled_cinnabar': 'chiseled_tuff',
        'chiseled_sulfur': 'chiseled_tuff',
        'cinnabar': 'tuff',
        'cinnabar_brick_slab': 'brick_slab',
        'cinnabar_brick_stairs': 'brick_stairs',
        'cinnabar_brick_wall': 'brick_wall',
        'cinnabar_bricks': 'bricks',
        'cinnabar_slab': 'tuff_slab',
        'cinnabar_stairs': 'tuff_stairs',
        'cinnabar_wall': 'tuff_wall',
        'cyan_concrete_slab': 'oak_slab',
        'cyan_concrete_stairs': 'oak_stairs',
        'cyan_cushion': 'stone',
        'cyan_wool_slab': 'oak_slab',
        'cyan_wool_stairs': 'oak_stairs',
        'desert_pyramid_map': 'map',
        'desert_village_map': 'map',
        'golden_dandelion': 'dandelion',
        'gray_concrete_slab': 'oak_slab',
        'gray_concrete_stairs': 'oak_stairs',
        'gray_cushion': 'stone',
        'gray_wool_slab': 'oak_slab',
        'gray_wool_stairs': 'oak_stairs',
        'green_concrete_slab': 'oak_slab',
        'green_concrete_stairs': 'oak_stairs',
        'green_cushion': 'stone',
        'green_wool_slab': 'oak_slab',
        'green_wool_stairs': 'oak_stairs',
        'jungle_pyramid_map': 'map',
        'light_blue_concrete_slab': 'oak_slab',
        'light_blue_concrete_stairs': 'oak_stairs',
        'light_blue_cushion': 'stone',
        'light_blue_wool_slab': 'oak_slab',
        'light_blue_wool_stairs': 'oak_stairs',
        'light_gray_concrete_slab': 'oak_slab',
        'light_gray_concrete_stairs': 'oak_stairs',
        'light_gray_cushion': 'stone',
        'light_gray_wool_slab': 'oak_slab',
        'light_gray_wool_stairs': 'oak_stairs',
        'lime_concrete_slab': 'oak_slab',
        'lime_concrete_stairs': 'oak_stairs',
        'lime_cushion': 'stone',
        'lime_wool_slab': 'oak_slab',
        'lime_wool_stairs': 'oak_stairs',
        'magenta_concrete_slab': 'oak_slab',
        'magenta_concrete_stairs': 'oak_stairs',
        'magenta_cushion': 'stone',
        'magenta_wool_slab': 'oak_slab',
        'magenta_wool_stairs': 'oak_stairs',
        'music_disc_bounce': 'music_disc_cat',
        'ocean_monument_map': 'map',
        'orange_concrete_slab': 'oak_slab',
        'orange_concrete_stairs': 'oak_stairs',
        'orange_cushion': 'stone',
        'orange_poplar_leaves': 'oak_leaves',
        'orange_wool_slab': 'oak_slab',
        'orange_wool_stairs': 'oak_stairs',
        'pink_concrete_slab': 'oak_slab',
        'pink_concrete_stairs': 'oak_stairs',
        'pink_cushion': 'stone',
        'pink_wool_slab': 'oak_slab',
        'pink_wool_stairs': 'oak_stairs',
        'plains_village_map': 'map',
        'polished_cinnabar': 'polished_tuff',
        'polished_cinnabar_slab': 'polished_tuff_slab',
        'polished_cinnabar_stairs': 'polished_tuff_stairs',
        'polished_cinnabar_wall': 'polished_tuff_wall',
        'polished_sulfur': 'polished_tuff',
        'polished_sulfur_slab': 'polished_tuff_slab',
        'polished_sulfur_stairs': 'polished_tuff_stairs',
        'polished_sulfur_wall': 'polished_tuff_wall',
        'poplar_boat': 'oak_boat',
        'poplar_button': 'oak_button',
        'poplar_chest_boat': 'oak_chest_boat',
        'poplar_door': 'oak_door',
        'poplar_fence': 'oak_fence',
        'poplar_fence_gate': 'oak_fence_gate',
        'poplar_hanging_sign': 'oak_hanging_sign',
        'poplar_log': 'oak_log',
        'poplar_planks': 'oak_planks',
        'poplar_pressure_plate': 'oak_pressure_plate',
        'poplar_sapling': 'oak_sapling',
        'poplar_shelf': 'oak_shelf',
        'poplar_sign': 'oak_sign',
        'poplar_slab': 'oak_slab',
        'poplar_stairs': 'oak_stairs',
        'poplar_trapdoor': 'oak_trapdoor',
        'poplar_wood': 'oak_wood',
        'potent_sulfur': 'tuff',
        'purple_concrete_slab': 'oak_slab',
        'purple_concrete_stairs': 'oak_stairs',
        'purple_cushion': 'stone',
        'purple_wool_slab': 'oak_slab',
        'purple_wool_stairs': 'oak_stairs',
        'red_concrete_slab': 'red_sandstone_slab',
        'red_concrete_stairs': 'red_sandstone_stairs',
        'red_cushion': 'stone',
        'red_poplar_leaves': 'oak_leaves',
        'red_shrub': 'red_tulip',
        'red_wool_slab': 'red_sandstone_slab',
        'red_wool_stairs': 'red_sandstone_stairs',
        'savanna_village_map': 'map',
        'shelf_mushroom': 'red_mushroom',
        'snowy_village_map': 'map',
        'straw_bed': 'red_bed',
        'stripped_poplar_log': 'stripped_oak_log',
        'stripped_poplar_wood': 'stripped_oak_wood',
        'sulfur': 'tuff',
        'sulfur_brick_slab': 'brick_slab',
        'sulfur_brick_stairs': 'brick_stairs',
        'sulfur_brick_wall': 'brick_wall',
        'sulfur_bricks': 'bricks',
        'sulfur_cube_bucket': 'bucket',
        'sulfur_cube_spawn_egg': 'magma_cube_spawn_egg',
        'sulfur_slab': 'tuff_slab',
        'sulfur_spike': 'pointed_dripstone',
        'sulfur_stairs': 'tuff_stairs',
        'sulfur_wall': 'tuff_wall',
        'swamp_hut_map': 'map',
        'taiga_village_map': 'map',
        'warm_ocean_ruins_map': 'map',
        'white_concrete_slab': 'oak_slab',
        'white_concrete_stairs': 'oak_stairs',
        'white_cushion': 'stone',
        'white_wool_slab': 'oak_slab',
        'white_wool_stairs': 'oak_stairs',
        'woodland_mansion_map': 'map',
        'yellow_concrete_slab': 'oak_slab',
        'yellow_concrete_stairs': 'oak_stairs',
        'yellow_cushion': 'stone',
        'yellow_poplar_leaves': 'oak_leaves',
        'yellow_wool_slab': 'oak_slab',
        'yellow_wool_stairs': 'oak_stairs'},
}
FALLBACK_ENTITIES = {
    '26.2': {'poplar_boat': 'oak_boat', 'poplar_chest_boat': 'oak_chest_boat'},
    '26.1.2': {'poplar_boat': 'oak_boat', 'poplar_chest_boat': 'oak_chest_boat', 'sulfur_cube': 'slime'},
    '1.21.11': {'poplar_boat': 'oak_boat', 'poplar_chest_boat': 'oak_chest_boat', 'sulfur_cube': 'slime'},
}
NOT_SENT = {
    '26.2': {'cushion': None},
    '26.1.2': {'cushion': None},
    '1.21.11': {'cushion': None},
}

# 26.4 additions (calcite and packed ice families, snow bricks, brittle ice, icicles, ice items): the fallbacks Pumpkin's tables give
# every older client, reviewed 2026-12-18 against the block kind (slab/stairs/wall shapes keep their shape, cubes stay cubes, never air).
_NEW_BLOCKS_26_4 = {'brittle_ice': 'frosted_ice', 'calcite_pillar': 'purpur_pillar', 'calcite_slab': 'oak_slab', 'calcite_stairs': 'oak_stairs', 'calcite_wall': 'tuff_wall', 'chiseled_packed_ice': 'packed_ice', 'chiseled_soulshale': 'chiseled_tuff', 'ice_crystal': 'ladder', 'icicle': 'stone', 'packed_ice_brick_slab': 'brick_slab', 'packed_ice_brick_stairs': 'brick_stairs', 'packed_ice_brick_wall': 'brick_wall', 'packed_ice_bricks': 'bricks', 'polished_calcite': 'calcite', 'polished_calcite_brick_slab': 'polished_blackstone_brick_slab', 'polished_calcite_brick_stairs': 'polished_blackstone_brick_stairs', 'polished_calcite_brick_wall': 'polished_blackstone_brick_wall', 'polished_calcite_bricks': 'polished_blackstone_bricks', 'polished_calcite_slab': 'polished_tuff_slab', 'polished_calcite_stairs': 'polished_tuff_stairs', 'polished_calcite_wall': 'polished_tuff_wall', 'snow_brick_slab': 'brick_slab', 'snow_brick_stairs': 'brick_stairs', 'snow_brick_wall': 'brick_wall', 'snow_bricks': 'bricks'}
_NEW_ITEMS_26_4 = {'brittle_ice': 'ice', 'calcite_pillar': 'purpur_pillar', 'calcite_slab': 'oak_slab', 'calcite_stairs': 'oak_stairs', 'calcite_wall': 'tuff_wall', 'chiseled_packed_ice': 'packed_ice', 'chiseled_soulshale': 'chiseled_tuff', 'frostbite_spawn_egg': 'vex_spawn_egg', 'ice_ball': 'clay_ball', 'ice_crystal': 'ladder', 'icicle': 'stone', 'music_disc_flurry': 'stone', 'packed_ice_brick_slab': 'brick_slab', 'packed_ice_brick_stairs': 'brick_stairs', 'packed_ice_brick_wall': 'brick_wall', 'packed_ice_bricks': 'bricks', 'polished_calcite': 'calcite', 'polished_calcite_brick_slab': 'polished_blackstone_brick_slab', 'polished_calcite_brick_stairs': 'polished_blackstone_brick_stairs', 'polished_calcite_brick_wall': 'polished_blackstone_brick_wall', 'polished_calcite_bricks': 'polished_blackstone_bricks', 'polished_calcite_slab': 'polished_tuff_slab', 'polished_calcite_stairs': 'polished_tuff_stairs', 'polished_calcite_wall': 'polished_tuff_wall', 'snow_brick_slab': 'brick_slab', 'snow_brick_stairs': 'brick_stairs', 'snow_brick_wall': 'brick_wall', 'snow_bricks': 'bricks'}
for _v in ('26.3', '26.2', '26.1.2', '1.21.11'):
    FALLBACK_BLOCKS.setdefault(_v, {}).update(_NEW_BLOCKS_26_4)
    FALLBACK_ITEMS.setdefault(_v, {}).update(_NEW_ITEMS_26_4)


def data(v):
    return json.loads(gzip.open(lab.ROOT / "assets" / "multiversion" / f"{v}.json.gz").read())


def block_states(d):
    """state id -> (block name, {property: value}) from a version's `blocks` table ([name, default state index,
    [[prop, [values]], ...]] in registry order; state ids are consecutive, the last property varies fastest)."""
    out = {}
    for name, _, props in d["blocks"]:
        combos = [{}]
        for p, values in props:
            combos = [dict(c, **{p: v}) for c in combos for v in values]
        for c in combos:
            out[len(out)] = (name, c)
    return out


def probe(v, d, count):
    r = subprocess.run([str(PROBE), "mv_content", str(count)], capture_output=True, text=True, check=True,
                       env=dict(os.environ, PARITY_MV_PROTOCOL=str(d["protocol"])))
    rows, unsupported = [], []
    names = d["packets"]["clientbound"]["play"]
    for line in r.stdout.splitlines():
        p = line.split(" ")
        if p[2] == "-":
            unsupported.append(p[3])
            continue
        raw = bytes.fromhex(p[2])
        pid = shift = i = 0
        while True:
            b = raw[i]
            pid |= (b & 0x7F) << shift
            i += 1
            if not b & 0x80:
                break
            shift += 7
        rows.append((p[3], names[pid], raw[i:].hex()))
    return rows, unsupported


def show(v, rows):
    import wire
    tmp = lab.ROOT / ".local" / "multiversion" / v / "content.txt"
    tmp.parent.mkdir(parents=True, exist_ok=True)
    tmp.write_text("".join(f"clientbound play {n} {h}\n" for _, n, h in rows))
    out = wire.run(v, "show", str(tmp), capture=True).splitlines()
    if len(out) != len(rows):
        raise RuntimeError(f"show printed {len(out)} lines for {len(rows)} packets")
    return out


BLOCK = re.compile(r"Block\{minecraft:(\w+)\}(?:\[([^\]]*)\])?")
ITEM = re.compile(r"itemStack=\d+ minecraft:(\w+)")
ENTITY = re.compile(r"entity_type:minecraft:(\w+)")
SOUND_REF = re.compile(r"ref:minecraft:([\w.]+)")
SOUND_DIRECT = re.compile(r"direct:.*?minecraft:([\w.]+)")


def check(v, show_fn=show):
    cur, old = data("26.4"), data(v)
    cur_states = block_states(cur)
    old_blocks = {n: {p: vals for p, vals in props} for n, _, props in old["blocks"]}
    rows, unsupported = probe(v, old, max(cur_states) + 1)
    res = show_fn(v, rows)
    reg = {k: set(x) for k, x in old["registries"].items() if k in ("item", "entity_type", "sound_event")}
    creg = cur["registries"]
    diffs = defaultdict(list)
    seen_fb = defaultdict(dict)
    for (label, name, payload), r in zip(rows, res):
        kind, cid = label.split(":")
        cid = int(cid)
        if r.startswith(("ERR", "MISSING")) or "TRAILING" in r[:12]:
            diffs[kind].append(f"{label}: {r[:160]}")
            continue
        if kind == "block":
            m = BLOCK.search(r)
            cname, cprops = cur_states[cid]
            if not m:
                diffs[kind].append(f"{label} {cname}: no block in {r[:120]}")
                continue
            got = m.group(1)
            props = dict(x.split("=") for x in m.group(2).split(",")) if m.group(2) else {}
            if cname in old_blocks:
                # A value the client's version lacks (a new note-block instrument) shows as that property's default.
                want = {p: val for p, val in cprops.items() if val in old_blocks[cname].get(p, ())}
                bad = {p: (val, props.get(p)) for p, val in want.items() if props.get(p) != val}
                if got != cname or bad:
                    diffs[kind].append(f"{label} {cname}{cprops}: client sees {got}{props}")
            else:
                seen_fb[kind].setdefault(cname, set()).add(got)
                if got in AIR_LIKE and cname not in AIR_LIKE:
                    diffs[kind].append(f"{label} {cname}: shown as {got}")
        elif kind in ("item", "entity", "sound"):
            regname = {"item": "item", "entity": "entity_type", "sound": "sound_event"}[kind]
            cname = creg[regname][cid]
            if kind == "item":
                m = ITEM.search(r)
            elif kind == "entity":
                m = ENTITY.search(r)
            else:
                m = SOUND_REF.search(r) or (SOUND_DIRECT.search(r) if cname not in reg[regname] else None)
                if m is None and cname not in reg[regname] and "direct:" in r:
                    m = re.match(r"(.*)", cname)       # by name: checked on the payload below
            if not m:
                diffs[kind].append(f"{label} {cname}: cannot read {r[:160]}")
                continue
            got = m.group(1)
            if cname in reg[regname]:
                if got != cname or (kind == "sound" and not SOUND_REF.search(r)):
                    diffs[kind].append(f"{label} {cname}: client sees {got} ({r[:80]})")
            elif kind == "sound":
                if sound_name(payload) != f"minecraft:{cname}":
                    diffs[kind].append(f"{label} {cname}: not sent by name ({r[:80]})")
            else:
                seen_fb[kind][cname] = got
                if got == "air":
                    diffs[kind].append(f"{label} {cname}: shown as air")
    for label in unsupported:
        kind, cid = label.split(":")
        regname = {"item": "item", "entity": "entity_type", "sound": "sound_event"}.get(kind)
        cname = creg[regname][int(cid)] if regname else cid
        seen_fb[f"{kind}_not_sent"][cname] = None
    return diffs, seen_fb


def compare_fallbacks(v, kind, seen, table):
    """Fallbacks seen vs the reviewed table: both directions."""
    want = table.get(v, {})
    got = {k: (sorted(x) if isinstance(x, set) else x) for k, x in seen.items()}
    got = {k: (x[0] if isinstance(x, list) and len(x) == 1 else x) for k, x in got.items()}
    out = [f"{k}: client sees {got[k]}, reviewed table says {want.get(k)}" for k in sorted(got) if want.get(k) != got[k]]
    out += [f"{k}: in the reviewed table but not a fallback any more" for k in sorted(set(want) - set(got))]
    return out


def sound_name(payload_hex):
    """The name of a by-name sound holder (holder id 0, then the identifier), or None."""
    b = bytes.fromhex(payload_hex)
    if not b or b[0] != 0:
        return None
    n, i, shift = 0, 1, 0
    while True:
        x = b[i]
        n |= (x & 0x7F) << shift
        i += 1
        if not x & 0x80:
            break
        shift += 7
    return b[i:i + n].decode()


_cache = {}


def _run(v):
    if v not in _cache:
        _cache[v] = check(v)
    return _cache[v]


def _case(v, kind):
    diffs, seen = _run(v)
    out = list(diffs.get(kind, []))
    if kind == "block":
        out += compare_fallbacks(v, kind, seen.get("block", {}), FALLBACK_BLOCKS)
    elif kind == "item":
        out += compare_fallbacks(v, kind, seen.get("item", {}), FALLBACK_ITEMS)
    elif kind == "entity":
        out += compare_fallbacks(v, kind, seen.get("entity", {}), FALLBACK_ENTITIES)
        out += compare_fallbacks(v, kind, {k: None for k in seen.get("entity_not_sent", {})}, NOT_SENT)
    return out


def conn12h_26_2_blocks():
    """CONN-12h: every 26.3 block state as a 26.2 client sees it (same block and properties, or the reviewed fallback)."""
    return _case("26.2", "block")


def conn12h_26_2_items():
    """CONN-12h: every 26.3 item as a 26.2 client sees it (itself or the reviewed fallback)."""
    return _case("26.2", "item")


def conn12h_26_2_entities():
    """CONN-12h: every 26.3 entity type as a 26.2 client spawns it (itself, the reviewed stand-in, or not sent)."""
    return _case("26.2", "entity")


def conn12h_26_2_sounds():
    """CONN-12h: every 26.3 sound event as a 26.2 client gets it (by id, or by name when it lacks it)."""
    return _case("26.2", "sound")


def conn12h_26_1_2_blocks():
    """CONN-12h: every 26.3 block state as a 26.1.2 client sees it (same block and properties, or the reviewed fallback)."""
    return _case("26.1.2", "block")


def conn12h_26_1_2_items():
    """CONN-12h: every 26.3 item as a 26.1.2 client sees it (itself or the reviewed fallback)."""
    return _case("26.1.2", "item")


def conn12h_26_1_2_entities():
    """CONN-12h: every 26.3 entity type as a 26.1.2 client spawns it (itself, the reviewed stand-in, or not sent)."""
    return _case("26.1.2", "entity")


def conn12h_26_1_2_sounds():
    """CONN-12h: every 26.3 sound event as a 26.1.2 client gets it (by id, or by name when it lacks it)."""
    return _case("26.1.2", "sound")


def conn12h_1_21_11_blocks():
    """CONN-12h: every 26.3 block state as a 1.21.11 client sees it (same block and properties, or the reviewed fallback)."""
    return _case("1.21.11", "block")


def conn12h_1_21_11_items():
    """CONN-12h: every 26.3 item as a 1.21.11 client sees it (itself or the reviewed fallback)."""
    return _case("1.21.11", "item")


def conn12h_1_21_11_entities():
    """CONN-12h: every 26.3 entity type as a 1.21.11 client spawns it (itself, the reviewed stand-in, or not sent)."""
    return _case("1.21.11", "entity")


def conn12h_1_21_11_sounds():
    """CONN-12h: every 26.3 sound event as a 1.21.11 client gets it (by id, or by name when it lacks it)."""
    return _case("1.21.11", "sound")


def conn12h_26_3_blocks():
    """CONN-12h: every 26.4 block state as a 26.3 client sees it (same block and properties, or the reviewed fallback)."""
    return _case("26.3", "block")


def conn12h_26_3_items():
    """CONN-12h: every 26.4 item as a 26.3 client sees it (itself or the reviewed fallback)."""
    return _case("26.3", "item")


def conn12h_26_3_entities():
    """CONN-12h: every 26.4 entity type as a 26.3 client spawns it (itself, the reviewed stand-in, or not sent)."""
    return _case("26.3", "entity")


def conn12h_26_3_sounds():
    """CONN-12h: every 26.4 sound event as a 26.3 client gets it (by id, or by name when it lacks it)."""
    return _case("26.3", "sound")


CASES = [conn12h_26_3_blocks, conn12h_26_3_items, conn12h_26_3_entities, conn12h_26_3_sounds, conn12h_26_2_blocks, conn12h_26_2_items, conn12h_26_2_entities, conn12h_26_2_sounds,
         conn12h_26_1_2_blocks, conn12h_26_1_2_items, conn12h_26_1_2_entities, conn12h_26_1_2_sounds,
         conn12h_1_21_11_blocks, conn12h_1_21_11_items, conn12h_1_21_11_entities, conn12h_1_21_11_sounds]


def run(lab_, fresh=False, show=8):
    cases = mism = 0
    for fn in CASES:
        cases += 1
        try:
            diffs = fn()
        except Exception as e:  # noqa: BLE001 - a crashed check is a mismatch
            diffs = [f"{type(e).__name__}: {e}"]
        if diffs:
            mism += 1
            print(f"  {fn.__name__}: {len(diffs)} mismatch(es)")
            for x in diffs[:show]:
                print(f"    {x[:300]}")
        else:
            print(f"  {fn.__name__}: ok")
    return {"cases": cases, "mismatches": mism}


if __name__ == "__main__":
    # Prints the fallbacks each version sees, as Python dict literals for review.
    for v in sys.argv[1:] or VERSIONS:
        diffs, seen = check(v)
        for k, x in diffs.items():
            print(f"# {v} {k}: {len(x)} diffs, e.g. {x[:5]}")
        for kind in ("block", "item", "entity", "entity_not_sent"):
            got = {k: (sorted(x)[0] if isinstance(x, set) and len(x) == 1 else (sorted(x) if isinstance(x, set) else x))
                   for k, x in seen.get(kind, {}).items()}
            print(f"{v!r} {kind}: {json.dumps(got, sort_keys=True)}")
