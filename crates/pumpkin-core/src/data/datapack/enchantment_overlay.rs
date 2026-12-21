//! Attribute effects of data pack enchantments with built-in ids (`pumpkin_data::dynamic_enchantments`).
//!
//! The `minecraft:attributes` entries of the pack's enchantment JSON replace the compiled-in ones of the enchantment with that id.
//!
//! The `minecraft:location_changed` and `minecraft:tick` entries of every pack enchantment go to
//! `enchantment::conditions`, which evaluates their `requirements`.

use std::collections::HashMap;

use pumpkin_data::Enchantment;
use pumpkin_data::enchantment::{
    EnchantmentAttributeEffect, EnchantmentAttributeOperation, LevelBasedValue,
};
use pumpkin_data::registry::RegistryEntryData;
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_nbt::tag::NbtTag;

fn leak<T>(value: T) -> &'static T {
    Box::leak(Box::new(value))
}

fn number(tag: &NbtTag) -> Option<f32> {
    Some(match tag {
        NbtTag::Byte(v) => f32::from(*v),
        NbtTag::Short(v) => f32::from(*v),
        NbtTag::Int(v) => *v as f32,
        NbtTag::Long(v) => *v as f32,
        NbtTag::Float(v) => *v,
        NbtTag::Double(v) => *v as f32,
        _ => return None,
    })
}

/// A `LevelBasedValue` (a constant or one of the typed objects); `None` for an unknown type.
fn level_based_value(tag: &NbtTag) -> Option<LevelBasedValue> {
    if let Some(v) = number(tag) {
        return Some(LevelBasedValue::Constant(v));
    }
    let c = tag.extract_compound()?;
    let kind = c.get_string("type")?;
    let field = |name: &str| c.get(name).and_then(number);
    Some(match kind.strip_prefix("minecraft:").unwrap_or(kind) {
        "linear" => LevelBasedValue::Linear {
            base: field("base").unwrap_or(0.0),
            per_level_above_first: field("per_level_above_first").unwrap_or(0.0),
        },
        "clamped" => LevelBasedValue::Clamped {
            value: leak(level_based_value(c.get("value")?)?),
            min: field("min").unwrap_or(0.0),
            max: field("max").unwrap_or(0.0),
        },
        "fraction" => LevelBasedValue::Fraction {
            numerator: leak(level_based_value(c.get("numerator")?)?),
            denominator: leak(level_based_value(c.get("denominator")?)?),
        },
        "levels_squared" => LevelBasedValue::LevelsSquared {
            added: field("added").unwrap_or(0.0),
        },
        "lookup" => {
            let values: Vec<f32> = match c.get("values") {
                Some(NbtTag::List(list)) => list.iter().filter_map(number).collect(),
                _ => Vec::new(),
            };
            LevelBasedValue::Lookup {
                values: Vec::leak(values),
                fallback: leak(level_based_value(c.get("fallback")?)?),
            }
        }
        _ => return None,
    })
}

fn attribute_effect(c: &NbtCompound) -> Option<EnchantmentAttributeEffect> {
    let operation = match c.get_string("operation").unwrap_or("add_value") {
        "add_multiplied_base" => EnchantmentAttributeOperation::AddMultipliedBase,
        "add_multiplied_total" => EnchantmentAttributeOperation::AddMultipliedTotal,
        _ => EnchantmentAttributeOperation::AddValue,
    };
    Some(EnchantmentAttributeEffect {
        id: Box::leak(c.get_string("id")?.to_owned().into_boxed_str()),
        attribute: Box::leak(c.get_string("attribute")?.to_owned().into_boxed_str()),
        amount: level_based_value(c.get("amount")?)?,
        operation,
    })
}

fn entry_nbt(entry: &RegistryEntryData) -> Option<NbtCompound> {
    let data = entry.data.as_ref()?;
    let mut cursor = std::io::Cursor::new(&data[..]);
    let mut reader = pumpkin_nbt::deserializer::NbtReadHelperJava::new(&mut cursor);
    pumpkin_nbt::Nbt::read_unnamed(&mut reader)
        .ok()
        .map(|nbt| nbt.root_tag)
}

fn full_id(id: &str) -> String {
    if id.contains(':') {
        id.to_owned()
    } else {
        format!("minecraft:{id}")
    }
}

/// The `minecraft:enchantment` entries of the data packs.
fn pack_enchantments(
    registries: &HashMap<String, HashMap<String, RegistryEntryData>>,
) -> Option<&HashMap<String, RegistryEntryData>> {
    registries
        .get("minecraft:enchantment")
        .or_else(|| registries.get("enchantment"))
}

/// Phase 1 of a data pack load, before the tags are resolved: reserves ids for the pack enchantments the build does
/// not have, so that tags (`#minecraft:in_enchanting_table`, exclusive sets) can name them.
#[expect(clippy::implicit_hasher, reason = "the maps are the default hasher's")]
pub fn declare(registries: &HashMap<String, HashMap<String, RegistryEntryData>>) {
    let names = pack_enchantments(registries)
        .map(|entries| {
            entries
                .keys()
                .map(|id| full_id(id))
                .filter(|full| Enchantment::from_name(full).is_none())
                .collect()
        })
        .unwrap_or_default();
    pumpkin_data::dynamic_enchantments::declare(names);
}

