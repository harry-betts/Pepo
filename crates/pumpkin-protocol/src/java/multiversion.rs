//! Id translation for clients on an older, natively supported version.
//!
//! Every function takes the version the packet is written in and is the identity for the current
//! version (one table lookup that returns `None`), so 26.3 clients pay a single branch.

use pumpkin_data::multiversion::{VersionTables, tables};
use pumpkin_data::tag::RegistryKey;
use pumpkin_util::version::JavaMinecraftVersion;

/// Current block state id -> the client's block state id.
#[must_use]
#[inline]
pub fn block_state(version: JavaMinecraftVersion, id: u16) -> u16 {
    match tables(version) {
        Some(t) => t.block_states.get(usize::from(id)).copied().unwrap_or(0),
        None => id,
    }
}

/// Current item id -> the client's item id.
#[must_use]
#[inline]
pub fn item(version: JavaMinecraftVersion, id: u16) -> u16 {
    match tables(version) {
        Some(t) => t.items.get(usize::from(id)).copied().unwrap_or(0),
        None => id,
    }
}

/// The client's item id -> current item id.
#[must_use]
#[inline]
pub fn item_to_current(version: JavaMinecraftVersion, id: u16) -> u16 {
    match tables(version) {
        Some(t) => t.items_to_current.get(usize::from(id)).copied().unwrap_or(0),
        None => id,
    }
}

/// Entity type id meaning "unknown": synched data indices are written as they are.
pub const UNKNOWN_ENTITY_TYPE: u16 = u16::MAX;

/// Current synched data index of an entity type -> the client's index. `None` when the client has no such
/// field on that type (the entry is left out). The identity for the current version and unknown types.
#[must_use]
#[inline]
pub fn entity_data_index(version: JavaMinecraftVersion, entity_type: u16, index: u8) -> Option<u8> {
    match tables(version) {
        Some(t) => t.entity_data_index(entity_type, index),
        None => Some(index),
    }
}

/// Current entity type id -> the id the client spawns: the type itself, a stand-in for a type the client's
/// version lacks (a slime for a sulfur cube), or -1 when the entity cannot be shown.
#[must_use]
#[inline]
pub fn entity_type_for_spawn(version: JavaMinecraftVersion, id: i32) -> i32 {
    match tables(version) {
        Some(t) => t.entity_type_id(id),
        None => id,
    }
}

/// Current id -> the client's id in a built-in registry (`"sound_event"`, `"entity_type"`, ...).
/// -1 when the client has no such entry.
#[must_use]
#[inline]
pub fn registry(version: JavaMinecraftVersion, registry: &str, id: i32) -> i32 {
    match tables(version) {
        Some(t) => t.registry_id(registry, id),
        None => id,
    }
}

/// The client's id -> current id in a built-in registry. -1 when there is no such entry.
#[must_use]
#[inline]
pub fn registry_to_current(version: JavaMinecraftVersion, registry: &str, id: i32) -> i32 {
    match tables(version) {
        Some(t) => t.registry_id_to_current(registry, id),
        None => id,
    }
}

/// Current id -> the client's id in a data-driven registry (`"worldgen/biome"`, ...).
#[must_use]
#[inline]
pub fn data_registry(version: JavaMinecraftVersion, registry: &str, id: i32) -> i32 {
    match tables(version) {
        Some(t) => t.data_registry_id(registry, id),
        None => id,
    }
}

/// Id of a tag entry for the client, or `None` when the client has no such entry.
#[must_use]
pub fn tag_entry(tables: &VersionTables, key: RegistryKey, id: u16) -> Option<u16> {
    let name = key.identifier_string();
    let mapped = match key {
        RegistryKey::Item => i32::from(tables.items.get(usize::from(id)).copied()?),
        _ if tables.data_registry(name).is_some() => tables.data_registry_id(name, i32::from(id)),
        _ => tables.registry_id(name, i32::from(id)),
    };
    u16::try_from(mapped).ok()
}

/// Whether the client knows the registry a tag list belongs to.
#[must_use]
pub fn has_tag_registry(tables: &VersionTables, key: RegistryKey) -> bool {
    let name = key.identifier_string();
    tables.data_registry(name).is_some() || tables.has_registry(name)
}

/// A sound event as the client knows it: its own id, or the sound by name when it has no id for it.
#[must_use]
pub fn sound_event(
    version: JavaMinecraftVersion,
    sound: &crate::IdOr<crate::SoundEvent>,
) -> crate::IdOr<crate::SoundEvent> {
    match sound {
        crate::IdOr::Id(id) => {
            let mapped = registry(version, "sound_event", i32::from(*id));
            match u16::try_from(mapped) {
                Ok(mapped) => crate::IdOr::Id(mapped),
                Err(_) => crate::IdOr::Value(crate::SoundEvent {
                    sound_name: format!(
                        "minecraft:{}",
                        pumpkin_data::sound::Sound::NAMES
                            .get(usize::from(*id))
                            .copied()
                            .unwrap_or("ambient.cave")
                    ),
                    range: None,
                }),
            }
        }
        crate::IdOr::Value(event) => crate::IdOr::Value(event.clone()),
    }
}

/// Tag entry ids of the current protocol. Pumpkin keeps separate still and flowing fluids
/// (`flowing_water` 1, `water` 2, `flowing_lava` 3, `lava` 4); 26.4 only has `water` 1 and `lava` 2.
pub(crate) fn current_tag_ids<'a>(
    version: JavaMinecraftVersion,
    key: pumpkin_data::tag::RegistryKey,
    ids: &'a [u16],
) -> std::borrow::Cow<'a, [u16]> {
    if version < JavaMinecraftVersion::V_26_4 || key != pumpkin_data::tag::RegistryKey::Fluid {
        return std::borrow::Cow::Borrowed(ids);
    }
    let mut mapped: Vec<u16> = Vec::with_capacity(ids.len());
    for &id in ids {
        let id = id.div_ceil(2);
        if !mapped.contains(&id) {
            mapped.push(id);
        }
    }
    std::borrow::Cow::Owned(mapped)
}
