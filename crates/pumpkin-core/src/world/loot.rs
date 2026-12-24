use crate::{entity::EntityBase, world::World};
use pumpkin_data::BlockState;
use pumpkin_data::damage::DamageType;
use pumpkin_data::data_component_impl::EnchantmentsImpl;
use pumpkin_data::item::Item;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::recipes::CookingRecipeKind;
use pumpkin_data::tag::Taggable;
use pumpkin_inventory::crafting::cooking::find_cooking_recipe;
pub use pumpkin_util::loot_table::{
    DynamicLootCondition, DynamicLootEntry, DynamicLootEntryKind, DynamicLootFunction,
    DynamicLootPool, DynamicLootTable, LootBonusFormula, LootCondition, LootEntityTarget,
    LootEntry, LootEntryKind, LootFunction, LootFunctionKind, LootNumberProvider, LootPool,
    LootTable,
};
use pumpkin_util::math::vector3::Vector3;
use pumpkin_util::random::{RandomGenerator, RandomImpl, get_seed, legacy_rand::LegacyRand};

mod components;
mod functions;
mod generation;
mod numbers;
mod predicates;
mod raw;

/// Vanilla `ContextIntProvider.getInt` for a block at `position`, drawing from the level random.
#[must_use]
pub fn int_provider_at(world: &World, position: Vector3<f64>, value: &serde_json::Value) -> i32 {
    let params = block_context(world, position);
    world.with_world_random_generator(|rng| numbers::int(value, &params, rng))
}

/// Vanilla `ContextFloatProvider.getFloat` for a block at `position`, drawing from the level random.
#[must_use]
pub fn float_provider_at(world: &World, position: Vector3<f64>, value: &serde_json::Value) -> f32 {
    let params = block_context(world, position);
    world.with_world_random_generator(|rng| numbers::float(value, &params, rng))
}

fn block_context(world: &World, position: Vector3<f64>) -> LootContextParameters<'_> {
    LootContextParameters {
        world: Some(world),
        position: Some(position),
        world_time: world.get_time_of_day().max(0) as u64,
        ..LootContextParameters::default()
    }
}

#[derive(Default, Clone)]
pub struct LootContextParameters<'a> {
    pub world: Option<&'a World>,
    pub explosion_radius: Option<f32>,
    pub block_state: Option<&'static BlockState>,
    pub killed_by_player: Option<bool>,
    pub luck: f32,
    pub this_entity: Option<&'a dyn EntityBase>,
    pub killer_entity: Option<&'a dyn EntityBase>,
    pub direct_killer_entity: Option<&'a dyn EntityBase>,
    pub position: Option<pumpkin_util::math::vector3::Vector3<f64>>,
    pub world_time: u64,
    pub damage_type: Option<DamageType>,
    pub tool: Option<ItemStack>,
    pub is_raining: Option<bool>,
    pub is_thundering: Option<bool>,
    /// Whether the killed entity was on fire at death time.
    /// Computed from `Entity.fire_ticks > 0`.
    pub is_on_fire: Option<bool>,
    pub direct_attacker_weapon: Option<ItemStack>,
    /// Vanilla `LootContextParams.ENCHANTMENT_LEVEL`: the level of the enchantment whose effect is evaluated
    /// (`enchantment_level` number provider).
    pub enchantment_level: Option<i32>,
    /// Vanilla `LootContextParams.ENCHANTMENT_ACTIVE`: whether a location based effect is already in force
    /// (`enchantment_active_check` condition).
    pub enchantment_active: Option<bool>,
    /// The movement the `minecraft:movement` entity predicate sees (vanilla `Entity.getKnownMovement`); the entity's
    /// own velocity when unset. A player moves by client packets, so its velocity says nothing about its walking.
    pub known_movement: Option<pumpkin_util::math::vector3::Vector3<f64>>,
    /// The `tickCount` the `minecraft:periodic_tick` entity predicate sees; the entity's own when unset (Pumpkin
    /// counts a tick before vanilla does at some call sites).
    pub known_tick_count: Option<i32>,
    /// Components of the broken block's block entity (source of `copy_components`).
    #[expect(clippy::type_complexity, reason = "a shared list of component pairs")]
    pub block_entity_components: Option<
        std::sync::Arc<
            Vec<(
                pumpkin_data::data_component::DataComponent,
                Box<dyn pumpkin_data::data_component_impl::DataComponentImpl>,
            )>,
        >,
    >,
}

