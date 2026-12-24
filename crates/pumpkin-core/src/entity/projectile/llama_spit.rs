use crate::entity::projectile::owner::ProjectileOwner;
use std::sync::atomic::{AtomicBool, Ordering};

use pumpkin_data::damage::DamageType;
use pumpkin_util::math::vector3::Vector3;

use crate::{
    entity::{
        Entity, EntityBase,
        living::LivingEntity,
        projectile::{ProjectileHit, ThrownItemEntity},
    },
    server::Server,
};

pub const LLAMA_SPIT_GRAVITY: f64 = 0.06;

pub struct LlamaSpitEntity {
    pub thrown: ThrownItemEntity,
}

impl LlamaSpitEntity {
    #[must_use]
    pub const fn new(entity: Entity) -> Self {
        let thrown = ThrownItemEntity {
            entity,
            owner: ProjectileOwner::none(),
            collides_with_projectiles: false,
            has_hit: AtomicBool::new(false),
            gravity: 0.0,
        };

        Self { thrown }
    }

    #[must_use]
    pub fn new_shot(entity: Entity, shooter: &Entity) -> Self {
        let owner_pos = shooter.pos.load();
        let body_yaw_rad = f64::from(shooter.body_yaw.load()).to_radians();
        let bb_width = f64::from(shooter.entity_dimension.load().width);
        let offset = f64::midpoint(bb_width, 1.0);
        let x = owner_pos.x - offset * body_yaw_rad.sin();
        let y = owner_pos.y + shooter.get_eye_height() - 0.1;
        let z = owner_pos.z + offset * body_yaw_rad.cos();
        entity.set_pos(Vector3::new(x, y, z));

        let thrown = ThrownItemEntity {
            entity,
            owner: ProjectileOwner::new(Some(shooter)),
            collides_with_projectiles: false,
            has_hit: AtomicBool::new(false),
            gravity: 0.0,
        };

        Self { thrown }
    }
}

impl EntityBase for LlamaSpitEntity {
    fn get_projectile_owner(&self) -> Option<&ProjectileOwner> {
        Some(&self.thrown.owner)
    }

    fn tick(&self, caller: &dyn EntityBase, _server: &Server) {
        // vanilla `Entity.baseTick` counts the portal cooldown down for every entity
        self.get_entity().tick_portal_cooldown();
        if self.get_entity().touching_water.load(Ordering::Relaxed) {
            self.get_entity().remove();
            return;
        }
        // vanilla `LlamaSpit.tick`: move with the current delta first (hit scan over that move), only then drag 0.99 and gravity
        // 0.06 for the next tick; the generic tick therefore runs without gravity and with inertia 1
        self.thrown.process_tick_with_inertia(caller, Some(1.0));
        let entity = self.get_entity();
        if entity.is_alive() {
            let mut velocity = entity.velocity.load();
            let drag = f64::from(0.99f32);
            velocity = velocity.multiply(drag, drag, drag);
            if !entity.has_no_gravity() {
                velocity.y -= LLAMA_SPIT_GRAVITY;
            }
            entity.velocity.store(velocity);
        }
    }

    fn get_entity(&self) -> &Entity {
        self.thrown.get_entity()
    }

    fn get_living_entity(&self) -> Option<&LivingEntity> {
        None
    }

    fn cast_any(&self) -> &dyn std::any::Any {
        self
    }

    fn on_hit(&self, hit: ProjectileHit) {
        if let ProjectileHit::Entity {
            ref entity,
            hit_pos,
            ..
        } = hit
        {
            let world = self.get_entity().world.load();
            let owner = self.thrown.owner.get(&world);

            // Vanilla `LlamaSpit.onHitEntity`: only a living owner makes the spit hurt.
            if owner
                .as_deref()
                .is_some_and(|owner| owner.get_living_entity().is_some())
                && entity.damage_with_context(
                    entity.as_ref(),
                    1.0,
                    DamageType::SPIT,
                    Some(hit_pos),
                    Some(self.get_entity()),
                    owner.as_deref(),
                )
            {
                crate::enchantment::EnchantmentHelper::do_post_attack_effects(
                    entity.as_ref(),
                    owner.as_deref(),
                    Some(self),
                    DamageType::SPIT,
                );
            }
        }
    }
}
