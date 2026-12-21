use crate::entity::Entity;
use crate::entity::projectile::arrow::ArrowEntity;
use pumpkin_data::data_component_impl::EnchantmentsImpl;
use pumpkin_data::enchantment::{Enchantment, EnchantmentEntityEffect};
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::tag::{Tag, Taggable as _};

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
        super::engine::on_projectile_spawned(weapon, projectile_entity, None, None);
        if let Some(arrow) = arrow {
            super::engine::for_item(weapon, |_, _, compiled| {
                if compiled
                    .projectile_spawned
                    .iter()
                    .any(|entry| matches!(entry.effect, EnchantmentEntityEffect::Ignite { .. }))
                {
                    arrow.set_flame(true);
                }
            });
        }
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
    /// attacker) and the item source's effects, run for the attacker's main hand.
    pub fn on_post_attack_with_item_source(
        victim: &dyn crate::entity::EntityBase,
        weapon: Option<&ItemStack>,
        attacker: Option<&dyn crate::entity::EntityBase>,
        direct_entity: Option<&dyn crate::entity::EntityBase>,
        damage_type: pumpkin_data::damage::DamageType,
    ) {
        super::engine::do_post_attack_effects(
            &super::engine::DamageCtx {
                victim,
                attacker,
                direct: direct_entity,
                damage_type,
            },
            weapon,
        );
    }

    /// The weapon's post-attack effects against `victim` for an attack with the attacker's own hand (the victim's own
    /// equipment too).
    pub fn on_post_attack(
        attacker: &dyn crate::entity::EntityBase,
        victim: &dyn crate::entity::EntityBase,
        weapon: &ItemStack,
    ) {
        Self::on_post_attack_with_item_source(
            victim,
            Some(weapon),
            Some(attacker),
            Some(attacker),
            pumpkin_data::damage::DamageType::MOB_ATTACK,
        );
    }

    /// Vanilla `EnchantmentHelper.doPostPiercingAttackEffects` (Lunge): the `post_piercing_attack` effects of the user's
    /// main hand.
    pub fn on_post_piercing_attack(user: &dyn crate::entity::EntityBase) {
        let Some(living) = user.get_living_entity() else {
            return;
        };
        let weapon = living.held_item(user);
        super::engine::do_post_piercing_attack_effects(user, &weapon);
    }

    /// Computes projectile spread angle using the `projectile_spread` effects.
    #[must_use]
    pub fn process_projectile_spread(
        weapon: &ItemStack,
        shooter: &Entity,
        base_spread: f32,
    ) -> f32 {
        if !weapon.has_enchantments() {
            return base_spread;
        }
        super::engine::resolve(shooter).map_or(base_spread, |shooter| {
            super::engine::process_projectile_spread(weapon, shooter.as_ref(), base_spread)
        })
    }

    /// Computes the projectile count using the `projectile_count` effects.
    #[must_use]
    pub fn process_projectile_count(
        weapon: &ItemStack,
        shooter: &Entity,
        base_count: usize,
    ) -> usize {
        if !weapon.has_enchantments() {
            return base_count;
        }
        let count = super::engine::resolve(shooter).map_or(base_count as f32, |shooter| {
            super::engine::process_projectile_count(weapon, shooter.as_ref(), base_count as f32)
        });
        count.max(0.0) as usize
    }

    /// Computes the projectile piercing level using the `projectile_piercing` effects.
    #[must_use]
    pub fn process_projectile_piercing(
        weapon: &ItemStack,
        ammo: &ItemStack,
        base_piercing: u8,
    ) -> u8 {
        super::engine::process_projectile_piercing(weapon, ammo, None, f32::from(base_piercing))
            as u8
    }

    /// Computes the ammo use using the `ammo_use` effects (e.g. Infinity: `requirements` match the ammo item).
    #[must_use]
    pub fn process_ammo_use(weapon: &ItemStack, projectile: &ItemStack, base_ammo: i32) -> i32 {
        super::engine::process_ammo_use(weapon, projectile, None, base_ammo as f32) as i32
    }

    /// Modifies crossbow charge time (ticks) using the `crossbow_charge_time` effects (seconds).
    #[must_use]
    pub fn modify_crossbow_charge_time(weapon: &ItemStack, base_ticks: i32) -> i32 {
        let seconds = super::engine::modify_crossbow_charge_time(weapon, base_ticks as f32 / 20.0);
        ((seconds * 20.0) as i32).max(0)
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
                // vanilla `getRandomItemWith(REPAIR_WITH_XP, ..)`: one candidate per stack
                if super::engine::has_repair_with_xp(stack) {
                    candidates.push(i);
                }
            }
            if candidates.is_empty() {
                return amount;
            }
            let pick = candidates[random.next_bounded_i32(candidates.len() as i32) as usize];
            let stack = &mut slots[pick];
            let modified = (Self::modify_durability_to_repair_from_xp(stack, None, amount as f32)
                as i32)
                .max(0);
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

    /// Modifies the durability to repair from experience using the `repair_with_xp` effects (e.g. Mending).
    #[must_use]
    pub fn modify_durability_to_repair_from_xp(
        item: &ItemStack,
        world: Option<&crate::world::World>,
        base_repair: f32,
    ) -> f32 {
        super::engine::modify_durability_to_repair_from_xp(item, world, base_repair)
    }
}
