//! Vanilla `GoatAi` with the ramming behaviors `PrepareRamNearestTarget` and `RamTarget`.

use std::sync::Arc;

use pumpkin_data::attributes::Attributes;
use pumpkin_data::damage::DamageType;
use pumpkin_data::effect::StatusEffect;
use pumpkin_data::entity::{EntityStatus, EntityType};
use pumpkin_data::environment_attribute::Activity;
use pumpkin_data::sound::{Sound, SoundCategory};
use pumpkin_data::tag::{self, Taggable};
use pumpkin_protocol::bedrock::server::actor_event::ActorEventID;
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::math::vector3::Vector3;
use rand::RngExt;

use super::GoatEntity;
use crate::entity::EntityBase;
use crate::entity::ai::brain::{
    Brain, BrainProvider, BrainState, BrainTick,
    activity::ActivityData,
    behavior::{
        AnimalMakeLove, AnimalPanic, Behavior, BehaviorControl, CountDownCooldownTicks, DoNothing,
        FollowTemptation, LookAtTargetSink, MoveToTargetSink, Swim, Timed, baby_follow_adult,
        follow_temptation::DEFAULT_CLOSE_ENOUGH_DIST,
        long_jump::{self, LongJumpMidJump, LongJumpToRandomPos},
        random_stroll, run_one, set_entity_look_target_sometimes, set_walk_target_from_look_target,
    },
    memory::{
        MemoryModuleId, MemoryStatus, PackedMemories,
        position_tracker::{EntityTracker, PositionTracker},
        types,
        walk_target::WalkTarget,
    },
    sensing::{SensorType, is_entity_attackable},
};
use crate::entity::ai::pathfinder::pathfinding_context::PathfindingContext;
use crate::entity::combat::knockback_after_resistance;
use crate::entity::mob::Mob;

const SPEED_MULTIPLIER_WHEN_PANICKING: f32 = 2.0;
const SPEED_MULTIPLIER_WHEN_IDLING: f32 = 1.0;
const SPEED_MULTIPLIER_WHEN_TEMPTED: f32 = 1.25;
const SPEED_MULTIPLIER_WHEN_FOLLOWING_ADULT: f32 = 1.25;
const ADULT_FOLLOW_RANGE: (i32, i32) = (5, 16);
const TIME_BETWEEN_LONG_JUMPS: long_jump::TimeBetweenLongJumps = (600, 1200);
const MAX_LONG_JUMP_HEIGHT: i32 = 5;
const MAX_LONG_JUMP_WIDTH: i32 = 5;
const MAX_JUMP_VELOCITY_MULTIPLIER: f32 = 3.571_428_8;
const TIME_BETWEEN_RAMS: (i32, i32) = (600, 6000);
const TIME_BETWEEN_RAMS_SCREAMER: (i32, i32) = (100, 300);
const RAM_PREPARE_TIME: i64 = 20;
const RAM_MIN_DISTANCE: i32 = 4;
const RAM_MAX_DISTANCE: i32 = 7;
const RAM_WALK_SPEED: f32 = 1.25;
const RAM_SPEED: f32 = 3.0;
const ADULT_RAM_KNOCKBACK_FORCE: f64 = 2.5;
const BABY_RAM_KNOCKBACK_FORCE: f64 = 1.0;

pub(super) fn make_brain(goat: &GoatEntity, packed: &PackedMemories) -> Brain {
    BrainProvider {
        memory_types: &[],
        sensor_types: &[
            SensorType::NearestLivingEntities,
            SensorType::NearestPlayers,
            SensorType::NearestAdult,
            SensorType::HurtBy,
            SensorType::FoodTemptations,
        ],
        activities,
    }
    .make_brain(goat, packed)
}

pub(super) fn init_memories(brain: &mut BrainState, goat: &GoatEntity) {
    let mut random = goat.get_random();
    brain.set(
        types::LONG_JUMP_COOLDOWN_TICKS,
        random.random_range(TIME_BETWEEN_LONG_JUMPS.0..=TIME_BETWEEN_LONG_JUMPS.1),
    );
    brain.set(
        types::RAM_COOLDOWN_TICKS,
        random.random_range(TIME_BETWEEN_RAMS.0..=TIME_BETWEEN_RAMS.1),
    );
}

