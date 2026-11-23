use std::sync::Arc;

use crate::{
    block::{
        BlockBehaviour, BrokenArgs, CanPlaceAtArgs, GetStateForNeighborUpdateArgs,
        OnLandedUponArgs, OnPlaceArgs, OnScheduledTickArgs, PathComputationType, PlacedArgs,
        RandomTickArgs,
    },
    entity::player::Player,
    world::World,
};
use pumpkin_data::{
    Block, BlockDirection, BlockState, BlockStateId,
    block_properties::{PointedDripstoneLikeProperties, SpeleothemThickness, VerticalDirection},
    fluid::Fluid,
    world::WorldEvent,
};
use pumpkin_macros::pumpkin_block_from_tag;
use pumpkin_util::math::position::BlockPos;
use pumpkin_world::{
    tick::TickPriority,
    world::{BlockAccessor, BlockFlags},
};

#[pumpkin_block_from_tag("minecraft:speleothems")]
pub struct DripstoneBlock;

impl BlockBehaviour for DripstoneBlock {
    fn can_place_at(&self, args: CanPlaceAtArgs<'_>) -> bool {
        // No placing player/direction (a falling stalactite landing, `BlockState.canSurvive`): use the state's tip.
        if args.player.is_none() && args.direction.is_none() {
            return can_survive_state(
                args.block_accessor,
                args.block,
                args.position,
                args.state.id,
            );
        }
        can_place_at_pos(
            args.block_accessor,
            args.block,
            args.position,
            args.direction,
            args.player,
        )
    }

    fn on_place(&self, args: OnPlaceArgs<'_>) -> BlockStateId {
        let mut dripstone_props = PointedDripstoneLikeProperties::default(args.block);
        dripstone_props.waterlogged = args.replacing.water_source();
        let Some(support_block_ver_dir) = get_support_block_vertical_direction(
            args.world,
            args.block,
            args.position,
            Some(args.direction),
            Some(args.player),
        ) else {
            return Block::AIR.default_state.id;
        };

        dripstone_props.vertical_direction = flip_dir(support_block_ver_dir);
        dripstone_props.to_state_id(args.block)
    }

    fn placed(&self, args: PlacedArgs<'_>) {
        let (len, vertical_dir) = get_stalagmite_or_stalactite_len_and_dir_from_tip_pos(
            args.world,
            args.block,
            args.position,
            args.state_id,
        );
        match vertical_dir {
            VerticalDirection::Up => {
                update_stalagmite(args.world, args.block, len, args.position);
            }
            VerticalDirection::Down => {
                update_stalactite(args.world, args.block, len, args.position);
            }
        }
    }

    fn broken(&self, args: BrokenArgs<'_>) {
        let broken_dripstone_props = PointedDripstoneLikeProperties::from_state_id(args.state.id);
        let new_tip_pos = match broken_dripstone_props.vertical_direction {
            VerticalDirection::Up => args.position.down(),
            VerticalDirection::Down => args.position.up(),
        };

        let (len, vertical_dir) = get_stalagmite_or_stalactite_len_and_dir_from_tip_pos(
            args.world,
            args.block,
            &new_tip_pos,
            args.state.id,
        );
        match vertical_dir {
            VerticalDirection::Up => {
                update_stalagmite(args.world, args.block, len, &new_tip_pos);
            }
            VerticalDirection::Down => {
                update_stalactite(args.world, args.block, len, &new_tip_pos);
            }
        }
    }

