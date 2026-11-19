use std::collections::HashMap;
use std::sync::{
    Arc, Mutex, Weak,
    atomic::{AtomicI32, Ordering},
};

use uuid::Uuid;

use pumpkin_data::BlockState;
use pumpkin_data::{
    effect::StatusEffect,
    entity::{EntityPose, EntityType},
    potion::Effect,
    sound::{Sound, SoundCategory},
};
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::{GameMode, math::vector3::Vector3};

use crate::entity::{
    Entity, EntityBase,
    ai::goal::{
        Controls, Goal, look_around::RandomLookAroundGoal,
        look_at_entity::LookAtEntityGoal, melee_attack::MeleeAttackGoal, swim::SwimGoal,
        wander_around::WanderAroundGoal,
    },
    mob::{Mob, MobEntity},
};
use crate::world::World;

const EMERGE_DURATION: i32 = 134;
const DARKNESS_DISPLAY_LIMIT: i32 = 200;
const DARKNESS_DURATION: i32 = 260;
/// Vanilla `AngerManagement.MAX_ANGER` and `AngerLevel` thresholds.
const MAX_ANGER: i32 = 150;
const ANGRY_MIN_ANGER: i32 = 80;
/// Vanilla `Warden.hurtServer`: `AngerLevel.ANGRY.getMinimumAnger() + 20`.
const HURT_ANGER: i32 = ANGRY_MIN_ANGER + 20;

type Suspects = Arc<Mutex<HashMap<Uuid, i32>>>;

pub struct WardenEntity {
    pub mob_entity: MobEntity,
    emerge_ticks: Arc<AtomicI32>,
    suspects: Suspects,
}

/// Vanilla `Warden.getEntityAngryAt`: the highest-anger suspect while the warden is angry.
struct AngerTargetGoal {
    suspects: Suspects,
}

impl AngerTargetGoal {
    fn angry_at(&self, mob: &dyn Mob) -> Option<Arc<dyn EntityBase>> {
        let uuid = {
            let suspects = self
                .suspects
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let (uuid, anger) = suspects.iter().max_by_key(|(_, anger)| **anger)?;
            if *anger < ANGRY_MIN_ANGER {
                return None;
            }
            *uuid
        };
        let world = mob.get_entity().world.load_full();
        world
            .get_player_by_uuid(uuid)
            .map(|p| p as Arc<dyn EntityBase>)
            .or_else(|| world.get_entity_by_uuid(uuid))
            .filter(|e| e.get_living_entity().is_some_and(|l| l.health.load() > 0.0))
    }
}

impl Goal for AngerTargetGoal {
    fn can_start(&mut self, mob: &dyn Mob) -> bool {
        self.angry_at(mob).is_some()
    }

    fn start(&mut self, mob: &dyn Mob) {
        if let Some(target) = self.angry_at(mob) {
            mob.set_mob_target(
                Some(target),
                crate::plugin::api::events::entity::entity_target::TargetReason::Angry,
            );
        }
    }

    fn should_continue(&mut self, mob: &dyn Mob) -> bool {
        self.angry_at(mob).is_some()
    }

    fn tick(&mut self, mob: &dyn Mob) {
        if let Some(target) = self.angry_at(mob)
            && mob
                .get_mob_entity()
                .get_target()
                .is_none_or(|t| t.get_entity().entity_id != target.get_entity().entity_id)
        {
            mob.set_mob_target(
                Some(target),
                crate::plugin::api::events::entity::entity_target::TargetReason::Angry,
            );
        }
    }

    fn stop(&mut self, mob: &dyn Mob) {
        mob.set_mob_target(
            None,
            crate::plugin::api::events::entity::entity_target::TargetReason::ForgotTarget,
        );
    }

    fn should_run_every_tick(&self) -> bool {
        true
    }

    fn controls(&self) -> Controls {
        Controls::TARGET
    }
}

struct EmergeGoal {
    emerge_ticks: Arc<AtomicI32>,
}

impl Goal for EmergeGoal {
    fn can_start(&mut self, _mob: &dyn Mob) -> bool {
        self.emerge_ticks.load(Ordering::Relaxed) > 0
    }

