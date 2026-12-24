use crate::entity::projectile::owner::ProjectileOwner;
use std::sync::RwLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use pumpkin_data::item::Item;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_protocol::codec::item_stack_seralizer::ItemStackSerializer;
use pumpkin_util::math::atomic_f32::AtomicF32;
use pumpkin_util::math::vector3::Vector3;

use crate::{
    entity::{
        Entity, EntityBase,
        projectile::{ProjectileHit, ThrownItemEntity},
    },
    server::Server,
};

pub const MIN_CAMERA_DISTANCE_SQUARED: f32 = 12.25;
pub const INITIAL_ACCELERATION_POWER: f64 = 0.1;
pub const DEFLECTION_SCALE: f64 = 0.5;
pub const DEFAULT_EXPLOSION_POWER: f32 = 1.0;
pub const AIR_INERTIA: f64 = 0.95;
pub const WATER_INERTIA: f64 = 0.8;

pub struct FireballEntity {
    pub thrown: ThrownItemEntity,
    pub item_stack: RwLock<ItemStack>,
    pub acceleration_power: AtomicU64,
    pub explosion_power: AtomicF32,
}

impl FireballEntity {
    #[must_use]
    pub fn new(entity: Entity) -> Self {
        let thrown = ThrownItemEntity {
            entity,
            owner: ProjectileOwner::none(),
            collides_with_projectiles: false,
            has_hit: AtomicBool::new(false),
            gravity: 0.0,
        };

        Self {
            thrown,
            item_stack: RwLock::new(Self::get_default_item()),
            acceleration_power: AtomicU64::new(INITIAL_ACCELERATION_POWER.to_bits()),
            explosion_power: AtomicF32::new(DEFAULT_EXPLOSION_POWER),
        }
    }

    #[must_use]
    pub fn new_shot(entity: Entity, shooter: &Entity, direction: Vector3<f64>) -> Self {
        let thrown = ThrownItemEntity::new(entity, shooter, 0.0);
        let accel = INITIAL_ACCELERATION_POWER;
        let vel = direction.normalize().multiply(accel, accel, accel);
        thrown.entity.velocity.store(vel);

        Self {
            thrown,
            item_stack: RwLock::new(Self::get_default_item()),
            acceleration_power: AtomicU64::new(accel.to_bits()),
            explosion_power: AtomicF32::new(DEFAULT_EXPLOSION_POWER),
        }
    }

    #[must_use]
    pub fn new_directional(
        entity: Entity,
        direction: Vector3<f64>,
        acceleration_power: f64,
    ) -> Self {
        let thrown = ThrownItemEntity {
            entity,
            owner: ProjectileOwner::none(),
            collides_with_projectiles: false,
            has_hit: AtomicBool::new(false),
            gravity: 0.0,
        };
        let vel = direction.normalize().multiply(
            acceleration_power,
            acceleration_power,
            acceleration_power,
        );
        thrown.entity.velocity.store(vel);

        Self {
            thrown,
            item_stack: RwLock::new(Self::get_default_item()),
            acceleration_power: AtomicU64::new(acceleration_power.to_bits()),
            explosion_power: AtomicF32::new(DEFAULT_EXPLOSION_POWER),
        }
    }

    #[must_use]
    pub fn get_default_item() -> ItemStack {
        ItemStack::new(1, &Item::FIRE_CHARGE)
    }

    pub fn get_item(&self) -> ItemStack {
        self.item_stack
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    pub fn set_item(&self, source: ItemStack) {
        let new_item = if source.item_count == 0 {
            Self::get_default_item()
        } else {
            let mut item = source;
            item.item_count = 1;
            item
        };
        *self
            .item_stack
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = new_item.clone();

        self.get_entity().set_synced_data(
            pumpkin_data::tracked_data::fireball::ITEM_STACK,
            ItemStackSerializer::from(new_item),
        );
    }

    pub fn get_acceleration_power(&self) -> f64 {
        f64::from_bits(self.acceleration_power.load(Ordering::Relaxed))
    }

    pub fn set_acceleration_power(&self, power: f64) {
        self.acceleration_power
            .store(power.to_bits(), Ordering::Relaxed);
    }

    pub fn get_explosion_power(&self) -> f32 {
        self.explosion_power.load(Ordering::Relaxed)
    }

    pub fn set_explosion_power(&self, power: f32) {
        self.explosion_power.store(power, Ordering::Relaxed);
    }

    pub fn on_deflection(&self, by_attack: bool) {
        if by_attack {
            self.set_acceleration_power(INITIAL_ACCELERATION_POWER);
        } else {
            let current = self.get_acceleration_power();
            self.set_acceleration_power(current * DEFLECTION_SCALE);
        }
    }

    pub fn should_render_at_sqr_distance(&self, distance_sqr: f64) -> bool {
        if self.get_entity().tick_count.load(Ordering::Relaxed) < 2
            && distance_sqr < f64::from(MIN_CAMERA_DISTANCE_SQUARED)
        {
            false
        } else {
            let bb_size = self
                .get_entity()
                .bounding_box
                .load()
                .get_average_side_length()
                * 4.0;
            let size = if bb_size.is_nan() { 4.0 } else { bb_size } * 64.0;
            distance_sqr < size * size
        }
    }
}

impl FireballEntity {
    fn explode_at(&self, hit_pos: Vector3<f64>) {
        let world = self.get_entity().world.load();
        let power = self.get_explosion_power();
        // Vanilla `LargeFireball.onHit`: `fire` = mob griefing
        let fire = world.level_info.load().game_rules.mob_griefing;
        // the fireball is the explosion's source and its owner the cause
        let block_interaction =
            world.get_block_interaction(crate::world::ExplosionInteraction::Mob);
        let mut explosion = crate::world::Explosion::new(power, hit_pos, block_interaction)
            .with_fire(fire)
            .from_mob();
        if let Some(this) = world.get_entity_by_id(self.get_entity().entity_id) {
            explosion = explosion.with_direct_source(this);
        }
        if let Some(owner) = self.get_owner_entity() {
            explosion = explosion.with_owner(owner);
        }
        world.run_explosion(&explosion, hit_pos, power);
    }
}

impl EntityBase for FireballEntity {
    fn get_projectile_owner(&self) -> Option<&ProjectileOwner> {
        Some(&self.thrown.owner)
    }

