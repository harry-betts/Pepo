use crate::entity::EntityBase;
use crate::entity::ai::goal::{Controls, Goal};
use crate::entity::projectile::ThrownItemEntity;
use crate::entity::projectile::wind_charge::{WIND_CHARGE_GRAVITY, WindChargeEntity};
use pumpkin_data::sound::{Sound, SoundCategory};
use pumpkin_util::math::vector3::Vector3;
use rand::RngExt;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Weak};

use pumpkin_data::entity::EntityType;

use crate::entity::{
    Entity,
    ai::goal::{
        active_target::ActiveTargetGoal, look_around::RandomLookAroundGoal,
        look_at_entity::LookAtEntityGoal, swim::SwimGoal, wander_around::WanderAroundGoal,
    },
    mob::{Mob, MobEntity},
};

pub struct BreezeEntity {
    pub mob_entity: MobEntity,
}

impl BreezeEntity {
    pub fn new(entity: Entity) -> Arc<Self> {
        let mob_entity = MobEntity::new(entity);
        let breeze = Self { mob_entity };
        let mob_arc = Arc::new(breeze);
        let mob_weak: Weak<dyn Mob> = {
            let mob_arc: Arc<dyn Mob> = mob_arc.clone();
            Arc::downgrade(&mob_arc)
        };

        {
            let goal_selector = &mob_arc.mob_entity.goals_selector;

            goal_selector.add_goal(0, Box::new(SwimGoal::default()));
            goal_selector.add_goal(2, Box::new(BreezeShootGoal::new()));
            goal_selector.add_goal(3, Box::new(BreezeLeapGoal::new()));
            goal_selector.add_goal(5, Box::new(WanderAroundGoal::new(1.0)));
            goal_selector.add_goal(
                6,
                LookAtEntityGoal::with_default(mob_weak.clone(), &EntityType::PLAYER, 8.0),
            );
            goal_selector.add_goal(7, Box::new(RandomLookAroundGoal::default()));

            let target_selector = &mob_arc.mob_entity.target_selector;
            target_selector.add_goal(
                1,
                ActiveTargetGoal::with_default(&mob_arc.mob_entity, &EntityType::PLAYER, true),
            );
        };

        mob_arc
    }
}

impl Mob for BreezeEntity {
    fn cause_fall_damage(
        &self,
        caller: &dyn EntityBase,
        fall_distance: f32,
        damage_modifier: f32,
    ) -> bool {
        if fall_distance > 3.0 {
            caller.play_entity_sound(Sound::EntityBreezeLand, 1.0, 1.0);
        }
        self.mob_entity
            .living_entity
            .cause_fall_damage(caller, fall_distance, damage_modifier)
    }

    fn get_mob_entity(&self) -> &MobEntity {
        &self.mob_entity
    }
}

/// Simplified vanilla `Shoot` behaviour: a breeze 4 to 15 blocks from a visible target winds up
/// and fires a breeze wind charge every 40 ticks.
// The vanilla breeze brain (slide, long jump, inhale) is not ported.
pub struct BreezeShootGoal {
    cooldown: i32,
}

impl BreezeShootGoal {
    const MIN_DISTANCE_SQ: f64 = 4.0 * 4.0;
    const MAX_DISTANCE_SQ: f64 = 15.0 * 15.0;
    const WINDUP: i32 = 20;
    const COOLDOWN: i32 = 40;

    #[must_use]
    pub const fn new() -> Self {
        Self { cooldown: 0 }
    }

