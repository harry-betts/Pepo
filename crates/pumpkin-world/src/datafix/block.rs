//! Block states and block entities.

use std::sync::LazyLock;

use pumpkin_nbt::{compound::NbtCompound, tag::NbtTag};

use super::nbt::{
    block_pos, compound, compound_mut, for_each_compound, namespaced, rename, string, take,
    take_compound, take_list, take_number, take_string, truthy,
};
use super::tables::{BLOCK_RENAMES, GAME_EVENT_RENAMES, dye_color, rename_id, rename_pottery};
use super::{entity, item, text};

/// A block state (`Name` / `Properties`, or the 26.4 `id` / `properties`): renamed blocks and properties, then
/// `BlockStateFieldNamesFix` (5006).
pub(super) fn fix_state(state: &mut NbtCompound, v: i32) {
    if v < 5006 {
        rename(state, "Name", "id");
        rename(state, "Properties", "properties");
    }
    let Some(id) = state.get_string("id") else {
        return;
    };
    let mut id = namespaced(id);
    rename_id(BLOCK_RENAMES, &mut id, v);
    if let Some(properties) = compound_mut(state, "properties") {
        // `LegacyBlockPropertyRenameAndFix` 4294 / 4305
        if v < 4294
            && id == "minecraft:creaking_heart"
            && let Some(active) = take_string(properties, "active")
        {
            let value = if active == "true" {
                "awake"
            } else {
                "uprooted"
            };
            properties.put_string("creaking_heart_state", value.to_string());
        }
        if v < 4305 && id == "minecraft:test_block" {
            rename(properties, "test_block_mode", "mode");
        }
    }
    state.put_string("id", id);
}

/// `true` for a string that the profile codec accepts as a player name.
fn valid_player_name(name: &str) -> bool {
    name.len() <= 16 && name.bytes().all(|b| (33..127).contains(&b))
}

/// `SkullOwner` (a name or `{Name, Id, Properties}`) -> the profile component.
pub(super) fn profile(owner: NbtTag) -> Option<NbtCompound> {
    let mut out = NbtCompound::new();
    match owner {
        NbtTag::String(name) => {
            if valid_player_name(&name) {
                out.put_string("name", name.to_string());
            }
        }
        NbtTag::Compound(mut owner) => {
            if let Some(name) = take_string(&mut owner, "Name")
                && valid_player_name(&name)
            {
                out.put_string("name", name);
            }
            if let Some(id) = take(&mut owner, "Id") {
                out.put("id", id);
            }
            if let Some(properties) = take_compound(&mut owner, "Properties") {
                let mut list = Vec::new();
                for (name, values) in properties.child_tags {
                    let NbtTag::List(values) = values else {
                        continue;
                    };
                    for value in values {
                        let NbtTag::Compound(value) = value else {
                            continue;
                        };
                        let mut property = NbtCompound::new();
                        property.put_string("name", name.to_string());
                        property.put_string(
                            "value",
                            value.get_string("Value").unwrap_or("").to_string(),
                        );
                        if let Some(signature) = value.get_string("Signature") {
                            property.put_string("signature", signature.to_string());
                        }
                        list.push(NbtTag::Compound(property));
                    }
                }
                if !list.is_empty() {
                    out.put_list("properties", list);
                }
            }
        }
        _ => return None,
    }
    Some(out)
}

/// `LockComponentPredicateFix`: a lock string -> an item predicate on the custom name.
pub(super) fn lock_predicate(lock: &str) -> Option<NbtCompound> {
    if lock.is_empty() {
        return None;
    }
    let escaped = lock.replace('\\', "\\\\").replace('"', "\\\"");
    let components = compound([("minecraft:custom_name", string(format!("\"{escaped}\"")))]);
    Some(compound([("components", NbtTag::Compound(components))]))
}

/// The lock `""` that `InvalidLockComponentFix` removes.
pub(super) fn is_broken_lock(lock: &NbtCompound) -> bool {
    lock.child_tags.len() == 1
        && lock.get_compound("components").is_some_and(|c| {
            c.child_tags.len() == 1 && c.get_string("minecraft:custom_name") == Some("\"\"")
        })
}

