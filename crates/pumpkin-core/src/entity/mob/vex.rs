use std::sync::atomic::{AtomicBool, AtomicI32, Ordering::Relaxed};
use std::sync::{Arc, Weak};

use crossbeam::atomic::AtomicCell;
use pumpkin_data::damage::DamageType;
use pumpkin_data::data_component_impl::EquipmentSlot;
use pumpkin_data::entity::EntityType;
use pumpkin_data::item::Item;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::sound::Sound;
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_nbt::tag::NbtTag;
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::math::vector3::Vector3;
use rand::RngExt;

use crate::entity::ai::behavior::hunting::{self, Hunt};
use crate::entity::ai::control::{Control, LookControlTrait, MoveControlTrait};
use crate::entity::ai::goal::to_goal_ticks;
use crate::entity::ai::goal::track_target::TrackTargetGoal;
use crate::entity::ai::goal::{Controls, Goal};
use crate::entity::ai::target_match::TargetMatch;
use crate::entity::ai::target_predicate::TargetPredicate;
use crate::entity::mob::raider;
use crate::entity::projectile::owner::EntityReference;
use crate::entity::{
    Entity, EntityBase,
    ai::goal::{look_at_entity::LookAtEntityGoal, swim::SwimGoal},
    mob::{Mob, MobEntity, equipment::RegionalDifficulty, spawn},
};
use crate::plugin::api::events::entity::entity_target::TargetReason;
use crate::world::World;

const VEX_HUNTS: &[Hunt] = &[Hunt::new(3, TargetMatch::Type(&EntityType::PLAYER), true)];

/// Vanilla `Vex.TICKS_PER_FLAP`.
const TICKS_PER_FLAP: i32 = 4;

/// Vanilla `VexMoveControl`: no navigation, it accelerates straight at the wanted position.
#[derive(Default)]
struct VexMoveControl {
    wanted: Vector3<f64>,
    speed_modifier: f64,
    moving: bool,
}

impl Control for VexMoveControl {}

impl MoveControlTrait for VexMoveControl {
    fn tick(&mut self, mob: &dyn Mob) {
        if !self.moving {
            return;
        }
        let mob_entity = mob.get_mob_entity();
        let entity = &mob_entity.living_entity.entity;
        let delta = self.wanted - entity.pos.load();
        let length = delta.length();
        let bounding_box = entity.bounding_box.load();
        let size = (bounding_box.max.x - bounding_box.min.x + bounding_box.max.y
            - bounding_box.min.y
            + bounding_box.max.z
            - bounding_box.min.z)
            / 3.0;
        let velocity = entity.velocity.load();
        if length < size {
            self.moving = false;
            entity.velocity.store(velocity * 0.5);
            return;
        }
        let velocity = velocity + delta * (self.speed_modifier * 0.05 / length);
        entity.velocity.store(velocity);
        let (x, z) = mob_entity
            .get_target()
            .map_or((velocity.x, velocity.z), |target| {
                let target_pos = target.get_entity().pos.load();
                let pos = entity.pos.load();
                (target_pos.x - pos.x, target_pos.z - pos.z)
            });
        let yaw = -(x.atan2(z) as f32).to_degrees();
        entity.yaw.store(yaw);
        entity.body_yaw.store(yaw);
    }

    fn set_wanted_position(&mut self, x: f64, y: f64, z: f64, speed_modifier: f64) {
        self.wanted = Vector3::new(x, y, z);
        self.speed_modifier = speed_modifier;
        self.moving = true;
    }

    fn has_wanted(&self) -> bool {
        self.moving
    }

    fn get_speed_modifier(&self) -> f64 {
        self.speed_modifier
    }

    fn get_wanted_position(&self) -> Vector3<f64> {
        self.wanted
    }
}

fn has_wanted(mob: &dyn Mob) -> bool {
    mob.get_mob_entity()
        .move_control
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .has_wanted()
}

fn set_wanted(mob: &dyn Mob, position: Vector3<f64>, speed: f64) {
    mob.get_mob_entity()
        .move_control
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .set_wanted_position(position.x, position.y, position.z, speed);
}

