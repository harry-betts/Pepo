use super::physics;
use crate::world::World;
use pumpkin_data::{
    Block, BlockDirection, BlockStateId,
    fluid::{EnumVariants, Falling, Fluid, FluidProperties, Level},
};
use pumpkin_util::math::position::BlockPos;
use pumpkin_world::{tick::TickPriority, world::BlockFlags};
use std::sync::Arc;
pub type FlowingFluidProperties = pumpkin_data::fluid::FlowingWaterLikeFluidProperties;

#[allow(async_fn_in_trait)]
pub trait FlowingFluid: Send + Sync {
    fn get_level_decrease_per_block(&self, world: &World) -> i32;
    fn get_flow_speed(&self, world: &World) -> u8;

    fn get_source(&self, fluid: &Fluid, falling: bool) -> FlowingFluidProperties {
        let mut source_props = FlowingFluidProperties::default(fluid);
        source_props.level = Level::L8;
        source_props.falling = if falling {
            Falling::True
        } else {
            Falling::False
        };
        source_props
    }

    fn get_flowing(&self, fluid: &Fluid, level: Level, falling: bool) -> FlowingFluidProperties {
        let mut flowing_props = FlowingFluidProperties::default(fluid);
        flowing_props.level = level;
        flowing_props.falling = if falling {
            Falling::True
        } else {
            Falling::False
        };
        flowing_props
    }

    fn get_max_flow_distance(&self, world: &World) -> i32;
    fn can_convert_to_source(&self, world: &Arc<World>) -> bool;

    /// Vanilla `FlowingFluid.tick`.
    ///
    /// Re-evaluates a non-source cell (`getNewLiquid`), writes the new state with `setBlockAndUpdate` (flags 3;
    /// the block's `onPlace` schedules its own tick before the neighbours are notified) and then schedules the
    /// tick again, and finally calls `spread`.
    fn on_scheduled_tick_internal(&self, world: &Arc<World>, fluid: &Fluid, block_pos: &BlockPos) {
        let mut cur = fl_at(world, block_pos);
        if cur.is_empty() || !fluid.matches_type(cur.fluid) {
            return;
        }
        if !cur.source {
            let current_state_id = world.get_block_state_id(block_pos);
            match self.get_new_liquid(world, fluid, block_pos) {
                None => {
                    world.set_block_state(
                        block_pos,
                        Block::AIR.default_state.id,
                        BlockFlags::NOTIFY_ALL,
                    );
                    return; // `spread` of an empty fluid state does nothing
                }
                Some(new_props) => {
                    let new_state_id = new_props.to_state_id(fluid);
                    if new_state_id != current_state_id {
                        world.set_block_state(block_pos, new_state_id, BlockFlags::NOTIFY_ALL);
                        let tick_delay = self.get_flow_speed(world);
                        world.schedule_fluid_tick(
                            fluid,
                            *block_pos,
                            tick_delay,
                            TickPriority::Normal,
                        );
                        cur = Fl::from_props(fluid, &new_props);
                    }
                }
            }
        }
        self.spread(world, fluid, block_pos, &cur);
    }

    /// Whether this fluid is water (`LiquidBlockContainer.canPlaceLiquid` only accepts water).
    fn is_water(&self) -> bool;

    /// Vanilla `FlowingFluid.canHoldSpecificFluid` for the flowing fluid type: a `LiquidBlockContainer` (waterloggable
    /// block, kelp, seagrass) refuses it (`canPlaceLiquid` compares with the still `Fluids.WATER`).
    fn can_hold_specific(&self, state_id: BlockStateId) -> bool {
        !physics::is_liquid_container(state_id)
    }

    /// Vanilla `canHoldSpecificFluid(.., newLiquid.getType())` in `spread`/`getSpread`: when the new liquid is a source
    /// (conversion) a waterloggable block accepts it (`placeLiquid`).
    fn can_hold_new(&self, state_id: BlockStateId, new_liquid: &FlowingFluidProperties) -> bool {
        if !physics::is_liquid_container(state_id) {
            return true;
        }
        let is_source = new_liquid.level == Level::L8 && new_liquid.falling != Falling::True;
        self.is_water() && is_source && physics::can_place_liquid(state_id, true)
    }

    /// Vanilla `FlowingFluid.canMaybePassThrough` (`state_id` is the state of the cell the fluid leaves).
    fn can_maybe_pass_through(
        &self,
        fluid: &Fluid,
        state_id: BlockStateId,
        direction: BlockDirection,
        neighbor_state_id: BlockStateId,
        neighbor_fluid: &Fl,
    ) -> bool {
        !neighbor_fluid.is_source_of(fluid)
            && physics::can_hold_any_fluid(neighbor_state_id)
            && physics::can_pass_through_wall(direction, state_id, neighbor_state_id)
    }