/// A leaked `Tag` with these member ids (a holder set written as a list of ids or built from a pack tag).
fn leak_tag(names: Vec<String>, ids: Vec<u16>) -> &'static pumpkin_data::tag::Tag {
    let names: Vec<&'static str> = names
        .into_iter()
        .map(|n| &*Box::leak(n.into_boxed_str()))
        .collect();
    leak(pumpkin_data::tag::Tag {
        static_names: Vec::leak(names),
        static_ids: Vec::leak(ids),
        slot: u16::MAX,
    })
}

/// A holder set (`"#namespace:tag"`, `"namespace:id"` or a list of ids) of registry `key`, as a tag whose members are
/// resolved by `id_of` (the registry id of a bare / full name).
fn holder_set(
    set: &NbtTag,
    key: pumpkin_data::tag::RegistryKey,
    id_of: impl Fn(&str) -> Option<u16>,
) -> Option<&'static pumpkin_data::tag::Tag> {
    let values: Vec<String> = match set {
        NbtTag::String(single) => vec![single.to_string()],
        NbtTag::List(list) => list
            .iter()
            .filter_map(|v| match v {
                NbtTag::String(s) => Some(s.to_string()),
                _ => None,
            })
            .collect(),
        _ => return None,
    };
    if let [single] = values.as_slice()
        && let Some(tag) = single.strip_prefix('#')
    {
        let full = full_id(tag);
        if let Some(compiled) = pumpkin_data::tag::get_latest_map(key).get(full.as_str())
            && pumpkin_data::dynamic_tags::lookup(key as usize, &full).is_none()
        {
            return Some(compiled);
        }
        // a tag the pack defines or changed: its members as they are now
        let (names, ids) = pumpkin_data::dynamic_tags::lookup(key as usize, &full)
            .map(|(names, ids)| {
                (
                    names.iter().map(|n| (*n).to_owned()).collect(),
                    ids.to_vec(),
                )
            })
            .or_else(|| {
                pumpkin_data::tag::get_latest_map(key)
                    .get(full.as_str())
                    .map(|t| {
                        (
                            t.names().iter().map(|n| (*n).to_owned()).collect(),
                            t.ids().to_vec(),
                        )
                    })
            })?;
        return Some(leak_tag(names, ids));
    }
    let mut names = Vec::new();
    let mut ids = Vec::new();
    for value in values {
        if let Some(id) = id_of(&value) {
            ids.push(id);
            names.push(
                value
                    .strip_prefix("minecraft:")
                    .unwrap_or(&value)
                    .to_owned(),
            );
        }
    }
    Some(leak_tag(names, ids))
}

fn int_of(tag: Option<&NbtTag>) -> Option<i32> {
    match tag? {
        NbtTag::Byte(v) => Some(i32::from(*v)),
        NbtTag::Short(v) => Some(i32::from(*v)),
        NbtTag::Int(v) => Some(*v),
        NbtTag::Long(v) => Some(*v as i32),
        _ => None,
    }
}

fn cost(tag: Option<&NbtTag>) -> pumpkin_data::enchantment::Cost {
    let compound = tag.and_then(NbtTag::extract_compound);
    pumpkin_data::enchantment::Cost {
        base: int_of(compound.and_then(|c| c.get("base"))).unwrap_or(1),
        per_level_above_first: int_of(compound.and_then(|c| c.get("per_level_above_first")))
            .unwrap_or(0),
    }
}

fn slot_of(name: &str) -> Option<pumpkin_data::enchantment::AttributeModifierSlot> {
    use pumpkin_data::enchantment::AttributeModifierSlot as Slot;
    Some(match name {
        "any" => Slot::Any,
        "mainhand" => Slot::MainHand,
        "offhand" => Slot::OffHand,
        "hand" => Slot::Hand,
        "feet" => Slot::Feet,
        "legs" => Slot::Legs,
        "chest" => Slot::Chest,
        "head" => Slot::Head,
        "armor" => Slot::Armor,
        "body" => Slot::Body,
        "saddle" => Slot::Saddle,
        _ => return None,
    })
}

/// The translation key (or literal text) of an enchantment `description` text component.
fn description_of(tag: Option<&NbtTag>) -> String {
    match tag {
        Some(NbtTag::String(text)) => text.to_string(),
        Some(NbtTag::Compound(c)) => c
            .get_string("translate")
            .or_else(|| c.get_string("text"))
            .unwrap_or_default()
            .to_owned(),
        _ => String::new(),
    }
}

