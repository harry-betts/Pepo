//! Reads the `effects` of an enchantment definition into typed effect lists.
//!
//! Reads the `effects` of an enchantment definition (the JSON of the data pack entry, or of the compiled-in registry entry
//! converted from NBT) into typed, leaked effect lists (D105), one reader for built-in and data pack enchantments, run once
//! per data pack load, so no JSON is walked on the hit paths except the `requirements` of an effect that has any.

use pumpkin_data::enchantment::{
    EnchantmentAttributeEffect, EnchantmentAttributeOperation, EnchantmentEntityEffect,
    EnchantmentTarget, LevelBasedValue, PositionSource, PositionSourceType, ReplaceDiskPredicate,
    VelocitySource,
};
use pumpkin_util::math::float_provider::{
    FloatProvider, NormalFloatProvider, TrapezoidFloatProvider, UniformFloatProvider,
};
use pumpkin_util::math::vector3::Vector3;
use serde_json::Value;

use super::engine::{Compiled, Cond, Targeted, ValueEffect};

fn leak<T>(value: T) -> &'static T {
    Box::leak(Box::new(value))
}

fn leak_str(value: &str) -> &'static str {
    Box::leak(value.to_owned().into_boxed_str())
}

fn bare(name: &str) -> &str {
    name.strip_prefix("minecraft:").unwrap_or(name)
}

fn f32_of(value: Option<&Value>) -> f32 {
    value.and_then(Value::as_f64).unwrap_or(0.0) as f32
}

/// A `LevelBasedValue` (a constant or one of the typed objects); an unknown shape reads as constant 0 like the code generator.
pub fn level_based_value(value: Option<&Value>) -> LevelBasedValue {
    let Some(value) = value else {
        return LevelBasedValue::Constant(0.0);
    };
    if let Some(number) = value.as_f64() {
        return LevelBasedValue::Constant(number as f32);
    }
    let Some(object) = value.as_object() else {
        return LevelBasedValue::Constant(0.0);
    };
    match bare(
        object
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default(),
    ) {
        "linear" => LevelBasedValue::Linear {
            base: f32_of(object.get("base")),
            per_level_above_first: f32_of(object.get("per_level_above_first")),
        },
        "clamped" => LevelBasedValue::Clamped {
            value: leak(level_based_value(object.get("value"))),
            min: f32_of(object.get("min")),
            max: f32_of(object.get("max")),
        },
        "fraction" => LevelBasedValue::Fraction {
            numerator: leak(level_based_value(object.get("numerator"))),
            denominator: leak(level_based_value(object.get("denominator"))),
        },
        "levels_squared" => LevelBasedValue::LevelsSquared {
            added: f32_of(object.get("added")),
        },
        "lookup" => LevelBasedValue::Lookup {
            values: Vec::leak(
                object
                    .get("values")
                    .and_then(Value::as_array)
                    .map(|list| {
                        list.iter()
                            .filter_map(|v| v.as_f64().map(|f| f as f32))
                            .collect()
                    })
                    .unwrap_or_default(),
            ),
            fallback: leak(level_based_value(object.get("fallback"))),
        },
        _ => LevelBasedValue::Constant(0.0),
    }
}

fn float_provider(value: Option<&Value>) -> FloatProvider {
    let Some(value) = value else {
        return FloatProvider::Constant(0.0);
    };
    if let Some(number) = value.as_f64() {
        return FloatProvider::Constant(number as f32);
    }
    match bare(
        value
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default(),
    ) {
        "constant" => FloatProvider::Constant(f32_of(value.get("value"))),
        "uniform" => {
            FloatProvider::Object(NormalFloatProvider::Uniform(UniformFloatProvider::new(
                f32_of(value.get("min_inclusive")),
                f32_of(value.get("max_exclusive")),
            )))
        }
        "trapezoid" => {
            FloatProvider::Object(NormalFloatProvider::Trapezoid(TrapezoidFloatProvider::new(
                f32_of(value.get("min")),
                f32_of(value.get("max")),
                f32_of(value.get("plateau")),
            )))
        }
        _ => FloatProvider::Constant(0.0),
    }
}

fn offset3(value: Option<&Value>) -> (i32, i32, i32) {
    let get = |i: usize| {
        value
            .and_then(|v| v.get(i))
            .and_then(Value::as_i64)
            .unwrap_or(0) as i32
    };
    (get(0), get(1), get(2))
}

