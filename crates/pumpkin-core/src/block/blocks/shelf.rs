use pumpkin_data::HorizontalFacingExt;
use pumpkin_data::block_properties::{AcaciaShelfLikeProperties, HorizontalFacing, SideChainPart};
use pumpkin_data::data_component_impl::{EquipmentSlot, UseEffectsImpl};
use pumpkin_data::fluid::Fluid;
use pumpkin_data::game_event::GameEvent;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::sound::{Sound, SoundCategory};
use pumpkin_data::tag::{self, Taggable};
use pumpkin_data::{Block, BlockDirection, BlockState, BlockStateId};
use pumpkin_inventory::Inventory;
use pumpkin_macros::pumpkin_block_from_tag;
use pumpkin_util::GameMode;
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::math::vector3::Vector3;
use pumpkin_world::tick::TickPriority;
use pumpkin_world::world::BlockFlags;

use crate::block::blocks::redstone::block_receives_redstone_power;
use crate::block::entities::shelf::ShelfBlockEntity;
use crate::block::registry::BlockActionResult;
use crate::block::{
    BlockBehaviour, GetComparatorOutputArgs, GetStateForNeighborUpdateArgs, OnNeighborUpdateArgs,
    OnPlaceArgs, OnStateReplacedArgs, PathComputationType, PlacedArgs, UseWithItemArgs,
};
use crate::entity::EntityBase;
use crate::world::World;
use crate::world::game_event::GameEventContext;
use std::sync::Arc;

#[pumpkin_block_from_tag("minecraft:wooden_shelves")]
pub struct ShelfBlock;

/// Vanilla `SideChainPartBlock.getMaxChainLength` of the shelf.
const MAX_CHAIN_LENGTH: i32 = 3;

// Vanilla `SideChainPart` transitions (`whenConnectedToTheLeft` and friends).
const fn when_connected_to_the_right(part: SideChainPart) -> SideChainPart {
    match part {
        SideChainPart::Unconnected | SideChainPart::Left => SideChainPart::Left,
        SideChainPart::Right | SideChainPart::Center => SideChainPart::Center,
    }
}

const fn when_connected_to_the_left(part: SideChainPart) -> SideChainPart {
    match part {
        SideChainPart::Unconnected | SideChainPart::Right => SideChainPart::Right,
        SideChainPart::Center | SideChainPart::Left => SideChainPart::Center,
    }
}

const fn when_disconnected_from_the_right(part: SideChainPart) -> SideChainPart {
    match part {
        SideChainPart::Unconnected | SideChainPart::Left => SideChainPart::Unconnected,
        SideChainPart::Right | SideChainPart::Center => SideChainPart::Right,
    }
}

const fn when_disconnected_from_the_left(part: SideChainPart) -> SideChainPart {
    match part {
        SideChainPart::Unconnected | SideChainPart::Right => SideChainPart::Unconnected,
        SideChainPart::Center | SideChainPart::Left => SideChainPart::Left,
    }
}

/// Vanilla `SideChainPart.isConnectionTowards`.
fn connects_towards(part: SideChainPart, towards: SideChainPart) -> bool {
    part == SideChainPart::Center || part == towards
}

/// Vanilla `SideChainPartBlock.canConnect`.
const fn can_connect(neighbor_chain_len: i32, own_len: i32) -> bool {
    neighbor_chain_len > 0 && own_len + neighbor_chain_len <= MAX_CHAIN_LENGTH
}

fn is_shelf(state_id: BlockStateId) -> bool {
    Block::from_state_id(state_id).has_tag(&tag::Block::MINECRAFT_WOODEN_SHELVES)
}

/// Vanilla `ShelfBlock.isConnectable`: a powered wooden shelf.
fn is_connectable(state_id: BlockStateId) -> bool {
    is_shelf(state_id) && AcaciaShelfLikeProperties::from_state_id(state_id).powered
}

fn side_dirs(facing: HorizontalFacing) -> (BlockDirection, BlockDirection) {
    let facing = facing.to_block_direction();
    (facing.rotate_clockwise(), facing.rotate_counter_clockwise())
}

fn offset_by(pos: &BlockPos, dir: BlockDirection, n: i32) -> BlockPos {
    let o = dir.to_offset();
    pos.offset(Vector3::new(o.x * n, o.y * n, o.z * n))
}

/// The chain part of the block at `pos` when it is a connectable shelf with this facing (vanilla
/// `SideChainNeighbor`), `None` for an `EmptyNeighbor`.
fn neighbor_part(
    world: &World,
    pos: &BlockPos,
    facing: HorizontalFacing,
) -> Option<SideChainPart> {
    let id = world.get_block_state_id(pos);
    if !is_connectable(id) {
        return None;
    }
    let props = AcaciaShelfLikeProperties::from_state_id(id);
    (props.facing == facing).then_some(props.side_chain)
}

