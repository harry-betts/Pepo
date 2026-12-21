//! Vanilla `StructureTemplate.placeInWorld` shape pass (`StructurePlaceSettings.knownShape == false`).
//!
//! Once the template blocks are placed, every placed block recomputes its connection state from its final neighbours (`Block.updateFromNeighbourShapes`: fences, walls, glass panes / iron bars, stairs).
//!
//! Neighbours outside the chunk being
//! generated cannot be read, so a side that faces one keeps the state the template saved.
use std::collections::HashSet;

use pumpkin_data::block_properties::{
    DoubleBlockHalf, EastWall, HorizontalFacing, NorthWall, OakDoorLikeProperties as Door,
    OakFenceGateLikeProperties as Gate, OakFenceLikeProperties as FenceLike,
    SnowBrickWallLikeProperties as Wall, SouthWall, StairsShape, WestWall,
    WhiteWoolStairsLikeProperties as Stairs,
};
use pumpkin_data::tag::{self, Taggable};
use pumpkin_data::{Block, BlockDirection, BlockState, BlockStateId};
use pumpkin_util::math::{block_box::BlockBox, vector3::Vector3};

use crate::ProtoChunk;
use crate::generation::proto_chunk::GenerationCache;

const HORIZONTALS: [HorizontalFacing; 4] = [
    HorizontalFacing::North,
    HorizontalFacing::East,
    HorizontalFacing::South,
    HorizontalFacing::West,
];

/// `Block.isExceptionForConnection`.
fn is_exception_for_connection(block: &Block) -> bool {
    block.has_tag(&tag::Block::MINECRAFT_LEAVES)
        || block == &Block::BARRIER
        || block == &Block::CARVED_PUMPKIN
        || block == &Block::JACK_O_LANTERN
        || block == &Block::MELON
        || block == &Block::PUMPKIN
        || block.has_tag(&tag::Block::MINECRAFT_SHULKER_BOXES)
}

const fn dir(facing: HorizontalFacing) -> BlockDirection {
    BlockDirection::from_cardinal_direction(facing)
}

/// The blocks a shape update reads and writes: a single chunk (neighbours outside it are unreadable) or the 3x3 region.
pub trait ShapeLevel {
    fn read(&self, p: Vector3<i32>) -> Option<BlockStateId>;
    fn write(&mut self, p: Vector3<i32>, state: &BlockState);
}

struct ChunkLevel<'a> {
    chunk: &'a mut ProtoChunk,
    bounds: &'a BlockBox,
}

impl ShapeLevel for ChunkLevel<'_> {
    fn read(&self, p: Vector3<i32>) -> Option<BlockStateId> {
        (p.x >= self.bounds.min.x
            && p.x <= self.bounds.max.x
            && p.z >= self.bounds.min.z
            && p.z <= self.bounds.max.z)
            .then(|| self.chunk.get_block_state(&p))
    }

    fn write(&mut self, p: Vector3<i32>, state: &BlockState) {
        self.chunk.set_block_state(p.x, p.y, p.z, state);
    }
}

struct RegionLevel<'a> {
    cache: &'a mut dyn GenerationCache,
}

impl ShapeLevel for RegionLevel<'_> {
    fn read(&self, p: Vector3<i32>) -> Option<BlockStateId> {
        let chunk = self.cache.get_center_chunk();
        let (cx, cz) = (p.x >> 4, p.z >> 4);
        ((cx - chunk.x).abs() <= 1 && (cz - chunk.z).abs() <= 1)
            .then(|| GenerationCache::get_block_state(&*self.cache, &p))
    }

    fn write(&mut self, p: Vector3<i32>, state: &BlockState) {
        GenerationCache::set_block_state(&mut *self.cache, &p, state);
    }
}

type Reader<'a> = &'a dyn ShapeLevel;

const fn set_side(props: &mut FenceLike, side: HorizontalFacing, value: bool) {
    match side {
        HorizontalFacing::North => props.north = value,
        HorizontalFacing::South => props.south = value,
        HorizontalFacing::West => props.west = value,
        HorizontalFacing::East => props.east = value,
    }
}

fn fence_connects(from: &Block, to: &Block, to_state: &BlockState, side: HorizontalFacing) -> bool {
    let same_fence = to.has_tag(&tag::Block::MINECRAFT_FENCES)
        && (from.has_tag(&tag::Block::MINECRAFT_WOODEN_FENCES)
            == to.has_tag(&tag::Block::MINECRAFT_WOODEN_FENCES));
    let gate = to.has_tag(&tag::Block::MINECRAFT_FENCE_GATES) && {
        let gate_props = Gate::from_state_id(to_state.id);
        let gate_axis_x = matches!(
            gate_props.facing,
            HorizontalFacing::East | HorizontalFacing::West
        );
        let side_axis_x = matches!(side, HorizontalFacing::East | HorizontalFacing::West);
        // the gate must face along the other axis than the connection
        gate_axis_x != side_axis_x
    };
    (!is_exception_for_connection(to) && to_state.is_side_solid(dir(side.opposite())))
        || same_fence
        || gate
}

