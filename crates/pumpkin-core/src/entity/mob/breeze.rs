use crate::entity::EntityBase;
use crate::entity::ai::brain::{Brain, memory::PackedMemories, memory::types};
use crate::entity::ai::pathfinder::node::PathType;
use crate::entity::projectile_deflection::{ProjectileDeflection, default_deflection};
use pumpkin_data::damage::DamageType;
use pumpkin_data::sound::Sound;
use std::sync::Arc;

use pumpkin_data::entity::EntityType;

use crate::entity::{
    Entity,
    mob::{Mob, MobEntity, breeze_ai},
};

/// Vanilla `Breeze.getMaxHeadYRot` / `getHeadRotSpeed`.
const MAX_HEAD_Y_ROT: f32 = 30.0;
const HEAD_ROT_SPEED: f32 = 25.0;

/// A wind-charge shooting mob of the trial chambers, driven by a brain (`BreezeAi`).
pub struct BreezeEntity {
    pub mob_entity: MobEntity,
}

impl BreezeEntity {
    pub fn new(entity: Entity) -> Arc<Self> {
        let mut mob_entity = MobEntity::new(entity);
        {
            let navigator = mob_entity
                .navigator
                .get_mut()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            navigator.set_pathfinding_malus(PathType::DangerTrapdoor, -1.0);
            navigator.set_pathfinding_malus(PathType::DamageFire, -1.0);
        }
        Arc::new(Self { mob_entity })
    }
}

impl Mob for BreezeEntity {
    fn cause_fall_damage(
        &self,
        caller: &dyn EntityBase,
        fall_distance: f32,
        damage_modifier: f32,
        damage_type: DamageType,
    ) -> bool {
        if fall_distance > 3.0 {
            caller.play_entity_sound(Sound::EntityBreezeLand, 1.0, 1.0);
        }
        self.mob_entity.living_entity.cause_fall_damage(
            caller,
            fall_distance,
            damage_modifier,
            damage_type,
        )
    }

    fn get_mob_entity(&self) -> &MobEntity {
        &self.mob_entity
    }

    fn make_brain(&self, packed: &PackedMemories) -> Brain {
        breeze_ai::make_brain(self, packed)
    }

    fn custom_server_ai_step(&self, _caller: &dyn EntityBase) {
        self.mob_entity.tick_brain(self);
        let attack_target = self.mob_entity.with_brain(self, |brain| {
            breeze_ai::update_activity(brain);
            brain.get(types::ATTACK_TARGET).cloned()
        });
        // `getTarget` reads the brain's attack target.
        self.mob_entity.set_target(attack_target);
    }

    /// Vanilla `Breeze.canAttack`: players and iron golems only.
    fn can_attack(&self, target: &dyn EntityBase) -> bool {
        let entity_type = target.get_entity().entity_type;
        (entity_type == &EntityType::PLAYER || entity_type == &EntityType::IRON_GOLEM)
            && self.can_attack_base(target)
    }

    fn get_max_look_yaw_change(&self) -> f32 {
        HEAD_ROT_SPEED
    }

    fn get_max_head_rotation(&self) -> f32 {
        MAX_HEAD_Y_ROT
    }

    /// Vanilla `Breeze.isInvulnerableTo`: damage caused by another breeze.
    fn pre_damage_with_context(
        &self,
        damage_type: DamageType,
        source: Option<&dyn EntityBase>,
        cause: Option<&dyn EntityBase>,
    ) -> bool {
        if cause.is_some_and(|cause| cause.get_entity().entity_type == &EntityType::BREEZE) {
            return false;
        }
        self.pre_damage(damage_type, source)
    }
}
