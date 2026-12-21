//! Evaluation of `ResolvableInt` / `ResolvableFloat` values.
//!
//! Evaluation of `ResolvableInt` / `ResolvableFloat` values (a constant, or a reference to a `context_int_provider` /
//! `context_float_provider`) for gameplay that has no loot context (the brewing stand's fuel), constants and chains of references to constant providers are evaluated; providers that need a world context
//! (`conditional`, `number_dispatcher`, `score`, ...) are not, and resolve to `None` (callers use vanilla's default).

use pumpkin_data::data_component_impl::{ResolvableFloat, ResolvableInt};
use pumpkin_nbt::tag::NbtTag;

use super::DatapackManager;

const MAX_DEPTH: u8 = 8;

fn eval(dm: &DatapackManager, tag: &NbtTag, ints: bool, depth: u8) -> Option<f64> {
    if depth > MAX_DEPTH {
        return None;
    }
    match tag {
        NbtTag::Byte(v) => Some(f64::from(*v)),
        NbtTag::Short(v) => Some(f64::from(*v)),
        NbtTag::Int(v) => Some(f64::from(*v)),
        NbtTag::Long(v) => Some(*v as f64),
        NbtTag::Float(v) => Some(f64::from(*v)),
        NbtTag::Double(v) => Some(*v),
        NbtTag::String(key) => eval_reference(dm, key, ints, depth + 1),
        NbtTag::Compound(c) => {
            let kind = c.get_string("type")?;
            if kind.strip_prefix("minecraft:").unwrap_or(kind) == "constant" {
                eval(dm, c.get("value")?, ints, depth + 1)
            } else {
                None
            }
        }
        _ => None,
    }
}

fn eval_reference(dm: &DatapackManager, key: &str, ints: bool, depth: u8) -> Option<f64> {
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
    eval(dm, &tag, ints, depth)
}

/// The value of a `ResolvableInt`, `None` when it cannot be evaluated without a world context.
#[must_use]
pub fn resolve_int(dm: &DatapackManager, value: &ResolvableInt) -> Option<i32> {
    match value {
        ResolvableInt::Constant(v) => Some(*v),
        ResolvableInt::Reference(key) => eval_reference(dm, key, true, 0).map(|v| v as i32),
    }
}

/// The value of a `ResolvableFloat`, `None` when it cannot be evaluated without a world context.
#[must_use]
pub fn resolve_float(dm: &DatapackManager, value: &ResolvableFloat) -> Option<f32> {
    match value {
        ResolvableFloat::Constant(bits) => Some(f32::from_bits(*bits)),
        ResolvableFloat::Reference(key) => eval_reference(dm, key, false, 0).map(|v| v as f32),
    }
}