fn attacker_enchantment_level(params: &LootContextParameters<'_>, name: &str) -> i32 {
    let enchantment = pumpkin_data::Enchantment::from_name(name);
    let Some(enchantment) = enchantment else {
        return 0;
    };
    let entity_level = params
        .killer_entity
        .or(params.direct_killer_entity)
        .map_or(0, |entity| {
            crate::enchantment::helper::EnchantmentHelper::get_enchantment_level(
                enchantment,
                entity,
            )
        });
    let weapon_level = params
        .direct_attacker_weapon
        .as_ref()
        .filter(|weapon| !weapon.is_empty())
        .map_or(0, |weapon| weapon.get_enchantment_level(enchantment));
    entity_level.max(weapon_level)
}

fn tool_enchantment_level(params: &LootContextParameters<'_>, name: &str) -> i32 {
    pumpkin_data::Enchantment::from_name(name)
        .and_then(|enchantment| {
            params
                .tool
                .as_ref()
                .filter(|tool| !tool.is_empty())
                .map(|tool| tool.get_enchantment_level(enchantment))
        })
        .unwrap_or(0)
}

fn direct_attacker_weapon_has_enchantment(params: &LootContextParameters, tag: &str) -> bool {
    params
        .direct_attacker_weapon
        .as_ref()
        .and_then(|weapon| weapon.get_data_component::<EnchantmentsImpl>())
        .is_some_and(|enchantments| {
            enchantments
                .enchantment
                .iter()
                .any(|(enchantment, _)| enchantment.is_tagged_with(tag) == Some(true))
        })
}

fn smelt(item: &'static Item, count: i32) -> (&'static Item, i32) {
    let result = find_cooking_recipe(item, CookingRecipeKind::Smelting).and_then(|recipe| {
        let id = recipe
            .result
            .id
            .strip_prefix("minecraft:")
            .unwrap_or(recipe.result.id);
        Item::from_registry_key(id).map(|item| (item, recipe.result.count))
    });
    let Some((result, multiplier)) = result else {
        tracing::warn!(
            "Couldn't smelt {} because there is no smelting recipe",
            item.registry_key
        );
        return (item, count);
    };
    (result, count.saturating_mul(i32::from(multiplier)))
}

fn weather_matches(
    params: &LootContextParameters<'_>,
    raining: Option<bool>,
    thundering: Option<bool>,
) -> bool {
    raining.is_none_or(|value| {
        params
            .is_raining
            .or_else(|| params.world.map(World::is_raining))
            .unwrap_or(false)
            == value
    }) && thundering.is_none_or(|value| {
        params
            .is_thundering
            .or_else(|| params.world.map(World::is_thundering))
            .unwrap_or(false)
            == value
    })
}

fn check_dynamic_condition(
    cond: &DynamicLootCondition,
    has_silk_touch: bool,
    has_shears: bool,
    params: &LootContextParameters,
    rng: &mut RandomGenerator,
) -> bool {
    match cond {
        DynamicLootCondition::None => true,
        DynamicLootCondition::Never => false,
        DynamicLootCondition::LocationCheck { offset, predicate } => {
            predicates::matches_location(*offset, predicate, params)
        }
        DynamicLootCondition::MatchBlock(predicate) => predicates::matches_block(predicate, params),
        DynamicLootCondition::MatchTool(predicate) => predicates::matches_tool(predicate, params),
        DynamicLootCondition::WeatherCheck {
            raining,
            thundering,
        } => weather_matches(params, *raining, *thundering),
        DynamicLootCondition::EntityProperties { target, predicate } => {
            predicates::matches_entity(*target, predicate, params)
        }
        DynamicLootCondition::DamageSourceTag { tag, expected } => params
            .damage_type
            .is_some_and(|damage| damage.is_tagged_with(tag) == Some(*expected)),
        DynamicLootCondition::SilkTouch => has_silk_touch,
        DynamicLootCondition::NoSilkTouch => !has_silk_touch,
        DynamicLootCondition::Shears => has_shears,
        DynamicLootCondition::SilkTouchOrShears => has_silk_touch || has_shears,
        DynamicLootCondition::NoSilkTouchOrShears => !has_silk_touch && !has_shears,
        DynamicLootCondition::KilledByPlayer => params.killed_by_player.unwrap_or(false),
        DynamicLootCondition::SurvivesExplosion => params
            .explosion_radius
            .is_none_or(|radius| radius <= 1.0 || rng.next_f32() <= 1.0 / radius),
        DynamicLootCondition::RandomChance { chance } => rng.next_f32() < *chance,
        DynamicLootCondition::RandomChanceWithEnchantedBonus {
            enchantment,
            unenchanted_chance,
            enchanted_chance_base,
            enchanted_chance_per_level_above_first,
        } => {
            let level = attacker_enchantment_level(params, enchantment);
            let chance = if level > 0 {
                enchanted_chance_base + enchanted_chance_per_level_above_first * (level - 1) as f32
            } else {
                *unenchanted_chance
            };
            rng.next_f32() < chance
        }
        DynamicLootCondition::RandomChanceWithLooting {
            chance,
            looting_multiplier,
        } => {
            let level = attacker_enchantment_level(params, "minecraft:looting");
            let chance = *chance + (level as f32) * (*looting_multiplier);
            rng.next_f32() < chance
        }
        DynamicLootCondition::TableBonus {
            enchantment,
            chances,
        } => {
            let index = (tool_enchantment_level(params, enchantment).max(0) as usize)
                .min(chances.len().saturating_sub(1));
            chances
                .get(index)
                .is_some_and(|chance| rng.next_f32() < *chance)
        }
        DynamicLootCondition::AllOf(conditions) => conditions
            .iter()
            .all(|c| check_dynamic_condition(c, has_silk_touch, has_shears, params, rng)),
        DynamicLootCondition::AnyOf(conditions) => conditions
            .iter()
            .any(|c| check_dynamic_condition(c, has_silk_touch, has_shears, params, rng)),
        DynamicLootCondition::Inverted(cond) => {
            !check_dynamic_condition(cond, has_silk_touch, has_shears, params, rng)
        }
        DynamicLootCondition::EntityOnFire => params.is_on_fire.unwrap_or_else(|| {
            params
                .this_entity
                .is_some_and(|entity| entity.get_entity().is_on_fire())
        }),
        DynamicLootCondition::DirectAttackerWeaponEnchantment(tag) => {
            direct_attacker_weapon_has_enchantment(params, tag)
        }
        DynamicLootCondition::DamageSourceProperties(predicate) => {
            predicates::matches_damage_source(predicate, params)
        }
        DynamicLootCondition::TimeCheck { value, period } => {
            predicates::matches_time(value, *period, params)
        }
        DynamicLootCondition::ValueCheck { value, range } => {
            predicates::matches_value(*value, range, params, rng)
        }
        DynamicLootCondition::Reference(name) => evaluate_predicate_with_random(name, params, rng),
        DynamicLootCondition::Other(condition) => numbers::matches_other(condition, params, rng),
    }
}

