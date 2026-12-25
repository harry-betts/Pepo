use std::collections::HashMap;
use std::sync::{
    Arc, Mutex, Weak,
    atomic::{AtomicBool, AtomicI32, Ordering},
};

use uuid::Uuid;

use pumpkin_data::BlockState;
use pumpkin_data::{
    BlockDirection,
    effect::StatusEffect,
    entity::{EntityPose, EntityType},
    game_event::{GameEvent, PositionSourceType},
    particle::Particle,
    potion::Effect,
    sound::{Sound, SoundCategory},
    tag::{self, Taggable},
};
use pumpkin_protocol::{codec::var_int::VarInt, java::client::play::CParticle};
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::{GameMode, math::vector3::Vector3};

use crate::entity::{
    Entity, EntityBase,
    ai::goal::{
        Controls, Goal, look_around::RandomLookAroundGoal, look_at_entity::LookAtEntityGoal,
        melee_attack::MeleeAttackGoal, swim::SwimGoal, wander_around::WanderAroundGoal,
    },
    ai::pathfinder::NavigatorGoal,
    mob::{Mob, MobEntity},
};
use crate::world::{
    World,
    game_event::{GameEventContext, GameEventListener},
};

const EMERGE_DURATION: i32 = 134;
const DARKNESS_DISPLAY_LIMIT: i32 = 200;
const DARKNESS_DURATION: i32 = 260;
/// Vanilla `AngerManagement.MAX_ANGER` and `AngerLevel` thresholds.
const MAX_ANGER: i32 = 150;
const ANGRY_MIN_ANGER: i32 = 80;
const AGITATED_MIN_ANGER: i32 = 40;
/// Vanilla `Warden.hurtServer`: `AngerLevel.ANGRY.getMinimumAnger() + 20`.
const HURT_ANGER: i32 = ANGRY_MIN_ANGER + 20;
/// Vanilla `WardenAi.ROAR_DURATION` (`Mth.ceil(84.0F)`), the roar sound comes 25 ticks (memory `ROAR_SOUND_DELAY`) into it.
const ROAR_DURATION: i32 = 84;
const ROAR_SOUND_DELAY: i32 = 25;
/// Vanilla `SonicBoom`: duration 60, the sound / damage after 34 ticks, cooldown 40, 200 after a new attack target.
const SONIC_DURATION: i32 = 60;
const SONIC_SOUND_DELAY: i32 = 34;
/// A brain memory with expiry N is still present on tick N after it was set (it is dropped by the next tick's `forgetOutdatedMemories`).
const SONIC_COOLDOWN: i32 = 41;
const SONIC_COOLDOWN_NEW_TARGET: i32 = 201;
const VIBRATION_COOLDOWN: i32 = 40;
const RECENT_PROJECTILE_TTL: i32 = 100;
const DISTURBANCE_TTL: i32 = 100;
const VIBRATION_LISTENER_RANGE: i32 = 16;
/// Ticks between a brain target (attack target, disturbance) and the first path step (activity switch, `MoveToTargetSink`).
/// Counted from a target set by the brain itself; see the two adjustments for targets set outside it.
const WALK_START_DELAY: i32 = 3;
/// A hit lands between two ticks: the walk starts one tick later than for a target the brain set.
const HIT_WALK_START_DELAY: i32 = WALK_START_DELAY + 1;

/// Vanilla `AngerLevel`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum AngerLevel {
    Calm,
    Agitated,
    Angry,
}

impl AngerLevel {
    const fn by_anger(anger: i32) -> Self {
        if anger >= ANGRY_MIN_ANGER {
            Self::Angry
        } else if anger >= AGITATED_MIN_ANGER {
            Self::Agitated
        } else {
            Self::Calm
        }
    }

    const fn is_angry(self) -> bool {
        matches!(self, Self::Angry)
    }

    const fn listening_sound(self) -> Sound {
        match self {
            Self::Calm => Sound::EntityWardenListening,
            Self::Agitated | Self::Angry => Sound::EntityWardenListeningAngry,
        }
    }

    const fn ambient_sound(self) -> Sound {
        match self {
            Self::Calm => Sound::EntityWardenAmbient,
            Self::Agitated => Sound::EntityWardenAgitated,
            Self::Angry => Sound::EntityWardenAngry,
        }
    }
}

struct AngerEntry {
    anger: i32,
    /// Vanilla keeps NBT loaded suspects by uuid (`angerByUuid`) until `convertFromUuids` resolves the entity.
    active: bool,
}

/// Vanilla `AngerManagement`.
struct AngerState {
    entries: HashMap<Uuid, AngerEntry>,
    highest: i32,
    conversion_delay: i32,
}

impl AngerState {
    fn new() -> Self {
        Self {
            entries: HashMap::new(),
            highest: 0,
            conversion_delay: rand::random_range(0..=2),
        }
    }

    fn update_highest(&mut self) {
        self.highest = self
            .entries
            .values()
            .filter(|e| e.active)
            .map(|e| e.anger)
            .max()
            .unwrap_or(0);
    }

    /// Vanilla `increaseAnger`: the sum is clamped to 150, a stored (unconverted) anger is added on top.
    fn increase(&mut self, uuid: Uuid, amount: i32) -> i32 {
        let result = match self.entries.get_mut(&uuid) {
            Some(entry) if entry.active => {
                entry.anger = (entry.anger + amount).min(MAX_ANGER);
                entry.anger
            }
            Some(entry) => {
                entry.anger += amount.min(MAX_ANGER);
                entry.active = true;
                entry.anger
            }
            None => {
                let anger = amount.min(MAX_ANGER);
                self.entries.insert(
                    uuid,
                    AngerEntry {
                        anger,
                        active: true,
                    },
                );
                anger
            }
        };
        self.update_highest();
        result
    }

    fn clear(&mut self, uuid: &Uuid) {
        self.entries.remove(uuid);
        self.update_highest();
    }

    fn active_anger(&self, target: Option<Uuid>) -> i32 {
        target.map_or(self.highest, |uuid| {
            self.entries
                .get(&uuid)
                .filter(|e| e.active)
                .map_or(0, |e| e.anger)
        })
    }

    /// Active suspects, highest anger first.
    fn sorted_active(&self) -> Vec<Uuid> {
        let mut list: Vec<(Uuid, i32)> = self
            .entries
            .iter()
            .filter(|(_, e)| e.active)
            .map(|(u, e)| (*u, e.anger))
            .collect();
        list.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        list.into_iter().map(|(u, _)| u).collect()
    }

    /// Vanilla `AngerManagement.tick` (every 20 ticks): conversion of loaded uuids, anger -1, removal of invalid suspects.
    /// `valid` answers `None` for an unknown entity, `Some(can_target)` otherwise.
    fn tick(&mut self, valid: impl Fn(&Uuid) -> Option<bool>) {
        self.conversion_delay -= 1;
        if self.conversion_delay <= 0 {
            for (uuid, entry) in &mut self.entries {
                if !entry.active && valid(uuid).is_some() {
                    entry.active = true;
                }
            }
            self.conversion_delay = 2;
        }
        self.entries.retain(|uuid, entry| {
            if entry.active {
                if entry.anger <= 1 || valid(uuid) != Some(true) {
                    return false;
                }
            } else if entry.anger <= 1 {
                return false;
            }
            entry.anger -= 1;
            true
        });
        self.update_highest();
    }
}