fn vec3(value: Option<&Value>) -> Vector3<f64> {
    let get = |i: usize| {
        value
            .and_then(|v| v.get(i))
            .and_then(Value::as_f64)
            .unwrap_or(0.0)
    };
    Vector3::new(get(0), get(1), get(2))
}

fn position_source(value: Option<&Value>) -> PositionSource {
    let kind = value
        .and_then(|v| v.get("type"))
        .and_then(Value::as_str)
        .unwrap_or("entity_position");
    PositionSource {
        source_type: if bare(kind) == "in_bounding_box" {
            PositionSourceType::InBoundingBox
        } else {
            PositionSourceType::EntityPosition
        },
        offset: f32_of(value.and_then(|v| v.get("offset"))),
        scale: value
            .and_then(|v| v.get("scale"))
            .and_then(Value::as_f64)
            .unwrap_or(1.0) as f32,
    }
}

fn velocity_source(value: Option<&Value>) -> VelocitySource {
    VelocitySource {
        movement_scale: f32_of(value.and_then(|v| v.get("movement_scale"))),
        base: float_provider(value.and_then(|v| v.get("base"))),
    }
}

fn names(value: Option<&Value>) -> Vec<&str> {
    match value {
        Some(Value::String(name)) => vec![name.as_str()],
        Some(Value::Array(list)) => list.iter().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    }
}

fn game_event(value: &Value) -> Option<pumpkin_data::game_event::GameEvent> {
    value
        .get("trigger_game_event")
        .and_then(Value::as_str)
        .and_then(|name| pumpkin_data::game_event::GameEvent::from_name(bare(name)))
}

fn damage_type(value: &Value) -> Option<&'static pumpkin_data::damage::DamageType> {
    value
        .get("damage_type")
        .and_then(Value::as_str)
        .and_then(|name| pumpkin_data::damage::DamageType::from_name(bare(name)))
        .map(leak)
}

fn replace_disk_predicate(value: &Value) -> ReplaceDiskPredicate {
    let (x, y, z) = offset3(value.get("offset"));
    let offset = Vector3::new(x, y, z);
    match bare(
        value
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default(),
    ) {
        "matching_block_tag" => {
            let tag = value.get("tag").and_then(Value::as_str).unwrap_or_default();
            let full = if tag.contains(':') {
                tag.to_owned()
            } else {
                format!("minecraft:{tag}")
            };
            pumpkin_data::tag::get_latest_map(pumpkin_data::tag::RegistryKey::Block)
                .get(full.as_str())
                .map_or(ReplaceDiskPredicate::AllOf(&[]), |tag| {
                    ReplaceDiskPredicate::MatchingBlockTag { offset, tag }
                })
        }
        "matching_blocks" => ReplaceDiskPredicate::MatchingBlocks {
            offset,
            blocks: Vec::leak(
                names(value.get("blocks"))
                    .into_iter()
                    .map(leak_str)
                    .collect(),
            ),
        },
        "matching_fluids" => ReplaceDiskPredicate::MatchingFluids {
            offset,
            fluids: Vec::leak(
                names(value.get("fluids"))
                    .into_iter()
                    .map(leak_str)
                    .collect(),
            ),
            source_only: value
                .get("state")
                .and_then(|state| state.get("source"))
                .and_then(Value::as_str)
                == Some("true"),
        },
        "unobstructed" => ReplaceDiskPredicate::Unobstructed,
        "all_of" => ReplaceDiskPredicate::AllOf(Vec::leak(
            value
                .get("predicates")
                .and_then(Value::as_array)
                .map(|list| list.iter().map(replace_disk_predicate).collect())
                .unwrap_or_default(),
        )),
        _ => ReplaceDiskPredicate::AllOf(&[]),
    }
}

fn attribute_effect(value: &Value) -> Option<EnchantmentAttributeEffect> {
    Some(EnchantmentAttributeEffect {
        id: leak_str(value.get("id")?.as_str()?),
        attribute: leak_str(value.get("attribute")?.as_str()?),
        amount: level_based_value(value.get("amount")),
        operation: match value
            .get("operation")
            .and_then(Value::as_str)
            .unwrap_or("add_value")
        {
            "add_multiplied_base" => EnchantmentAttributeOperation::AddMultipliedBase,
            "add_multiplied_total" => EnchantmentAttributeOperation::AddMultipliedTotal,
            _ => EnchantmentAttributeOperation::AddValue,
        },
    })
}

