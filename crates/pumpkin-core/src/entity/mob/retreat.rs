//! The `AVOID` activity of hoglins and piglins: an outnumbered (or baby) mob walks away.

use std::sync::{Arc, Mutex, PoisonError};

use pumpkin_data::attributes::Attributes;
use pumpkin_data::entity::EntityType;
use rand::RngExt;
use uuid::Uuid;

use crate::entity::EntityBase;
use crate::entity::ai::goal::{Controls, Goal};
use crate::entity::ai::pathfinder::NavigatorGoal;
use crate::entity::ai::util::land_random_pos;
use crate::entity::mob::Mob;
use crate::entity::mob::piglin::PiglinEntity;
use crate::world::World;

/// `RETREAT_DURATION`: 5 to 20 seconds.
#[must_use]
pub fn retreat_ticks() -> i32 {
    rand::rng().random_range(100..=400)
}

/// Brain memory `avoid_target` with its expiry (in the owner's tick count).
#[derive(Default)]
pub struct AvoidMemory(Mutex<Option<(Uuid, i32)>>);

impl AvoidMemory {
    pub fn set(&self, owner: &dyn EntityBase, threat: &dyn EntityBase, ticks: i32) {
        let now = owner
            .get_entity()
            .tick_count
            .load(std::sync::atomic::Ordering::Relaxed);
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) =
            Some((threat.get_entity().entity_uuid, now.saturating_add(ticks)));
    }

    pub fn clear(&self) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }

    #[must_use]
    pub fn is_set(&self) -> bool {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some()
    }

    /// The living threat, forgetting it once expired or gone.
    #[must_use]
    pub fn get(&self, owner: &dyn EntityBase) -> Option<Arc<dyn EntityBase>> {
        let entity = owner.get_entity();
        let now = entity.tick_count.load(std::sync::atomic::Ordering::Relaxed);
        let (uuid, until) = (*self.0.lock().unwrap_or_else(PoisonError::into_inner))?;
        let threat = (now < until)
            .then(|| resolve(&entity.world.load(), uuid))
            .flatten()
            .filter(|threat| threat.get_entity().is_alive());
        if threat.is_none() {
            self.clear();
        }
        threat
    }
}

#[must_use]
pub fn resolve(world: &World, uuid: Uuid) -> Option<Arc<dyn EntityBase>> {
    if let Some(player) = world.get_player_by_uuid(uuid) {
        let player: Arc<dyn EntityBase> = player;
        return Some(player);
    }
    world.get_entity_by_uuid(uuid)
}

fn is_adult(entity: &dyn EntityBase) -> bool {
    entity
        .cast_any()
        .downcast_ref::<PiglinEntity>()
        .map_or_else(
            || {
                entity
                    .get_living_entity()
                    .is_some_and(|living| !living.is_baby())
            },
            |piglin| !piglin.is_baby(),
        )
}

/// Adults of `types` the mob sees within its follow range, itself excluded.
#[must_use]
pub fn visible_adults(mob: &dyn Mob, types: &[&'static EntityType]) -> Vec<Arc<dyn EntityBase>> {
    let living = &mob.get_mob_entity().living_entity;
    let range = living.get_attribute_value(&Attributes::FOLLOW_RANGE);
    let search = living.entity.bounding_box.load().expand_all(range);
    let own_id = living.entity.entity_id;
    living
        .entity
        .world
        .load()
        .get_entities_at_box(&search)
        .into_iter()
        .filter(|other| {
            let entity = other.get_entity();
            entity.entity_id != own_id
                && types.contains(&entity.entity_type)
                && entity.is_alive()
                && is_adult(other.as_ref())
                && mob.has_line_of_sight(entity)
        })
        .collect()
}

/// `BehaviorUtils.getNearestTarget` over the candidates.
#[must_use]
pub fn nearest(
    owner: &dyn EntityBase,
    candidates: impl IntoIterator<Item = Arc<dyn EntityBase>>,
) -> Option<Arc<dyn EntityBase>> {
    let pos = owner.get_entity().pos.load();
    candidates.into_iter().min_by(|a, b| {
        let a = pos.squared_distance_to_vec(&a.get_entity().pos.load());
        let b = pos.squared_distance_to_vec(&b.get_entity().pos.load());
        a.total_cmp(&b)
    })
}

/// `SetWalkTargetAwayFrom.entity(AVOID_TARGET, speed, distance)`.
pub struct RetreatGoal {
    threat: fn(&dyn Mob) -> Option<Arc<dyn EntityBase>>,
    speed: f64,
    distance: f64,
}

impl RetreatGoal {
    #[must_use]
    pub const fn new(
        threat: fn(&dyn Mob) -> Option<Arc<dyn EntityBase>>,
        speed: f64,
        distance: f64,
    ) -> Self {
        Self {
            threat,
            speed,
            distance,
        }
    }
}

impl Goal for RetreatGoal {
    fn can_start(&mut self, mob: &dyn Mob) -> bool {
        (self.threat)(mob).is_some()
    }

    fn start(&mut self, mob: &dyn Mob) {
        mob.get_mob_entity().steered().navigator().stop();
    }

    fn tick(&mut self, mob: &dyn Mob) {
        let Some(threat) = (self.threat)(mob) else {
            return;
        };
        if !mob.is_navigator_idle() {
            return;
        }
        let pos = mob.get_entity().pos.load();
        let away = threat.get_entity().pos.load();
        if pos.squared_distance_to_vec(&away) >= self.distance * self.distance {
            return;
        }
        if let Some(target) = (0..10).find_map(|_| land_random_pos::get_pos_away(mob, 16, 7, away))
        {
            mob.get_mob_entity()
                .steered()
                .navigator()
                .set_progress(NavigatorGoal::new(pos, target, self.speed));
        }
    }

    fn controls(&self) -> Controls {
        Controls::MOVE
    }
}