    fn get_state_for_neighbor_update(
        &self,
        args: GetStateForNeighborUpdateArgs<'_>,
    ) -> BlockStateId {
        let mut dripstone_props = PointedDripstoneLikeProperties::from_state_id(args.state_id);
        if dripstone_props.waterlogged {
            args.world.schedule_fluid_tick(
                &Fluid::WATER,
                *args.position,
                Fluid::WATER.flow_speed as u8,
                TickPriority::Normal,
            );
        }
        // Vanilla `SpeleothemBlock.updateShape`: only vertical neighbours matter; losing the support schedules a tick
        // (2 for a stalactite, 1 for a stalagmite) instead of breaking at once.
        let support_direction = match dripstone_props.vertical_direction {
            VerticalDirection::Down => BlockDirection::Up,
            VerticalDirection::Up => BlockDirection::Down,
        };
        if !matches!(args.direction, BlockDirection::Up | BlockDirection::Down) {
            return args.state_id;
        }
        if dripstone_props.vertical_direction == VerticalDirection::Down
            && args
                .world
                .is_block_tick_scheduled(args.position, args.block)
        {
            return args.state_id;
        }
        if args.direction == support_direction
            && !can_survive_state(args.world, args.block, args.position, args.state_id)
        {
            let delay = if dripstone_props.vertical_direction == VerticalDirection::Down {
                2
            } else {
                1
            };
            args.world
                .schedule_block_tick(args.block, *args.position, delay, TickPriority::Normal);
            return args.state_id;
        }
        // Vanilla `SpeleothemBlock.updateShape`: every vertical shape update recomputes the thickness from the tip side
        // neighbour and the base side neighbour (`calculateDripstoneThickness`).
        let merge_opposing_tips = dripstone_props.thickness == SpeleothemThickness::TipMerge;
        let new_thickness = calculate_dripstone_thickness(
            args.world,
            args.block,
            args.position,
            dripstone_props.vertical_direction,
            merge_opposing_tips,
        );
        if new_thickness != dripstone_props.thickness {
            dripstone_props.thickness = new_thickness;
            return dripstone_props.to_state_id(args.block);
        }
        args.state_id
    }

    fn random_tick(&self, args: RandomTickArgs<'_>) {
        // Vanilla `PointedDripstoneBlock.maybeTransferFluid`: a stalactite under water/lava drips into a
        // cauldron below its tip, or turns the mud it hangs from into clay.
        let world = args.world;
        let state_id = world.get_block_state_id(args.position);
        let props = PointedDripstoneLikeProperties::from_state_id(state_id);
        if props.vertical_direction != VerticalDirection::Down {
            return;
        }
        let rand_chance = world.random_float();
        let Some((fluid_id, source_pos, over_mud)) = fluid_above_stalactite(world, args.block, args.position)
        else {
            return;
        };
        let chance = if fluid_id == Fluid::WATER.id {
            0.175_781_25_f32
        } else {
            0.058_593_75_f32
        };
        if rand_chance >= chance {
            return;
        }
        let tip_pos = find_stalactite_tip(world, args.block, args.position);
        if over_mud {
            world.set_block_state(
                &source_pos,
                Block::CLAY.default_state.id,
                BlockFlags::NOTIFY_ALL,
            );
            world.sync_world_event(WorldEvent::DripstoneDrip, tip_pos, 0);
            return;
        }
        let Some(cauldron_pos) = find_fillable_cauldron_below(world, &tip_pos, fluid_id) else {
            return;
        };
        world.sync_world_event(WorldEvent::DripstoneDrip, tip_pos, 0);
        let fall = (tip_pos.0.y - cauldron_pos.0.y).clamp(0, 100) as u8;
        let cauldron_block = world.get_block(&cauldron_pos);
        world.schedule_block_tick(cauldron_block, cauldron_pos, 50 + fall, TickPriority::Normal);
    }

