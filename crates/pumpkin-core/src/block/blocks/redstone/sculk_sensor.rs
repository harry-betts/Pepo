use std::sync::Arc;

use crate::block::entities::calibrated_sculk_sensor::CalibratedSculkSensorBlockEntity;
use crate::block::entities::sculk_sensor::SculkSensorBlockEntity;
use crate::block::{
    BlockBehaviour, BlockMetadata, EmitsRedstonePowerArgs, GetComparatorOutputArgs,
    GetRedstonePowerArgs, GetStateForNeighborUpdateArgs, OnEntityStepArgs, OnPlaceArgs,
    OnScheduledTickArgs, OnStateReplacedArgs, PathComputationType, PlacedArgs,
};
use crate::block::entities::vibration::{
    VibrationInfo, distance_between_blocks, redstone_strength_for_distance, source_entity,
};
use crate::entity::EntityBase;
use crate::world::World;
use crate::world::game_event::GameEventContext;
use pumpkin_data::block_properties::{
    CalibratedSculkSensorLikeProperties, HorizontalFacing, SculkSensorLikeProperties,
    SculkSensorPhase,
};
use pumpkin_data::fluid::Fluid;
use pumpkin_data::game_event::GameEvent;
use pumpkin_data::sound::{Sound, SoundCategory};
use pumpkin_data::{Block, BlockDirection, BlockId, BlockState, BlockStateId};
use pumpkin_util::math::position::BlockPos;
use pumpkin_world::tick::TickPriority;
use pumpkin_world::world::BlockFlags;

pub struct SculkSensorBlock;

impl BlockMetadata for SculkSensorBlock {
    fn ids() -> Box<[BlockId]> {
        [BlockId::SCULK_SENSOR, BlockId::CALIBRATED_SCULK_SENSOR].into()
    }
}

const fn horizontal_facing_to_dir(facing: HorizontalFacing) -> BlockDirection {
    match facing {
        HorizontalFacing::North => BlockDirection::North,
        HorizontalFacing::South => BlockDirection::South,
        HorizontalFacing::West => BlockDirection::West,
        HorizontalFacing::East => BlockDirection::East,
    }
}

/// Vanilla `SculkSensorBlock.updateNeighbours`: notifies both the sensor's own cell
/// and the cell below it, which receives strong direct power downwards.
fn update_neighbors(world: &Arc<World>, pos: &BlockPos) {
    world.update_neighbors(pos, None);
    world.update_neighbors(&pos.down(), None);
}

/// Both sensor variants carry the same phase property under different types.
fn sculk_sensor_phase(block: &Block, state_id: BlockStateId) -> SculkSensorPhase {
    if block.id == BlockId::CALIBRATED_SCULK_SENSOR {
        CalibratedSculkSensorLikeProperties::from_state_id(state_id).sculk_sensor_phase
    } else {
        SculkSensorLikeProperties::from_state_id(state_id).sculk_sensor_phase
    }
}

fn get_calibrated_sculk_sensor_input_strength(
    world: &World,
    pos: &BlockPos,
    facing: HorizontalFacing,
) -> u8 {
    let input_dir = horizontal_facing_to_dir(facing).opposite();
    let neighbor_pos = pos.offset(input_dir.to_offset());
    let (neighbor_block, neighbor_state) = world.get_block_and_state(&neighbor_pos);
    super::get_redstone_power(
        neighbor_block,
        neighbor_state,
        world,
        &neighbor_pos,
        input_dir,
    )
}

