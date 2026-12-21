use crate::entity::{
    Entity, EntityBase,
    mob::{Mob, MobEntity, skeleton::SkeletonEntityBase},
};
use pumpkin_data::BlockState;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::sound::Sound;
use pumpkin_util::math::position::BlockPos;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use pumpkin_data::game_event::GameEvent;
use pumpkin_data::sound::SoundCategory;
use pumpkin_nbt::compound::NbtCompound;

use crate::entity::item::ItemEntity;
use crate::entity::player::Player;
use crate::world::loot::{LootContextParameters, generate_loot_from_handle};

pub struct BoggedSkeletonEntity {
    entity: Arc<SkeletonEntityBase>,
    /// Vanilla `Bogged.DATA_SHEARED`.
    sheared: AtomicBool,
}

impl BoggedSkeletonEntity {
    pub fn new(entity: Entity) -> Arc<Self> {
        let entity = SkeletonEntityBase::new(entity);
        let bogged = Self {
            entity,
            sheared: AtomicBool::new(false),
        };
        Arc::new(bogged)
    }

    fn set_sheared(&self, sheared: bool) {
        self.sheared.store(sheared, Ordering::Relaxed);
        self.entity
            .mob_entity
            .living_entity
            .entity
            .set_synced_data(pumpkin_data::tracked_data::bogged::DATA_SHEARED, sheared);
    }

    pub(crate) fn ready_for_shearing(&self) -> bool {
        !self.sheared.load(Ordering::Relaxed)
    }

    /// Vanilla `Bogged.shear`: the shear sound, the `shearing/bogged` loot as items and the sheared flag.
    pub(crate) fn shear(&self, category: SoundCategory, tool: &ItemStack) {
        let entity = &self.entity.mob_entity.living_entity.entity;
        let world = entity.world.load();
        let pos = entity.pos.load();
        world.play_sound_at_entity(Sound::EntityBoggedShear, category, entity, 1.0, 1.0);
        if let Some(table) = world.get_loot_table("minecraft:shearing/bogged") {
            let params = LootContextParameters {
                world: Some(&world),
                position: Some(pos),
                this_entity: Some(self),
                tool: Some(tool.clone()),
                ..Default::default()
            };
            for stack in generate_loot_from_handle(&table, 0, &params) {
                // vanilla `dropFromShearingLootTable`: `spawnAtLocation(stack, height)`, one item entity per stack
                let item_entity = ItemEntity::new(
                    Entity::new(
                        world.clone(),
                        pos.add_raw(0.0, f64::from(entity.entity_dimension.load().height), 0.0),
                        &pumpkin_data::entity::EntityType::ITEM,
                    ),
                    stack,
                );
                world.spawn_entity(Arc::new(item_entity));
            }
        }
        self.set_sheared(true);
    }
}

impl Mob for BoggedSkeletonEntity {
    fn wants_to_pick_up(&self, stack: &ItemStack) -> bool {
        super::wants_to_pick_up(self, stack)
    }

    fn mob_play_step_sound(&self, _pos: &BlockPos, _state: &BlockState) {
        self.play_entity_sound(Sound::EntityBoggedStep, 0.15, 1.0);
    }

    fn get_preferred_weapon_type(&self) -> Option<&'static pumpkin_data::tag::Tag> {
        Some(&pumpkin_data::tag::Item::MINECRAFT_SKELETON_PREFERRED_WEAPONS)
    }

    fn get_mob_entity(&self) -> &MobEntity {
        &self.entity.mob_entity
    }

    fn mob_write_nbt(&self, nbt: &mut NbtCompound) {
        nbt.put_bool("sheared", self.sheared.load(Ordering::Relaxed));
    }

    fn mob_read_nbt(&self, nbt: &NbtCompound) {
        self.set_sheared(nbt.get_bool("sheared").unwrap_or(false));
    }

    fn mob_interact(&self, player: &Arc<Player>, item_stack: &mut ItemStack) -> bool {
        // vanilla `Bogged.mobInteract`: shears on a bogged that is not sheared (`readyForShearing` = alive and not sheared)
        if item_stack.get_item() == &pumpkin_data::item::Item::SHEARS
            && !self.sheared.load(Ordering::Relaxed)
            && self.get_entity().is_alive()
        {
            self.shear(SoundCategory::Players, item_stack);
            let entity = self.get_entity();
            entity
                .world
                .load()
                .emit_game_event(GameEvent::Shear.name(), entity.pos.load());
            let _ = player.damage_item_stack(item_stack, 1);
            return true;
        }
        self.get_mob_entity()
            .mob_interact(player, item_stack, self.can_be_leashed())
    }

    fn get_arrow(
        &self,
        arrow: crate::entity::projectile::arrow::ArrowEntity,
    ) -> crate::entity::projectile::arrow::ArrowEntity {
        super::tip_arrow(arrow, "minecraft:poison", 100)
    }
}
