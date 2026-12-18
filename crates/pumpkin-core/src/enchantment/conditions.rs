//! The conditional effects of an enchantment that are driven by their own `requirements` (D105, D117): the
//! `minecraft:location_changed` and `minecraft:tick` lists of the enchantment JSON (soul speed's modifiers, its durability
//! loss, its particles and its sound), kept as the JSON of each entry and evaluated with the loot predicate evaluator
//! (`world::loot`) in a context that has the entity, the enchantment level and whether the effect is already in force.
//!
//! The built-in definitions come from the compiled-in `enchantment` registry (the same NBT the client receives); a data
//! pack's definition of the same id, or of a new enchantment, replaces or adds to them (`install`, on every data pack
//! load).

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, LazyLock, RwLock};

use pumpkin_nbt::compound::NbtCompound;
use pumpkin_nbt::tag::NbtTag;
use serde_json::{Map, Value};

use crate::entity::EntityBase;
use crate::world::World;
use crate::world::loot::{LootContextParameters, evaluate_predicate_value};

/// One entry of `minecraft:location_changed` / `minecraft:tick`: the effect (JSON) and its `requirements` (JSON loot
/// condition, `None` = always).
#[derive(Debug, Clone)]
pub struct ConditionalEntry {
    pub effect: Value,
    pub requirements: Option<Value>,
}

impl ConditionalEntry {
    /// The effect's `type` without the `minecraft:` prefix.
    #[must_use]
    pub fn kind(&self) -> &str {
        let kind = self
            .effect
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default();
        kind.strip_prefix("minecraft:").unwrap_or(kind)
    }

    /// Whether the `requirements` hold for `entity` (vanilla `ConditionalEffect.matches` with an
    /// `Enchantment.locationContext`).
    #[must_use]
    pub fn matches(
        &self,
        entity: &dyn EntityBase,
        world: &World,
        level: i32,
        active: bool,
        known_movement: Option<pumpkin_util::math::vector3::Vector3<f64>>,
    ) -> bool {
        let Some(requirements) = &self.requirements else {
            return true;
        };
        let params = LootContextParameters {
            world: Some(world),
            this_entity: Some(entity),
            position: Some(entity.get_entity().pos.load()),
            enchantment_level: Some(level),
            enchantment_active: Some(active),
            known_movement,
            ..Default::default()
        };
        evaluate_predicate_value(requirements, &params)
    }
}

/// The location changed and tick entries of one enchantment.
#[derive(Debug, Default, Clone)]
pub struct EnchantmentConditions {
    pub location_changed: Vec<ConditionalEntry>,
    pub tick: Vec<ConditionalEntry>,
}

/// NBT -> JSON for the data of an enchantment entry (booleans are bytes in NBT).
fn nbt_to_json(tag: &NbtTag) -> Value {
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
        _ => Value::Null,
    }
}

fn compound_to_json(compound: &NbtCompound) -> Value {
    let mut map = Map::new();
    for (key, value) in &compound.child_tags {
        map.insert(key.to_string(), nbt_to_json(value));
    }
    Value::Object(map)
}

fn entries(effects: &NbtCompound, key: &str) -> Vec<ConditionalEntry> {
    let Some(NbtTag::List(list)) = effects.get(key) else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|item| {
            let item = item.extract_compound()?;
            Some(ConditionalEntry {
                effect: nbt_to_json(item.get("effect")?),
                requirements: item.get("requirements").map(nbt_to_json),
            })
        })
        .collect()
}

/// The conditions in the NBT of an enchantment registry entry (`None` when it has neither list).
#[must_use]
pub fn from_entry_nbt(root: &NbtCompound) -> Option<EnchantmentConditions> {
    let effects = root.get_compound("effects")?;
    let conditions = EnchantmentConditions {
        location_changed: entries(effects, "minecraft:location_changed"),
        tick: entries(effects, "minecraft:tick"),
    };
    (!conditions.location_changed.is_empty() || !conditions.tick.is_empty()).then_some(conditions)
}

fn read_nbt(data: &[u8]) -> Option<NbtCompound> {
    let mut cursor = std::io::Cursor::new(data);
    let mut reader = pumpkin_nbt::deserializer::NbtReadHelperJava::new(&mut cursor);
    pumpkin_nbt::Nbt::read_unnamed(&mut reader)
        .ok()
        .map(|nbt| nbt.root_tag)
}