/// One pending or delivered vibration (vanilla `VibrationInfo`).
#[derive(Clone)]
struct VibrationInfo {
    distance: f32,
    pos: Vector3<f64>,
    source: Option<Uuid>,
    projectile_owner: Option<Uuid>,
}

#[derive(Default)]
struct VibrationData {
    current: Option<VibrationInfo>,
    candidate: Option<(VibrationInfo, i64)>,
    delay: i32,
}

/// Everything the warden's behaviours share (the vanilla `Brain` memories and the `AngerManagement`).
struct WardenState {
    anger: Mutex<AngerState>,
    /// `DIG_COOLDOWN` (1200 ticks after `finalizeSpawn` and after every anger increase; absent in a bare `/summon`).
    dig_cooldown: AtomicI32,
    sniff_cooldown: AtomicI32,
    sonic_cooldown: AtomicI32,
    vibration_cooldown: AtomicI32,
    recent_projectile: AtomicI32,
    /// `ATTACK_COOLING_DOWN` set by the sonic boom: no melee while it runs.
    melee_block: Arc<AtomicI32>,
    last_fight_tick: AtomicI32,
    /// `tick_count` of the last `setAttackTarget` / `setDisturbanceLocation`: a brain walk target becomes a path 3 ticks later.
    last_goal_set_tick: AtomicI32,
    /// Ticks until the FIGHT walk may start after `setAttackTarget`.
    fight_delay: Arc<AtomicI32>,
    emerge_ticks: AtomicI32,
    /// Vanilla runs `TryToSniff` in the spawn tick's IDLE brain tick (before the switch to EMERGE): `IS_SNIFFING`
    /// survives the emerge, so the sniff (sound, no SNIFFING pose) starts the tick the emerge ends.
    emerge_sniff: AtomicBool,
    roar_target: Mutex<Option<Uuid>>,
    disturbance: Mutex<Option<BlockPos>>,
    disturbance_ttl: AtomicI32,
    vibration: Mutex<VibrationData>,
}

type Shared = Arc<WardenState>;

pub struct WardenEntity {
    pub mob_entity: MobEntity,
    state: Shared,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn is_digging_or_emerging_pose(entity: &Entity) -> bool {
    matches!(
        entity.pose.load(),
        EntityPose::Digging | EntityPose::Emerging
    )
}

/// Vanilla `Warden.canTargetEntity`.
fn can_target(entity: &Entity, target: &dyn EntityBase) -> bool {
    let Some(living) = target.get_living_entity() else {
        return false;
    };
    let t = target.get_entity();
    if entity.world.load().uuid != t.world.load().uuid {
        return false;
    }
    if let Some(player) = target.get_player()
        && !matches!(
            player.gamemode.load(),
            GameMode::Survival | GameMode::Adventure
        )
    {
        return false;
    }
    t.entity_type != &EntityType::ARMOR_STAND
        && t.entity_type != &EntityType::WARDEN
        && !t.invulnerable.load(Ordering::Relaxed)
        && !living.is_dead_or_dying()
}

fn resolve_entity(world: &World, uuid: Uuid) -> Option<Arc<dyn EntityBase>> {
    world
        .get_player_by_uuid(uuid)
        .map(|p| p as Arc<dyn EntityBase>)
        .or_else(|| world.get_entity_by_uuid(uuid))
}

fn close_than(a: &Entity, b: &Entity, xz: f64, y: f64) -> bool {
    let (p, q) = (a.pos.load(), b.pos.load());
    let (dx, dy, dz) = (p.x - q.x, p.y - q.y, p.z - q.z);
    dx * dx + dz * dz < xz * xz && dy.abs() < y
}

/// Vanilla `Warden.getAngerLevel`: the anger of the attack target, or the highest suspect without one.
fn anger_level(mob: &dyn Mob, state: &WardenState) -> AngerLevel {
    let target = mob
        .get_mob_entity()
        .get_target()
        .map(|t| t.get_entity().entity_uuid);
    AngerLevel::by_anger(lock(&state.anger).active_anger(target))
}

/// Vanilla `Warden.getEntityAngryAt`: the top suspect while the warden is angry.
fn entity_angry_at(mob: &dyn Mob, state: &WardenState) -> Option<Arc<dyn EntityBase>> {
    if !anger_level(mob, state).is_angry() {
        return None;
    }
    let world = mob.get_entity().world.load_full();
    let order = lock(&state.anger).sorted_active();
    for uuid in order {
        if let Some(e) = resolve_entity(&world, uuid)
            && e.get_living_entity().is_some()
            && can_target(mob.get_entity(), e.as_ref())
        {
            return Some(e);
        }
    }
    None
}

/// Vanilla `WardenAi.setDigCooldown`: only refreshes an existing memory.
fn refresh_dig_cooldown(state: &WardenState) {
    if state.dig_cooldown.load(Ordering::Relaxed) > 0 {
        state
            .dig_cooldown
            .store(DIGGING_COOLDOWN, Ordering::Relaxed);
    }
}

/// Vanilla `Warden.increaseAngerAt(entity, amount, playListeningSound)`.
fn increase_anger(
    mob: &dyn Mob,
    state: &WardenState,
    entity: &dyn EntityBase,
    amount: i32,
    play_sound: bool,
) {
    let me = mob.get_entity();
    if mob.get_mob_entity().is_no_ai() || !can_target(me, entity) {
        return;
    }
    refresh_dig_cooldown(state);
    let target_not_player = mob
        .get_mob_entity()
        .get_target()
        .is_none_or(|t| t.get_player().is_none());
    let anger = lock(&state.anger).increase(entity.get_entity().entity_uuid, amount);
    if entity.get_player().is_some() && target_not_player && AngerLevel::by_anger(anger).is_angry()
    {
        mob.set_mob_target(
            None,
            crate::plugin::api::events::entity::entity_target::TargetReason::ForgotTarget,
        );
    }
    if play_sound {
        play_listening_sound(mob, state);
    }
}

fn play_listening_sound(mob: &dyn Mob, state: &WardenState) {
    let entity = mob.get_entity();
    if entity.pose.load() == EntityPose::Roaring {
        return;
    }
    entity.world.load().play_sound_fine(
        anger_level(mob, state).listening_sound(),
        SoundCategory::Hostile,
        &entity.pos.load(),
        10.0,
        1.0,
    );
}

/// Vanilla `Warden.setAttackTarget`.
fn set_attack_target(mob: &dyn Mob, state: &WardenState, target: Arc<dyn EntityBase>) {
    *lock(&state.roar_target) = None;
    mob.set_mob_target(
        Some(target),
        crate::plugin::api::events::entity::entity_target::TargetReason::Angry,
    );
    state
        .sonic_cooldown
        .store(SONIC_COOLDOWN_NEW_TARGET, Ordering::Relaxed);
    state.last_goal_set_tick.store(
        mob.get_entity().tick_count.load(Ordering::Relaxed),
        Ordering::Relaxed,
    );
    state.fight_delay.store(WALK_START_DELAY, Ordering::Relaxed);
}

/// Vanilla `WardenAi.setDisturbanceLocation`.
fn set_disturbance_location(mob: &dyn Mob, state: &WardenState, pos: BlockPos) {
    if entity_angry_at(mob, state).is_some() || mob.get_mob_entity().get_target().is_some() {
        return;
    }
    refresh_dig_cooldown(state);
    state.sniff_cooldown.store(100, Ordering::Relaxed);
    *lock(&state.disturbance) = Some(pos);
    state
        .disturbance_ttl
        .store(DISTURBANCE_TTL, Ordering::Relaxed);
    state.last_goal_set_tick.store(
        mob.get_entity().tick_count.load(Ordering::Relaxed),
        Ordering::Relaxed,
    );
    mob.get_mob_entity().steered().navigator().stop();
}

const DIGGING_DURATION: i32 = 102;
/// `Sniffing(83.2 -> 84)`: pose SNIFFING lasts 86 ticks as seen by a client (measured after a shrieker summon).
const SNIFFING_DURATION: i32 = 86;
const DIGGING_COOLDOWN: i32 = 1200;

/// Vanilla `Digging` behaviour (DIG activity): without a target, once the dig cooldown ran out, the warden digs into
/// the ground for 100 ticks and is discarded.
struct DigGoal {
    state: Shared,
    ticks: i32,
}

impl Goal for DigGoal {
    fn can_start(&mut self, mob: &dyn Mob) -> bool {
        self.state.dig_cooldown.load(Ordering::Relaxed) <= 0
            && mob.get_mob_entity().get_target().is_none()
            && !is_digging_or_emerging_pose(mob.get_entity())
            && (mob.get_entity().on_ground.load(Ordering::Relaxed)
                && !mob.get_entity().touching_water.load(Ordering::Relaxed))
    }

