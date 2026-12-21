//! The breeze brain (vanilla `BreezeAi`, `Shoot`, `LongJump`, `ShootWhenStuck`, `Slide`, `BreezeUtil`).
//!
//! The FIGHT activity only holds while the brain has an attack target and no walk target, so a
//! slide (walk target set by `Slide`) drops the breeze into IDLE, whose `SlideToTargetSink` walks
//! it there and plays the slide pose; afterwards `BREEZE_SHOOT` lets `Shoot` fire.

use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;

use pumpkin_data::attributes::Attributes;
use pumpkin_data::effect::StatusEffect;
use pumpkin_data::entity::{EntityPose, EntityType};
use pumpkin_data::environment_attribute::Activity;
use pumpkin_data::sound::{Sound, SoundCategory};
use pumpkin_data::tag::{self, Taggable};
use pumpkin_data::{Block, BlockState};
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::math::vector3::Vector3;
use rand::RngExt;
use rand::seq::SliceRandom;

use super::Mob;
use super::breeze::BreezeEntity;
use crate::entity::EntityBase;
use crate::entity::ai::brain::{
    Brain, BrainProvider, BrainState, BrainTick,
    activity::ActivityData,
    behavior::{
        Behavior, DoNothing, LookAtTargetSink, MoveToTargetSink, Swim, Timed,
        long_jump::calculate_jump_vector_for_angle, random_stroll, run_one, start_attacking,
        stop_attacking_if_target_invalid,
    },
    memory::{MemoryModuleId, MemoryStatus, PackedMemories, types, walk_target::WalkTarget},
    sensing::SensorType,
};
use crate::entity::projectile::ThrownItemEntity;
use crate::entity::projectile::wind_charge::{WIND_CHARGE_GRAVITY, WindChargeEntity};

const SPEED_MULTIPLIER_WHEN_SLIDING: f32 = 0.6;
const JUMP_CIRCLE_INNER_RADIUS: f64 = 4.0;
const JUMP_CIRCLE_MIDDLE_RADIUS: f64 = 8.0;
const JUMP_CIRCLE_Y: f64 = 10.0;
/// `Math.round(15.0F)`, `Math.round(4.0F)`, `Math.round(10.0F)`.
const SHOOT_INITIAL_DELAY_TICKS: i64 = 15;
const SHOOT_RECOVER_DELAY_TICKS: i64 = 4;
const SHOOT_COOLDOWN_TICKS: i64 = 10;
const INHALING_DURATION_TICKS: i64 = 10;
const JUMP_COOLDOWN_TICKS: i64 = 10;
const JUMP_COOLDOWN_WHEN_HURT_TICKS: i64 = 2;
const REQUIRED_AIR_BLOCKS_ABOVE: i32 = 4;
const MAX_JUMP_VELOCITY_MULTIPLIER: f32 = 0.058_333_334;
const ALLOWED_ANGLES: [i32; 5] = [40, 55, 60, 75, 80];
const MAX_LINE_OF_SIGHT_TEST_RANGE: f64 = 50.0;

pub(super) fn make_brain(breeze: &BreezeEntity, packed: &PackedMemories) -> Brain {
    let mut brain = BrainProvider {
        memory_types: &[],
        sensor_types: &[
            SensorType::NearestLivingEntities,
            SensorType::HurtBy,
            SensorType::NearestPlayers,
            SensorType::BreezeAttackEntity,
        ],
        activities,
    }
    .make_brain(breeze, packed);
    brain.set_default_activity(Activity::Fight);
    brain.use_default_activity();
    brain
}

pub(super) fn update_activity(brain: &mut BrainState) {
    brain.set_active_activity_to_first_valid(&[Activity::Fight, Activity::Idle]);
}

fn activities(_mob: &dyn Mob) -> Vec<ActivityData> {
    vec![core_activity(), idle_activity(), fight_activity()]
}

fn core_activity() -> ActivityData {
    ActivityData::with_priority_start(
        Activity::Core,
        0,
        vec![
            Box::new(Timed::new(Swim::new(0.8))),
            Box::new(Timed::new(LookAtTargetSink::new(45, 90))),
        ],
    )
}

