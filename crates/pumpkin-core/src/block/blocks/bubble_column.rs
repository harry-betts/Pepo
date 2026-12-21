use std::sync::Arc;

use pumpkin_data::block_properties::BubbleColumnLikeProperties;
use pumpkin_data::fluid::Fluid;
use pumpkin_data::tag::{self, Taggable};
use pumpkin_data::{Block, BlockDirection, BlockId, BlockStateId};
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::math::vector3::Vector3;
use pumpkin_world::tick::TickPriority;
use pumpkin_world::world::BlockFlags;

use crate::block::{
    BlockBehaviour, BlockMetadata, GetStateForNeighborUpdateArgs, OnEntityCollisionArgs,
    OnNeighborUpdateArgs, OnScheduledTickArgs, PlacedArgs,
};
use crate::world::World;

/// Delay of the bubble column block tick scheduled by water (`LiquidBlock.tryScheduleBubbleBlockColumn`).
const CREATE_DELAY_TICKS: u8 = 20;
/// Delay of the tick scheduled by a bubble column (`BubbleColumnBlock.updateShape`).
const UPDATE_DELAY_TICKS: u8 = 5;

const UPWARD_ACCELERATION: f64 = 0.06;
const UPWARD_MAX_SPEED: f64 = 0.7;
pub(crate) const SURFACE_UPWARD_ACCELERATION: f64 = 0.1;
const SURFACE_UPWARD_MAX_SPEED: f64 = 1.8;
const DOWNWARD_ACCELERATION: f64 = -0.03;
const DOWNWARD_MIN_SPEED: f64 = -0.3;

pub struct BubbleColumnBlock;

impl BlockMetadata for BubbleColumnBlock {
    fn ids() -> Box<[BlockId]> {
        [BlockId::BUBBLE_COLUMN, BlockId::WATER].into()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum BubbleColumnKind {
    Upward,
    Downward,
}

fn kind_from_state(state: BlockStateId) -> BubbleColumnKind {
    if BubbleColumnLikeProperties::from_state_id(state).r#drag {
        BubbleColumnKind::Downward
    } else {
        BubbleColumnKind::Upward
    }
}

fn enables_push_up(block: &Block) -> bool {
    block.has_tag(&tag::Block::MINECRAFT_ENABLES_BUBBLE_COLUMN_PUSH_UP)
}

fn enables_drag_down(block: &Block) -> bool {
    block.has_tag(&tag::Block::MINECRAFT_ENABLES_BUBBLE_COLUMN_DRAG_DOWN)
}

/// Vanilla `LiquidBlock.shouldBubbleColumnOccupy`: a full source of a `#bubble_column_can_occupy` fluid.
fn is_full_source_water(state: BlockStateId) -> bool {
    let Some(fluid) = Fluid::from_state_id(state) else {
        return false;
    };
    fluid.has_tag(&tag::Fluid::MINECRAFT_BUBBLE_COLUMN_CAN_OCCUPY)
        && fluid.is_source(state)
        && fluid
            .states
            .iter()
            .any(|s| s.block_state_id == state && s.is_still && s.is_source)
}

/// Vanilla `BubbleColumnBlock.canOccupy`: a bubble column or a water `LiquidBlock` source of full height.
fn can_occupy(state: BlockStateId) -> bool {
    let block = Block::from_state_id(state);
    block == &Block::BUBBLE_COLUMN || (block == &Block::WATER && is_full_source_water(state))
}

fn water_source_state() -> BlockStateId {
    Fluid::WATER
        .states
        .iter()
        .find(|state| state.is_still && state.is_source)
        .map_or(BlockStateId::new_or_air(0), |state| state.block_state_id)
}

fn bubble_column_state(drag: bool) -> BlockStateId {
    BubbleColumnLikeProperties { drag }.to_state_id(&Block::BUBBLE_COLUMN)
}

/// Vanilla `BubbleColumnBlock.getColumnState(block, below, state)`.
fn column_state(below_state: BlockStateId, state: BlockStateId) -> BlockStateId {
    let below_block = Block::from_state_id(below_state);
    if below_block == &Block::BUBBLE_COLUMN {
        return below_state;
    }
    if enables_push_up(below_block) {
        return bubble_column_state(false);
    }
    if enables_drag_down(below_block) {
        return bubble_column_state(true);
    }
    if Block::from_state_id(state) == &Block::BUBBLE_COLUMN {
        return water_source_state();
    }
    state
}

/// Vanilla `BubbleColumnBlock.updateColumn(block, level, pos, state, below)`: re-derives the whole column upwards from
/// `pos` in one go (`setBlock` flags 2: no neighbour updates).
fn update_column(world: &Arc<World>, position: &BlockPos, below_state: BlockStateId) {
    let state = world.get_block_state_id(position);
    if !can_occupy(state) {
        return;
    }
    let new_state = column_state(below_state, state);
    world.set_block_state(position, new_state, BlockFlags::NOTIFY_LISTENERS);
    let mut cursor = position.up();
    while can_occupy(world.get_block_state_id(&cursor)) {
        let old = world.set_block_state(&cursor, new_state, BlockFlags::NOTIFY_LISTENERS);
        if old == new_state {
            return;
        }
        cursor = cursor.up();
    }
}

/// Vanilla `LiquidBlock.tryScheduleBubbleBlockColumn`: water above a column base schedules its own block tick.
fn try_schedule_column(world: &World, position: &BlockPos, below_state: BlockStateId) {
    let below_block = Block::from_state_id(below_state);
    if enables_drag_down(below_block) || enables_push_up(below_block) {
        world.schedule_block_tick(
            &Block::WATER,
            *position,
            CREATE_DELAY_TICKS,
            TickPriority::Normal,
        );
    }
}

fn bubble_column_vertical_velocity(
    current_y: f64,
    kind: BubbleColumnKind,
    at_surface: bool,
) -> f64 {
    match (kind, at_surface) {
        (BubbleColumnKind::Upward, true) => {
            (current_y + SURFACE_UPWARD_ACCELERATION).min(SURFACE_UPWARD_MAX_SPEED)
        }
        (BubbleColumnKind::Upward, false) => {
            (current_y + UPWARD_ACCELERATION).min(UPWARD_MAX_SPEED)
        }
        (BubbleColumnKind::Downward, _) => {
            (current_y + DOWNWARD_ACCELERATION).max(DOWNWARD_MIN_SPEED)
        }
    }
}

fn bubble_column_velocity(
    current: Vector3<f64>,
    kind: BubbleColumnKind,
    at_surface: bool,
) -> Vector3<f64> {
    Vector3::new(
        current.x,
        bubble_column_vertical_velocity(current.y, kind, at_surface),
        current.z,
    )
}

impl BlockBehaviour for BubbleColumnBlock {
    fn on_entity_collision(&self, args: OnEntityCollisionArgs<'_>) {
        if args.block != &Block::BUBBLE_COLUMN {
            return;
        }

        let kind = kind_from_state(args.state.id);
        let at_surface = args.world.get_block(&args.position.up()) == &Block::AIR;
        // vanilla `AbstractBoat` overrides `onAboveBubbleColumn` (it counts down in its own tick instead) but not
        // `onInsideBubbleColumn`
        if at_surface
            && args
                .entity
                .cast_any()
                .is::<crate::entity::vehicle::boat::BoatEntity>()
        {
            return;
        }
        let entity = args.entity.get_entity();
        entity.velocity.store(bubble_column_velocity(
            entity.velocity.load(),
            kind,
            at_surface,
        ));

        if let Some(player) = args.entity.get_player() {
            player.breath_manager.reset(player);
        }
    }