impl SculkSensorBlock {
    /// Vanilla `SculkSensorBlock.canActivate`.
    fn can_activate(world: &World, pos: &BlockPos) -> Option<&'static Block> {
        let (block, state) = world.get_block_and_state_id(pos);
        ((block.id == BlockId::SCULK_SENSOR || block.id == BlockId::CALIBRATED_SCULK_SENSOR)
            && sculk_sensor_phase(block, state) == SculkSensorPhase::Inactive)
            .then_some(block)
    }

    /// The sensor user's `canReceiveVibration` (calibrated sensors also compare the signal behind them).
    pub fn can_receive_vibration(
        world: &World,
        pos: &BlockPos,
        event_pos: BlockPos,
        event: GameEvent,
        calibrated: bool,
    ) -> bool {
        if event_pos == *pos && matches!(event, GameEvent::BlockDestroy | GameEvent::BlockPlace) {
            return false;
        }
        if Self::can_activate(world, pos).is_none() {
            return false;
        }
        if calibrated {
            let state = world.get_block_state(pos);
            let facing = CalibratedSculkSensorLikeProperties::from_state_id(state.id).facing;
            let back = get_calibrated_sculk_sensor_input_strength(world, pos, facing);
            if back != 0 && event.vibration_frequency() != back {
                return false;
            }
        }
        true
    }

    /// The sensor user's `onReceiveVibration`.
    pub fn receive_vibration(
        world: &Arc<World>,
        pos: &BlockPos,
        info: &VibrationInfo,
        calibrated: bool,
    ) {
        let Some(block) = Self::can_activate(world, pos) else {
            return;
        };
        let frequency = i32::from(info.event.vibration_frequency());
        if let Some(be) = world.get_block_entity(pos) {
            let slot = if calibrated {
                be.as_any()
                    .downcast_ref::<CalibratedSculkSensorBlockEntity>()
                    .map(|e| &e.last_vibration_frequency)
            } else {
                be.as_any()
                    .downcast_ref::<SculkSensorBlockEntity>()
                    .map(|e| &e.last_vibration_frequency)
            };
            if let Some(slot) = slot {
                *slot
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = frequency;
            }
        }
        let radius = if calibrated {
            crate::block::entities::calibrated_sculk_sensor::LISTENER_RADIUS
        } else {
            crate::block::entities::sculk_sensor::LISTENER_RADIUS
        };
        let distance = distance_between_blocks(BlockPos::floored_v(info.pos), *pos);
        let power = redstone_strength_for_distance(distance, radius);
        let source = source_entity(world, info);
        Self::activate(world, pos, block, power, source.as_deref());
    }

    /// Vanilla `SculkSensorBlock.activate`.
    pub fn activate(
        world: &Arc<World>,
        pos: &BlockPos,
        block: &Block,
        power: u8,
        source: Option<&dyn EntityBase>,
    ) {
        let state_id = world.get_block_state(pos).id;
        let waterlogged;
        let new_state;
        if block.id == BlockId::CALIBRATED_SCULK_SENSOR {
            let mut props = CalibratedSculkSensorLikeProperties::from_state_id(state_id);
            props.sculk_sensor_phase = SculkSensorPhase::Active;
            props.power = power;
            waterlogged = props.waterlogged;
            new_state = props.to_state_id(block);
        } else {
            let mut props = SculkSensorLikeProperties::from_state_id(state_id);
            props.sculk_sensor_phase = SculkSensorPhase::Active;
            props.power = power;
            waterlogged = props.waterlogged;
            new_state = props.to_state_id(block);
        }
        world.set_block_state(pos, new_state, BlockFlags::NOTIFY_ALL);
        // Vanilla `CalibratedSculkSensorBlock.getActiveTicks` is 10, a plain sensor's 30.
        let active_ticks = if block.id == BlockId::CALIBRATED_SCULK_SENSOR {
            10
        } else {
            30
        };
        world.schedule_block_tick(block, *pos, active_ticks, TickPriority::Normal);
        update_neighbors(world, pos);
        world.emit_game_event_with_context(
            GameEvent::SculkSensorTendrilsClicking.name(),
            pos.to_centered_f64(),
            &GameEventContext {
                source_entity: source,
            },
        );
        if !waterlogged {
            world.play_block_sound(Sound::BlockSculkSensorClicking, SoundCategory::Blocks, *pos);
        }
    }
}