pub(super) fn update_activity(brain: &mut BrainState) {
    brain.set_active_activity_to_first_valid(&[Activity::Ram, Activity::LongJump, Activity::Idle]);
}

fn activities(_mob: &dyn Mob) -> Vec<ActivityData> {
    vec![
        core_activity(),
        idle_activity(),
        long_jump_activity(),
        ram_activity(),
    ]
}

fn core_activity() -> ActivityData {
    ActivityData::with_priority_start(
        Activity::Core,
        0,
        vec![
            Box::new(Timed::new(Swim::new(0.8))),
            Box::new(Timed::new(AnimalPanic::new(
                SPEED_MULTIPLIER_WHEN_PANICKING,
            ))),
            Box::new(Timed::new(LookAtTargetSink::new(45, 90))),
            Box::new(Timed::new(MoveToTargetSink::default())),
            Box::new(CountDownCooldownTicks::new(
                types::TEMPTATION_COOLDOWN_TICKS,
            )),
            Box::new(CountDownCooldownTicks::new(types::LONG_JUMP_COOLDOWN_TICKS)),
            Box::new(CountDownCooldownTicks::new(types::RAM_COOLDOWN_TICKS)),
        ],
    )
}

fn idle_activity() -> ActivityData {
    let look_at_player: Box<dyn BehaviorControl> = Box::new(
        set_entity_look_target_sometimes::create_matching(Some(&EntityType::PLAYER), 6.0, 30, 60),
    );
    ActivityData::with_pairs_and_conditions(
        Activity::Idle,
        vec![
            (0, look_at_player),
            (
                0,
                Box::new(Timed::new(AnimalMakeLove::new(&EntityType::GOAT))),
            ),
            (
                1,
                Box::new(Timed::new(FollowTemptation::new(
                    |_| SPEED_MULTIPLIER_WHEN_TEMPTED,
                    |_| DEFAULT_CLOSE_ENOUGH_DIST,
                ))),
            ),
            (
                2,
                Box::new(baby_follow_adult::create(
                    ADULT_FOLLOW_RANGE.0,
                    ADULT_FOLLOW_RANGE.1,
                    SPEED_MULTIPLIER_WHEN_FOLLOWING_ADULT,
                )),
            ),
            (
                3,
                Box::new(run_one(vec![
                    (
                        Box::new(random_stroll::stroll(SPEED_MULTIPLIER_WHEN_IDLING)),
                        2,
                    ),
                    (
                        Box::new(set_walk_target_from_look_target::create(
                            SPEED_MULTIPLIER_WHEN_IDLING,
                            3,
                        )),
                        2,
                    ),
                    (Box::new(DoNothing::new(30, 60)), 1),
                ])),
            ),
        ],
        vec![
            (types::RAM_COOLDOWN_TICKS.id(), MemoryStatus::ValuePresent),
            (
                types::LONG_JUMP_COOLDOWN_TICKS.id(),
                MemoryStatus::ValuePresent,
            ),
        ],
    )
}

fn long_jump_activity() -> ActivityData {
    ActivityData::with_pairs_and_conditions(
        Activity::LongJump,
        vec![
            (
                0,
                Box::new(Timed::new(LongJumpMidJump::new(
                    TIME_BETWEEN_LONG_JUMPS,
                    Sound::EntityGoatStep,
                ))),
            ),
            (
                1,
                Box::new(Timed::new(LongJumpToRandomPos::new(
                    TIME_BETWEEN_LONG_JUMPS,
                    MAX_LONG_JUMP_HEIGHT,
                    MAX_LONG_JUMP_WIDTH,
                    MAX_JUMP_VELOCITY_MULTIPLIER,
                    Sound::EntityGoatLongJump,
                    long_jump::default_acceptable_landing_spot,
                    None,
                ))),
            ),
        ],
        vec![
            (types::TEMPTING_PLAYER.id(), MemoryStatus::ValueAbsent),
            (types::BREED_TARGET.id(), MemoryStatus::ValueAbsent),
            (types::WALK_TARGET.id(), MemoryStatus::ValueAbsent),
            (
                types::LONG_JUMP_COOLDOWN_TICKS.id(),
                MemoryStatus::ValueAbsent,
            ),
        ],
    )
}