    fn start(&mut self, mob: &dyn Mob) {
        self.ticks = 0;
        let entity = mob.get_entity();
        mob.get_mob_entity().steered().navigator().stop();
        entity.set_pose(EntityPose::Digging);
        entity.world.load().play_sound_fine(
            Sound::EntityWardenDig,
            SoundCategory::Hostile,
            &entity.pos.load(),
            5.0,
            1.0,
        );
    }

    fn should_continue(&mut self, mob: &dyn Mob) -> bool {
        mob.get_entity().is_alive()
    }

    fn tick(&mut self, mob: &dyn Mob) {
        self.ticks += 1;
        if self.ticks >= DIGGING_DURATION {
            mob.get_entity().remove();
        }
    }

    fn can_stop(&self) -> bool {
        false
    }

    fn should_run_every_tick(&self) -> bool {
        true
    }

    fn controls(&self) -> Controls {
        Controls::MOVE | Controls::LOOK | Controls::JUMP | Controls::TARGET
    }
}

/// Vanilla `TryToSniff` + `Sniffing` (IDLE/SNIFF activities): with a player near and nothing else to do the warden sniffs
/// for 84 ticks (pose SNIFFING), then raises the anger of a player within 6/20 blocks; the next sniff waits 100..200 ticks.
struct SniffGoal {
    state: Shared,
    ticks: i32,
}

impl SniffGoal {
    fn nearest_player(mob: &dyn Mob) -> Option<Arc<crate::entity::player::Player>> {
        let entity = mob.get_entity();
        let pos = entity.pos.load();
        entity
            .world
            .load()
            .get_nearby_players(pos, 24.0)
            .into_iter()
            .filter(|p| {
                // vanilla `canBeSeenAsEnemy`: a dead player is no sniff target (the corpse stays in the level for 20 ticks)
                matches!(p.gamemode.load(), GameMode::Survival | GameMode::Adventure)
                    && p.living_entity.health.load() > 0.0
            })
            .min_by(|a, b| {
                a.position()
                    .squared_distance_to_vec(&pos)
                    .total_cmp(&b.position().squared_distance_to_vec(&pos))
            })
    }

    fn can_sniff(&self, mob: &dyn Mob) -> bool {
        if self.state.sniff_cooldown.load(Ordering::Relaxed) > 0
            || lock(&self.state.disturbance).is_some()
            || lock(&self.state.roar_target).is_some()
        {
            return false;
        }
        // vanilla `TryToSniff` needs the `NEAREST_ATTACKABLE` memory, which the sensor first fills at its random first scan
        // (`Sensor.timeToTick = nextInt(scanRate)`, D1: 1..20 ticks), and a tick count of two ticks after the fight
        let tick_count = mob.get_entity().tick_count.load(Ordering::Relaxed);
        if tick_count < 20 || tick_count - self.state.last_fight_tick.load(Ordering::Relaxed) < 2 {
            return false;
        }
        mob.get_mob_entity().get_target().is_none() && Self::nearest_player(mob).is_some()
    }
}

impl Goal for SniffGoal {
    fn can_start(&mut self, mob: &dyn Mob) -> bool {
        let start = self.can_sniff(mob);
        if !start
            && self.state.emerge_ticks.load(Ordering::Relaxed) <= 0
            && self.state.emerge_sniff.swap(false, Ordering::Relaxed)
            && mob.get_entity().pose.load() == EntityPose::Emerging
        {
            // no sniff after the emerge after all: `Emerging.stop` left the pose to it
            mob.get_entity().set_pose(EntityPose::Standing);
        }
        start
    }

    fn start(&mut self, mob: &dyn Mob) {
        self.ticks = 0;
        self.state
            .sniff_cooldown
            .store(rand::random_range(100..=200), Ordering::Relaxed);
        let entity = mob.get_entity();
        mob.get_mob_entity().steered().navigator().stop();
        if self.state.emerge_sniff.swap(false, Ordering::Relaxed) {
            // the spawn tick's sniff: `Sniffing.start` (the sound, played by this tick's `tick` call) runs now; the pose
            // stays EMERGING until `Emerging.stop` (the next tick) sets STANDING
            self.ticks = 1;
            return;
        }
        entity.set_pose(EntityPose::Sniffing);
    }

    fn should_continue(&mut self, mob: &dyn Mob) -> bool {
        self.ticks < SNIFFING_DURATION
            && mob.get_mob_entity().get_target().is_none()
            && lock(&self.state.roar_target).is_none()
            && Self::nearest_player(mob).is_some()
    }

    fn tick(&mut self, mob: &dyn Mob) {
        self.ticks += 1;
        if self.ticks == 3 && mob.get_entity().pose.load() == EntityPose::Emerging {
            mob.get_entity().set_pose(EntityPose::Standing);
        }
        // vanilla `TryToSniff` sets the pose and `IS_SNIFFING`; the SNIFF activity's `Sniffing.start` (the sound) runs
        // on the next brain tick
        if self.ticks == 2 {
            let entity = mob.get_entity();
            entity.world.load().play_sound_fine(
                Sound::EntityWardenSniff,
                SoundCategory::Hostile,
                &entity.pos.load(),
                5.0,
                1.0,
            );
        }
    }

    fn stop(&mut self, mob: &dyn Mob) {
        let entity = mob.get_entity();
        if entity.pose.load() == EntityPose::Sniffing {
            entity.set_pose(EntityPose::Standing);
        }
        // vanilla `Sniffing.stop`: a nearest attackable within 6 (xz) / 20 (y) gets anger (35, with the listening sound)
        // and the first disturbance location
        if let Some(player) = Self::nearest_player(mob) {
            let p = player.position();
            let w = entity.pos.load();
            if (p.x - w.x).hypot(p.z - w.z) < 6.0 && (p.y - w.y).abs() < 20.0 {
                increase_anger(mob, &self.state, player.as_ref(), 35, true);
            }
            if lock(&self.state.disturbance).is_none() {
                set_disturbance_location(
                    mob,
                    &self.state,
                    player.living_entity.entity.block_pos.load(),
                );
            }
        }
    }

