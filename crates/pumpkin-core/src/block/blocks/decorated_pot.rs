use std::sync::Arc;

use pumpkin_data::block_properties::DecoratedPotLikeProperties;
use pumpkin_data::fluid::Fluid;
use pumpkin_data::game_event::GameEvent;
use pumpkin_data::particle::Particle;
use pumpkin_data::sound::{Sound, SoundCategory};
use pumpkin_data::tag::{self, Taggable};
use pumpkin_data::{BlockState, BlockStateId, Enchantment};
use pumpkin_macros::pumpkin_block;
use pumpkin_util::math::vector3::Vector3;
use pumpkin_world::tick::TickPriority;
use pumpkin_world::world::BlockFlags;

use crate::block::entities::decorated_pot::DecoratedPotBlockEntity;
use crate::block::registry::BlockActionResult;
use crate::block::{
    BlockBehaviour, BrokenArgs, GetComparatorOutputArgs, GetStateForNeighborUpdateArgs,
    NormalUseArgs, OnPlaceArgs, OnProjectileHitArgs, OnSyncedBlockEventArgs, PathComputationType,
    PlacedArgs, UseWithItemArgs,
};
use crate::world::game_event::GameEventContext;

/// Vanilla `DecoratedPotBlockEntity.wobble` sends block event 1 whose data is the wobble style ordinal.
const WOBBLE_EVENT: u8 = 1;

#[repr(u8)]
enum WobbleStyle {
    Positive = 0,
    Negative = 1,
}

#[pumpkin_block("minecraft:decorated_pot")]
pub struct DecoratedPotBlock;

impl BlockBehaviour for DecoratedPotBlock {
    /// Vanilla `DecoratedPotBlock.playerWillDestroy`: a tool in `#breaks_decorated_pots` without silk touch
    /// shatters the pot, so it drops its sherds.
    fn player_will_destroy(&self, args: BrokenArgs<'_>) {
        let tool = args.player.inventory.held_item();
        if !tool
            .item
            .has_tag(&tag::Item::MINECRAFT_BREAKS_DECORATED_POTS)
            || tool.get_enchantment_level(&Enchantment::SILK_TOUCH) > 0
        {
            return;
        }
        let mut props = DecoratedPotLikeProperties::from_state_id(args.state.id);
        props.cracked = true;
        args.world.set_block_state(
            args.position,
            props.to_state_id(args.block),
            BlockFlags::SKIP_BLOCK_ADDED_CALLBACK,
        );
    }

    /// Vanilla `DecoratedPotBlock.onProjectileHit`.
    fn on_projectile_hit(&self, args: OnProjectileHitArgs<'_>) {
        if !crate::block::projectile_may_break(args.world, args.projectile, args.position) {
            return;
        }
        let mut props = DecoratedPotLikeProperties::from_state_id(args.state.id);
        props.cracked = true;
        args.world.set_block_state(
            args.position,
            props.to_state_id(args.block),
            BlockFlags::SKIP_BLOCK_ADDED_CALLBACK,
        );
        // `break_block` does not run the `broken` hook, so the held item is dropped here
        if let Some(entity) = args.world.get_block_entity(args.position)
            && let Some(pot) = entity.as_any().downcast_ref::<DecoratedPotBlockEntity>()
            && let Some(contained) = pot.take_item()
        {
            args.world.drop_stack(args.position, contained);
        }
        args.world
            .break_block(args.position, None, BlockFlags::NOTIFY_ALL);
    }

    fn on_place(&self, args: OnPlaceArgs<'_>) -> BlockStateId {
        let mut props = DecoratedPotLikeProperties::from_state_id(args.block.default_state.id);
        props.facing = args.player.living_entity.entity.get_horizontal_facing();
        props.waterlogged = args.replacing.water_source();
        props.to_state_id(args.block)
    }

    fn get_state_for_neighbor_update(
        &self,
        args: GetStateForNeighborUpdateArgs<'_>,
    ) -> BlockStateId {
        let props = DecoratedPotLikeProperties::from_state_id(args.state_id);
        if props.waterlogged {
            args.world.schedule_fluid_tick(
                &Fluid::WATER,
                *args.position,
                Fluid::WATER.flow_speed as u8,
                TickPriority::Normal,
            );
        }
        args.state_id
    }

    fn placed(&self, args: PlacedArgs<'_>) {
        let entity = DecoratedPotBlockEntity::new(*args.position);
        args.world.add_block_entity(Arc::new(entity));
    }

