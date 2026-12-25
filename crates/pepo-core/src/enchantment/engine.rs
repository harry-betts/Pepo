//! The enchantment effect engine (D105): vanilla `Enchantment` / `EnchantmentHelper` over the effect components of the
//! enchantment definitions.
//!
//! The definitions of the built-in enchantments come from the compiled-in registry (the NBT the
//! client receives), a data pack's definition of the same id replaces them, and a pack's enchantment with a new id adds one;
//! all of them are read once per data pack load into typed, leaked effect lists (`parse::compile`), so a hit only walks the
//! lists of the enchantments that are really on the items, and the `requirements` of an effect (a loot predicate) are
//! evaluated by the loot predicate evaluator in the context vanilla gives that effect kind (`damageContext`, `itemContext`,
//! `entityContext`, `locationContext`, `blockHitContext`).

use std::sync::{Arc, LazyLock, RwLock};

use pepo_data::Enchantment;
use pepo_data::damage::DamageType;
use pepo_data::data_component_impl::{EnchantmentsImpl, EquipmentSlot};
use pepo_data::enchantment::{
    EnchantmentAttributeEffect, EnchantmentEntityEffect, EnchantmentTarget,
};
use pepo_data::item_stack::ItemStack;
use pepo_data::sound::Sound;
use pepo_data::tag::Taggable as _;
use pepo_nbt::compound::NbtCompound;
use pepo_util::math::vector3::Vector3;
use pepo_util::random::{RandomGenerator, get_seed, xoroshiro128::Xoroshiro};
use serde_json::Value;

use crate::enchantment::effects::EnchantmentEntityEffectExt;
use crate::entity::EntityBase;
use crate::entity::living::attribute_modifier_slot_matches;
use crate::world::World;
use crate::world::loot::{LootContextParameters, evaluate_predicate_value};

pub use pepo_data::value_effect::ValueEffect;

fn new_random() -> RandomGenerator {
    RandomGenerator::Xoroshiro(Xoroshiro::from_seed(get_seed()))
}

/// The `requirements` of an effect, compiled once at load.
///
/// The shapes nearly every vanilla definition uses (the damage source's tags, the type of the victim / attacker) are checked directly; anything else goes through the loot predicate evaluator with the JSON (`evaluate_predicate_value`).
///
#[derive(Debug, Clone)]
pub enum Req {
    Always,
    /// `damage_source_properties` with only `tags`: `(tag, expected)`.
    DamageTags(Vec<(String, bool)>),
    /// `entity_properties` with only `minecraft:entity_type` (an id or a `#tag`).
    EntityType {
        target: pepo_util::loot_table::LootEntityTarget,
        name: String,
    },
    Json(Value),
}

impl Req {
    #[must_use]
    pub fn compile(requirements: Option<&Value>) -> Self {
        use pepo_util::loot_table::LootEntityTarget as Target;
        let Some(value) = requirements else {
            return Self::Always;
        };
        let kind = value
            .get("type")
            .and_then(Value::as_str)
            .map(|k| k.strip_prefix("minecraft:").unwrap_or(k));
        match kind {
            Some("damage_source_properties") => {
                if let Some(predicate) = value.get("predicate").and_then(Value::as_object)
                    && predicate.len() == 1
                    && let Some(tags) = predicate.get("tags").and_then(Value::as_array)
                {
                    let parsed: Option<Vec<(String, bool)>> = tags
                        .iter()
                        .map(|tag| {
                            Some((
                                tag.get("id")?.as_str()?.trim_start_matches('#').to_owned(),
                                tag.get("expected").and_then(Value::as_bool).unwrap_or(true),
                            ))
                        })
                        .collect();
                    if let Some(parsed) = parsed {
                        return Self::DamageTags(parsed);
                    }
                }
            }
            Some("entity_properties") => {
                let target = match value.get("entity").and_then(Value::as_str) {
                    Some("this") => Some(Target::This),
                    Some("attacker") => Some(Target::Attacker),
                    Some("direct_attacker") => Some(Target::DirectAttacker),
                    _ => None,
                };
                if let Some(target) = target
                    && let Some(predicate) = value.get("predicate").and_then(Value::as_object)
                    && predicate.len() == 1
                    && let Some(name) = predicate
                        .get("minecraft:entity_type")
                        .and_then(Value::as_str)
                {
                    return Self::EntityType {
                        target,
                        name: name.to_owned(),
                    };
                }
            }
            _ => {}
        }
        Self::Json(value.clone())
    }

    #[inline]
    #[must_use]
    pub fn matches(&self, params: &LootContextParameters<'_>) -> bool {
        use pepo_util::loot_table::LootEntityTarget as Target;
        match self {
            Self::Always => true,
            Self::DamageTags(tags) => tags.iter().all(|(tag, expected)| {
                params
                    .damage_type
                    .is_some_and(|damage_type| damage_type.is_tagged_with(tag) == Some(*expected))
            }),
            Self::EntityType { target, name } => {
                let entity = match target {
                    Target::This => params.this_entity,
                    Target::Attacker => params.killer_entity,
                    Target::DirectAttacker => params.direct_killer_entity,
                };
                entity.is_some_and(|entity| {
                    let kind = entity.get_entity().entity_type;
                    name.strip_prefix('#').map_or_else(
                        || kind.resource_name == name.strip_prefix("minecraft:").unwrap_or(name),
                        |tag| kind.is_tagged_with(tag) == Some(true),
                    )
                })
            }
            Self::Json(value) => evaluate_predicate_value(value, params),
        }
    }
}

/// Vanilla `ConditionalEffect`: an effect and the loot predicate (`requirements`) that has to hold for it.
#[derive(Debug, Clone)]
pub struct Cond<T> {
    pub requirements: Option<Value>,
    compiled: Req,
    pub effect: T,
}

impl<T> Cond<T> {
    #[must_use]
    pub fn new(requirements: Option<Value>, effect: T) -> Self {
        let compiled = Req::compile(requirements.as_ref());
        Self {
            requirements,
            compiled,
            effect,
        }
    }