    fn should_run_every_tick(&self) -> bool {
        true
    }

    fn controls(&self) -> Controls {
        Controls::MOVE | Controls::LOOK | Controls::JUMP
    }
}

/// Vanilla `GoToTargetLocation(DISTURBANCE_LOCATION, 2, 0.7)` (INVESTIGATE activity).
struct InvestigateGoal {
    state: Shared,
}

impl Goal for InvestigateGoal {
    fn can_start(&mut self, mob: &dyn Mob) -> bool {
        lock(&self.state.disturbance).is_some()
            && mob.get_mob_entity().get_target().is_none()
            && lock(&self.state.roar_target).is_none()
            && !is_digging_or_emerging_pose(mob.get_entity())
    }

    fn should_continue(&mut self, mob: &dyn Mob) -> bool {
        self.can_start(mob)
    }

    fn tick(&mut self, mob: &dyn Mob) {
        let Some(pos) = *lock(&self.state.disturbance) else {
            return;
        };
        let entity = mob.get_entity();
        let center = pos.to_centered_f64();
        let here = entity.pos.load();
        let close = (center.x - here.x).powi(2) + (center.z - here.z).powi(2) < 4.0
            && (center.y - here.y).abs() < 2.0;
        if entity.tick_count.load(Ordering::Relaxed)
            - self.state.last_goal_set_tick.load(Ordering::Relaxed)
            < WALK_START_DELAY
        {
            return;
        }
        let steered = mob.get_mob_entity().steered();
        let mut navigator = steered.navigator();
        if !close && navigator.is_done() {
            navigator.set_progress(NavigatorGoal {
                current_progress: here,
                destination: center,
                speed: f64::from(0.7f32),
                reach: 0,
            });
        }
    }

    fn stop(&mut self, mob: &dyn Mob) {
        mob.get_mob_entity().steered().navigator().stop();
    }

    fn should_run_every_tick(&self) -> bool {
        true
    }

    fn controls(&self) -> Controls {
        Controls::MOVE
    }
}

/// Vanilla `SetRoarTarget(Warden::getEntityAngryAt)` (IDLE / INVESTIGATE / SNIFF activities): an angry warden without
/// attack and roar target picks the top suspect as the roar target.
struct RoarTargetGoal {
    state: Shared,
}

impl Goal for RoarTargetGoal {
    fn can_start(&mut self, mob: &dyn Mob) -> bool {
        if is_digging_or_emerging_pose(mob.get_entity())
            || lock(&self.state.roar_target).is_some()
            || mob.get_mob_entity().get_target().is_some()
        {
            return false;
        }
        if let Some(target) = entity_angry_at(mob, &self.state) {
            *lock(&self.state.roar_target) = Some(target.get_entity().entity_uuid);
            return true;
        }
        false
    }

    fn should_continue(&mut self, _mob: &dyn Mob) -> bool {
        false
    }

    fn should_run_every_tick(&self) -> bool {
        true
    }

    fn controls(&self) -> Controls {
        Controls::empty()
    }
}

/// Vanilla `StopAttackingIfTargetInvalid` of the FIGHT activity: the target is dropped when the warden stopped being
/// angry or cannot target it any more (dead, creative, ...); an invalid target loses its anger and the dig cooldown restarts.
struct KeepTargetGoal {
    state: Shared,
}

impl Goal for KeepTargetGoal {
    fn can_start(&mut self, mob: &dyn Mob) -> bool {
        mob.get_mob_entity().get_target().is_some()
    }

    fn should_continue(&mut self, mob: &dyn Mob) -> bool {
        mob.get_mob_entity().get_target().is_some()
    }

    fn tick(&mut self, mob: &dyn Mob) {
        let Some(target) = mob.get_mob_entity().get_target() else {
            return;
        };
        let level = anger_level(mob, &self.state);
        let targetable = can_target(mob.get_entity(), target.as_ref());
        if !level.is_angry() || !targetable {
            mob.set_mob_target(
                None,
                crate::plugin::api::events::entity::entity_target::TargetReason::ForgotTarget,
            );
            if !targetable {
                lock(&self.state.anger).clear(&target.get_entity().entity_uuid);
            }
            refresh_dig_cooldown(&self.state);
        }
    }

    fn should_run_every_tick(&self) -> bool {
        true
    }

    fn controls(&self) -> Controls {
        Controls::TARGET
    }
}

/// Vanilla `Roar` (ROAR activity): 84 ticks in pose ROARING, the sound after 25, then the roar target becomes the attack target.
struct RoarGoal {
    state: Shared,
    ticks: i32,
    sound_played: bool,
}

impl RoarGoal {
    fn roar_target(&self, mob: &dyn Mob) -> Option<Arc<dyn EntityBase>> {
        let uuid = (*lock(&self.state.roar_target))?;
        resolve_entity(&mob.get_entity().world.load(), uuid)
    }
}

impl Goal for RoarGoal {
    fn can_start(&mut self, mob: &dyn Mob) -> bool {
        lock(&self.state.roar_target).is_some()
            && mob.get_mob_entity().get_target().is_none()
            && !is_digging_or_emerging_pose(mob.get_entity())
    }

    fn start(&mut self, mob: &dyn Mob) {
        self.ticks = 0;
        self.sound_played = false;
        let entity = mob.get_entity();
        mob.get_mob_entity().steered().navigator().stop();
        if let Some(target) = self.roar_target(mob) {
            let t = target.get_entity().pos.load();
            mob.get_mob_entity()
                .look_control
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .look_at_with_range(t.x, target.get_entity().get_eye_pos().y, t.z, 30.0, 30.0);
            entity.set_pose(EntityPose::Roaring);
            increase_anger(mob, &self.state, target.as_ref(), 20, false);
        } else {
            entity.set_pose(EntityPose::Roaring);
        }
    }

    fn should_continue(&mut self, _mob: &dyn Mob) -> bool {
        self.ticks <= ROAR_DURATION
    }

    fn tick(&mut self, mob: &dyn Mob) {
        if !self.sound_played && self.ticks > ROAR_SOUND_DELAY {
            self.sound_played = true;
            let entity = mob.get_entity();
            entity.world.load().play_sound_fine(
                Sound::EntityWardenRoar,
                SoundCategory::Hostile,
                &entity.pos.load(),
                3.0,
                1.0,
            );
        }
        self.ticks += 1;
    }

    fn stop(&mut self, mob: &dyn Mob) {
        let entity = mob.get_entity();
        if entity.pose.load() == EntityPose::Roaring {
            entity.set_pose(EntityPose::Standing);
        }
        if let Some(target) = self.roar_target(mob) {
            set_attack_target(mob, &self.state, target);
        }
        *lock(&self.state.roar_target) = None;
    }

    fn can_stop(&self) -> bool {
        false
    }

    fn should_run_every_tick(&self) -> bool {
        true
    }

