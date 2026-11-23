use super::BlockEntity;
use crate::block::blocks::sculk::spreader::{SculkSpreader, SpreaderConfig};
use crate::world::World;
use crate::world::game_event::{GameEventContext, GameEventListener};
use pumpkin_data::{
    Block,
    block_properties::SculkCatalystLikeProperties,
    game_event::GameEvent,
    sound::{Sound, SoundCategory},
};
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_util::math::{position::BlockPos, vector3::Vector3};
use pumpkin_world::{tick::TickPriority, world::BlockFlags};
use rand::RngExt;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU32, Ordering},
};

/// Vanilla `SculkCatalystBlockEntity.CatalystListener.PULSE_TICKS`.
const PULSE_TICKS: u8 = 8;
const LISTENER_RADIUS: i32 = 8;

pub struct SculkCatalystBlockEntity {
    pub position: BlockPos,
    pub spreader: Mutex<SculkSpreader>,
    /// Blooms triggered by `ENTITY_DIE` events since the last tick; the world effects (block state, scheduled
    /// tick, sound) run in the block entity tick of the same server tick, right after the entity phase.
    pending_blooms: AtomicU32,
}

impl BlockEntity for SculkCatalystBlockEntity {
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
        let entity = Self::new(position);
        entity
            .spreader
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .read_nbt(nbt);
        entity
    }

    fn write_nbt(&self, nbt: &mut NbtCompound) {
        self.spreader
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .write_nbt(nbt);
    }

    fn chunk_data_nbt(&self) -> Option<NbtCompound> {
        // vanilla `getUpdateTag` is empty: the cursors never reach the client
        Some(NbtCompound::new())
    }

    fn tick(&self, world: &Arc<World>) {
        for _ in 0..self.pending_blooms.swap(0, Ordering::AcqRel) {
            self.bloom(world);
        }
        self.spreader
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .update_cursors(world, self.position, &SpreaderConfig::LEVEL, true);
    }

    fn game_event_listener(&self) -> Option<&dyn GameEventListener> {
        Some(self)
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

impl GameEventListener for SculkCatalystBlockEntity {
    fn listener_position(&self) -> Vector3<f64> {
        self.position.to_centered_f64()
    }

    fn listener_radius(&self) -> i32 {
        LISTENER_RADIUS
    }

    /// Vanilla `CatalystListener.handleGameEvent`.
    fn handle_game_event(
        &self,
        world: &World,
        event: GameEvent,
        context: &GameEventContext<'_>,
        source_position: Vector3<f64>,
    ) -> bool {
        if event != GameEvent::EntityDie {
            return false;
        }
        let Some(source) = context.source_entity else {
            return false;
        };
        let Some(living) = source.get_living_entity() else {
            return false;
        };
        if living.experience_consumed.load(Ordering::Relaxed) {
            return true;
        }
        // vanilla `LivingEntity.getExperienceReward`: players always, others only after a recent player hit
        let rewards_experience = source.get_player().is_some()
            || (living.last_hurt_by_player_memory_time.load(Ordering::Relaxed) > 0
                && world.level_info.load().game_rules.mob_drops
                && source.should_drop_experience());
        let experience = if rewards_experience {
            source.get_experience_reward(None)
        } else {
            0
        };
        if source.should_drop_experience() && experience > 0 {
            let pos = BlockPos::floored_v(Vector3::new(
                source_position.x,
                source_position.y + 0.5,
                source_position.z,
            ));
            self.spreader
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .add_cursors(pos, i32::try_from(experience).unwrap_or(i32::MAX));
            if let Some(attacker) = living.get_last_hurt_by_mob()
                && let Some(player) = attacker.get_player()
            {
                player.trigger_advancement(
                    crate::entity::player::advancement::trigger::AdvancementTrigger::KillMobNearSculkCatalyst,
                );
            }
        }
        // vanilla `skipDropExperience`
        living.experience_consumed.store(true, Ordering::Relaxed);
        self.pending_blooms.fetch_add(1, Ordering::AcqRel);
        true
    }
}

impl SculkCatalystBlockEntity {
    pub const ID: &'static str = "minecraft:sculk_catalyst";
    #[must_use]
    pub const fn new(position: BlockPos) -> Self {
        Self {
            position,
            spreader: Mutex::new(SculkSpreader::new()),
            pending_blooms: AtomicU32::new(0),
        }
    }

    /// Vanilla `CatalystListener.bloom`.
    fn bloom(&self, world: &Arc<World>) {
        let state_id = world.get_block_state_id(&self.position);
        if state_id.to_block_id() != pumpkin_data::BlockId::SCULK_CATALYST {
            return;
        }
        let mut props = SculkCatalystLikeProperties::from_state_id(state_id);
        props.bloom = true;
        world.set_block_state(
            &self.position,
            props.to_state_id(&Block::SCULK_CATALYST),
            BlockFlags::NOTIFY_ALL,
        );
        world.schedule_block_tick(
            &Block::SCULK_CATALYST,
            self.position,
            PULSE_TICKS,
            TickPriority::Normal,
        );
        let pitch = 0.6 + rand::rng().random::<f32>() * 0.4;
        world.play_sound_raw(
            Sound::BlockSculkCatalystBloom as u16,
            SoundCategory::Blocks,
            &self.position.to_centered_f64(),
            2.0,
            pitch,
        );
    }
}