fn idle_activity() -> ActivityData {
    ActivityData::with_pairs(
        Activity::Idle,
        vec![
            (
                0,
                Box::new(start_attacking::create(
                    |_| true,
                    |tick| tick.state.get(types::NEAREST_ATTACKABLE).cloned(),
                )),
            ),
            (
                1,
                Box::new(start_attacking::create(
                    |_| true,
                    |tick| {
                        tick.state
                            .get(types::HURT_BY)
                            .and_then(|hurt| hurt.attacker.clone())
                            .filter(|attacker| attacker.get_living_entity().is_some())
                    },
                )),
            ),
            (2, Box::new(Timed::new(SlideToTargetSink::new(20, 40)))),
            (
                3,
                Box::new(run_one(vec![
                    (Box::new(DoNothing::new(20, 100)), 1),
                    (
                        Box::new(random_stroll::stroll(SPEED_MULTIPLIER_WHEN_SLIDING)),
                        2,
                    ),
                ])),
            ),
        ],
    )
}

fn fight_activity() -> ActivityData {
    // Vanilla stops attacking when the target was not attackable for 100 ticks
    // (`Sensor.wasEntityAttackableLastNTicks`); the generic validity check is used here.
    ActivityData::with_pairs_and_conditions(
        Activity::Fight,
        vec![
            (0, Box::new(stop_attacking_if_target_invalid::create())),
            (1, Box::new(Timed::new(Shoot))),
            (2, Box::new(Timed::new(LongJump))),
            (3, Box::new(Timed::new(ShootWhenStuck))),
            (4, Box::new(Timed::new(Slide))),
        ],
        vec![
            (types::ATTACK_TARGET.id(), MemoryStatus::ValuePresent),
            (types::WALK_TARGET.id(), MemoryStatus::ValueAbsent),
        ],
    )
}

fn pose(tick: &BrainTick<'_>) -> EntityPose {
    tick.mob.get_entity().pose.load()
}

fn set_pose(tick: &BrainTick<'_>, pose: EntityPose) {
    tick.mob.get_entity().set_pose(pose);
}

/// `Breeze.getFiringYPosition`: feet + height / 2 + 0.3 (as a float constant).
fn firing_y(tick: &BrainTick<'_>) -> f64 {
    let entity = tick.mob.get_entity();
    entity.pos.load().y + f64::from(entity.entity_dimension.load().height / 2.0) + f64::from(0.3f32)
}

/// `Entity.lookAt(EYES, pos)`.
#[expect(clippy::imprecise_flops, reason = "the rounding must match vanilla's")]
fn look_at_from_eyes(tick: &BrainTick<'_>, target: Vector3<f64>) {
    let entity = tick.mob.get_entity();
    let delta = target - entity.get_eye_pos();
    let root = (delta.x * delta.x + delta.z * delta.z).sqrt();
    let pitch = pumpkin_util::math::wrap_degrees(
        (-(pumpkin_util::math::atan2(delta.y, root) * 57.295_776_367_187_5)) as f32,
    );
    let yaw = pumpkin_util::math::wrap_degrees(
        (pumpkin_util::math::atan2(delta.z, delta.x) * 57.295_776_367_187_5) as f32 - 90.0,
    );
    entity.pitch.store(pitch);
    entity.yaw.store(yaw);
}

fn attack_target(tick: &BrainTick<'_>) -> Option<Arc<dyn EntityBase>> {
    tick.state.get(types::ATTACK_TARGET).cloned()
}

fn within_inner_circle_range(tick: &BrainTick<'_>, pos: Vector3<f64>) -> bool {
    // `Vec3.closerThan(pos, 4.0, 10.0)` from the centre of the breeze's block.
    let block = tick.mob.get_entity().block_pos.load();
    let centre = Vector3::new(
        f64::from(block.0.x) + 0.5,
        f64::from(block.0.y) + 0.5,
        f64::from(block.0.z) + 0.5,
    );
    let (dx, dy, dz) = (centre.x - pos.x, centre.y - pos.y, centre.z - pos.z);
    dx * dx + dz * dz < JUMP_CIRCLE_INNER_RADIUS * JUMP_CIRCLE_INNER_RADIUS
        && dy.abs() < JUMP_CIRCLE_Y
}

fn gaussian(tick: &BrainTick<'_>) -> f64 {
    // Box-Muller, standing in for `RandomSource.nextGaussian` (random outcomes are D1).
    let mut rng = tick.mob.get_random();
    let u1: f64 = 1.0 - rng.random::<f64>();
    let u2: f64 = rng.random::<f64>();
    (-2.0 * u1.ln()).sqrt() * (std::f64::consts::TAU * u2).cos()
}