    /// `LiquidBlock.onPlace` (water only): a full source schedules the column tick.
    fn placed(&self, args: PlacedArgs<'_>) {
        if args.block == &Block::WATER && is_full_source_water(args.state_id) {
            let below = args.world.get_block_state_id(&args.position.down());
            try_schedule_column(args.world, args.position, below);
        }
    }

    /// `LiquidBlock.neighborChanged`.
    fn on_neighbor_update(&self, args: OnNeighborUpdateArgs<'_>) {
        if args.block != &Block::WATER {
            return;
        }
        let state = args.world.get_block_state_id(args.position);
        if is_full_source_water(state) {
            let below = args.world.get_block_state_id(&args.position.down());
            try_schedule_column(args.world, args.position, below);
        }
    }

    /// `BubbleColumnBlock.updateShape` and the bubble part of `LiquidBlock.updateShape`.
    fn get_state_for_neighbor_update(
        &self,
        args: GetStateForNeighborUpdateArgs<'_>,
    ) -> BlockStateId {
        if args.block == &Block::WATER {
            if args.direction == BlockDirection::Down && is_full_source_water(args.state_id) {
                try_schedule_column(args.world, args.position, args.neighbor_state_id);
            }
            return args.state_id;
        }
        args.world.schedule_fluid_tick(
            &Fluid::WATER,
            *args.position,
            Fluid::WATER.flow_speed as u8,
            TickPriority::Normal,
        );
        let below_block =
            Block::from_state_id(args.world.get_block_state_id(&args.position.down()));
        let can_survive = below_block == &Block::BUBBLE_COLUMN
            || enables_push_up(below_block)
            || enables_drag_down(below_block);
        let neighbor_block = Block::from_state_id(args.neighbor_state_id);
        if !can_survive
            || args.direction == BlockDirection::Down
            || (args.direction == BlockDirection::Up
                && neighbor_block != &Block::BUBBLE_COLUMN
                && can_occupy(args.neighbor_state_id))
        {
            args.world.schedule_block_tick(
                &Block::BUBBLE_COLUMN,
                *args.position,
                UPDATE_DELAY_TICKS,
                TickPriority::Normal,
            );
        }
        args.state_id
    }

    /// `LiquidBlock.tick` (water) and `BubbleColumnBlock.tick`.
    fn on_scheduled_tick(&self, args: OnScheduledTickArgs<'_>) {
        let state = args.world.get_block_state_id(args.position);
        if args.block == &Block::WATER && !is_full_source_water(state) {
            return;
        }
        let below = args.world.get_block_state_id(&args.position.down());
        update_column(args.world, args.position, below);
    }
}