fn update_fence(reader: Reader<'_>, pos: Vector3<i32>, id: BlockStateId) -> BlockStateId {
    let block = Block::from_state_id(id);
    let mut props = FenceLike::from_state_id(id);
    for side in HORIZONTALS {
        let Some(other) = reader.read(pos + side.to_offset()) else {
            continue;
        };
        let other_block = Block::from_state_id(other);
        let connected = fence_connects(block, other_block, other.to_state(), side);
        set_side(&mut props, side, connected);
    }
    props.to_state_id(block)
}

fn update_pane(reader: Reader<'_>, pos: Vector3<i32>, id: BlockStateId) -> BlockStateId {
    let block = Block::from_state_id(id);
    let mut props = FenceLike::from_state_id(id);
    for side in HORIZONTALS {
        let Some(other) = reader.read(pos + side.to_offset()) else {
            continue;
        };
        let other_block = Block::from_state_id(other);
        let connected = other_block == block
            || (!is_exception_for_connection(other_block)
                && other.to_state().is_side_solid(dir(side.opposite())))
            || other_block.has_tag(&tag::Block::C_GLASS_PANES)
            || other_block.has_tag(&tag::Block::MINECRAFT_BARS)
            || other_block.has_tag(&tag::Block::MINECRAFT_WALLS);
        set_side(&mut props, side, connected);
    }
    props.to_state_id(block)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum WallShape {
    None,
    Low,
    Tall,
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "the signature matches its siblings and the trait"
)]
fn wall_side(props: &Wall, side: HorizontalFacing) -> WallShape {
    let none = match side {
        HorizontalFacing::North => props.north == NorthWall::None,
        HorizontalFacing::South => props.south == SouthWall::None,
        HorizontalFacing::East => props.east == EastWall::None,
        HorizontalFacing::West => props.west == WestWall::None,
    };
    if none {
        return WallShape::None;
    }
    let tall = match side {
        HorizontalFacing::North => props.north == NorthWall::Tall,
        HorizontalFacing::South => props.south == SouthWall::Tall,
        HorizontalFacing::East => props.east == EastWall::Tall,
        HorizontalFacing::West => props.west == WestWall::Tall,
    };
    if tall {
        WallShape::Tall
    } else {
        WallShape::Low
    }
}

const fn set_wall_side(props: &mut Wall, side: HorizontalFacing, shape: WallShape) {
    match side {
        HorizontalFacing::North => {
            props.north = match shape {
                WallShape::None => NorthWall::None,
                WallShape::Low => NorthWall::Low,
                WallShape::Tall => NorthWall::Tall,
            }
        }
        HorizontalFacing::South => {
            props.south = match shape {
                WallShape::None => SouthWall::None,
                WallShape::Low => SouthWall::Low,
                WallShape::Tall => SouthWall::Tall,
            }
        }
        HorizontalFacing::East => {
            props.east = match shape {
                WallShape::None => EastWall::None,
                WallShape::Low => EastWall::Low,
                WallShape::Tall => EastWall::Tall,
            }
        }
        HorizontalFacing::West => {
            props.west = match shape {
                WallShape::None => WestWall::None,
                WallShape::Low => WestWall::Low,
                WallShape::Tall => WestWall::Tall,
            }
        }
    }
}

fn wall_connects(
    block: &Block,
    side: HorizontalFacing,
    other_block: &Block,
    other: &BlockState,
) -> bool {
    let not_exception = !is_exception_for_connection(other_block);
    let mut connected = other_block == block
        || (not_exception
            && ((other.is_solid() && other.is_full_cube())
                || other.is_side_solid(dir(side.opposite()))))
        || other_block.has_tag(&tag::Block::MINECRAFT_WALLS)
        || other_block.has_tag(&tag::Block::MINECRAFT_BARS)
        || other_block.has_tag(&tag::Block::C_GLASS_PANES);
    if !connected && other_block.has_tag(&tag::Block::MINECRAFT_FENCE_GATES) {
        let gate = Gate::from_state_id(other.id);
        if gate.facing == side.rotate_clockwise() || gate.facing == side.rotate_counter_clockwise()
        {
            connected = true;
        }
    }
    connected
}