/// `BreezeUtil.randomPointBehindTarget`.
fn random_point_behind_target(tick: &BrainTick<'_>, target: &dyn EntityBase) -> Vector3<f64> {
    let entity = target.get_entity();
    let angle = entity.head_yaw.load() + 180.0 + (gaussian(tick) as f32) * 90.0 / 2.0;
    let distance = 4.0 + tick.mob.get_random().random::<f32>() * (8.0 - 4.0);
    let direction = Vector3::from_yaw_pitch(angle, 0.0) * f64::from(distance);
    entity.pos.load() + direction
}

/// `Slide.randomPointInMiddleCircle`.
fn random_point_in_middle_circle(tick: &BrainTick<'_>, target: &dyn EntityBase) -> Vector3<f64> {
    let breeze_pos = tick.mob.get_entity().pos.load();
    let to_target = target.get_entity().pos.load() - breeze_pos;
    let alpha: f64 = tick.mob.get_random().random();
    let distance = to_target.length()
        - (JUMP_CIRCLE_MIDDLE_RADIUS
            + alpha * (JUMP_CIRCLE_INNER_RADIUS - JUMP_CIRCLE_MIDDLE_RADIUS));
    breeze_pos + to_target.normalize() * distance
}

fn max_line_of_sight_range(tick: &BrainTick<'_>) -> f64 {
    MAX_LINE_OF_SIGHT_TEST_RANGE.max(
        tick.mob
            .get_mob_entity()
            .living_entity
            .get_attribute_value(&Attributes::FOLLOW_RANGE),
    )
}

/// `BreezeUtil.hasLineOfSight`: from the breeze's feet, `COLLIDER` clip without fluids.
fn has_line_of_sight(tick: &BrainTick<'_>, pos: Vector3<f64>) -> bool {
    let origin = tick.mob.get_entity().pos.load();
    let distance = pos.squared_distance_to_vec(&origin).sqrt();
    if distance > max_line_of_sight_range(tick) {
        return false;
    }
    tick.world
        .clip(&pumpkin_world::clip::ClipContext::new(
            origin,
            pos,
            pumpkin_world::clip::ClipBlock::Collider,
            pumpkin_world::clip::ClipFluid::None,
        ))
        .is_miss
}

fn at_center_of(pos: &BlockPos) -> Vector3<f64> {
    Vector3::new(
        f64::from(pos.0.x) + 0.5,
        f64::from(pos.0.y) + 0.5,
        f64::from(pos.0.z) + 0.5,
    )
}

fn at_bottom_center_of(pos: &BlockPos) -> Vector3<f64> {
    Vector3::new(
        f64::from(pos.0.x) + 0.5,
        f64::from(pos.0.y),
        f64::from(pos.0.z) + 0.5,
    )
}

const fn containing(pos: Vector3<f64>) -> BlockPos {
    BlockPos::new(
        pos.x.floor() as i32,
        pos.y.floor() as i32,
        pos.z.floor() as i32,
    )
}

/// `SlideToTargetSink`: a `MoveToTargetSink` that adds the slide sound, pose and `BREEZE_SHOOT`.
pub struct SlideToTargetSink {
    inner: MoveToTargetSink,
}

impl SlideToTargetSink {
    #[must_use]
    pub const fn new(min_timeout: i32, max_timeout: i32) -> Self {
        Self {
            inner: MoveToTargetSink::new(min_timeout, max_timeout),
        }
    }
}

impl Behavior for SlideToTargetSink {
    fn entry_conditions(&self) -> &[(MemoryModuleId, MemoryStatus)] {
        self.inner.entry_conditions()
    }

    fn min_duration(&self) -> i32 {
        self.inner.min_duration()
    }

    fn max_duration(&self) -> i32 {
        self.inner.max_duration()
    }

    fn check_extra_start_conditions(&mut self, tick: &mut BrainTick<'_>) -> bool {
        self.inner.check_extra_start_conditions(tick)
    }

    fn can_still_use(&mut self, tick: &mut BrainTick<'_>) -> bool {
        self.inner.can_still_use(tick)
    }

