use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};

use pumpkin_data::attributes::Attributes;
use pumpkin_data::entity::EntityType;
use pumpkin_data::tag::Taggable;
use pumpkin_data::{damage::DamageType, sound::Sound};
use pumpkin_util::math::vector3::Vector3;
use rand::RngExt;

use crate::entity::ai::behavior::hunting::{self, Hunt};
use crate::entity::ai::control::move_control::MoveControl;
use crate::entity::ai::control::{Control, LookControlTrait, MoveControlTrait};
use crate::entity::ai::goal::{Controls, Goal};
use crate::entity::ai::pathfinder::{Navigator, node::PathType};
use crate::entity::ai::target_match::TargetMatch;
use crate::entity::custom_sound::CustomSound;
use crate::entity::living::LivingEntity;
use crate::entity::{
    Entity, EntityBase,
    ai::goal::{
        guardian_attack::GuardianAttackGoal, look_around::RandomLookAroundGoal,
        look_at_entity::LookAtEntityGoal, move_towards_restriction::MoveTowardsRestrictionGoal,
        wander_around::WanderAroundGoal,
    },
    mob::{Mob, MobEntity, elder_guardian::ElderGuardianEntity},
};
use crate::world::World;

const GUARDIAN_PREY: TargetMatch = TargetMatch::AnyOf(&[
    &EntityType::PLAYER,
    &EntityType::SQUID,
    &EntityType::GLOW_SQUID,
    &EntityType::AXOLOTL,
]);

/// Vanilla `GuardianAttackSelector`: nothing within 3 blocks.
fn outside_melee_range(hunter: &dyn Mob, target: &LivingEntity, _world: &World) -> bool {
    let hunter_pos = hunter.get_mob_entity().living_entity.entity.pos.load();
    target
        .entity
        .pos
        .load()
        .squared_distance_to_vec(&hunter_pos)
        > 9.0
}

pub const GUARDIAN_HUNTS: &[Hunt] =
    &[Hunt::new(1, GUARDIAN_PREY, true).matching(outside_melee_range)];

/// State shared by guardians and elder guardians.
#[derive(Default)]
pub struct GuardianState {
    /// Vanilla `DATA_ID_MOVING`: the move control is swimming somewhere.
    moving: AtomicBool,
    /// The attack beam has a target.
    pub(crate) beam: AtomicBool,
    /// Vanilla `randomStrollGoal.trigger()`.
    pub(crate) stroll_now: AtomicBool,
}

impl GuardianState {
    fn set_moving(&self, entity: &Entity, moving: bool) {
        if self.moving.swap(moving, Ordering::Relaxed) != moving {
            entity.set_synced_data(pumpkin_data::tracked_data::guardian::DATA_ID_MOVING, moving);
        }
    }

    pub fn is_moving(&self) -> bool {
        self.moving.load(Ordering::Relaxed)
    }
}

pub fn guardian_state(mob: &dyn Mob) -> Option<&GuardianState> {
    let any = mob.cast_any();
    any.downcast_ref::<GuardianEntity>()
        .map(|guardian| &guardian.state)
        .or_else(|| {
            any.downcast_ref::<ElderGuardianEntity>()
                .map(|guardian| &guardian.state)
        })
}

/// Vanilla `Guardian.GuardianMoveControl`: swims along the path with a wobble.
#[derive(Default)]
struct GuardianMoveControl {
    inner: MoveControl,
    looked: bool,
}

impl Control for GuardianMoveControl {}