    fn start(&mut self, mob: &dyn Mob) {
        mob.get_mob_entity().steered().navigator().stop();
    }

    fn stop(&mut self, mob: &dyn Mob) {
        let entity = &mob.get_mob_entity().living_entity.entity;
        if entity.pose.load() == EntityPose::Emerging {
            entity.set_pose(EntityPose::Standing);
        }
    }

    fn tick(&mut self, _mob: &dyn Mob) {
        self.emerge_ticks.fetch_sub(1, Ordering::Relaxed);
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

impl WardenEntity {
    pub fn new(entity: Entity) -> Arc<Self> {
        let mob_entity = MobEntity::new(entity);
        let emerge_ticks = Arc::new(AtomicI32::new(0));
        let suspects: Suspects = Arc::new(Mutex::new(HashMap::new()));
        let warden = Self {
            mob_entity,
            emerge_ticks: emerge_ticks.clone(),
            suspects: suspects.clone(),
        };
        let mob_arc = Arc::new(warden);
        let mob_weak: Weak<dyn Mob> = {
            let mob_arc: Arc<dyn Mob> = mob_arc.clone();
            Arc::downgrade(&mob_arc)
        };

        {
            let goal_selector = &mob_arc.mob_entity.goals_selector;

            goal_selector.add_goal(0, Box::new(EmergeGoal { emerge_ticks }));
            goal_selector.add_goal(0, Box::new(SwimGoal::default()));
            goal_selector.add_goal(4, Box::new(MeleeAttackGoal::new(1.0, true)));
            goal_selector.add_goal(5, Box::new(WanderAroundGoal::new(0.5)));
            goal_selector.add_goal(
                6,
                LookAtEntityGoal::with_default(mob_weak.clone(), &EntityType::PLAYER, 8.0),
            );
            goal_selector.add_goal(7, Box::new(RandomLookAroundGoal::default()));

            let target_selector = &mob_arc.mob_entity.target_selector;
            target_selector.add_goal(1, Box::new(AngerTargetGoal { suspects }));
        };

        mob_arc
    }

    /// Vanilla `Warden.increaseAngerAt`.
    pub fn increase_anger_at(&self, entity: &dyn EntityBase, amount: i32) {
        let mut suspects = self
            .suspects
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let anger = suspects.entry(entity.get_entity().entity_uuid).or_insert(0);
        *anger = (*anger + amount).clamp(0, MAX_ANGER);
    }

    fn is_digging_or_emerging(&self) -> bool {
        matches!(
            self.mob_entity.living_entity.entity.pose.load(),
            EntityPose::Digging | EntityPose::Emerging
        )
    }

    pub fn emerge(&self) {
        let entity = &self.mob_entity.living_entity.entity;
        entity.set_pose(EntityPose::Emerging);
        self.emerge_ticks.store(EMERGE_DURATION, Ordering::Relaxed);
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
}

impl Mob for WardenEntity {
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

    /// Vanilla `Warden.hurtServer`: being hurt by a living entity makes the warden angry at it.
    fn post_damage_with_context(
        &self,
        _damage_type: pumpkin_data::damage::DamageType,
        source: Option<&dyn EntityBase>,
        cause: Option<&dyn EntityBase>,
    ) {
        if self.is_digging_or_emerging() {
            return;
        }
        if let Some(attacker) = cause.or(source)
            && attacker.get_living_entity().is_some()
            && attacker.get_entity().entity_id != self.mob_entity.living_entity.entity.entity_id
        {
            self.increase_anger_at(attacker, HURT_ANGER);
        }
    }

    /// Vanilla `AngerManagement.tick`: every 20 ticks each suspect's anger drops by one.
    fn mob_tick(&self, _caller: &dyn EntityBase) {
        if self.mob_entity.living_entity.entity.tick_count.load(Ordering::Relaxed) % 20 == 0 {
            self.suspects
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .retain(|_, anger| {
                    *anger -= 1;
                    *anger > 1
                });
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
