use std::sync::atomic::Ordering;
use std::sync::{Arc, Weak};

use pumpkin_data::entity::EntityType;
use pumpkin_data::{damage::DamageType, sound::Sound};
use pumpkin_util::math::vector3::Vector3;
use rand::RngExt;

use crate::entity::ai::behavior::hunting::{self, Hunt};
use crate::entity::ai::target_match::TargetMatch;
use crate::entity::custom_sound::CustomSound;
use crate::entity::living::LivingEntity;
use crate::entity::{
    Entity, EntityBase,
    ai::goal::{
        look_around::RandomLookAroundGoal, look_at_entity::LookAtEntityGoal, swim::SwimGoal,
        wander_around::WanderAroundGoal,
    },
    mob::{Mob, MobEntity},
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

/// Vanilla `Guardian.aiStep` for a guardian out of water: it flops with a random hop.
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
    entity.on_ground.store(false, Ordering::Relaxed);
}

pub struct GuardianEntity {
    pub mob_entity: MobEntity,
}

impl GuardianEntity {
    pub fn new(entity: Entity) -> Arc<Self> {
        let mob_entity = MobEntity::new(entity);
        let guardian = Self { mob_entity };
        let mob_arc = Arc::new(guardian);
        let mob_weak: Weak<dyn Mob> = {
            let mob_arc: Arc<dyn Mob> = mob_arc.clone();
            Arc::downgrade(&mob_arc)
        };

        {
            let goal_selector = &mob_arc.mob_entity.goals_selector;

            goal_selector.add_goal(0, Box::new(SwimGoal::default()));
            goal_selector.add_goal(
                3,
                Box::new(crate::entity::ai::goal::guardian_attack::GuardianAttackGoal::new(false)),
            );
            goal_selector.add_goal(4, Box::new(WanderAroundGoal::new(1.0)));
            goal_selector.add_goal(
                5,
                LookAtEntityGoal::with_default(mob_weak.clone(), &EntityType::PLAYER, 8.0),
            );
            goal_selector.add_goal(6, Box::new(RandomLookAroundGoal::default()));

            let target_selector = &mob_arc.mob_entity.target_selector;
            hunting::apply(target_selector, &mob_arc.mob_entity, GUARDIAN_HUNTS);
        };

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
        flop_on_land(&self.mob_entity.living_entity.entity);
    }

    /// Vanilla `Guardian.aiStep` runs for NoAI guardians too: a guardian in water has its air supply refilled at once.
    fn post_tick(&self) {
        let entity = &self.mob_entity.living_entity.entity;
        if entity.is_alive() && entity.touching_water.load(Ordering::Relaxed) {
            entity.set_air_supply(300);
        }
    }

    /// Vanilla `Guardian.hurtServer`: the attacker is hurt by `damageSources().thorns(this)`, whose causing and
    /// direct entity is the guardian itself.
    fn on_damage_with_context(
        &self,
        _damage_type: DamageType,
        source: Option<&dyn EntityBase>,
        _cause: Option<&dyn EntityBase>,
    ) -> bool {
        if let Some(src) = source
            && let Some(living) = src.get_living_entity()
        {
            let entity = &self.mob_entity.living_entity.entity;
            let guardian = entity.world.load().get_entity_by_id(entity.entity_id);
            let _ = living.damage_with_context(
                src,
                2.0,
                DamageType::THORNS,
                None,
                guardian.as_deref(),
                guardian.as_deref(),
            );
        }
        true
    }
}