fn ram_activity() -> ActivityData {
    ActivityData::with_pairs_and_conditions(
        Activity::Ram,
        vec![
            (0, Box::new(Timed::new(RamTarget::default()))),
            (1, Box::new(Timed::new(PrepareRam::default()))),
        ],
        vec![
            (types::TEMPTING_PLAYER.id(), MemoryStatus::ValueAbsent),
            (types::BREED_TARGET.id(), MemoryStatus::ValueAbsent),
            (types::RAM_COOLDOWN_TICKS.id(), MemoryStatus::ValueAbsent),
        ],
    )
}

fn is_screaming(mob: &dyn Mob) -> bool {
    mob.cast_any()
        .downcast_ref::<GoatEntity>()
        .is_some_and(GoatEntity::is_screaming)
}

fn ram_cooldown_range(mob: &dyn Mob) -> (i32, i32) {
    if is_screaming(mob) {
        TIME_BETWEEN_RAMS_SCREAMER
    } else {
        TIME_BETWEEN_RAMS
    }
}

fn play_goat_sound(tick: &BrainTick<'_>, normal: Sound, screaming: Sound, pitch: f32) {
    let sound = if is_screaming(tick.mob) {
        screaming
    } else {
        normal
    };
    tick.world.play_sound_fine(
        sound,
        SoundCategory::Neutral,
        &tick.mob.get_entity().pos.load(),
        1.0,
        pitch,
    );
}

fn send_ram_event(tick: &BrainTick<'_>, status: EntityStatus) {
    tick.world
        .send_entity_status(tick.mob.get_entity(), status, ActorEventID::None);
}

/// Vanilla `GoatAi.RAM_TARGET_CONDITIONS`.
fn is_ram_target(tick: &BrainTick<'_>, target: &dyn EntityBase) -> bool {
    let entity = target.get_entity();
    if entity.entity_type == &EntityType::GOAT || target.get_living_entity().is_none() {
        return false;
    }
    if entity.entity_type == &EntityType::ARMOR_STAND
        && !tick.world.level_info.load().game_rules.mob_griefing
    {
        return false;
    }
    is_entity_attackable(&tick.visibility(), target)
}

fn is_walkable(tick: &BrainTick<'_>, pos: BlockPos) -> bool {
    if !tick.mob.is_stable_destination(tick.world, &pos) {
        return false;
    }
    let mut context =
        PathfindingContext::new(tick.mob.get_entity().block_pos.load().0, tick.world.clone());
    let path_type = context.get_land_node_type(pos.0);
    tick.mob
        .get_mob_entity()
        .steered()
        .navigator()
        .get_pathfinding_malus(path_type)
        == 0.0
}

/// Vanilla `PrepareRamNearestTarget.calculateRammingStartPosition`: the closest reachable end of
/// the walkable runs leading away from the target along the four directions.
fn ramming_start_position(tick: &BrainTick<'_>, target: BlockPos) -> Option<BlockPos> {
    if !is_walkable(tick, target) {
        return None;
    }
    let mut candidates = Vec::new();
    for (dx, dz) in [(0, -1), (1, 0), (0, 1), (-1, 0)] {
        let mut length = 0;
        while length < RAM_MAX_DISTANCE {
            let next = BlockPos::new(
                target.0.x + dx * (length + 1),
                target.0.y,
                target.0.z + dz * (length + 1),
            );
            if !is_walkable(tick, next) {
                break;
            }
            length += 1;
        }
        if length >= RAM_MIN_DISTANCE {
            candidates.push(BlockPos::new(
                target.0.x + dx * length,
                target.0.y,
                target.0.z + dz * length,
            ));
        }
    }
    let origin = tick.mob.get_entity().block_pos.load();
    let distance = |pos: &BlockPos| {
        let (x, y, z) = (
            pos.0.x - origin.0.x,
            pos.0.y - origin.0.y,
            pos.0.z - origin.0.z,
        );
        x * x + y * y + z * z
    };
    candidates.sort_by_key(distance);
    let living = &tick.mob.get_mob_entity().living_entity;
    candidates.into_iter().find(|pos| {
        tick.mob
            .get_mob_entity()
            .steered()
            .navigator()
            .create_path(living, pos.0.to_f64(), 0)
            .is_some_and(|path| path.can_reach())
    })
}

