//! Port of vanilla `RailState` / `BaseRailBlock` shape logic. The order of operations (which rail connects first,
//! `removeSoftConnections`, `canConnectTo`, `hasNeighborRail`) is observable and must stay identical to vanilla.

use std::sync::Arc;

use pumpkin_data::{
    Block, BlockDirection, BlockStateId,
    block_properties::{HorizontalFacing, RailShape},
    tag::{self, Taggable},
};
use pumpkin_util::math::position::BlockPos;
use pumpkin_world::world::{BlockAccessor, BlockFlags};

use crate::world::World;

use super::RailProperties;

const NORTH: (i32, i32, i32) = (0, 0, -1);
const SOUTH: (i32, i32, i32) = (0, 0, 1);
const WEST: (i32, i32, i32) = (-1, 0, 0);
const EAST: (i32, i32, i32) = (1, 0, 0);

const fn off(pos: &BlockPos, d: (i32, i32, i32)) -> BlockPos {
    BlockPos::new(pos.0.x + d.0, pos.0.y + d.1, pos.0.z + d.2)
}

fn is_rail(world: &World, pos: &BlockPos) -> bool {
    world.get_block(pos).has_tag(&tag::Block::MINECRAFT_RAILS)
}

/// Vanilla `BaseRailBlock.canSupportRigidBlock(level, pos.below())` for the rail at `pos`.
pub(super) fn can_place_rail_at(world: &dyn BlockAccessor, pos: &BlockPos) -> bool {
    let state = world.get_block_state(&pos.down());
    state.is_side_solid(BlockDirection::Up)
}

/// Vanilla `BaseRailBlock.shouldBeRemoved`.
pub(super) fn should_be_removed(world: &World, pos: &BlockPos, shape: RailShape) -> bool {
    if !can_place_rail_at(world, pos) {
        return true;
    }
    let toward = match shape {
        RailShape::AscendingEast => EAST,
        RailShape::AscendingWest => WEST,
        RailShape::AscendingNorth => NORTH,
        RailShape::AscendingSouth => SOUTH,
        _ => return false,
    };
    !can_place_rail_at(world, &off(pos, toward))
}

pub(super) struct RailState<'a> {
    world: &'a Arc<World>,
    pos: BlockPos,
    block: &'a Block,
    state_id: BlockStateId,
    is_straight: bool,
    connections: Vec<BlockPos>,
}

impl<'a> RailState<'a> {
    pub(super) fn new(
        world: &'a Arc<World>,
        pos: BlockPos,
        block: &'a Block,
        state_id: BlockStateId,
    ) -> Self {
        let props = RailProperties::new(state_id, block);
        let mut state = Self {
            world,
            pos,
            block,
            state_id,
            is_straight: !props.can_curve(),
            connections: Vec::with_capacity(2),
        };
        state.update_connections(props.shape());
        state
    }

    pub(super) const fn state_id(&self) -> BlockStateId {
        self.state_id
    }

    fn update_connections(&mut self, shape: RailShape) {
        let p = self.pos;
        let (a, b) = match shape {
            RailShape::NorthSouth => (off(&p, NORTH), off(&p, SOUTH)),
            RailShape::EastWest => (off(&p, WEST), off(&p, EAST)),
            RailShape::AscendingEast => (off(&p, WEST), off(&p, (1, 1, 0))),
            RailShape::AscendingWest => (off(&p, (-1, 1, 0)), off(&p, EAST)),
            RailShape::AscendingNorth => (off(&p, (0, 1, -1)), off(&p, SOUTH)),
            RailShape::AscendingSouth => (off(&p, NORTH), off(&p, (0, 1, 1))),
            RailShape::SouthEast => (off(&p, EAST), off(&p, SOUTH)),
            RailShape::SouthWest => (off(&p, WEST), off(&p, SOUTH)),
            RailShape::NorthWest => (off(&p, WEST), off(&p, NORTH)),
            RailShape::NorthEast => (off(&p, EAST), off(&p, NORTH)),
        };
        self.connections.clear();
        self.connections.push(a);
        self.connections.push(b);
    }

    fn remove_soft_connections(&mut self) {
        let mut i = 0;
        while i < self.connections.len() {
            match self.get_rail(&self.connections[i]) {
                Some(rail) if rail.connects_to(self) => {
                    self.connections[i] = rail.pos;
                    i += 1;
                }
                _ => {
                    self.connections.remove(i);
                }
            }
        }
    }

    fn has_rail(&self, pos: &BlockPos) -> bool {
        is_rail(self.world, pos)
            || is_rail(self.world, &pos.up())
            || is_rail(self.world, &pos.down())
    }