/// Vanilla `SideChainPartBlock.getAllBlocksConnectedTo`: the blocks of the chain from its left end to its right end.
fn all_blocks_connected_to(world: &World, pos: &BlockPos) -> Vec<BlockPos> {
    let id = world.get_block_state_id(pos);
    if !is_connectable(id) {
        return Vec::new();
    }
    let facing = AcaciaShelfLikeProperties::from_state_id(id).facing;
    let (left, right) = side_dirs(facing);
    // measured on the 26.3 server: the list ends up ordered from the left end of the chain to the right one (the left
    // neighbours are put in front, the right ones behind), which decides the hotbar slots of `swapHotbar`
    let mut list = std::collections::VecDeque::from([*pos]);
    for (dir, towards) in [(left, SideChainPart::Left), (right, SideChainPart::Right)] {
        for i in 1..MAX_CHAIN_LENGTH {
            let neighbor_pos = offset_by(pos, dir, i);
            let Some(part) = neighbor_part(world, &neighbor_pos, facing) else {
                break;
            };
            if connects_towards(part, towards) {
                if towards == SideChainPart::Left {
                    list.push_front(neighbor_pos);
                } else {
                    list.push_back(neighbor_pos);
                }
            }
            if part != SideChainPart::Center {
                break;
            }
        }
    }
    list.into()
}

/// Vanilla `SideChainPartBlock.setPart`.
fn set_part(world: &Arc<World>, pos: &BlockPos, part: SideChainPart) {
    let id = world.get_block_state_id(pos);
    if !is_shelf(id) {
        return;
    }
    let mut props = AcaciaShelfLikeProperties::from_state_id(id);
    if props.side_chain != part {
        props.side_chain = part;
        let block = Block::from_state_id(id);
        world.set_block_state(pos, props.to_state_id(block), BlockFlags::NOTIFY_ALL);
    }
}

/// Vanilla `SideChainPartBlock.updateNeighborsAfterPoweringDown`.
fn update_neighbors_after_powering_down(world: &Arc<World>, pos: &BlockPos, state_id: BlockStateId) {
    if !is_shelf(state_id) {
        return;
    }
    let facing = AcaciaShelfLikeProperties::from_state_id(state_id).facing;
    let (left, right) = side_dirs(facing);
    let left_pos = offset_by(pos, left, 1);
    if let Some(part) = neighbor_part(world, &left_pos, facing) {
        set_part(world, &left_pos, when_disconnected_from_the_right(part));
    }
    let right_pos = offset_by(pos, right, 1);
    if let Some(part) = neighbor_part(world, &right_pos, facing) {
        set_part(world, &right_pos, when_disconnected_from_the_left(part));
    }
}

/// Vanilla `SideChainPartBlock.updateSelfAndNeighborsOnPoweringUp`.
fn update_self_and_neighbors_on_powering_up(
    world: &Arc<World>,
    pos: &BlockPos,
    state_id: BlockStateId,
    old_state_id: BlockStateId,
) {
    if !is_connectable(state_id) {
        return;
    }
    // `isBeingUpdatedByNeighbor`: one of the two states is already connected
    let own = AcaciaShelfLikeProperties::from_state_id(state_id);
    let old_connected = is_connectable(old_state_id)
        && AcaciaShelfLikeProperties::from_state_id(old_state_id).side_chain
            != SideChainPart::Unconnected;
    if own.side_chain != SideChainPart::Unconnected || old_connected {
        return;
    }
    let facing = own.facing;
    let (left, right) = side_dirs(facing);
    let left_pos = offset_by(pos, left, 1);
    let right_pos = offset_by(pos, right, 1);
    let left_part = neighbor_part(world, &left_pos, facing);
    let right_part = neighbor_part(world, &right_pos, facing);
    let mut part = SideChainPart::Unconnected;
    let left_len = if left_part.is_some() {
        all_blocks_connected_to(world, &left_pos).len() as i32
    } else {
        0
    };
    let right_len = if right_part.is_some() {
        all_blocks_connected_to(world, &right_pos).len() as i32
    } else {
        0
    };
    let mut total = 1;
    if can_connect(left_len, total) {
        part = when_connected_to_the_left(part);
        if let Some(left_part) = left_part {
            set_part(world, &left_pos, when_connected_to_the_right(left_part));
        }
        total += left_len;
    }
    if can_connect(right_len, total) {
        part = when_connected_to_the_right(part);
        if let Some(right_part) = right_part {
            set_part(world, &right_pos, when_connected_to_the_left(right_part));
        }
    }
    set_part(world, pos, part);
}