    fn start(&mut self, tick: &mut BrainTick<'_>) {
        self.inner.start(tick);
        let entity = tick.mob.get_entity();
        tick.world.play_sound_fine(
            Sound::EntityBreezeSlide,
            SoundCategory::Hostile,
            &entity.pos.load(),
            1.0,
            1.0,
        );
        set_pose(tick, EntityPose::Sliding);
    }

    fn tick(&mut self, tick: &mut BrainTick<'_>) {
        self.inner.tick(tick);
    }

    fn stop(&mut self, tick: &mut BrainTick<'_>) {
        self.inner.stop(tick);
        set_pose(tick, EntityPose::Standing);
        if tick.state.has_memory_value(types::ATTACK_TARGET.id()) {
            tick.state.set_with_expiry(types::BREEZE_SHOOT, (), 60);
        }
    }

    fn debug_name(&self) -> &'static str {
        "SlideToTargetSink"
    }
}

/// Vanilla `Shoot`: charge for 15 ticks, then fire a breeze wind charge.
pub struct Shoot;

const SHOOT_CONDITIONS: [(MemoryModuleId, MemoryStatus); 7] = [
    (types::ATTACK_TARGET.id(), MemoryStatus::ValuePresent),
    (types::BREEZE_SHOOT_COOLDOWN.id(), MemoryStatus::ValueAbsent),
    (types::BREEZE_SHOOT_CHARGING.id(), MemoryStatus::ValueAbsent),
    (
        types::BREEZE_SHOOT_RECOVERING.id(),
        MemoryStatus::ValueAbsent,
    ),
    (types::BREEZE_SHOOT.id(), MemoryStatus::ValuePresent),
    (types::WALK_TARGET.id(), MemoryStatus::ValueAbsent),
    (types::BREEZE_JUMP_TARGET.id(), MemoryStatus::ValueAbsent),
];

impl Shoot {
    fn fire(tick: &BrainTick<'_>, target: &dyn EntityBase) {
        let entity = tick.mob.get_entity();
        let pos = entity.pos.load();
        let spawn = Vector3::new(pos.x, firing_y(tick), pos.z);
        let target_entity = target.get_entity();
        let target_pos = target_entity.pos.load();
        // `target.getY(passenger ? 0.8 : 0.3)`.
        let fraction = if target_entity.has_vehicle() {
            0.8
        } else {
            0.3
        };
        let target_y =
            target_pos.y + f64::from(target_entity.entity_dimension.load().height) * fraction;
        // `Projectile.spawnProjectileUsingShoot(.., 0.7F, 5 - difficulty * 4)`.
        let difficulty_id = match tick.world.level_info.load().difficulty {
            pumpkin_util::Difficulty::Peaceful => 0,
            pumpkin_util::Difficulty::Easy => 1,
            pumpkin_util::Difficulty::Normal => 2,
            pumpkin_util::Difficulty::Hard => 3,
        };
        let uncertainty = f64::from((5 - difficulty_id * 4i32).abs());
        let wind_entity =
            crate::entity::Entity::new(tick.world.clone(), spawn, &EntityType::BREEZE_WIND_CHARGE);
        let thrown = ThrownItemEntity::new(wind_entity, entity, WIND_CHARGE_GRAVITY);
        thrown.entity.set_pos(spawn);
        thrown.set_velocity(
            target_pos.x - pos.x,
            target_y - spawn.y,
            target_pos.z - pos.z,
            0.7,
            uncertainty,
        );
        tick.world
            .spawn_entity(Arc::new(WindChargeEntity::new_breeze(thrown)));
        tick.world.play_sound_fine(
            Sound::EntityBreezeShoot,
            SoundCategory::Hostile,
            &pos,
            1.5,
            1.0,
        );
    }
}

impl Behavior for Shoot {
    fn entry_conditions(&self) -> &[(MemoryModuleId, MemoryStatus)] {
        &SHOOT_CONDITIONS
    }

    fn min_duration(&self) -> i32 {
        (SHOOT_INITIAL_DELAY_TICKS + 1 + SHOOT_RECOVER_DELAY_TICKS) as i32
    }

    fn max_duration(&self) -> i32 {
        self.min_duration()
    }