    fn shoot(mob: &dyn Mob, target: &dyn EntityBase) {
        let entity = mob.get_entity();
        let world = entity.world.load_full();
        let pos = entity.pos.load();
        let spawn = Vector3::new(pos.x, pos.y + entity.get_eye_height(), pos.z);
        let target_entity = target.get_entity();
        let target_pos = target_entity.pos.load();
        let target_y =
            target_pos.y + f64::from(target_entity.entity_dimension.load().height) * 0.333_3;

        let wind_entity = crate::entity::Entity::new(
            world.clone(),
            spawn,
            &pumpkin_data::entity::EntityType::BREEZE_WIND_CHARGE,
        );
        let thrown = ThrownItemEntity::new(wind_entity, entity, WIND_CHARGE_GRAVITY);
        thrown.entity.set_pos(spawn);
        thrown.set_velocity(
            target_pos.x - spawn.x,
            target_y - spawn.y,
            target_pos.z - spawn.z,
            0.7,
            5.0,
        );
        world.play_sound(Sound::EntityBreezeShoot, SoundCategory::Hostile, &pos);
        world.spawn_entity(Arc::new(WindChargeEntity::new_breeze(thrown)));
    }
}

impl Default for BreezeShootGoal {
    fn default() -> Self {
        Self::new()
    }
}

impl Goal for BreezeShootGoal {
    fn can_start(&mut self, mob: &dyn Mob) -> bool {
        let Some(target) = mob.get_mob_entity().get_target() else {
            return false;
        };
        let target_entity = target.get_entity();
        if !target_entity.is_alive() {
            return false;
        }
        let dist_sq = mob
            .get_entity()
            .pos
            .load()
            .squared_distance_to_vec(&target_entity.pos.load());
        (Self::MIN_DISTANCE_SQ..=Self::MAX_DISTANCE_SQ).contains(&dist_sq)
            && mob.has_line_of_sight(target_entity)
    }

    fn start(&mut self, _mob: &dyn Mob) {
        self.cooldown = Self::WINDUP;
    }

    fn should_run_every_tick(&self) -> bool {
        true
    }

    fn tick(&mut self, mob: &dyn Mob) {
        let Some(target) = mob.get_mob_entity().get_target() else {
            return;
        };
        mob.get_mob_entity()
            .look_control
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .look_at_entity_with_range(&target, 30.0, 30.0);
        self.cooldown -= 1;
        if self.cooldown <= 0 {
            self.cooldown = Self::COOLDOWN;
            Self::shoot(mob, target.as_ref());
        }
    }

    fn controls(&self) -> Controls {
        Controls::LOOK
    }
}

/// Simplified breeze hop: an idle breeze with a target in range springs toward it now and then.
pub struct BreezeLeapGoal {
    cooldown: i32,
}

impl BreezeLeapGoal {
    #[must_use]
    pub const fn new() -> Self {
        Self { cooldown: 0 }
    }
}

impl Default for BreezeLeapGoal {
    fn default() -> Self {
        Self::new()
    }
}

impl Goal for BreezeLeapGoal {
    fn can_start(&mut self, mob: &dyn Mob) -> bool {
        if self.cooldown > 0 {
            self.cooldown -= 1;
            return false;
        }
        let entity = mob.get_entity();
        if !entity.on_ground.load(Ordering::Relaxed) {
            return false;
        }
        let Some(target) = mob.get_mob_entity().get_target() else {
            return false;
        };
        let dist_sq = entity
            .pos
            .load()
            .squared_distance_to_vec(&target.get_entity().pos.load());
        dist_sq > 16.0 && dist_sq < 400.0
    }

    fn should_continue(&mut self, _mob: &dyn Mob) -> bool {
        false
    }

    fn start(&mut self, mob: &dyn Mob) {
        self.cooldown = 20 + mob.get_random().random_range(0..40);
        let Some(target) = mob.get_mob_entity().get_target() else {
            return;
        };
        let entity = mob.get_entity();
        let pos = entity.pos.load();
        let target_pos = target.get_entity().pos.load();
        let dx = target_pos.x - pos.x;
        let dz = target_pos.z - pos.z;
        let len = dx.hypot(dz).max(0.001);
        entity
            .velocity
            .store(Vector3::new(dx / len * 0.5, 0.9, dz / len * 0.5));
    }

    fn controls(&self) -> Controls {
        Controls::JUMP
    }
}
