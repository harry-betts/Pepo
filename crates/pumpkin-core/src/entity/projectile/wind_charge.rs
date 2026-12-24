use crate::entity::projectile::owner::ProjectileOwner;
use pumpkin_data::damage::DamageType;
use pumpkin_data::tag;
use pumpkin_util::math::vector3::Vector3;
use std::sync::LazyLock;
use std::{
    f64,
    sync::{
        Arc,
        atomic::{AtomicU8, Ordering},
    },
};

use crate::{
    entity::{
        Entity, EntityBase,
        living::LivingEntity,
        projectile::{ProjectileHit, ThrownItemEntity},
        projectile_deflection::ProjectileDeflectionType,
    },
    server::Server,
    world::SimpleExplosionDamageCalculator,
};

const DEFAULT_DEFLECT_COOLDOWN: u8 = 5;
pub const WIND_CHARGE_GRAVITY: f64 = 0.0;
/// Vanilla `AbstractHurtingProjectile.accelerationPower` default.
const ACCELERATION_POWER: f64 = 0.1;

enum WindChargeKind {
    Normal { deflect_cooldown: AtomicU8 },
    Breeze,
}

pub struct WindChargeEntity {
    kind: WindChargeKind,
    thrown_item_entity: ThrownItemEntity,
}

pub static WIND_CHARGE_EXPLOSION_DAMAGE_CALCULATOR: LazyLock<Arc<SimpleExplosionDamageCalculator>> =
    LazyLock::new(|| {
        Arc::new(SimpleExplosionDamageCalculator::new(
            true,
            false,
            Some(1.22),
            Some(&tag::Block::MINECRAFT_BLOCKS_WIND_CHARGE_EXPLOSIONS),
        ))
    });

pub static BREEZE_WIND_CHARGE_EXPLOSION_DAMAGE_CALCULATOR: LazyLock<
    Arc<SimpleExplosionDamageCalculator>,
> = LazyLock::new(|| {
    Arc::new(SimpleExplosionDamageCalculator::new(
        true,
        false,
        None,
        Some(&tag::Block::MINECRAFT_BLOCKS_WIND_CHARGE_EXPLOSIONS),
    ))
});

impl WindChargeEntity {
    #[must_use]
    pub const fn new_normal(thrown_item_entity: ThrownItemEntity) -> Self {
        Self {
            kind: WindChargeKind::Normal {
                deflect_cooldown: AtomicU8::new(DEFAULT_DEFLECT_COOLDOWN),
            },
            thrown_item_entity,
        }
    }

    #[must_use]
    pub const fn new_breeze(thrown_item_entity: ThrownItemEntity) -> Self {
        Self {
            kind: WindChargeKind::Breeze,
            thrown_item_entity,
        }
    }

    pub const fn deflect_cooldown(&self) -> Option<&AtomicU8> {
        if let WindChargeKind::Normal {
            deflect_cooldown, ..
        } = &self.kind
        {
            Some(deflect_cooldown)
        } else {
            None
        }
    }

    pub fn create_explosion(&self, position: Vector3<f64>) {
        let world = self.get_entity().world.load();
        let (power, calculator, sound, is_normal) = match self.kind {
            WindChargeKind::Normal { .. } => (
                1.2,
                WIND_CHARGE_EXPLOSION_DAMAGE_CALCULATOR.clone(),
                pumpkin_data::sound::Sound::EntityWindChargeWindBurst,
                true,
            ),
            WindChargeKind::Breeze => (
                3.0,
                BREEZE_WIND_CHARGE_EXPLOSION_DAMAGE_CALCULATOR.clone(),
                pumpkin_data::sound::Sound::EntityBreezeWindBurst,
                false,
            ),
        };
        let mut explosion = crate::world::Explosion::new(
            power,
            position,
            world.get_block_interaction(crate::world::ExplosionInteraction::Trigger),
        )
        .with_damage_calculator(calculator)
        .with_particles_and_sound(
            pumpkin_data::particle::Particle::GustEmitterSmall,
            pumpkin_data::particle::Particle::GustEmitterLarge,
            sound,
        );
        explosion = if is_normal {
            explosion.from_wind_charge()
        } else {
            explosion.from_breeze_charge()
        };
        // vanilla `AbstractWindCharge.explode`: `level.explode(this, ...)`, so the charge is the explosion's direct source
        // (the `fall_after_explosion` cause, e.g. `adventure/who_needs_rockets`, and the source excluded from the blast)
        if let Some(this) = world.get_entity_by_id(self.get_entity().entity_id) {
            explosion = explosion.with_direct_source(this);
        }
        world.run_explosion(&explosion, position, power);
    }