/// The list form of pot sherds -> `{back, left, right, front}`.
pub(super) fn pot_decorations(sherds: &[NbtTag], v: i32) -> NbtCompound {
    let mut out = NbtCompound::new();
    for (side, sherd) in ["back", "left", "right", "front"].iter().zip(sherds) {
        if let NbtTag::String(id) = sherd {
            let mut id = namespaced(id);
            rename_pottery(&mut id, v);
            let mut item = NbtCompound::new();
            item.put_string("id", id);
            out.put_compound(side, item);
        }
    }
    out
}

/// The pending vibration of a sculk listener (block entity, warden, allay).
pub(super) fn fix_vibration_listener(c: &mut NbtCompound, v: i32) {
    if v >= 3084 {
        return;
    }
    if let Some(listener) = compound_mut(c, "listener")
        && let Some(selector) = compound_mut(listener, "selector")
        && let Some(event) = compound_mut(selector, "event")
        && let Some(id) = event.get_string("game_event")
    {
        let name = id.strip_prefix("minecraft:").unwrap_or(id);
        if let Some((_, new)) = GAME_EVENT_RENAMES.iter().find(|(old, _)| *old == name) {
            event.put_string("game_event", format!("minecraft:{new}"));
        }
    }
}

/// Upgrades one block entity (also the `BlockEntityTag` of an item).
pub(super) fn fix_block_entity(c: &mut NbtCompound, v: i32) {
    let Some(id) = c.get_string("id") else {
        return;
    };
    let mut id = namespaced(id);
    // `EntityBrushableBlockFieldsRenameFix` and the block entity rename of 3438
    if v < 3438 && (id == "minecraft:suspicious_sand" || id == "minecraft:brushable_block") {
        id = "minecraft:brushable_block".to_string();
        c.put_string("id", id.clone());
        rename(c, "loot_table", "LootTable");
        rename(c, "loot_table_seed", "LootTableSeed");
    }
    match id.strip_prefix("minecraft:").unwrap_or(&id) {
        "sign" | "hanging_sign" => sign(c, v),
        "decorated_pot" => decorated_pot(c, v),
        "beacon" => beacon(c, v),
        "beehive" => beehive(c, v),
        "end_gateway" => {
            if v < 3813 {
                block_pos(c, "ExitPortal", "exit_portal");
            }
        }
        "banner" => banner(c, v),
        "skull" => skull(c, v),
        "jukebox" => jukebox(c, v),
        "furnace" | "smoker" | "blast_furnace" => furnace(c, v),
        "brushable_block" => {
            if v < 3833
                && c.get_compound("item")
                    .is_some_and(|i| i.get_string("id") == Some("minecraft:air"))
            {
                take(c, "item");
            }
        }
        "trial_spawner" => {
            trial_spawner(c, v);
            trial_spawner_registry(c, v);
        }
        "command_block" => {
            text::fix_key(c, "LastOutput", v);
        }
        _ => {}
    }
    if v < 4068
        && let Some(lock) = take_string(c, "Lock")
        && let Some(lock) = lock_predicate(&lock)
    {
        c.put_compound("lock", lock);
    }
    text::fix_key(c, "CustomName", v);
    fix_vibration_listener(c, v);
    // stacks
    item::fix_list(c, "Items", v);
    for key in ["item", "RecordItem", "Book"] {
        item::fix_key(c, key, v);
    }
    // entities
    for_each_compound(c, "bees", |bee| {
        if let Some(data) = compound_mut(bee, "entity_data") {
            entity::fix(data, v);
        }
    });
    if let Some(data) = compound_mut(c, "SpawnData")
        && let Some(data) = compound_mut(data, "entity")
    {
        entity::fix(data, v);
    }
    for_each_compound(c, "SpawnPotentials", spawn_potential_fixer(v));
    for key in ["normal_config", "ominous_config"] {
        if let Some(config) = compound_mut(c, key) {
            for_each_compound(config, "spawn_potentials", spawn_potential_fixer(v));
        }
    }
    if let Some(components) = compound_mut(c, "components") {
        item::fix_component_map(components, v);
    }
}

fn spawn_potential_fixer(v: i32) -> impl FnMut(&mut NbtCompound) {
    move |potential| {
        if let Some(data) = compound_mut(potential, "data")
            && let Some(data) = compound_mut(data, "entity")
        {
            entity::fix(data, v);
        }
    }
}