    #[inline]
    #[must_use]
    pub fn matches(&self, params: &LootContextParameters<'_>) -> bool {
        self.compiled.matches(params)
    }
}

/// Vanilla `TargetedConditionalEffect`.
#[derive(Debug, Clone)]
pub struct Targeted<T> {
    pub enchanted: Option<EnchantmentTarget>,
    pub affected: Option<EnchantmentTarget>,
    pub cond: Cond<T>,
}

/// The effect components of one enchantment (vanilla `Enchantment.effects()`).
#[derive(Debug, Default, Clone)]
pub struct Compiled {
    pub damage_protection: Vec<Cond<ValueEffect>>,
    pub damage_immunity: Vec<Cond<()>>,
    pub damage: Vec<Cond<ValueEffect>>,
    pub smash_damage_per_fallen_block: Vec<Cond<ValueEffect>>,
    pub knockback: Vec<Cond<ValueEffect>>,
    pub armor_effectiveness: Vec<Cond<ValueEffect>>,
    pub post_attack: Vec<Targeted<EnchantmentEntityEffect>>,
    pub post_piercing_attack: Vec<Cond<EnchantmentEntityEffect>>,
    pub hit_block: Vec<Cond<EnchantmentEntityEffect>>,
    pub item_damage: Vec<Cond<ValueEffect>>,
    pub equipment_drops: Vec<Targeted<ValueEffect>>,
    pub location_changed: Vec<Cond<EnchantmentEntityEffect>>,
    pub tick: Vec<Cond<EnchantmentEntityEffect>>,
    pub ammo_use: Vec<Cond<ValueEffect>>,
    pub projectile_piercing: Vec<Cond<ValueEffect>>,
    pub projectile_spawned: Vec<Cond<EnchantmentEntityEffect>>,
    pub projectile_spread: Vec<Cond<ValueEffect>>,
    pub projectile_count: Vec<Cond<ValueEffect>>,
    pub trident_return_acceleration: Vec<Cond<ValueEffect>>,
    pub fishing_time_reduction: Vec<Cond<ValueEffect>>,
    pub fishing_luck_bonus: Vec<Cond<ValueEffect>>,
    pub block_experience: Vec<Cond<ValueEffect>>,
    pub mob_experience: Vec<Cond<ValueEffect>>,
    pub repair_with_xp: Vec<Cond<ValueEffect>>,
    pub attributes: Vec<EnchantmentAttributeEffect>,
    pub crossbow_charge_time: Option<ValueEffect>,
    pub trident_spin_attack_strength: Option<ValueEffect>,
    /// `minecraft:crossbow_charging_sounds`: (start, mid, end).
    pub crossbow_charging_sounds: Vec<(Option<Sound>, Option<Sound>, Option<Sound>)>,
    pub trident_sounds: Vec<Sound>,
    pub prevent_equipment_drop: bool,
    pub prevent_armor_change: bool,
}

// ---------------------------------------------------------------------------------------------------------------
// The tables: the built-in definitions, and the data pack's replacements and additions.

type Table = Vec<Option<&'static Compiled>>;

pub(crate) fn nbt_to_json(tag: &pepo_nbt::tag::NbtTag) -> Value {
    super::conditions::nbt_to_json(tag)
}

fn effects_json(root: &NbtCompound) -> Option<Value> {
    root.get("effects").map(nbt_to_json)
}

static BUILT_IN: LazyLock<Table> = LazyLock::new(|| {
    let mut table: Table = vec![None; 256];
    let Some(registry) = pepo_data::registry::REGISTRY_V_26_4
        .iter()
        .find(|registry| registry.registry_id == "enchantment")
    else {
        return table;
    };
    for entry in registry.entries {
        let Some(enchantment) = Enchantment::from_name(entry.name) else {
            continue;
        };
        let mut cursor = std::io::Cursor::new(entry.data);
        let mut reader = pepo_nbt::deserializer::NbtReadHelperJava::new(&mut cursor);
        let Some(root) = pepo_nbt::Nbt::read_unnamed(&mut reader)
            .ok()
            .map(|nbt| nbt.root_tag)
        else {
            continue;
        };
        if let Some(effects) = effects_json(&root) {
            table[usize::from(enchantment.id)] =
                Some(Box::leak(Box::new(super::parse::compile(&effects))));
        }
    }
    table
});

/// Data pack definitions by internal enchantment id (a replaced built-in id, or an id the pack added). An entry hides the
/// built-in definition of that id even when it has no effects.
static PACKS: RwLock<Option<Arc<Table>>> = RwLock::new(None);

/// Replaces the pack definitions: `(internal id, registry entry NBT)`.
pub fn install(entries: impl IntoIterator<Item = (u8, NbtCompound)>) {
    let _ = pepo_data::value_effect::ITEM_DAMAGE_EFFECTS.set(item_damage_effects);
    let mut table: Table = vec![None; 256];
    let mut any = false;
    for (id, root) in entries {
        let compiled = effects_json(&root)
            .map(|effects| super::parse::compile(&effects))
            .unwrap_or_default();
        table[usize::from(id)] = Some(Box::leak(Box::new(compiled)));
        any = true;
    }
    *PACKS
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = any.then(|| Arc::new(table));
    super::conditions::reset_tick_period();
}

/// The `item_damage` effects that apply to a stack (installed into `pepo-data` for `ItemStack::hurt_and_break`).
fn item_damage_effects(stack: &ItemStack) -> Vec<(i32, &'static ValueEffect)> {
    let mut effects = Vec::new();
    for_item(stack, |_, level, compiled| {
        if compiled.item_damage.is_empty() {
            return;
        }
        let params = item_params(None, stack, level);
        for entry in &compiled.item_damage {
            if entry.matches(&params) {
                effects.push((level, &entry.effect));
            }
        }
    });
    effects
}

/// The effect components in force for `enchantment`.
#[inline]
#[must_use]
pub fn effects_of(enchantment: &Enchantment) -> Option<&'static Compiled> {
    if let Some(packs) = PACKS
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_ref()
        && let Some(found) = packs[usize::from(enchantment.id)]
    {
        return Some(found);
    }
    BUILT_IN[usize::from(enchantment.id)]
}