/// Evaluates a single loot condition outside of a loot table (26.4 sulfur cube location effects).
pub(crate) fn test_loot_condition(
    condition: LootCondition,
    params: &LootContextParameters<'_>,
) -> bool {
    let mut rng = RandomGenerator::Legacy(LegacyRand::from_seed(get_seed()));
    check_condition(condition, false, false, params, &mut rng)
}

fn check_condition(
    cond: LootCondition,
    has_silk_touch: bool,
    has_shears: bool,
    params: &LootContextParameters,
    rng: &mut RandomGenerator,
) -> bool {
    match cond {
        LootCondition::None => true,
        LootCondition::Never => false,
        LootCondition::LocationCheck { offset, predicate } => {
            predicates::matches_location(offset, predicate, params)
        }
        LootCondition::MatchBlock(predicate) => predicates::matches_block(predicate, params),
        LootCondition::MatchTool(predicate) => predicates::matches_tool(predicate, params),
        LootCondition::WeatherCheck {
            raining,
            thundering,
        } => weather_matches(params, raining, thundering),
        LootCondition::EntityProperties { target, predicate } => {
            predicates::matches_entity(target, predicate, params)
        }
        LootCondition::DamageSourceTag { tag, expected } => params
            .damage_type
            .is_some_and(|damage| damage.is_tagged_with(tag) == Some(expected)),
        LootCondition::Inverted(condition) => {
            !check_condition(*condition, has_silk_touch, has_shears, params, rng)
        }
        LootCondition::SilkTouch => has_silk_touch,
        LootCondition::NoSilkTouch => !has_silk_touch,
        LootCondition::Shears => has_shears,
        LootCondition::SilkTouchOrShears => has_silk_touch || has_shears,
        LootCondition::NoSilkTouchOrShears => !has_silk_touch && !has_shears,
        LootCondition::KilledByPlayer => params.killed_by_player.unwrap_or(false),
        LootCondition::SurvivesExplosion => params
            .explosion_radius
            .is_none_or(|radius| radius <= 1.0 || rng.next_f32() <= 1.0 / radius),
        LootCondition::RandomChance { chance } => rng.next_f32() < chance,
        LootCondition::RandomChanceWithEnchantedBonus {
            enchantment,
            unenchanted_chance,
            enchanted_chance_base,
            enchanted_chance_per_level_above_first,
        } => {
            let level = attacker_enchantment_level(params, enchantment);
            let chance = if level > 0 {
                enchanted_chance_base + enchanted_chance_per_level_above_first * (level - 1) as f32
            } else {
                unenchanted_chance
            };
            rng.next_f32() < chance
        }
        LootCondition::RandomChanceWithLooting {
            chance,
            looting_multiplier,
        } => {
            let level = attacker_enchantment_level(params, "minecraft:looting");
            let chance = chance + (level as f32) * looting_multiplier;
            rng.next_f32() < chance
        }
        LootCondition::TableBonus {
            enchantment,
            chances,
        } => {
            let index = (tool_enchantment_level(params, enchantment).max(0) as usize)
                .min(chances.len().saturating_sub(1));
            chances
                .get(index)
                .is_some_and(|chance| rng.next_f32() < *chance)
        }
        LootCondition::AllOf(conditions) => conditions
            .iter()
            .all(|c| check_condition(*c, has_silk_touch, has_shears, params, rng)),
        LootCondition::AnyOf(conditions) => conditions
            .iter()
            .any(|c| check_condition(*c, has_silk_touch, has_shears, params, rng)),
        LootCondition::EntityOnFire => params.is_on_fire.unwrap_or_else(|| {
            params
                .this_entity
                .is_some_and(|entity| entity.get_entity().is_on_fire())
        }),
        LootCondition::DirectAttackerWeaponEnchantment(tag) => {
            direct_attacker_weapon_has_enchantment(params, tag)
        }
        LootCondition::DamageSourceProperties(predicate) => {
            predicates::matches_damage_source(predicate, params)
        }
        LootCondition::TimeCheck { value, period } => {
            predicates::matches_time(value, period, params)
        }
        LootCondition::ValueCheck { value, range } => {
            predicates::matches_value(value, range, params, rng)
        }
        LootCondition::Reference(name) => evaluate_predicate_with_random(name, params, rng),
    }
}

