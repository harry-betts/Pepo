use std::sync::{Arc, Mutex, atomic::Ordering};

use pumpkin_data::{
    damage::DamageType, item_stack::ItemStack, sound::Sound, sound::SoundCategory,
    world::WorldEvent,
};
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_protocol::codec::item_stack_seralizer::ItemStackSerializer;

use crate::{
    entity::{Entity, EntityBase, item::ItemEntity, living::LivingEntity},
    server::Server,
};

/// Vanilla `OminousItemSpawner.TICKS_BEFORE_ABOUT_TO_SPAWN_SOUND`.
const TICKS_BEFORE_ABOUT_TO_SPAWN_SOUND: i64 = 36;

/// Vanilla `OminousItemSpawner`: holds an item and drops it as an item entity after `spawn_item_after_ticks`.
pub struct OminousItemSpawnerEntity {
    pub entity: Entity,
    item: Mutex<ItemStack>,
    spawn_item_after_ticks: std::sync::atomic::AtomicI64,
}

impl OminousItemSpawnerEntity {
    pub fn new(entity: Entity) -> Arc<Self> {
        entity.no_physics.store(true, Ordering::Relaxed);
        Arc::new(Self {
            entity,
            item: Mutex::new(ItemStack::EMPTY.clone()),
            spawn_item_after_ticks: std::sync::atomic::AtomicI64::new(0),
        })
    }

    fn get_item(&self) -> ItemStack {
        self.item
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    fn set_item(&self, item: ItemStack) {
        *self
            .item
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = item.clone();
        self.entity.set_synced_data(
            pumpkin_data::tracked_data::ominous_item_spawner::DATA_ITEM,
            ItemStackSerializer::from(item),
        );
    }

    fn spawn_item(&self) {
        let world = self.entity.world.load_full();
        let item = self.get_item();
        if item.is_empty() {
            return;
        }
        // Vanilla `spawnItem`: a projectile item is shot (`spawnProjectile`), anything else dropped as an item entity.
        if !crate::block::blocks::redstone::dispenser::shoot_projectile_item_down(
            &world,
            &item,
            self.entity.pos.load(),
            &self.entity,
        ) {
            let item_entity = Arc::new(ItemEntity::new(
                Entity::new(
                    world.clone(),
                    self.entity.pos.load(),
                    &pumpkin_data::entity::EntityType::ITEM,
                ),
                item,
            ));
            world.spawn_entity(item_entity);
        }
        world.sync_world_event(
            WorldEvent::ParticlesTrialSpawnerSpawnItem,
            self.entity.block_pos.load(),
            1,
        );
        world.emit_game_event(
            pumpkin_data::game_event::GameEvent::EntityPlace.name(),
            self.entity.pos.load(),
        );
        self.set_item(ItemStack::EMPTY.clone());
    }
}

impl EntityBase for OminousItemSpawnerEntity {
    fn write_custom_nbt(&self, nbt: &mut NbtCompound) {
        let item = self.get_item();
        if !item.is_empty() {
            let mut item_nbt = NbtCompound::new();
            item.write_item_stack(&mut item_nbt);
            nbt.put_compound("item", item_nbt);
        }
        nbt.put_long(
            "spawn_item_after_ticks",
            self.spawn_item_after_ticks.load(Ordering::Relaxed),
        );
    }

    fn read_custom_nbt(&self, nbt: &NbtCompound) {
        let item = nbt
            .get_compound("item")
            .and_then(ItemStack::read_item_stack)
            .unwrap_or_else(|| ItemStack::EMPTY.clone());
        self.set_item(item);
        self.spawn_item_after_ticks.store(
            nbt.get_long("spawn_item_after_ticks").unwrap_or(0),
            Ordering::Relaxed,
        );
    }

    fn tick(&self, _caller: &dyn EntityBase, _server: &Server) {
        let ticks = i64::from(self.entity.tick_count.load(Ordering::Relaxed));
        let after = self.spawn_item_after_ticks.load(Ordering::Relaxed);
        if ticks == after - TICKS_BEFORE_ABOUT_TO_SPAWN_SOUND {
            self.entity.world.load().play_sound(
                Sound::BlockTrialSpawnerAboutToSpawnItem,
                SoundCategory::Neutral,
                &self.entity.pos.load(),
            );
        }
        if ticks >= after {
            self.spawn_item();
            self.entity.remove();
        }
    }

    fn init_data_tracker(&self) {
        self.entity.set_synced_data(
            pumpkin_data::tracked_data::ominous_item_spawner::DATA_ITEM,
            ItemStackSerializer::from(self.get_item()),
        );
    }

    fn get_entity(&self) -> &Entity {
        &self.entity
    }

    fn get_living_entity(&self) -> Option<&LivingEntity> {
        None
    }

    fn cast_any(&self) -> &dyn std::any::Any {
        self
    }

    fn is_pushable(&self) -> bool {
        false
    }

    fn is_pushed_by_fluids(&self) -> bool {
        false
    }

    fn can_hit(&self) -> bool {
        false
    }

    fn damage_with_context(
        &self,
        _caller: &dyn EntityBase,
        _amount: f32,
        _damage_type: DamageType,
        _position: Option<pumpkin_util::math::vector3::Vector3<f64>>,
        _source: Option<&dyn EntityBase>,
        _cause: Option<&dyn EntityBase>,
    ) -> bool {
        false
    }
}
