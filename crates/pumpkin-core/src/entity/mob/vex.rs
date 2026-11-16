use std::sync::atomic::{AtomicBool, AtomicI32, Ordering::Relaxed};
use std::sync::{Arc, Weak};

use pumpkin_data::damage::DamageType;
use pumpkin_data::entity::EntityType;
use pumpkin_nbt::compound::NbtCompound;

use crate::entity::ai::behavior::hunting::{self, Hunt};
use crate::entity::ai::target_match::TargetMatch;
use crate::entity::mob::raider;
use crate::entity::{
    Entity, EntityBase,
    ai::goal::{
        look_around::RandomLookAroundGoal, look_at_entity::LookAtEntityGoal,
        melee_attack::MeleeAttackGoal, swim::SwimGoal, wander_around::WanderAroundGoal,
    },
    mob::{Mob, MobEntity},
};

const VEX_HUNTS: &[Hunt] = &[Hunt::new(3, TargetMatch::Type(&EntityType::PLAYER), true)];

/// Vanilla `Vex.tick`: once the life runs out, a starve hit every 20 ticks.
const LIFE_DAMAGE_INTERVAL: i32 = 20;

pub struct VexEntity {
    pub mob_entity: MobEntity,
    has_limited_life: AtomicBool,
    limited_life_ticks: AtomicI32,
}

impl VexEntity {
    pub fn new(entity: Entity) -> Arc<Self> {
        let mob_entity = MobEntity::new(entity);
        let vex = Self {
            mob_entity,
            has_limited_life: AtomicBool::new(false),
            limited_life_ticks: AtomicI32::new(0),
        };
        let mob_arc = Arc::new(vex);
        let mob_weak: Weak<dyn Mob> = {
            let mob_arc: Arc<dyn Mob> = mob_arc.clone();
            Arc::downgrade(&mob_arc)
        };

        {
            let goal_selector = &mob_arc.mob_entity.goals_selector;

            goal_selector.add_goal(0, Box::new(SwimGoal::default()));
            goal_selector.add_goal(4, Box::new(MeleeAttackGoal::new(1.0, true)));
            goal_selector.add_goal(5, Box::new(WanderAroundGoal::new(1.0)));
            goal_selector.add_goal(
                6,
                LookAtEntityGoal::with_default(mob_weak.clone(), &EntityType::PLAYER, 8.0),
            );
            goal_selector.add_goal(7, Box::new(RandomLookAroundGoal::default()));

            let target_selector = &mob_arc.mob_entity.target_selector;
            target_selector.add_goal(1, raider::revenge_goal());
            // TODO: VexCopyOwnerTargetGoal at 2.
            hunting::apply(target_selector, &mob_arc.mob_entity, VEX_HUNTS);
        };

        mob_arc
    }
}

impl Mob for VexEntity {
    fn get_mob_entity(&self) -> &MobEntity {
        &self.mob_entity
    }

    fn mob_tick(&self, caller: &dyn EntityBase) {
        if self.has_limited_life.load(Relaxed)
            && self.limited_life_ticks.fetch_sub(1, Relaxed) - 1 <= 0
        {
            self.limited_life_ticks.store(LIFE_DAMAGE_INTERVAL, Relaxed);
            caller.damage(caller, 1.0, DamageType::STARVE);
        }
    }

    fn mob_write_nbt(&self, nbt: &mut NbtCompound) {
        if self.has_limited_life.load(Relaxed) {
            nbt.put_int("life_ticks", self.limited_life_ticks.load(Relaxed));
        }
    }

    fn mob_read_nbt(&self, nbt: &NbtCompound) {
        if let Some(ticks) = nbt.get_int("life_ticks") {
            self.has_limited_life.store(true, Relaxed);
            self.limited_life_ticks.store(ticks, Relaxed);
        }
    }
}
