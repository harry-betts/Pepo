//! The fixes before 1.18 that a structure template of an old data pack (1.13 on) can need. Worlds that old are
//! refused; templates are shipped unchanged for years, so they are upgraded anyway.

use pumpkin_nbt::{compound::NbtCompound, tag::NbtTag};

use super::nbt::{
    compound_mut, for_each_compound, list_mut, namespaced, rename, take, take_compound, take_string,
};
use super::tables::{LEGACY_BLOCK_RENAMES, LEGACY_ITEM_RENAMES, rename_id};

pub(super) fn template(template: &mut NbtCompound, v: i32) {
    for_each_compound(template, "palette", |state| block_state(state, v));
    if let Some(palettes) = list_mut(template, "palettes") {
        for palette in palettes {
            if let NbtTag::List(palette) = palette {
                for state in palette {
                    if let NbtTag::Compound(state) = state {
                        block_state(state, v);
                    }
                }
            }
        }
    }
    for_each_compound(template, "blocks", |placed| {
        if let Some(data) = compound_mut(placed, "nbt") {
            block_entity(data, v);
            walk(data, v);
        }
    });
    for_each_compound(template, "entities", |placed| {
        if let Some(data) = compound_mut(placed, "nbt") {
            walk(data, v);
        }
    });
}

fn block_state(state: &mut NbtCompound, v: i32) {
    let Some(mut id) = state.get_string("Name").map(namespaced) else {
        return;
    };
    // `CauldronRenameFix` (2679): a filled cauldron is its own block, an empty one has no level
    if v < 2679 && id == "minecraft:cauldron" {
        let level = state
            .get_compound("Properties")
            .and_then(|p| p.get_string("level"))
            .unwrap_or("0");
        if level == "0" {
            take(state, "Properties");
        } else {
            id = "minecraft:water_cauldron".to_string();
        }
    }
    rename_id(LEGACY_BLOCK_RENAMES, &mut id, v);
    if let Some(properties) = compound_mut(state, "Properties") {
        // `WallPropertyFix` (2503)
        if v < 2503 && id.ends_with("_wall") {
            for side in ["north", "south", "east", "west"] {
                if let Some(value) = properties.get_string(side) {
                    let value = if value == "true" { "low" } else { "none" };
                    properties.put_string(side, value.to_string());
                }
            }
        }
        // `LegacyJigsawRotationFix` (2518)
        if v < 2518
            && id == "minecraft:jigsaw"
            && let Some(facing) = take_string(properties, "facing")
        {
            let orientation = match facing.as_str() {
                "down" => "down_south",
                "up" => "up_north",
                "south" => "south_up",
                "west" => "west_up",
                "east" => "east_up",
                _ => "north_up",
            };
            properties.put_string("orientation", orientation.to_string());
        }
    }
    state.put_string("Name", id);
}

/// `JigsawPropertiesFix` (2518) and the spawner data of 2832.
fn block_entity(data: &mut NbtCompound, v: i32) {
    match data.get_string("id").map(namespaced).as_deref() {
        // the block entity type the fixer knows from 1909 on
        Some("minecraft:jigsaw") if (1909..2518).contains(&v) => {
            if let Some(kind) = take_string(data, "attachement_type") {
                data.put_string("name", kind.clone());
                data.put_string("target", kind);
            }
            rename(data, "target_pool", "pool");
        }
        Some("minecraft:mob_spawner") => {
            if let Some(spawn) = take_compound(data, "SpawnData") {
                let mut wrapped = NbtCompound::new();
                wrapped.put_compound("entity", spawn);
                data.put_compound("SpawnData", wrapped);
            }
            for_each_compound(data, "SpawnPotentials", |potential| {
                if let Some(entity) = take_compound(potential, "Entity") {
                    let mut wrapped = NbtCompound::new();
                    wrapped.put_compound("entity", entity);
                    potential.put_compound("data", wrapped);
                }
                rename(potential, "Weight", "weight");
            });
        }
        _ => {}
    }
}

/// Item and entity renames anywhere inside block entity or entity data.
fn walk(c: &mut NbtCompound, v: i32) {
    if let Some(mut id) = c.get_string("id").map(namespaced) {
        if c.has("Count") {
            rename_id(LEGACY_ITEM_RENAMES, &mut id, v);
            c.put_string("id", id);
        } else if v < 2509 && id == "minecraft:zombie_pigman" {
            // `EntityZombifiedPiglinRenameFix` (2509)
            c.put_string("id", "minecraft:zombified_piglin".to_string());
        } else if v < 1955 && id == "minecraft:villager" && !c.has("Xp") {
            c.put_int("Xp", 0);
        }
    }
    entity_uuids(c);
    // `AttributesRenameFix` (2523): `generic.maxHealth` became `generic.max_health`
    if v < 2523 {
        for_each_compound(c, "Attributes", |attribute| snake_case(attribute, "Name"));
        snake_case(c, "AttributeName");
    }
    for tag in c.child_tags.values_mut() {
        match tag {
            NbtTag::Compound(inner) => walk(inner, v),
            NbtTag::List(list) => {
                for tag in list {
                    if let NbtTag::Compound(inner) = tag {
                        walk(inner, v);
                    }
                }
            }
            _ => {}
        }
    }
}

fn snake_case(c: &mut NbtCompound, key: &str) {
    if let Some(name) = c.get_string(key) {
        let mut out = String::with_capacity(name.len() + 2);
        for ch in name.chars() {
            if ch.is_ascii_uppercase() {
                out.push('_');
            }
            out.push(ch.to_ascii_lowercase());
        }
        c.put_string(key, out);
    }
}

/// `EntityUUIDFix` (2514) for an entity and its owner.
fn entity_uuids(c: &mut NbtCompound) {
    let halves = |most: i64, least: i64| {
        NbtTag::IntArray(vec![
            (most >> 32) as i32,
            most as i32,
            (least >> 32) as i32,
            least as i32,
        ])
    };
    if let (Some(most), Some(least)) = (c.get_long("UUIDMost"), c.get_long("UUIDLeast")) {
        take(c, "UUIDMost");
        take(c, "UUIDLeast");
        c.put("UUID", halves(most, least));
    }
    if let Some(owner) = c.get_string("OwnerUUID") {
        if let Ok(uuid) = uuid::Uuid::parse_str(owner) {
            let (most, least) = uuid.as_u64_pair();
            c.put("Owner", halves(most as i64, least as i64));
        }
        take(c, "OwnerUUID");
    }
}