fn apply_bonus_formula(
    base_count: i32,
    bonus: LootBonusFormula,
    fortune_level: i32,
    rng: &mut RandomGenerator,
) -> i32 {
    match bonus {
        LootBonusFormula::OreDrops => {
            if fortune_level > 0 {
                let bonus = (rng.next_bounded_i32(fortune_level + 2) - 1).max(0);
                base_count * (bonus + 1)
            } else {
                base_count
            }
        }
        LootBonusFormula::UniformBonusCount(bonus_multiplier) => {
            let bound = fortune_level
                .saturating_mul(bonus_multiplier)
                .saturating_add(1);
            if bound > 0 {
                base_count.saturating_add(rng.next_bounded_i32(bound))
            } else {
                base_count
            }
        }
        LootBonusFormula::BinomialWithBonusCount { extra, probability } => {
            let n = fortune_level + extra;
            let mut bonus_count = 0;
            for _ in 0..n {
                if rng.next_f32() < probability {
                    bonus_count += 1;
                }
            }
            base_count + bonus_count
        }
    }
}

/// Id of a built-in (generated) loot table, which is also its `random_sequence`.
fn static_table_id(table: &LootTable) -> Option<&'static str> {
    static IDS: std::sync::LazyLock<std::collections::HashMap<usize, &'static str>> =
        std::sync::LazyLock::new(|| {
            pumpkin_data::loot_table::loot_table_ids()
                .filter_map(|id| {
                    pumpkin_data::loot_table::get_loot_table(id)
                        .map(|table| (std::ptr::from_ref(table) as usize, id))
                })
                .collect()
        });
    IDS.get(&(std::ptr::from_ref(table) as usize)).copied()
}

/// Vanilla `LootContext.Builder.withOptionalRandomSeed(seed).create(randomSequence)`: a non-zero `seed` gives a
/// `LegacyRandomSource(seed)`; otherwise the server's random sequence of the table when it has one, else the level's
/// random (`Level.random`). Without a world, an entropy-seeded stream stands in for the level random.
fn with_loot_random<R>(
    random_sequence: Option<&str>,
    seed: i64,
    params: &LootContextParameters<'_>,
    f: impl FnOnce(&mut RandomGenerator) -> R,
) -> R {
    if seed != 0 {
        return f(&mut RandomGenerator::Legacy(LegacyRand::from_seed(
            seed as u64,
        )));
    }
    let Some(world) = params.world else {
        return f(&mut RandomGenerator::Legacy(LegacyRand::from_seed(
            get_seed(),
        )));
    };
    if let Some(sequence) = random_sequence
        && let Some(server) = world.server.upgrade()
    {
        let world_seed = server.level_info.load().world_gen_settings.seed;
        let mut sequences = server
            .random_sequences
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        return sequences.with_sequence(sequence, world_seed, f);
    }
    world.with_world_random_generator(f)
}

/// Generates with `rng` (moved in and back out of the generator).
fn generate_with(
    table: generation::Table<'_>,
    rng: &mut RandomGenerator,
    params: &LootContextParameters<'_>,
) -> Vec<ItemStack> {
    generate_with_empty(table, rng, params, false)
}