    fn use_with_item(&self, args: UseWithItemArgs<'_>) -> BlockActionResult {
        // vanilla `useItemOn`: an empty hand, a different item or a full pot is `TRY_WITH_EMPTY_HAND`
        if args.item_stack.item_count == 0 {
            return BlockActionResult::PassToDefaultBlockAction;
        }
        let Some(block_entity) = args.world.get_block_entity(args.position) else {
            return BlockActionResult::Pass;
        };
        let Some(pot_entity) = block_entity
            .as_any()
            .downcast_ref::<DecoratedPotBlockEntity>()
        else {
            return BlockActionResult::Pass;
        };

        let accepts = pot_entity.get_item().is_none_or(|existing| {
            existing.are_items_and_components_equal(args.item_stack)
                && existing.item_count < existing.get_max_stack_size()
        });
        if !accepts {
            return BlockActionResult::PassToDefaultBlockAction;
        }

        // vanilla `consumeAndReturn(1, player)`: creative players keep the stack
        let before = args.item_stack.clone();
        pot_entity.try_insert_item(args.item_stack, 1);
        if args.player.gamemode.load() == pumpkin_util::GameMode::Creative {
            *args.item_stack = before;
        }
        let fill = pot_entity.get_item().map_or(0.0, |item| {
            f32::from(item.item_count) / f32::from(item.get_max_stack_size())
        });

        // vanilla order: wobble (block event), sound, dust plume particles, `setChanged`, `BLOCK_CHANGE`
        args.world.add_synced_block_event(
            *args.position,
            WOBBLE_EVENT,
            WobbleStyle::Positive as u8,
        );
        args.world.play_sound_raw(
            Sound::BlockDecoratedPotInsert as u16,
            SoundCategory::Blocks,
            &args.position.to_centered_f64(),
            1.0,
            0.7 + 0.5 * fill,
        );
        let pos = args.position.0;
        args.world.spawn_particles(
            Particle::DustPlume,
            Vector3::new(
                f64::from(pos.x) + 0.5,
                f64::from(pos.y) + 1.2,
                f64::from(pos.z) + 0.5,
            ),
            7,
            Vector3::new(0.0, 0.0, 0.0),
            0.0,
        );
        args.world.update_block_entity(&block_entity);
        // Vanilla `BlockEntity.setChanged` notifies comparators.
        args.world
            .update_neighbour_for_output_signal(args.position, args.block);
        args.world.emit_game_event_with_context(
            GameEvent::BlockChange.name(),
            args.position.to_centered_f64(),
            &GameEventContext {
                source_entity: Some(args.player.as_ref()),
            },
        );
        BlockActionResult::Success
    }

    fn normal_use(&self, args: NormalUseArgs<'_>) -> BlockActionResult {
        if args.world.get_block_entity(args.position).is_none_or(|be| {
            be.as_any()
                .downcast_ref::<DecoratedPotBlockEntity>()
                .is_none()
        }) {
            return BlockActionResult::Pass;
        }
        // vanilla `useWithoutItem`: the failure sound, a negative wobble and `BLOCK_CHANGE` with the player
        args.world.play_sound_raw(
            Sound::BlockDecoratedPotInsertFail as u16,
            SoundCategory::Blocks,
            &args.position.to_centered_f64(),
            1.0,
            1.0,
        );
        args.world.add_synced_block_event(
            *args.position,
            WOBBLE_EVENT,
            WobbleStyle::Negative as u8,
        );
        args.world.emit_game_event_with_context(
            GameEvent::BlockChange.name(),
            args.position.to_centered_f64(),
            &GameEventContext {
                source_entity: Some(args.player.as_ref()),
            },
        );
        BlockActionResult::Success
    }

    fn on_synced_block_event(&self, args: OnSyncedBlockEventArgs<'_>) -> bool {
        // vanilla `DecoratedPotBlockEntity.triggerEvent`: the wobble is animated by the client
        args.r#type == WOBBLE_EVENT && args.data <= WobbleStyle::Negative as u8
    }

    fn broken(&self, args: BrokenArgs<'_>) {
        if let Some(block_entity) = args.world.get_block_entity(args.position)
            && let Some(pot_entity) = block_entity
                .as_any()
                .downcast_ref::<DecoratedPotBlockEntity>()
            && let Some(contained) = pot_entity.take_item()
        {
            args.world.drop_stack(args.position, contained);
        }
    }

    fn get_comparator_output(&self, args: GetComparatorOutputArgs<'_>) -> Option<u8> {
        if let Some(block_entity) = args.world.get_block_entity(args.position)
            && let Some(pot_entity) = block_entity
                .as_any()
                .downcast_ref::<DecoratedPotBlockEntity>()
        {
            Some(pot_entity.get_comparator_output())
        } else {
            Some(0)
        }
    }

    fn is_pathfindable(&self, _state: &BlockState, _computation_type: PathComputationType) -> bool {
        false
    }
}