fn living_target(mob: &dyn Mob) -> Option<Arc<dyn EntityBase>> {
    mob.get_mob_entity()
        .get_target()
        .filter(|target| target.get_entity().is_alive())
}

/// Vanilla `VexChargeAttackGoal`.
#[derive(Default)]
struct ChargeAttackGoal;

impl Goal for ChargeAttackGoal {
    fn can_start(&mut self, mob: &dyn Mob) -> bool {
        let Some(target) = living_target(mob) else {
            return false;
        };
        !has_wanted(mob)
            && mob.get_random().random_range(0..to_goal_ticks(7)) == 0
            && mob
                .get_entity()
                .pos
                .load()
                .squared_distance_to_vec(&target.get_entity().pos.load())
                > 4.0
    }

    fn should_continue(&mut self, mob: &dyn Mob) -> bool {
        has_wanted(mob)
            && mob
                .cast_any()
                .downcast_ref::<VexEntity>()
                .is_some_and(VexEntity::is_charging)
            && living_target(mob).is_some()
    }

    fn start(&mut self, mob: &dyn Mob) {
        if let Some(target) = mob.get_mob_entity().get_target() {
            set_wanted(mob, target.get_entity().get_eye_pos(), 1.0);
        }
        if let Some(vex) = mob.cast_any().downcast_ref::<VexEntity>() {
            vex.set_charging(true);
        }
        mob.play_entity_sound(Sound::EntityVexCharge, 1.0, 1.0);
    }

    fn stop(&mut self, mob: &dyn Mob) {
        if let Some(vex) = mob.cast_any().downcast_ref::<VexEntity>() {
            vex.set_charging(false);
        }
    }

    fn should_run_every_tick(&self) -> bool {
        true
    }

    fn tick(&mut self, mob: &dyn Mob) {
        let Some(target) = mob.get_mob_entity().get_target() else {
            return;
        };
        let entity = mob.get_entity();
        let target_entity = target.get_entity();
        if entity
            .bounding_box
            .load()
            .intersects(&target_entity.bounding_box.load())
        {
            mob.do_hurt_target(target.as_ref());
            if let Some(vex) = mob.cast_any().downcast_ref::<VexEntity>() {
                vex.set_charging(false);
            }
        } else if entity
            .pos
            .load()
            .squared_distance_to_vec(&target_entity.pos.load())
            < 9.0
        {
            set_wanted(mob, target_entity.get_eye_pos(), 1.0);
        }
    }

    fn controls(&self) -> Controls {
        Controls::MOVE
    }
}

/// Vanilla `VexRandomMoveGoal`: drifts to empty cells around the bound origin.
#[derive(Default)]
struct RandomMoveGoal;

impl Goal for RandomMoveGoal {
    fn can_start(&mut self, mob: &dyn Mob) -> bool {
        !has_wanted(mob) && mob.get_random().random_range(0..to_goal_ticks(7)) == 0
    }

    fn should_continue(&mut self, _mob: &dyn Mob) -> bool {
        false
    }

    fn tick(&mut self, mob: &dyn Mob) {
        let Some(vex) = mob.cast_any().downcast_ref::<VexEntity>() else {
            return;
        };
        let entity = mob.get_entity();
        let origin = vex
            .bound_origin
            .load()
            .unwrap_or_else(|| entity.block_pos.load());
        let world = entity.world.load();
        let mut random = mob.get_random();
        for _ in 0..3 {
            let pos = BlockPos::new(
                origin.0.x + random.random_range(0..15) - 7,
                origin.0.y + random.random_range(0..11) - 5,
                origin.0.z + random.random_range(0..15) - 7,
            );
            if !world.get_block_state(&pos).is_air() {
                continue;
            }
            let center = Vector3::new(
                f64::from(pos.0.x) + 0.5,
                f64::from(pos.0.y) + 0.5,
                f64::from(pos.0.z) + 0.5,
            );
            set_wanted(mob, center, 0.25);
            if mob.get_mob_entity().get_target().is_none() {
                mob.get_mob_entity()
                    .look_control
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .look_at_with_range(center.x, center.y, center.z, 180.0, 20.0);
            }
            break;
        }
    }