    fn on_scheduled_tick(&self, args: OnScheduledTickArgs<'_>) {
        // Vanilla `SpeleothemBlock.tick`: an unsupported stalagmite breaks (with drops), a stalactite column falls.
        let state_id = args.world.get_block_state_id(args.position);
        let props = PointedDripstoneLikeProperties::from_state_id(state_id);
        if props.vertical_direction == VerticalDirection::Up {
            if !can_survive_state(&**args.world, args.block, args.position, state_id) {
                args.world
                    .break_block(args.position, None, BlockFlags::NOTIFY_ALL);
            }
            return;
        }
        let mut pos = *args.position;
        loop {
            let (block, state_id) = args.world.get_block_and_state_id(&pos);
            if block != args.block {
                break;
            }
            let p = PointedDripstoneLikeProperties::from_state_id(state_id);
            if p.vertical_direction != VerticalDirection::Down {
                break;
            }
            let is_tip = matches!(
                p.thickness,
                SpeleothemThickness::Tip | SpeleothemThickness::TipMerge
            );
            // Vanilla `spawnFallingStalactite`: the tip hurts entities it lands on, `max(1 + startY - tipY, 6)` per
            // block fallen, at most 40.
            let hurts = is_tip.then(|| {
                (
                    (1 + args.position.0.y - pos.0.y).max(6) as f32,
                    40,
                )
            });
            crate::entity::falling::FallingEntity::replace_spawn_hurting(
                args.world, pos, state_id, hurts,
            );
            if is_tip {
                break;
            }
            pos = pos.down();
        }
    }

    fn on_landed_upon(&self, args: OnLandedUponArgs<'_>) {
        let entity_pos = args.entity.get_entity().pos.load();
        let pos = BlockPos::floored(entity_pos.x, entity_pos.y, entity_pos.z);
        let (block, state_id) = args.world.get_block_and_state_id(&pos);
        if block == &Block::POINTED_DRIPSTONE {
            let props = PointedDripstoneLikeProperties::from_state_id(state_id);
            if props.vertical_direction == VerticalDirection::Up
                && props.thickness == SpeleothemThickness::Tip
            {
                if let Some(living) = args.entity.get_living_entity() {
                    living.handle_fall_damage(args.entity, args.fall_distance + 2.5, 2.0);
                }
                return;
            }
        }
        if let Some(living) = args.entity.get_living_entity() {
            living.handle_fall_damage(args.entity, args.fall_distance, 1.0);
        }
    }

    fn is_pathfindable(&self, _state: &BlockState, _computation_type: PathComputationType) -> bool {
        false
    }
}

fn update_stalagmite(
    world: &Arc<World>,
    speleothem: &Block,
    stalagmite_len: u8,
    tip_pos: &BlockPos,
) {
    let block_above = world.get_block(&tip_pos.up());
    if block_above == speleothem {
        modify_dripstone_thickness_to(world, speleothem, tip_pos, SpeleothemThickness::TipMerge);
        modify_dripstone_thickness_to(
            world,
            speleothem,
            &tip_pos.up(),
            SpeleothemThickness::TipMerge,
        );
    } else {
        modify_dripstone_thickness_to(world, speleothem, tip_pos, SpeleothemThickness::Tip);
    }
    match stalagmite_len {
        2 => {
            modify_dripstone_thickness_to(
                world,
                speleothem,
                &tip_pos.down_height(1),
                SpeleothemThickness::Frustum,
            );
        }
        3 => {
            modify_dripstone_thickness_to(
                world,
                speleothem,
                &tip_pos.down_height(1),
                SpeleothemThickness::Frustum,
            );
            modify_dripstone_thickness_to(
                world,
                speleothem,
                &tip_pos.down_height(2),
                SpeleothemThickness::Base,
            );
        }
        4 => {
            modify_dripstone_thickness_to(
                world,
                speleothem,
                &tip_pos.down_height(1),
                SpeleothemThickness::Frustum,
            );
            modify_dripstone_thickness_to(
                world,
                speleothem,
                &tip_pos.down_height(2),
                SpeleothemThickness::Middle,
            );
            modify_dripstone_thickness_to(
                world,
                speleothem,
                &tip_pos.down_height(3),
                SpeleothemThickness::Base,
            );
        }
        5 => {
            modify_dripstone_thickness_to(
                world,
                speleothem,
                &tip_pos.down_height(1),
                SpeleothemThickness::Frustum,
            );
            modify_dripstone_thickness_to(
                world,
                speleothem,
                &tip_pos.down_height(2),
                SpeleothemThickness::Middle,
            );
            modify_dripstone_thickness_to(
                world,
                speleothem,
                &tip_pos.down_height(3),
                SpeleothemThickness::Middle,
            );
        }
        _ => {}
    }
}