    /// Vanilla `FlowingFluid.canPassThrough`.
    fn can_pass_through(
        &self,
        fluid: &Fluid,
        state_id: BlockStateId,
        direction: BlockDirection,
        neighbor_state_id: BlockStateId,
        neighbor_fluid: &Fl,
    ) -> bool {
        self.can_maybe_pass_through(
            fluid,
            state_id,
            direction,
            neighbor_state_id,
            neighbor_fluid,
        ) && self.can_hold_specific(neighbor_state_id)
    }

    /// Vanilla `FlowingFluid.isWaterHole` (`below` is the position under the cell in question).
    fn is_water_hole(&self, world: &Arc<World>, fluid: &Fluid, below: &BlockPos) -> bool {
        let below_id = world.get_block_state_id(below);
        // vanilla `isWaterHole` first requires `canPassThroughWall(DOWN, ..)` between the cell and `below`
        if !physics::can_pass_through_wall(
            BlockDirection::Down,
            world.get_block_state_id(&below.up()),
            below_id,
        ) {
            return false;
        }
        if fluid.matches_type(fl_at(world, below).fluid) {
            return true;
        }
        physics::can_hold_any_fluid(below_id) && self.can_hold_specific(below_id)
    }

    /// Vanilla `FluidState.canBeReplacedWith` of the fluid currently in the target cell.
    fn can_be_replaced_with(&self, target: &Fl, new_fluid: &Fluid, down: bool) -> bool {
        let new_is_water = new_fluid.matches_type(&Fluid::WATER);
        if target.is_empty() {
            true
        } else if target.fluid.matches_type(&Fluid::WATER) {
            down && !new_is_water
        } else if target.fluid.matches_type(&Fluid::LAVA) {
            // LavaFluid.canBeReplacedWith: height >= 0.44444445 && new fluid is water
            target.amount >= 4 && new_is_water
        } else {
            true
        }
    }

    /// Vanilla `FlowingFluid.spread`.
    fn spread(&self, world: &Arc<World>, fluid: &Fluid, pos: &BlockPos, cur: &Fl) {
        if cur.is_empty() {
            return;
        }
        let below = pos.down();
        let below_id = world.get_block_state_id(&below);
        let below_fluid = fl_at(world, &below);
        if self.can_maybe_pass_through(
            fluid,
            world.get_block_state_id(pos),
            BlockDirection::Down,
            below_id,
            &below_fluid,
        ) && let Some(new_below) = self.get_new_liquid(world, fluid, &below)
            && self.can_be_replaced_with(&below_fluid, fluid, true)
            && self.can_hold_new(below_id, &new_below)
        {
            self.spread_to(world, fluid, &below, new_below.to_state_id(fluid), true);
            if self.source_neighbor_count(world, fluid, pos) >= 3 {
                self.spread_to_sides(world, fluid, pos, cur);
            }
            return;
        }
        if cur.source || !self.is_water_hole(world, fluid, &below) {
            self.spread_to_sides(world, fluid, pos, cur);
        }
    }

