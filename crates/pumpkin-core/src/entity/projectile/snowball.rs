use crate::entity::projectile::owner::ProjectileOwner;
use std::sync::atomic::AtomicBool;

use crate::entity::projectile::ProjectileHit;
use crate::{
    entity::{Entity, EntityBase, projectile::ThrownItemEntity},
    server::Server,
};
use pumpkin_data::damage::DamageType;
use pumpkin_data::entity::{EntityStatus, EntityType};
use pumpkin_data::item::Item;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_protocol::bedrock::server::actor_event::ActorEventID;
use pumpkin_protocol::codec::item_stack_seralizer::ItemStackSerializer;
use std::sync::RwLock;

const GRAVITY: f64 = 0.03;

pub struct SnowballEntity {
    pub thrown: ThrownItemEntity,
    pub item_stack: RwLock<ItemStack>,
}

impl SnowballEntity {
    pub fn new(entity: Entity) -> Self {
        // vanilla `Snowball(EntityType, Level)` leaves the motion at zero (a summoned snowball only falls)
        let thrown = ThrownItemEntity {
            entity,
            owner: ProjectileOwner::none(),
            collides_with_projectiles: false,
            has_hit: AtomicBool::new(false),
            gravity: GRAVITY,
        };

        Self {
            thrown,
            item_stack: RwLock::new(ItemStack::new(1, &Item::SNOWBALL)),
        }
    }

    pub fn new_shot(entity: Entity, shooter: &Entity) -> Self {
        Self {
            thrown: ThrownItemEntity::new(entity, shooter, GRAVITY),
            item_stack: RwLock::new(ItemStack::new(1, &Item::SNOWBALL)),
        }
    }

    pub fn set_item_stack(&self, item_stack: ItemStack) {
        *self
            .item_stack
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = item_stack;
    }

    #[must_use]
    pub fn item(&self) -> ItemStack {
        self.item_stack
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
}

impl EntityBase for SnowballEntity {
    fn get_projectile_owner(&self) -> Option<&ProjectileOwner> {
        Some(&self.thrown.owner)
    }

    fn init_data_tracker(&self) {
        self.get_entity().set_synced_data(
            pumpkin_data::tracked_data::snowball::ITEM_STACK,
            ItemStackSerializer::from(self.item()),
        );
    }

    fn write_custom_nbt(&self, nbt: &mut pumpkin_nbt::compound::NbtCompound) {
        crate::entity::projectile::write_item_key(nbt, &self.item());
    }

    fn tick(&self, caller: &dyn EntityBase, _server: &Server) {
        // vanilla `Entity.baseTick` counts the portal cooldown down for every entity
        self.get_entity().tick_portal_cooldown();
        self.thrown.process_tick(caller);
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

    fn on_hit(&self, hit: crate::entity::projectile::ProjectileHit) {
        let world = self.get_entity().world.load();

        // Always send particle status regardless of what was hit
        world.send_entity_status(self.get_entity(), EntityStatus::Death, ActorEventID::Death);

        // Handle entity-specific damage
        if let ProjectileHit::Entity { ref entity, .. } = hit {
            let is_blaze = entity.get_entity().entity_type.id == EntityType::BLAZE.id;
            let damage = if is_blaze { 3.0 } else { 0.0 }; // Only damage blazes

            // Vanilla `Snowball.onHitEntity`: `damageSources().thrown(this, getOwner())`.
            let owner = self.get_owner_entity();
            let was_hurt = entity.damage_with_context(
                entity.as_ref(),
                damage,
                DamageType::THROWN,
                None,
                Some(self),
                owner.as_deref(),
            );
            if was_hurt && damage > 0.0 && entity.get_living_entity().is_some() {
                crate::enchantment::EnchantmentHelper::on_post_attack_with_item_source(
                    entity.as_ref(),
                    Some(&self.item()),
                    owner.as_deref(),
                    Some(self),
                    DamageType::THROWN,
                );
            }
        }
    }
}