fn play(world: &World, pos: &BlockPos, sound: Sound) {
    world.play_block_sound(sound, SoundCategory::Blocks, *pos);
}

/// Vanilla `Level.gameEvent(event, pos, Context.of(state))`.
fn shelf_game_event(world: &World, pos: &BlockPos, event: GameEvent) {
    let block = world.get_block(pos);
    world.emit_game_event_affecting_block(
        event.name(),
        pos.to_centered_f64(),
        &GameEventContext {
            source_entity: None,
        },
        block,
    );
}

/// Vanilla `SelectableSlotContainer.getHitSlot` for a 1 row x 3 column container.
fn hit_slot(
    face: BlockDirection,
    cursor: &Vector3<f32>,
    facing: HorizontalFacing,
) -> Option<usize> {
    if face != facing.to_block_direction() {
        return None;
    }
    let x = match face {
        BlockDirection::North => 1.0 - cursor.x,
        BlockDirection::South => cursor.x,
        BlockDirection::West => cursor.z,
        BlockDirection::East => 1.0 - cursor.z,
        _ => return None,
    };
    let section_size = 16.0f32 / 3.0f32;
    Some(((x * 16.0f32) / section_size).floor().clamp(0.0, 2.0) as usize)
}

impl ShelfBlock {
    /// Vanilla `ShelfBlockEntity.setChanged(Holder)`: the block entity update packet and the game event.
    fn changed(world: &Arc<World>, pos: &BlockPos, event: Option<GameEvent>) {
        if let Some(block_entity) = world.get_block_entity(pos) {
            world.update_block_entity(&block_entity);
        }
        if let Some(event) = event {
            shelf_game_event(world, pos, event);
        }
    }

    /// Vanilla `ShelfBlock.swapSingleItem`: swaps the held stack with the slot; true when the slot held something.
    fn swap_single_item(
        args: &UseWithItemArgs<'_>,
        shelf: &ShelfBlockEntity,
        slot: usize,
    ) -> (bool, ItemStack) {
        let held = args.item_stack.clone();
        let old = shelf.swap_item_no_update(slot, held.clone());
        let new_held = if args.player.gamemode.load() == GameMode::Creative && old.is_empty() {
            held
        } else {
            old.clone()
        };
        let silent = new_held
            .get_data_component::<UseEffectsImpl>()
            .is_some_and(|effects| !effects.interact_vibrations);
        Self::changed(
            args.world,
            args.position,
            (!silent).then_some(GameEvent::ItemInteractFinish),
        );
        (!old.is_empty(), new_held)
    }

    /// Vanilla `ShelfBlock.swapHotbar`: every shelf of the chain swaps its three slots with three hotbar slots.
    fn swap_hotbar(args: &UseWithItemArgs<'_>) -> bool {
        let list = all_blocks_connected_to(args.world, args.position);
        if list.is_empty() {
            return false;
        }
        let inventory = args.player.inventory();
        let mut swapped = false;
        for (i, pos) in list.iter().enumerate() {
            let Some(block_entity) = args.world.get_block_entity(pos) else {
                continue;
            };
            let Some(shelf) = block_entity.as_any().downcast_ref::<ShelfBlockEntity>() else {
                continue;
            };
            for j in 0..ShelfBlockEntity::INVENTORY_SIZE {
                let slot = 9 - (list.len() - i) as i32 * 3 + j as i32;
                if !(0..=40).contains(&slot) {
                    continue;
                }
                let slot = slot as usize;
                let from_inventory = inventory.get_slot(slot);
                inventory.set_slot(slot, ItemStack::EMPTY.clone());
                let from_shelf = shelf.swap_item_no_update(j, from_inventory.clone());
                if !from_inventory.is_empty() || !from_shelf.is_empty() {
                    inventory.set_slot(slot, from_shelf);
                    swapped = true;
                }
            }
            Self::changed(args.world, pos, Some(GameEvent::EntityInteract));
        }
        swapped
    }
}

impl BlockBehaviour for ShelfBlock {
    fn on_place(&self, args: OnPlaceArgs<'_>) -> BlockStateId {
        let mut properties = AcaciaShelfLikeProperties::default(args.block);

        properties.facing = args.player.get_entity().get_horizontal_facing().opposite();
        properties.powered = block_receives_redstone_power(args.world, args.position);
        properties.waterlogged = args.replacing.water_source();

        properties.to_state_id(args.block)
    }