/// Every enchantment definition in force that has a `minecraft:tick` entry (for the cheap per-tick check).
pub(crate) fn all_compiled() -> Vec<&'static Compiled> {
    pepo_data::dynamic_enchantments::all()
        .into_iter()
        .filter_map(effects_of)
        .collect()
}

// ---------------------------------------------------------------------------------------------------------------
// Contexts

/// A damage the effects look at (vanilla `Enchantment.damageContext`): the victim is `this`, the damage source's entity the
/// attacker and its direct entity the direct attacker.
#[derive(Clone, Copy)]
pub struct DamageCtx<'a> {
    pub victim: &'a dyn EntityBase,
    pub attacker: Option<&'a dyn EntityBase>,
    pub direct: Option<&'a dyn EntityBase>,
    pub damage_type: DamageType,
}

fn damage_params<'a>(
    world: &'a World,
    ctx: &DamageCtx<'a>,
    level: i32,
) -> LootContextParameters<'a> {
    LootContextParameters {
        world: Some(world),
        this_entity: Some(ctx.victim),
        killer_entity: ctx.attacker,
        direct_killer_entity: ctx.direct,
        position: Some(ctx.victim.get_entity().pos.load()),
        damage_type: Some(ctx.damage_type),
        enchantment_level: Some(level),
        ..Default::default()
    }
}

fn item_params<'a>(
    world: Option<&'a World>,
    stack: &ItemStack,
    level: i32,
) -> LootContextParameters<'a> {
    LootContextParameters {
        world,
        tool: Some(stack.clone()),
        enchantment_level: Some(level),
        ..Default::default()
    }
}

fn entity_params<'a>(
    world: &'a World,
    entity: &'a dyn EntityBase,
    level: i32,
) -> LootContextParameters<'a> {
    LootContextParameters {
        world: Some(world),
        this_entity: Some(entity),
        position: Some(entity.get_entity().pos.load()),
        enchantment_level: Some(level),
        ..Default::default()
    }
}

/// The entity behind an `Entity` (the engine's contexts hold `&dyn EntityBase`).
#[must_use]
pub fn resolve(entity: &crate::entity::Entity) -> Option<Arc<dyn EntityBase>> {
    entity.world.load().get_entity_by_id(entity.entity_id)
}

fn world_of(entity: &dyn EntityBase) -> Arc<World> {
    entity.get_entity().world.load_full()
}

// ---------------------------------------------------------------------------------------------------------------
// Iteration

/// The enchantments of a stack (vanilla `runIterationOnItem`).
#[inline]
pub fn for_item(
    stack: &ItemStack,
    mut visit: impl FnMut(&'static Enchantment, i32, &'static Compiled),
) {
    if stack.is_empty() {
        return;
    }
    if let Some(enchantments) = stack.get_data_component::<EnchantmentsImpl>() {
        for (enchantment, level) in enchantments.enchantment.iter() {
            if let Some(compiled) = effects_of(enchantment) {
                visit(enchantment, *level, compiled);
            }
        }
    }
}

/// The enchantments of a stack worn in `slot` whose slot group matches (vanilla `runIterationOnItem(stack, slot, entity, ..)`).
pub fn for_item_in_slot(
    stack: &ItemStack,
    slot: &EquipmentSlot,
    mut visit: impl FnMut(&'static Enchantment, i32, &'static Compiled),
) {
    for_item(stack, |enchantment, level, compiled| {
        if enchantment
            .slots
            .iter()
            .any(|group| attribute_modifier_slot_matches(group, slot))
        {
            visit(enchantment, level, compiled);
        }
    });
}

/// The stacks an entity carries in its equipment slots (vanilla `EquipmentSlot.VALUES` through `getItemBySlot`).
#[must_use]
pub fn equipment_of(entity: &dyn EntityBase) -> Vec<(EquipmentSlot, ItemStack)> {
    use pepo_inventory::Inventory;
    let Some(living) = entity.get_living_entity() else {
        return Vec::new();
    };
    if let Some(player) = entity.get_player() {
        let mut stacks = vec![(EquipmentSlot::MAIN_HAND, living.held_item(entity))];
        for (index, slot) in player.inventory.equipment_slots.iter() {
            stacks.push((slot.clone(), player.inventory.get_stack(*index)));
        }
        return stacks;
    }
    living
        .entity_equipment
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .equipment
        .iter()
        .map(|(slot, stack)| (slot.clone(), stack.clone()))
        .collect()
}

