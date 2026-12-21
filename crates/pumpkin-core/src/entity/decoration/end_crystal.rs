use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::entity::{Entity, EntityBase, living::LivingEntity};
use crate::server::Server;
use pumpkin_data::{
    Block,
    damage::DamageType,
    entity::EntityType,
    tag::{self, Taggable},
};
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_util::math::{position::BlockPos, vector3::Vector3};
use pumpkin_world::world::BlockFlags;

pub struct EndCrystalEntity {
    entity: Entity,
    beam_target: Mutex<Option<BlockPos>>,
    show_bottom: AtomicBool,
    invulnerable: AtomicBool,
}

impl EndCrystalEntity {
    #[must_use]
    pub const fn new(mut entity: Entity) -> Self {
        entity.blocks_building = true;
        Self {
            entity,
            beam_target: Mutex::new(None),
            // vanilla `defineSynchedData`: a crystal shows its base unless told otherwise
            show_bottom: AtomicBool::new(true),
            invulnerable: AtomicBool::new(false),
        }
    }

    pub fn set_show_bottom(&self, show_bottom: bool) {
        self.show_bottom.store(show_bottom, Ordering::Relaxed);
        self.entity.set_synced_data(
            pumpkin_data::tracked_data::end_crystal::SHOW_BOTTOM,
            show_bottom,
        );
    }

    pub fn show_bottom(&self) -> bool {
        self.show_bottom.load(Ordering::Relaxed)
    }

    pub fn set_beam_target(&self, beam_target: Option<BlockPos>) {
        *self
            .beam_target
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = beam_target;
        self.entity.set_synced_data(
            pumpkin_data::tracked_data::end_crystal::BEAM_TARGET,
            beam_target,
        );
    }

    pub fn beam_target(&self) -> Option<BlockPos> {
        *self
            .beam_target
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub fn set_invulnerable(&self, invulnerable: bool) {
        self.invulnerable.store(invulnerable, Ordering::Relaxed);
    }

    pub fn is_invulnerable(&self) -> bool {
        self.invulnerable.load(Ordering::Relaxed)
    }
}

impl EntityBase for EndCrystalEntity {
    fn get_entity(&self) -> &Entity {
        &self.entity
    }

    fn get_living_entity(&self) -> Option<&LivingEntity> {
        None
    }

    fn can_hit(&self) -> bool {
        self.entity.is_alive()
    }

    fn write_custom_nbt(&self, nbt: &mut NbtCompound) {
        if let Some(target) = self.beam_target() {
            nbt.put(
                "beam_target",
                pumpkin_nbt::tag::NbtTag::IntArray(vec![target.0.x, target.0.y, target.0.z]),
            );
        }
        nbt.put_bool("ShowBottom", self.show_bottom());
    }

    fn read_custom_nbt(&self, nbt: &NbtCompound) {
        if let Some(&[x, y, z]) = nbt.get_int_array("beam_target") {
            self.set_beam_target(Some(BlockPos::new(x, y, z)));
        }
        if let Some(show_bottom) = nbt.get_bool("ShowBottom") {
            self.set_show_bottom(show_bottom);
        }
    }

    /// Vanilla `EndCrystal.tick`: in the End fight dimension a crystal keeps a fire burning in its own cell.
    fn tick(&self, caller: &dyn EntityBase, server: &Server) {
        self.entity.tick(caller, server);
        let world = self.entity.world.load_full();
        if world.dragon_fight.is_some() {
            let pos = self.entity.block_pos.load();
            if world.get_block_state(&pos).is_air() {
                // vanilla `BaseFireBlock.getState`: soul fire on soul sand / soul soil
                let below = world.get_block(&pos.down());
                let fire = if below.has_tag(&tag::Block::MINECRAFT_SOUL_FIRE_BASE_BLOCKS) {
                    Block::SOUL_FIRE
                } else {
                    Block::FIRE
                };
                world.set_block_state(&pos, fire.default_state.id, BlockFlags::NOTIFY_ALL);
            }
        }
    }

    fn damage_with_context(
        &self,
        _caller: &dyn EntityBase,
        _amount: f32,
        damage_type: DamageType,
        _position: Option<Vector3<f64>>,
        source: Option<&dyn EntityBase>,
        cause: Option<&dyn EntityBase>,
    ) -> bool {
        if self.is_invulnerable()
            || self.entity.is_removed()
            || self.entity.is_invulnerable_to(&damage_type, cause)
            // the dragon cannot destroy its own crystals
            || cause
                .or(source)
                .is_some_and(|c| *c.get_entity().entity_type == EntityType::ENDER_DRAGON)
        {
            return false;
        }

        let world = self.entity.world.load_full();
        // looked up before the removal takes the crystal out of the world
        let this = world.get_entity_by_id(self.entity.entity_id);
        self.entity.remove();
        if !damage_type.has_tag(&tag::DamageType::MINECRAFT_IS_EXPLOSION) {
            // vanilla: the crystal is the explosion's source and the attacker its cause
            let pos = self.entity.pos.load();
            let block_interaction =
                world.get_block_interaction(crate::world::ExplosionInteraction::Block);
            let mut explosion = crate::world::Explosion::new(6.0, pos, block_interaction);
            if let Some(this) = this {
                explosion = explosion.with_direct_source(this);
            }
            if let Some(attacker) =
                cause.and_then(|cause| world.get_entity_by_id(cause.get_entity().entity_id))
            {
                explosion = explosion.with_owner(attacker);
            }
            world.run_explosion(&explosion, pos, 6.0);
        }

        if world.dragon_fight.is_some() {
            let crystal_pos = self.entity.pos.load();
            for dragon in world.entities.load().iter() {
                if let Some(ender_dragon) = dragon
                    .cast_any()
                    .downcast_ref::<crate::entity::boss::ender_dragon::EnderDragonEntity>(
                ) {
                    ender_dragon.on_crystal_destroyed(
                        dragon.as_ref(),
                        self.entity.entity_uuid,
                        crystal_pos,
                        cause,
                    );
                }
            }
            // Deferred to the fight tick: the fight's own tick explodes crystals while holding its lock.
            crate::world::dragon_fight::DragonFight::queue_crystal_destroyed(
                self.entity.entity_uuid,
            );
        }

        true
    }

    fn cast_any(&self) -> &dyn std::any::Any {
        self
    }
}