    pub fn deflect(
        &mut self,
        deflection: &ProjectileDeflectionType,
        deflector: Option<&dyn EntityBase>,
    ) -> bool {
        if let Some(cooldown) = self.deflect_cooldown()
            && cooldown.load(Ordering::Relaxed) > 0
        {
            return false;
        }

        deflection.deflect(self, deflector);
        true
    }
}

impl EntityBase for WindChargeEntity {
    fn get_projectile_owner(&self) -> Option<&ProjectileOwner> {
        Some(&self.thrown_item_entity.owner)
    }

    fn write_custom_nbt(&self, nbt: &mut pumpkin_nbt::compound::NbtCompound) {
        nbt.put_double("acceleration_power", ACCELERATION_POWER);
    }

    fn tick(&self, caller: &dyn EntityBase, _server: &Server) {
        // vanilla `Entity.baseTick` counts the portal cooldown down for every entity
        self.get_entity().tick_portal_cooldown();
        // Vanilla `AbstractHurtingProjectile.applyInertia`: `delta = (delta + delta.normalize() * accelerationPower) * inertia`
        // with the default `accelerationPower` 0.1 and the wind charge inertia (and liquid inertia) of 1.0, so a wind charge
        // speeds up by 0.1 per tick and has no drag.
        let entity = self.get_entity();
        if self.thrown_item_entity.is_too_high() {
            self.create_explosion(entity.pos.load());
            entity.remove();
            return;
        }
        let velocity = entity.velocity.load();
        let length = velocity.length();
        if length > 0.0 {
            let scale = ACCELERATION_POWER / length;
            entity.velocity.store(Vector3::new(
                velocity.x + velocity.x * scale,
                velocity.y + velocity.y * scale,
                velocity.z + velocity.z * scale,
            ));
        }
        self.thrown_item_entity
            .process_tick_with_inertia(caller, Some(1.0));

        if let Some(cooldown) = self.deflect_cooldown() {
            let cooldown_ticks = cooldown.load(Ordering::Relaxed);
            if cooldown_ticks > 0 {
                cooldown.store(cooldown_ticks - 1, Ordering::Relaxed);
            }
        }
    }

    fn get_entity(&self) -> &Entity {
        &self.thrown_item_entity.entity
    }

    fn get_living_entity(&self) -> Option<&LivingEntity> {
        None
    }

    fn cast_any(&self) -> &dyn std::any::Any {
        self
    }

    fn on_hit(&self, hit: ProjectileHit) {
        let hit_pos = hit.hit_pos();
        // vanilla `AbstractHurtingProjectile.tick` moves the projectile to the hit location before `onHit`
        self.get_entity().set_pos(hit_pos);
        // vanilla `AbstractWindCharge.onHitEntity` (also the breeze charge): 1 damage, then the burst
        if let ProjectileHit::Entity { ref entity, .. } = hit {
            let world = self.get_entity().world.load();
            let owner = self.thrown_item_entity.owner.get(&world);

            if entity.damage_with_context(
                entity.as_ref(),
                1.0,
                DamageType::WIND_CHARGE,
                Some(hit_pos),
                Some(self.get_entity()),
                owner.as_deref(),
            ) && entity.get_living_entity().is_some()
            {
                crate::enchantment::EnchantmentHelper::do_post_attack_effects(
                    entity.as_ref(),
                    owner.as_deref(),
                    Some(self),
                    DamageType::WIND_CHARGE,
                );
            }
        }
        // Vanilla `AbstractWindCharge.onHitBlock`: the burst is centred 0.25 in front of the face that was hit.
        let position = if let ProjectileHit::Block { face, .. } = &hit {
            let offset = face.to_offset();
            Vector3::new(
                f64::from(offset.x).mul_add(0.25, hit_pos.x),
                f64::from(offset.y).mul_add(0.25, hit_pos.y),
                f64::from(offset.z).mul_add(0.25, hit_pos.z),
            )
        } else {
            hit_pos
        };
        self.create_explosion(position);
    }
}