fn generate_with_empty(
    table: generation::Table<'_>,
    rng: &mut RandomGenerator,
    params: &LootContextParameters<'_>,
    keep_empty: bool,
) -> Vec<ItemStack> {
    let taken = std::mem::replace(rng, RandomGenerator::Legacy(LegacyRand::from_seed(0)));
    let (items, back) = generation::generate(table, taken, params, keep_empty);
    *rng = back;
    items
}

fn generate_seeded(
    table: generation::Table<'_>,
    seed: i64,
    params: &LootContextParameters<'_>,
) -> Vec<ItemStack> {
    with_loot_random(table.random_sequence(), seed, params, |rng| {
        generate_with(table, rng, params)
    })
}

/// `seed` follows vanilla `LootTable.getRandomItems(params, seed)`: 0 means no explicit seed (see [`with_loot_random`]).
#[must_use]
pub fn generate_loot(table: &LootTable, seed: i64) -> Vec<ItemStack> {
    generate_loot_with_context(table, seed, &LootContextParameters::default())
}
#[must_use]
pub fn generate_loot_with_context(
    table: &LootTable,
    seed: i64,
    params: &LootContextParameters<'_>,
) -> Vec<ItemStack> {
    generate_seeded(generation::Table::Static(table), seed, params)
}

/// Applies a data-driven item modifier to an existing stack with loot context (vanilla `/item modify`: the level random
/// when `seed` is 0).
#[must_use]
pub fn apply_dynamic_item_modifier(
    stack: ItemStack,
    functions: &[DynamicLootFunction],
    seed: i64,
    params: &LootContextParameters<'_>,
) -> ItemStack {
    with_loot_random(None, seed, params, |rng| {
        let taken = std::mem::replace(rng, RandomGenerator::Legacy(LegacyRand::from_seed(0)));
        let (stack, back) =
            generation::apply_dynamic_item_modifier(stack, functions, taken, params);
        *rng = back;
        stack
    })
}

pub use generate_loot as generate_chest_loot;
#[must_use]
pub fn generate_dynamic_loot(table: &DynamicLootTable, seed: i64) -> Vec<ItemStack> {
    generate_dynamic_loot_with_context(table, seed, &LootContextParameters::default())
}
#[must_use]
pub fn generate_dynamic_loot_with_context(
    table: &DynamicLootTable,
    seed: i64,
    params: &LootContextParameters<'_>,
) -> Vec<ItemStack> {
    generate_seeded(generation::Table::Dynamic(table), seed, params)
}

/// A handle to either a compile-time static loot table or a datapack dynamic loot table.
#[derive(Clone, Debug)]
pub enum LootTableHandle {
    Static(&'static LootTable),
    Dynamic(std::sync::Arc<DynamicLootTable>),
}

impl From<&'static LootTable> for LootTableHandle {
    fn from(t: &'static LootTable) -> Self {
        Self::Static(t)
    }
}

impl From<std::sync::Arc<DynamicLootTable>> for LootTableHandle {
    fn from(t: std::sync::Arc<DynamicLootTable>) -> Self {
        Self::Dynamic(t)
    }
}

impl LootTableHandle {
    #[must_use]
    pub fn generate_loot(&self, seed: i64) -> Vec<ItemStack> {
        self.generate_loot_with_context(seed, &LootContextParameters::default())
    }

    #[must_use]
    pub fn generate_loot_with_context(
        &self,
        seed: i64,
        params: &LootContextParameters,
    ) -> Vec<ItemStack> {
        generate_loot_from_handle(self, seed, params)
    }
}

thread_local! {
    static ACTIVE_PREDICATES: std::cell::RefCell<std::collections::HashSet<String>> =
        std::cell::RefCell::new(std::collections::HashSet::new());
}

struct PredicateGuard(String);

impl Drop for PredicateGuard {
    fn drop(&mut self) {
        ACTIVE_PREDICATES.with(|set| {
            set.borrow_mut().remove(&self.0);
        });
    }
}

/// Vanilla predicate check with a fresh `LootContext` (`/execute if predicate`, selector `predicate=`): draws from the
/// level random.
#[must_use]
pub fn evaluate_predicate(predicate_name: &str, params: &LootContextParameters<'_>) -> bool {
    with_loot_random(None, 0, params, |rng| {
        evaluate_predicate_with_random(predicate_name, params, rng)
    })
}

