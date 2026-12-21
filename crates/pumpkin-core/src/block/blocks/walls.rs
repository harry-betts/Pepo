use crate::block::{
    BlockBehaviour, GetStateForNeighborUpdateArgs, OnPlaceArgs, PathComputationType,
    is_exception_for_connection,
};
use crate::world::World;
use pumpkin_data::block_properties::EastWall;
use pumpkin_data::block_properties::HorizontalFacing;
use pumpkin_data::block_properties::NorthWall;
use pumpkin_data::block_properties::SouthWall;
use pumpkin_data::block_properties::WestWall;
use pumpkin_data::fluid::Fluid;
use pumpkin_data::tag::Taggable;
use pumpkin_data::{Block, BlockDirection, BlockState, BlockStateId, tag};
use pumpkin_macros::pumpkin_block_from_tag;
use pumpkin_util::math::position::BlockPos;
use pumpkin_world::tick::TickPriority;

type FenceGateProperties = pumpkin_data::block_properties::OakFenceGateLikeProperties;
type WallProperties = pumpkin_data::block_properties::SnowBrickWallLikeProperties;

#[pumpkin_block_from_tag("minecraft:walls")]
pub struct WallBlock;

impl BlockBehaviour for WallBlock {
    fn on_place(&self, args: OnPlaceArgs<'_>) -> BlockStateId {
        let mut wall_props = WallProperties::default(args.block);
        wall_props.waterlogged = args.replacing.water_source();

        compute_wall_state(wall_props, args.world, args.block, args.position)
    }

    fn get_state_for_neighbor_update(
        &self,
        args: GetStateForNeighborUpdateArgs<'_>,
    ) -> BlockStateId {
        let wall_props = WallProperties::from_state_id(args.state_id);
        if wall_props.waterlogged {
            args.world.schedule_fluid_tick(
                &Fluid::WATER,
                *args.position,
                Fluid::WATER.flow_speed as u8,
                TickPriority::Normal,
            );
        }
        compute_wall_state(wall_props, args.world, args.block, args.position)
    }

    fn is_pathfindable(&self, _state: &BlockState, _computation_type: PathComputationType) -> bool {
        false
    }
}

pub fn compute_wall_state(
    mut wall_props: WallProperties,
    world: &World,
    block: &Block,
    block_pos: &BlockPos,
) -> BlockStateId {
    let (block_above, block_above_state) = world.get_block_and_state(&block_pos.up());
    // Vanilla `WallBlock.updateShape`: the footprint of the block above's collision shape at its lower face
    // (`getFaceShape(DOWN)`) decides tall arms (`makeWallState`) and the raised post (`shouldRaisePost`).
    // 26.4: blocks in `#wall_side_shape_override` are judged by their outline shape.
    let above_face = if block_above.has_tag(&tag::Block::MINECRAFT_WALL_SIDE_SHAPE_OVERRIDE) {
        block_above_state
            .get_block_outline_shapes()
            .filter(|b| b.min.y <= 1.0e-7 && b.max.y > 1.0e-7)
            .map(|b| (b.min.x, b.max.x, b.min.z, b.max.z))
            .collect()
    } else {
        down_face_footprint(block_above_state)
    };

    for direction in HorizontalFacing::all() {
        let other_block_pos = block_pos.offset(direction.to_offset());
        let (other_block, other_block_state) = world.get_block_and_state(&other_block_pos);

        let connected = is_connected(block, direction, other_block, other_block_state);

        let shape = if connected {
            if is_covered(&above_face, arm_test_box(direction)) {
                WallShape::Tall
            } else {
                WallShape::Low
            }
        } else {
            WallShape::None
        };

        match direction {
            HorizontalFacing::North => wall_props.north = shape.into(),
            HorizontalFacing::South => wall_props.south = shape.into(),
            HorizontalFacing::East => wall_props.east = shape.into(),
            HorizontalFacing::West => wall_props.west = shape.into(),
        }
    }

    let n_none = wall_props.north == NorthWall::None;
    let s_none = wall_props.south == SouthWall::None;
    let e_none = wall_props.east == EastWall::None;
    let w_none = wall_props.west == WestWall::None;
    let above_is_raised_wall = block_above.has_tag(&tag::Block::MINECRAFT_WALLS)
        && WallProperties::from_state_id(block_above_state.id).up;
    let not_straight =
        (n_none && s_none && e_none && w_none) || n_none != s_none || e_none != w_none;
    let straight_tall = (wall_props.north == NorthWall::Tall
        && wall_props.south == SouthWall::Tall)
        || (wall_props.east == EastWall::Tall && wall_props.west == WestWall::Tall);

    wall_props.up = if above_is_raised_wall || not_straight {
        true
    } else if straight_tall {
        false
    } else {
        block_above.has_tag(&tag::Block::MINECRAFT_WALL_POST_OVERRIDE)
            || is_covered(
                &above_face,
                (7.0 / 16.0, 9.0 / 16.0, 7.0 / 16.0, 9.0 / 16.0),
            )
    };
    wall_props.to_state_id(block)
}