impl BlockBehaviour for SculkSensorBlock {
    /// Vanilla `SculkSensorBlock.stepOn`: standing on the sensor activates it even while sneaking.
    fn on_entity_step(&self, args: OnEntityStepArgs<'_>) {
        if args.entity.get_entity().entity_type == &pumpkin_data::entity::EntityType::WARDEN {
            return;
        }
        let calibrated = args.block.id == BlockId::CALIBRATED_SCULK_SENSOR;
        let source = args.entity.get_entity().pos.load();
        if !Self::can_receive_vibration(
            args.world,
            args.position,
            *args.position,
            GameEvent::Step,
            calibrated,
        ) {
            return;
        }
        let Some(entity) = args.world.get_block_entity(args.position) else {
            return;
        };
        let any = entity.as_any();
        let system = if calibrated {
            any.downcast_ref::<CalibratedSculkSensorBlockEntity>()
                .map(|e| &e.vibration)
        } else {
            any.downcast_ref::<SculkSensorBlockEntity>()
                .map(|e| &e.vibration)
        };
        if let Some(system) = system {
            system.force_schedule(
                args.world,
                *args.position,
                GameEvent::Step,
                &GameEventContext {
                    source_entity: Some(args.entity),
                },
                source,
            );
        }
    }

    fn on_place(&self, args: OnPlaceArgs<'_>) -> BlockStateId {
        if args.block.id == BlockId::CALIBRATED_SCULK_SENSOR {
            let mut props = CalibratedSculkSensorLikeProperties::default(args.block);
            props.facing = args.player.living_entity.entity.get_horizontal_facing();
            props.waterlogged = args.replacing.water_source();
            props.to_state_id(args.block)
        } else {
            let mut props = SculkSensorLikeProperties::default(args.block);
            props.waterlogged = args.replacing.water_source();
            props.to_state_id(args.block)
        }
    }