    fn controls(&self) -> Controls {
        Controls::MOVE | Controls::LOOK | Controls::JUMP
    }
}

/// Vanilla `SonicBoom` (FIGHT activity): within 15 / 20 blocks of the attack target and off cooldown the warden charges
/// for 34 ticks (entity event 62, charge sound), then damages the target by 10 (sonic boom damage), pushes it and
/// leaves a particle line; the whole behaviour lasts 60 ticks and blocks melee meanwhile.
struct SonicBoomGoal {
    state: Shared,
    ticks: i32,
    fired: bool,
}

impl Goal for SonicBoomGoal {
    fn can_start(&mut self, mob: &dyn Mob) -> bool {
        if self.state.sonic_cooldown.load(Ordering::Relaxed) > 0
            || is_digging_or_emerging_pose(mob.get_entity())
        {
            return false;
        }
        mob.get_mob_entity()
            .get_target()
            .is_some_and(|t| close_than(mob.get_entity(), t.get_entity(), 15.0, 20.0))
    }

    fn start(&mut self, mob: &dyn Mob) {
        self.ticks = 0;
        self.fired = false;
        self.state
            .melee_block
            .store(SONIC_DURATION + 1, Ordering::Relaxed);
        let entity = mob.get_entity();
        let world = entity.world.load();
        world.send_entity_status(
            entity,
            pumpkin_data::entity::EntityStatus::SonicCharge,
            pumpkin_protocol::bedrock::server::ActorEventID::None,
        );
        world.play_sound_fine(
            Sound::EntityWardenSonicCharge,
            SoundCategory::Hostile,
            &entity.pos.load(),
            3.0,
            1.0,
        );
    }

    fn should_continue(&mut self, _mob: &dyn Mob) -> bool {
        self.ticks <= SONIC_DURATION
    }

    fn tick(&mut self, mob: &dyn Mob) {
        let n = self.ticks;
        self.ticks += 1;
        let Some(target) = mob.get_mob_entity().get_target() else {
            return;
        };
        let tpos = target.get_entity().pos.load();
        mob.get_mob_entity()
            .look_control
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .look_at_with_range(tpos.x, tpos.y, tpos.z, 30.0, 30.0);
        if self.fired || n <= SONIC_SOUND_DELAY {
            return;
        }
        self.fired = true;
        let entity = mob.get_entity();
        if !can_target(entity, target.as_ref())
            || !close_than(entity, target.get_entity(), 15.0, 20.0)
        {
            return;
        }
        let world = entity.world.load();
        let pos = entity.pos.load();
        let yaw = f64::from(entity.yaw.load()).to_radians();
        // `EntityAttachment.WARDEN_CHEST` (0, 1.6, 0) rotated by the body yaw
        let chest = Vector3::new(
            pos.x - yaw.sin() * 0.0,
            pos.y + 1.6,
            pos.z + yaw.cos() * 0.0,
        );
        let delta = target.get_entity().get_eye_pos() - chest;
        let dir = delta.normalize();
        let steps = delta.length().floor() as i32 + 7;
        for i in 1..steps {
            let p = chest + dir * f64::from(i);
            world.spawn_particle(
                p,
                Vector3::new(0.0, 0.0, 0.0),
                0.0,
                1,
                pumpkin_data::particle::Particle::SonicBoom,
            );
        }
        world.play_sound_fine(
            Sound::EntityWardenSonicBoom,
            SoundCategory::Hostile,
            &entity.pos.load(),
            3.0,
            1.0,
        );
        let me = world.get_entity_by_id(entity.entity_id);
        let hurt = target.damage_with_context(
            target.as_ref(),
            10.0,
            pumpkin_data::damage::DamageType::SONIC_BOOM,
            None,
            me.as_deref(),
            me.as_deref(),
        );
        if hurt {
            let resist = target.get_living_entity().map_or(0.0, |l| {
                l.get_attribute_value(&pumpkin_data::attributes::Attributes::KNOCKBACK_RESISTANCE)
            });
            let vertical = 0.5 * (1.0 - resist);
            let horizontal = 2.5 * (1.0 - resist);
            target.get_entity().push_by(Vector3::new(
                dir.x * horizontal,
                dir.y * vertical,
                dir.z * horizontal,
            ));
        }
    }

    fn stop(&mut self, _mob: &dyn Mob) {
        self.state
            .sonic_cooldown
            .store(SONIC_COOLDOWN, Ordering::Relaxed);
    }

    fn can_stop(&self) -> bool {
        false
    }

    fn should_run_every_tick(&self) -> bool {
        true
    }

    fn controls(&self) -> Controls {
        Controls::empty()
    }
}

struct EmergeGoal {
    state: Shared,
}

impl Goal for EmergeGoal {
    fn can_start(&mut self, _mob: &dyn Mob) -> bool {
        self.state.emerge_ticks.load(Ordering::Relaxed) > 0
    }

    fn start(&mut self, mob: &dyn Mob) {
        mob.get_mob_entity().steered().navigator().stop();
    }

    fn stop(&mut self, mob: &dyn Mob) {
        let entity = &mob.get_mob_entity().living_entity.entity;
        // with the spawn sniff pending, the sniff goal starts in this same selection and sets STANDING a tick later
        if entity.pose.load() == EntityPose::Emerging
            && !self.state.emerge_sniff.load(Ordering::Relaxed)
        {
            entity.set_pose(EntityPose::Standing);
        }
    }

    fn tick(&mut self, mob: &dyn Mob) {
        // vanilla: the spawn tick's brain tick only switches the activity to EMERGE (`updateActivity` runs after
        // `Brain.tick`), `Emerging` starts with its sound on the warden's second tick and runs `EMERGE_DURATION` ticks
        if self.state.emerge_ticks.fetch_sub(1, Ordering::Relaxed) == EMERGE_DURATION {
            let entity = mob.get_entity();
            entity.world.load().play_sound_fine(
                Sound::EntityWardenEmerge,
                SoundCategory::Hostile,
                &entity.pos.load(),
                5.0,
                1.0,
            );
        }
    }

    fn should_run_every_tick(&self) -> bool {
        true
    }

    fn can_stop(&self) -> bool {
        false
    }

    fn controls(&self) -> Controls {
        Controls::MOVE | Controls::LOOK | Controls::JUMP | Controls::TARGET
    }
}

/// `VibrationSystem.Listener` of the warden (game events of the `warden_can_listen` tag within 16 blocks).
struct WardenVibrationListener<'a>(&'a WardenEntity);