    fn check_extra_start_conditions(&mut self, tick: &mut BrainTick<'_>) -> bool {
        if pose(tick) != EntityPose::Standing {
            return false;
        }
        let Some(target) = attack_target(tick) else {
            return false;
        };
        let in_range = tick
            .mob
            .get_entity()
            .pos
            .load()
            .squared_distance_to_vec(&target.get_entity().pos.load())
            < 256.0;
        if !in_range {
            tick.state.erase(types::BREEZE_SHOOT.id());
        }
        in_range
    }

    fn can_still_use(&mut self, tick: &mut BrainTick<'_>) -> bool {
        tick.state.has_memory_value(types::ATTACK_TARGET.id())
            && tick.state.has_memory_value(types::BREEZE_SHOOT.id())
    }

    fn start(&mut self, tick: &mut BrainTick<'_>) {
        if attack_target(tick).is_some() {
            set_pose(tick, EntityPose::Shooting);
        }
        tick.state
            .set_with_expiry(types::BREEZE_SHOOT_CHARGING, (), SHOOT_INITIAL_DELAY_TICKS);
        let pos = tick.mob.get_entity().pos.load();
        tick.world.play_sound_fine(
            Sound::EntityBreezeInhale,
            SoundCategory::Hostile,
            &pos,
            1.0,
            1.0,
        );
    }

    fn stop(&mut self, tick: &mut BrainTick<'_>) {
        if pose(tick) == EntityPose::Shooting {
            set_pose(tick, EntityPose::Standing);
        }
        tick.state
            .set_with_expiry(types::BREEZE_SHOOT_COOLDOWN, (), SHOOT_COOLDOWN_TICKS);
        tick.state.erase(types::BREEZE_SHOOT.id());
    }

    fn tick(&mut self, tick: &mut BrainTick<'_>) {
        let Some(target) = attack_target(tick) else {
            return;
        };
        look_at_from_eyes(tick, target.get_entity().pos.load());
        if tick
            .state
            .has_memory_value(types::BREEZE_SHOOT_CHARGING.id())
            || tick
                .state
                .has_memory_value(types::BREEZE_SHOOT_RECOVERING.id())
        {
            return;
        }
        tick.state.set_with_expiry(
            types::BREEZE_SHOOT_RECOVERING,
            (),
            SHOOT_RECOVER_DELAY_TICKS,
        );
        Self::fire(tick, target.as_ref());
    }

    fn debug_name(&self) -> &'static str {
        "Shoot"
    }
}

/// Vanilla `ShootWhenStuck`: a breeze that cannot slide or jump shoots anyway.
pub struct ShootWhenStuck;

const SHOOT_WHEN_STUCK_CONDITIONS: [(MemoryModuleId, MemoryStatus); 5] = [
    (types::ATTACK_TARGET.id(), MemoryStatus::ValuePresent),
    (types::BREEZE_JUMP_INHALING.id(), MemoryStatus::ValueAbsent),
    (types::BREEZE_JUMP_TARGET.id(), MemoryStatus::ValueAbsent),
    (types::WALK_TARGET.id(), MemoryStatus::ValueAbsent),
    (types::BREEZE_SHOOT.id(), MemoryStatus::ValueAbsent),
];

impl Behavior for ShootWhenStuck {
    fn entry_conditions(&self) -> &[(MemoryModuleId, MemoryStatus)] {
        &SHOOT_WHEN_STUCK_CONDITIONS
    }

    fn check_extra_start_conditions(&mut self, tick: &mut BrainTick<'_>) -> bool {
        let entity = tick.mob.get_entity();
        let living = &tick.mob.get_mob_entity().living_entity;
        entity.has_vehicle() || entity.is_in_water() || living.has_effect(&StatusEffect::LEVITATION)
    }

    fn can_still_use(&mut self, _tick: &mut BrainTick<'_>) -> bool {
        false
    }

    fn start(&mut self, tick: &mut BrainTick<'_>) {
        tick.state.set_with_expiry(types::BREEZE_SHOOT, (), 60);
    }

    fn debug_name(&self) -> &'static str {
        "ShootWhenStuck"
    }
}

/// Vanilla `Slide`: pick a point to slide to and set it as the walk target.
pub struct Slide;

const SLIDE_CONDITIONS: [(MemoryModuleId, MemoryStatus); 4] = [
    (types::ATTACK_TARGET.id(), MemoryStatus::ValuePresent),
    (types::WALK_TARGET.id(), MemoryStatus::ValueAbsent),
    (types::BREEZE_JUMP_COOLDOWN.id(), MemoryStatus::ValueAbsent),
    (types::BREEZE_SHOOT.id(), MemoryStatus::ValueAbsent),
];