fn update_stalactite(
    world: &Arc<World>,
    speleothem: &Block,
    stalactite_len: u8,
    tip_pos: &BlockPos,
) {
    let block_below = world.get_block(&tip_pos.down());
    if block_below == speleothem {
        modify_dripstone_thickness_to(world, speleothem, tip_pos, SpeleothemThickness::TipMerge);
        modify_dripstone_thickness_to(
            world,
            speleothem,
            &tip_pos.down(),
            SpeleothemThickness::TipMerge,
        );
    } else {
        modify_dripstone_thickness_to(world, speleothem, tip_pos, SpeleothemThickness::Tip);
    }
    match stalactite_len {
        2 => {
            modify_dripstone_thickness_to(
                world,
                speleothem,
                &tip_pos.up_height(1),
                SpeleothemThickness::Frustum,
            );
        }
        3 => {
            modify_dripstone_thickness_to(
                world,
                speleothem,
                &tip_pos.up_height(1),
                SpeleothemThickness::Frustum,
            );
            modify_dripstone_thickness_to(
                world,
                speleothem,
                &tip_pos.up_height(2),
                SpeleothemThickness::Base,
            );
        }
        4 => {
            modify_dripstone_thickness_to(
                world,
                speleothem,
                &tip_pos.up_height(1),
                SpeleothemThickness::Frustum,
            );
            modify_dripstone_thickness_to(
                world,
                speleothem,
                &tip_pos.up_height(2),
                SpeleothemThickness::Middle,
            );
            modify_dripstone_thickness_to(
                world,
                speleothem,
                &tip_pos.up_height(3),
                SpeleothemThickness::Base,
            );
        }
        5 => {
            modify_dripstone_thickness_to(
                world,
                speleothem,
                &tip_pos.up_height(1),
                SpeleothemThickness::Frustum,
            );
            modify_dripstone_thickness_to(
                world,
                speleothem,
                &tip_pos.up_height(2),
                SpeleothemThickness::Middle,
            );
            modify_dripstone_thickness_to(
                world,
                speleothem,
                &tip_pos.up_height(3),
                SpeleothemThickness::Middle,
            );
        }
        _ => {}
    }
}

fn get_stalagmite_or_stalactite_len_and_dir_from_tip_pos(
    world: &Arc<World>,
    speleothem: &Block,
    position: &BlockPos,
    block_state_id: BlockStateId,
) -> (u8, VerticalDirection) {
    let props = PointedDripstoneLikeProperties::from_state_id(block_state_id);

    let mut dripstone_len = 1;
    let mut next_dripstone_pos = offset_pos_by_vertical_dir(position, props.vertical_direction);
    // We don't care if it's longer than 5 blocks because of how the thickness system works.
    while dripstone_len < 5 {
        if world.get_block(&next_dripstone_pos) != speleothem {
            break;
        }
        next_dripstone_pos =
            offset_pos_by_vertical_dir(&next_dripstone_pos, props.vertical_direction);
        dripstone_len += 1;
    }
    (dripstone_len, props.vertical_direction)
}

/// Vanilla `SpeleothemBlock.canSurvive`: the support behind the tip is sturdy or continues the same speleothem.
fn can_survive_state(
    block_accessor: &dyn BlockAccessor,
    speleothem: &Block,
    position: &BlockPos,
    state_id: BlockStateId,
) -> bool {
    let tip = PointedDripstoneLikeProperties::from_state_id(state_id).vertical_direction;
    let support_pos = match tip {
        VerticalDirection::Down => position.up(),
        VerticalDirection::Up => position.down(),
    };
    can_support_dripstone(block_accessor, speleothem, &support_pos, flip_dir(tip))
}