fn is_valid_vibration(event: GameEvent, context: &GameEventContext<'_>) -> bool {
    if !tag::GameEvent::MINECRAFT_WARDEN_CAN_LISTEN
        .names()
        .contains(&event.name())
    {
        return false;
    }
    if let Some(source) = context.source_entity {
        let ignored_while_sneaking = tag::GameEvent::MINECRAFT_IGNORE_VIBRATIONS_SNEAKING
            .names()
            .contains(&event.name());
        if source.is_spectator()
            || (source.is_stepping_carefully() && ignored_while_sneaking)
            || source.dampens_vibrations()
        {
            return false;
        }
    }
    // vanilla `User.isValidVibration` ends with the affected state: wool / carpet placed or broken is not heard
    !crate::world::game_event::affected_state_dampens_vibrations()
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

impl GameEventListener for WardenVibrationListener<'_> {
    fn listener_position(&self) -> Vector3<f64> {
        self.0.get_eye_pos()
    }

    fn listener_radius(&self) -> i32 {
        VIBRATION_LISTENER_RANGE
    }

    fn handle_game_event(
        &self,
        world: &World,
        event: GameEvent,
        context: &GameEventContext<'_>,
        source_position: Vector3<f64>,
    ) -> bool {
        let warden = self.0;
        if lock(&warden.state.vibration).current.is_some() || !is_valid_vibration(event, context) {
            return false;
        }
        let entity = &warden.mob_entity.living_entity.entity;
        // `Warden$VibrationUser.canReceiveVibration`
        if warden.mob_entity.is_no_ai()
            || warden.mob_entity.living_entity.is_dead_or_dying()
            || warden.state.vibration_cooldown.load(Ordering::Relaxed) > 0
            || is_digging_or_emerging_pose(entity)
            || context
                .source_entity
                .is_some_and(|s| s.get_living_entity().is_some() && !can_target(entity, s))
        {
            return false;
        }
        let destination = warden.get_eye_pos();
        if is_occluded(world, source_position, destination) {
            return false;
        }
        let time = world.get_world_age();
        let distance = (source_position - destination).length() as f32;
        let mut data = lock(&warden.state.vibration);
        if data
            .candidate
            .as_ref()
            .is_none_or(|(previous, tick)| *tick == time && distance < previous.distance)
        {
            let projectile_owner = context
                .source_entity
                .and_then(super::super::EntityBase::get_owner_entity)
                .map(|o| o.get_entity().entity_uuid);
            data.candidate = Some((
                VibrationInfo {
                    distance,
                    pos: source_position,
                    source: context.source_entity.map(|s| s.get_entity().entity_uuid),
                    projectile_owner,
                },
                time,
            ));
        }
        true
    }
}

fn vibration_payload(entity_id: i32, eye_offset: f32, delay: i32) -> Option<Vec<u8>> {
    let mut payload = Vec::new();
    VarInt(PositionSourceType::Entity.to_id())
        .encode(&mut payload)
        .ok()?;
    VarInt(entity_id).encode(&mut payload).ok()?;
    payload.extend_from_slice(&eye_offset.to_be_bytes());
    VarInt(delay).encode(&mut payload).ok()?;
    Some(payload)
}

impl WardenEntity {
    #[expect(
        clippy::too_many_lines,
        reason = "one flat sequence that follows vanilla's source"
    )]
    pub fn new(entity: Entity) -> Arc<Self> {
        let mob_entity = MobEntity::new(entity);
        let state: Shared = Arc::new(WardenState {
            anger: Mutex::new(AngerState::new()),
            // vanilla: the `DIG_COOLDOWN` memory is set by `finalizeSpawn` (and `Brain` NBT), a bare `/summon` with NBT has none (B2)
            dig_cooldown: AtomicI32::new(0),
            sniff_cooldown: AtomicI32::new(0),
            sonic_cooldown: AtomicI32::new(0),
            vibration_cooldown: AtomicI32::new(0),
            recent_projectile: AtomicI32::new(0),
            melee_block: Arc::new(AtomicI32::new(0)),
            last_fight_tick: AtomicI32::new(i32::MIN / 2),
            last_goal_set_tick: AtomicI32::new(i32::MIN / 2),
            fight_delay: Arc::new(AtomicI32::new(0)),
            emerge_ticks: AtomicI32::new(0),
            emerge_sniff: AtomicBool::new(false),
            roar_target: Mutex::new(None),
            disturbance: Mutex::new(None),
            disturbance_ttl: AtomicI32::new(0),
            vibration: Mutex::new(VibrationData::default()),
        });
        let warden = Self {
            mob_entity,
            state: state.clone(),
        };
        let mob_arc = Arc::new(warden);
        let mob_weak: Weak<dyn Mob> = {
            let mob_arc: Arc<dyn Mob> = mob_arc.clone();
            Arc::downgrade(&mob_arc)
        };

        {
            let goal_selector = &mob_arc.mob_entity.goals_selector;

            goal_selector.add_goal(
                0,
                Box::new(EmergeGoal {
                    state: state.clone(),
                }),
            );
            goal_selector.add_goal(0, Box::new(SwimGoal::default()));
            goal_selector.add_goal(
                1,
                Box::new(DigGoal {
                    state: state.clone(),
                    ticks: 0,
                }),
            );
            goal_selector.add_goal(
                2,
                Box::new(RoarGoal {
                    state: state.clone(),
                    ticks: 0,
                    sound_played: false,
                }),
            );
            goal_selector.add_goal(
                2,
                Box::new(InvestigateGoal {
                    state: state.clone(),
                }),
            );
            goal_selector.add_goal(
                3,
                Box::new(SniffGoal {
                    state: state.clone(),
                    ticks: 0,
                }),
            );
            goal_selector.add_goal(
                3,
                Box::new(SonicBoomGoal {
                    state: state.clone(),
                    ticks: 0,
                    fired: false,
                }),
            );
            // vanilla `FIGHT` activity: walk to the target at 1.2, `MeleeAttack(18)` (observed cadence 19 ticks), blocked
            // by the sonic boom's `ATTACK_COOLING_DOWN`
            goal_selector.add_goal(
                4,
                Box::new(
                    MeleeAttackGoal::new(f64::from(1.2f32), true)
                        .start_delayed_while(state.fight_delay.clone())
                        .with_attack_interval(19)
                        .without_start_throttle()
                        .blocked_while(state.melee_block.clone())
                        .performing(|mob, target| {
                            if mob.do_hurt_target(target) {
                                mob.on_attack(target);
                            }
                        }),
                ),
            );
            goal_selector.add_goal(5, Box::new(WanderAroundGoal::new(0.5)));
            goal_selector.add_goal(
                6,
                LookAtEntityGoal::with_default(mob_weak.clone(), &EntityType::PLAYER, 8.0),
            );
            goal_selector.add_goal(7, Box::new(RandomLookAroundGoal::default()));

            let target_selector = &mob_arc.mob_entity.target_selector;
            target_selector.add_goal(
                1,
                Box::new(RoarTargetGoal {
                    state: state.clone(),
                }),
            );
            target_selector.add_goal(2, Box::new(KeepTargetGoal { state }));
        };

        mob_arc
    }

    /// Vanilla `Warden.increaseAngerAt(entity, amount, false)` for outside callers (plugins, tests).
    pub fn increase_anger_at(&self, entity: &dyn EntityBase, amount: i32) {
        let uuid = entity.get_entity().entity_uuid;
        lock(&self.state.anger).increase(uuid, amount);
        refresh_dig_cooldown(&self.state);
    }

    fn is_digging_or_emerging(&self) -> bool {
        is_digging_or_emerging_pose(&self.mob_entity.living_entity.entity)
    }

    pub fn emerge(&self) {
        let entity = &self.mob_entity.living_entity.entity;
        entity.set_pose(EntityPose::Emerging);
        self.state
            .dig_cooldown
            .store(DIGGING_COOLDOWN, Ordering::Relaxed);
        // `IS_EMERGING` (expiry 134) is present for 135 brain ticks: the IDLE activity (sniffing) starts on the 136th
        self.state
            .emerge_ticks
            .store(EMERGE_DURATION + 1, Ordering::Relaxed);
        self.state.emerge_sniff.store(true, Ordering::Relaxed);
        entity.world.load().play_sound_fine(
            Sound::EntityWardenAgitated,
            SoundCategory::Hostile,
            &entity.pos.load(),
            5.0,
            1.0,
        );
    }

    pub fn apply_darkness_around(world: &World, position: Vector3<f64>, radius: f64) {
        for player in world.get_nearby_players(position, radius) {
            if !matches!(
                player.gamemode.load(),
                GameMode::Survival | GameMode::Adventure
            ) {
                continue;
            }
            let current = player.living_entity.get_effect(&StatusEffect::DARKNESS);
            if current.is_some_and(|effect| {
                effect.duration < 0 || effect.duration >= DARKNESS_DISPLAY_LIMIT
            }) {
                continue;
            }
            let darkness = Effect {
                effect_type: &StatusEffect::DARKNESS,
                duration: DARKNESS_DURATION,
                amplifier: 0,
                ambient: false,
                show_particles: false,
                show_icon: false,
                blend: true,
            };
            player.send_effect(&darkness);
            player.living_entity.add_effect(darkness);
        }
    }

    /// Vanilla `VibrationSystem.Ticker.tick`: the chosen candidate travels `floor(distance)` ticks, then
    /// `Warden$VibrationUser.onReceiveVibration` runs.
    fn tick_vibration(&self) {
        let world = self.mob_entity.living_entity.entity.world.load_full();
        let mut data = lock(&self.state.vibration);
        if data.current.is_none()
            && data
                .candidate
                .as_ref()
                .is_some_and(|(_, time)| *time < world.get_world_age())
            && let Some((info, _)) = data.candidate.take()
        {
            data.delay = info.distance.floor() as i32;
            if let Some(payload) = vibration_payload(
                self.mob_entity.living_entity.entity.entity_id,
                self.mob_entity.living_entity.entity.get_eye_height() as f32,
                data.delay,
            ) {
                let packet = CParticle::new(
                    false,
                    false,
                    info.pos,
                    Vector3::new(0.0, 0.0, 0.0),
                    0.0,
                    1,
                    VarInt(i32::from(Particle::Vibration.to_id())),
                    &payload,
                );
                for player in world.players.load().iter() {
                    if player.position().squared_distance_to_vec(&info.pos) <= 32.0 * 32.0 {
                        player.try_send_client_packet(&packet);
                    }
                }
            }
            data.current = Some(info);
        }
        if data.current.is_none() {
            return;
        }
        data.delay = (data.delay - 1).max(0);
        if data.delay == 0 {
            let info = data.current.take();
            drop(data);
            if let Some(info) = info {
                self.on_receive_vibration(&world, &info);
            }
        }
    }

    /// Vanilla `Warden$VibrationUser.onReceiveVibration`.
    fn on_receive_vibration(&self, world: &Arc<World>, info: &VibrationInfo) {
        let entity = &self.mob_entity.living_entity.entity;
        if self.mob_entity.living_entity.is_dead_or_dying() {
            return;
        }
        let state = &self.state;
        state
            .vibration_cooldown
            .store(VIBRATION_COOLDOWN, Ordering::Relaxed);
        world.send_entity_status(
            entity,
            pumpkin_data::entity::EntityStatus::TendrilsShiver,
            pumpkin_protocol::bedrock::server::ActorEventID::None,
        );
        world.play_sound_fine(
            Sound::EntityWardenTendrilClicks,
            SoundCategory::Hostile,
            &entity.pos.load(),
            5.0,
            1.0,
        );
        let source = info.source.and_then(|u| resolve_entity(world, u));
        let owner = info.projectile_owner.and_then(|u| resolve_entity(world, u));
        let mut target_pos = BlockPos::floored_v(info.pos);
        let me: &dyn Mob = self;
        if let Some(owner) = owner.as_ref() {
            if close_than(entity, owner.get_entity(), 30.0, f64::MAX) {
                if state.recent_projectile.load(Ordering::Relaxed) > 0 {
                    if can_target(entity, owner.as_ref()) {
                        target_pos = owner.get_entity().block_pos.load();
                    }
                    increase_anger(me, state, owner.as_ref(), 35, true);
                } else {
                    increase_anger(me, state, owner.as_ref(), 10, true);
                }
            }
            state
                .recent_projectile
                .store(RECENT_PROJECTILE_TTL, Ordering::Relaxed);
        } else if let Some(source) = source.as_ref() {
            increase_anger(me, state, source.as_ref(), 35, true);
        }
        if !anger_level(me, state).is_angry() {
            let active = {
                let order = lock(&state.anger).sorted_active();
                order.first().copied()
            };
            let source_uuid = info.source;
            if owner.is_some() || active.is_none() || active == source_uuid {
                set_disturbance_location(me, state, target_pos);
                // vanilla's vibration ticker runs after the brain, ours before the goals: count from the tick before
                state.last_goal_set_tick.fetch_sub(1, Ordering::Relaxed);
            }
        }
    }
}

