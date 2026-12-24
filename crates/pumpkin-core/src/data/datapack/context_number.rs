//! Evaluation of `ResolvableInt` / `ResolvableFloat` values (a constant, or a reference to a `context_int_provider` /
//! `context_float_provider`) for a block entity's own values (the brewing stand's fuel).

use pumpkin_data::data_component_impl::{ResolvableFloat, ResolvableInt};
use pumpkin_nbt::tag::NbtTag;
use pumpkin_util::math::vector3::Vector3;
use serde_json::Value;

use super::DatapackManager;
use crate::enchantment::engine::nbt_to_json;
use crate::world::World;
use crate::world::loot::{float_provider_at, int_provider_at};

const MAX_DEPTH: u8 = 8;

/// The keys of a provider whose string values name other providers.
const PROVIDER_KEYS: &[&str] = &[
    "value", "inputs", "min", "max", "left", "right", "base", "exponent", "input", "on_true",
    "on_false", "default", "fallback",
];

/// The provider `tag` as JSON with every reference to another provider replaced by its definition.
fn expand(dm: &DatapackManager, tag: &NbtTag, ints: bool, depth: u8) -> Option<Value> {
    if depth > MAX_DEPTH {
        return None;
    }
    Some(match tag {
        NbtTag::Byte(v) => Value::from(*v),
        NbtTag::Short(v) => Value::from(*v),
        NbtTag::Int(v) => Value::from(*v),
        NbtTag::Long(v) => Value::from(*v),
        NbtTag::Float(v) => Value::from(f64::from(*v)),
        NbtTag::Double(v) => Value::from(*v),
        NbtTag::String(key) => reference(dm, key, ints, depth + 1)?,
        NbtTag::List(list) => Value::Array(
            list.iter()
                .map(|entry| expand(dm, entry, ints, depth + 1))
                .collect::<Option<_>>()?,
        ),
        NbtTag::Compound(compound) => {
            let mut object = serde_json::Map::new();
            for (name, entry) in &compound.child_tags {
                let value = if PROVIDER_KEYS.contains(&name.as_ref()) {
                    expand(dm, entry, ints, depth + 1)?
                } else if matches!(name.as_ref(), "cases" | "distribution") {
                    let NbtTag::List(list) = entry else {
                        return None;
                    };
                    Value::Array(
                        list.iter()
                            .map(|case| expand(dm, case, ints, depth + 1))
                            .collect::<Option<_>>()?,
                    )
                } else {
                    nbt_to_json(entry)
                };
                object.insert(name.to_string(), value);
            }
            Value::Object(object)
        }
        _ => return None,
    })
}

fn reference(dm: &DatapackManager, key: &str, ints: bool, depth: u8) -> Option<Value> {
    let full = if key.contains(':') {
        key.to_owned()
    } else {
        format!("minecraft:{key}")
    };
    let tag = if ints {
        dm.get_context_int_provider(&full)
    } else {
        dm.get_context_float_provider(&full)
    }?;
    expand(dm, &tag, ints, depth)
}

/// The value of a `ResolvableInt`, `None` when it names a provider that does not exist.
#[must_use]
pub fn resolve_int(
    dm: &DatapackManager,
    value: &ResolvableInt,
    world: &World,
    position: Vector3<f64>,
) -> Option<i32> {
    match value {
        ResolvableInt::Constant(v) => Some(*v),
        ResolvableInt::Reference(key) => {
            let provider = reference(dm, key, true, 0)?;
            Some(int_provider_at(world, position, &provider))
        }
    }
}

/// The value of a `ResolvableFloat`, `None` when it names a provider that does not exist.
#[must_use]
pub fn resolve_float(
    dm: &DatapackManager,
    value: &ResolvableFloat,
    world: &World,
    position: Vector3<f64>,
) -> Option<f32> {
    match value {
        ResolvableFloat::Constant(bits) => Some(f32::from_bits(*bits)),
        ResolvableFloat::Reference(key) => {
            let provider = reference(dm, key, false, 0)?;
            Some(float_provider_at(world, position, &provider))
        }
    }
}