/// Builds the `Enchantment` of a data pack entry that has an id the build does not have.
fn build(id: u8, full: &str, root: &NbtCompound) -> Enchantment {
    let item_key = pumpkin_data::tag::RegistryKey::Item;
    let enchantment_key = pumpkin_data::tag::RegistryKey::Enchantment;
    let items = |name: &str| {
        root.get(name).and_then(|set| {
            holder_set(set, item_key, |n| {
                pumpkin_data::item::Item::from_registry_key(
                    n.strip_prefix("minecraft:").unwrap_or(n),
                )
                .map(|i| i.id)
            })
        })
    };
    let supported_items =
        items("supported_items").unwrap_or_else(|| leak_tag(Vec::new(), Vec::new()));
    let primary_items = items("primary_items");
    let exclusive_set = root.get("exclusive_set").and_then(|set| {
        holder_set(set, enchantment_key, |n| {
            pumpkin_data::dynamic_enchantments::lookup(n).map(|e| u16::from(e.id))
        })
    });
    let slots: Vec<_> = match root.get("slots") {
        Some(NbtTag::List(list)) => list
            .iter()
            .filter_map(|s| match s {
                NbtTag::String(name) => slot_of(name),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    };
    let effects = root.get_compound("effects");
    let attributes: Vec<EnchantmentAttributeEffect> =
        match effects.and_then(|e| e.get("minecraft:attributes")) {
            Some(NbtTag::List(list)) => list
                .iter()
                .filter_map(|t| t.extract_compound().and_then(attribute_effect))
                .collect(),
            _ => Vec::new(),
        };
    let flag = |name: &str| effects.is_some_and(|e| e.get(name).is_some());
    Enchantment {
        id,
        name: Box::leak(full.to_owned().into_boxed_str()),
        registry_key: Box::leak(full.to_owned().into_boxed_str()),
        description: Box::leak(description_of(root.get("description")).into_boxed_str()),
        anvil_cost: int_of(root.get("anvil_cost")).unwrap_or(0).max(0) as u32,
        supported_items,
        primary_items,
        exclusive_set,
        max_level: int_of(root.get("max_level")).unwrap_or(1),
        slots: Vec::leak(slots),
        weight: int_of(root.get("weight")).unwrap_or(1),
        min_cost: cost(root.get("min_cost")),
        max_cost: cost(root.get("max_cost")),
        effects: pumpkin_data::enchantment::EnchantmentEffects {
            projectile_spawned: &[],
            post_attack: &[],
            projectile_count: &[],
            projectile_spread: &[],
            projectile_piercing: &[],
            ammo_use: &[],
            damage: &[],
            knockback: &[],
            armor_effectiveness: &[],
            damage_protection: &[],
            hit_block: &[],
            item_damage: &[],
            equipment_drops: &[],
            fishing_time_reduction: &[],
            fishing_luck_bonus: &[],
            block_experience: &[],
            mob_experience: &[],
            repair_with_xp: &[],
            smash_damage_per_fallen_block: &[],
            trident_return_acceleration: &[],
            trident_spin_attack_strength: None,
            crossbow_charge_time: None,
            location_changed: &[],
            attributes: Vec::leak(attributes),
            prevent_armor_change: flag("minecraft:prevent_armor_change"),
            prevent_equipment_drop: flag("minecraft:prevent_equipment_drop"),
        },
    }
}

/// Rebuilds the overlay from the loaded `minecraft:enchantment` registry entries (call after every data pack load, after [`declare`] and the tags).
///
/// The attribute effects of data pack enchantments with built-in ids, the enchantments with new ids, the registry order clients were sent and the conditions of every pack enchantment.
///
#[expect(clippy::implicit_hasher, reason = "the maps are the default hasher's")]
pub fn install(
    registries: &HashMap<String, HashMap<String, RegistryEntryData>>,
    registry_order: &[String],
) {
    let mut entries = Vec::new();
    let mut conditions = Vec::new();
    let mut extras: Vec<(u8, String, NbtCompound)> = Vec::new();
    if let Some(enchantments) = pack_enchantments(registries) {
        for (id, entry) in enchantments {
            let Some(root) = entry_nbt(entry) else {
                continue;
            };
            let full = full_id(id);
            if let Some(enchantment) = Enchantment::from_name(id) {
                let attributes = match root
                    .get_compound("effects")
                    .and_then(|effects| effects.get("minecraft:attributes"))
                {
                    Some(NbtTag::List(list)) => list
                        .iter()
                        .filter_map(|t| t.extract_compound().and_then(attribute_effect))
                        .collect(),
                    _ => Vec::new(),
                };
                entries.push((enchantment.id, attributes));
            } else if let Some(new_id) = pumpkin_data::dynamic_enchantments::declared_id(&full) {
                extras.push((new_id, full.clone(), root.clone()));
            }
            conditions.push((full, root));
        }
    }
    extras.sort_by_key(|(id, _, _)| *id);
    let built: Vec<Enchantment> = extras
        .iter()
        .map(|(id, full, root)| build(*id, full, root))
        .collect();
    pumpkin_data::dynamic_enchantments::install(entries);
    pumpkin_data::dynamic_enchantments::install_extras(built, registry_order);
    let mut definitions: Vec<(u8, NbtCompound)> = Vec::new();
    for (full, root) in &conditions {
        let id = Enchantment::from_name(full)
            .map(|e| e.id)
            .or_else(|| pumpkin_data::dynamic_enchantments::declared_id(full));
        if let Some(id) = id {
            definitions.push((id, root.clone()));
        }
    }
    crate::enchantment::engine::install(definitions);
}