impl crate::entity::custom_sound::CustomSound for WardenEntity {
    fn death_sound(&self) -> Option<Sound> {
        Some(Sound::EntityWardenDeath)
    }

    fn hurt_sound(&self) -> Option<Sound> {
        Some(Sound::EntityWardenHurt)
    }

    /// Vanilla `Warden.getSoundVolume`.
    fn sound_volume(&self) -> f32 {
        4.0
    }
}

impl Mob for WardenEntity {
    /// Vanilla `Warden.ignoreExplosion`: `isDiggingOrEmerging()`.
    fn mob_ignores_explosion(&self) -> bool {
        self.is_digging_or_emerging()
    }

    fn as_custom_sound(&self) -> Option<&dyn crate::entity::custom_sound::CustomSound> {
        Some(self)
    }

    /// Vanilla `Warden.getAmbientSound`: by anger level, none while digging or emerging.
    fn get_ambient_sound(&self) -> Option<Sound> {
        if self.is_digging_or_emerging() {
            return None;
        }
        Some(anger_level(self, &self.state).ambient_sound())
    }

    /// Vanilla `Warden.doHurtTarget`: attack animation event 4, the impact sound, the dig cooldown, then the damage.
    fn do_hurt_target(&self, target: &dyn EntityBase) -> bool {
        let entity = self.get_entity();
        let world = entity.world.load();
        world.send_entity_status(
            entity,
            pumpkin_data::entity::EntityStatus::StartAttacking,
            pumpkin_protocol::bedrock::server::ActorEventID::StartAttacking,
        );
        world.play_sound_fine(
            Sound::EntityWardenAttackImpact,
            SoundCategory::Hostile,
            &entity.pos.load(),
            10.0,
            self.mob_entity.living_entity.get_pitch(),
        );
        refresh_dig_cooldown(&self.state);
        self.mob_entity.try_attack(entity, target)
    }

    fn for_each_game_event_listener(&self, visit: &mut dyn FnMut(&dyn GameEventListener)) {
        visit(&WardenVibrationListener(self));
    }

    /// Vanilla `Warden.finalizeSpawn`: the `DIG_COOLDOWN` memory (1200 ticks).
    fn finalize_spawn(
        &self,
        world: &Arc<World>,
        _reason: crate::entity::mob::spawn::EntitySpawnReason,
        group_data: Option<crate::entity::mob::spawn::SpawnGroupData>,
    ) -> Option<crate::entity::mob::spawn::SpawnGroupData> {
        self.state
            .dig_cooldown
            .store(DIGGING_COOLDOWN, Ordering::Relaxed);
        self.default_finalize_spawn(world, group_data)
    }