/// Built-in enchantments (registry path -> conditions), read once from the compiled-in registry.
static BUILT_IN: LazyLock<HashMap<String, Arc<EnchantmentConditions>>> = LazyLock::new(|| {
    let mut table = HashMap::new();
    if let Some(registry) = pumpkin_data::registry::REGISTRY_V_26_4
        .iter()
        .find(|registry| registry.registry_id == "enchantment")
    {
        for entry in registry.entries {
            if let Some(conditions) = read_nbt(entry.data).as_ref().and_then(from_entry_nbt) {
                table.insert(entry.name.to_owned(), Arc::new(conditions));
            }
        }
    }
    table
});

/// Data pack enchantments: full id -> `Some(conditions)`, or `None` when the pack's definition has none (it then
/// hides the built-in one of the same id).
static PACKS: LazyLock<RwLock<HashMap<String, Option<Arc<EnchantmentConditions>>>>> =
    LazyLock::new(|| RwLock::new(HashMap::new()));

/// Replaces the data pack definitions: `(full enchantment id, registry entry NBT)`.
pub fn install(entries: impl IntoIterator<Item = (String, NbtCompound)>) {
    let table = entries
        .into_iter()
        .map(|(id, root)| (id, from_entry_nbt(&root).map(Arc::new)))
        .collect();
    *PACKS.write().unwrap_or_else(std::sync::PoisonError::into_inner) = table;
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

/// Every tick of an entity that wears an enchantment with `minecraft:tick` effects would have to be checked; this is
/// the largest period `n` such that no entry can match on a tick that is not a multiple of `n` (0: no enchantment has a
/// tick effect). Lets the per-tick call skip nearly every entity with one modulo.
#[must_use]
pub fn tick_period() -> u32 {
    let cached = TICK_PERIOD.load(Ordering::Relaxed);
    if cached != NOT_COMPUTED {
        return cached;
    }
    let packs = PACKS.read().unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut period = 0u32;
    let built_in = BUILT_IN
        .iter()
        .filter(|(name, _)| !packs.contains_key(&format!("minecraft:{name}")))
        .map(|(_, conditions)| conditions);
    let from_packs = packs.values().flatten();
    for conditions in built_in.chain(from_packs) {
        for entry in &conditions.tick {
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

/// The location changed and tick entries in force for `enchantment` (a data pack's own definition first).
#[must_use]
pub fn conditions_of(enchantment: &pumpkin_data::Enchantment) -> Option<Arc<EnchantmentConditions>> {
    let full = if enchantment.name.contains(':') {
        enchantment.name.to_owned()
    } else {
        format!("minecraft:{}", enchantment.name)
    };
    if let Some(pack) = PACKS
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get(&full)
    {
        return pack.clone();
    }
    BUILT_IN
        .get(full.strip_prefix("minecraft:").unwrap_or(&full))
        .cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn soul_speed_conditions_come_from_the_registry() {
        let conditions = conditions_of(&pumpkin_data::Enchantment::SOUL_SPEED).expect("soul speed");
        assert_eq!(conditions.location_changed.len(), 2);
        assert_eq!(conditions.location_changed[0].kind(), "all_of");
        assert_eq!(conditions.location_changed[1].kind(), "change_item_damage");
        assert_eq!(conditions.tick.len(), 2);
        assert_eq!(conditions.tick[0].kind(), "spawn_particles");
        assert_eq!(conditions.tick[1].kind(), "play_sound");
        let requirements = conditions.location_changed[0].requirements.as_ref().unwrap();
        assert_eq!(requirements["type"], "minecraft:all_of");
        let linear = serde_json::json!({"type": "minecraft:linear", "base": 0.0405, "per_level_above_first": 0.0105});
        assert!((crate::world::loot::level_based_value(&linear, 3) - 0.0615).abs() < 1e-6);
        assert!((crate::world::loot::level_based_value(&serde_json::json!(0.04), 3) - 0.04).abs() < 1e-6);
        // booleans are bytes in NBT and bools again in the JSON
        assert_eq!(
            requirements["terms"][1]["terms"][0]["terms"][0]["active"],
            Value::Bool(true)
        );
    }
}