impl Behavior for Slide {
    fn entry_conditions(&self) -> &[(MemoryModuleId, MemoryStatus)] {
        &SLIDE_CONDITIONS
    }

    fn check_extra_start_conditions(&mut self, tick: &mut BrainTick<'_>) -> bool {
        let entity = tick.mob.get_entity();
        entity.on_ground.load(Relaxed)
            && !entity.is_in_water()
            && pose(tick) == EntityPose::Standing
    }

    #[expect(
        clippy::useless_let_if_seq,
        reason = "the branches follow vanilla's statements"
    )]
    fn start(&mut self, tick: &mut BrainTick<'_>) {
        let Some(target) = attack_target(tick) else {
            return;
        };
        let target_pos = target.get_entity().pos.load();
        let mut slide_to = None;
        if within_inner_circle_range(tick, target_pos)
            && let Some(away) = crate::entity::ai::util::default_random_pos::get_pos_away(
                tick.mob, 5, 5, target_pos,
            )
            && has_line_of_sight(tick, away)
            && target_pos.squared_distance_to_vec(&away)
                > target_pos.squared_distance_to_vec(&tick.mob.get_entity().pos.load())
        {
            slide_to = Some(away);
        }
        let slide_to = slide_to.unwrap_or_else(|| {
            if tick.mob.get_random().random::<bool>() {
                random_point_behind_target(tick, target.as_ref())
            } else {
                random_point_in_middle_circle(tick, target.as_ref())
            }
        });
        tick.state.set(
            types::WALK_TARGET,
            WalkTarget::from_block_pos(containing(slide_to), SPEED_MULTIPLIER_WHEN_SLIDING, 1),
        );
    }

    fn debug_name(&self) -> &'static str {
        "Slide"
    }
}

/// Vanilla `LongJump`: inhale, then leap to a point behind the target.
pub struct LongJump;

const LONG_JUMP_CONDITIONS: [(MemoryModuleId, MemoryStatus); 7] = [
    (types::ATTACK_TARGET.id(), MemoryStatus::ValuePresent),
    (types::BREEZE_JUMP_COOLDOWN.id(), MemoryStatus::ValueAbsent),
    (types::BREEZE_JUMP_INHALING.id(), MemoryStatus::Registered),
    (types::BREEZE_JUMP_TARGET.id(), MemoryStatus::Registered),
    (types::BREEZE_SHOOT.id(), MemoryStatus::ValueAbsent),
    (types::WALK_TARGET.id(), MemoryStatus::ValueAbsent),
    (types::BREEZE_LEAVING_WATER.id(), MemoryStatus::Registered),
];

/// `EntityType.isBlockDangerous` for the breeze (not fire immune, nothing in `immuneTo`).
fn is_block_dangerous(state: &BlockState) -> bool {
    let block = Block::from_state_id(state.id);
    let burning = block.has_tag(&tag::Block::MINECRAFT_FIRE)
        || block == &Block::LAVA
        || block == &Block::MAGMA_BLOCK
        || block == &Block::LAVA_CAULDRON
        || (block.has_tag(&tag::Block::MINECRAFT_CAMPFIRES)
            && pumpkin_data::block_properties::CampfireLikeProperties::from_state_id(state.id).lit);
    burning
        || block == &Block::WITHER_ROSE
        || block == &Block::SWEET_BERRY_BUSH
        || block == &Block::CACTUS
        || block == &Block::POWDER_SNOW
}

impl LongJump {
    fn can_jump_from_current_position(tick: &BrainTick<'_>) -> bool {
        let pos = tick.mob.get_entity().block_pos.load();
        if tick.world.get_block(&pos) == &Block::HONEY_BLOCK {
            return false;
        }
        (1..=REQUIRED_AIR_BLOCKS_ABOVE).all(|offset| {
            let above = BlockPos::new(pos.0.x, pos.0.y + offset, pos.0.z);
            tick.world.get_block_state(&above).is_air()
                || tick
                    .world
                    .get_fluid(&above)
                    .has_tag(&tag::Fluid::MINECRAFT_WATER)
        })
    }