struct RamCandidate {
    start: BlockPos,
    target_pos: BlockPos,
    target: Arc<dyn EntityBase>,
}

/// Vanilla `PrepareRamNearestTarget`: walk to a spot in line with a target, lower the head, aim.
#[derive(Default)]
struct PrepareRam {
    candidate: Option<RamCandidate>,
    reached_at: Option<i64>,
}

impl PrepareRam {
    fn choose_position(&mut self, tick: &BrainTick<'_>, target: Arc<dyn EntityBase>) {
        self.reached_at = None;
        let target_pos = target.get_entity().block_pos.load();
        self.candidate = ramming_start_position(tick, target_pos).map(|start| RamCandidate {
            start,
            target_pos,
            target,
        });
    }
}

impl Behavior for PrepareRam {
    fn entry_conditions(&self) -> &[(MemoryModuleId, MemoryStatus)] {
        const CONDITIONS: [(MemoryModuleId, MemoryStatus); 4] = [
            (types::LOOK_TARGET.id(), MemoryStatus::Registered),
            (types::RAM_COOLDOWN_TICKS.id(), MemoryStatus::ValueAbsent),
            (
                types::NEAREST_VISIBLE_LIVING_ENTITIES.id(),
                MemoryStatus::ValuePresent,
            ),
            (types::RAM_TARGET.id(), MemoryStatus::ValueAbsent),
        ];
        &CONDITIONS
    }

    fn min_duration(&self) -> i32 {
        160
    }

    fn max_duration(&self) -> i32 {
        160
    }

    fn start(&mut self, tick: &mut BrainTick<'_>) {
        self.candidate = None;
        self.reached_at = None;
        let view: &BrainTick<'_> = tick;
        let target = view
            .state
            .get(types::NEAREST_VISIBLE_LIVING_ENTITIES)
            .and_then(|visible| {
                visible.find_closest(&view.visibility(), |target| {
                    is_ram_target(view, target.as_ref())
                })
            });
        if let Some(target) = target {
            self.choose_position(tick, target);
        }
    }

    fn stop(&mut self, tick: &mut BrainTick<'_>) {
        if !tick.state.has_memory_value(types::RAM_TARGET.id()) {
            send_ram_event(tick, EntityStatus::EndRam);
            let cooldown = ram_cooldown_range(tick.mob).0;
            tick.state.set(types::RAM_COOLDOWN_TICKS, cooldown);
        }
        self.candidate = None;
    }

    fn can_still_use(&mut self, _tick: &mut BrainTick<'_>) -> bool {
        self.candidate
            .as_ref()
            .is_some_and(|candidate| candidate.target.get_entity().is_alive())
    }