    /// Vanilla `AbstractHurtingProjectile.hurtServer`: a hit by an entity redirects the projectile along the
    /// attacker's view (`assignDirectionalMovement`), makes the attacker the owner and resets the acceleration.
    fn damage_with_context(
        &self,
        _caller: &dyn EntityBase,
        _amount: f32,
        _damage_type: pumpkin_data::damage::DamageType,
        _position: Option<Vector3<f64>>,
        source: Option<&dyn EntityBase>,
        cause: Option<&dyn EntityBase>,
    ) -> bool {
        let Some(attacker) = cause.or(source) else {
            return false;
        };
        let attacker = attacker.get_entity();
        let look = attacker.rotation();
        let look = Vector3::new(f64::from(look.x), f64::from(look.y), f64::from(look.z));
        let entity = self.get_entity();
        // vanilla `Player.deflectProjectile`: `AIM_DEFLECT` with scale 1 sets the motion to the attacker's look vector
        entity.velocity.store(look);
        entity.velocity_dirty.store(true, Ordering::SeqCst);
        self.thrown.owner.set_owner(Some(attacker));
        self.on_deflection(true);
        true
    }

    fn write_custom_nbt(&self, nbt: &mut NbtCompound) {
        nbt.put_double("acceleration_power", self.get_acceleration_power());
        crate::entity::projectile::write_item_key(
            nbt,
            &self
                .item_stack
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        );
        // vanilla `LargeFireball`: `putByte("ExplosionPower", (byte) explosionPower)`
        nbt.put_byte("ExplosionPower", self.get_explosion_power() as i8);
    }

    fn read_custom_nbt(&self, nbt: &NbtCompound) {
        if let Some(accel) = nbt
            .get_double("acceleration_power")
            .or_else(|| nbt.get_double("power"))
        {
            self.set_acceleration_power(accel);
        }
        if let Some(item) = nbt
            .get_compound("Item")
            .and_then(ItemStack::read_item_stack)
        {
            self.set_item(item);
        }
        if let Some(exp) = nbt.get_numeric_float("ExplosionPower") {
            self.set_explosion_power(f32::from(exp as i8));
        }
    }

    fn init_data_tracker(&self) {
        let entity = self.get_entity();
        let stack = self
            .item_stack
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);

        entity.set_synced_data(
            pumpkin_data::tracked_data::fireball::ITEM_STACK,
            ItemStackSerializer::from(stack.clone()),
        );
    }

    fn tick(&self, caller: &dyn EntityBase, _server: &Server) {
        // vanilla `Entity.baseTick` counts the portal cooldown down for every entity
        self.get_entity().tick_portal_cooldown();
        if self.thrown.is_too_high() {
            let entity = self.get_entity();
            self.explode_at(entity.pos.load());
            entity.remove();
            return;
        }
        // vanilla `LargeFireball` is an `AbstractHurtingProjectile`: inertia 0.95 (0.8 in water), no second 0.99 drag
        self.thrown
            .process_hurting_tick(caller, self.get_acceleration_power(), AIR_INERTIA);
        // vanilla `AbstractHurtingProjectile.tick` (`shouldBurn`): `igniteForSeconds(1)` after the base tick
        self.get_entity().fire_ticks.store(20, Ordering::Relaxed);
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
        if let ProjectileHit::Entity { ref entity, .. } = hit {
            // vanilla `LargeFireball.onHitEntity` (no ignition: only the explosion sets fire, to blocks): `damageSources().fireball(this, owner)`
            let owner = self.get_owner_entity();
            let _ = entity.damage_with_context(
                entity.as_ref(),
                6.0,
                pumpkin_data::damage::DamageType::FIREBALL,
                None,
                Some(self),
                owner.as_deref(),
            );
            crate::enchantment::EnchantmentHelper::do_post_attack_effects(
                entity.as_ref(),
                owner.as_deref(),
                Some(self),
                pumpkin_data::damage::DamageType::FIREBALL,
            );
        }

        self.explode_at(hit.hit_pos());
    }
}