fn can_place_at_pos(
    block_accessor: &dyn BlockAccessor,
    speleothem: &Block,
    position: &BlockPos,
    placing_direction: Option<BlockDirection>,
    player_option: Option<&Player>,
) -> bool {
    let Some(support_block_vertical_direction) = get_support_block_vertical_direction(
        block_accessor,
        speleothem,
        position,
        placing_direction,
        player_option,
    ) else {
        return false;
    };
    let support_pos = match support_block_vertical_direction {
        VerticalDirection::Up => position.up(),
        VerticalDirection::Down => position.down(),
    };
    can_support_dripstone(
        block_accessor,
        speleothem,
        &support_pos,
        support_block_vertical_direction,
    )
}

fn get_support_block_vertical_direction(
    block_accessor: &dyn BlockAccessor,
    speleothem: &Block,
    position: &BlockPos,
    placing_direction_wrapper: Option<BlockDirection>,
    player_option: Option<&Player>,
) -> Option<VerticalDirection> {
    let Some(placing_direction) = placing_direction_wrapper else {
        let (block, state) = block_accessor.get_block_and_state(position);
        if block != speleothem {
            return None;
        }
        let props = PointedDripstoneLikeProperties::from_state_id(state.id);
        return Some(flip_dir(props.vertical_direction));
    };
    match block_direction_to_vertical_direction(placing_direction) {
        Some(ver_dir) => match ver_dir {
            VerticalDirection::Up => {
                if can_support_dripstone(
                    block_accessor,
                    speleothem,
                    &position.up(),
                    VerticalDirection::Up,
                ) {
                    return Some(VerticalDirection::Up);
                } else if can_support_dripstone(
                    block_accessor,
                    speleothem,
                    &position.down(),
                    VerticalDirection::Down,
                ) {
                    return Some(VerticalDirection::Down);
                }
                None
            }
            VerticalDirection::Down => {
                if can_support_dripstone(
                    block_accessor,
                    speleothem,
                    &position.down(),
                    VerticalDirection::Down,
                ) {
                    return Some(VerticalDirection::Down);
                } else if can_support_dripstone(
                    block_accessor,
                    speleothem,
                    &position.up(),
                    VerticalDirection::Up,
                ) {
                    return Some(VerticalDirection::Up);
                }
                None
            }
        },
        None => player_option.map_or(Some(VerticalDirection::Up), |player| {
            let (_, pitch) = player.rotation();
            let (can_place_above, can_place_below) = (
                can_support_dripstone(
                    block_accessor,
                    speleothem,
                    &position.up(),
                    VerticalDirection::Up,
                ),
                can_support_dripstone(
                    block_accessor,
                    speleothem,
                    &position.down(),
                    VerticalDirection::Down,
                ),
            );
            match (can_place_above, can_place_below) {
                (true, true) => {
                    if pitch > 0.0 {
                        Some(VerticalDirection::Down)
                    } else {
                        Some(VerticalDirection::Up)
                    }
                }
                (false, false) => None,
                (true, false) => Some(VerticalDirection::Up),
                (false, true) => Some(VerticalDirection::Down),
            }
        }),
    }
}

fn can_support_dripstone(
    block_accessor: &dyn BlockAccessor,
    speleothem: &Block,
    support_pos: &BlockPos,
    support_dir: VerticalDirection,
) -> bool {
    let (support_block, support_state) = block_accessor.get_block_and_state(support_pos);
    if support_block == speleothem {
        let props = PointedDripstoneLikeProperties::from_state_id(support_state.id);
        return props.vertical_direction == flip_dir(support_dir);
    }
    let face = match support_dir {
        VerticalDirection::Up => BlockDirection::Down,
        VerticalDirection::Down => BlockDirection::Up,
    };
    support_state.is_side_solid(face)
}

fn modify_dripstone_thickness_to(
    world: &Arc<World>,
    speleothem: &Block,
    pos: &BlockPos,
    new_thickness: SpeleothemThickness,
) {
    let (block, support_block_state_id) = world.get_block_and_state_id(pos);

    if block != speleothem {
        return;
    }
    let mut support_props = PointedDripstoneLikeProperties::from_state_id(support_block_state_id);
    if support_props.thickness == new_thickness {
        return;
    }
    support_props.thickness = new_thickness;
    world.set_block_state(
        pos,
        support_props.to_state_id(speleothem),
        BlockFlags::empty(),
    );
}