/// `BlockEntitySignDoubleSidedEditableTextFix` (3439), `SignsOpFlagFix` (5002).
fn sign(c: &mut NbtCompound, v: i32) {
    if v < 3097 {
        for i in 1..=4 {
            take(c, &format!("FilteredText{i}"));
        }
    }
    if v < 3439 && !c.has("front_text") {
        const EMPTY: &str = "\"\"";
        let lines = |c: &mut NbtCompound, key: &str| -> Vec<Option<String>> {
            (1..=4)
                .map(|i| take_string(c, &format!("{key}{i}")))
                .collect()
        };
        let text = lines(c, "Text");
        let filtered = lines(c, "FilteredText");
        let mut front = NbtCompound::new();
        front.put_list(
            "messages",
            text.iter()
                .map(|t| string(t.clone().unwrap_or_else(|| EMPTY.to_string())))
                .collect(),
        );
        if filtered.iter().any(Option::is_some) {
            front.put_list(
                "filtered_messages",
                filtered
                    .iter()
                    .zip(&text)
                    .map(|(f, t)| {
                        string(
                            f.clone()
                                .or_else(|| t.clone())
                                .unwrap_or_else(|| EMPTY.to_string()),
                        )
                    })
                    .collect(),
            );
        }
        let color = take_string(c, "Color").unwrap_or_else(|| "black".to_string());
        front.put_string("color", color);
        front.put_bool("has_glowing_text", truthy(c, "GlowingText"));
        take(c, "GlowingText");
        let mut back = NbtCompound::new();
        back.put_list("messages", vec![string(EMPTY); 4]);
        back.put_string("color", "black".to_string());
        back.put_bool("has_glowing_text", false);
        c.put_compound("front_text", front);
        c.put_compound("back_text", back);
        c.put_bool("is_waxed", false);
    }
    for side in ["front_text", "back_text"] {
        if let Some(side) = compound_mut(c, side) {
            text::fix_list(side, "messages", v);
            text::fix_list(side, "filtered_messages", v);
        }
    }
    if v < 5002 {
        c.put_bool("allow_op_features", true);
    }
}

fn decorated_pot(c: &mut NbtCompound, v: i32) {
    if v < 3448 {
        rename(c, "shards", "sherds");
    }
    if v < 4996
        && let Some(NbtTag::List(sherds)) = c.get("sherds")
    {
        let new = pot_decorations(sherds, v);
        c.put_compound("sherds", new);
    }
}

fn beacon(c: &mut NbtCompound, v: i32) {
    if v >= 3568 {
        return;
    }
    for (from, to) in [
        ("Primary", "primary_effect"),
        ("Secondary", "secondary_effect"),
    ] {
        if let Some(id) = take_number(c, from)
            && let Some(name) = super::tables::effect_name(id as i32)
        {
            c.put_string(to, name);
        }
    }
}

fn beehive(c: &mut NbtCompound, v: i32) {
    if v < 3813 {
        block_pos(c, "FlowerPos", "flower_pos");
    }
    if v < 3818 {
        rename(c, "Bees", "bees");
        for_each_compound(c, "bees", |bee| {
            rename(bee, "EntityData", "entity_data");
            rename(bee, "TicksInHive", "ticks_in_hive");
            rename(bee, "MinOccupationTicks", "min_ticks_in_hive");
        });
    }
}

fn banner(c: &mut NbtCompound, v: i32) {
    if v < 3818
        && let Some(old) = take_list(c, "Patterns")
    {
        let patterns = old
            .into_iter()
            .filter_map(|t| {
                let NbtTag::Compound(mut p) = t else {
                    return None;
                };
                let hash = take_string(&mut p, "Pattern")?;
                let pattern = item::banner_pattern(&hash).unwrap_or(hash);
                let color = take_number(&mut p, "Color").map_or(0, |c| c as i32);
                let mut new = NbtCompound::new();
                new.put_string("pattern", pattern);
                new.put_string("color", dye_color(color).to_string());
                Some(NbtTag::Compound(new))
            })
            .collect();
        c.put_list("patterns", patterns);
    }
    // 3825 / 4054: the ominous banner's name is an item name of uncommon rarity
    if v < 3825
        && let Some(NbtTag::String(name)) = c.get("CustomName")
        && name.contains("block.minecraft.ominous_banner")
    {
        let name = compound([("translate", string("block.minecraft.ominous_banner"))]);
        take(c, "CustomName");
        let mut components = take_compound(c, "components").unwrap_or_default();
        components.put_compound("minecraft:item_name", name);
        components.put_string("minecraft:rarity", "uncommon".to_string());
        c.put_compound("components", components);
    }
}

