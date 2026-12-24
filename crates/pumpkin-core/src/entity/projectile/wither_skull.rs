use crate::entity::projectile::owner::ProjectileOwner;
use pumpkin_data::tag::Taggable;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use pumpkin_data::{damage::DamageType, effect::StatusEffect, potion::Effect, tracked_data};
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_util::{Difficulty, math::vector3::Vector3};

use crate::{
    entity::{
        Entity, EntityBase,
        projectile::{ProjectileHit, ThrownItemEntity},
    },
    server::Server,
    world::{ExplosionInteraction, explosion::ExplosionDamageCalculator},
};

/// Vanilla `WitherSkull.getBlockExplosionResistance`: a dangerous (blue) skull caps the resistance of a block the wither may destroy at 0.8.
struct DangerousSkullBlast;

impl ExplosionDamageCalculator for DangerousSkullBlast {
    fn get_block_explosion_resistance(
        &self,
        _explosion: &crate::world::explosion::Explosion,
        _world: &crate::world::World,
        _pos: &pumpkin_util::math::position::BlockPos,
        block: &pumpkin_data::Block,
        fluid: &pumpkin_data::fluid::FluidState,
    ) -> Option<f32> {
        if block.default_state.is_air() && fluid.is_empty {
            return None;
        }
        let resistance = fluid.blast_resistance.max(block.blast_resistance);
        Some(
            if block.has_tag(&pumpkin_data::tag::Block::MINECRAFT_WITHER_IMMUNE) {
                resistance
            } else {
                resistance.min(0.8)
            },
        )
    }
}

const INITIAL_ACCELERATION_POWER: f64 = 0.1;

const GRAVITY: f64 = 0.0;

pub struct WitherSkullEntity {
    pub thrown: ThrownItemEntity,
    pub dangerous: AtomicBool,
    pub acceleration_power: AtomicU64,
}

impl WitherSkullEntity {
    #[must_use]
    pub const fn new(entity: Entity) -> Self {
        let thrown = ThrownItemEntity {
            entity,
            owner: ProjectileOwner::none(),
            collides_with_projectiles: false,
            has_hit: AtomicBool::new(false),
            gravity: GRAVITY,
        };

        Self {
            thrown,
            dangerous: AtomicBool::new(false),
            acceleration_power: AtomicU64::new(INITIAL_ACCELERATION_POWER.to_bits()),
        }
    }

    #[must_use]
    pub fn new_shot(
        entity: Entity,
        shooter: &Entity,
        dangerous: bool,
        direction: Vector3<f64>,
    ) -> Self {
        let thrown = ThrownItemEntity::new(entity, shooter, GRAVITY);
        // vanilla `AbstractHurtingProjectile(type, owner, direction)`: the first motion is the direction scaled by the acceleration power
        let speed = INITIAL_ACCELERATION_POWER;
        let vel = direction.normalize().multiply(speed, speed, speed);
        thrown.entity.velocity.store(vel);

        let len = vel.horizontal_length();
        thrown.entity.set_rotation(
            vel.x.atan2(vel.z) as f32 * 57.295_776,
            vel.y.atan2(len) as f32 * 57.295_776,
        );

        Self {
            thrown,
            dangerous: AtomicBool::new(dangerous),
            acceleration_power: AtomicU64::new(INITIAL_ACCELERATION_POWER.to_bits()),
        }
    }

    #[must_use]
    pub fn is_dangerous(&self) -> bool {
        self.dangerous.load(Ordering::Relaxed)
    }

    pub fn set_dangerous(&self, dangerous: bool) {
        self.dangerous.store(dangerous, Ordering::Relaxed);
        self.thrown
            .entity
            .set_synced_data(tracked_data::wither_skull::DATA_DANGEROUS, dangerous);
    }
}

impl WitherSkullEntity {
    fn explode_at(&self, hit_pos: Vector3<f64>) {
        let world = self.get_entity().world.load();
        // the skull is the explosion's source and its owner the cause
        let block_interaction = world.get_block_interaction(ExplosionInteraction::Mob);
        let mut explosion =
            crate::world::Explosion::new(1.0, hit_pos, block_interaction).from_mob();
        if self.is_dangerous() {
            explosion = explosion.with_damage_calculator(Arc::new(DangerousSkullBlast));
        }
        if let Some(this) = world.get_entity_by_id(self.get_entity().entity_id) {
            explosion = explosion.with_direct_source(this);
        }
        if let Some(owner) = self.get_owner_entity() {
            explosion = explosion.with_owner(owner);
        }
        world.run_explosion(&explosion, hit_pos, 1.0);
    }
}

