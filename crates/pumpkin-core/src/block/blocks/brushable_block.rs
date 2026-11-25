use std::sync::Arc;

use pumpkin_data::block_properties::SuspiciousSandLikeProperties;
use pumpkin_data::sound::{Sound, SoundCategory};
use pumpkin_data::{Block, BlockId, BlockStateId};
use pumpkin_world::world::BlockFlags;

use crate::block::blocks::falling::FallingBlock;
use crate::block::entities::brushable_block::BrushableBlockBlockEntity;
use crate::block::{
    BlockBehaviour, BlockMetadata, GetStateForNeighborUpdateArgs, OnPlaceArgs, OnScheduledTickArgs,
    PlacedArgs,
};
use crate::entity::falling::FallingEntity;

pub struct BrushableBlock;

impl BlockMetadata for BrushableBlock {
    fn ids() -> Box<[BlockId]> {
        [BlockId::SUSPICIOUS_SAND, BlockId::SUSPICIOUS_GRAVEL].into()
    }
}

/// Vanilla `BrushableBlockEntity.getCompletionState`: the `dusted` state for a brush count.
const fn completion_state(count: i32) -> u8 {
    if count == 0 {
        0
    } else if count < 3 {
        1
    } else if count < 6 {
        2
    } else {
        3
    }
}

impl BrushableBlock {
    /// Vanilla `BrushableBlockEntity.brush(gameTime, level, player, hitDirection)`; true when the brushing completed (the block turned
    /// into sand / gravel and its content was dropped).
    pub fn brush(
        world: &Arc<crate::world::World>,
        pos: &pumpkin_util::math::position::BlockPos,
        player: &crate::entity::player::Player,
        direction: pumpkin_data::BlockDirection,
    ) -> bool {
        use std::sync::atomic::Ordering;
        let (block, state) = world.get_block_and_state(pos);
        if block.id != BlockId::SUSPICIOUS_SAND && block.id != BlockId::SUSPICIOUS_GRAVEL {
            return false;
        }
        let Some(be) = world.get_block_entity(pos) else {
            return false;
        };
        let Some(brush_be) = be.as_any().downcast_ref::<BrushableBlockBlockEntity>() else {
            return false;
        };
        let game_time = world.get_world_age();
        {
            let mut dir = brush_be
                .hit_direction
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if dir.is_none() {
                *dir = Some(direction as u8);
            }
        }
        brush_be
            .brush_resets_at
            .store(game_time + 40, Ordering::Relaxed);
        if game_time < brush_be.cooldown_ends_at.load(Ordering::Relaxed) {
            return false;
        }
        brush_be
            .cooldown_ends_at
            .store(game_time + 10, Ordering::Relaxed);
        crate::item::items::brush::unpack_brush_loot(world, brush_be, player);
        let (before, count) = {
            let mut hits = brush_be
                .hits
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let before = completion_state(*hits);
            *hits += 1;
            (before, *hits)
        };
        if count >= 10 {
            Self::complete(world, pos, brush_be, block, state.id);
            return true;
        }
        world.schedule_block_tick(block, *pos, 2, pumpkin_world::tick::TickPriority::Normal);
        let after = completion_state(count);
        if after != before {
            let mut props = SuspiciousSandLikeProperties::from_state_id(state.id);
            props.dusted = after;
            world.set_block_state(pos, props.to_state_id(block), BlockFlags::NOTIFY_ALL);
        }
        false
    }

    /// Vanilla `brushingCompleted`: drop the content, level event 3008, then the block turns into sand / gravel.
    fn complete(
        world: &Arc<crate::world::World>,
        pos: &pumpkin_util::math::position::BlockPos,
        brush_be: &BrushableBlockBlockEntity,
        block: &Block,
        state_id: BlockStateId,
    ) {
        Self::drop_content(world, pos, brush_be);
        world.sync_world_event(
            pumpkin_data::world::WorldEvent::ParticlesAndSoundBrushBlockComplete,
            *pos,
            i32::from(state_id.as_u16()),
        );
        let turns_into = if block.id == BlockId::SUSPICIOUS_GRAVEL {
            &Block::GRAVEL
        } else {
            &Block::SAND
        };
        world.set_block_state(pos, turns_into.default_state.id, BlockFlags::NOTIFY_ALL);
    }