/// Vanilla `calculateDripstoneThickness(level, pos, tipDirection, mergeOpposingTips)`.
fn calculate_dripstone_thickness(
    world: &World,
    speleothem: &Block,
    pos: &BlockPos,
    tip_dir: VerticalDirection,
    merge_opposing_tips: bool,
) -> SpeleothemThickness {
    let with_direction = |p: &BlockPos, dir: VerticalDirection| -> Option<SpeleothemThickness> {
        let (block, state_id) = world.get_block_and_state_id(p);
        if block != speleothem {
            return None;
        }
        let props = PointedDripstoneLikeProperties::from_state_id(state_id);
        (props.vertical_direction == dir).then_some(props.thickness)
    };
    let front = offset_pos_by_vertical_dir(pos, flip_dir(tip_dir));
    if let Some(front_thickness) = with_direction(&front, flip_dir(tip_dir)) {
        return if !merge_opposing_tips && front_thickness != SpeleothemThickness::TipMerge {
            SpeleothemThickness::Tip
        } else {
            SpeleothemThickness::TipMerge
        };
    }
    let Some(front_thickness) = with_direction(&front, tip_dir) else {
        return SpeleothemThickness::Tip;
    };
    if front_thickness != SpeleothemThickness::Tip && front_thickness != SpeleothemThickness::TipMerge {
        let behind = offset_pos_by_vertical_dir(pos, tip_dir);
        if with_direction(&behind, tip_dir).is_none() {
            SpeleothemThickness::Base
        } else {
            SpeleothemThickness::Middle
        }
    } else {
        SpeleothemThickness::Frustum
    }
}

fn offset_pos_by_vertical_dir(pos: &BlockPos, ver_dir: VerticalDirection) -> BlockPos {
    match ver_dir {
        VerticalDirection::Up => pos.down(),
        VerticalDirection::Down => pos.up(),
    }
}

const fn block_direction_to_vertical_direction(dir: BlockDirection) -> Option<VerticalDirection> {
    match dir {
        BlockDirection::Up => Some(VerticalDirection::Up),
        BlockDirection::Down => Some(VerticalDirection::Down),
        _ => None,
    }
}

fn flip_dir(dir: VerticalDirection) -> VerticalDirection {
    if dir == VerticalDirection::Up {
        return VerticalDirection::Down;
    }
    VerticalDirection::Up
}

/// Walks down a stalactite column (max 11 blocks) and returns its lowest block.
fn find_stalactite_tip(world: &Arc<World>, speleothem: &Block, from: &BlockPos) -> BlockPos {
    let mut pos = *from;
    for _ in 0..11 {
        let next = pos.down();
        let (block, state_id) = world.get_block_and_state_id(&next);
        if block != speleothem
            || PointedDripstoneLikeProperties::from_state_id(state_id).vertical_direction
                != VerticalDirection::Down
        {
            break;
        }
        pos = next;
    }
    pos
}

/// Vanilla `getFluidAboveStalactite`: the fluid above the column root as `(fluid id, source pos, is_mud)`.
fn fluid_above_stalactite(
    world: &Arc<World>,
    speleothem: &Block,
    from: &BlockPos,
) -> Option<(u16, BlockPos, bool)> {
    let mut root = from.up();
    let mut steps = 0;
    while steps < 11 {
        let (block, state_id) = world.get_block_and_state_id(&root);
        if block != speleothem
            || PointedDripstoneLikeProperties::from_state_id(state_id).vertical_direction
                != VerticalDirection::Down
        {
            break;
        }
        root = root.up();
        steps += 1;
    }
    let above = root.up();
    let (block, _) = world.get_block_and_state_id(&above);
    if block.id == Block::MUD.id {
        return Some((Fluid::WATER.id, above, true));
    }
    // vanilla compares `getType()` with the still `Fluids.WATER`/`LAVA`: only a source counts, flowing fluid does not
    // (Pumpkin's `get_fluid` returns the flowing variant for every state, a source is `is_source`, debug18)
    let (fluid, state) = world.get_fluid_and_fluid_state(&above);
    if !state.is_source {
        return None;
    }
    if fluid.matches_type(&Fluid::WATER) {
        Some((Fluid::WATER.id, above, false))
    } else if fluid.matches_type(&Fluid::LAVA) {
        Some((Fluid::LAVA.id, above, false))
    } else {
        None
    }
}