    fn tick(&mut self, tick: &mut BrainTick<'_>) {
        let Some(candidate) = self.candidate.as_ref() else {
            return;
        };
        let (start, target_pos, target) = (
            candidate.start,
            candidate.target_pos,
            candidate.target.clone(),
        );
        tick.state.set(
            types::WALK_TARGET,
            WalkTarget::from_block_pos(start, RAM_WALK_SPEED, 0),
        );
        tick.state.set(
            types::LOOK_TARGET,
            Arc::new(EntityTracker::new(target.clone(), true)) as Arc<dyn PositionTracker>,
        );
        if target.get_entity().block_pos.load() != target_pos {
            send_ram_event(tick, EntityStatus::EndRam);
            tick.mob.get_mob_entity().steered().navigator().stop();
            self.choose_position(tick, target);
            return;
        }
        let position = tick.mob.get_entity().block_pos.load();
        if position != start {
            return;
        }
        send_ram_event(tick, EntityStatus::StartRam);
        let reached_at = *self.reached_at.get_or_insert(tick.time);
        if tick.time - reached_at >= RAM_PREPARE_TIME {
            // The far edge of the target's block, seen from the start position.
            let mut edge = target_pos.0.to_f64();
            edge.x += 0.5 + 0.5 * f64::from((target_pos.0.x - position.0.x).signum());
            edge.z += 0.5 + 0.5 * f64::from((target_pos.0.z - position.0.z).signum());
            tick.state.set(types::RAM_TARGET, edge);
            let mut random = tick.mob.get_random();
            let pitch = (random.random::<f32>() - random.random::<f32>()) * 0.2 + 1.0;
            play_goat_sound(
                tick,
                Sound::EntityGoatPrepareRam,
                Sound::EntityGoatScreamingPrepareRam,
                pitch,
            );
            self.candidate = None;
        }
    }

    fn debug_name(&self) -> &'static str {
        "PrepareRamNearestTarget"
    }
}

/// Vanilla `RamTarget`: charge the aimed spot, hitting the first target in the way or a hard block.
#[derive(Default)]
struct RamTarget {
    direction: Vector3<f64>,
}

impl RamTarget {
    fn finish(tick: &mut BrainTick<'_>) {
        send_ram_event(tick, EntityStatus::EndRam);
        let range = ram_cooldown_range(tick.mob);
        let cooldown = tick.mob.get_random().random_range(range.0..=range.1);
        tick.state.set(types::RAM_COOLDOWN_TICKS, cooldown);
        tick.state.erase(types::RAM_TARGET.id());
    }

    #[expect(
        clippy::needless_pass_by_ref_mut,
        reason = "the signature matches its siblings"
    )]
    fn hit(&self, tick: &mut BrainTick<'_>, victim: &dyn EntityBase) {
        let goat: &dyn EntityBase = tick.mob;
        let living = &tick.mob.get_mob_entity().living_entity;
        let damage = living.get_attribute_value(&Attributes::ATTACK_DAMAGE) as f32;
        let blocked = victim
            .get_living_entity()
            .is_some_and(crate::entity::living::LivingEntity::is_blocking);
        if victim.damage_with_context(
            victim,
            damage,
            DamageType::MOB_ATTACK_NO_AGGRO,
            None,
            Some(goat),
            Some(goat),
        ) && let Some(victim_living) = victim.get_living_entity()
        {
            victim_living.do_post_attack_thorns(victim, goat);
        }
        let level = |effect: &'static StatusEffect| {
            living
                .get_effect(effect)
                .map_or(0.0, |effect| f32::from(effect.amplifier) + 1.0)
        };
        let effect_bonus = 0.25 * (level(&StatusEffect::SPEED) - level(&StatusEffect::SLOWNESS));
        let speed = (living.get_speed() * 1.65).clamp(0.2, 3.0) + effect_bonus;
        let block_factor = if blocked { 0.5 } else { 1.0 };
        let force = if living.is_baby() {
            BABY_RAM_KNOCKBACK_FORCE
        } else {
            ADULT_RAM_KNOCKBACK_FORCE
        };
        if let Some(victim_living) = victim.get_living_entity() {
            let resistance = victim_living.get_attribute_value(&Attributes::KNOCKBACK_RESISTANCE);
            victim.get_entity().apply_knockback(
                knockback_after_resistance(f64::from(block_factor * speed) * force, resistance),
                self.direction.x,
                self.direction.z,
                Some(tick.mob.get_entity()),
            );
        }
    }

    /// Whether the block ahead of the charging goat snaps a horn off.
    fn rammed_horn_breaking_block(tick: &BrainTick<'_>) -> bool {
        let entity = tick.mob.get_entity();
        let velocity = entity.velocity.load();
        let horizontal = Vector3::new(velocity.x, 0.0, velocity.z);
        let ahead = if horizontal.length() > 1.0E-4 {
            horizontal.normalize()
        } else {
            Vector3::new(0.0, 0.0, 0.0)
        };
        let pos = BlockPos::floored_v(entity.pos.load() + ahead);
        let snaps = &tag::Block::MINECRAFT_SNAPS_GOAT_HORN;
        tick.world.get_block(&pos).has_tag(snaps) || tick.world.get_block(&pos.up()).has_tag(snaps)
    }
}