    /// Vanilla `Warden.addAdditionalSaveData`: `anger` (`AngerManagement.codec`: the suspects) and `listener`
    /// (`VibrationSystem.Data.CODEC`: pending vibration `selector` and `event_delay`).
    fn mob_write_nbt(&self, nbt: &mut pumpkin_nbt::compound::NbtCompound) {
        use pumpkin_nbt::{compound::NbtCompound, tag::NbtTag};
        let anger = lock(&self.state.anger);
        if !anger.entries.is_empty() {
            let list: Vec<NbtTag> = anger
                .entries
                .iter()
                .map(|(uuid, entry)| {
                    let mut suspect = NbtCompound::new();
                    suspect.put_uuid("uuid", *uuid);
                    suspect.put_int("anger", entry.anger);
                    NbtTag::Compound(suspect)
                })
                .collect();
            let mut anger_tag = NbtCompound::new();
            anger_tag.put_list("suspects", list);
            nbt.put_compound("anger", anger_tag);
        }
        drop(anger);
        let mut selector = NbtCompound::new();
        selector.put_long("tick", -1);
        let mut listener = NbtCompound::new();
        listener.put_compound("selector", selector);
        listener.put_int("event_delay", 0);
        nbt.put_compound("listener", listener);
    }

    fn mob_read_nbt(&self, nbt: &pumpkin_nbt::compound::NbtCompound) {
        // `Brain.memories."minecraft:dig_cooldown".ttl`
        if let Some(ttl) = nbt
            .get_compound("Brain")
            .and_then(|b| b.get_compound("memories"))
            .and_then(|m| m.get_compound("minecraft:dig_cooldown"))
        {
            let ticks = ttl
                .get_long("ttl")
                .unwrap_or(0)
                .clamp(0, i64::from(i32::MAX)) as i32;
            self.state.dig_cooldown.store(ticks, Ordering::Relaxed);
        }
        if let Some(list) = nbt
            .get_compound("anger")
            .and_then(|anger| anger.get_list("suspects"))
        {
            let mut anger = lock(&self.state.anger);
            anger.entries.clear();
            for tag in list {
                if let Some(c) = tag.extract_compound()
                    && let Some(uuid) = c.get_uuid("uuid")
                {
                    anger.entries.insert(
                        uuid,
                        AngerEntry {
                            anger: c.get_int("anger").unwrap_or(0).clamp(0, MAX_ANGER),
                            // loaded suspects are resolved by uuid at the first conversion (`convertFromUuids`)
                            active: false,
                        },
                    );
                }
            }
        }
    }

    fn selects_goals_every_tick(&self) -> bool {
        true
    }

    /// Vanilla `Warden.dampensVibrations`.
    fn mob_dampens_vibrations(&self) -> bool {
        true
    }

    /// Vanilla `Warden.nextStep`: a step sound every 0.55 of `moveDist`.
    fn mob_next_step(&self) -> f32 {
        self.mob_entity.living_entity.entity.move_dist.load() + 0.55
    }

    fn mob_is_pushable(&self) -> bool {
        let pose = self.mob_entity.living_entity.entity.pose.load();
        pose != EntityPose::Digging
            && pose != EntityPose::Emerging
            && self.mob_entity.living_entity.is_pushable()
    }

    fn mob_play_step_sound(&self, _pos: &BlockPos, _state: &BlockState) {
        self.play_entity_sound(Sound::EntityWardenStep, 10.0, 1.0);
    }

    fn get_mob_entity(&self) -> &MobEntity {
        &self.mob_entity
    }

    /// Vanilla `Warden.hurtServer`: being hurt makes the warden angry at the causing entity (anger 100, no sound), and
    /// a direct hit (or any hit from within 5 blocks) while it has no target makes that entity the attack target at once.
    fn post_damage_with_context(
        &self,
        _damage_type: pumpkin_data::damage::DamageType,
        source: Option<&dyn EntityBase>,
        cause: Option<&dyn EntityBase>,
    ) {
        if self.mob_entity.is_no_ai() || self.is_digging_or_emerging() {
            return;
        }
        let Some(attacker) = cause.or(source) else {
            return;
        };
        let me_id = self.mob_entity.living_entity.entity.entity_id;
        if attacker.get_entity().entity_id == me_id {
            return;
        }
        increase_anger(self, &self.state, attacker, HURT_ANGER, false);
        if self.mob_entity.get_target().is_none() && attacker.get_living_entity().is_some() {
            let direct =
                source.is_none_or(|s| s.get_entity().entity_id == attacker.get_entity().entity_id);
            if direct
                || close_than(
                    &self.mob_entity.living_entity.entity,
                    attacker.get_entity(),
                    5.0,
                    f64::MAX,
                )
            {
                let world = self.mob_entity.living_entity.entity.world.load_full();
                if let Some(arc) = resolve_entity(&world, attacker.get_entity().entity_uuid) {
                    set_attack_target(self, &self.state, arc);
                    self.state
                        .fight_delay
                        .store(HIT_WALK_START_DELAY, Ordering::Relaxed);
                }
            }
        }
    }

    fn mob_tick(&self, _caller: &dyn EntityBase) {
        let state = &self.state;
        let entity = &self.mob_entity.living_entity.entity;
        // vanilla `Warden.tick`: the vibration ticker, and a persistent warden keeps an existing dig cooldown fresh
        self.tick_vibration();
        if self.mob_entity.persistence_required.load(Ordering::Relaxed) {
            refresh_dig_cooldown(state);
        }
        // vanilla memory expiry
        for counter in [
            &state.dig_cooldown,
            &state.sniff_cooldown,
            &state.sonic_cooldown,
            &state.vibration_cooldown,
            &state.recent_projectile,
            &state.melee_block,
            &state.fight_delay,
        ] {
            if counter.load(Ordering::Relaxed) > 0 {
                counter.fetch_sub(1, Ordering::Relaxed);
            }
        }
        if state.disturbance_ttl.load(Ordering::Relaxed) > 0
            && state.disturbance_ttl.fetch_sub(1, Ordering::Relaxed) <= 1
        {
            *lock(&state.disturbance) = None;
        }
        let tick_count = entity.tick_count.load(Ordering::Relaxed);
        if self.mob_entity.get_target().is_some() {
            state.last_fight_tick.store(tick_count, Ordering::Relaxed);
        }
        // `customServerAiStep`: darkness every 120 ticks (offset by the entity id), anger every 20 ticks
        if (tick_count + entity.entity_id) % 120 == 0 && !self.mob_entity.is_no_ai() {
            let world = entity.world.load_full();
            Self::apply_darkness_around(&world, entity.pos.load(), 20.0);
        }
        if tick_count % 20 == 0 {
            let world = entity.world.load_full();
            lock(&state.anger)
                .tick(|uuid| resolve_entity(&world, *uuid).map(|e| can_target(entity, e.as_ref())));
        }
    }

    fn check_spawn_obstruction(&self, world: &World) -> bool {
        let entity = &self.mob_entity.living_entity.entity;
        let bounding_box = entity.bounding_box.load();
        !world.contains_any_liquid(bounding_box)
            && world.get_entities_at_box(&bounding_box).is_empty()
            && world.is_space_empty(bounding_box)
    }
}
