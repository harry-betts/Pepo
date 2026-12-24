use crate::entity::projectile::owner::ProjectileOwner;
use std::sync::atomic::AtomicBool;

use pumpkin_util::math::vector3::Vector3;

use crate::{
    entity::{
        Entity, EntityBase,
        projectile::{ProjectileHit, ThrownItemEntity, fireball::INITIAL_ACCELERATION_POWER},
    },
    server::Server,
};

const GRAVITY: f64 = 0.0;

pub struct SmallFireballEntity {
    pub thrown: ThrownItemEntity,
}

impl SmallFireballEntity {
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

impl EntityBase for SmallFireballEntity {
    fn get_projectile_owner(&self) -> Option<&ProjectileOwner> {
        Some(&self.thrown.owner)
    }

    fn write_custom_nbt(&self, nbt: &mut pumpkin_nbt::compound::NbtCompound) {
        crate::entity::projectile::write_item_key(
            nbt,
            &pumpkin_data::item_stack::ItemStack::new(1, &pumpkin_data::item::Item::FIRE_CHARGE),
        );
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
        // vanilla `AbstractHurtingProjectile.tick` (`shouldBurn`): `igniteForSeconds(1)` after the base tick
        self.get_entity()
            .fire_ticks
            .store(20, std::sync::atomic::Ordering::Relaxed);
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
        match hit {
            ProjectileHit::Entity { ref entity, .. } => {
                // vanilla `SmallFireball.onHitEntity`: ignite for 5 s, restore the old fire ticks when the hit does no damage
                let remaining_fire_ticks = entity
                    .get_entity()
                    .fire_ticks
                    .load(std::sync::atomic::Ordering::Relaxed);
                entity.get_entity().set_on_fire_for(5.0);
                // vanilla `damageSources().fireball(this, owner)`
                let owner = self.get_owner_entity();
                if entity.damage_with_context(
                    entity.as_ref(),
                    5.0,
                    pumpkin_data::damage::DamageType::FIREBALL,
                    None,
                    Some(self),
                    owner.as_deref(),
                ) {
                    crate::enchantment::EnchantmentHelper::do_post_attack_effects(
                        entity.as_ref(),
                        owner.as_deref(),
                        Some(self),
                        pumpkin_data::damage::DamageType::FIREBALL,
                    );
                } else {
                    entity
                        .get_entity()
                        .fire_ticks
                        .store(remaining_fire_ticks, std::sync::atomic::Ordering::Relaxed);
                }
            }
            ProjectileHit::Block { pos, face, .. } => {
                // Try to place fire
                let block_to_place = match face {
                    pumpkin_data::BlockDirection::Up => pos.up(),
                    pumpkin_data::BlockDirection::Down => pos.down(),
                    pumpkin_data::BlockDirection::North => pos.north(),
                    pumpkin_data::BlockDirection::South => pos.south(),
                    pumpkin_data::BlockDirection::West => pos.west(),
                    pumpkin_data::BlockDirection::East => pos.east(),
                };
                let world = self.get_entity().world.load();
                // Vanilla `SmallFireball.onHitBlock` only places fire into an empty block.
                if !world.get_block_state(&block_to_place).is_air() {
                    return;
                }
                let fire_state = pumpkin_data::Block::FIRE.default_state.id;
                world.set_block_state(
                    &block_to_place,
                    fire_state,
                    pumpkin_world::world::BlockFlags::NOTIFY_ALL,
                );
            }
        }
    }
}
