//! Data pack registry entries as the client gets them: vanilla encodes them with each registry's network codec, which
//! leaves out what only the server reads (a biome's features, carvers and spawns, unsynced environment attributes).

use pumpkin_data::registry::RegistryEntryData;
use pumpkin_nbt::{Nbt, compound::NbtCompound, deserializer::NbtReadHelperJava, tag::NbtTag};

use super::dynamic_registry_manager::DynamicRegistry;

/// Vanilla `EnvironmentAttributes` that are not `syncable`.
const UNSYNCED_ATTRIBUTES: [&str; 18] = [
    "baby_villager_activity",
    "bed_rule",
    "bees_stay_in_hive",
    "can_pillager_patrol_spawn",
    "can_start_raid",
    "cat_waking_up_gift_chance",
    "creature_world_gen_spawn_probability",
    "eyeblossom_open",
    "increased_fire_burnout",
    "monsters_burn",
    "natural_mob_spawns",
    "nether_portal_spawns_piglin",
    "respawn_anchor_works",
    "snow_golem_melts",
    "straw_bed_rule",
    "surface_slime_spawn_chance",
    "turtle_egg_hatch_chance",
    "villager_activity",
];

/// The fields of vanilla's `Biome.NETWORK_CODEC`.
const BIOME_FIELDS: [&str; 6] = [
    "attributes",
    "downfall",
    "effects",
    "has_precipitation",
    "temperature",
    "temperature_modifier",
];

/// Rewrites the entries of `registry` that a pack added or changed (they differ from `built_in`).
pub(super) fn filter(
    registry: &str,
    built_in: Option<&DynamicRegistry>,
    entries: &mut [RegistryEntryData],
) {
    let biome = registry == "minecraft:worldgen/biome";
    if !biome && registry != "minecraft:dimension_type" {
        return;
    }
    for entry in entries {
        let unchanged = built_in
            .and_then(|r| r.get_entry_data(&entry.entry_id))
            .is_some_and(|data| entry.data.as_deref() == Some(data));
        if unchanged {
            continue;
        }
        if let Some(data) = entry.data.as_deref().and_then(|data| network(data, biome)) {
            entry.data = Some(data);
        }
    }
}

fn network(data: &[u8], biome: bool) -> Option<Box<[u8]>> {
    let mut reader = NbtReadHelperJava::new(std::io::Cursor::new(data));
    let mut root = Nbt::read_unnamed(&mut reader).ok()?.root_tag;
    if let Some(NbtTag::Compound(attributes)) = root.child_tags.get_mut("attributes") {
        attributes.child_tags.retain(|name, _| {
            !name
                .strip_prefix("minecraft:gameplay/")
                .is_some_and(|name| UNSYNCED_ATTRIBUTES.contains(&name))
        });
    }
    if biome {
        let mut kept = NbtCompound::new();
        for field in BIOME_FIELDS {
            if let Some(tag) = root.child_tags.remove(field) {
                // `Codec.FLOAT`
                let tag = match tag {
                    NbtTag::Double(value) => NbtTag::Float(value as f32),
                    other => other,
                };
                kept.put(field, tag);
            }
        }
        root = kept;
    }
    Some(Nbt::from(root).write_unnamed().to_vec().into_boxed_slice())
}