/// An entity effect (vanilla `EnchantmentEntityEffect` / `EnchantmentLocationBasedEffect`).
#[allow(clippy::too_many_lines)]
pub fn entity_effect(value: &Value) -> EnchantmentEntityEffect {
    let kind = bare(
        value
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default(),
    );
    match kind {
        "ignite" => EnchantmentEntityEffect::Ignite {
            duration: level_based_value(value.get("duration")),
        },
        "damage_entity" => EnchantmentEntityEffect::DamageEntity {
            min_damage: level_based_value(value.get("min_damage").or_else(|| value.get("damage"))),
            max_damage: level_based_value(value.get("max_damage").or_else(|| value.get("damage"))),
            damage_type: damage_type(value),
        },
        "change_item_damage" | "damage_item" => EnchantmentEntityEffect::ChangeItemDamage {
            amount: level_based_value(value.get("amount")),
        },
        "play_sound" => EnchantmentEntityEffect::PlaySoundList {
            sounds: Vec::leak(
                names(value.get("sound"))
                    .into_iter()
                    .map(|n| leak_str(bare(n)))
                    .collect(),
            ),
            volume: value
                .get("volume")
                .map_or(FloatProvider::Constant(1.0), |v| float_provider(Some(v))),
            pitch: value
                .get("pitch")
                .map_or(FloatProvider::Constant(1.0), |v| float_provider(Some(v))),
        },
        "replace_block" => {
            let (offset_x, offset_y, offset_z) = offset3(value.get("offset"));
            EnchantmentEntityEffect::ReplaceBlock {
                offset_x,
                offset_y,
                offset_z,
                trigger_game_event: game_event(value),
            }
        }
        "set_block_properties" => {
            let (offset_x, offset_y, offset_z) = offset3(value.get("offset"));
            let properties: Vec<(&'static str, &'static str)> = value
                .get("properties")
                .and_then(Value::as_object)
                .map(|map| {
                    map.iter()
                        .map(|(k, v)| (leak_str(k), leak_str(v.as_str().unwrap_or_default())))
                        .collect()
                })
                .unwrap_or_default();
            EnchantmentEntityEffect::SetBlockProperties {
                properties: Vec::leak(properties),
                offset_x,
                offset_y,
                offset_z,
                trigger_game_event: game_event(value),
            }
        }
        "replace_disk" => {
            let (offset_x, offset_y, offset_z) = offset3(value.get("offset"));
            let state = value.get("block_state");
            let name = state
                .and_then(|s| {
                    s.get("Name")
                        .or_else(|| s.get("name"))
                        .or_else(|| s.get("id"))
                })
                .and_then(Value::as_str)
                .unwrap_or("minecraft:frosted_ice");
            let block = pumpkin_data::Block::from_name(bare(name))
                .unwrap_or(&pumpkin_data::Block::FROSTED_ICE);
            EnchantmentEntityEffect::ReplaceDisk {
                radius: level_based_value(value.get("radius")),
                height: level_based_value(value.get("height")),
                offset_x,
                offset_y,
                offset_z,
                predicate: value.get("predicate").map(replace_disk_predicate),
                block_state: block.default_state,
                trigger_game_event: game_event(value),
            }
        }
        "summon_entity" => EnchantmentEntityEffect::SummonEntity {
            entity_types: Vec::leak(
                names(value.get("entity"))
                    .into_iter()
                    .filter_map(|name| pumpkin_data::entity::EntityType::from_name(bare(name)))
                    .collect(),
            ),
            join_team: value
                .get("join_team")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        },
        "spawn_particles" => {
            let particle = value.get("particle");
            let name = particle
                .and_then(|p| p.as_str().or_else(|| p.get("type").and_then(Value::as_str)))
                .unwrap_or_default();
            pumpkin_data::particle::Particle::from_name(bare(name)).map_or(
                EnchantmentEntityEffect::Other,
                |particle| EnchantmentEntityEffect::SpawnParticles {
                    particle,
                    horizontal_position: position_source(value.get("horizontal_position")),
                    vertical_position: position_source(value.get("vertical_position")),
                    horizontal_velocity: velocity_source(value.get("horizontal_velocity")),
                    vertical_velocity: velocity_source(value.get("vertical_velocity")),
                    speed: float_provider(value.get("speed")),
                },
            )
        }
        "run_function" => EnchantmentEntityEffect::RunFunction {
            function: leak_str(
                value
                    .get("function")
                    .and_then(Value::as_str)
                    .unwrap_or_default(),
            ),
        },
        "attribute" => attribute_effect(value).map_or(
            EnchantmentEntityEffect::Other,
            EnchantmentEntityEffect::Attribute,
        ),
        "apply_exhaustion" => EnchantmentEntityEffect::ApplyExhaustion {
            amount: level_based_value(value.get("amount")),
        },
        "apply_impulse" => EnchantmentEntityEffect::ApplyImpulse {
            direction: vec3(value.get("direction")),
            coordinate_scale: vec3(value.get("coordinate_scale")),
            magnitude: level_based_value(value.get("magnitude")),
        },
        "apply_mob_effect" => EnchantmentEntityEffect::ApplyMobEffect {
            to_apply: Vec::leak(
                names(value.get("to_apply"))
                    .into_iter()
                    .filter_map(|name| pumpkin_data::effect::StatusEffect::from_name(bare(name)))
                    .collect(),
            ),
            min_duration: level_based_value(value.get("min_duration")),
            max_duration: level_based_value(value.get("max_duration")),
            min_amplifier: level_based_value(value.get("min_amplifier")),
            max_amplifier: level_based_value(value.get("max_amplifier")),
        },
        "explode" => {
            let particle = |key: &str| {
                value
                    .get(key)
                    .and_then(|p| p.as_str().or_else(|| p.get("type").and_then(Value::as_str)))
                    .and_then(|name| pumpkin_data::particle::Particle::from_name(bare(name)))
            };
            let offset = vec3(value.get("offset"));
            EnchantmentEntityEffect::Explode {
                attribute_to_user: value
                    .get("attribute_to_user")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                damage_type: damage_type(value),
                knockback_multiplier: value
                    .get("knockback_multiplier")
                    .map(|v| level_based_value(Some(v))),
                immune_blocks: value
                    .get("immune_blocks")
                    .and_then(Value::as_str)
                    .map(leak_str),
                offset_x: offset.x,
                offset_y: offset.y,
                offset_z: offset.z,
                radius: level_based_value(value.get("radius")),
                create_fire: value
                    .get("create_fire")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                block_interaction: leak_str(
                    value
                        .get("block_interaction")
                        .and_then(Value::as_str)
                        .unwrap_or("none"),
                ),
                small_particle: particle("small_particle"),
                large_particle: particle("large_particle"),
                sound: value
                    .get("sound")
                    .and_then(Value::as_str)
                    .and_then(|name| pumpkin_data::sound::Sound::from_name(bare(name))),
            }
        }
        "all_of" => EnchantmentEntityEffect::AllOf(Vec::leak(
            value
                .get("effects")
                .and_then(Value::as_array)
                .map(|list| list.iter().map(entity_effect).collect())
                .unwrap_or_default(),
        )),
        _ => EnchantmentEntityEffect::Other,
    }
}