/// A predicate reference evaluated inside a loot context (draws from the context's random).
fn evaluate_predicate_with_random(
    predicate_name: &str,
    params: &LootContextParameters<'_>,
    rng: &mut RandomGenerator,
) -> bool {
    let full_key = if predicate_name.contains(':') {
        predicate_name.to_string()
    } else {
        format!("minecraft:{predicate_name}")
    };
    let inserted = ACTIVE_PREDICATES.with(|set| set.borrow_mut().insert(full_key.clone()));
    if !inserted {
        tracing::warn!("Recursive loot predicate evaluation detected for '{full_key}'");
        return false;
    }
    let _guard = PredicateGuard(full_key.clone());

    if let Some(world) = params.world
        && let Some(server) = world.server.upgrade()
        && let Some(val) = server
            .datapack_manager
            .get_predicate(&full_key)
            .or_else(|| server.datapack_manager.get_predicate(predicate_name))
    {
        return evaluate_predicate_value_with_random(&val, params, rng);
    }
    pumpkin_data::loot_table::get_loot_predicate(&full_key)
        .or_else(|| pumpkin_data::loot_table::get_loot_predicate(predicate_name))
        .is_some_and(|val| evaluate_predicate_value_with_random(val, params, rng))
}

/// Evaluates an inline predicate with a fresh context (level random).
#[must_use]
pub fn evaluate_predicate_value(
    value: &serde_json::Value,
    params: &LootContextParameters<'_>,
) -> bool {
    with_loot_random(None, 0, params, |rng| {
        evaluate_predicate_value_with_random(value, params, rng)
    })
}

/// Score of the context's `this` entity (or a fixed holder name) on an objective.
fn context_score(
    params: &LootContextParameters<'_>,
    target: Option<&serde_json::Value>,
    objective: &str,
) -> Option<i32> {
    let holder = match target {
        None => params.this_entity?.get_scoreboard_name(),
        Some(serde_json::Value::String(name)) => match name.as_str() {
            "this" => params.this_entity?.get_scoreboard_name(),
            "attacker" | "killer" => params.killer_entity?.get_scoreboard_name(),
            "direct_attacker" | "direct_killer" => {
                params.direct_killer_entity?.get_scoreboard_name()
            }
            other => other.to_owned(),
        },
        Some(other) => other
            .get("name")
            .and_then(serde_json::Value::as_str)?
            .to_owned(),
    };
    let scoreboard = params
        .world?
        .scoreboard
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    scoreboard.get_score_value(&holder, objective)
}

/// An integer range (`5`, `{min, max}`) matching `actual`.
fn int_range_matches(actual: i64, range: &serde_json::Value) -> bool {
    range.as_i64().map_or_else(
        || {
            range.as_object().is_some_and(|bounds| {
                bounds
                    .get("min")
                    .and_then(serde_json::Value::as_i64)
                    .is_none_or(|min| actual >= min)
                    && bounds
                        .get("max")
                        .and_then(serde_json::Value::as_i64)
                        .is_none_or(|max| actual <= max)
            })
        },
        |exact| actual == exact,
    )
}

/// `entity_scores` and `int_value_check` (score / constant providers): the conditions that read the scoreboard.
fn scoreboard_predicate(
    value: &serde_json::Value,
    params: &LootContextParameters<'_>,
) -> Option<bool> {
    let kind = value.get("type")?.as_str()?;
    match kind.strip_prefix("minecraft:").unwrap_or(kind) {
        "entity_scores" => {
            let scores = value.get("scores")?.as_object()?;
            Some(scores.iter().all(|(objective, range)| {
                context_score(params, value.get("entity"), objective)
                    .is_some_and(|score| int_range_matches(i64::from(score), range))
            }))
        }
        "int_value_check" => {
            let provider = value.get("value")?;
            let actual = if let Some(number) = provider.as_f64() {
                number as i64
            } else {
                let provider_kind = provider.get("type").and_then(serde_json::Value::as_str)?;
                match provider_kind
                    .strip_prefix("minecraft:")
                    .unwrap_or(provider_kind)
                {
                    "constant" => provider.get("value")?.as_f64()? as i64,
                    "score" => {
                        let score = i64::from(
                            context_score(
                                params,
                                provider.get("target"),
                                provider.get("score")?.as_str()?,
                            )
                            .unwrap_or(0),
                        );
                        let scale = provider
                            .get("scale")
                            .and_then(serde_json::Value::as_f64)
                            .unwrap_or(1.0);
                        (score as f64 * scale) as i64
                    }
                    _ => return None,
                }
            };
            Some(
                value
                    .get("test")
                    .or_else(|| value.get("range"))
                    .is_some_and(|range| int_range_matches(actual, range)),
            )
        }
        _ => None,
    }
}