    /// `LongJump.snapToSurface`: clip 10 blocks down, else 10 blocks up.
    fn snap_to_surface(tick: &BrainTick<'_>, point: Vector3<f64>) -> Option<BlockPos> {
        for dy in [-10.0, 10.0] {
            let hit = tick.world.clip(&pumpkin_world::clip::ClipContext::new(
                point,
                Vector3::new(point.x, point.y + dy, point.z),
                pumpkin_world::clip::ClipBlock::Collider,
                pumpkin_world::clip::ClipFluid::None,
            ));
            if !hit.is_miss {
                let block = containing(hit.location);
                return Some(BlockPos::new(block.0.x, block.0.y + 1, block.0.z));
            }
        }
        None
    }

    fn can_run(tick: &mut BrainTick<'_>) -> bool {
        let entity = tick.mob.get_entity();
        if !entity.on_ground.load(Relaxed) && !entity.is_in_water() {
            return false;
        }
        // `Swim.shouldSwim`: deeper in water than the eye height (the breeze's fluid jump threshold), or in lava.
        if (entity.is_in_water() && entity.water_height.load() > entity.get_eye_height())
            || entity.touching_lava.load(Relaxed)
        {
            return false;
        }
        if tick.state.has_memory_value(types::BREEZE_JUMP_TARGET.id()) {
            return true;
        }
        let Some(target) = attack_target(tick) else {
            return false;
        };
        let distance_sq = target
            .get_entity()
            .pos
            .load()
            .squared_distance_to_vec(&entity.pos.load());
        let follow_range = tick
            .mob
            .get_mob_entity()
            .living_entity
            .get_attribute_value(&Attributes::FOLLOW_RANGE);
        if distance_sq >= follow_range * follow_range {
            tick.state.erase(types::ATTACK_TARGET.id());
            return false;
        }
        // `tooCloseForJump`: `distanceTo(target) - 4.0F <= 0.0F`.
        if (distance_sq.sqrt() as f32) - 4.0 <= 0.0 {
            return false;
        }
        if !Self::can_jump_from_current_position(tick) {
            return false;
        }
        let behind = random_point_behind_target(tick, target.as_ref());
        let Some(pos) = Self::snap_to_surface(tick, behind) else {
            return false;
        };
        let below = BlockPos::new(pos.0.x, pos.0.y - 1, pos.0.z);
        if is_block_dangerous(tick.world.get_block_state(&below)) {
            return false;
        }
        let above_4 = BlockPos::new(pos.0.x, pos.0.y + REQUIRED_AIR_BLOCKS_ABOVE, pos.0.z);
        if !has_line_of_sight(tick, at_center_of(&pos))
            && !has_line_of_sight(tick, at_center_of(&above_4))
        {
            return false;
        }
        tick.state.set(types::BREEZE_JUMP_TARGET, pos);
        true
    }

    fn calculate_optimal_jump_vector(
        tick: &BrainTick<'_>,
        target: Vector3<f64>,
    ) -> Option<Vector3<f64>> {
        let mut angles = ALLOWED_ANGLES;
        angles.shuffle(&mut tick.mob.get_random());
        let living = &tick.mob.get_mob_entity().living_entity;
        let max_velocity = MAX_JUMP_VELOCITY_MULTIPLIER
            * living.get_attribute_value(&Attributes::FOLLOW_RANGE) as f32;
        for angle in angles {
            if let Some(vector) =
                calculate_jump_vector_for_angle(tick.mob, target, max_velocity, angle, false)
            {
                if living.has_effect(&StatusEffect::JUMP_BOOST) {
                    let boost = vector.normalize().y * f64::from(living.get_jump_boost_power());
                    return Some(Vector3::new(vector.x, vector.y + boost, vector.z));
                }
                return Some(vector);
            }
        }
        None
    }

    fn is_finished_inhaling(tick: &BrainTick<'_>) -> bool {
        !tick
            .state
            .has_memory_value(types::BREEZE_JUMP_INHALING.id())
            && pose(tick) == EntityPose::Inhaling
    }

    fn is_finished_jumping(tick: &BrainTick<'_>) -> bool {
        let jumping = pose(tick) == EntityPose::LongJumping;
        let on_ground = tick.mob.get_entity().on_ground.load(Relaxed);
        let in_water_not_leaving = tick.mob.get_entity().is_in_water()
            && !tick
                .state
                .has_memory_value(types::BREEZE_LEAVING_WATER.id());
        jumping && (on_ground || in_water_not_leaving)
    }
}