/// A value effect (vanilla `EnchantmentValueEffect`: add, `all_of`, multiply, `remove_binomial`, set).
pub fn value_effect(value: &Value) -> Option<ValueEffect> {
    let kind = bare(value.get("type").and_then(Value::as_str)?);
    Some(match kind {
        "add" => ValueEffect::Add(level_based_value(value.get("value"))),
        "multiply" => ValueEffect::Multiply(level_based_value(
            value.get("factor").or_else(|| value.get("value")),
        )),
        "set" => ValueEffect::Set(level_based_value(value.get("value"))),
        "remove_binomial" => ValueEffect::RemoveBinomial(level_based_value(value.get("chance"))),
        "all_of" => ValueEffect::AllOf(
            value
                .get("effects")
                .and_then(Value::as_array)
                .map(|list| list.iter().filter_map(value_effect).collect())
                .unwrap_or_default(),
        ),
        _ => return None,
    })
}

fn target(value: Option<&Value>) -> Option<EnchantmentTarget> {
    match value.and_then(Value::as_str)? {
        "attacker" => Some(EnchantmentTarget::Attacker),
        "damaging_entity" => Some(EnchantmentTarget::DamagingEntity),
        "victim" => Some(EnchantmentTarget::Victim),
        _ => None,
    }
}

fn list<'a>(effects: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    effects
        .get(key)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
}