impl EntityBase for WitherSkullEntity {
    fn get_projectile_owner(&self) -> Option<&ProjectileOwner> {
        Some(&self.thrown.owner)
    }

    fn write_custom_nbt(&self, nbt: &mut NbtCompound) {
        nbt.put_bool("dangerous", self.is_dangerous());
        nbt.put_double(
            "acceleration_power",
            f64::from_bits(self.acceleration_power.load(Ordering::Relaxed)),
        );
    }

    fn read_custom_nbt(&self, nbt: &NbtCompound) {
        if let Some(dangerous) = nbt.get_bool("dangerous") {
            self.dangerous.store(dangerous, Ordering::Relaxed);
        }
        if let Some(accel) = nbt
            .get_double("acceleration_power")
            .or_else(|| nbt.get_double("power"))
        {
            self.acceleration_power
                .store(accel.to_bits(), Ordering::Relaxed);
        }
    }

    fn init_data_tracker(&self) {
        let entity = self.get_entity();
        entity.set_synced_data(
            tracked_data::wither_skull::DATA_DANGEROUS,
            self.is_dangerous(),
        );
    }

    fn tick(&self, caller: &dyn EntityBase, _server: &Server) {
        // vanilla `Entity.baseTick` counts the portal cooldown down for every entity
        self.get_entity().tick_portal_cooldown();
        // vanilla `AbstractHurtingProjectile.tick`: `(motion + normalize(motion) * power) * inertia`, `WitherSkull.getInertia` is 0.73 for a
        // dangerous skull and 0.95 otherwise (0.8 in water)
        if self.thrown.is_too_high() {
            let entity = self.get_entity();
            self.explode_at(entity.pos.load());
            entity.remove();
            return;
        }
        let inertia = if self.is_dangerous() { 0.73 } else { 0.95 };
        self.thrown.process_hurting_tick(
            caller,
            f64::from_bits(self.acceleration_power.load(Ordering::Relaxed)),
            inertia,
        );
    }

    fn get_entity(&self) -> &Entity {
        self.thrown.get_entity()
    }

    fn get_living_entity(&self) -> Option<&crate::entity::living::LivingEntity> {
        None
    }

    fn cast_any(&self) -> &dyn std::any::Any {
        self
    }

    fn on_hit(&self, hit: ProjectileHit) {
        let world = self.get_entity().world.load();

        if let ProjectileHit::Entity { ref entity, .. } = hit {
            let difficulty = world.level_info.load().difficulty;

            // vanilla `WitherSkull.onHitEntity`: with a living owner the hit is `witherSkull` damage 8 (a successful hit heals the owner by 5),
            // without one it is plain `magic` damage 5; the wither effect comes only after a successful hit
            let owner = self.get_owner_entity();
            let hurt = owner
                .as_ref()
                .filter(|o| o.get_living_entity().is_some())
                .map_or_else(
                    || {
                        entity.damage_with_context(
                            entity.as_ref(),
                            5.0,
                            DamageType::MAGIC,
                            None,
                            None,
                            None,
                        )
                    },
                    |owner| {
                        let hurt = entity.damage_with_context(
                            entity.as_ref(),
                            8.0,
                            DamageType::WITHER_SKULL,
                            None,
                            Some(self),
                            Some(owner.as_ref()),
                        );
                        if hurt && let Some(owner_living) = owner.get_living_entity() {
                            if entity.get_entity().is_alive() {
                                crate::enchantment::EnchantmentHelper::do_post_attack_effects(
                                    entity.as_ref(),
                                    Some(owner.as_ref()),
                                    Some(self),
                                    DamageType::WITHER_SKULL,
                                );
                            }
                            owner_living.heal(5.0);
                        }
                        hurt
                    },
                );

            if hurt && let Some(living) = entity.get_living_entity() {
                let duration = match difficulty {
                    Difficulty::Hard => 800,   // 40 seconds
                    Difficulty::Normal => 200, // 10 seconds
                    Difficulty::Easy | Difficulty::Peaceful => 0,
                };

                if duration > 0 {
                    let effect = Effect {
                        effect_type: &StatusEffect::WITHER,
                        duration,
                        amplifier: 1,
                        ambient: false,
                        show_particles: true,
                        show_icon: true,
                        blend: true,
                    };
                    if let Some(player) = entity.get_player() {
                        player.add_effect(effect);
                    } else {
                        living.add_effect(effect);
                    }
                }
            }
        }

        self.explode_at(hit.hit_pos());
    }
}