impl MoveControlTrait for GuardianMoveControl {
    fn tick(&mut self, mob: &dyn Mob) {
        let mob_entity = mob.get_mob_entity();
        let living = &mob_entity.living_entity;
        let entity = &living.entity;
        let Some(state) = guardian_state(mob) else {
            return;
        };
        let swimming = self.inner.has_wanted() && !mob_entity.steered().navigator().is_done();
        if !swimming {
            mob_entity.set_speed(0.0);
            state.set_moving(entity, false);
            self.looked = false;
            return;
        }
        let pos = entity.pos.load();
        let delta = Vector3::new(
            self.inner.wanted_x - pos.x,
            self.inner.wanted_y - pos.y,
            self.inner.wanted_z - pos.z,
        );
        let distance = delta.length();
        if distance < 1.0e-6 {
            return;
        }
        let direction = delta * (1.0 / distance);
        let yaw = MoveControl::rotlerp(
            entity.yaw.load(),
            delta.z.atan2(delta.x).to_degrees() as f32 - 90.0,
            MoveControl::MAX_TURN,
        );
        entity.yaw.store(yaw);
        entity.body_yaw.store(yaw);

        let target_speed = (self.inner.speed_modifier
            * living.get_attribute_value(&Attributes::MOVEMENT_SPEED))
            as f32;
        let speed = living.get_speed() + 0.125 * (target_speed - living.get_speed());
        mob_entity.set_speed(speed);

        let time = f64::from(
            entity
                .tick_count
                .load(Ordering::Relaxed)
                .wrapping_add(entity.entity_id),
        );
        let wobble = (time * 0.5).sin() * 0.05;
        let (sin, cos) = f64::from(yaw.to_radians()).sin_cos();
        let bob = (time * 0.75).sin() * 0.05;
        entity.velocity.store(entity.velocity.load().add_raw(
            wobble * cos,
            bob * (sin + cos) * 0.25 + f64::from(speed) * direction.y * 0.1,
            wobble * sin,
        ));

        let mut look = mob_entity
            .look_control
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let wanted = Vector3::new(
            pos.x + direction.x * 2.0,
            entity.get_eye_y() + direction.y / distance,
            pos.z + direction.z * 2.0,
        );
        let wanted = match look.wanted_position() {
            Some(previous) if self.looked => previous + (wanted - previous) * 0.125,
            _ => wanted,
        };
        look.look_at_with_range(wanted.x, wanted.y, wanted.z, 10.0, 40.0);
        self.looked = true;
        state.set_moving(entity, true);
    }

    fn set_wanted_position(&mut self, x: f64, y: f64, z: f64, speed_modifier: f64) {
        self.inner.set_wanted_position(x, y, z, speed_modifier);
    }

    fn has_wanted(&self) -> bool {
        self.inner.has_wanted()
    }

    fn get_speed_modifier(&self) -> f64 {
        self.inner.get_speed_modifier()
    }

    fn get_wanted_position(&self) -> Vector3<f64> {
        MoveControlTrait::get_wanted_position(&self.inner)
    }
}

/// A movement goal that vanilla gives the `MOVE` and `LOOK` flags, and the stroll that a hit or
/// the end of an attack triggers.
struct MoveLook<G: Goal> {
    inner: G,
}

impl<G: Goal> Goal for MoveLook<G> {
    fn can_start(&mut self, mob: &dyn Mob) -> bool {
        self.inner.can_start(mob)
    }

    fn should_continue(&mut self, mob: &dyn Mob) -> bool {
        self.inner.should_continue(mob)
    }

    fn start(&mut self, mob: &dyn Mob) {
        self.inner.start(mob);
    }

    fn stop(&mut self, mob: &dyn Mob) {
        self.inner.stop(mob);
    }

    fn tick(&mut self, mob: &dyn Mob) {
        self.inner.tick(mob);
    }

    fn controls(&self) -> Controls {
        Controls::MOVE | Controls::LOOK
    }
}

struct GuardianStrollGoal {
    inner: WanderAroundGoal,
}

impl Goal for GuardianStrollGoal {
    fn can_start(&mut self, mob: &dyn Mob) -> bool {
        if guardian_state(mob).is_some_and(|state| state.stroll_now.swap(false, Ordering::Relaxed))
        {
            self.inner.trigger();
        }
        self.inner.can_start(mob)
    }

    fn should_continue(&mut self, mob: &dyn Mob) -> bool {
        self.inner.should_continue(mob)
    }

    fn start(&mut self, mob: &dyn Mob) {
        self.inner.start(mob);
    }

