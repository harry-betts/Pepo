use crate::entity::projectile::owner::ProjectileOwner;
use std::sync::atomic::AtomicBool;

use pumpkin_data::effect::StatusEffect;
use pumpkin_data::item::Item;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_util::math::vector3::Vector3;
use uuid::Uuid;

use crate::{
    entity::{
        Entity, EntityBase,
        projectile::{ProjectileHit, ThrownItemEntity, fireball::INITIAL_ACCELERATION_POWER},
    },
    server::Server,
};

const GRAVITY: f64 = 0.0;

/// Vanilla `DragonFireball`: on impact leaves a dragon-breath style `AreaEffectCloud` dealing instant damage.
pub struct DragonFireballEntity {
    pub thrown: ThrownItemEntity,
}

impl DragonFireballEntity {
    #[must_use]
    pub const fn new(entity: Entity) -> Self {
        let thrown = ThrownItemEntity {
            entity,
            owner: ProjectileOwner::none(),
            collides_with_projectiles: false,
            has_hit: AtomicBool::new(false),
            gravity: GRAVITY,
        };
        Self { thrown }
    }

    #[must_use]
    pub fn new_shot(entity: Entity, shooter: &Entity, direction: Vector3<f64>) -> Self {
        let thrown = ThrownItemEntity::new(entity, shooter, GRAVITY);
        let accel = INITIAL_ACCELERATION_POWER;
        thrown
            .entity
            .velocity
            .store(direction.normalize().multiply(accel, accel, accel));
        Self { thrown }
    }
}

impl EntityBase for DragonFireballEntity {
    fn get_projectile_owner(&self) -> Option<&ProjectileOwner> {
        Some(&self.thrown.owner)
    }

    fn write_custom_nbt(&self, nbt: &mut pumpkin_nbt::compound::NbtCompound) {
        nbt.put_double("acceleration_power", INITIAL_ACCELERATION_POWER);
    }

    fn tick(&self, caller: &dyn EntityBase, _server: &Server) {
        // vanilla `Entity.baseTick` counts the portal cooldown down for every entity
        self.get_entity().tick_portal_cooldown();
        // vanilla `SmallFireball`/`DragonFireball` are `AbstractHurtingProjectile`s (acceleration 0.1, inertia 0.95)
        if self.thrown.is_too_high() {
            self.get_entity().remove();
            return;
        }
        self.thrown.process_hurting_tick(
            caller,
            crate::entity::projectile::fireball::INITIAL_ACCELERATION_POWER,
            crate::entity::projectile::fireball::AIR_INERTIA,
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
        // Hitting the owner does nothing.
        if let ProjectileHit::Entity { ref entity, .. } = hit
            && self.thrown.owner.matches(entity.get_entity())
        {
            return;
        }
        let world = self.get_entity().world.load();
        let pos = hit.hit_pos();
        let cloud_entity = Entity::from_uuid(
            Uuid::new_v4(),
            world.clone(),
            pos,
            &pumpkin_data::entity::EntityType::AREA_EFFECT_CLOUD,
        );
        let radius = 3.0f32;
        let duration = 600;
        let cloud = crate::entity::area_effect_cloud::AreaEffectCloudEntity::create(
            cloud_entity,
            ItemStack::new(0, &Item::GLASS_BOTTLE),
            vec![(&StatusEffect::INSTANT_DAMAGE, 1, 1, false, true, true)],
            duration,
            radius,
            20,
            // vanilla `DragonFireball` never calls `setWaitTime`: the `AreaEffectCloud` default is 20 ticks
            20,
            0.0,
            0,
        );
        // vanilla `setRadiusPerTick((7 - radius) / duration)`: the cloud grows
        if let Some(c) = cloud
            .cast_any()
            .downcast_ref::<crate::entity::area_effect_cloud::AreaEffectCloudEntity>()
        {
            *c.radius_on_tick
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) =
                (7.0 - radius) / duration as f32;
        }
        world.spawn_entity(cloud);
    }
}