/// Whether the cauldron at `pos` can take one drip of the fluid.
fn cauldron_accepts_drip(world: &Arc<World>, pos: &BlockPos, fluid_id: u16) -> bool {
    let (block, state_id) = world.get_block_and_state_id(pos);
    if block.id == Block::CAULDRON.id {
        return true;
    }
    if block.id == Block::WATER_CAULDRON.id && fluid_id == Fluid::WATER.id {
        return pumpkin_data::block_properties::WaterCauldronLikeProperties::from_state_id(state_id)
            .level
            < 3;
    }
    false
}

/// Vanilla `findFillableCauldronBelowStalactiteTip` (stops at the first non-air block).
fn find_fillable_cauldron_below(
    world: &Arc<World>,
    tip: &BlockPos,
    fluid_id: u16,
) -> Option<BlockPos> {
    let mut pos = tip.down();
    for _ in 0..11 {
        if cauldron_accepts_drip(world, &pos, fluid_id) {
            return Some(pos);
        }
        if !world.get_block_state(&pos).is_air() {
            return None;
        }
        pos = pos.down();
    }
    None
}

/// Vanilla `receiveStalactiteDrip`, run from the cauldron's scheduled tick: finds the stalactite above and
/// fills the cauldron by one step. Returns true if the cauldron changed.
pub(crate) fn receive_stalactite_drip(world: &Arc<World>, cauldron_pos: &BlockPos) -> bool {
    let mut pos = cauldron_pos.up();
    let mut tip = None;
    for _ in 0..12 {
        let (block, state_id) = world.get_block_and_state_id(&pos);
        if block.id == Block::POINTED_DRIPSTONE.id {
            let props = PointedDripstoneLikeProperties::from_state_id(state_id);
            if props.vertical_direction == VerticalDirection::Down {
                tip = Some((pos, block));
            }
            break;
        }
        if !block.default_state.is_air() {
            break;
        }
        pos = pos.up();
    }
    let Some((tip_pos, speleothem)) = tip else {
        return false;
    };
    let Some((fluid_id, _, _)) = fluid_above_stalactite(world, speleothem, &tip_pos) else {
        return false;
    };
    if !cauldron_accepts_drip(world, cauldron_pos, fluid_id) {
        return false;
    }
    let (block, state_id) = world.get_block_and_state_id(cauldron_pos);
    if fluid_id == Fluid::LAVA.id {
        world.set_block_state(
            cauldron_pos,
            Block::LAVA_CAULDRON.default_state.id,
            BlockFlags::NOTIFY_ALL,
        );
        world.sync_world_event(WorldEvent::SoundDripLavaIntoCauldron, *cauldron_pos, 0);
    } else {
        let level = if block.id == Block::WATER_CAULDRON.id {
            pumpkin_data::block_properties::WaterCauldronLikeProperties::from_state_id(state_id)
                .level
                + 1
        } else {
            1
        };
        let new_state = Block::WATER_CAULDRON
            .from_properties(&[pumpkin_data::Property::Level(level)])
            .to_state_id(&Block::WATER_CAULDRON);
        world.set_block_state(cauldron_pos, new_state, BlockFlags::NOTIFY_ALL);
        world.sync_world_event(WorldEvent::SoundDripWaterIntoCauldron, *cauldron_pos, 0);
    }
    true
}