impl Behavior for LongJump {
    fn entry_conditions(&self) -> &[(MemoryModuleId, MemoryStatus)] {
        &LONG_JUMP_CONDITIONS
    }

    fn min_duration(&self) -> i32 {
        200
    }

    fn max_duration(&self) -> i32 {
        200
    }

    fn check_extra_start_conditions(&mut self, tick: &mut BrainTick<'_>) -> bool {
        Self::can_run(tick)
    }

    fn can_still_use(&mut self, tick: &mut BrainTick<'_>) -> bool {
        pose(tick) != EntityPose::Standing
            && !tick
                .state
                .has_memory_value(types::BREEZE_JUMP_COOLDOWN.id())
    }

    fn start(&mut self, tick: &mut BrainTick<'_>) {
        if !tick
            .state
            .has_memory_value(types::BREEZE_JUMP_INHALING.id())
        {
            tick.state
                .set_with_expiry(types::BREEZE_JUMP_INHALING, (), INHALING_DURATION_TICKS);
        }
        set_pose(tick, EntityPose::Inhaling);
        let pos = tick.mob.get_entity().pos.load();
        tick.world.play_sound_fine(
            Sound::EntityBreezeCharge,
            SoundCategory::Hostile,
            &pos,
            1.0,
            1.0,
        );
        if let Some(jump_target) = tick.state.get(types::BREEZE_JUMP_TARGET).copied() {
            look_at_from_eyes(tick, at_center_of(&jump_target));
        }
    }

    fn tick(&mut self, tick: &mut BrainTick<'_>) {
        let in_water = tick.mob.get_entity().is_in_water();
        if !in_water
            && tick
                .state
                .has_memory_value(types::BREEZE_LEAVING_WATER.id())
        {
            tick.state.erase(types::BREEZE_LEAVING_WATER.id());
        }
        if Self::is_finished_inhaling(tick) {
            let jump = tick
                .state
                .get(types::BREEZE_JUMP_TARGET)
                .copied()
                .and_then(|pos| {
                    Self::calculate_optimal_jump_vector(tick, at_bottom_center_of(&pos))
                });
            let Some(jump) = jump else {
                set_pose(tick, EntityPose::Standing);
                return;
            };
            if in_water {
                tick.state.set(types::BREEZE_LEAVING_WATER, ());
            }
            let entity = tick.mob.get_entity();
            tick.world.play_sound_fine(
                Sound::EntityBreezeJump,
                SoundCategory::Hostile,
                &entity.pos.load(),
                1.0,
                1.0,
            );
            set_pose(tick, EntityPose::LongJumping);
            entity.yaw.store(entity.body_yaw.load());
            tick.mob
                .get_mob_entity()
                .living_entity
                .discard_friction
                .store(true, Relaxed);
            entity.set_velocity(jump);
        } else if Self::is_finished_jumping(tick) {
            let entity = tick.mob.get_entity();
            tick.world.play_sound_fine(
                Sound::EntityBreezeLand,
                SoundCategory::Hostile,
                &entity.pos.load(),
                1.0,
                1.0,
            );
            set_pose(tick, EntityPose::Standing);
            tick.mob
                .get_mob_entity()
                .living_entity
                .discard_friction
                .store(false, Relaxed);
            let hurt = tick.state.has_memory_value(types::HURT_BY.id());
            tick.state.set_with_expiry(
                types::BREEZE_JUMP_COOLDOWN,
                (),
                if hurt {
                    JUMP_COOLDOWN_WHEN_HURT_TICKS
                } else {
                    JUMP_COOLDOWN_TICKS
                },
            );
            tick.state.set_with_expiry(types::BREEZE_SHOOT, (), 100);
        }
    }

    fn stop(&mut self, tick: &mut BrainTick<'_>) {
        if matches!(pose(tick), EntityPose::LongJumping | EntityPose::Inhaling) {
            set_pose(tick, EntityPose::Standing);
        }
        tick.state.erase(types::BREEZE_JUMP_TARGET.id());
        tick.state.erase(types::BREEZE_JUMP_INHALING.id());
        tick.state.erase(types::BREEZE_LEAVING_WATER.id());
    }

    fn debug_name(&self) -> &'static str {
        "LongJump"
    }
}
