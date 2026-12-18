use pumpkin_data::tag::{Tag, Taggable as _};
use crate::enchantment::effects::{ApplyEntityImpulse, EnchantmentEntityEffectExt};
use crate::entity::projectile::arrow::ArrowEntity;
use crate::entity::{Entity, EntityBase};
use pumpkin_data::data_component_impl::EnchantmentsImpl;
use pumpkin_data::enchantment::{Enchantment, EnchantmentEntityEffect, EnchantmentTarget};
use pumpkin_data::item::Item;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::sound::Sound;
use pumpkin_util::math::vector3::Vector3;

/// Data-driven helper for enchantment effects matching vanilla `EnchantmentHelper`.
pub struct EnchantmentHelper;

impl EnchantmentHelper {
    /// Returns the highest level on equipment slots allowed by the enchantment.
    #[must_use]
    pub fn get_enchantment_level(
        enchantment: &'static Enchantment,
        caller: &dyn crate::entity::EntityBase,
    ) -> i32 {
        use crate::entity::living::attribute_modifier_slot_matches;
        use pumpkin_data::data_component_impl::EquipmentSlot;
        use pumpkin_inventory::Inventory;
        let Some(living) = caller.get_living_entity() else {
            return 0;
        };
        let level = |slot: &EquipmentSlot, stack: &ItemStack| {
            if !stack.is_empty()
                && enchantment
                    .slots
                    .iter()
                    .any(|group| attribute_modifier_slot_matches(group, slot))
            {
                stack.get_enchantment_level(enchantment)
            } else {
                0
            }
        };
        caller.get_player().map_or_else(
            || {
                living
                    .entity_equipment
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .equipment
                    .iter()
                    .map(|(slot, stack)| level(slot, stack))
                    .max()
                    .unwrap_or(0)
            },
            |player| {
                let main_hand = level(&EquipmentSlot::MAIN_HAND, &living.held_item(caller));
                player
                    .inventory
                    .equipment_slots
                    .iter()
                    .map(|(index, slot)| level(slot, &player.inventory.get_stack(*index)))
                    .max()
                    .unwrap_or(0)
                    .max(main_hand)
            },
        )
    }