/// Vanilla `runIterationOnEquipment`.
pub fn for_equipment(
    entity: &dyn EntityBase,
    mut visit: impl FnMut(&EquipmentSlot, &ItemStack, &'static Enchantment, i32, &'static Compiled),
) {
    for (slot, stack) in equipment_of(entity) {
        for_item_in_slot(&stack, &slot, |enchantment, level, compiled| {
            visit(&slot, &stack, enchantment, level, compiled);
        });
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Value effects

#[inline]
fn run_values(
    list: &[Cond<ValueEffect>],
    level: i32,
    params: &LootContextParameters<'_>,
    random: &mut RandomGenerator,
    mut value: f32,
) -> f32 {
    for entry in list {
        if entry.matches(params) {
            value = entry.effect.process(level, random, value);
        }
    }
    value
}

/// Vanilla `EnchantmentHelper.modifyDamage` over the enchantments of `weapon`.
#[must_use]
pub fn modify_damage(weapon: &ItemStack, ctx: &DamageCtx<'_>, base: f32) -> f32 {
    damage_filtered(weapon, ctx, base, |c| &c.damage)
}

/// Vanilla `EnchantmentHelper.modifyFallBasedDamage` (`smash_damage_per_fallen_block`).
#[must_use]
pub fn modify_fall_based_damage(weapon: &ItemStack, ctx: &DamageCtx<'_>, base: f32) -> f32 {
    damage_filtered(weapon, ctx, base, |c| &c.smash_damage_per_fallen_block)
}

/// Vanilla `EnchantmentHelper.modifyKnockback`.
#[must_use]
pub fn modify_knockback(weapon: &ItemStack, ctx: &DamageCtx<'_>, base: f32) -> f32 {
    damage_filtered(weapon, ctx, base, |c| &c.knockback)
}

/// Vanilla `EnchantmentHelper.modifyArmorEffectiveness`.
#[must_use]
pub fn modify_armor_effectiveness(weapon: &ItemStack, ctx: &DamageCtx<'_>, base: f32) -> f32 {
    damage_filtered(weapon, ctx, base, |c| &c.armor_effectiveness)
}

fn damage_filtered(
    weapon: &ItemStack,
    ctx: &DamageCtx<'_>,
    base: f32,
    list: impl Fn(&Compiled) -> &Vec<Cond<ValueEffect>>,
) -> f32 {
    let mut value = base;
    let mut world = None;
    let mut random = new_random();
    for_item(weapon, |_, level, compiled| {
        let entries = list(compiled);
        if entries.is_empty() {
            return;
        }
        let world = world.get_or_insert_with(|| world_of(ctx.victim));
        let params = damage_params(world, ctx, level);
        value = run_values(entries, level, &params, &mut random, value);
    });
    value
}

/// Vanilla `EnchantmentHelper.getDamageProtection`: the sum over every worn item whose enchantment slot matches.
#[must_use]
pub fn damage_protection(ctx: &DamageCtx<'_>) -> f32 {
    let mut value = 0.0f32;
    let mut world = None;
    let mut random = new_random();
    for_equipment(ctx.victim, |_, _, _, level, compiled| {
        if compiled.damage_protection.is_empty() {
            return;
        }
        let world = world.get_or_insert_with(|| world_of(ctx.victim));
        let params = damage_params(world, ctx, level);
        value = run_values(
            &compiled.damage_protection,
            level,
            &params,
            &mut random,
            value,
        );
    });
    value
}

/// Vanilla `EnchantmentHelper.isImmuneToDamage`.
#[must_use]
pub fn is_immune_to_damage(ctx: &DamageCtx<'_>) -> bool {
    let mut immune = false;
    let mut world = None;
    for_equipment(ctx.victim, |_, _, _, level, compiled| {
        if immune || compiled.damage_immunity.is_empty() {
            return;
        }
        let world = world.get_or_insert_with(|| world_of(ctx.victim));
        let params = damage_params(world, ctx, level);
        immune = compiled
            .damage_immunity
            .iter()
            .any(|entry| entry.matches(&params));
    });
    immune
}

/// Vanilla `EnchantmentHelper.processEquipmentDropChance`.
#[must_use]
pub fn process_equipment_drop_chance(ctx: &DamageCtx<'_>, base: f32) -> f32 {
    let mut value = base;
    let world = world_of(ctx.victim);
    let mut random = new_random();
    let mut run = |holder: &dyn EntityBase, side: EnchantmentTarget| {
        for_equipment(holder, |_, _, _, level, compiled| {
            for entry in &compiled.equipment_drops {
                if entry.enchanted == Some(side) {
                    let params = damage_params(&world, ctx, level);
                    if entry.cond.matches(&params) {
                        value = entry.cond.effect.process(level, &mut random, value);
                    }
                }
            }
        });
    };
    run(ctx.victim, EnchantmentTarget::Victim);
    if let Some(attacker) = ctx.attacker.filter(|a| a.get_living_entity().is_some()) {
        run(attacker, EnchantmentTarget::Attacker);
    }
    value
}

/// Item based value effects: `item_damage`, `block_experience`, `repair_with_xp`, `ammo_use`, `projectile_piercing`
/// (vanilla `modifyItemFilteredCount`, the item is `tool`).
fn item_filtered(
    stack: &ItemStack,
    tool: &ItemStack,
    world: Option<&World>,
    base: f32,
    list: impl Fn(&Compiled) -> &Vec<Cond<ValueEffect>>,
) -> f32 {
    let mut value = base;
    let mut random = new_random();
    for_item(stack, |_, level, compiled| {
        let entries = list(compiled);
        if !entries.is_empty() {
            let params = item_params(world, tool, level);
            value = run_values(entries, level, &params, &mut random, value);
        }
    });
    value
}

/// Vanilla `EnchantmentHelper.processDurabilityChange` before the rounding.
#[must_use]
pub fn modify_durability_change(stack: &ItemStack, world: Option<&World>, base: f32) -> f32 {
    item_filtered(stack, stack, world, base, |c| &c.item_damage)
}

/// Vanilla `EnchantmentHelper.processBlockExperience`.
#[must_use]
pub fn modify_block_experience(tool: &ItemStack, world: Option<&World>, base: f32) -> f32 {
    item_filtered(tool, tool, world, base, |c| &c.block_experience)
}

/// Vanilla `EnchantmentHelper.modifyDurabilityToRepairFromXp`.
#[must_use]
pub fn modify_durability_to_repair_from_xp(
    stack: &ItemStack,
    world: Option<&World>,
    base: f32,
) -> f32 {
    item_filtered(stack, stack, world, base, |c| &c.repair_with_xp)
}

/// Whether `stack` carries an enchantment with a `repair_with_xp` effect.
#[must_use]
pub fn has_repair_with_xp(stack: &ItemStack) -> bool {
    let mut found = false;
    for_item(stack, |_, _, compiled| {
        found |= !compiled.repair_with_xp.is_empty();
    });
    found
}

/// Vanilla `EnchantmentHelper.processAmmoUse(level, weapon, ammo, count)`: the weapon's enchantments, the ammo is `tool`.
#[must_use]
pub fn process_ammo_use(
    weapon: &ItemStack,
    ammo: &ItemStack,
    world: Option<&World>,
    base: f32,
) -> f32 {
    item_filtered(weapon, ammo, world, base, |c| &c.ammo_use)
}

/// Vanilla `EnchantmentHelper.getPiercingCount`: the weapon's enchantments, the ammo is `tool`.
#[must_use]
pub fn process_projectile_piercing(
    weapon: &ItemStack,
    ammo: &ItemStack,
    world: Option<&World>,
    base: f32,
) -> f32 {
    item_filtered(weapon, ammo, world, base, |c| &c.projectile_piercing)
}

/// Entity filtered value effects (vanilla `modifyEntityFilteredValue`): `entity` is `this`.
fn entity_filtered(
    stack: &ItemStack,
    entity: &dyn EntityBase,
    base: f32,
    list: impl Fn(&Compiled) -> &Vec<Cond<ValueEffect>>,
) -> f32 {
    let mut value = base;
    let mut world = None;
    let mut random = new_random();
    for_item(stack, |_, level, compiled| {
        let entries = list(compiled);
        if entries.is_empty() {
            return;
        }
        let world = world.get_or_insert_with(|| world_of(entity));
        let params = entity_params(world, entity, level);
        value = run_values(entries, level, &params, &mut random, value);
    });
    value
}

/// Vanilla `EnchantmentHelper.processProjectileCount`: the shooter is `this`.
#[must_use]
pub fn process_projectile_count(weapon: &ItemStack, shooter: &dyn EntityBase, base: f32) -> f32 {
    entity_filtered(weapon, shooter, base, |c| &c.projectile_count)
}

/// Vanilla `EnchantmentHelper.processProjectileSpread`.
#[must_use]
pub fn process_projectile_spread(weapon: &ItemStack, shooter: &dyn EntityBase, base: f32) -> f32 {
    entity_filtered(weapon, shooter, base, |c| &c.projectile_spread)
}

/// Vanilla `EnchantmentHelper.getTridentReturnToOwnerAcceleration`: the trident entity is `this`.
#[must_use]
pub fn trident_return_acceleration(trident: &ItemStack, entity: &dyn EntityBase, base: f32) -> f32 {
    entity_filtered(trident, entity, base, |c| &c.trident_return_acceleration)
}

/// Vanilla `EnchantmentHelper.getFishingTimeReduction`: the fishing hook's owner is `this`.
#[must_use]
pub fn fishing_time_reduction(rod: &ItemStack, entity: &dyn EntityBase, base: f32) -> f32 {
    entity_filtered(rod, entity, base, |c| &c.fishing_time_reduction)
}

/// Vanilla `EnchantmentHelper.getFishingLuckBonus`.
#[must_use]
pub fn fishing_luck_bonus(rod: &ItemStack, entity: &dyn EntityBase, base: f32) -> f32 {
    entity_filtered(rod, entity, base, |c| &c.fishing_luck_bonus)
}

/// Vanilla `EnchantmentHelper.processMobExperience`: the killer's equipment, the victim is `this`.
#[must_use]
pub fn process_mob_experience(killer: &dyn EntityBase, victim: &dyn EntityBase, base: f32) -> f32 {
    if killer.get_living_entity().is_none() {
        return base;
    }
    let mut value = base;
    let world = world_of(victim);
    let mut random = new_random();
    for_equipment(killer, |_, _, _, level, compiled| {
        if !compiled.mob_experience.is_empty() {
            let params = entity_params(&world, victim, level);
            value = run_values(&compiled.mob_experience, level, &params, &mut random, value);
        }
    });
    value
}

/// Vanilla `EnchantmentHelper.modifyCrossbowChargingTime` (seconds): the unfiltered value effect of every enchantment.
#[must_use]
pub fn modify_crossbow_charge_time(stack: &ItemStack, base: f32) -> f32 {
    let mut value = base;
    let mut random = new_random();
    for_item(stack, |_, level, compiled| {
        if let Some(effect) = &compiled.crossbow_charge_time {
            value = effect.process(level, &mut random, value);
        }
    });
    value
}

/// Vanilla `EnchantmentHelper.getTridentSpinAttackStrength`.
#[must_use]
pub fn trident_spin_attack_strength(stack: &ItemStack, base: f32) -> f32 {
    let mut value = base;
    let mut random = new_random();
    for_item(stack, |_, level, compiled| {
        if let Some(effect) = &compiled.trident_spin_attack_strength {
            value = effect.process(level, &mut random, value);
        }
    });
    value
}

/// Vanilla `EnchantmentHelper.pickHighestLevel(stack, CROSSBOW_CHARGING_SOUNDS)`: the entry of the enchantment with the
/// highest level that has any, indexed by that level (clamped into the list).
#[must_use]
#[expect(clippy::type_complexity, reason = "a one-off tuple of this algorithm")]
pub fn crossbow_charging_sounds(
    stack: &ItemStack,
) -> Option<(Option<Sound>, Option<Sound>, Option<Sound>)> {
    let mut best: Option<(i32, (Option<Sound>, Option<Sound>, Option<Sound>))> = None;
    for_item(stack, |_, level, compiled| {
        let list = &compiled.crossbow_charging_sounds;
        if !list.is_empty() && best.as_ref().is_none_or(|(l, _)| level > *l) {
            best = Some((level, list[(level.max(1) as usize).min(list.len()) - 1]));
        }
    });
    best.map(|(_, sounds)| sounds)
}

/// Vanilla `EnchantmentHelper.pickHighestLevel(stack, TRIDENT_SOUND)`, indexed by the level.
#[must_use]
pub fn trident_sound(stack: &ItemStack) -> Option<Sound> {
    let mut best: Option<(i32, Sound)> = None;
    for_item(stack, |_, level, compiled| {
        let list = &compiled.trident_sounds;
        if !list.is_empty() && best.as_ref().is_none_or(|(l, _)| level > *l) {
            best = Some((level, list[(level.max(1) as usize).min(list.len()) - 1]));
        }
    });
    best.map(|(_, sound)| sound)
}

/// Whether any worn enchantment has the flag (`prevent_armor_change` / `prevent_equipment_drop`).
#[must_use]
pub fn any_equipment_flag(entity: &dyn EntityBase, flag: impl Fn(&Compiled) -> bool) -> bool {
    let mut found = false;
    for_equipment(entity, |_, _, _, level, compiled| {
        found |= level > 0 && flag(compiled);
    });
    found
}

// ---------------------------------------------------------------------------------------------------------------
// Entity effects

/// The item an effect runs for (vanilla `EnchantedItemInUse`): the entity holding it and the slot it sits in.
#[derive(Clone, Copy)]
pub struct InUse<'a> {
    pub holder: &'a dyn EntityBase,
    pub slot: Option<&'a EquipmentSlot>,
}

/// Runs one entity effect at `position` on `target` (vanilla `EnchantmentEntityEffect.apply`); `change_item_damage` damages
/// the enchanted item in use, `all_of` runs its effects in order.
pub fn apply_effect(
    effect: &EnchantmentEntityEffect,
    world: &Arc<World>,
    level: i32,
    in_use: Option<InUse<'_>>,
    target: &crate::entity::Entity,
    position: Vector3<f64>,
) {
    match effect {
        EnchantmentEntityEffect::AllOf(effects) => {
            for effect in *effects {
                apply_effect(effect, world, level, in_use, target, position);
            }
        }
        EnchantmentEntityEffect::ChangeItemDamage { amount } => {
            let Some(InUse {
                holder,
                slot: Some(slot),
            }) = in_use
            else {
                return;
            };
            let amount = amount.calculate(level) as i32;
            if let Some(player) = holder.get_player() {
                player.damage_item_in_slot(slot, amount);
            } else if let Some(living) = holder.get_living_entity() {
                living.damage_item_in_equipment_slot(slot, amount);
            }
        }
        // vanilla `PlaySoundEffect`: the sound of the level, sampled volume and pitch, in the sound source of the entity
        EnchantmentEntityEffect::PlaySoundList {
            sounds,
            volume,
            pitch,
        } => {
            let Some(sound) = sounds
                .get((level.max(1) as usize - 1).min(sounds.len().saturating_sub(1)))
                .and_then(|name| Sound::from_name(name))
            else {
                return;
            };
            let mut random = new_random();
            let (volume, pitch) = (volume.get(&mut random), pitch.get(&mut random));
            let category = world
                .get_player_by_id(target.entity_id)
                .map(|player| player as Arc<dyn EntityBase>)
                .or_else(|| world.get_entity_by_id(target.entity_id))
                .map_or(pepo_data::sound::SoundCategory::Players, |entity| {
                    entity.sound_source()
                });
            world.play_sound_fine(sound, category, &position, volume, pitch);
        }
        // vanilla `DamageEntity.apply`: `new DamageSource(type, item.owner())`, the holder of the item is the cause
        EnchantmentEntityEffect::DamageEntity {
            min_damage,
            max_damage,
            damage_type,
        } => {
            let damage = super::effects::DamageEntity::new(
                min_damage.clone(),
                max_damage.clone(),
                *damage_type,
            )
            .calculate_damage(level, &mut new_random());
            let target = world
                .get_player_by_id(target.entity_id)
                .map(|player| player as Arc<dyn EntityBase>)
                .or_else(|| world.get_entity_by_id(target.entity_id));
            if let Some(target) = target {
                let holder = in_use.map(|in_use| in_use.holder);
                target.damage_with_context(
                    target.as_ref(),
                    damage,
                    damage_type.copied().unwrap_or(DamageType::GENERIC),
                    None,
                    holder,
                    holder,
                );
            }
        }
        _ => {
            let owner = in_use
                .and_then(|in_use| in_use.holder.get_player())
                .and_then(|player| world.get_player_by_id(player.entity_id()));
            effect.apply(world, level, owner.as_ref(), Some(target), position);
        }
    }
}

/// Vanilla `EnchantmentHelper.doPostAttackEffectsWithItemSource`.
///
/// The victim's own equipment (`enchanted: victim`) and the `item_source` of the attacker (`enchanted: attacker`; the attacker's main hand when it is a living entity).
///
pub fn do_post_attack_effects(ctx: &DamageCtx<'_>, item_source: Option<&ItemStack>) {
    do_post_attack_victim_effects(ctx);
    if let Some(item) = item_source {
        do_post_attack_item_effects(ctx, item);
    }
}

fn run_post_attack(
    ctx: &DamageCtx<'_>,
    world: &Arc<World>,
    compiled: &Compiled,
    level: i32,
    side: EnchantmentTarget,
    in_use: InUse<'_>,
) {
    for entry in &compiled.post_attack {
        if entry.enchanted != Some(side) {
            continue;
        }
        let affected: Option<&dyn EntityBase> = match entry.affected {
            Some(EnchantmentTarget::Attacker) => ctx.attacker,
            Some(EnchantmentTarget::DamagingEntity) => ctx.direct,
            Some(EnchantmentTarget::Victim) => Some(ctx.victim),
            None => None,
        };
        let Some(affected) = affected else { continue };
        let params = damage_params(world, ctx, level);
        if entry.cond.matches(&params) {
            let target = affected.get_entity();
            apply_effect(
                &entry.cond.effect,
                world,
                level,
                Some(in_use),
                target,
                target.pos.load(),
            );
        }
    }
}

/// The victim's own worn enchantments (`enchanted: victim`), e.g. Thorns.
pub fn do_post_attack_victim_effects(ctx: &DamageCtx<'_>) {
    if ctx.victim.get_living_entity().is_none() {
        return;
    }
    let world = world_of(ctx.victim);
    for_equipment(ctx.victim, |slot, _, _, level, compiled| {
        if !compiled.post_attack.is_empty() {
            run_post_attack(
                ctx,
                &world,
                compiled,
                level,
                EnchantmentTarget::Victim,
                InUse {
                    holder: ctx.victim,
                    slot: Some(slot),
                },
            );
        }
    });
}

/// The attacker's weapon (`enchanted: attacker`), e.g. Fire Aspect, Wind Burst.
pub fn do_post_attack_item_effects(ctx: &DamageCtx<'_>, item: &ItemStack) {
    let world = world_of(ctx.victim);
    match ctx.attacker.filter(|a| a.get_living_entity().is_some()) {
        Some(attacker) => {
            for_item_in_slot(item, &EquipmentSlot::MAIN_HAND, |_, level, compiled| {
                if !compiled.post_attack.is_empty() {
                    run_post_attack(
                        ctx,
                        &world,
                        compiled,
                        level,
                        EnchantmentTarget::Attacker,
                        InUse {
                            holder: attacker,
                            slot: Some(&EquipmentSlot::MAIN_HAND),
                        },
                    );
                }
            });
        }
        None => for_item(item, |_, level, compiled| {
            if !compiled.post_attack.is_empty() {
                run_post_attack(
                    ctx,
                    &world,
                    compiled,
                    level,
                    EnchantmentTarget::Attacker,
                    InUse {
                        holder: ctx.victim,
                        slot: None,
                    },
                );
            }
        }),
    }
}

/// Vanilla `EnchantmentHelper.doPostPiercingAttackEffects`: the user's weapon in the main hand, `user` is `this`.
pub fn do_post_piercing_attack_effects(user: &dyn EntityBase, weapon: &ItemStack) {
    let world = world_of(user);
    for_item_in_slot(weapon, &EquipmentSlot::MAIN_HAND, |_, level, compiled| {
        for entry in &compiled.post_piercing_attack {
            let params = entity_params(&world, user, level);
            if entry.matches(&params) {
                let entity = user.get_entity();
                apply_effect(
                    &entry.effect,
                    &world,
                    level,
                    Some(InUse {
                        holder: user,
                        slot: Some(&EquipmentSlot::MAIN_HAND),
                    }),
                    entity,
                    entity.pos.load(),
                );
            }
        }
    });
}

/// Vanilla `EnchantmentHelper.onProjectileSpawned`: the projectile is `this`, its owner the item's user.
pub fn on_projectile_spawned(
    weapon: &ItemStack,
    projectile: &crate::entity::Entity,
    this: Option<&dyn EntityBase>,
    owner: Option<&dyn EntityBase>,
) {
    let world = projectile.world.load_full();
    for_item(weapon, |_, level, compiled| {
        for entry in &compiled.projectile_spawned {
            let params = LootContextParameters {
                world: Some(&world),
                this_entity: this,
                position: Some(projectile.pos.load()),
                enchantment_level: Some(level),
                ..Default::default()
            };
            if entry.matches(&params) {
                apply_effect(
                    &entry.effect,
                    &world,
                    level,
                    owner.map(|holder| InUse { holder, slot: None }),
                    projectile,
                    projectile.pos.load(),
                );
            }
        }
    });
}

/// Vanilla `EnchantmentHelper.onHitBlock`: the projectile is `this`, `block_state` the block hit.
pub fn on_hit_block(
    weapon: &ItemStack,
    projectile: &crate::entity::Entity,
    this: Option<&dyn EntityBase>,
    owner: Option<&dyn EntityBase>,
    position: Vector3<f64>,
    block_state: &'static pepo_data::BlockState,
) {
    let world = projectile.world.load_full();
    for_item(weapon, |_, level, compiled| {
        for entry in &compiled.hit_block {
            let params = LootContextParameters {
                world: Some(&world),
                this_entity: this,
                position: Some(position),
                block_state: Some(block_state),
                enchantment_level: Some(level),
                ..Default::default()
            };
            if entry.matches(&params) {
                apply_effect(
                    &entry.effect,
                    &world,
                    level,
                    owner.map(|holder| InUse { holder, slot: None }),
                    projectile,
                    position,
                );
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use pepo_data::enchantment::LevelBasedValue;
    use pepo_util::random::{RandomGenerator, xoroshiro128::Xoroshiro};

    fn rng() -> RandomGenerator {
        RandomGenerator::Xoroshiro(Xoroshiro::from_seed(7))
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "one flat sequence that follows vanilla's source"
    )]
    fn built_in_definitions_are_read_from_the_registry() {
        let sharpness = effects_of(&Enchantment::SHARPNESS).unwrap();
        assert_eq!(sharpness.damage.len(), 1);
        assert!(sharpness.damage[0].requirements.is_none());
        // sharpness: +0.5 per level above the first on a base of 1: 0.5 * level + 0.5
        let value = sharpness.damage[0].effect.process(3, &mut rng(), 0.0);
        assert!((value - 2.0).abs() < 1e-6, "{value}");

        let smite = effects_of(&Enchantment::SMITE).unwrap();
        assert!(
            smite.damage[0].requirements.is_some(),
            "smite needs `#sensitive_to_smite`"
        );

        let thorns = effects_of(&Enchantment::THORNS).unwrap();
        assert_eq!(thorns.post_attack.len(), 1);
        assert_eq!(
            thorns.post_attack[0].enchanted,
            Some(EnchantmentTarget::Victim)
        );
        assert_eq!(
            thorns.post_attack[0].affected,
            Some(EnchantmentTarget::Attacker)
        );

        let unbreaking = effects_of(&Enchantment::UNBREAKING).unwrap();
        assert_eq!(unbreaking.item_damage.len(), 2);

        let riptide = effects_of(&Enchantment::RIPTIDE).unwrap();
        assert_eq!(riptide.trident_sounds.len(), 3);
        // base 1.5 plus 0.75 per level above the first
        let strength = riptide
            .trident_spin_attack_strength
            .as_ref()
            .unwrap()
            .process(3, &mut rng(), 0.0);
        assert!((strength - 3.0).abs() < 1e-6);

        let quick_charge = effects_of(&Enchantment::QUICK_CHARGE).unwrap();
        assert_eq!(quick_charge.crossbow_charging_sounds.len(), 3);
        let seconds =
            quick_charge
                .crossbow_charge_time
                .as_ref()
                .unwrap()
                .process(2, &mut rng(), 1.25);
        assert!((seconds - 0.75).abs() < 1e-6);

        assert!(
            !effects_of(&Enchantment::SOUL_SPEED)
                .unwrap()
                .location_changed
                .is_empty()
        );
        assert!(
            !effects_of(&Enchantment::SOUL_SPEED)
                .unwrap()
                .tick
                .is_empty()
        );
        assert!(
            effects_of(&Enchantment::BINDING_CURSE)
                .unwrap()
                .prevent_armor_change
        );
        assert!(
            effects_of(&Enchantment::VANISHING_CURSE)
                .unwrap()
                .prevent_equipment_drop
        );
        assert!(
            !effects_of(&Enchantment::FROST_WALKER)
                .unwrap()
                .damage_immunity
                .is_empty()
        );
        assert!(
            !effects_of(&Enchantment::MENDING)
                .unwrap()
                .repair_with_xp
                .is_empty()
        );
        assert!(
            !effects_of(&Enchantment::SILK_TOUCH)
                .unwrap()
                .block_experience
                .is_empty()
        );
        assert!(
            !effects_of(&Enchantment::LOYALTY)
                .unwrap()
                .trident_return_acceleration
                .is_empty()
        );
        assert!(
            !effects_of(&Enchantment::LURE)
                .unwrap()
                .fishing_time_reduction
                .is_empty()
        );
        assert!(
            !effects_of(&Enchantment::LUCK_OF_THE_SEA)
                .unwrap()
                .fishing_luck_bonus
                .is_empty()
        );
        assert!(
            !effects_of(&Enchantment::LOOTING)
                .unwrap()
                .equipment_drops
                .is_empty()
        );
        assert!(
            !effects_of(&Enchantment::MULTISHOT)
                .unwrap()
                .projectile_count
                .is_empty()
        );
        assert!(
            !effects_of(&Enchantment::MULTISHOT)
                .unwrap()
                .projectile_spread
                .is_empty()
        );
        assert!(
            !effects_of(&Enchantment::PIERCING)
                .unwrap()
                .projectile_piercing
                .is_empty()
        );
        assert!(
            !effects_of(&Enchantment::INFINITY)
                .unwrap()
                .ammo_use
                .is_empty()
        );
        assert!(
            !effects_of(&Enchantment::FLAME)
                .unwrap()
                .projectile_spawned
                .is_empty()
        );
        assert!(
            !effects_of(&Enchantment::CHANNELING)
                .unwrap()
                .hit_block
                .is_empty()
        );
        assert!(
            !effects_of(&Enchantment::LUNGE)
                .unwrap()
                .post_piercing_attack
                .is_empty()
        );
        assert!(
            !effects_of(&Enchantment::DENSITY)
                .unwrap()
                .smash_damage_per_fallen_block
                .is_empty()
        );
        assert!(
            !effects_of(&Enchantment::BREACH)
                .unwrap()
                .armor_effectiveness
                .is_empty()
        );
        assert!(
            !effects_of(&Enchantment::PROTECTION)
                .unwrap()
                .damage_protection
                .is_empty()
        );
        assert!(
            !effects_of(&Enchantment::KNOCKBACK)
                .unwrap()
                .knockback
                .is_empty()
        );
        assert!(
            !effects_of(&Enchantment::DEPTH_STRIDER)
                .unwrap()
                .attributes
                .is_empty()
        );
    }

    #[test]
    fn value_effects_follow_vanilla() {
        let add = ValueEffect::Add(LevelBasedValue::Constant(2.0));
        let multiply = ValueEffect::Multiply(LevelBasedValue::Constant(3.0));
        let all = ValueEffect::AllOf(vec![add, multiply]);
        assert_eq!(all.process(1, &mut rng(), 1.0), 9.0);
        assert_eq!(
            ValueEffect::Set(LevelBasedValue::Constant(5.0)).process(1, &mut rng(), 1.0),
            5.0
        );
        // a chance of 0 removes nothing, a chance of 1 removes every unit
        assert_eq!(
            ValueEffect::RemoveBinomial(LevelBasedValue::Constant(0.0)).process(1, &mut rng(), 7.0),
            7.0
        );
        assert_eq!(
            ValueEffect::RemoveBinomial(LevelBasedValue::Constant(1.0)).process(1, &mut rng(), 7.0),
            0.0
        );
    }

    #[test]
    fn a_pack_definition_replaces_the_built_in_one() {
        // sharpness with a flat 10: defined by a data pack under the built-in id
        let json = serde_json::json!({"minecraft:damage": [{"effect": {"type": "minecraft:add", "value": 10.0}}]});
        let mut root = NbtCompound::new();
        let effects = super::super::parse::compile(&json);
        assert_eq!(effects.damage.len(), 1);
        root.put_compound("effects", NbtCompound::new());
        install(vec![(Enchantment::SHARPNESS.id, root)]);
        // the pack entry has no effects: the built-in sharpness damage is hidden
        assert!(
            effects_of(&Enchantment::SHARPNESS)
                .unwrap()
                .damage
                .is_empty()
        );
        install(Vec::new());
        assert_eq!(effects_of(&Enchantment::SHARPNESS).unwrap().damage.len(), 1);
    }

    /// The cost of walking the effect lists of an enchanted stack on a hit (no JSON walk: the lists are compiled and the
    /// common requirement shapes are checked directly). Prints ns per walk; run with `--nocapture`.
    #[test]
    #[expect(clippy::print_stdout, reason = "a timing report of a test")]
    fn walking_the_effect_lists_of_a_stack_is_cheap() {
        let mut stack = ItemStack::new(1, &pepo_data::item::Item::DIAMOND_SWORD);
        stack.add_enchantment(&Enchantment::SHARPNESS, 5);
        stack.add_enchantment(&Enchantment::KNOCKBACK, 2);
        stack.add_enchantment(&Enchantment::FIRE_ASPECT, 2);
        stack.add_enchantment(&Enchantment::UNBREAKING, 3);
        let mut random = rng();
        let start = std::time::Instant::now();
        let rounds = 200_000;
        let mut total = 0.0f32;
        for _ in 0..rounds {
            for_item(&stack, |_, level, compiled| {
                for entry in &compiled.damage {
                    // requirement-free entries: the damage bonus
                    if entry.requirements.is_none() {
                        total += entry.effect.process(level, &mut random, 0.0);
                    }
                }
            });
        }
        let per = start.elapsed().as_nanos() as f64 / f64::from(rounds);
        println!("effect list walk of a 4-enchantment stack: {per:.0} ns (sum {total})");
        // an unoptimised build is several times slower, and the machines vary
        let limit = if cfg!(debug_assertions) {
            200_000.0
        } else {
            20_000.0
        };
        assert!(per < limit);
    }
}
