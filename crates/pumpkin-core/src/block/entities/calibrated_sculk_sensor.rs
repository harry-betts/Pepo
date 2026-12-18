use super::BlockEntity;
use super::vibration::VibrationSystem;
use crate::block::blocks::redstone::sculk_sensor::SculkSensorBlock;
use crate::world::World;
use crate::world::game_event::{GameEventContext, GameEventListener};
use pumpkin_data::game_event::GameEvent;
use pumpkin_data::tag;
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_util::math::{position::BlockPos, vector3::Vector3};
use std::sync::{Arc, Mutex};

/// Vanilla listener range of this sensor.
pub const LISTENER_RADIUS: i32 = 16;

pub struct CalibratedSculkSensorBlockEntity {
    pub position: BlockPos,
    pub last_vibration_frequency: Mutex<i32>,
    pub vibration: VibrationSystem,
}

impl BlockEntity for CalibratedSculkSensorBlockEntity {
    fn resource_location(&self) -> &'static str {
        Self::ID
    }

    fn get_position(&self) -> BlockPos {
        self.position
    }

    fn from_nbt(nbt: &pumpkin_nbt::compound::NbtCompound, position: BlockPos) -> Self
    where
        Self: Sized,
    {
        let last_vibration_frequency = nbt.get_int("last_vibration_frequency").unwrap_or(0);
        Self {
            position,
            last_vibration_frequency: Mutex::new(last_vibration_frequency),
            vibration: VibrationSystem::read_nbt(nbt),
        }
    }

    fn write_nbt(&self, nbt: &mut NbtCompound) {
        if let Ok(last_vibration_frequency) = self.last_vibration_frequency.lock() {
            nbt.put_int("last_vibration_frequency", *last_vibration_frequency);
        }
        self.vibration.write_nbt(nbt);
    }

    fn chunk_data_nbt(&self) -> Option<NbtCompound> {
        let mut nbt = NbtCompound::new();
        nbt.put_int(
            "last_vibration_frequency",
            *self.last_vibration_frequency.try_lock().ok()?,
        );
        self.vibration.write_nbt(&mut nbt);
        Some(nbt)
    }

    fn tick(&self, world: &Arc<World>) {
        self.vibration.tick(world, self.position, |world, info| {
            SculkSensorBlock::receive_vibration(world, &self.position, &info, true);
        });
    }

    fn game_event_listener(&self) -> Option<&dyn GameEventListener> {
        Some(self)
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

impl GameEventListener for CalibratedSculkSensorBlockEntity {
    fn listener_position(&self) -> Vector3<f64> {
        self.position.to_centered_f64()
    }

    fn listener_radius(&self) -> i32 {
        LISTENER_RADIUS
    }

    fn handle_game_event(
        &self,
        world: &World,
        event: GameEvent,
        context: &GameEventContext<'_>,
        source_position: Vector3<f64>,
    ) -> bool {
        self.vibration.handle_game_event(
            world,
            self.position,
            event,
            context,
            source_position,
            tag::GameEvent::MINECRAFT_VIBRATIONS.names(),
            true,
            || {
                SculkSensorBlock::can_receive_vibration(
                    world,
                    &self.position,
                    BlockPos::floored_v(source_position),
                    event,
                    true,
                )
            },
        )
    }
}

impl CalibratedSculkSensorBlockEntity {
    pub const ID: &'static str = "minecraft:calibrated_sculk_sensor";
    #[must_use]
    pub const fn new(position: BlockPos) -> Self {
        Self {
            position,
            last_vibration_frequency: Mutex::new(0),
            vibration: VibrationSystem::new(),
        }
    }
}