fn evaluate_predicate_value_with_random(
    value: &serde_json::Value,
    params: &LootContextParameters<'_>,
    rng: &mut RandomGenerator,
) -> bool {
    // composites and references are evaluated term by term so every leaf (scoreboard ones included) goes the same way
    if let Some(name) = value.as_str() {
        return evaluate_predicate_with_random(name, params, rng);
    }
    if let Some(terms) = value.as_array() {
        return terms
            .iter()
            .all(|term| evaluate_predicate_value_with_random(term, params, rng));
    }
    if let Some(kind) = value.get("type").and_then(serde_json::Value::as_str) {
        let terms = || value.get("terms").and_then(serde_json::Value::as_array);
        match kind.strip_prefix("minecraft:").unwrap_or(kind) {
            "all_of" => {
                return terms().is_some_and(|terms| {
                    terms
                        .iter()
                        .all(|term| evaluate_predicate_value_with_random(term, params, rng))
                });
            }
            "any_of" => {
                return terms().is_some_and(|terms| {
                    terms
                        .iter()
                        .any(|term| evaluate_predicate_value_with_random(term, params, rng))
                });
            }
            "inverted" => {
                return value
                    .get("term")
                    .is_some_and(|term| !evaluate_predicate_value_with_random(term, params, rng));
            }
            "reference" => {
                return value
                    .get("name")
                    .and_then(serde_json::Value::as_str)
                    .is_some_and(|name| evaluate_predicate_with_random(name, params, rng));
            }
            _ => {}
        }
    }
    if let Some(result) = scoreboard_predicate(value, params) {
        return result;
    }
    pumpkin_util::loot_table::parser::parse_condition_with_predicates(value, &|name| {
        pumpkin_data::loot_table::get_loot_predicate(name).cloned()
    })
    .map_or_else(
        || {
            if value.is_object() && params.this_entity.is_some() {
                predicates::matches_entity(LootEntityTarget::This, value, params)
            } else {
                false
            }
        },
        |cond| {
            let has_silk_touch = params.tool.as_ref().is_some_and(|tool| {
                tool.get_enchantment_level(&pumpkin_data::Enchantment::SILK_TOUCH) > 0
            });
            let has_shears = params
                .tool
                .as_ref()
                .is_some_and(|tool| tool.item.id == pumpkin_data::item::Item::SHEARS.id);
            check_dynamic_condition(&cond, has_silk_touch, has_shears, params, rng)
        },
    )
}

#[must_use]
pub fn get_loot_table(key: &str) -> Option<LootTableHandle> {
    let full_key = if key.contains(':') {
        key.to_string()
    } else {
        format!("minecraft:{key}")
    };
    pumpkin_data::loot_table::get_loot_table(key)
        .or_else(|| pumpkin_data::loot_table::get_loot_table(&full_key))
        .map(LootTableHandle::Static)
}

impl LootTableHandle {
    fn table(&self) -> generation::Table<'_> {
        match self {
            Self::Static(table) => generation::Table::Static(table),
            Self::Dynamic(table) => generation::Table::Dynamic(table),
        }
    }

    /// The table's `random_sequence` (vanilla `LootTable.getRandomSequence`).
    #[must_use]
    pub fn random_sequence(&self) -> Option<&str> {
        self.table().random_sequence()
    }
}

/// Vanilla `LootTable.getRandomItems(params, seed)` (`seed` 0: random sequence of the table or level random).
#[must_use]
pub fn generate_loot_from_handle(
    handle: &LootTableHandle,
    seed: i64,
    params: &LootContextParameters,
) -> Vec<ItemStack> {
    generate_seeded(handle.table(), seed, params)
}

/// [`generate_loot_from_handle`] that keeps stacks whose count dropped to 0 as empty stacks (vanilla block drops:
/// `Block.popResource` draws the spawn offsets before it skips an empty stack).
#[must_use]
pub fn generate_loot_from_handle_with_empty(
    handle: &LootTableHandle,
    seed: i64,
    params: &LootContextParameters,
) -> Vec<ItemStack> {
    let table = handle.table();
    with_loot_random(table.random_sequence(), seed, params, |rng| {
        generate_with_empty(table, rng, params, true)
    })
}

/// Vanilla `LootTable.getRandomItems(params, random)`: generates with the given stream, which advances.
#[must_use]
pub fn generate_loot_from_handle_with_random(
    handle: &LootTableHandle,
    rng: &mut RandomGenerator,
    params: &LootContextParameters,
) -> Vec<ItemStack> {
    generate_with(handle.table(), rng, params)
}

fn place_items_in_chest(
    inventory: &std::sync::Arc<dyn pumpkin_inventory::Inventory>,
    mut items_to_place: Vec<ItemStack>,
    rng: &mut RandomGenerator,
) {
    if items_to_place.is_empty() {
        return;
    }

    let inv_size = inventory.size();

    let mut available_slots: Vec<usize> = (0..inv_size)
        .filter(|&slot| inventory.get_stack(slot).is_empty())
        .collect();

    for i in (1..available_slots.len()).rev() {
        let j = rng.next_bounded_i32((i + 1) as i32) as usize;
        available_slots.swap(i, j);
    }

    shuffle_and_split_items(&mut items_to_place, available_slots.len(), rng);

    for item in items_to_place {
        let Some(slot) = available_slots.pop() else {
            tracing::warn!("Tried to over-fill a container");
            return;
        };
        inventory.set_stack(slot, item);
    }
}