    /// Vanilla `dropContent`: a split of 10..=30 items appears on the hit side with no motion.
    fn drop_content(
        world: &Arc<crate::world::World>,
        pos: &pumpkin_util::math::position::BlockPos,
        brush_be: &BrushableBlockBlockEntity,
    ) {
        use pumpkin_data::BlockDirection;
        let item = brush_be
            .item
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        let Some(mut item) = item else {
            return;
        };
        if item.is_empty() {
            return;
        }
        let width = f64::from(pumpkin_data::entity::EntityType::ITEM.dimension[0]);
        let height = f64::from(pumpkin_data::entity::EntityType::ITEM.dimension[1]);
        let direction = brush_be
            .hit_direction
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .map_or(BlockDirection::Up, |d| {
                BlockDirection::all()
                    .into_iter()
                    .find(|x| *x as u8 == d)
                    .unwrap_or(BlockDirection::Up)
            });
        let target = pos.offset(direction.to_offset());
        let spare = 1.0 - width;
        let x = f64::from(target.0.x) + 0.5 * spare + width / 2.0;
        let y = f64::from(target.0.y) + 0.5 + height / 2.0;
        let z = f64::from(target.0.z) + 0.5 * spare + width / 2.0;
        let count = world.random_int(21) + 10;
        let split = item.split(count as u8);
        let entity = crate::entity::Entity::new(
            world.clone(),
            pumpkin_util::math::vector3::Vector3::new(x, y, z),
            &pumpkin_data::entity::EntityType::ITEM,
        );
        let item_entity = Arc::new(crate::entity::item::ItemEntity::new(entity, split));
        item_entity
            .get_entity()
            .set_velocity(pumpkin_util::math::vector3::Vector3::new(0.0, 0.0, 0.0));
        world.spawn_entity(item_entity);
    }

    /// Vanilla `BrushableBlockEntity.checkReset`.
    fn check_reset(
        world: &Arc<crate::world::World>,
        pos: &pumpkin_util::math::position::BlockPos,
        block: &Block,
        brush_be: &BrushableBlockBlockEntity,
    ) {
        use std::sync::atomic::Ordering;
        let game_time = world.get_world_age();
        let (changed, count) = {
            let mut hits = brush_be
                .hits
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if *hits == 0 || game_time < brush_be.brush_resets_at.load(Ordering::Relaxed) {
                return;
            }
            let before = completion_state(*hits);
            *hits = (*hits - 2).max(0);
            (completion_state(*hits) != before, *hits)
        };
        if changed {
            let state = world.get_block_state(pos);
            let mut props = SuspiciousSandLikeProperties::from_state_id(state.id);
            props.dusted = completion_state(count);
            world.set_block_state(pos, props.to_state_id(block), BlockFlags::NOTIFY_ALL);
        }
        brush_be
            .brush_resets_at
            .store(game_time + 4, Ordering::Relaxed);
        if count == 0 {
            *brush_be
                .hit_direction
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
            brush_be.brush_resets_at.store(0, Ordering::Relaxed);
            brush_be.cooldown_ends_at.store(0, Ordering::Relaxed);
        } else {
            world.schedule_block_tick(block, *pos, 2, pumpkin_world::tick::TickPriority::Normal);
        }
    }
}

impl BlockBehaviour for BrushableBlock {
    fn on_place(&self, args: OnPlaceArgs<'_>) -> BlockStateId {
        let props = SuspiciousSandLikeProperties::default(args.block);
        props.to_state_id(args.block)
    }

    fn placed(&self, args: PlacedArgs<'_>) {
        let entity = BrushableBlockBlockEntity::new(*args.position);
        args.world.add_block_entity(Arc::new(entity));
        FallingBlock::placed_with_delay(&args, 2);
    }

    fn get_state_for_neighbor_update(
        &self,
        args: GetStateForNeighborUpdateArgs<'_>,
    ) -> BlockStateId {
        FallingBlock::get_state_for_neighbor_update_with_delay(&args, 2)
    }

    fn on_scheduled_tick(&self, args: OnScheduledTickArgs<'_>) {
        if let Some(be) = args.world.get_block_entity(args.position)
            && let Some(brush_be) = be.as_any().downcast_ref::<BrushableBlockBlockEntity>()
        {
            Self::check_reset(args.world, args.position, args.block, brush_be);
        }

        let (block, state) = args.world.get_block_and_state(&args.position.down());
        if !FallingBlock::can_fall_through(state, block) || args.position.0.y < args.world.min_y {
            return;
        }
        let state = args.world.get_block_state(args.position);
        FallingEntity::replace_spawn(args.world, *args.position, state.id);
    }
}
