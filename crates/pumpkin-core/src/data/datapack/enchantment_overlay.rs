//! Attribute effects of data pack enchantments with built-in ids (`pumpkin_data::dynamic_enchantments`): the
//! `minecraft:attributes` entries and the `minecraft:attribute` entity effects inside `minecraft:location_changed` of the
//! pack's enchantment JSON replace the compiled-in ones of the enchantment with that id.
//!
//! Enchantments with ids the build does not have cannot be put on an item stack (`EnchantmentsImpl` holds
//! `&'static Enchantment`), so their definitions only reach the client registry.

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

fn collect_location_effect(c: &NbtCompound, out: &mut Vec<EnchantmentAttributeEffect>) {
    match c.get_string("type").map(|t| t.strip_prefix("minecraft:").unwrap_or(t)) {
        Some("attribute") => out.extend(attribute_effect(c)),
        Some("all_of") => {
            if let Some(NbtTag::List(list)) = c.get("effects") {
                for e in list {
                    if let Some(inner) = e.extract_compound() {
                        collect_location_effect(inner, out);
                    }
                }
            }
        }
        _ => {}
    }
}

fn entry_nbt(entry: &RegistryEntryData) -> Option<NbtCompound> {
    let data = entry.data.as_ref()?;
    let mut cursor = std::io::Cursor::new(&data[..]);
    let mut reader = pumpkin_nbt::deserializer::NbtReadHelperJava::new(&mut cursor);
    pumpkin_nbt::Nbt::read_unnamed(&mut reader)
        .ok()
        .map(|nbt| nbt.root_tag)
}

/// Rebuilds the overlay from the loaded `minecraft:enchantment` registry entries (call after every data pack load).
pub fn install(registries: &HashMap<String, HashMap<String, RegistryEntryData>>) {
    let mut entries = Vec::new();
    if let Some(enchantments) = registries
        .get("minecraft:enchantment")
        .or_else(|| registries.get("enchantment"))
    {
        for (id, entry) in enchantments {
            let Some(enchantment) = Enchantment::from_name(id) else {
                continue;
            };
            let Some(root) = entry_nbt(entry) else {
                continue;
            };
            let effects = root.get_compound("effects");
            let mut attributes = Vec::new();
            let mut location_changed = Vec::new();
            if let Some(effects) = effects {
                if let Some(NbtTag::List(list)) = effects.get("minecraft:attributes") {
                    attributes.extend(
                        list.iter()
                            .filter_map(|t| t.extract_compound().and_then(attribute_effect)),
                    );
                }
                if let Some(NbtTag::List(list)) = effects.get("minecraft:location_changed") {
                    for item in list {
                        if let Some(effect) = item
                            .extract_compound()
                            .and_then(|c| c.get_compound("effect"))
                        {
                            collect_location_effect(effect, &mut location_changed);
                        }
                    }
                }
            }
            entries.push((enchantment.id, attributes, location_changed));
        }
    }
    pumpkin_data::dynamic_enchantments::install(entries);
}
