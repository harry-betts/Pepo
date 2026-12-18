use super::BlockEntity;
use super::vibration::{VibrationSystem, source_entity};
use crate::world::game_event::{GameEventContext, GameEventListener};
use pumpkin_data::game_event::GameEvent;
use pumpkin_data::tag;
use pumpkin_data::block_properties::SculkShriekerLikeProperties;
use pumpkin_util::math::vector3::Vector3;
use crate::block::blocks::sculk::sculk_shrieker::SculkShriekerBlock;
use crate::world::World;
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_util::math::position::BlockPos;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

pub struct SculkShriekerBlockEntity {
    pub position: BlockPos,
    pub warning_level: Mutex<i32>,
    pub shrieking_can_summon: AtomicBool,
    pub vibration: VibrationSystem,
}

impl BlockEntity for SculkShriekerBlockEntity {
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
        let warning_level = nbt.get_int("warning_level").unwrap_or(0);
        Self {
            position,
            warning_level: Mutex::new(warning_level),
            shrieking_can_summon: AtomicBool::new(false),
            vibration: VibrationSystem::read_nbt(nbt),
        }
    }

    fn write_nbt(&self, nbt: &mut NbtCompound) {
        if let Ok(warning_level) = self.warning_level.lock() {
            nbt.put_int("warning_level", *warning_level);
        }
        self.vibration.write_nbt(nbt);
    }

    fn chunk_data_nbt(&self) -> Option<NbtCompound> {
        let mut nbt = NbtCompound::new();
        nbt.put_int("warning_level", *self.warning_level.try_lock().ok()?);
        self.vibration.write_nbt(&mut nbt);
        Some(nbt)
    }

    fn tick(&self, world: &Arc<World>) {
        self.vibration.tick(world, self.position, |world, info| {
            if let Some(source) = source_entity(world, &info)
                && let Some(player) =
                    SculkShriekerBlock::try_get_player(world, source.get_entity())
            {
                SculkShriekerBlock::try_shriek(world, &self.position, &player);
            }
        });
    }

    fn game_event_listener(&self) -> Option<&dyn GameEventListener> {
        Some(self)
    }

    fn on_block_replaced(self: Arc<Self>, world: &Arc<World>, position: &BlockPos) {
        if self.shrieking_can_summon.swap(false, Ordering::Relaxed) {
            let warning_level = *self
                .warning_level
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            SculkShriekerBlock::respond(world, position, warning_level);
        }
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

impl GameEventListener for SculkShriekerBlockEntity {
    fn listener_position(&self) -> Vector3<f64> {
        self.position.to_centered_f64()
    }

    fn listener_radius(&self) -> i32 {
        8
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
            tag::GameEvent::MINECRAFT_SHRIEKER_CAN_LISTEN.names(),
            false,
            || {
                let (block, state_id) = world.get_block_and_state_id(&self.position);
                block.id == pumpkin_data::BlockId::SCULK_SHRIEKER
                    && !SculkShriekerLikeProperties::from_state_id(state_id).shrieking
                    && context.source_entity.is_some_and(|entity| {
                        SculkShriekerBlock::try_get_player(world, entity.get_entity()).is_some()
                    })
            },
        )
    }
}

impl SculkShriekerBlockEntity {
    pub const ID: &'static str = "minecraft:sculk_shrieker";
    #[must_use]
    pub const fn new(position: BlockPos) -> Self {
        Self {
            position,
            warning_level: Mutex::new(0),
            shrieking_can_summon: AtomicBool::new(false),
            vibration: VibrationSystem::new(),
        }
    }
}