    fn stop(&mut self, mob: &dyn Mob) {
        self.inner.stop(mob);
    }

    fn controls(&self) -> Controls {
        Controls::MOVE | Controls::LOOK
    }
}

/// Water navigation and the guardian move control, set before the mob is shared.
pub(super) fn initialize_guardian_movement(mob: &mut MobEntity) {
    let navigator = mob
        .navigator
        .get_mut()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    *navigator = Navigator::water_bound(false);
    navigator.set_pathfinding_malus(PathType::Water, 0.0);
    *mob.move_control
        .get_mut()
        .unwrap_or_else(std::sync::PoisonError::into_inner) =
        Box::new(GuardianMoveControl::default());
}

/// Vanilla `Guardian.registerGoals`; `elder` strolls less often and attacks up close too.
pub(super) fn register_guardian_goals(mob: &MobEntity, mob_weak: Weak<dyn Mob>, elder: bool) {
    let goals = &mob.goals_selector;
    goals.add_goal(4, Box::new(GuardianAttackGoal::new(elder)));
    goals.add_goal(
        5,
        Box::new(MoveLook {
            inner: MoveTowardsRestrictionGoal::new(1.0),
        }),
    );
    goals.add_goal(
        7,
        Box::new(GuardianStrollGoal {
            inner: WanderAroundGoal::with_interval(1.0, if elder { 400 } else { 80 }),
        }),
    );
    goals.add_goal(
        8,
        LookAtEntityGoal::with_default(mob_weak.clone(), &EntityType::PLAYER, 8.0),
    );
    goals.add_goal(
        8,
        Box::new(LookAtEntityGoal::matching(
            mob_weak,
            TargetMatch::AnyOf(&[&EntityType::GUARDIAN, &EntityType::ELDER_GUARDIAN]),
            12.0,
            0.01,
            false,
        )),
    );
    goals.add_goal(9, Box::new(RandomLookAroundGoal::default()));
    hunting::apply(&mob.target_selector, mob, GUARDIAN_HUNTS);
}

/// Vanilla `Guardian.travelInWater`.
pub(super) fn travel_in_water(mob: &dyn Mob, caller: &dyn EntityBase, state: &GuardianState) {
    let mob_entity = mob.get_mob_entity();
    let living = &mob_entity.living_entity;
    let entity = &living.entity;
    entity.update_velocity_from_input(living.movement_input.load(), f64::from(0.1_f32));
    living.make_move(caller);
    let mut velocity = entity.velocity.load() * 0.9;
    if !state.is_moving() && mob_entity.get_target().is_none() {
        velocity.y -= 0.005;
    }
    entity.velocity.store(velocity);
}

/// Vanilla `Guardian.hurtServer`: a resting guardian hurts a living direct attacker with
/// `damageSources().thorns(this)`, then strolls.
pub(super) fn guardian_hurt(
    mob: &dyn Mob,
    state: &GuardianState,
    damage_type: DamageType,
    source: Option<&dyn EntityBase>,
) {
    if !state.is_moving()
        && !damage_type.has_tag(&pumpkin_data::tag::DamageType::MINECRAFT_AVOIDS_GUARDIAN_THORNS)
        && damage_type != DamageType::THORNS
        && let Some(source) = source
        && let Some(living) = source.get_living_entity()
    {
        let entity = mob.get_entity();
        let guardian = entity.world.load().get_entity_by_id(entity.entity_id);
        let _ = living.damage_with_context(
            source,
            2.0,
            DamageType::THORNS,
            None,
            guardian.as_deref(),
            guardian.as_deref(),
        );
    }
    state.stroll_now.store(true, Ordering::Relaxed);
}