    fn get_rail(&self, pos: &BlockPos) -> Option<Self> {
        for p in [*pos, pos.up(), pos.down()] {
            let (block, state_id) = self.world.get_block_and_state_id(&p);
            if block.has_tag(&tag::Block::MINECRAFT_RAILS) {
                return Some(RailState::new(self.world, p, block, state_id));
            }
        }
        None
    }

    fn connects_to(&self, other: &RailState) -> bool {
        self.has_connection(&other.pos)
    }

    fn has_connection(&self, pos: &BlockPos) -> bool {
        self.connections
            .iter()
            .any(|c| c.0.x == pos.0.x && c.0.z == pos.0.z)
    }

    pub(super) fn count_potential_connections(&self) -> usize {
        [NORTH, SOUTH, WEST, EAST]
            .into_iter()
            .filter(|d| self.has_rail(&off(&self.pos, *d)))
            .count()
    }

    fn can_connect_to(&self, other: &RailState) -> bool {
        !self.connects_to(other) || self.connections.len() != 2
    }

    fn set_shape(&mut self, shape: RailShape) {
        let mut props = RailProperties::new(self.state_id, self.block);
        props.set_shape(shape);
        self.state_id = props.to_state_id(self.block);
    }

    #[expect(
        clippy::useless_let_if_seq,
        reason = "the branches follow vanilla's statements"
    )]
    fn connect_to(&mut self, other: &RailState) {
        self.connections.push(other.pos);
        let p = self.pos;
        let n = self.has_connection(&off(&p, NORTH));
        let s = self.has_connection(&off(&p, SOUTH));
        let w = self.has_connection(&off(&p, WEST));
        let e = self.has_connection(&off(&p, EAST));
        let mut shape = None;
        if n || s {
            shape = Some(RailShape::NorthSouth);
        }
        if w || e {
            shape = Some(RailShape::EastWest);
        }
        if !self.is_straight {
            if s && e && !n && !w {
                shape = Some(RailShape::SouthEast);
            }
            if s && w && !n && !e {
                shape = Some(RailShape::SouthWest);
            }
            if n && w && !s && !e {
                shape = Some(RailShape::NorthWest);
            }
            if n && e && !s && !w {
                shape = Some(RailShape::NorthEast);
            }
        }
        if shape == Some(RailShape::NorthSouth) {
            if is_rail(self.world, &off(&p, NORTH).up()) {
                shape = Some(RailShape::AscendingNorth);
            }
            if is_rail(self.world, &off(&p, SOUTH).up()) {
                shape = Some(RailShape::AscendingSouth);
            }
        }
        if shape == Some(RailShape::EastWest) {
            if is_rail(self.world, &off(&p, EAST).up()) {
                shape = Some(RailShape::AscendingEast);
            }
            if is_rail(self.world, &off(&p, WEST).up()) {
                shape = Some(RailShape::AscendingWest);
            }
        }
        self.set_shape(shape.unwrap_or(RailShape::NorthSouth));
        self.world
            .set_block_state(&self.pos, self.state_id, BlockFlags::NOTIFY_ALL);
    }

    fn has_neighbor_rail(&self, pos: &BlockPos) -> bool {
        let Some(mut rail) = self.get_rail(pos) else {
            return false;
        };
        rail.remove_soft_connections();
        self.can_connect_to(&rail)
    }

    /// Vanilla `RailState.place`.
    #[expect(
        clippy::too_many_lines,
        reason = "one flat sequence that follows vanilla's source"
    )]
    pub(super) fn place(&mut self, has_signal: bool, first: bool, default_shape: RailShape) {
        let p = self.pos;
        let (np, sp, wp, ep) = (off(&p, NORTH), off(&p, SOUTH), off(&p, WEST), off(&p, EAST));
        let n = self.has_neighbor_rail(&np);
        let s = self.has_neighbor_rail(&sp);
        let w = self.has_neighbor_rail(&wp);
        let e = self.has_neighbor_rail(&ep);
        let mut shape = None;
        let n_or_s = n || s;
        let w_or_e = w || e;
        if n_or_s && !w_or_e {
            shape = Some(RailShape::NorthSouth);
        }
        if w_or_e && !n_or_s {
            shape = Some(RailShape::EastWest);
        }
        let se = s && e;
        let sw = s && w;
        let ne = n && e;
        let nw = n && w;
        if !self.is_straight {
            if se && !n && !w {
                shape = Some(RailShape::SouthEast);
            }
            if sw && !n && !e {
                shape = Some(RailShape::SouthWest);
            }
            if nw && !s && !e {
                shape = Some(RailShape::NorthWest);
            }
            if ne && !s && !w {
                shape = Some(RailShape::NorthEast);
            }
        }
        if shape.is_none() {
            if n_or_s && w_or_e {
                shape = Some(default_shape);
            } else if n_or_s {
                shape = Some(RailShape::NorthSouth);
            } else if w_or_e {
                shape = Some(RailShape::EastWest);
            }
            if !self.is_straight {
                if has_signal {
                    if se {
                        shape = Some(RailShape::SouthEast);
                    }
                    if sw {
                        shape = Some(RailShape::SouthWest);
                    }
                    if ne {
                        shape = Some(RailShape::NorthEast);
                    }
                    if nw {
                        shape = Some(RailShape::NorthWest);
                    }
                } else {
                    if nw {
                        shape = Some(RailShape::NorthWest);
                    }
                    if ne {
                        shape = Some(RailShape::NorthEast);
                    }
                    if sw {
                        shape = Some(RailShape::SouthWest);
                    }
                    if se {
                        shape = Some(RailShape::SouthEast);
                    }
                }
            }
        }
        if shape == Some(RailShape::NorthSouth) {
            if is_rail(self.world, &np.up()) {
                shape = Some(RailShape::AscendingNorth);
            }
            if is_rail(self.world, &sp.up()) {
                shape = Some(RailShape::AscendingSouth);
            }
        }
        if shape == Some(RailShape::EastWest) {
            if is_rail(self.world, &ep.up()) {
                shape = Some(RailShape::AscendingEast);
            }
            if is_rail(self.world, &wp.up()) {
                shape = Some(RailShape::AscendingWest);
            }
        }
        let shape = shape.unwrap_or(default_shape);
        self.update_connections(shape);
        self.set_shape(shape);
        if first || self.world.get_block_state_id(&self.pos) != self.state_id {
            self.world
                .set_block_state(&self.pos, self.state_id, BlockFlags::NOTIFY_ALL);
            for i in 0..self.connections.len() {
                let Some(mut rail) = self.get_rail(&self.connections[i]) else {
                    continue;
                };
                rail.remove_soft_connections();
                if rail.can_connect_to(self) {
                    rail.connect_to(self);
                }
            }
        }
    }
}