    /// Iterates through enchantments on an item stack, matching vanilla `runIterationOnItem`.
    pub fn run_iteration_on_item<F>(item_stack: &ItemStack, mut visitor: F)
    where
        F: FnMut(&'static Enchantment, i32),
    {
        if let Some(enchantments) = item_stack.get_data_component::<EnchantmentsImpl>() {
            for (enchantment, level) in enchantments.enchantment.iter() {
                visitor(enchantment, *level);
            }
        }
    }

    /// Whether any enchantment on the item is in `tag`.
    #[must_use]
    pub fn has_tag(item_stack: &ItemStack, tag: &'static Tag) -> bool {
        let mut found = false;
        Self::run_iteration_on_item(item_stack, |enchantment, _| {
            found |= enchantment.has_tag(tag);
        });
        found
    }

    /// Applies projectile-spawned enchantment effects (e.g. Flame ignites the projectile for 100s).
    pub fn on_projectile_spawned(
        weapon: &ItemStack,
        projectile_entity: &Entity,
        arrow: Option<&ArrowEntity>,
    ) {
        let world = projectile_entity.world.load_full();
        Self::run_iteration_on_item(weapon, |enchantment, level| {
            for conditional_effect in enchantment.effects.projectile_spawned {
                conditional_effect.effect.apply(
                    &world,
                    level,
                    None,
                    Some(projectile_entity),
                    projectile_entity.pos.load(),
                );
                if let EnchantmentEntityEffect::Ignite { .. } = &conditional_effect.effect
                    && let Some(arrow) = arrow
                {
                    arrow.set_flame(true);
                }
            }
        });
    }

    /// Vanilla `EnchantmentHelper.doPostAttackEffects`, with the attacker's held item as the weapon.
    pub fn do_post_attack_effects(
        victim: &dyn crate::entity::EntityBase,
        attacker: Option<&dyn crate::entity::EntityBase>,
        direct_entity: Option<&dyn crate::entity::EntityBase>,
        damage_type: pumpkin_data::damage::DamageType,
    ) {
        let weapon = attacker.and_then(|attacker| {
            attacker
                .get_living_entity()
                .map(|living| living.held_item(attacker))
        });
        Self::on_post_attack_with_item_source(
            victim,
            weapon.as_ref(),
            attacker,
            direct_entity,
            damage_type,
        );
    }

    /// Vanilla `EnchantmentHelper.doPostAttackEffectsWithItemSource`: the victim's equipment effects (Thorns hurts the
    /// attacker) and the item source's effects, run for the attacker's main hand; `direct_entity` is the damage source's
    /// direct entity (`is_direct` requirements: Fire Aspect and Bane of Arthropods only act when it is the attacker itself).
    pub fn on_post_attack_with_item_source(
        victim: &dyn crate::entity::EntityBase,
        weapon: Option<&ItemStack>,
        attacker: Option<&dyn crate::entity::EntityBase>,
        direct_entity: Option<&dyn crate::entity::EntityBase>,
        _damage_type: pumpkin_data::damage::DamageType,
    ) {
        if let (Some(victim_living), Some(attacker)) = (victim.get_living_entity(), attacker) {
            victim_living.do_post_attack_thorns(victim, attacker);
        }
        if let (Some(attacker), Some(weapon)) = (attacker, weapon)
            && attacker.get_living_entity().is_some()
        {
            let is_direct = direct_entity.is_none_or(|direct| {
                direct.get_entity().entity_id == attacker.get_entity().entity_id
            });
            Self::on_post_attack_checked(attacker, victim.get_entity(), weapon, is_direct);
        }
    }

    /// Applies the weapon's post-attack enchantment effects (e.g. Fire Aspect igniting the victim,
    /// Wind Burst triggering an explosion at the attacker).
    ///
    /// Only `Ignite` and `Explode` are applied: the effect data carries no `requirements`, so
    /// conditional effects such as Thorns or Bane of Arthropods cannot be told apart from
    /// unconditional ones without their specific predicate checks.
    pub fn on_post_attack(
        attacker: &dyn crate::entity::EntityBase,
        victim: &Entity,
        weapon: &ItemStack,
    ) {
        Self::on_post_attack_checked(attacker, victim, weapon, true);
    }

    /// [`Self::on_post_attack`] with the damage source's `is_direct` property (the attacker hit with its own hand).
    fn on_post_attack_checked(
        attacker: &dyn crate::entity::EntityBase,
        victim: &Entity,
        weapon: &ItemStack,
        is_direct: bool,
    ) {
        let attacker_entity = attacker.get_entity();
        let world = attacker_entity.world.load_full();
        let owner = attacker
            .get_player()
            .and_then(|player| world.get_player_by_id(player.entity_id()));
        Self::run_iteration_on_item(weapon, |enchantment, level| {
            for targeted_effect in enchantment.get_post_attack_effects() {
                if targeted_effect.enchanted == Some(EnchantmentTarget::Attacker)
                    && targeted_effect.affected == Some(EnchantmentTarget::Victim)
                    && let EnchantmentEntityEffect::Ignite { duration } = &targeted_effect.effect
                {
                    // `fire_aspect`: `damage_source_properties is_direct`
                    if !is_direct {
                        continue;
                    }
                    victim.set_on_fire_for_ticks((duration.calculate(level) * 20.0) as u32);
                } else if targeted_effect.enchanted == Some(EnchantmentTarget::Attacker)
                    && targeted_effect.affected == Some(EnchantmentTarget::Victim)
                    && matches!(
                        &targeted_effect.effect,
                        EnchantmentEntityEffect::ApplyMobEffect { .. }
                    )
                    && enchantment.registry_key == "bane_of_arthropods"
                    && is_direct
                    && victim
                        .entity_type
                        .has_tag(&pumpkin_data::tag::EntityType::MINECRAFT_SENSITIVE_TO_BANE_OF_ARTHROPODS)
                {
                    // Bane of Arthropods: slowness for arthropod victims (the data's `requirements` are not carried).
                    targeted_effect.effect.apply(
                        &world,
                        level,
                        owner.as_ref(),
                        Some(victim),
                        victim.pos.load(),
                    );
                } else if targeted_effect.enchanted == Some(EnchantmentTarget::Attacker)
                    && targeted_effect.affected == Some(EnchantmentTarget::Attacker)
                    && let EnchantmentEntityEffect::Explode { .. } = &targeted_effect.effect
                {
                    // Vanilla `Enchantments.WIND_BURST` requires `DIRECT_ATTACKER` to have
                    // `isFlying == false` (`!isFallFlying() && !abilities.flying`) and `fallDistance >= 1.5`.
                    let is_flying = attacker_entity.is_fall_flying()
                        || attacker
                            .get_player()
                            .is_some_and(crate::entity::player::Player::is_flying);
                    let fall_distance = attacker
                        .get_living_entity()
                        .map_or(0.0, |living| living.fall_distance.load());
                    if !is_flying && fall_distance >= 1.5 {
                        targeted_effect.effect.apply(
                            &world,
                            level,
                            owner.as_ref(),
                            Some(attacker_entity),
                            attacker_entity.pos.load(),
                        );
                    }
                }
            }
        });
    }

    /// Vanilla `EnchantmentHelper.doPostPiercingAttackEffects`. The only data-driven user is Lunge (`lunge.json`), whose
    /// effects and requirements are not carried by the generated data, so they are written out here.
    pub fn on_post_piercing_attack(user: &dyn crate::entity::EntityBase) {
        let Some(living) = user.get_living_entity() else {
            return;
        };
        let level = living
            .held_item(user)
            .get_enchantment_level(&Enchantment::LUNGE);
        if level <= 0 {
            return;
        }
        let entity = user.get_entity();
        let player = user.get_player();
        if entity.has_vehicle()
            || entity.is_fall_flying()
            || entity.is_in_water()
            || player.is_some_and(|player| {
                player.gamemode.load() != pumpkin_util::GameMode::Creative
                    && player.get_food_level() < 7
            })
        {
            return;
        }

        if let Some(player) = player {
            player.damage_held_item(1);
            player.add_exhaustion(4.0 * level as f32);
        }

        let direction = ApplyEntityImpulse::compute_local_direction(
            entity.yaw.load(),
            entity.pitch.load(),
            Vector3::new(0.0, 0.0, 1.0),
        );
        let magnitude = f64::from(0.458 * level as f32);
        entity.add_velocity(Vector3::new(
            direction.x * magnitude,
            0.0,
            direction.z * magnitude,
        ));
        living.apply_post_impulse_grace_time(10);

        if !entity.is_silent() {
            // `PlaySoundEffect`: the sound list is indexed by level
            let sound = match level {
                1 => Sound::ItemSpearLunge1,
                2 => Sound::ItemSpearLunge2,
                _ => Sound::ItemSpearLunge3,
            };
            entity
                .world
                .load()
                .play_sound(sound, user.sound_source(), &entity.pos.load());
        }
    }

    /// Computes projectile spread angle using data-driven projectile spread effects.
    #[must_use]
    pub fn process_projectile_spread(weapon: &ItemStack, base_spread: f32) -> f32 {
        let mut spread = base_spread;
        if let Some(enchantments) = weapon.get_data_component::<EnchantmentsImpl>() {
            for (enchantment, level) in enchantments.enchantment.iter() {
                enchantment.modify_projectile_spread(*level, &mut spread);
            }
        }
        spread
    }

    /// Computes projectile count using data-driven projectile count effects.
    #[must_use]
    pub fn process_projectile_count(weapon: &ItemStack, base_count: usize) -> usize {
        let mut count = base_count as f32;
        if let Some(enchantments) = weapon.get_data_component::<EnchantmentsImpl>() {
            for (enchantment, level) in enchantments.enchantment.iter() {
                enchantment.modify_projectile_count(*level, &mut count);
            }
        }
        count as usize
    }

    /// Computes projectile piercing level using data-driven piercing effects.
    #[must_use]
    pub fn process_projectile_piercing(weapon: &ItemStack, base_piercing: u8) -> u8 {
        let mut piercing = f32::from(base_piercing);
        if let Some(enchantments) = weapon.get_data_component::<EnchantmentsImpl>() {
            for (enchantment, level) in enchantments.enchantment.iter() {
                enchantment.modify_piercing_count(*level, &mut piercing);
            }
        }
        piercing as u8
    }

    /// Computes ammo use using data-driven ammo use effects (e.g. Infinity).
    #[must_use]
    pub fn process_ammo_use(weapon: &ItemStack, projectile: &ItemStack, base_ammo: i32) -> i32 {
        let mut ammo = base_ammo as f32;
        if projectile.item.id == Item::ARROW.id
            && let Some(enchantments) = weapon.get_data_component::<EnchantmentsImpl>()
        {
            for (enchantment, level) in enchantments.enchantment.iter() {
                enchantment.modify_ammo_count(*level, &mut ammo);
            }
        }
        ammo as i32
    }

    /// Modifies damage using data-driven damage effects (e.g. Power / Sharpness).
    #[must_use]
    pub fn modify_damage(weapon: &ItemStack, base_damage: f64) -> f64 {
        let mut damage = base_damage;
        if let Some(enchantments) = weapon.get_data_component::<EnchantmentsImpl>() {
            for (enchantment, level) in enchantments.enchantment.iter() {
                enchantment.modify_damage(*level, &mut damage);
            }
        }
        damage
    }

    /// Modifies smash / fall-based damage using data-driven effects (e.g. Density).
    #[must_use]
    pub fn modify_fall_based_damage(weapon: &ItemStack, base_damage: f64) -> f64 {
        let mut damage = base_damage;
        if let Some(enchantments) = weapon.get_data_component::<EnchantmentsImpl>() {
            for (enchantment, level) in enchantments.enchantment.iter() {
                enchantment.modify_fall_based_damage(*level, &mut damage);
            }
        }
        damage
    }

    /// Modifies knockback using data-driven knockback effects (e.g. Punch / Knockback).
    #[must_use]
    pub fn modify_knockback(weapon: &ItemStack, base_knockback: f32) -> f32 {
        let mut knockback = base_knockback;
        if let Some(enchantments) = weapon.get_data_component::<EnchantmentsImpl>() {
            for (enchantment, level) in enchantments.enchantment.iter() {
                enchantment.modify_knockback(*level, &mut knockback);
            }
        }
        knockback
    }

    /// Modifies armor effectiveness using data-driven effects (e.g. Breach).
    #[must_use]
    pub fn modify_armor_effectiveness(weapon: &ItemStack, base_effectiveness: f32) -> f32 {
        let mut effectiveness = base_effectiveness;
        if let Some(enchantments) = weapon.get_data_component::<EnchantmentsImpl>() {
            for (enchantment, level) in enchantments.enchantment.iter() {
                enchantment.modify_armor_effectiveness(*level, &mut effectiveness);
            }
        }
        effectiveness
    }

    /// Modifies crossbow charge time using data-driven charge time effects (e.g. Quick Charge).
    #[must_use]
    pub fn modify_crossbow_charge_time(weapon: &ItemStack, base_ticks: i32) -> i32 {
        let mut charge_time = base_ticks as f32;
        if let Some(enchantments) = weapon.get_data_component::<EnchantmentsImpl>() {
            for (enchantment, level) in enchantments.enchantment.iter() {
                let mut change_sec = 0.0f32;
                enchantment.modify_crossbow_charge_time(*level, &mut change_sec);
                charge_time += change_sec * 20.0;
            }
        }
        (charge_time as i32).max(0)
    }

    /// Modifies durability change using data-driven item damage effects (e.g. Unbreaking).
    #[must_use]
    pub fn modify_durability_change(item: &ItemStack, base_change: f32) -> f32 {
        let mut change = base_change;
        if let Some(enchantments) = item.get_data_component::<EnchantmentsImpl>() {
            for (enchantment, level) in enchantments.enchantment.iter() {
                for effect in enchantment.effects.item_damage {
                    change = effect.effect.process(*level, change);
                }
            }
        }
        change
    }

    /// Modifies block experience using data-driven block experience effects (e.g. Fortune).
    #[must_use]
    pub fn modify_block_experience(tool: &ItemStack, base_xp: i32) -> i32 {
        let mut xp = base_xp as f32;
        if let Some(enchantments) = tool.get_data_component::<EnchantmentsImpl>() {
            for (enchantment, level) in enchantments.enchantment.iter() {
                enchantment.modify_block_experience(*level, &mut xp);
            }
        }
        (xp as i32).max(0)
    }

    /// Modifies mob experience using data-driven mob experience effects (e.g. Looting).
    #[must_use]
    pub fn modify_mob_experience(weapon: &ItemStack, base_xp: i32) -> i32 {
        let mut xp = base_xp as f32;
        if let Some(enchantments) = weapon.get_data_component::<EnchantmentsImpl>() {
            for (enchantment, level) in enchantments.enchantment.iter() {
                enchantment.modify_mob_experience(*level, &mut xp);
            }
        }
        (xp as i32).max(0)
    }

    /// Vanilla `ExperienceOrb.repairPlayerItems`: `slots` are the stacks of `EquipmentSlot.VALUES` (main hand, off hand,
    /// feet, legs, chest, head). One damaged stack that carries a `repair_with_xp` enchantment (Mending) is picked with
    /// `random.nextInt(candidates)`, repaired by the modified xp amount (`2 * amount` for Mending, capped at its damage) and the
    /// xp not spent (`amount - repair * amount / modified`, integer arithmetic) goes on to the next pick. Returns the xp left
    /// for the player. `on_repair(slot, repair, xp_used)` runs before each repair is applied; returning false stops with `amount`.
    pub fn repair_player_items<R: pumpkin_util::random::RandomImpl>(
        slots: &mut [ItemStack],
        mut amount: i32,
        random: &mut R,
        mut on_repair: impl FnMut(usize, i32, i32) -> bool,
    ) -> i32 {
        loop {
            let mut candidates: Vec<usize> = Vec::new();
            for (i, stack) in slots.iter().enumerate() {
                if stack.is_empty() || !(stack.is_damageable() && stack.get_damage() > 0) {
                    continue;
                }
                if let Some(enchantments) = stack.get_data_component::<EnchantmentsImpl>() {
                    for (enchantment, _) in enchantments.enchantment.iter() {
                        if !enchantment.effects.repair_with_xp.is_empty() {
                            candidates.push(i);
                        }
                    }
                }
            }
            if candidates.is_empty() {
                return amount;
            }
            let pick = candidates[random.next_bounded_i32(candidates.len() as i32) as usize];
            let stack = &mut slots[pick];
            let modified =
                (Self::modify_durability_to_repair_from_xp(stack, amount as f32) as i32).max(0);
            let damage = stack.get_damage();
            let repair = modified.min(damage);
            if repair > 0 {
                let used = amount.wrapping_sub(repair.wrapping_mul(amount) / modified);
                if !on_repair(pick, repair, amount - used) {
                    return amount;
                }
            }
            stack.set_damage_value(damage - repair);
            if repair <= 0 {
                return 0;
            }
            let remaining = amount.wrapping_sub(repair.wrapping_mul(amount) / modified);
            if remaining <= 0 {
                return 0;
            }
            amount = remaining;
        }
    }

    /// Modifies durability to repair from experience using data-driven effects (e.g. Mending).
    #[must_use]
    pub fn modify_durability_to_repair_from_xp(item: &ItemStack, base_repair: f32) -> f32 {
        let mut repair = base_repair;
        if let Some(enchantments) = item.get_data_component::<EnchantmentsImpl>() {
            for (enchantment, level) in enchantments.enchantment.iter() {
                enchantment.modify_durability_to_repair_from_xp(*level, &mut repair);
            }
        }
        repair
    }

    /// Modifies trident return acceleration using data-driven effects (e.g. Loyalty).
    #[must_use]
    pub fn modify_trident_return_acceleration(trident: &ItemStack, base_accel: f32) -> f32 {
        let mut accel = base_accel;
        if let Some(enchantments) = trident.get_data_component::<EnchantmentsImpl>() {
            for (enchantment, level) in enchantments.enchantment.iter() {
                enchantment.modify_trident_return_to_owner_acceleration(*level, &mut accel);
            }
        }
        accel
    }

    /// Modifies trident spin attack strength using data-driven effects (e.g. Riptide).
    #[must_use]
    pub fn modify_trident_spin_attack_strength(trident: &ItemStack, base_strength: f32) -> f32 {
        let mut strength = base_strength;
        if let Some(enchantments) = trident.get_data_component::<EnchantmentsImpl>() {
            for (enchantment, level) in enchantments.enchantment.iter() {
                enchantment.modify_trident_spin_attack_strength(*level, &mut strength);
            }
        }
        strength
    }

    /// Modifies fishing time reduction using data-driven effects (e.g. Lure).
    #[must_use]
    pub fn modify_fishing_time_reduction(rod: &ItemStack, base_reduction: f32) -> f32 {
        let mut reduction = base_reduction;
        if let Some(enchantments) = rod.get_data_component::<EnchantmentsImpl>() {
            for (enchantment, level) in enchantments.enchantment.iter() {
                enchantment.modify_fishing_time_reduction(*level, &mut reduction);
            }
        }
        reduction
    }

    /// Modifies fishing luck bonus using data-driven effects (e.g. Luck of the Sea).
    #[must_use]
    pub fn modify_fishing_luck_bonus(rod: &ItemStack, base_luck: f32) -> f32 {
        let mut luck = base_luck;
        if let Some(enchantments) = rod.get_data_component::<EnchantmentsImpl>() {
            for (enchantment, level) in enchantments.enchantment.iter() {
                enchantment.modify_fishing_luck_bonus(*level, &mut luck);
            }
        }
        luck
    }

    /// Modifies damage protection across equipped armor items.
    #[must_use]
    pub fn modify_damage_protection<'a>(
        armor_items: impl IntoIterator<Item = &'a ItemStack>,
        base_protection: f32,
    ) -> f32 {
        let mut protection = base_protection;
        for item in armor_items {
            if let Some(enchantments) = item.get_data_component::<EnchantmentsImpl>() {
                for (enchantment, level) in enchantments.enchantment.iter() {
                    for effect in enchantment.effects.damage_protection {
                        protection = effect.effect.process(*level, protection);
                    }
                }
            }
        }
        protection
    }

    /// Applies location-changed enchantment effects (e.g. Frost Walker replacing water with frosted ice).
    pub fn on_location_changed(
        entity: &Entity,
        item: &ItemStack,
        position: pumpkin_util::math::vector3::Vector3<f64>,
    ) {
        let world = entity.world.load_full();
        Self::run_iteration_on_item(item, |enchantment, level| {
            for conditional_effect in enchantment.effects.location_changed {
                conditional_effect
                    .effect
                    .apply(&world, level, None, Some(entity), position);
            }
        });
    }

    /// Applies hit-block enchantment effects.
    pub fn on_hit_block(
        weapon: &ItemStack,
        projectile_entity: &Entity,
        position: pumpkin_util::math::vector3::Vector3<f64>,
    ) {
        let world = projectile_entity.world.load_full();
        Self::run_iteration_on_item(weapon, |enchantment, level| {
            for conditional_effect in enchantment.effects.hit_block {
                conditional_effect.effect.apply(
                    &world,
                    level,
                    None,
                    Some(projectile_entity),
                    position,
                );
            }
        });
    }
}