impl Behavior for RamTarget {
    fn entry_conditions(&self) -> &[(MemoryModuleId, MemoryStatus)] {
        const CONDITIONS: [(MemoryModuleId, MemoryStatus); 2] = [
            (types::RAM_COOLDOWN_TICKS.id(), MemoryStatus::ValueAbsent),
            (types::RAM_TARGET.id(), MemoryStatus::ValuePresent),
        ];
        &CONDITIONS
    }

    fn min_duration(&self) -> i32 {
        200
    }

    fn max_duration(&self) -> i32 {
        200
    }

    fn can_still_use(&mut self, tick: &mut BrainTick<'_>) -> bool {
        tick.state.has_memory_value(types::RAM_TARGET.id())
    }

    fn start(&mut self, tick: &mut BrainTick<'_>) {
        let Some(target) = tick.state.get(types::RAM_TARGET).copied() else {
            return;
        };
        let position = tick.mob.get_entity().block_pos.load();
        let direction = Vector3::new(
            f64::from(position.0.x) - target.x,
            0.0,
            f64::from(position.0.z) - target.z,
        );
        self.direction = if direction.length() > 1.0E-4 {
            direction.normalize()
        } else {
            Vector3::new(0.0, 0.0, 0.0)
        };
        tick.state.set(
            types::WALK_TARGET,
            WalkTarget::from_vec(target, RAM_SPEED, 0),
        );
    }

    fn tick(&mut self, tick: &mut BrainTick<'_>) {
        let own_id = tick.mob.get_entity().entity_id;
        let bounding_box = tick.mob.get_entity().bounding_box.load();
        let view: &BrainTick<'_> = tick;
        let victim = view
            .world
            .get_all_at_box(&bounding_box)
            .into_iter()
            .find(|other| {
                other.get_entity().entity_id != own_id && is_ram_target(view, other.as_ref())
            });
        if let Some(victim) = victim {
            self.hit(tick, victim.as_ref());
            Self::finish(tick);
            play_goat_sound(
                tick,
                Sound::EntityGoatRamImpact,
                Sound::EntityGoatScreamingRamImpact,
                1.0,
            );
        } else if Self::rammed_horn_breaking_block(tick) {
            play_goat_sound(
                tick,
                Sound::EntityGoatRamImpact,
                Sound::EntityGoatScreamingRamImpact,
                1.0,
            );
            let dropped = tick
                .mob
                .cast_any()
                .downcast_ref::<GoatEntity>()
                .is_some_and(GoatEntity::drop_horn);
            if dropped {
                play_goat_sound(
                    tick,
                    Sound::EntityGoatHornBreak,
                    Sound::EntityGoatHornBreak,
                    1.0,
                );
            }
            Self::finish(tick);
        } else {
            let arrived = match (
                tick.state.get(types::WALK_TARGET),
                tick.state.get(types::RAM_TARGET),
            ) {
                (Some(walk), Some(ram)) => {
                    walk.target()
                        .current_position()
                        .squared_distance_to_vec(ram)
                        < 0.25 * 0.25
                }
                _ => true,
            };
            if arrived {
                Self::finish(tick);
            }
        }
    }

    fn debug_name(&self) -> &'static str {
        "RamTarget"
    }
}