/// Vanilla `Guardian.aiStep`: a guardian out of water flops with a random hop and heading; while
/// the beam is on it faces where its head does.
pub fn flop_on_land(entity: &Entity) {
    if !entity.is_alive() {
        return;
    }
    // Vanilla `Guardian.aiStep`: in water the air supply is refilled at once (not by 4 per tick).
    if entity.touching_water.load(Ordering::Relaxed) {
        entity.set_air_supply(300);
        return;
    }
    if !entity.on_ground.load(Ordering::Relaxed) {
        return;
    }
    let mut rng = rand::rng();
    let velocity = entity.velocity.load();
    entity.set_velocity(Vector3::new(
        velocity.x + f64::from(rng.random::<f32>() * 2.0 - 1.0) * 0.4,
        0.5,
        velocity.z + f64::from(rng.random::<f32>() * 2.0 - 1.0) * 0.4,
    ));
    entity.yaw.store(rng.random::<f32>() * 360.0);
    entity.on_ground.store(false, Ordering::Relaxed);
}

pub struct GuardianEntity {
    pub mob_entity: MobEntity,
    pub(crate) state: GuardianState,
}

impl GuardianEntity {
    pub fn new(entity: Entity) -> Arc<Self> {
        let mut mob_entity = MobEntity::new(entity);
        initialize_guardian_movement(&mut mob_entity);
        let guardian = Self {
            mob_entity,
            state: GuardianState::default(),
        };
        let mob_arc = Arc::new(guardian);
        let mob_weak: Weak<dyn Mob> = {
            let mob_arc: Arc<dyn Mob> = mob_arc.clone();
            Arc::downgrade(&mob_arc)
        };

        register_guardian_goals(&mob_arc.mob_entity, mob_weak, false);

        mob_arc
    }
}

impl CustomSound for GuardianEntity {
    fn hurt_sound(&self) -> Option<Sound> {
        let entity = self.get_entity();
        let is_water = entity.touching_water.load(Ordering::Relaxed);
        Some(if is_water {
            Sound::EntityGuardianHurt
        } else {
            Sound::EntityGuardianHurtLand
        })
    }

    fn death_sound(&self) -> Option<Sound> {
        let entity = self.get_entity();
        let is_water = entity.touching_water.load(Ordering::Relaxed);
        Some(if is_water {
            Sound::EntityGuardianDeath
        } else {
            Sound::EntityGuardianDeathLand
        })
    }
}

impl Mob for GuardianEntity {
    fn get_mob_entity(&self) -> &MobEntity {
        &self.mob_entity
    }

    fn as_custom_sound(&self) -> Option<&dyn CustomSound> {
        Some(self)
    }

    fn get_ambient_sound_interval(&self) -> i32 {
        160
    }

    fn get_max_look_pitch_change(&self) -> f32 {
        180.0
    }

    fn check_spawn_obstruction(&self, world: &World) -> bool {
        world.is_unobstructed(self.get_entity())
    }

    /// Vanilla `Guardian.getAmbientSound`: the land variant out of water.
    fn get_ambient_sound(&self) -> Option<Sound> {
        Some(
            if self
                .mob_entity
                .living_entity
                .entity
                .touching_water
                .load(Ordering::Relaxed)
            {
                Sound::EntityGuardianAmbient
            } else {
                Sound::EntityGuardianAmbientLand
            },
        )
    }

    fn custom_server_ai_step(&self, _caller: &dyn EntityBase) {
        let entity = &self.mob_entity.living_entity.entity;
        flop_on_land(entity);
        if self.state.beam.load(Ordering::Relaxed) {
            entity.yaw.store(entity.head_yaw.load());
        }
    }

    fn travel_in_water(&self, caller: &dyn EntityBase, _gravity: f64, _falling: bool) {
        travel_in_water(self, caller, &self.state);
    }

    /// Vanilla `Guardian.aiStep` runs for NoAI guardians too: a guardian in water has its air supply refilled at once.
    fn post_tick(&self) {
        let entity = &self.mob_entity.living_entity.entity;
        if entity.is_alive() && entity.touching_water.load(Ordering::Relaxed) {
            entity.set_air_supply(300);
        }
    }

    fn on_damage_with_context(
        &self,
        damage_type: DamageType,
        source: Option<&dyn EntityBase>,
        _cause: Option<&dyn EntityBase>,
    ) -> bool {
        guardian_hurt(self, &self.state, damage_type, source);
        true
    }
}