    /// Vanilla `FlowingFluid.spreadToSides`.
    #[expect(
        clippy::useless_let_if_seq,
        reason = "the branches follow vanilla's statements"
    )]
    fn spread_to_sides(&self, world: &Arc<World>, fluid: &Fluid, pos: &BlockPos, cur: &Fl) {
        let mut neighbor_amount = cur.amount - self.get_level_decrease_per_block(world);
        if cur.falling {
            neighbor_amount = 7;
        }
        if neighbor_amount <= 0 {
            return;
        }
        let (spreads, count) = self.get_spread(world, fluid, pos);
        for &(direction, state_id) in spreads.iter().take(count) {
            let side_pos = pos.offset(direction.to_offset());
            self.spread_to(world, fluid, &side_pos, state_id, false);
        }
    }

    /// Vanilla `FlowingFluid.sourceNeighborCount`.
    fn source_neighbor_count(&self, world: &Arc<World>, fluid: &Fluid, pos: &BlockPos) -> i32 {
        let mut count = 0;
        for direction in HORIZONTAL {
            let neighbor_pos = pos.offset(direction.to_offset());
            if fl_at(world, &neighbor_pos).is_source_of(fluid) {
                count += 1;
            }
        }
        count
    }

    /// Vanilla `FlowingFluid.getNewLiquid`; `None` is the empty fluid state.
    fn get_new_liquid(
        &self,
        world: &Arc<World>,
        fluid: &Fluid,
        block_pos: &BlockPos,
    ) -> Option<FlowingFluidProperties> {
        let mut highest = 0;
        let mut source_neighbors = 0;
        let cur_state_id = world.get_block_state_id(block_pos);
        for direction in HORIZONTAL {
            let neighbor_pos = block_pos.offset(direction.to_offset());
            let neighbor = fl_at(world, &neighbor_pos);
            if !fluid.matches_type(neighbor.fluid)
                || !physics::can_pass_through_wall(
                    direction,
                    cur_state_id,
                    world.get_block_state_id(&neighbor_pos),
                )
            {
                continue;
            }
            if neighbor.source {
                source_neighbors += 1;
            }
            highest = highest.max(neighbor.amount);
        }

        if source_neighbors >= 2 && self.can_convert_to_source(world) {
            let below_pos = block_pos.down();
            let below_state = world.get_block_state(&below_pos);
            if below_state.is_solid() || fl_at(world, &below_pos).is_source_of(fluid) {
                return Some(self.get_source(fluid, false));
            }
        }

        let above = fl_at(world, &block_pos.up());
        if !above.is_empty()
            && fluid.matches_type(above.fluid)
            && physics::can_pass_through_wall(
                BlockDirection::Up,
                cur_state_id,
                world.get_block_state_id(&block_pos.up()),
            )
        {
            return Some(self.get_flowing(fluid, Level::L8, true));
        }

        let new_amount = highest - self.get_level_decrease_per_block(world);
        if new_amount <= 0 {
            None
        } else {
            Some(self.get_flowing(fluid, Level::from_index(new_amount as u16 - 1), false))
        }
    }

    /// Vanilla `FlowingFluid.getSpread`: the horizontal directions with the shortest way down, as (direction,
    /// new state) in `EnumMap<Direction>` order (NORTH, SOUTH, WEST, EAST).
    fn get_spread(
        &self,
        world: &Arc<World>,
        fluid: &Fluid,
        pos: &BlockPos,
    ) -> ([(BlockDirection, BlockStateId); 4], usize) {
        let mut lowest = 1000;
        let cur_state_id = world.get_block_state_id(pos);
        let mut slots: [Option<BlockStateId>; 4] = [None; 4];
        for direction in HORIZONTAL {
            let rel_pos = pos.offset(direction.to_offset());
            let rel_id = world.get_block_state_id(&rel_pos);
            let rel_fluid = fl_at(world, &rel_pos);
            if !self.can_maybe_pass_through(fluid, cur_state_id, direction, rel_id, &rel_fluid) {
                continue;
            }
            let Some(new_liquid) = self.get_new_liquid(world, fluid, &rel_pos) else {
                continue;
            };
            if !self.can_hold_new(rel_id, &new_liquid) {
                continue;
            }
            let distance = if self.is_water_hole(world, fluid, &rel_pos.down()) {
                0
            } else {
                self.get_slope_distance(world, fluid, &rel_pos, 1, direction.opposite())
            };
            if distance < lowest {
                slots = [None; 4];
            }
            if distance <= lowest {
                if self.can_be_replaced_with(&rel_fluid, fluid, false) {
                    slots[enum_order(direction)] = Some(new_liquid.to_state_id(fluid));
                }
                lowest = distance;
            }
        }
        let mut out = [(BlockDirection::North, BlockStateId::default()); 4];
        let mut count = 0;
        for direction in ENUM_ORDER {
            if let Some(state_id) = slots[enum_order(direction)] {
                out[count] = (direction, state_id);
                count += 1;
            }
        }
        (out, count)
    }

    /// Vanilla `FlowingFluid.getSlopeDistance`.
    fn get_slope_distance(
        &self,
        world: &Arc<World>,
        fluid: &Fluid,
        pos: &BlockPos,
        distance: i32,
        from: BlockDirection,
    ) -> i32 {
        let mut lowest = 1000;
        let cur_state_id = world.get_block_state_id(pos);
        for direction in HORIZONTAL {
            if direction == from {
                continue;
            }
            let rel_pos = pos.offset(direction.to_offset());
            let rel_id = world.get_block_state_id(&rel_pos);
            let rel_fluid = fl_at(world, &rel_pos);
            if !self.can_pass_through(fluid, cur_state_id, direction, rel_id, &rel_fluid) {
                continue;
            }
            if self.is_water_hole(world, fluid, &rel_pos.down()) {
                return distance;
            }
            if distance < self.get_max_flow_distance(world) {
                let d = self.get_slope_distance(
                    world,
                    fluid,
                    &rel_pos,
                    distance + 1,
                    direction.opposite(),
                );
                if d < lowest {
                    lowest = d;
                }
            }
        }
        lowest
    }

    /// Vanilla `FlowingFluid.spreadTo`: no checks, the block's `onPlace` schedules the follow-up tick.
    fn spread_to(
        &self,
        world: &Arc<World>,
        _fluid: &Fluid,
        pos: &BlockPos,
        state_id: BlockStateId,
        _down: bool,
    ) {
        let mut event = crate::plugin::api::events::block::block_from_to::BlockFromToEvent::new(
            *pos,
            *pos,
            &pumpkin_data::Block::WATER,
        );
        if let Some(server) = world.server.upgrade() {
            server.plugin_manager.fire_blocking(&server, &mut event);
        }
        if event.cancelled {
            return;
        }
        let current = world.get_block_state_id(pos);
        if physics::is_liquid_container(current) {
            // vanilla `LiquidBlockContainer.placeLiquid` (water into a waterloggable block)
            let current = crate::block::blocks::campfire::douse_for_water(world, pos, current);
            if let Some(waterlogged) = current.to_state().set_waterlogged(true) {
                world.set_block_state(pos, waterlogged.id, BlockFlags::NOTIFY_ALL);
                world.schedule_fluid_tick(
                    &Fluid::WATER,
                    *pos,
                    self.get_flow_speed(world),
                    TickPriority::Normal,
                );
            }
            return;
        }
        if !current.to_state().is_air() {
            self.before_destroying_block(world, pos);
            let block = Block::from_state_id(current);
            if block.id != Block::WATER.id && block.id != Block::LAVA.id {
                // 26.4 `FlowingFluid.spreadTo`: `level.destroyBlock(pos, true)` (drops, 2001, air with neighbour updates) before
                // the fluid block is set
                if world
                    .break_block(pos, None, BlockFlags::NOTIFY_ALL)
                    .is_some()
                {
                    world.emit_game_event_affecting_block(
                        pumpkin_data::game_event::GameEvent::BlockDestroy.name(),
                        pos.to_centered_f64(),
                        &crate::world::game_event::GameEventContext {
                            source_entity: None,
                        },
                        block,
                    );
                }
            }
        }
        world.set_block_state(pos, state_id, BlockFlags::NOTIFY_ALL);
    }

    /// Vanilla `FlowingFluid.beforeDestroyingBlock` (lava fizzes).
    fn before_destroying_block(&self, _world: &Arc<World>, _pos: &BlockPos) {}
}