    fn controls(&self) -> Controls {
        Controls::MOVE
    }
}

/// Vanilla `Vex.tick`: once the life runs out, a starve hit every 20 ticks.
const LIFE_DAMAGE_INTERVAL: i32 = 20;

pub struct VexEntity {
    pub mob_entity: MobEntity,
    has_limited_life: AtomicBool,
    limited_life_ticks: AtomicI32,
    /// The mob that summoned this vex.
    owner: EntityReference,
    charging: AtomicBool,
    /// Vanilla `boundOrigin`, the centre of the random drifting.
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
            charging: AtomicBool::new(false),
            bound_origin: AtomicCell::new(None),
        };
        let mob_arc = Arc::new(vex);
        let mob_weak: Weak<dyn Mob> = {
            let mob_arc: Arc<dyn Mob> = mob_arc.clone();
            Arc::downgrade(&mob_arc)
        };

        *mob_arc
            .mob_entity
            .move_control
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) =
            Box::new(VexMoveControl::default());

        {
            let goal_selector = &mob_arc.mob_entity.goals_selector;

            goal_selector.add_goal(0, Box::new(SwimGoal::default()));
            goal_selector.add_goal(4, Box::new(ChargeAttackGoal));
            goal_selector.add_goal(8, Box::new(RandomMoveGoal));
            goal_selector.add_goal(
                9,
                Box::new(LookAtEntityGoal::new(
                    mob_weak.clone(),
                    &EntityType::PLAYER,
                    3.0,
                    1.0,
                    false,
                )),
            );
            goal_selector.add_goal(
                10,
                Box::new(LookAtEntityGoal::matching(
                    mob_weak.clone(),
                    TargetMatch::Mob,
                    8.0,
                    0.02,
                    false,
                )),
            );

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

    pub fn is_charging(&self) -> bool {
        self.charging.load(Relaxed)
    }

    pub fn set_charging(&self, charging: bool) {
        self.charging.store(charging, Relaxed);
        self.mob_entity.living_entity.entity.set_synced_data(
            pumpkin_data::tracked_data::vex::DATA_FLAGS_ID,
            i8::from(charging),
        );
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

    fn get_ambient_sound(&self) -> Option<Sound> {
        Some(Sound::EntityVexAmbient)
    }

    fn mob_is_flapping(&self) -> bool {
        self.mob_entity
            .living_entity
            .entity
            .tick_count
            .load(Relaxed)
            % TICKS_PER_FLAP
            == 0
    }

    /// Vanilla `Vex.populateDefaultEquipmentSlots`: an iron sword that never drops.
    fn finalize_spawn(
        &self,
        world: &Arc<World>,
        _reason: spawn::EntitySpawnReason,
        group_data: Option<spawn::SpawnGroupData>,
    ) -> Option<spawn::SpawnGroupData> {
        self.mob_entity.set_item_slot(
            &EquipmentSlot::MAIN_HAND,
            ItemStack::new(1, &Item::IRON_SWORD),
        );
        self.mob_entity
            .living_entity
            .equipment_drop_chances
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(EquipmentSlot::MAIN_HAND, 0.0);
        let difficulty = RegionalDifficulty::at(world, self.get_entity().pos.load());
        self.enchant_spawned_weapon(&difficulty);
        self.default_finalize_spawn(world, group_data)
    }

    /// Vanilla `Vex.tick` runs the whole tick with `noPhysics` and no gravity.
    fn post_tick(&self) {
        self.mob_entity
            .living_entity
            .entity
            .no_physics
            .store(false, Relaxed);
    }

    fn mob_tick(&self, caller: &dyn EntityBase) {
        let entity = &self.mob_entity.living_entity.entity;
        entity.no_physics.store(true, Relaxed);
        if !entity.has_no_gravity() {
            entity.set_has_no_gravity(true);
        }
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