fn update_wall(reader: Reader<'_>, pos: Vector3<i32>, id: BlockStateId) -> BlockStateId {
    let block = Block::from_state_id(id);
    let mut props = Wall::from_state_id(id);
    let above_pos = pos + Vector3::new(0, 1, 0);
    let above = reader.read(above_pos);
    let above_block = above.map(Block::from_state_id);
    for side in HORIZONTALS {
        let Some(other) = reader.read(pos + side.to_offset()) else {
            continue;
        };
        let other_block = Block::from_state_id(other);
        let shape = if wall_connects(block, side, other_block, other.to_state()) {
            let raise = match (above, above_block) {
                (Some(above_id), Some(above_block)) => {
                    let above_state = above_id.to_state();
                    if above_state.is_full_cube() {
                        true
                    } else if above_block.has_tag(&tag::Block::MINECRAFT_WALLS) {
                        wall_side(&Wall::from_state_id(above_id), side) != WallShape::None
                    } else if above_block.has_tag(&tag::Block::C_GLASS_PANES)
                        || above_block.has_tag(&tag::Block::MINECRAFT_FENCES)
                        || above_block.has_tag(&tag::Block::MINECRAFT_BARS)
                    {
                        let other_props = FenceLike::from_state_id(above_id);
                        match side {
                            HorizontalFacing::North => other_props.north,
                            HorizontalFacing::South => other_props.south,
                            HorizontalFacing::East => other_props.east,
                            HorizontalFacing::West => other_props.west,
                        }
                    } else if above_block.has_tag(&tag::Block::MINECRAFT_FENCE_GATES) {
                        let gate = Gate::from_state_id(above_id);
                        (side == gate.facing.rotate_clockwise()
                            || side == gate.facing.rotate_counter_clockwise())
                            && !gate.open
                    } else {
                        false
                    }
                }
                _ => false,
            };
            if raise {
                WallShape::Tall
            } else {
                WallShape::Low
            }
        } else {
            WallShape::None
        };
        set_wall_side(&mut props, side, shape);
    }

    // `up` needs the block above; without it the saved post state stays.
    if let (Some(above_id), Some(above_block)) = (above, above_block) {
        let n = wall_side(&props, HorizontalFacing::North) != WallShape::None;
        let s = wall_side(&props, HorizontalFacing::South) != WallShape::None;
        let e = wall_side(&props, HorizontalFacing::East) != WallShape::None;
        let w = wall_side(&props, HorizontalFacing::West) != WallShape::None;
        let connected_north_south = n && s && !e && !w;
        let connected_east_west = !n && !s && e && w;
        let cross = n && s && e && w;
        let has_high_wall = HORIZONTALS
            .iter()
            .any(|d| wall_side(&props, *d) == WallShape::Tall);
        props.up = if !(cross || connected_north_south || connected_east_west)
            || (above_block.has_tag(&tag::Block::MINECRAFT_WALL_POST_OVERRIDE) && !has_high_wall)
        {
            true
        } else if above_block.has_tag(&tag::Block::MINECRAFT_WALLS) {
            Wall::from_state_id(above_id).up
        } else if above_block.has_tag(&tag::Block::MINECRAFT_FENCE_GATES) {
            let gate = Gate::from_state_id(above_id);
            if gate.open {
                false
            } else {
                match gate.facing {
                    HorizontalFacing::East | HorizontalFacing::West => connected_east_west,
                    HorizontalFacing::South | HorizontalFacing::North => connected_north_south,
                }
            }
        } else {
            false
        };
    }
    props.to_state_id(block)
}

fn stairs_at(reader: Reader<'_>, p: Vector3<i32>) -> Option<Stairs> {
    let id = reader.read(p)?;
    Block::from_state_id(id)
        .has_tag(&tag::Block::MINECRAFT_STAIRS)
        .then(|| Stairs::from_state_id(id))
}

/// `StairBlock.getStairsShape`. `None` when a neighbour it needs is outside the readable area.
#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "the signature matches its siblings and the trait"
)]
fn stairs_shape(reader: Reader<'_>, pos: Vector3<i32>, state: &Stairs) -> Option<StairsShape> {
    let same_axis = |a: HorizontalFacing, b: HorizontalFacing| {
        matches!(a, HorizontalFacing::East | HorizontalFacing::West)
            == matches!(b, HorizontalFacing::East | HorizontalFacing::West)
    };
    let facing = state.facing;
    let front_pos = pos + facing.to_offset();
    let back_pos = pos + facing.opposite().to_offset();
    if reader.read(front_pos).is_none() || reader.read(back_pos).is_none() {
        return None;
    }
    let can_take_shape = |face: HorizontalFacing| -> Option<bool> {
        let p = pos + face.to_offset();
        reader.read(p)?;
        Some(stairs_at(reader, p).is_none_or(|o| o.facing != state.facing || o.half != state.half))
    };
    if let Some(front) = stairs_at(reader, front_pos)
        && front.half == state.half
        && !same_axis(front.facing, facing)
        && can_take_shape(front.facing.opposite())?
    {
        return Some(if front.facing == facing.rotate_counter_clockwise() {
            StairsShape::OuterLeft
        } else {
            StairsShape::OuterRight
        });
    }
    if let Some(back) = stairs_at(reader, back_pos)
        && back.half == state.half
        && !same_axis(back.facing, facing)
        && can_take_shape(back.facing)?
    {
        return Some(if back.facing == facing.rotate_counter_clockwise() {
            StairsShape::InnerLeft
        } else {
            StairsShape::InnerRight
        });
    }
    Some(StairsShape::Straight)
}