    fn get_state_for_neighbor_update(
        &self,
        args: GetStateForNeighborUpdateArgs<'_>,
    ) -> BlockStateId {
        let waterlogged = if args.block.id == BlockId::CALIBRATED_SCULK_SENSOR {
            CalibratedSculkSensorLikeProperties::from_state_id(args.state_id).waterlogged
        } else {
            SculkSensorLikeProperties::from_state_id(args.state_id).waterlogged
        };
        if waterlogged {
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
        if args.block.id == BlockId::CALIBRATED_SCULK_SENSOR {
            if args.world.get_block_entity(args.position).is_none() {
                let entity = CalibratedSculkSensorBlockEntity::new(*args.position);
                args.world.add_block_entity(Arc::new(entity));
            }
            if Block::from_state_id(args.old_state_id) != args.block {
                let mut props = CalibratedSculkSensorLikeProperties::from_state_id(args.state_id);
                if (props.power > 0 || props.sculk_sensor_phase != SculkSensorPhase::Inactive)
                    && !args
                        .world
                        .is_block_tick_scheduled(args.position, args.block)
                {
                    props.power = 0;
                    props.sculk_sensor_phase = SculkSensorPhase::Inactive;
                    args.world.set_block_state(
                        args.position,
                        props.to_state_id(args.block),
                        BlockFlags::NOTIFY_LISTENERS | BlockFlags::FORCE_STATE,
                    );
                }
            }
        } else if args.block.id == BlockId::SCULK_SENSOR {
            if args.world.get_block_entity(args.position).is_none() {
                let entity = SculkSensorBlockEntity::new(*args.position);
                args.world.add_block_entity(Arc::new(entity));
            }
            if Block::from_state_id(args.old_state_id) != args.block {
                let mut props = SculkSensorLikeProperties::from_state_id(args.state_id);
                if (props.power > 0 || props.sculk_sensor_phase != SculkSensorPhase::Inactive)
                    && !args
                        .world
                        .is_block_tick_scheduled(args.position, args.block)
                {
                    props.power = 0;
                    props.sculk_sensor_phase = SculkSensorPhase::Inactive;
                    args.world.set_block_state(
                        args.position,
                        props.to_state_id(args.block),
                        BlockFlags::NOTIFY_LISTENERS | BlockFlags::FORCE_STATE,
                    );
                }
            }
        }
    }

    fn emits_redstone_power(&self, _args: EmitsRedstonePowerArgs<'_>) -> bool {
        true
    }

    fn get_weak_redstone_power(&self, args: GetRedstonePowerArgs<'_>) -> u8 {
        if args.block.id == BlockId::SCULK_SENSOR {
            let props = SculkSensorLikeProperties::from_state_id(args.state.id);
            if props.sculk_sensor_phase == SculkSensorPhase::Active {
                props.power
            } else {
                0
            }
        } else if args.block.id == BlockId::CALIBRATED_SCULK_SENSOR {
            let props = CalibratedSculkSensorLikeProperties::from_state_id(args.state.id);
            // Vanilla CalibratedSculkSensorBlock.getSignal: does not emit towards the calibration input face.
            if props.sculk_sensor_phase == SculkSensorPhase::Active
                && args.direction != horizontal_facing_to_dir(props.facing)
            {
                props.power
            } else {
                0
            }
        } else {
            0
        }
    }

    fn get_strong_redstone_power(&self, args: GetRedstonePowerArgs<'_>) -> u8 {
        // Vanilla SculkSensorBlock.getDirectSignal: Direction.UP ? getSignal(...) : 0
        if args.direction == BlockDirection::Up {
            self.get_weak_redstone_power(args)
        } else {
            0
        }
    }

    fn get_comparator_output(&self, args: GetComparatorOutputArgs<'_>) -> Option<u8> {
        // Vanilla reads the frequency only while the sensor is active.
        if sculk_sensor_phase(args.block, args.state.id) != SculkSensorPhase::Active {
            return Some(0);
        }

        let be = args.world.get_block_entity(args.position)?;
        if let Some(sensor_be) = be.as_any().downcast_ref::<SculkSensorBlockEntity>() {
            return Some(
                *sensor_be
                    .last_vibration_frequency
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) as u8,
            );
        }
        if let Some(cal_be) = be
            .as_any()
            .downcast_ref::<CalibratedSculkSensorBlockEntity>()
        {
            return Some(
                *cal_be
                    .last_vibration_frequency
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) as u8,
            );
        }
        None
    }

    fn on_scheduled_tick(&self, args: OnScheduledTickArgs<'_>) {
        let state = args.world.get_block_state(args.position);
        if args.block.id == BlockId::SCULK_SENSOR {
            let mut props = SculkSensorLikeProperties::from_state_id(state.id);
            match props.sculk_sensor_phase {
                SculkSensorPhase::Active => {
                    props.sculk_sensor_phase = SculkSensorPhase::Cooldown;
                    props.power = 0;
                    args.world.set_block_state(
                        args.position,
                        props.to_state_id(args.block),
                        BlockFlags::NOTIFY_ALL,
                    );
                    update_neighbors(args.world, args.position);
                    args.world.schedule_block_tick(
                        args.block,
                        *args.position,
                        10,
                        TickPriority::Normal,
                    );
                }
                SculkSensorPhase::Cooldown => {
                    props.sculk_sensor_phase = SculkSensorPhase::Inactive;
                    props.power = 0;
                    args.world.set_block_state(
                        args.position,
                        props.to_state_id(args.block),
                        BlockFlags::NOTIFY_ALL,
                    );
                    if !props.waterlogged {
                        args.world.play_block_sound(
                            Sound::BlockSculkSensorClickingStop,
                            SoundCategory::Blocks,
                            *args.position,
                        );
                    }
                }
                SculkSensorPhase::Inactive => {}
            }
        } else if args.block.id == BlockId::CALIBRATED_SCULK_SENSOR {
            let mut props = CalibratedSculkSensorLikeProperties::from_state_id(state.id);
            match props.sculk_sensor_phase {
                SculkSensorPhase::Active => {
                    props.sculk_sensor_phase = SculkSensorPhase::Cooldown;
                    props.power = 0;
                    args.world.set_block_state(
                        args.position,
                        props.to_state_id(args.block),
                        BlockFlags::NOTIFY_ALL,
                    );
                    update_neighbors(args.world, args.position);
                    args.world.schedule_block_tick(
                        args.block,
                        *args.position,
                        10,
                        TickPriority::Normal,
                    );
                }
                SculkSensorPhase::Cooldown => {
                    props.sculk_sensor_phase = SculkSensorPhase::Inactive;
                    props.power = 0;
                    args.world.set_block_state(
                        args.position,
                        props.to_state_id(args.block),
                        BlockFlags::NOTIFY_ALL,
                    );
                    if !props.waterlogged {
                        args.world.play_block_sound(
                            Sound::BlockSculkSensorClickingStop,
                            SoundCategory::Blocks,
                            *args.position,
                        );
                    }
                }
                SculkSensorPhase::Inactive => {}
            }
        }
    }

    fn on_state_replaced(&self, args: OnStateReplacedArgs<'_>) {
        if sculk_sensor_phase(args.block, args.old_state_id) == SculkSensorPhase::Active {
            update_neighbors(args.world, args.position);
        }
    }

    fn is_pathfindable(&self, _state: &BlockState, _computation_type: PathComputationType) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sculk_sensor_strong_power_only_directed_downwards() {
        let block = &Block::SCULK_SENSOR;
        let mut props = SculkSensorLikeProperties::default(block);
        props.sculk_sensor_phase = SculkSensorPhase::Active;
        props.power = 12;
        let state = BlockState::from_id(props.to_state_id(block));
        let pos = BlockPos::new(0, 64, 0);

        // SAFETY: World is never dereferenced by get_strong_redstone_power or get_weak_redstone_power.
        let dummy_world: &World = unsafe { std::ptr::NonNull::dangling().as_ref() };

        let sensor = SculkSensorBlock;
        for dir in BlockDirection::all() {
            let strong = sensor.get_strong_redstone_power(GetRedstonePowerArgs {
                world: dummy_world,
                block,
                state,
                position: &pos,
                direction: dir,
            });
            if dir == BlockDirection::Up {
                assert_eq!(
                    strong, 12,
                    "Sculk sensor must emit strong power downwards (querying with Up)"
                );
            } else {
                assert_eq!(
                    strong, 0,
                    "Sculk sensor must not emit strong power in other directions"
                );
            }
        }
    }

    #[test]
    fn calibrated_sculk_sensor_directional_signal_excludes_input_face() {
        let block = &Block::CALIBRATED_SCULK_SENSOR;
        let mut props = CalibratedSculkSensorLikeProperties::default(block);
        props.sculk_sensor_phase = SculkSensorPhase::Active;
        props.power = 15;
        props.facing = HorizontalFacing::North;
        let state = BlockState::from_id(props.to_state_id(block));
        let pos = BlockPos::new(0, 64, 0);

        // SAFETY: World is never dereferenced by get_strong_redstone_power or get_weak_redstone_power.
        let dummy_world: &World = unsafe { std::ptr::NonNull::dangling().as_ref() };

        let sensor = SculkSensorBlock;
        // North is the calibration input face, so querying towards North must yield 0
        let north_power = sensor.get_weak_redstone_power(GetRedstonePowerArgs {
            world: dummy_world,
            block,
            state,
            position: &pos,
            direction: BlockDirection::North,
        });
        assert_eq!(
            north_power, 0,
            "Calibrated sculk sensor must not emit power back towards its input face"
        );

        // Other faces should receive the power
        let south_power = sensor.get_weak_redstone_power(GetRedstonePowerArgs {
            world: dummy_world,
            block,
            state,
            position: &pos,
            direction: BlockDirection::South,
        });
        assert_eq!(south_power, 15);
    }
}