fn conds<T>(effects: &Value, key: &str, read: impl Fn(&Value) -> Option<T>) -> Vec<Cond<T>> {
    list(effects, key)
        .filter_map(|item| {
            Some(Cond::new(
                item.get("requirements").cloned(),
                read(item.get("effect")?)?,
            ))
        })
        .collect()
}

fn targeted<T>(effects: &Value, key: &str, read: impl Fn(&Value) -> Option<T>) -> Vec<Targeted<T>> {
    list(effects, key)
        .filter_map(|item| {
            Some(Targeted {
                enchanted: target(item.get("enchanted")),
                affected: target(item.get("affected")),
                cond: Cond::new(
                    item.get("requirements").cloned(),
                    read(item.get("effect")?)?,
                ),
            })
        })
        .collect()
}

/// Every effect component of an enchantment definition's `effects` object.
pub fn compile(effects: &Value) -> Compiled {
    let entity = |v: &Value| Some(entity_effect(v));
    let single = |key: &str| {
        effects.get(key).and_then(|effect| {
            // `crossbow_charge_time` and `trident_spin_attack_strength` are a bare value effect
            value_effect(effect.get("effect").unwrap_or(effect))
        })
    };
    Compiled {
        damage_protection: conds(effects, "minecraft:damage_protection", value_effect),
        damage_immunity: conds(effects, "minecraft:damage_immunity", |_| Some(())),
        damage: conds(effects, "minecraft:damage", value_effect),
        smash_damage_per_fallen_block: conds(
            effects,
            "minecraft:smash_damage_per_fallen_block",
            value_effect,
        ),
        knockback: conds(effects, "minecraft:knockback", value_effect),
        armor_effectiveness: conds(effects, "minecraft:armor_effectiveness", value_effect),
        post_attack: targeted(effects, "minecraft:post_attack", entity),
        post_piercing_attack: conds(effects, "minecraft:post_piercing_attack", entity),
        hit_block: conds(effects, "minecraft:hit_block", entity),
        item_damage: conds(effects, "minecraft:item_damage", value_effect),
        equipment_drops: targeted(effects, "minecraft:equipment_drops", value_effect),
        location_changed: conds(effects, "minecraft:location_changed", entity),
        tick: conds(effects, "minecraft:tick", entity),
        ammo_use: conds(effects, "minecraft:ammo_use", value_effect),
        projectile_piercing: conds(effects, "minecraft:projectile_piercing", value_effect),
        projectile_spawned: conds(effects, "minecraft:projectile_spawned", entity),
        projectile_spread: conds(effects, "minecraft:projectile_spread", value_effect),
        projectile_count: conds(effects, "minecraft:projectile_count", value_effect),
        trident_return_acceleration: conds(
            effects,
            "minecraft:trident_return_acceleration",
            value_effect,
        ),
        fishing_time_reduction: conds(effects, "minecraft:fishing_time_reduction", value_effect),
        fishing_luck_bonus: conds(effects, "minecraft:fishing_luck_bonus", value_effect),
        block_experience: conds(effects, "minecraft:block_experience", value_effect),
        mob_experience: conds(effects, "minecraft:mob_experience", value_effect),
        repair_with_xp: conds(effects, "minecraft:repair_with_xp", value_effect),
        attributes: list(effects, "minecraft:attributes")
            .filter_map(attribute_effect)
            .collect(),
        crossbow_charge_time: single("minecraft:crossbow_charge_time"),
        trident_spin_attack_strength: single("minecraft:trident_spin_attack_strength"),
        crossbow_charging_sounds: list(effects, "minecraft:crossbow_charging_sounds")
            .map(|item| {
                let sound = |key: &str| {
                    item.get(key)
                        .and_then(Value::as_str)
                        .and_then(|name| pumpkin_data::sound::Sound::from_name(bare(name)))
                };
                (sound("start"), sound("mid"), sound("end"))
            })
            .collect(),
        trident_sounds: list(effects, "minecraft:trident_sound")
            .filter_map(|sound| {
                sound
                    .as_str()
                    .and_then(|name| pumpkin_data::sound::Sound::from_name(bare(name)))
            })
            .collect(),
        prevent_equipment_drop: effects.get("minecraft:prevent_equipment_drop").is_some(),
        prevent_armor_change: effects.get("minecraft:prevent_armor_change").is_some(),
    }
}
