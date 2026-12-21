use std::collections::{HashSet, VecDeque};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicI32, AtomicI64, Ordering},
};

use crossbeam::atomic::AtomicCell;
use pumpkin_data::block_properties::{
    CreakingHeartLikeProperties, CreakingHeartState, GlowLichenLikeProperties,
};
use pumpkin_data::game_event::GameEvent;
use pumpkin_data::particle::Particle;
use pumpkin_data::sound::{Sound, SoundCategory};
use pumpkin_data::tag::{self, Taggable};
use pumpkin_data::{Block, BlockDirection};
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_util::GameMode;
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::math::vector3::Vector3;
use pumpkin_world::world::BlockFlags;
use rand::RngExt;
use rand::seq::SliceRandom;
use uuid::Uuid;

use crate::block::blocks::creaking_heart::CreakingHeartBlock;
use crate::entity::EntityBase;
use crate::entity::mob::Mob;
use crate::entity::mob::creaking::CreakingEntity;
use crate::entity::spawn_util::{SpawnStrategy, try_spawn_mob};
use crate::world::World;

use super::BlockEntity;

/// Vanilla `CreakingHeartBlockEntity` constants.
const PLAYER_DETECTION_RANGE: f64 = 32.0;
const DISTANCE_CREAKING_TOO_FAR: f64 = 34.0;
const SPAWN_RANGE_XZ: i32 = 16;
const SPAWN_RANGE_Y: i32 = 8;
const ATTEMPTS_PER_SPAWN: i32 = 5;
const UPDATE_TICKS: i32 = 20;
const UPDATE_TICKS_VARIANCE: i32 = 5;
const MAX_DEPTH: i32 = 2;
const MAX_COUNT: i32 = 64;
const TICKS_GRACE_PERIOD: i64 = 30;

/// How a protecting creaking is taken away from its heart (`removeProtector(DamageSource)`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ProtectorRemoval {
    /// `removeProtector(null)`: the heart went away without an attacker, the creaking tears down at once.
    TearDown,
    /// `removeProtector(source)`: a player (or explosion) destroyed the heart, the creaking twitches to death.
    Killed,
}

pub struct CreakingHeartBlockEntity {
    pub position: BlockPos,
    /// `creakingInfo`: the UUID of the protecting creaking (vanilla keeps either the entity or its UUID).
    pub creaking_uuid: AtomicCell<Option<Uuid>>,
    /// `creakingInfo` holds the entity (not just the UUID) while the creaking was found alive.
    resolved: AtomicBool,
    ticks_existed: AtomicI64,
    ticker: AtomicI32,
    emitter: AtomicI32,
    emitter_target: Mutex<Option<Vector3<f64>>>,
    output_signal: AtomicI32,
}

