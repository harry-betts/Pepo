//! Helpers of the enchantment engine (`engine`): the NBT -> JSON conversion of a registry entry.
//!
//! And the cheap per-tick gate of the `minecraft:tick` effects (D105, D117): every `minecraft:tick` entry of every definition in force only matches on ticks that are a multiple of the `periodic_tick` period in its `requirements`, so most entities skip the evaluation with one modulo.
//!

use std::sync::atomic::{AtomicU32, Ordering};

use pumpkin_nbt::compound::NbtCompound;
use pumpkin_nbt::tag::NbtTag;
use serde_json::{Map, Value};

/// NBT -> JSON for the data of an enchantment entry (booleans are bytes in NBT).
pub(crate) fn nbt_to_json(tag: &NbtTag) -> Value {
    match tag {
        NbtTag::Byte(v) => Value::Bool(*v != 0),
        NbtTag::Short(v) => Value::from(*v),
        NbtTag::Int(v) => Value::from(*v),
        NbtTag::Long(v) => Value::from(*v),
        NbtTag::Float(v) => Value::from(f64::from(*v)),
        NbtTag::Double(v) => Value::from(*v),
        NbtTag::String(v) => Value::String(v.to_string()),
        NbtTag::List(list) => Value::Array(list.iter().map(nbt_to_json).collect()),
        NbtTag::Compound(compound) => compound_to_json(compound),
        NbtTag::IntArray(v) => Value::Array(v.iter().map(|n| Value::from(*n)).collect()),
        NbtTag::LongArray(v) => Value::Array(v.iter().map(|n| Value::from(*n)).collect()),
        NbtTag::ByteArray(v) => Value::Array(v.iter().map(|n| Value::from(*n)).collect()),
        NbtTag::End => Value::Null,
    }
}

fn compound_to_json(compound: &NbtCompound) -> Value {
    let mut map = Map::new();
    for (key, value) in &compound.child_tags {
        map.insert(key.to_string(), nbt_to_json(value));
    }
    Value::Object(map)
}

/// Forgets the cached tick period (a data pack load changed the definitions).
pub(crate) fn reset_tick_period() {
    TICK_PERIOD.store(NOT_COMPUTED, Ordering::Relaxed);
}

const NOT_COMPUTED: u32 = u32::MAX;
static TICK_PERIOD: AtomicU32 = AtomicU32::new(NOT_COMPUTED);

fn gcd(a: u32, b: u32) -> u32 {
    if b == 0 { a } else { gcd(b, a % b) }
}

/// The `minecraft:periodic_tick` periods named anywhere in a requirement.
fn periods_in(value: &Value, out: &mut Vec<u32>) {
    match value {
        Value::Object(map) => {
            for (key, inner) in map {
                if key.strip_prefix("minecraft:").unwrap_or(key) == "periodic_tick"
                    && let Some(period) = inner.as_u64().and_then(|p| u32::try_from(p).ok())
                {
                    out.push(period);
                } else {
                    periods_in(inner, out);
                }
            }
        }
        Value::Array(list) => list.iter().for_each(|inner| periods_in(inner, out)),
        _ => {}
    }
}

/// Every tick of an entity that wears an enchantment with `minecraft:tick` effects would have to be checked.
///
/// This is the largest period `n` such that no entry can match on a tick that is not a multiple of `n` (0: no enchantment has a tick effect).
///
/// Lets the per-tick call skip nearly every entity with one modulo.
#[must_use]
pub fn tick_period() -> u32 {
    let cached = TICK_PERIOD.load(Ordering::Relaxed);
    if cached != NOT_COMPUTED {
        return cached;
    }
    let mut period = 0u32;
    for compiled in crate::enchantment::engine::all_compiled() {
        for entry in &compiled.tick {
            let mut found = Vec::new();
            if let Some(requirements) = &entry.requirements {
                periods_in(requirements, &mut found);
            }
            let entry_period = found.into_iter().reduce(gcd).unwrap_or(1).max(1);
            period = gcd(period, entry_period);
        }
    }
    TICK_PERIOD.store(period, Ordering::Relaxed);
    period
}