/// Vanilla `LootTable.fill(container, params, seed)`: generation and the slot shuffle/split draw from one stream.
pub fn fill_chest_inventory_handle(
    inventory: &std::sync::Arc<dyn pumpkin_inventory::Inventory>,
    handle: &LootTableHandle,
    seed: i64,
    params: &LootContextParameters<'_>,
) {
    with_loot_random(handle.random_sequence(), seed, params, |rng| {
        fill_chest_inventory_with_random(inventory, handle, rng, params);
    });
}

/// [`fill_chest_inventory_handle`] with an explicit stream.
pub fn fill_chest_inventory_with_random(
    inventory: &std::sync::Arc<dyn pumpkin_inventory::Inventory>,
    handle: &LootTableHandle,
    rng: &mut RandomGenerator,
    params: &LootContextParameters<'_>,
) {
    let items_to_place = generate_with(handle.table(), rng, params);
    place_items_in_chest(inventory, items_to_place, rng);
}

pub fn fill_chest_inventory(
    inventory: &std::sync::Arc<dyn pumpkin_inventory::Inventory>,
    table: &'static LootTable,
    seed: i64,
) {
    fill_chest_inventory_handle(
        inventory,
        &LootTableHandle::Static(table),
        seed,
        &LootContextParameters::default(),
    );
}

fn shuffle_and_split_items(
    result: &mut Vec<ItemStack>,
    available_slots: usize,
    rng: &mut RandomGenerator,
) {
    // `iterator.remove()` keeps the order of the remaining stacks.
    let mut splittable: Vec<ItemStack> = Vec::new();
    let mut kept = Vec::with_capacity(result.len());
    for stack in result.drain(..) {
        if stack.is_empty() {
            continue;
        }
        if stack.item_count > 1 {
            splittable.push(stack);
        } else {
            kept.push(stack);
        }
    }
    *result = kept;

    while available_slots > result.len() + splittable.len() && !splittable.is_empty() {
        // `Mth.nextInt(random, min, max)` returns `min` without drawing when `min >= max`.
        let idx = if splittable.len() > 1 {
            rng.next_bounded_i32(splittable.len() as i32) as usize
        } else {
            0
        };
        let mut stack = splittable.remove(idx);

        let count = stack.item_count as i32;
        let split_off = if count / 2 > 1 {
            1 + rng.next_bounded_i32(count / 2)
        } else {
            1
        };
        stack.item_count = (count - split_off) as u8;
        let mut copy = stack.clone();
        copy.item_count = split_off as u8;

        if stack.item_count > 1 && rng.next_bool() {
            splittable.push(stack);
        } else {
            result.push(stack);
        }
        if copy.item_count > 1 && rng.next_bool() {
            splittable.push(copy);
        } else {
            result.push(copy);
        }
    }

    result.extend(splittable);

    let n = result.len();
    for i in (1..n).rev() {
        let j = rng.next_bounded_i32((i + 1) as i32) as usize;
        result.swap(i, j);
    }
}

/// Vanilla `ItemPredicate.test` for a JSON predicate (container locks).
#[must_use]
/// A `DamageSourcePredicate` against the damage type and the attacker entities of `params`.
pub fn damage_source_matches(
    predicate: &serde_json::Value,
    params: &LootContextParameters<'_>,
) -> bool {
    predicates::matches_damage_source(predicate, params)
}

#[must_use]
pub fn item_predicate_matches(stack: &ItemStack, predicate: &serde_json::Value) -> bool {
    predicates::item_matches(stack, predicate)
}

/// Whether vanilla's `ItemPredicate` codec accepts the predicate.
#[must_use]
pub fn item_predicate_is_valid(predicate: &serde_json::Value) -> bool {
    predicates::item_predicate_valid(predicate)
}

pub(crate) fn add_stew_effect(
    stack: &mut ItemStack,
    effect: &pumpkin_data::effect::StatusEffect,
    duration: i32,
) {
    use pumpkin_data::data_component_impl::{SuspiciousStewEffect, SuspiciousStewEffectsImpl};
    let duration = if effect.instantaneous {
        duration
    } else {
        duration * 20
    };
    if let Some(effects) = stack.get_data_component_mut::<SuspiciousStewEffectsImpl>() {
        effects.effects.to_mut().push(SuspiciousStewEffect {
            effect: effect.minecraft_name.into(),
            duration,
        });
    }
}

#[cfg(test)]
mod tests;