/// `Direction.Plane.HORIZONTAL` order.
pub const HORIZONTAL: [BlockDirection; 4] = [
    BlockDirection::North,
    BlockDirection::East,
    BlockDirection::South,
    BlockDirection::West,
];
/// `EnumMap<Direction, _>` iteration order restricted to the horizontals (ordinals DOWN, UP, NORTH, SOUTH, WEST, EAST).
const ENUM_ORDER: [BlockDirection; 4] = [
    BlockDirection::North,
    BlockDirection::South,
    BlockDirection::West,
    BlockDirection::East,
];
const fn enum_order(direction: BlockDirection) -> usize {
    match direction {
        BlockDirection::North => 0,
        BlockDirection::South => 1,
        BlockDirection::West => 2,
        _ => 3,
    }
}

/// A vanilla `FluidState` snapshot of one cell.
pub struct Fl {
    pub fluid: &'static Fluid,
    pub amount: i32,
    pub source: bool,
    pub falling: bool,
}

impl Fl {
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.fluid.id == Fluid::EMPTY.id
    }

    /// `isSourceBlockOfThisType`.
    #[must_use]
    pub fn is_source_of(&self, fluid: &Fluid) -> bool {
        self.source && fluid.matches_type(self.fluid)
    }

    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "the signature matches its siblings and the trait"
    )]
    fn from_props(fluid: &Fluid, props: &FlowingFluidProperties) -> Self {
        let source = props.level == Level::L8 && props.falling != Falling::True;
        Self {
            fluid: fluid.to_flowing(),
            amount: i32::from(props.level.to_index()) + 1,
            source,
            falling: props.falling == Falling::True,
        }
    }
}

#[must_use]
pub fn fl_at(world: &Arc<World>, pos: &BlockPos) -> Fl {
    let (fluid, state) = world.get_fluid_and_fluid_state(pos);
    let source = state.is_source && !state.is_empty;
    Fl {
        fluid,
        amount: if source { 8 } else { i32::from(state.level) },
        source,
        falling: state.falling,
    }
}