    fn get_state_for_neighbor_update(
        &self,
        args: GetStateForNeighborUpdateArgs<'_>,
    ) -> BlockStateId {
        let props = AcaciaShelfLikeProperties::from_state_id(args.state_id);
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
        {
            let entity = ShelfBlockEntity::new(*args.position);
            args.world.add_block_entity(Arc::new(entity));
        }
        // vanilla `ShelfBlock.onPlace`
        if AcaciaShelfLikeProperties::from_state_id(args.state_id).powered {
            update_self_and_neighbors_on_powering_up(
                args.world,
                args.position,
                args.state_id,
                args.old_state_id,
            );
        } else {
            update_neighbors_after_powering_down(args.world, args.position, args.state_id);
        }
    }

    fn on_state_replaced(&self, args: OnStateReplacedArgs<'_>) {
        // vanilla `affectNeighborsAfterRemoval`
        update_neighbors_after_powering_down(args.world, args.position, args.old_state_id);
    }

    fn on_neighbor_update(&self, args: OnNeighborUpdateArgs<'_>) {
        let state_id = args.world.get_block_state_id(args.position);
        if !is_shelf(state_id) {
            return;
        }
        let has_signal = block_receives_redstone_power(args.world, args.position);
        let mut props = AcaciaShelfLikeProperties::from_state_id(state_id);
        if props.powered == has_signal {
            return;
        }
        props.powered = has_signal;
        if !has_signal {
            props.side_chain = SideChainPart::Unconnected;
        }
        let new_state_id = props.to_state_id(Block::from_state_id(state_id));
        args.world
            .set_block_state(args.position, new_state_id, BlockFlags::NOTIFY_ALL);
        // the `onPlace` of the state change
        if has_signal {
            update_self_and_neighbors_on_powering_up(
                args.world,
                args.position,
                new_state_id,
                state_id,
            );
        } else {
            update_neighbors_after_powering_down(args.world, args.position, new_state_id);
        }
        play(
            args.world,
            args.position,
            if has_signal {
                Sound::BlockShelfActivate
            } else {
                Sound::BlockShelfDeactivate
            },
        );
        shelf_game_event(
            args.world,
            args.position,
            if has_signal {
                GameEvent::BlockActivate
            } else {
                GameEvent::BlockDeactivate
            },
        );
    }

    fn use_with_item(&self, args: UseWithItemArgs<'_>) -> BlockActionResult {
        if *args.equipment_slot == EquipmentSlot::OFF_HAND {
            return BlockActionResult::Pass;
        }
        let Some(block_entity) = args.world.get_block_entity(args.position) else {
            return BlockActionResult::Pass;
        };
        let Some(shelf) = block_entity.as_any().downcast_ref::<ShelfBlockEntity>() else {
            return BlockActionResult::Pass;
        };
        let props = AcaciaShelfLikeProperties::from_state_id(
            args.world.get_block_state_id(args.position),
        );
        let Some(slot) = hit_slot(*args.hit.face, args.hit.cursor_pos, props.facing) else {
            return BlockActionResult::Pass;
        };

        if !props.powered {
            let held_empty = args.item_stack.is_empty();
            let (swapped, new_held) = Self::swap_single_item(&args, shelf, slot);
            if swapped {
                play(
                    args.world,
                    args.position,
                    if held_empty {
                        Sound::BlockShelfTakeItem
                    } else {
                        Sound::BlockShelfSingleSwap
                    },
                );
            } else if held_empty {
                return BlockActionResult::Pass;
            } else {
                play(args.world, args.position, Sound::BlockShelfPlaceItem);
            }
            *args.item_stack = new_held;
            return BlockActionResult::SuccessServer;
        }

        if !Self::swap_hotbar(&args) {
            return BlockActionResult::Consume;
        }
        play(args.world, args.position, Sound::BlockShelfMultiSwap);
        let inventory = args.player.inventory();
        *args.item_stack = inventory.held_item();
        args.player.sync_inventory_to_client();
        BlockActionResult::SuccessServer
    }

    fn get_comparator_output(&self, args: GetComparatorOutputArgs<'_>) -> Option<u8> {
        // Vanilla reads a shelf only through its back face.
        let props = AcaciaShelfLikeProperties::from_state_id(args.state.id);
        if args.direction != props.facing.to_block_direction().opposite() {
            return Some(0);
        }

        if let Some(block_entity) = args.world.get_block_entity(args.position)
            && let Some(shelf) = block_entity.as_any().downcast_ref::<ShelfBlockEntity>()
        {
            let b0 = u8::from(!shelf.get_stack(0).is_empty());
            let b1 = u8::from(!shelf.get_stack(1).is_empty());
            let b2 = u8::from(!shelf.get_stack(2).is_empty());
            Some(b0 | (b1 << 1) | (b2 << 2))
        } else {
            None
        }
    }

    fn is_pathfindable(&self, state: &BlockState, computation_type: PathComputationType) -> bool {
        computation_type == PathComputationType::Water && state.is_waterlogged()
    }
}