fn skull(c: &mut NbtCompound, v: i32) {
    if v < 3820
        && let Some(owner) = take(c, "SkullOwner").or_else(|| take(c, "ExtraType"))
    {
        take(c, "ExtraType");
        if let Some(profile) = profile(owner) {
            c.put_compound("profile", profile);
        }
    }
}

fn jukebox(c: &mut NbtCompound, v: i32) {
    if v >= 3945 {
        return;
    }
    let start = take_number(c, "RecordStartTick").unwrap_or(0.0) as i64;
    let now = take_number(c, "TickCount").unwrap_or(0.0) as i64;
    take(c, "IsPlaying");
    if c.has("RecordItem") {
        c.put_long("ticks_since_song_started", (now - start).max(0));
    }
}

/// `BlockEntityFurnaceBurnTimeFix` (4181).
fn furnace(c: &mut NbtCompound, v: i32) {
    if v >= 4181 {
        return;
    }
    rename(c, "CookTime", "cooking_time_spent");
    rename(c, "CookTimeTotal", "cooking_total_time");
    if let Some(burn) = take(c, "BurnTime") {
        c.put("lit_time_remaining", burn.clone());
        c.put("lit_total_time", burn);
    }
}

/// Vanilla's trial chamber configs as they were written inline, by registry id (without `/normal` and `/ominous`).
static TRIAL_CHAMBERS: LazyLock<serde_json::Value> =
    LazyLock::new(|| serde_json::from_str(include_str!("trial_chambers.json")).unwrap_or_default());

/// The same data; numbers compare by value (saved data has the codec's types, JSON has none).
fn same(tag: &NbtTag, json: &serde_json::Value) -> bool {
    use serde_json::Value;
    match (tag, json) {
        (NbtTag::Compound(c), Value::Object(o)) => {
            c.child_tags.len() == o.len()
                && o.iter()
                    .all(|(k, v)| c.get(k).is_some_and(|tag| same(tag, v)))
        }
        (NbtTag::List(l), Value::Array(a)) => {
            l.len() == a.len() && l.iter().zip(a).all(|(tag, v)| same(tag, v))
        }
        (NbtTag::String(s), Value::String(v)) => **s == **v,
        _ => tag.as_numeric_double() == json.as_f64() && json.is_number(),
    }
}

/// `TrialSpawnerConfigInRegistryFix` (4061): the inline configs of vanilla's chambers become registry ids.
fn trial_spawner_registry(c: &mut NbtCompound, v: i32) {
    if v >= 4061 {
        return;
    }
    let (Some(normal), Some(ominous)) = (c.get("normal_config"), c.get("ominous_config")) else {
        return;
    };
    let Some(id) = TRIAL_CHAMBERS.as_object().and_then(|all| {
        all.iter()
            .find(|(_, pair)| same(normal, &pair[0]) && same(ominous, &pair[1]))
            .map(|(id, _)| id)
    }) else {
        return;
    };
    c.put_string("normal_config", format!("{id}/normal"));
    c.put_string("ominous_config", format!("{id}/ominous"));
}

/// `TrialSpawnerConfigFix` (3825).
fn trial_spawner(c: &mut NbtCompound, v: i32) {
    if v >= 3825 {
        return;
    }
    let mut config = NbtCompound::new();
    for key in [
        "spawn_range",
        "total_mobs",
        "simultaneous_mobs",
        "total_mobs_added_per_player",
        "simultaneous_mobs_added_per_player",
        "ticks_between_spawn",
        "spawn_potentials",
        "loot_tables_to_eject",
        "items_to_drop_when_ominous",
    ] {
        if let Some(value) = take(c, key) {
            config.put(key, value);
        }
    }
    if !config.is_empty() {
        c.put_compound("normal_config", config);
    }
}