impl BlockEntity for CreakingHeartBlockEntity {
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
        let creaking_uuid = nbt
            .get_uuid("creaking")
            .or_else(|| {
                nbt.get_string("creaking")
                    .and_then(|uuid_str| Uuid::parse_str(uuid_str).ok())
            })
            .or_else(|| {
                nbt.get_string("creaking_uuid")
                    .and_then(|uuid_str| Uuid::parse_str(uuid_str).ok())
            });
        let heart = Self::new(position);
        heart.creaking_uuid.store(creaking_uuid);
        heart
    }

    fn write_nbt(&self, nbt: &mut NbtCompound) {
        if let Some(uuid) = self.creaking_uuid.load() {
            nbt.put_uuid("creaking", uuid);
        }
    }

    fn chunk_data_nbt(&self) -> Option<NbtCompound> {
        let mut nbt = NbtCompound::new();
        if let Some(uuid) = self.creaking_uuid.load() {
            nbt.put_uuid("creaking", uuid);
        }
        Some(nbt)
    }

    /// Vanilla `CreakingHeartBlockEntity.serverTick`.
    #[expect(
        clippy::too_many_lines,
        reason = "one flat sequence that follows vanilla's source"
    )]
    fn tick(&self, world: &Arc<World>) {
        let pos = self.position;
        let state_id = world.get_block_state_id(&pos);
        if state_id.to_block_id() != Block::CREAKING_HEART.id {
            return;
        }
        let mut props = CreakingHeartLikeProperties::from_state_id(state_id);
        // `CreakingHeartBlock.getTicker`: an uprooted heart has no ticker
        if props.creaking_heart_state == CreakingHeartState::Uprooted {
            return;
        }
        self.ticks_existed.fetch_add(1, Ordering::Relaxed);

        let signal = self.compute_output_signal(world);
        if self.output_signal.swap(signal, Ordering::Relaxed) != signal {
            world.update_neighbour_for_output_signal(&pos, &Block::CREAKING_HEART);
        }

        let emitter = self.emitter.load(Ordering::Relaxed);
        if emitter > 0 {
            if emitter > 50 {
                self.emit_particles(world, 1, true);
                self.emit_particles(world, 1, false);
            }
            if emitter % 10 == 0 {
                let has_target = self
                    .emitter_target
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .is_some();
                if has_target {
                    if let Some(creaking) = self.protector(world) {
                        *self
                            .emitter_target
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner) =
                            Some(bounding_box_center(creaking.as_ref()));
                    }
                    let target = self
                        .emitter_target
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .unwrap_or_default();
                    let center = pos.to_centered_f64();
                    let scale = 0.2 + 0.8 * (100 - emitter) as f32 / 100.0;
                    let at = (center - target) * f64::from(scale) + target;
                    let at = BlockPos::new(
                        at.x.floor() as i32,
                        at.y.floor() as i32,
                        at.z.floor() as i32,
                    );
                    let volume = emitter as f32 / 2.0 / 100.0 + 0.5;
                    world.play_sound_fine(
                        Sound::BlockCreakingHeartHurt,
                        SoundCategory::Blocks,
                        &at.to_centered_f64(),
                        volume,
                        1.0,
                    );
                }
            }
            self.emitter.store(emitter - 1, Ordering::Relaxed);
        }

        // `if (blockEntity.ticker-- >= 0) return;`
        if self.ticker.fetch_sub(1, Ordering::Relaxed) >= 0 {
            return;
        }
        self.ticker.store(
            UPDATE_TICKS + rand::rng().random_range(0..UPDATE_TICKS_VARIANCE),
            Ordering::Relaxed,
        );

        // `updateCreakingState`
        let has_logs = CreakingHeartBlock::check_active_logs(world.as_ref(), &pos, props.axis);
        let new_state = if !has_logs && self.creaking_uuid.load().is_none() {
            CreakingHeartState::Uprooted
        } else {
            CreakingHeartBlock::active_state(world, &pos)
        };
        if new_state != props.creaking_heart_state {
            props.creaking_heart_state = new_state;
            world.set_block_state(
                &pos,
                props.to_state_id(&Block::CREAKING_HEART),
                BlockFlags::NOTIFY_ALL,
            );
            if new_state == CreakingHeartState::Uprooted {
                return;
            }
        }

        if self.creaking_uuid.load().is_some() {
            if let Some(creaking) = self.protector(world) {
                let active = world.creaking_active(&pos);
                let persistent = creaking_of(creaking.as_ref())
                    .is_some_and(|c| c.mob_entity.persistence_required.load(Ordering::Relaxed));
                let keep = (active || persistent)
                    && self.distance_to_creaking(creaking.as_ref()) <= DISTANCE_CREAKING_TOO_FAR
                    && !creaking_of(creaking.as_ref())
                        .is_some_and(|c| c.player_is_stuck_in_you_nearby(world));
                if !keep {
                    self.remove_protector(world, ProtectorRemoval::TearDown);
                }
            }
            return;
        }
        if new_state != CreakingHeartState::Awake {
            return;
        }
        // `ServerLevel.isSpawningMonsters() && difficulty != PEACEFUL`
        if !world.should_spawn_monsters() {
            return;
        }
        let corner = Vector3::new(f64::from(pos.0.x), f64::from(pos.0.y), f64::from(pos.0.z));
        // `getNearestPlayer(x, y, z, 32, false)` uses NO_SPECTATORS: creative players count
        let player = world.get_nearest_player(corner, PLAYER_DETECTION_RANGE, |p| {
            p.gamemode.load() != GameMode::Spectator
        });
        if player.is_none() {
            return;
        }
        if let Some(creaking) = self.spawn_protector(world) {
            self.set_creaking(Some(creaking.get_entity().entity_uuid), true);
            creaking.make_sound(Sound::EntityCreakingSpawn);
            world.play_sound_fine(
                Sound::BlockCreakingHeartSpawn,
                SoundCategory::Blocks,
                &pos.to_centered_f64(),
                1.0,
                1.0,
            );
        }
    }

    fn on_block_replaced(self: Arc<Self>, world: &Arc<World>, _position: &BlockPos) {
        // `preRemoveSideEffects`: removeProtector(null)
        self.remove_protector(world, ProtectorRemoval::TearDown);
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

fn creaking_of(entity: &dyn EntityBase) -> Option<&CreakingEntity> {
    entity.cast_any().downcast_ref::<CreakingEntity>()
}

fn bounding_box_center(entity: &dyn EntityBase) -> Vector3<f64> {
    let b = entity.get_entity().bounding_box.load();
    Vector3::new(
        f64::midpoint(b.min.x, b.max.x),
        f64::midpoint(b.min.y, b.max.y),
        f64::midpoint(b.min.z, b.max.z),
    )
}

impl CreakingHeartBlockEntity {
    pub const ID: &'static str = "minecraft:creaking_heart";

    #[must_use]
    pub const fn new(position: BlockPos) -> Self {
        Self {
            position,
            creaking_uuid: AtomicCell::new(None),
            resolved: AtomicBool::new(false),
            ticks_existed: AtomicI64::new(0),
            ticker: AtomicI32::new(0),
            emitter: AtomicI32::new(0),
            emitter_target: Mutex::new(None),
            output_signal: AtomicI32::new(0),
        }
    }

    /// `getAnalogOutputSignal`.
    pub fn output_signal(&self) -> u8 {
        self.output_signal.load(Ordering::Relaxed).clamp(0, 15) as u8
    }

    /// `setCreakingInfo(Creaking)` / `setCreakingInfo(UUID)` / `clearCreakingInfo`.
    pub fn set_creaking(&self, uuid: Option<Uuid>, resolved: bool) {
        self.creaking_uuid.store(uuid);
        self.resolved
            .store(resolved && uuid.is_some(), Ordering::Relaxed);
        if uuid.is_some() && !resolved {
            self.ticks_existed.store(0, Ordering::Relaxed);
        }
    }

    pub fn set_creaking_uuid(&self, uuid: Option<Uuid>) {
        self.set_creaking(uuid, false);
    }

    /// `getCreakingProtector`: the linked creaking when it is alive and loaded.
    fn protector(&self, world: &Arc<World>) -> Option<Arc<dyn EntityBase>> {
        let uuid = self.creaking_uuid.load()?;
        if let Some(entity) = world.get_entity_by_uuid(uuid)
            && !entity.get_entity().is_removed()
            && creaking_of(entity.as_ref()).is_some()
        {
            self.resolved.store(true, Ordering::Relaxed);
            return Some(entity);
        }
        if self.resolved.swap(false, Ordering::Relaxed) {
            // the entity was removed: back to the UUID form, the grace period starts over
            self.ticks_existed.store(0, Ordering::Relaxed);
        }
        if self.ticks_existed.load(Ordering::Relaxed) >= TICKS_GRACE_PERIOD {
            self.set_creaking(None, false);
        }
        None
    }

    /// `isProtector(Creaking)`: the heart's linked creaking is that creaking.
    pub fn is_protector(&self, world: &Arc<World>, creaking_uuid: Uuid) -> bool {
        self.creaking_uuid.load() == Some(creaking_uuid) && self.protector(world).is_some()
    }

    /// `distanceToCreaking`: from the creaking to the bottom centre of the heart block.
    fn distance_to_creaking(&self, creaking: &dyn EntityBase) -> f64 {
        let bottom = self.position.to_centered_f64();
        let bottom = Vector3::new(bottom.x, f64::from(self.position.0.y), bottom.z);
        creaking
            .get_entity()
            .pos
            .load()
            .squared_distance_to_vec(&bottom)
            .sqrt()
    }

    /// `computeAnalogOutputSignal`.
    fn compute_output_signal(&self, world: &Arc<World>) -> i32 {
        if self.creaking_uuid.load().is_none() {
            return 0;
        }
        let Some(creaking) = self.protector(world) else {
            return 0;
        };
        let distance = self.distance_to_creaking(creaking.as_ref());
        let ratio = distance.clamp(0.0, 32.0) / 32.0;
        15 - (ratio * 15.0).floor() as i32
    }

    /// Vanilla `spawnProtector`: `SpawnUtil.trySpawnMob(CREAKING, SPAWNER, ..., 5, 16, 8, ON_TOP_OF_COLLIDER_NO_LEAVES, true)`.
    fn spawn_protector(&self, world: &Arc<World>) -> Option<Arc<CreakingEntity>> {
        let creaking = try_spawn_mob(
            &pumpkin_data::entity::EntityType::CREAKING,
            CreakingEntity::new,
            world,
            &self.position,
            ATTEMPTS_PER_SPAWN,
            SPAWN_RANGE_XZ,
            SPAWN_RANGE_Y,
            SpawnStrategy::OnTopOfColliderNoLeaves,
            true,
        )?;
        creaking.play_ambient_sound();
        let entity = creaking.get_entity();
        world.emit_game_event_with_context(
            GameEvent::EntityPlace.name(),
            entity.pos.load(),
            &crate::world::game_event::GameEventContext {
                source_entity: Some(creaking.as_ref()),
            },
        );
        world.broadcast_to_chunk(
            entity.chunk_pos.load(),
            &pumpkin_protocol::java::client::play::CEntityStatus::new(entity.entity_id, 60),
        );
        creaking.set_transient(self.position);
        Some(creaking)
    }

    /// Vanilla `creakingHurt`: called when the heart's creaking is hurt by a player.
    pub fn creaking_hurt(&self, world: &Arc<World>) {
        let Some(creaking) = self.protector(world) else {
            return;
        };
        if self.emitter.load(Ordering::Relaxed) > 0 {
            return;
        }
        self.emit_particles(world, 20, false);
        let state = world.get_block_state_id(&self.position);
        if CreakingHeartLikeProperties::from_state_id(state).creaking_heart_state
            == CreakingHeartState::Awake
        {
            let count = rand::rng().random_range(2..=3);
            for _ in 0..count {
                if let Some(pos) = self.spread_resin(world) {
                    world.play_sound_fine(
                        Sound::BlockResinPlace,
                        SoundCategory::Blocks,
                        &pos.to_centered_f64(),
                        1.0,
                        1.0,
                    );
                    world.emit_game_event(GameEvent::BlockPlace.name(), pos.to_centered_f64());
                }
            }
        }
        self.emitter.store(100, Ordering::Relaxed);
        *self
            .emitter_target
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) =
            Some(bounding_box_center(creaking.as_ref()));
    }

    /// Vanilla `spreadResin`: a breadth-first walk over the pale oak logs around the heart (depth 2, at most 64 nodes)
    /// that places the first free resin clump face next to a log.
    fn spread_resin(&self, world: &Arc<World>) -> Option<BlockPos> {
        let mut rng = rand::rng();
        let mut queue: VecDeque<(BlockPos, i32)> = VecDeque::new();
        let mut seen: HashSet<BlockPos> = HashSet::new();
        queue.push_back((self.position, 0));
        let mut count = 0;
        while let Some((pos, depth)) = queue.pop_front() {
            if !seen.insert(pos) {
                continue;
            }
            let is_log = world
                .get_block_state_id(&pos)
                .to_block()
                .has_tag(&tag::Block::MINECRAFT_PALE_OAK_LOGS);
            if is_log {
                // visitor: place resin on a free neighbour (shuffled directions)
                let mut dirs = BlockDirection::all();
                dirs.shuffle(&mut rng);
                for dir in dirs {
                    let neighbour = pos.offset(dir.to_offset());
                    let neighbour_state = world.get_block_state_id(&neighbour);
                    let opposite = dir.opposite();
                    let resin = &Block::RESIN_CLUMP;
                    let mut props;
                    if neighbour_state.to_block_id() == resin.id {
                        props = GlowLichenLikeProperties::from_state_id(neighbour_state);
                    } else if neighbour_state.to_state().is_air() {
                        props = GlowLichenLikeProperties::default(resin);
                    } else if neighbour_state.to_block_id() == Block::WATER.id
                        && world.get_fluid_and_fluid_state(&neighbour).1.is_source
                    {
                        props = GlowLichenLikeProperties::default(resin);
                        props.waterlogged = true;
                    } else {
                        continue;
                    }
                    if face(&props, opposite) {
                        continue;
                    }
                    set_face(&mut props, opposite);
                    world.set_block_state(
                        &neighbour,
                        props.to_state_id(resin),
                        BlockFlags::NOTIFY_ALL,
                    );
                    return Some(neighbour);
                }
            }
            // ACCEPT
            count += 1;
            if count >= MAX_COUNT {
                return None;
            }
            if depth >= MAX_DEPTH {
                continue;
            }
            let mut dirs = BlockDirection::all();
            dirs.shuffle(&mut rng);
            for dir in dirs {
                let neighbour = pos.offset(dir.to_offset());
                if world
                    .get_block_state_id(&neighbour)
                    .to_block()
                    .has_tag(&tag::Block::MINECRAFT_PALE_OAK_LOGS)
                {
                    queue.push_back((neighbour, depth + 1));
                }
            }
        }
        None
    }

    /// Vanilla `emitParticles`: `trail` particles between the creaking and the heart.
    fn emit_particles(&self, world: &Arc<World>, count: i32, orange: bool) {
        let Some(creaking) = self.protector(world) else {
            return;
        };
        let color: i32 = if orange { 16_545_810 } else { 6_250_335 };
        let b = creaking.get_entity().bounding_box.load();
        let mut rng = rand::rng();
        for _ in 0..count {
            let mut from = Vector3::new(
                b.min.x + rng.random::<f64>() * (b.max.x - b.min.x),
                b.min.y + rng.random::<f64>() * (b.max.y - b.min.y),
                b.min.z + rng.random::<f64>() * (b.max.z - b.min.z),
            );
            let mut to = Vector3::new(
                f64::from(self.position.0.x) + rng.random::<f64>(),
                f64::from(self.position.0.y) + rng.random::<f64>(),
                f64::from(self.position.0.z) + rng.random::<f64>(),
            );
            if orange {
                std::mem::swap(&mut from, &mut to);
            }
            let duration = rng.random_range(0..40) + 10;
            // `TrailParticleOption.STREAM_CODEC`: target Vec3 (3 doubles), RGB int, duration VarInt
            let mut data = Vec::with_capacity(32);
            data.extend_from_slice(&to.x.to_be_bytes());
            data.extend_from_slice(&to.y.to_be_bytes());
            data.extend_from_slice(&to.z.to_be_bytes());
            data.extend_from_slice(&color.to_be_bytes());
            write_var_int(&mut data, duration);
            world.spawn_particle_with_data(
                true,
                from,
                Vector3::new(0.0, 0.0, 0.0),
                0.0,
                1,
                Particle::Trail,
                &data,
            );
        }
    }

    /// Vanilla `removeProtector(DamageSource)`.
    pub fn remove_protector(&self, world: &Arc<World>, how: ProtectorRemoval) {
        if let Some(creaking) = self.protector(world) {
            if let Some(c) = creaking_of(creaking.as_ref()) {
                match how {
                    ProtectorRemoval::TearDown => c.tear_down(),
                    ProtectorRemoval::Killed => c.creaking_death_effects(),
                }
            }
            self.set_creaking(None, false);
        }
    }
}

fn write_var_int(out: &mut Vec<u8>, value: i32) {
    let mut v = value as u32;
    loop {
        if v & !0x7F == 0 {
            out.push(v as u8);
            return;
        }
        out.push(((v & 0x7F) | 0x80) as u8);
        v >>= 7;
    }
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "the signature matches its siblings and the trait"
)]
const fn face(props: &GlowLichenLikeProperties, dir: BlockDirection) -> bool {
    match dir {
        BlockDirection::Down => props.down,
        BlockDirection::Up => props.up,
        BlockDirection::North => props.north,
        BlockDirection::South => props.south,
        BlockDirection::West => props.west,
        BlockDirection::East => props.east,
    }
}

const fn set_face(props: &mut GlowLichenLikeProperties, dir: BlockDirection) {
    match dir {
        BlockDirection::Down => props.down = true,
        BlockDirection::Up => props.up = true,
        BlockDirection::North => props.north = true,
        BlockDirection::South => props.south = true,
        BlockDirection::West => props.west = true,
        BlockDirection::East => props.east = true,
    }
}
