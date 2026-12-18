//! Vanilla `VibrationSystem` for block entities (sculk sensors, calibrated sculk sensors, sculk shriekers).
//!
//! The block entity registers as a game-event listener (see `World::post_game_event`), keeps the best candidate
//! vibration of one game tick, delays it by its travel time and then hands it to the block through `tick`.
//! All state is a few words, nothing is allocated per tick.

use std::sync::{Arc, Mutex};

use pumpkin_data::{
    BlockDirection,
    game_event::{GameEvent, PositionSourceType},
    particle::Particle,
    tag::{self, Taggable},
};
use pumpkin_nbt::{compound::NbtCompound, tag::NbtTag};
use pumpkin_protocol::{codec::var_int::VarInt, java::client::play::CParticle};
use pumpkin_util::math::{position::BlockPos, vector3::Vector3};
use uuid::Uuid;

use crate::entity::EntityBase;
use crate::world::{
    World,
    game_event::{GameEventContext, affected_state_dampens_vibrations},
};

const PARTICLE_SEND_DISTANCE: f64 = 32.0;

#[derive(Clone)]
pub struct VibrationInfo {
    pub event: GameEvent,
    pub distance: f32,
    pub pos: Vector3<f64>,
    pub source: Option<Uuid>,
}

impl VibrationInfo {
    fn read_nbt(nbt: &NbtCompound) -> Option<Self> {
        let name = nbt.get_string("game_event")?;
        let event = GameEvent::from_name(name.strip_prefix("minecraft:").unwrap_or(name))?;
        let distance = nbt.get_float("distance")?;
        let pos = nbt.get_list("pos")?;
        if pos.len() != 3 || !distance.is_finite() || distance < 0.0 {
            return None;
        }
        let pos = Vector3::new(
            pos[0].extract_double()?,
            pos[1].extract_double()?,
            pos[2].extract_double()?,
        );
        if !pos.x.is_finite() || !pos.y.is_finite() || !pos.z.is_finite() {
            return None;
        }
        Some(Self {
            event,
            distance,
            pos,
            source: nbt.get_uuid("source"),
        })
    }

    fn write_nbt(&self) -> NbtCompound {
        let mut nbt = NbtCompound::new();
        nbt.put_string("game_event", format!("minecraft:{}", self.event.name()));
        nbt.put_float("distance", self.distance);
        nbt.put_list(
            "pos",
            vec![
                NbtTag::Double(self.pos.x),
                NbtTag::Double(self.pos.y),
                NbtTag::Double(self.pos.z),
            ],
        );
        if let Some(source) = self.source {
            nbt.put_uuid("source", source);
        }
        nbt
    }
}

#[derive(Default)]
struct VibrationData {
    current: Option<VibrationInfo>,
    candidate: Option<(VibrationInfo, i64)>,
    travel: i32,
    reload_particle: bool,
}

/// Listener state of one vibration-receiving block entity.
#[derive(Default)]
pub struct VibrationSystem {
    data: Mutex<VibrationData>,
}

/// Vanilla `VibrationSystem.getRedstoneStrengthForDistance`.
#[must_use]
pub fn redstone_strength_for_distance(distance: f32, range: i32) -> u8 {
    let ratio = f64::from(distance) / f64::from(range);
    (15 - (ratio * 15.0).floor() as i32).max(1) as u8
}

