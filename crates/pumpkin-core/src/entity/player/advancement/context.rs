//! The real objects a trigger hands over (vanilla `SimpleCriterionTrigger.trigger(player, matcher)`), and the evaluation
//! of a data pack criterion's `conditions` JSON against them.
//!
//! Vanilla builds a `LootContext` for every entity / item / location / damage field of a criterion and tests the
//! criterion's predicates against the live state. A trigger therefore fills a [`TriggerContext`] with the objects under
//! the vanilla field names (`entity`, `item`, `villager`, `killing_blow`, ...) and [`raw_matches`] tests the fields of the
//! criterion that are present, plus the `player` predicate every criterion has. Predicates evaluate through the loot
//! predicate evaluator (`world::loot`), the single implementation of entity, location, item and damage source predicates.

use std::cell::RefCell;
use std::sync::Arc;

use pumpkin_data::BlockState;
use pumpkin_data::damage::DamageType;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::tag::RegistryKey;
use pumpkin_util::math::vector3::Vector3;
use serde_json::Value;

use super::predicate::{DamageContext, matches_any_tag_or_id, matches_float_bounds};
use crate::entity::EntityBase;
use crate::entity::player::Player;
use crate::world::loot::{LootContextParameters, evaluate_predicate_value, item_predicate_matches};

/// A damage as the `damage` and `killing_blow` fields see it.
#[derive(Clone)]
pub struct DamageSlot {
    pub dealt: f64,
    pub taken: f64,
    pub blocked: bool,
    pub source: DamageContext,
}

/// A block position with the block state and the tool of a block interaction (vanilla `LootContextParamSets.ADVANCEMENT_LOCATION`).
#[derive(Clone)]
pub struct LocationSlot {
    pub pos: Vector3<f64>,
    pub state: Option<&'static BlockState>,
    pub tool: Option<ItemStack>,
}

