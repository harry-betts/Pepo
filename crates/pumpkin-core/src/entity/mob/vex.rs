use std::sync::atomic::{AtomicBool, AtomicI32, Ordering::Relaxed};
use std::sync::{Arc, Weak};

use crossbeam::atomic::AtomicCell;
use pumpkin_data::damage::DamageType;
use pumpkin_data::entity::EntityType;
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_nbt::tag::NbtTag;
use pumpkin_util::math::position::BlockPos;

use crate::entity::ai::behavior::hunting::{self, Hunt};
use crate::entity::ai::goal::track_target::TrackTargetGoal;
use crate::entity::ai::goal::{Controls, Goal};
use crate::entity::ai::target_match::TargetMatch;
use crate::entity::ai::target_predicate::TargetPredicate;
use crate::entity::mob::raider;
use crate::entity::projectile::owner::EntityReference;
use crate::entity::{
    Entity, EntityBase,
    ai::goal::{
        look_around::RandomLookAroundGoal, look_at_entity::LookAtEntityGoal,
        melee_attack::MeleeAttackGoal, swim::SwimGoal, wander_around::WanderAroundGoal,
    },
    mob::{Mob, MobEntity},
};
use crate::plugin::api::events::entity::entity_target::TargetReason;

const VEX_HUNTS: &[Hunt] = &[Hunt::new(3, TargetMatch::Type(&EntityType::PLAYER), true)];

/// Vanilla `Vex.tick`: once the life runs out, a starve hit every 20 ticks.
const LIFE_DAMAGE_INTERVAL: i32 = 20;

pub struct VexEntity {
    pub mob_entity: MobEntity,
    has_limited_life: AtomicBool,
    limited_life_ticks: AtomicI32,
    /// The mob that summoned this vex.
    owner: EntityReference,
    /// Vanilla `boundOrigin`. Saved, but no goal wanders around it yet.
    bound_origin: AtomicCell<Option<BlockPos>>,
}

fn owner_target(mob: &dyn Mob) -> Option<Arc<dyn EntityBase>> {
    let vex = mob.cast_any().downcast_ref::<VexEntity>()?;
    let world = vex.mob_entity.living_entity.entity.world.load();
    let owner = vex.owner.get(&world)?;
    let target = owner.get_mob()?.get_mob_entity().get_target();
    target
}

/// Vanilla `VexCopyOwnerTargetGoal`.
struct CopyOwnerTargetGoal {
    track: TrackTargetGoal,
}

impl Goal for CopyOwnerTargetGoal {
    fn can_start(&mut self, mob: &dyn Mob) -> bool {
        let Some(target) = owner_target(mob) else {
            return false;
        };
        let world = mob.get_entity().world.load();
        TargetPredicate::create_non_attackable()
            .ignore_visibility()
            .ignore_distance_scaling_factor()
            .test(&world, Some(mob), target.as_ref())
    }

    fn should_continue(&mut self, mob: &dyn Mob) -> bool {
        self.track.should_continue(mob)
    }

    fn start(&mut self, mob: &dyn Mob) {
        self.track
            .start_targeting(mob, owner_target(mob), TargetReason::Unknown);
        self.track.start(mob);
    }

    fn stop(&mut self, mob: &dyn Mob) {
        self.track.stop(mob);
    }

    fn controls(&self) -> Controls {
        self.track.controls()
    }
}

impl VexEntity {
    pub fn new(entity: Entity) -> Arc<Self> {
        let mob_entity = MobEntity::new(entity);
        let vex = Self {
            mob_entity,
            has_limited_life: AtomicBool::new(false),
            limited_life_ticks: AtomicI32::new(0),
            owner: EntityReference::none(),
            bound_origin: AtomicCell::new(None),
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
            target_selector.add_goal(
                2,
                Box::new(CopyOwnerTargetGoal {
                    track: TrackTargetGoal::with_default(false),
                }),
            );
            hunting::apply(target_selector, &mob_arc.mob_entity, VEX_HUNTS);
        };

        mob_arc
    }

    pub fn set_owner(&self, owner: &Entity) {
        self.owner.set(Some(owner));
    }

    pub fn set_bound_origin(&self, origin: BlockPos) {
        self.bound_origin.store(Some(origin));
    }

    pub fn set_limited_life(&self, ticks: i32) {
        self.has_limited_life.store(true, Relaxed);
        self.limited_life_ticks.store(ticks, Relaxed);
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
        if let Some(origin) = self.bound_origin.load() {
            nbt.put(
                "bound_pos",
                NbtTag::IntArray(vec![origin.0.x, origin.0.y, origin.0.z]),
            );
        }
        if self.has_limited_life.load(Relaxed) {
            nbt.put_int("life_ticks", self.limited_life_ticks.load(Relaxed));
        }
        self.owner.write_nbt(nbt, "owner");
    }

    fn mob_read_nbt(&self, nbt: &NbtCompound) {
        if let Some(&[x, y, z]) = nbt.get_int_array("bound_pos") {
            self.bound_origin.store(Some(BlockPos::new(x, y, z)));
        }
        if let Some(ticks) = nbt.get_int("life_ticks") {
            self.set_limited_life(ticks);
        }
        self.owner.read_nbt(nbt, "owner");
    }
}