impl VibrationSystem {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            data: Mutex::new(VibrationData {
                current: None,
                candidate: None,
                travel: 0,
                reload_particle: false,
            }),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, VibrationData> {
        self.data
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub fn read_nbt(nbt: &NbtCompound) -> Self {
        let Some(listener) = nbt.get_compound("listener") else {
            return Self::new();
        };
        let Some(selector) = listener.get_compound("selector") else {
            return Self::new();
        };
        let Some(tick) = selector.get_long("tick") else {
            return Self::new();
        };
        let travel = listener.get_int("event_delay").unwrap_or(0);
        if travel < 0 {
            return Self::new();
        }
        let current = listener.get_compound("event").and_then(VibrationInfo::read_nbt);
        Self {
            data: Mutex::new(VibrationData {
                reload_particle: current.is_some(),
                current,
                candidate: selector
                    .get_compound("event")
                    .and_then(VibrationInfo::read_nbt)
                    .map(|event| (event, tick)),
                travel,
            }),
        }
    }

    pub fn write_nbt(&self, nbt: &mut NbtCompound) {
        let data = self.lock();
        let mut listener = NbtCompound::new();
        if let Some(event) = &data.current {
            listener.put_compound("event", event.write_nbt());
        }
        let mut selector = NbtCompound::new();
        selector.put_long(
            "tick",
            data.candidate.as_ref().map_or(-1, |(_, tick)| *tick),
        );
        if let Some((event, _)) = &data.candidate {
            selector.put_compound("event", event.write_nbt());
        }
        listener.put_compound("selector", selector);
        listener.put_int("event_delay", data.travel);
        nbt.put_compound("listener", listener);
    }

    /// Vanilla `VibrationSystem.Listener.handleGameEvent` for a block listener at `block` (its centre is the
    /// destination). `listens_to` is the user's game-event tag, `can_receive` the user's `canReceiveVibration`.
    #[allow(clippy::too_many_arguments)]
    pub fn handle_game_event(
        &self,
        world: &World,
        block: BlockPos,
        event: GameEvent,
        context: &GameEventContext<'_>,
        source_position: Vector3<f64>,
        listens_to: &[&str],
        can_trigger_avoid_vibration: bool,
        can_receive: impl FnOnce() -> bool,
    ) -> bool {
        if self.lock().current.is_some()
            || !is_valid_vibration(event, context, listens_to, can_trigger_avoid_vibration)
        {
            return false;
        }
        let destination = block.to_centered_f64();
        if !can_receive() || is_occluded(world, source_position, destination) {
            return false;
        }
        self.add_candidate(world, destination, event, context, source_position);
        true
    }

    /// Vanilla `VibrationSystem.Listener.forceScheduleVibration`: no tag, sneaking or occlusion checks.
    pub fn force_schedule(
        &self,
        world: &World,
        block: BlockPos,
        event: GameEvent,
        context: &GameEventContext<'_>,
        source_position: Vector3<f64>,
    ) {
        self.add_candidate(
            world,
            block.to_centered_f64(),
            event,
            context,
            source_position,
        );
    }

    fn add_candidate(
        &self,
        world: &World,
        destination: Vector3<f64>,
        event: GameEvent,
        context: &GameEventContext<'_>,
        source_position: Vector3<f64>,
    ) {
        let time = world.get_world_age();
        let distance = (source_position - destination).length() as f32;
        let mut data = self.lock();
        if data
            .candidate
            .as_ref()
            .is_none_or(|(previous, tick)| {
                // vanilla `VibrationSelector.shouldReplaceVibration`: same tick only; closer wins, a tie goes to the
                // higher frequency
                *tick == time
                    && (distance < previous.distance
                        || (distance == previous.distance
                            && event.vibration_frequency() > previous.event.vibration_frequency()))
            })
        {
            data.candidate = Some((
                VibrationInfo {
                    event,
                    distance,
                    pos: source_position,
                    source: context
                        .source_entity
                        .map(|source| source.get_entity().entity_uuid),
                },
                time,
            ));
        }
    }

    /// Vanilla `VibrationSystem.Ticker.tick`. `receive` is called with the arrived vibration.
    pub fn tick(
        &self,
        world: &Arc<World>,
        block: BlockPos,
        receive: impl FnOnce(&Arc<World>, VibrationInfo),
    ) {
        let mut data = self.lock();
        if data.current.is_none() && data.candidate.is_none() {
            return;
        }
        if data.current.is_none()
            && data
                .candidate
                .as_ref()
                .is_some_and(|(_, time)| *time < world.get_world_age())
            && let Some((info, _)) = data.candidate.take()
        {
            data.travel = info.distance.floor() as i32;
            send_vibration_particle(world, block, info.pos, data.travel);
            data.current = Some(info);
        }
        if data.reload_particle {
            if let Some(info) = &data.current {
                let initial = info.distance.floor() as i32;
                let alpha = 1.0 - f64::from(data.travel) / f64::from(initial.max(1));
                let pos = info.pos.lerp(&block.to_centered_f64(), alpha);
                if send_vibration_particle(world, block, pos, data.travel) {
                    data.reload_particle = false;
                }
            } else {
                data.reload_particle = false;
            }
        }
        if data.current.is_none() {
            return;
        }
        data.travel = (data.travel - 1).max(0);
        if data.travel == 0 {
            let info = data.current.take();
            drop(data);
            if let Some(info) = info {
                receive(world, info);
            }
        }
    }
}

/// Vanilla `VibrationSystem.User.isValidVibration`: the listenable tag, then the source entity (spectator, sneaking
/// ignored events with the `avoid_vibration` trigger, dampening items), then the affected block state
/// (`dampens_vibrations`, see `World::emit_game_event_affecting_block`).
fn is_valid_vibration(
    event: GameEvent,
    context: &GameEventContext<'_>,
    listens_to: &[&str],
    can_trigger_avoid_vibration: bool,
) -> bool {
    if !listens_to.contains(&event.name()) {
        return false;
    }
    if let Some(source) = context.source_entity {
        if source.is_spectator() {
            return false;
        }
        if source.is_stepping_carefully()
            && tag::GameEvent::MINECRAFT_IGNORE_VIBRATIONS_SNEAKING
                .names()
                .contains(&event.name())
        {
            if can_trigger_avoid_vibration && let Some(player) = source.get_player() {
                player.trigger_advancement(
                    crate::entity::player::advancement::trigger::AdvancementTrigger::AvoidVibration,
                );
            }
            return false;
        }
        if source.dampens_vibrations() {
            return false;
        }
    }
    !affected_state_dampens_vibrations()
}

fn is_occluded(world: &World, origin: Vector3<f64>, destination: Vector3<f64>) -> bool {
    let from = BlockPos::floored_v(origin).to_centered_f64();
    let to = BlockPos::floored_v(destination).to_centered_f64();
    BlockDirection::all().iter().all(|direction| {
        let nudged_source = from + direction.to_offset().to_f64() * f64::from(1.0e-5f32);
        pumpkin_world::clip::traverse_blocks(nudged_source, to, |pos| {
            world
                .get_block(pos)
                .has_tag(&tag::Block::MINECRAFT_OCCLUDES_VIBRATION_SIGNALS)
                .then_some(())
        })
        .is_some()
    })
}

fn send_vibration_particle(world: &World, block: BlockPos, pos: Vector3<f64>, delay: i32) -> bool {
    let mut payload = Vec::with_capacity(12);
    if VarInt(PositionSourceType::Block.to_id())
        .encode(&mut payload)
        .is_err()
    {
        return false;
    }
    payload.extend_from_slice(&block.as_long().to_be_bytes());
    if VarInt(delay).encode(&mut payload).is_err() {
        return false;
    }
    let packet = CParticle::new(
        false,
        false,
        pos,
        Vector3::new(0.0, 0.0, 0.0),
        0.0,
        1,
        VarInt(i32::from(Particle::Vibration.to_id())),
        &payload,
    );
    let mut sent = false;
    for player in world.players.load().iter() {
        if player.position().squared_distance_to_vec(&pos)
            <= PARTICLE_SEND_DISTANCE * PARTICLE_SEND_DISTANCE
        {
            player.try_send_client_packet(&packet);
            sent = true;
        }
    }
    sent
}

/// The source entity of a vibration, if it is still in the world.
#[must_use]
pub fn source_entity(world: &World, info: &VibrationInfo) -> Option<Arc<dyn EntityBase>> {
    let uuid = info.source?;
    world
        .get_player_by_uuid(uuid)
        .map(|p| p as Arc<dyn EntityBase>)
        .or_else(|| world.get_entity_by_uuid(uuid))
}

/// Vanilla `distanceBetweenInBlocks`.
#[must_use]
pub fn distance_between_blocks(a: BlockPos, b: BlockPos) -> f32 {
    (f64::from(a.squared_distance(&b))).sqrt() as f32
}