/// What a trigger firing hands over.
#[derive(Clone, Default)]
pub struct TriggerContext {
    pub entities: Vec<(&'static str, Arc<dyn EntityBase>)>,
    pub items: Vec<(&'static str, ItemStack)>,
    pub numbers: Vec<(&'static str, f64)>,
    pub ids: Vec<(&'static str, Option<RegistryKey>, String)>,
    /// Lists of entities (`victims`, `bystander`): a predicate of the field must match one entity of the list.
    pub entity_lists: Vec<(&'static str, Vec<Arc<dyn EntityBase>>)>,
    pub damage: Vec<(&'static str, DamageSlot)>,
    /// Entity fields the trigger has no entity for.
    pub missing: Vec<&'static str>,
    /// Fields that hold a list of item predicates, each of which needs its own matching stack.
    pub item_lists: Vec<(&'static str, Vec<ItemStack>)>,
    pub locations: Vec<(&'static str, LocationSlot)>,
    /// Every field the trigger's codec defines is handed over: a data pack criterion is decided by [`raw_matches`] alone.
    pub complete: bool,
}

/// The shared handle of a live entity (the world's list holds it), `None` once the world dropped it.
#[must_use]
pub fn resolve(entity: &dyn EntityBase) -> Option<Arc<dyn EntityBase>> {
    let base = entity.get_entity();
    base.world.load().get_entity_by_id(base.entity_id)
}

impl DamageSlot {
    /// The damage a source (`cause` = the causing entity, `direct` = the direct one) dealt.
    #[must_use]
    pub fn new(
        damage_type: DamageType,
        cause: Option<&dyn EntityBase>,
        direct: Option<&dyn EntityBase>,
        dealt: f64,
        taken: f64,
        blocked: bool,
    ) -> Self {
        let key = |e: &dyn EntityBase| {
            (
                e.get_entity().entity_type.resource_name,
                e.get_entity().entity_id,
            )
        };
        Self {
            dealt,
            taken,
            blocked,
            source: DamageContext {
                damage_type: Some(damage_type),
                source_entity: cause.map(key),
                direct_entity: direct.map(key),
            },
        }
    }
}

impl TriggerContext {
    /// Where a fall or a ride began, for the trigger's `start_position` condition.
    #[must_use]
    pub fn start_position(self, pos: Vector3<f64>) -> Self {
        self.location(
            "start_position",
            LocationSlot {
                pos,
                state: None,
                tool: None,
            },
        )
    }

    #[must_use]
    pub fn item_list(mut self, key: &'static str, stacks: Vec<ItemStack>) -> Self {
        self.item_lists.push((key, stacks));
        self
    }

    /// The trigger has no entity for `key`: a criterion that puts conditions on it cannot hold.
    #[must_use]
    pub fn without_entity(mut self, key: &'static str) -> Self {
        self.missing.push(key);
        self
    }

    /// The `location` of a block interaction (vanilla `ItemUsedOnLocationTrigger` / `AnyBlockInteractionTrigger`): this =
    /// the player, origin = the block centre, the block's state and the tool in the hand.
    #[must_use]
    pub fn block_location(
        self,
        world: &crate::world::World,
        pos: &pumpkin_util::math::position::BlockPos,
        tool: &ItemStack,
    ) -> Self {
        self.location(
            "location",
            LocationSlot {
                pos: Vector3::new(
                    f64::from(pos.0.x) + 0.5,
                    f64::from(pos.0.y) + 0.5,
                    f64::from(pos.0.z) + 0.5,
                ),
                state: Some(world.get_block_state(pos)),
                tool: Some(tool.clone()),
            },
        )
    }

    /// Adds the entity with this id of `world` under `key`.
    #[must_use]
    pub fn entity_by_id(self, key: &'static str, world: &crate::world::World, id: i32) -> Self {
        match world.get_entity_by_id(id) {
            Some(shared) => self.entity(key, shared),
            None => self,
        }
    }

    /// Adds the most recently spawned entity of this type (`minecraft:wither`) under `key`: for a trigger that fires
    /// right after the spawn of an entity its caller does not hold.
    #[must_use]
    pub fn latest_of_type(
        self,
        key: &'static str,
        world: &crate::world::World,
        type_name: &str,
    ) -> Self {
        let name = type_name.strip_prefix("minecraft:").unwrap_or(type_name);
        let latest = world
            .entities
            .load()
            .iter()
            .filter(|e| e.get_entity().entity_type.resource_name == name)
            .max_by_key(|e| e.get_entity().entity_id)
            .cloned();
        match latest {
            Some(shared) => self.entity(key, shared),
            None => self,
        }
    }

    /// Adds the live entity behind `entity` under `key` (nothing when the world no longer lists it).
    #[must_use]
    pub fn entity_of(self, key: &'static str, entity: &dyn EntityBase) -> Self {
        match resolve(entity) {
            Some(shared) => self.entity(key, shared),
            None => self,
        }
    }

    /// A context that decides data pack criteria of this trigger by itself.
    #[must_use]
    pub fn complete() -> Self {
        Self {
            complete: true,
            ..Self::default()
        }
    }

    #[must_use]
    pub fn entity(mut self, key: &'static str, entity: Arc<dyn EntityBase>) -> Self {
        self.entities.push((key, entity));
        self
    }

    #[must_use]
    pub fn entities(mut self, key: &'static str, list: Vec<Arc<dyn EntityBase>>) -> Self {
        self.entity_lists.push((key, list));
        self
    }

    #[must_use]
    pub fn item(mut self, key: &'static str, stack: ItemStack) -> Self {
        self.items.push((key, stack));
        self
    }

    #[must_use]
    pub fn number(mut self, key: &'static str, value: f64) -> Self {
        self.numbers.push((key, value));
        self
    }

    #[must_use]
    pub fn id(mut self, key: &'static str, registry: Option<RegistryKey>, value: &str) -> Self {
        self.ids.push((key, registry, value.to_owned()));
        self
    }

    #[must_use]
    pub fn damage(mut self, key: &'static str, slot: DamageSlot) -> Self {
        self.damage.push((key, slot));
        self
    }

    #[must_use]
    pub fn location(mut self, key: &'static str, slot: LocationSlot) -> Self {
        self.locations.push((key, slot));
        self
    }
}

thread_local! {
    static CURRENT: RefCell<Option<TriggerContext>> = const { RefCell::new(None) };
}

/// Runs `f` with `context` as the objects of the trigger being fired.
pub fn with_context<R>(context: TriggerContext, f: impl FnOnce() -> R) -> R {
    struct Restore(Option<TriggerContext>);
    impl Drop for Restore {
        fn drop(&mut self) {
            CURRENT.with(|c| *c.borrow_mut() = self.0.take());
        }
    }
    let _restore = Restore(CURRENT.with(|c| c.borrow_mut().replace(context)));
    f()
}

/// The context of the trigger being fired, if it handed one over.
#[must_use]
pub fn current() -> Option<TriggerContext> {
    CURRENT.with(|c| c.borrow().clone())
}

/// Whether the `conditions` JSON of a data pack criterion holds for `player` and the objects of the trigger.
#[must_use]
#[expect(
    clippy::too_many_lines,
    reason = "one flat sequence that follows vanilla's source"
)]
pub fn raw_matches(player: &Player, raw: &Value, context: Option<&TriggerContext>) -> bool {
    let Some(fields) = raw.as_object() else {
        return true;
    };
    let world = player.world();
    let origin = player.living_entity.entity.pos.load();
    let world_time = world.get_time_of_day().max(0) as u64;
    // `EntityPredicate.createContext(player, entity)`: this = the entity, origin = the player's position
    if let Some(predicate) = fields.get("player") {
        let params = LootContextParameters {
            world: Some(&*world),
            this_entity: Some(player),
            position: Some(origin),
            world_time,
            ..LootContextParameters::default()
        };
        if !evaluate_predicate_value(predicate, &params) {
            return false;
        }
    }
    let Some(context) = context else {
        return true;
    };

    for key in &context.missing {
        // an empty condition list holds without any context
        let holds_anyway = fields.get(*key).is_none_or(|p| {
            p.is_null()
                || p.as_array().is_some_and(Vec::is_empty)
                || p.as_object().is_some_and(serde_json::Map::is_empty)
        });
        if !holds_anyway {
            return false;
        }
    }
    for (key, entity) in &context.entities {
        if let Some(predicate) = fields.get(*key) {
            let params = LootContextParameters {
                world: Some(&*world),
                this_entity: Some(entity.as_ref()),
                position: Some(origin),
                world_time,
                ..LootContextParameters::default()
            };
            if !evaluate_predicate_value(predicate, &params) {
                return false;
            }
        }
    }
    for (key, list) in &context.entity_lists {
        let Some(predicate) = fields.get(*key) else {
            continue;
        };
        // `victims` is a list of predicates that all need a match; any other field is one predicate
        let predicates: Vec<&Value> = if *key == "victims" {
            predicate
                .as_array()
                .map(|a| a.iter().collect())
                .unwrap_or_default()
        } else {
            vec![predicate]
        };
        let all = predicates.iter().all(|predicate| {
            list.iter().any(|entity| {
                let params = LootContextParameters {
                    world: Some(&*world),
                    this_entity: Some(entity.as_ref()),
                    position: Some(origin),
                    world_time,
                    ..LootContextParameters::default()
                };
                evaluate_predicate_value(predicate, &params)
            })
        });
        if !all {
            return false;
        }
    }
    for (key, stack) in &context.items {
        if let Some(predicate) = fields.get(*key)
            && predicate.is_object()
            && !item_predicate_matches(stack, predicate)
        {
            return false;
        }
    }
    for (key, stacks) in &context.item_lists {
        let Some(predicates) = fields.get(*key).and_then(Value::as_array) else {
            continue;
        };
        let mut remaining: Vec<&ItemStack> = stacks.iter().collect();
        for predicate in predicates {
            let Some(found) = remaining
                .iter()
                .position(|stack| item_predicate_matches(stack, predicate))
            else {
                return false;
            };
            remaining.remove(found);
        }
    }
    for (key, value) in &context.numbers {
        if let Some(bounds) = fields.get(*key)
            && !matches_float_bounds(bounds, *value)
        {
            return false;
        }
    }
    for (key, registry, value) in &context.ids {
        if let Some(expected) = fields.get(*key) {
            let ok = registry.map_or_else(
                || {
                    expected.as_str().map_or_else(
                        || {
                            expected.as_array().is_some_and(|names| {
                                names
                                    .iter()
                                    .filter_map(Value::as_str)
                                    .any(|n| super::predicate::matches_id(n, value))
                            })
                        },
                        |n| super::predicate::matches_id(n, value),
                    )
                },
                |registry| matches_any_tag_or_id(registry, expected, value),
            );
            if !ok {
                return false;
            }
        }
    }
    for (key, location) in &context.locations {
        if let Some(predicate) = fields.get(*key) {
            let params = LootContextParameters {
                world: Some(&*world),
                this_entity: Some(player),
                position: Some(location.pos),
                block_state: location.state,
                tool: location.tool.clone(),
                world_time,
                ..LootContextParameters::default()
            };
            // `start_position` is a bare location predicate, the other location fields are loot conditions
            let holds = if *key == "start_position" {
                let check = serde_json::json!({
                    "type": "minecraft:location_check",
                    "predicate": predicate,
                });
                evaluate_predicate_value(&check, &params)
            } else {
                evaluate_predicate_value(predicate, &params)
            };
            if !holds {
                return false;
            }
        }
    }
    for (key, damage) in &context.damage {
        if let Some(predicate) = fields.get(*key)
            && !damage_matches(&world, key, predicate, damage, origin)
        {
            return false;
        }
    }
    true
}

/// `DamagePredicate` (`damage`: `dealt`, `taken`, `blocked`, `source_entity`, `type`) or `DamageSourcePredicate`
/// (`killing_blow`) against a damage.
fn damage_matches(
    world: &Arc<crate::world::World>,
    key: &str,
    predicate: &Value,
    damage: &DamageSlot,
    origin: Vector3<f64>,
) -> bool {
    let source = damage
        .source
        .source_entity
        .and_then(|(_, id)| world.get_entity_by_id(id));
    let direct = damage
        .source
        .direct_entity
        .and_then(|(_, id)| world.get_entity_by_id(id));
    let damage_type: Option<DamageType> = damage.source.damage_type;
    let params = LootContextParameters {
        world: Some(&**world),
        killer_entity: source.as_deref(),
        direct_killer_entity: direct.as_deref(),
        damage_type,
        position: Some(origin),
        ..LootContextParameters::default()
    };
    let source_predicate =
        |predicate: &Value| crate::world::loot::damage_source_matches(predicate, &params);
    if key == "killing_blow" {
        return source_predicate(predicate);
    }
    let Some(fields) = predicate.as_object() else {
        return false;
    };
    fields.iter().all(
        |(name, expected)| match name.strip_prefix("minecraft:").unwrap_or(name) {
            "dealt" => matches_float_bounds(expected, damage.dealt),
            "taken" => matches_float_bounds(expected, damage.taken),
            "blocked" => expected.as_bool().is_none_or(|b| b == damage.blocked),
            "source_entity" => source.as_ref().is_some_and(|entity| {
                let params = LootContextParameters {
                    this_entity: Some(entity.as_ref()),
                    ..params.clone()
                };
                evaluate_predicate_value(expected, &params)
            }),
            "type" => source_predicate(expected),
            _ => true,
        },
    )
}
