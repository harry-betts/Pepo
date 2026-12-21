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
use std::sync::{Arc, Mutex, atomic::Ordering};

/// Vanilla `SculkCatalystBlockEntity.CatalystListener.PULSE_TICKS`.
const PULSE_TICKS: u8 = 8;
const LISTENER_RADIUS: i32 = 8;

pub struct SculkCatalystBlockEntity {
    pub position: BlockPos,
    pub spreader: Mutex<SculkSpreader>,
    /// Blooms triggered by `ENTITY_DIE` events since the last tick; the world effects (block state, scheduled
    /// tick, sound) run in the block entity tick of the same server tick, right after the entity phase.
    /// The world age of each pending bloom (an event outside the tick, e.g. a command, is bloomed one tick later: its pulse is shorter by the
    /// ticks that passed, so the bloom ends at the vanilla tick).
    pending_blooms: Mutex<Vec<i64>>,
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
        let pending = std::mem::take(
            &mut *self
                .pending_blooms
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        );
        let now = world.get_world_age();
        for event_age in pending {
            let delay =
                (i64::from(PULSE_TICKS) - (now - event_age)).clamp(1, i64::from(PULSE_TICKS)) as u8;
            self.bloom(world, delay);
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
        // vanilla `getExperienceReward(level, lastDamageSource.getEntity())`: no recent-player-hit rule here (that one
        // belongs to `dropExperience`)
        let experience = source.get_experience_reward(None);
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
                // vanilla `KilledTrigger.KILL_MOB_NEAR_SCULK_CATALYST.trigger(player, entity, damageSource)`
                let mut context =
                    crate::entity::player::advancement::context::TriggerContext::complete()
                        .entity_of("entity", source);
                if let Some((damage_type, _)) = living.get_last_damage_source() {
                    context = context.damage(
                        "killing_blow",
                        crate::entity::player::advancement::context::DamageSlot::new(
                            damage_type,
                            Some(attacker.as_ref()),
                            Some(attacker.as_ref()),
                            0.0,
                            0.0,
                            false,
                        ),
                    );
                }
                player.trigger_advancement_with(
                    crate::entity::player::advancement::trigger::AdvancementTrigger::KillMobNearSculkCatalyst,
                    context,
                );
            }
        }
        // vanilla `skipDropExperience`
        living.experience_consumed.store(true, Ordering::Relaxed);
        self.pending_blooms
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(world.get_world_age());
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
            pending_blooms: Mutex::new(Vec::new()),
        }
    }

    /// Vanilla `CatalystListener.bloom`.
    fn bloom(&self, world: &Arc<World>, pulse_ticks: u8) {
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
            pulse_ticks,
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
