//! Player JSON files and recipe ids: statistic keys, advancement ids and criteria.

use serde_json::{Map, Value};

use super::CURRENT_DATA_VERSION;
use super::tables::{BLOCK_RENAMES, ITEM_RENAMES, rename_id};

/// `StonecutterRecipeRenameFix` (4769): `(old, new, recipe book category)`.
const STONECUTTER: &[(&str, &str, &str)] = &[
    (
        "chiseled_stone_bricks_stone_from_stonecutting",
        "chiseled_stone_bricks_from_stone_stonecutting",
        "building_blocks",
    ),
    (
        "end_stone_brick_slab_from_end_stone_brick_stonecutting",
        "end_stone_brick_slab_from_end_stone_bricks_stonecutting",
        "building_blocks",
    ),
    (
        "end_stone_brick_stairs_from_end_stone_brick_stonecutting",
        "end_stone_brick_stairs_from_end_stone_bricks_stonecutting",
        "building_blocks",
    ),
    (
        "end_stone_brick_wall_from_end_stone_brick_stonecutting",
        "end_stone_brick_wall_from_end_stone_bricks_stonecutting",
        "decorations",
    ),
    (
        "mossy_stone_brick_slab_from_mossy_stone_brick_stonecutting",
        "mossy_stone_brick_slab_from_mossy_stone_bricks_stonecutting",
        "building_blocks",
    ),
    (
        "mossy_stone_brick_stairs_from_mossy_stone_brick_stonecutting",
        "mossy_stone_brick_stairs_from_mossy_stone_bricks_stonecutting",
        "building_blocks",
    ),
    (
        "mossy_stone_brick_wall_from_mossy_stone_brick_stonecutting",
        "mossy_stone_brick_wall_from_mossy_stone_bricks_stonecutting",
        "decorations",
    ),
    (
        "prismarine_brick_slab_from_prismarine_stonecutting",
        "prismarine_brick_slab_from_prismarine_bricks_stonecutting",
        "building_blocks",
    ),
    (
        "prismarine_brick_stairs_from_prismarine_stonecutting",
        "prismarine_brick_stairs_from_prismarine_bricks_stonecutting",
        "building_blocks",
    ),
    (
        "quartz_slab_from_stonecutting",
        "quartz_slab_from_quartz_block_stonecutting",
        "building_blocks",
    ),
    (
        "stone_brick_walls_from_stone_stonecutting",
        "stone_brick_wall_from_stone_stonecutting",
        "decorations",
    ),
];

/// A recipe id saved with version `v`.
pub(super) fn recipe_id(id: &str, v: i32) -> Option<String> {
    if v >= 4769 {
        return None;
    }
    let name = id.strip_prefix("minecraft:").unwrap_or(id);
    STONECUTTER
        .iter()
        .find(|(old, _, _)| *old == name)
        .map(|(_, new, _)| format!("minecraft:{new}"))
}

fn version_of(root: &Map<String, Value>) -> i32 {
    root.get("DataVersion")
        .and_then(Value::as_i64)
        .map_or(CURRENT_DATA_VERSION, |v| v as i32)
}

/// Renames the statistic keys of an old stats file.
pub fn upgrade_stats_json(root: &mut Map<String, Value>) {
    let v = version_of(root);
    if v >= CURRENT_DATA_VERSION {
        return;
    }
    let Some(Value::Object(stats)) = root.get_mut("stats") else {
        return;
    };
    for (category, entries) in stats {
        let table = match category.as_str() {
            "minecraft:mined" => BLOCK_RENAMES,
            "minecraft:crafted"
            | "minecraft:used"
            | "minecraft:broken"
            | "minecraft:picked_up"
            | "minecraft:dropped" => ITEM_RENAMES,
            _ => continue,
        };
        let Value::Object(entries) = entries else {
            continue;
        };
        for (mut key, value) in std::mem::take(entries) {
            rename_id(table, &mut key, v);
            entries.insert(key, value);
        }
    }
}

/// Renames the advancement ids and criteria of an old advancement progress file.
pub fn upgrade_advancements_json(root: &mut Map<String, Value>) {
    let v = version_of(root);
    if v >= CURRENT_DATA_VERSION {
        return;
    }
    for (mut id, mut progress) in std::mem::take(root) {
        // `AdvancementsRenameFix`
        if v < 4311 && id == "minecraft:nether/use_lodestone" {
            id = "minecraft:adventure/use_lodestone".to_string();
        }
        if v < 4769
            && let Some(path) = id.strip_prefix("minecraft:recipes/")
            && let Some((category, name)) = path.split_once('/')
            && let Some((_, new, _)) = STONECUTTER
                .iter()
                .find(|(old, _, c)| *old == name && *c == category)
        {
            id = format!("minecraft:recipes/{category}/{new}");
        }
        // `CriteriaRenameFix`: the cat variant criteria (3086, 3097)
        if v < 3097
            && id == "minecraft:husbandry/complete_catalogue"
            && let Some(Value::Object(criteria)) = progress.get_mut("criteria")
        {
            for (key, value) in std::mem::take(criteria) {
                let mut key = key
                    .strip_prefix("textures/entity/cat/")
                    .and_then(|k| k.strip_suffix(".png"))
                    .map_or(key.clone(), |name| format!("minecraft:{name}"));
                if key == "minecraft:british" {
                    key = "minecraft:british_shorthair".to_string();
                }
                criteria.insert(key, value);
            }
        }
        root.insert(id, progress);
    }
}