/// Footprint rectangles `(min_x, max_x, min_z, max_z)` of the collision boxes touching the lower face of a block.
pub(crate) fn down_face_footprint(state: &BlockState) -> Vec<(f64, f64, f64, f64)> {
    state
        .get_block_collision_shapes()
        .filter(|b| b.min.y <= 1.0e-7 && b.max.y > 1.0e-7)
        .map(|b| (b.min.x, b.max.x, b.min.z, b.max.z))
        .collect()
}

/// Vanilla `TEST_SHAPES_WALL` (a 2 wide, 9 long box from the block edge to past the post).
fn arm_test_box(direction: HorizontalFacing) -> (f64, f64, f64, f64) {
    let (a, b, c) = (7.0 / 16.0, 9.0 / 16.0, 0.0);
    match direction {
        HorizontalFacing::North => (a, b, c, b),
        HorizontalFacing::South => (a, b, a, 1.0),
        HorizontalFacing::West => (c, b, a, b),
        HorizontalFacing::East => (a, 1.0, a, b),
    }
}

/// Vanilla `WallBlock.isCovered`: the test rectangle lies inside the union of the footprint rectangles.
#[expect(clippy::manual_midpoint, reason = "the rounding must match vanilla's")]
pub(crate) fn is_covered(face: &[(f64, f64, f64, f64)], test: (f64, f64, f64, f64)) -> bool {
    const EPS: f64 = 1.0e-7;
    let mut xs = vec![test.0, test.1];
    let mut zs = vec![test.2, test.3];
    for r in face {
        for x in [r.0, r.1] {
            if x > test.0 + EPS && x < test.1 - EPS {
                xs.push(x);
            }
        }
        for z in [r.2, r.3] {
            if z > test.2 + EPS && z < test.3 - EPS {
                zs.push(z);
            }
        }
    }
    xs.sort_by(f64::total_cmp);
    zs.sort_by(f64::total_cmp);
    for xw in xs.windows(2) {
        for zw in zs.windows(2) {
            if xw[1] - xw[0] < EPS || zw[1] - zw[0] < EPS {
                continue;
            }
            let (cx, cz) = ((xw[0] + xw[1]) / 2.0, (zw[0] + zw[1]) / 2.0);
            if !face
                .iter()
                .any(|r| cx >= r.0 && cx <= r.1 && cz >= r.2 && cz <= r.3)
            {
                return false;
            }
        }
    }
    true
}

fn is_connected(
    block: &Block,
    direction: HorizontalFacing,
    other_block: &Block,
    other_block_state: &BlockState,
) -> bool {
    let not_exception = !is_exception_for_connection(other_block);
    let mut connected = other_block == block
        || (not_exception
            && ((other_block_state.is_solid() && other_block_state.is_full_cube())
                || other_block_state.is_side_solid(BlockDirection::from_cardinal_direction(
                    direction.opposite(),
                ))))
        || other_block.has_tag(&tag::Block::MINECRAFT_WALLS)
        || other_block.has_tag(&tag::Block::MINECRAFT_BARS)
        || other_block.has_tag(&tag::Block::C_GLASS_PANES);

    // fence gates do not pass is_side_solid check
    if !connected && other_block.has_tag(&tag::Block::MINECRAFT_FENCE_GATES) {
        let fence_props = FenceGateProperties::from_state_id(other_block_state.id);
        if fence_props.facing == direction.rotate_clockwise()
            || fence_props.facing == direction.rotate_counter_clockwise()
        {
            connected = true;
        }
    }
    connected
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum WallShape {
    None,
    Low,
    Tall,
}

impl From<WallShape> for NorthWall {
    fn from(value: WallShape) -> Self {
        match value {
            WallShape::None => Self::None,
            WallShape::Low => Self::Low,
            WallShape::Tall => Self::Tall,
        }
    }
}

impl From<WallShape> for SouthWall {
    fn from(value: WallShape) -> Self {
        match value {
            WallShape::None => Self::None,
            WallShape::Low => Self::Low,
            WallShape::Tall => Self::Tall,
        }
    }
}

impl From<WallShape> for EastWall {
    fn from(value: WallShape) -> Self {
        match value {
            WallShape::None => Self::None,
            WallShape::Low => Self::Low,
            WallShape::Tall => Self::Tall,
        }
    }
}

impl From<WallShape> for WestWall {
    fn from(value: WallShape) -> Self {
        match value {
            WallShape::None => Self::None,
            WallShape::Low => Self::Low,
            WallShape::Tall => Self::Tall,
        }
    }
}