/// Vanilla `BaseRailBlock.updateDir`: returns the resulting state.
pub(super) fn update_dir(
    world: &Arc<World>,
    block: &Block,
    pos: &BlockPos,
    state_id: BlockStateId,
    first: bool,
) -> BlockStateId {
    let shape = RailProperties::new(state_id, block).shape();
    let has_signal = super::super::block_receives_redstone_power(world, pos);
    let mut rail = RailState::new(world, *pos, block, state_id);
    rail.place(has_signal, first, shape);
    rail.state_id()
}

/// Vanilla `BaseRailBlock.onPlace` front half: `updateDir(first = true)`, then for straight rails
/// `level.neighborChanged(pos, this)`. Returns the state after `updateDir`.
pub(super) fn on_place_update(
    world: &Arc<World>,
    block: &Block,
    pos: &BlockPos,
    state_id: BlockStateId,
    old_state_id: BlockStateId,
) -> Option<BlockStateId> {
    if Block::from_state_id(old_state_id) == block {
        return None;
    }
    Some(update_dir(world, block, pos, state_id, true))
}

/// Vanilla `BaseRailBlock.getStateForPlacement` shape: east-west when facing east or west.
pub(super) const fn placement_shape(facing: HorizontalFacing) -> RailShape {
    match facing {
        HorizontalFacing::East | HorizontalFacing::West => RailShape::EastWest,
        _ => RailShape::NorthSouth,
    }
}

/// Vanilla `block.defaultBlockState().isSignalSource()`.
pub(super) fn is_signal_source(world: &World, block: &Block) -> bool {
    BlockDirection::all().into_iter().any(|dir| {
        world
            .block_registry
            .emits_redstone_power(block, block.default_state, dir)
    })
}

/// Vanilla `BaseRailBlock.neighborChanged` removal part. Returns true when the rail was removed.
pub(super) fn remove_if_needed(world: &Arc<World>, block: &Block, pos: &BlockPos) -> bool {
    let (current, state_id) = world.get_block_and_state_id(pos);
    if current != block {
        return true;
    }
    let shape = RailProperties::new(state_id, block).shape();
    if should_be_removed(world, pos, shape) {
        world.break_block(pos, None, BlockFlags::NOTIFY_ALL);
        return true;
    }
    false
}