/// The updated state of the block at `pos` (a fence, wall, pane / bars or stairs recomputes from its neighbours).
fn updated_state(level: Reader<'_>, pos: Vector3<i32>) -> Option<BlockStateId> {
    let id = level.read(pos)?;
    let block = Block::from_state_id(id);
    let new_id = if block.has_tag(&tag::Block::MINECRAFT_FENCES) {
        update_fence(level, pos, id)
    } else if block.has_tag(&tag::Block::MINECRAFT_WALLS) {
        update_wall(level, pos, id)
    } else if block.has_tag(&tag::Block::C_GLASS_PANES)
        || block.has_tag(&tag::Block::MINECRAFT_BARS)
    {
        update_pane(level, pos, id)
    } else if block.has_tag(&tag::Block::MINECRAFT_DOORS) {
        // `DoorBlock.updateShape`: each half copies facing / open / hinge / powered from the other half
        let mut state = Door::from_state_id(id);
        let other_pos = if state.half == DoubleBlockHalf::Lower {
            pos + Vector3::new(0, 1, 0)
        } else {
            pos + Vector3::new(0, -1, 0)
        };
        match level.read(other_pos) {
            Some(other_id) if Block::from_state_id(other_id) == block => {
                let other = Door::from_state_id(other_id);
                if other.half != state.half {
                    state.facing = other.facing;
                    state.open = other.open;
                    state.hinge = other.hinge;
                    state.powered = other.powered;
                }
                state.to_state_id(block)
            }
            _ => id,
        }
    } else if block.has_tag(&tag::Block::MINECRAFT_STAIRS) {
        let mut state = Stairs::from_state_id(id);
        match stairs_shape(level, pos, &state) {
            Some(shape) if shape != state.shape => {
                state.shape = shape;
                state.to_state_id(block)
            }
            _ => id,
        }
    } else {
        id
    };
    (new_id != id).then_some(new_id)
}

fn run_pass(level: &mut dyn ShapeLevel, placed: &HashSet<(i32, i32, i32)>, with_edges: bool) {
    const DIRS: [(i32, i32, i32); 6] = [
        (-1, 0, 0),
        (1, 0, 0),
        (0, 0, -1),
        (0, 0, 1),
        (0, -1, 0),
        (0, 1, 0),
    ];
    if with_edges {
        // vanilla `updateShapeAtEdge`: a neighbour of a placed block that the template did not place is updated too
        let mut edge: Vec<(i32, i32, i32)> = Vec::new();
        for &(x, y, z) in placed {
            for (dx, dy, dz) in DIRS {
                let n = (x + dx, y + dy, z + dz);
                if !placed.contains(&n) {
                    edge.push(n);
                }
            }
        }
        edge.sort_by_key(|&(x, y, z)| (y, z, x));
        edge.dedup();
        for (x, y, z) in edge {
            let pos = Vector3::new(x, y, z);
            if let Some(new_id) = updated_state(&*level, pos) {
                level.write(pos, BlockState::from_id(new_id));
            }
        }
    }
    let mut order: Vec<(i32, i32, i32)> = placed.iter().copied().collect();
    order.sort_by_key(|&(x, y, z)| (y, z, x));
    for (x, y, z) in order {
        let pos = Vector3::new(x, y, z);
        if let Some(new_id) = updated_state(&*level, pos) {
            level.write(pos, BlockState::from_id(new_id));
        }
    }
}

/// Runs the shape pass over `placed` (world positions inside `bounds`), lowest block first, inside one chunk.
#[expect(clippy::implicit_hasher, reason = "the maps are the default hasher's")]
pub fn update_shapes_after_placement(
    chunk: &mut ProtoChunk,
    placed: &HashSet<(i32, i32, i32)>,
    bounds: &BlockBox,
) {
    run_pass(&mut ChunkLevel { chunk, bounds }, placed, false);
}

/// The same pass through the 3x3 generation region (vanilla `WorldGenRegion`).
///
/// Neighbours in the adjacent chunks are read, and the outside neighbours of the placed blocks are updated as well (`updateShapeAtEdge`).
///
#[expect(clippy::implicit_hasher, reason = "the sets are the default hasher's")]
pub fn update_shapes_in_region(cache: &mut dyn GenerationCache, placed: &HashSet<(i32, i32, i32)>) {
    run_pass(&mut RegionLevel { cache }, placed, true);
}
