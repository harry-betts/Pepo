use std::sync::{
    Arc, Mutex, Weak,
    atomic::{AtomicI32, AtomicU8, Ordering},
};

use pumpkin_data::BlockState;
use pumpkin_data::damage::DamageType;
use pumpkin_data::entity::EntityType;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::tag::{self, Taggable};
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_nbt::tag::NbtTag;
use pumpkin_util::math::position::BlockPos;

use crate::block::entities::beehive::BeehiveBlockEntity;
use crate::entity::ai::behavior::hunting::{self, Hunt};
use crate::entity::ai::target_match::TargetMatch;
use crate::entity::{
    Entity, EntityBase,
    ageable::{AgeableData, AgeableMob},
    ai::control::{
        Control, LookControlTrait, flying_move_control::FlyingMoveControl,
        look_control::LookControl,
    },
    ai::goal::{
        Controls, Goal,
        active_target::TargetCondition, breed::BreedGoal, follow_parent::FollowParentGoal,
        look_around::RandomLookAroundGoal, look_at_entity::LookAtEntityGoal,
        melee_attack::MeleeAttackGoal, reset_universal_anger::ResetUniversalAngerGoal,
        revenge::RevengeGoal, swim::SwimGoal, tempt::TemptGoal, wander_around::WanderAroundGoal,
    },
    ai::pathfinder::{Navigator, NavigatorGoal},
    mob::{
        Mob, MobEntity,
        neutral::{NeutralData, NeutralMob},
    },
    passive::animal::Animal,
    player::Player,
};

pub const FLAG_ROLL: u8 = 2;
pub const FLAG_HAS_STUNG: u8 = 4;
pub const FLAG_HAS_NECTAR: u8 = 8;

/// Vanilla `Bee.TICKS_PER_FLAP`, `Mth.ceil(1.4959966F)`.
const TICKS_PER_FLAP: i32 = 2;

fn is_angry(mob: &dyn Mob) -> bool {
    mob.as_neutral().is_some_and(NeutralMob::is_angry)
}

/// Angry and still holding its stinger.
fn can_sting(mob: &dyn Mob) -> bool {
    is_angry(mob)
        && !mob
            .cast_any()
            .downcast_ref::<BeeEntity>()
            .is_some_and(BeeEntity::has_stung)
}

const TICKS_WITHOUT_NECTAR_BEFORE_GOING_HOME: i32 = 3600;
const STING_DEATH_COUNTDOWN: i32 = 1200;
const TOO_FAR_DISTANCE: i32 = 48;
const HIVE_CLOSE_ENOUGH_DISTANCE: f64 = 2.0;
const PATHFIND_TO_HIVE_WHEN_CLOSER_THAN: i32 = 16;
const HIVE_SEARCH_DISTANCE: i32 = 20;
const COOLDOWN_BEFORE_LOCATING_NEW_HIVE: i32 = 200;
const MAX_TRAVELLING_TICKS: i32 = 2400;
const MAX_BLACKLISTED_TARGETS: usize = 3;
const UNDER_WATER_DROWN_TICKS: i32 = 20;

fn bee_of(mob: &dyn Mob) -> Option<&BeeEntity> {
    mob.cast_any().downcast_ref::<BeeEntity>()
}

fn read_block_pos(nbt: &NbtCompound, key: &str) -> Option<BlockPos> {
    nbt.get_int_array(key)
        .and_then(|a| (a.len() == 3).then(|| BlockPos::new(a[0], a[1], a[2])))
}

fn write_block_pos(nbt: &mut NbtCompound, key: &str, pos: Option<BlockPos>) {
    if let Some(pos) = pos {
        nbt.put(key, NbtTag::IntArray(vec![pos.0.x, pos.0.y, pos.0.z]));
    }
}

const BEE_HUNTS: &[Hunt] = &[Hunt::new(2, TargetMatch::Type(&EntityType::PLAYER), true)
    .when(TargetCondition::AngryAt)
    .gated_by(can_sting)];

pub struct BeeEntity {
    pub mob_entity: MobEntity,
    pub ageable_data: AgeableData,
    pub neutral_data: NeutralData,
    pub flags: AtomicU8,
    pub ticks_without_nectar: AtomicI32,
    pub cannot_enter_hive_ticks: AtomicI32,
    pub crops_grown_since_pollination: AtomicI32,
    pub time_since_sting: AtomicI32,
    pub under_water_ticks: AtomicI32,
    pub remaining_cooldown_before_locating_new_hive: AtomicI32,
    pub remaining_cooldown_before_locating_new_flower: AtomicI32,
    pub hive_pos: Mutex<Option<BlockPos>>,
    pub saved_flower_pos: Mutex<Option<BlockPos>>,
    /// Hives the bee failed to reach, shared by `BeeGoToHiveGoal` and `BeeLocateHiveGoal`.
    pub blacklisted_hives: Mutex<Vec<BlockPos>>,
}

impl BeeEntity {
    pub fn new(entity: Entity) -> Arc<Self> {
        let mut mob_entity = MobEntity::new(entity);
        *mob_entity
            .move_control
            .get_mut()
            .unwrap_or_else(std::sync::PoisonError::into_inner) =
            Box::new(FlyingMoveControl::new(20, true));
        *mob_entity
            .look_control
            .get_mut()
            .unwrap_or_else(std::sync::PoisonError::into_inner) =
            Box::new(BeeLookControl::default());
        let navigator = mob_entity
            .navigator
            .get_mut()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *navigator = Navigator::flying();
        navigator.set_can_open_doors(false);
        navigator.set_can_float(false);
        navigator.set_required_path_length(48.0);
        let bee = Self {
            mob_entity,
            ageable_data: AgeableData::default(),
            neutral_data: NeutralData::default(),
            flags: AtomicU8::new(0),
            ticks_without_nectar: AtomicI32::new(0),
            cannot_enter_hive_ticks: AtomicI32::new(0),
            crops_grown_since_pollination: AtomicI32::new(0),
            time_since_sting: AtomicI32::new(0),
            under_water_ticks: AtomicI32::new(0),
            remaining_cooldown_before_locating_new_hive: AtomicI32::new(
                rand::random_range(20..=60),
            ),
            remaining_cooldown_before_locating_new_flower: AtomicI32::new(
                rand::random_range(20..=60),
            ),
            hive_pos: Mutex::new(None),
            saved_flower_pos: Mutex::new(None),
            blacklisted_hives: Mutex::new(Vec::new()),
        };
        let mob_arc = Arc::new(bee);
        let mob_weak: Weak<dyn Mob> = {
            let mob_arc: Arc<dyn Mob> = mob_arc.clone();
            Arc::downgrade(&mob_arc)
        };

        {
            let goal_selector = &mob_arc.mob_entity.goals_selector;

            goal_selector.add_goal(
                0,
                Box::new(MeleeAttackGoal::new(1.4, true).gated_by(can_sting)),
            );
            goal_selector.add_goal(1, Box::new(BeeEnterHiveGoal));
            goal_selector.add_goal(2, BreedGoal::new(1.0));
            goal_selector.add_goal(3, Box::new(TemptGoal::new(1.25, &[], false)));
            goal_selector.add_goal(3, Box::new(ValidateHiveGoal::new()));
            goal_selector.add_goal(5, Box::new(FollowParentGoal::new(1.25)));
            goal_selector.add_goal(5, Box::new(BeeLocateHiveGoal));
            goal_selector.add_goal(5, Box::new(BeeGoToHiveGoal::default()));
            goal_selector.add_goal(8, Box::new(WanderAroundGoal::new(1.0)));
            goal_selector.add_goal(9, Box::new(SwimGoal::default()));
            goal_selector.add_goal(
                10,
                LookAtEntityGoal::with_default(mob_weak, &EntityType::PLAYER, 6.0),
            );
            goal_selector.add_goal(11, Box::new(RandomLookAroundGoal::default()));
        };

        {
            let target_selector = &mob_arc.mob_entity.target_selector;

            // Vanilla BeeHurtByOtherGoal.
            target_selector.add_goal(
                1,
                Box::new(
                    RevengeGoal::new(true)
                        .alerting_others()
                        .alerting_in_sight()
                        .continuing_while(is_angry),
                ),
            );
            hunting::apply(target_selector, &mob_arc.mob_entity, BEE_HUNTS);
            target_selector.add_goal(3, ResetUniversalAngerGoal::new(true));
        };

        mob_arc
    }

    #[must_use]
    pub fn has_flag(&self, flag: u8) -> bool {
        (self.flags.load(Ordering::Relaxed) & flag) != 0
    }

    pub fn set_flag(&self, flag: u8, val: bool) {
        let current = self.flags.load(Ordering::Relaxed);
        let new_flags = if val { current | flag } else { current & !flag };
        self.flags.store(new_flags, Ordering::Relaxed);
        let entity = self.get_entity();
        entity.set_synced_data(
            pumpkin_data::tracked_data::bee::DATA_FLAGS_ID,
            new_flags as i8,
        );
    }

    #[must_use]
    pub fn has_nectar(&self) -> bool {
        self.has_flag(FLAG_HAS_NECTAR)
    }

    pub fn set_has_nectar(&self, val: bool) {
        self.set_flag(FLAG_HAS_NECTAR, val);
    }

    #[must_use]
    pub fn has_stung(&self) -> bool {
        self.has_flag(FLAG_HAS_STUNG)
    }

    pub fn set_has_stung(&self, val: bool) {
        self.set_flag(FLAG_HAS_STUNG, val);
    }

    #[must_use]
    pub fn is_rolling(&self) -> bool {
        self.has_flag(FLAG_ROLL)
    }

    pub fn set_rolling(&self, val: bool) {
        self.set_flag(FLAG_ROLL, val);
    }

    #[must_use]
    pub fn hive_pos(&self) -> Option<BlockPos> {
        *self
            .hive_pos
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub fn set_hive_pos(&self, pos: Option<BlockPos>) {
        *self
            .hive_pos
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = pos;
    }

    /// Vanilla `Bee.dropHive`.
    pub fn drop_hive(&self) {
        self.set_hive_pos(None);
        self.remaining_cooldown_before_locating_new_hive
            .store(COOLDOWN_BEFORE_LOCATING_NEW_HIVE, Ordering::Relaxed);
    }

    #[must_use]
    pub fn has_hive(&self) -> bool {
        self.hive_pos().is_some()
    }

    /// Vanilla `Bee.closerThan(pos, distance)`.
    fn closer_than(&self, pos: &BlockPos, distance: i32) -> bool {
        let own = self.get_entity().block_pos.load();
        let (dx, dy, dz) = (
            i64::from(pos.0.x - own.0.x),
            i64::from(pos.0.y - own.0.y),
            i64::from(pos.0.z - own.0.z),
        );
        dx * dx + dy * dy + dz * dz < i64::from(distance) * i64::from(distance)
    }

    /// Vanilla `Bee.isTooFarAway`.
    fn is_too_far_away(&self, pos: &BlockPos) -> bool {
        !self.closer_than(pos, TOO_FAR_DISTANCE)
    }

    /// Vanilla `Bee.getBeehiveBlockEntity`, run against the hive block entity if there is one.
    fn with_beehive<R>(&self, f: impl FnOnce(&BeehiveBlockEntity) -> R) -> Option<R> {
        let hive_pos = self.hive_pos()?;
        if self.is_too_far_away(&hive_pos) {
            return None;
        }
        let world = self.get_entity().world.load_full();
        let block_entity = world.get_block_entity(&hive_pos)?;
        block_entity
            .as_any()
            .downcast_ref::<BeehiveBlockEntity>()
            .map(f)
    }

    /// Vanilla `Bee.isHiveValid`.
    fn is_hive_valid(&self) -> bool {
        self.with_beehive(|_| ()).is_some()
    }

    fn has_target(&self) -> bool {
        self.mob_entity
            .target
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
            .and_then(Weak::upgrade)
            .is_some()
    }

    /// Vanilla `Bee.isTiredOfLookingForNectar`.
    fn is_tired_of_looking_for_nectar(&self) -> bool {
        self.ticks_without_nectar.load(Ordering::Relaxed) > TICKS_WITHOUT_NECTAR_BEFORE_GOING_HOME
    }

    /// Vanilla `Bee.wantsToEnterHive` (`BeePollinateGoal.isPollinating` is false: pollination is not ported).
    fn wants_to_enter_hive(&self) -> bool {
        if self.cannot_enter_hive_ticks.load(Ordering::Relaxed) > 0
            || self.has_stung()
            || self.has_target()
        {
            return false;
        }
        let entity = self.get_entity();
        let stay = self.has_nectar()
            || self.is_tired_of_looking_for_nectar()
            || entity
                .world
                .load()
                .bees_stay_in_hive(&entity.block_pos.load());
        stay && !self.is_hive_near_fire()
    }

    fn is_hive_near_fire(&self) -> bool {
        let world = self.get_entity().world.load_full();
        self.with_beehive(|hive| hive.is_fire_nearby(&world))
            .unwrap_or(false)
    }

    /// Vanilla `Bee.updateRollAmount` input: rolling while angry, unstung and a target is within 2 blocks.
    fn update_rolling(&self) {
        let rolling = is_angry(self)
            && !self.has_stung()
            && self.mob_entity.target.lock().ok().is_some_and(|t| {
                t.as_ref().and_then(Weak::upgrade).is_some_and(|target| {
                    let a = target.get_entity().pos.load();
                    let b = self.get_entity().pos.load();
                    a.squared_distance_to_vec(&b) < 4.0
                })
            });
        self.set_rolling(rolling);
    }
}

/// Vanilla `Bee$BeeEnterHiveGoal`.
struct BeeEnterHiveGoal;

impl Goal for BeeEnterHiveGoal {
    fn can_start(&mut self, mob: &dyn Mob) -> bool {
        let Some(bee) = bee_of(mob) else {
            return false;
        };
        if is_angry(mob) {
            return false;
        }
        let Some(hive_pos) = bee.hive_pos() else {
            return false;
        };
        if !bee.wants_to_enter_hive() {
            return false;
        }
        let pos = bee.get_entity().pos.load();
        if hive_pos.dist_to_center_sqr(pos.x, pos.y, pos.z)
            >= HIVE_CLOSE_ENOUGH_DISTANCE * HIVE_CLOSE_ENOUGH_DISTANCE
        {
            return false;
        }
        match bee.with_beehive(BeehiveBlockEntity::is_full) {
            Some(true) => {
                bee.set_hive_pos(None);
                false
            }
            Some(false) => true,
            None => false,
        }
    }

    fn should_continue(&mut self, _mob: &dyn Mob) -> bool {
        false
    }

    fn start(&mut self, mob: &dyn Mob) {
        let Some(bee) = bee_of(mob) else {
            return;
        };
        let world = bee.get_entity().world.load_full();
        bee.with_beehive(|hive| hive.add_occupant(&world, mob));
    }
}

/// Vanilla `Bee$ValidateHiveGoal`.
struct ValidateHiveGoal {
    validate_hive_cooldown: i64,
    last_validate_tick: i64,
}

impl ValidateHiveGoal {
    fn new() -> Self {
        Self {
            validate_hive_cooldown: i64::from(rand::random_range(20..=40)),
            last_validate_tick: -1,
        }
    }
}

impl Goal for ValidateHiveGoal {
    fn can_start(&mut self, mob: &dyn Mob) -> bool {
        if is_angry(mob) {
            return false;
        }
        let world = mob.get_entity().world.load();
        world.get_world_age() > self.last_validate_tick + self.validate_hive_cooldown
    }

    fn should_continue(&mut self, _mob: &dyn Mob) -> bool {
        false
    }

    fn start(&mut self, mob: &dyn Mob) {
        let Some(bee) = bee_of(mob) else {
            return;
        };
        let world = bee.get_entity().world.load();
        if let Some(hive_pos) = bee.hive_pos()
            && world.is_loaded(&hive_pos)
            && !bee.is_hive_valid()
        {
            bee.drop_hive();
        }
        self.last_validate_tick = world.get_world_age();
    }
}

/// Vanilla `Bee$BeeLocateHiveGoal`: pick the nearest hive with space within 20 blocks.
struct BeeLocateHiveGoal;

impl BeeLocateHiveGoal {
    /// Vanilla `findNearbyHivesWithSpace` (a block scan stands in for the `BEE_HOME` POI query).
    fn find_nearby_hives_with_space(bee: &BeeEntity) -> Vec<BlockPos> {
        let entity = bee.get_entity();
        let origin = entity.block_pos.load();
        let world = entity.world.load_full();
        let mut found: Vec<(i64, BlockPos)> = Vec::new();
        let r = HIVE_SEARCH_DISTANCE;
        for dx in -r..=r {
            for dz in -r..=r {
                if dx * dx + dz * dz > r * r {
                    continue;
                }
                for dy in -r..=r {
                    let dist = i64::from(dx * dx + dy * dy + dz * dz);
                    if dist > i64::from(r * r) {
                        continue;
                    }
                    let pos = BlockPos::new(origin.0.x + dx, origin.0.y + dy, origin.0.z + dz);
                    let Some(state_id) = world.get_block_state_id_if_loaded(&pos) else {
                        continue;
                    };
                    let block = pumpkin_data::Block::from_state_id(state_id);
                    if block.id != pumpkin_data::Block::BEEHIVE.id
                        && block.id != pumpkin_data::Block::BEE_NEST.id
                    {
                        continue;
                    }
                    let has_space = world.get_block_entity(&pos).is_some_and(|be| {
                        be.as_any()
                            .downcast_ref::<BeehiveBlockEntity>()
                            .is_some_and(|hive| !hive.is_full())
                    });
                    if has_space {
                        found.push((dist, pos));
                    }
                }
            }
        }
        found.sort_by_key(|(dist, _)| *dist);
        found.into_iter().map(|(_, pos)| pos).collect()
    }
}

impl Goal for BeeLocateHiveGoal {
    fn can_start(&mut self, mob: &dyn Mob) -> bool {
        let Some(bee) = bee_of(mob) else {
            return false;
        };
        !is_angry(mob)
            && bee
                .remaining_cooldown_before_locating_new_hive
                .load(Ordering::Relaxed)
                == 0
            && !bee.has_hive()
            && bee.wants_to_enter_hive()
    }

    fn should_continue(&mut self, _mob: &dyn Mob) -> bool {
        false
    }

    fn start(&mut self, mob: &dyn Mob) {
        let Some(bee) = bee_of(mob) else {
            return;
        };
        bee.remaining_cooldown_before_locating_new_hive
            .store(COOLDOWN_BEFORE_LOCATING_NEW_HIVE, Ordering::Relaxed);
        let hives = Self::find_nearby_hives_with_space(bee);
        let Some(first) = hives.first().copied() else {
            return;
        };
        let mut blacklist = bee
            .blacklisted_hives
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let pick = hives.iter().find(|pos| !blacklist.contains(pos)).copied();
        if pick.is_none() {
            blacklist.clear();
        }
        drop(blacklist);
        bee.set_hive_pos(Some(pick.unwrap_or(first)));
    }
}

/// Vanilla `Bee$BeeGoToHiveGoal`. Path stuck detection (`lastPath`/`ticksStuck`) is not ported.
#[derive(Default)]
struct BeeGoToHiveGoal {
    travelling_ticks: i32,
}

impl BeeGoToHiveGoal {
    fn has_reached_target(bee: &BeeEntity, pos: &BlockPos) -> bool {
        bee.closer_than(pos, 2)
    }

    fn drop_and_blacklist_hive(bee: &BeeEntity) {
        if let Some(pos) = bee.hive_pos() {
            let mut blacklist = bee
                .blacklisted_hives
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            blacklist.push(pos);
            while blacklist.len() > MAX_BLACKLISTED_TARGETS {
                blacklist.remove(0);
            }
        }
        bee.drop_hive();
    }

    fn can_bee_use(mob: &dyn Mob) -> bool {
        let Some(bee) = bee_of(mob) else {
            return false;
        };
        let Some(hive_pos) = bee.hive_pos() else {
            return false;
        };
        let world = bee.get_entity().world.load();
        !is_angry(mob)
            && !bee.is_too_far_away(&hive_pos)
            && !mob.get_mob_entity().has_position_target()
            && bee.wants_to_enter_hive()
            && !Self::has_reached_target(bee, &hive_pos)
            && world
                .get_block(&hive_pos)
                .has_tag(&tag::Block::MINECRAFT_BEEHIVES)
    }

    fn move_to(bee: &BeeEntity, pos: &BlockPos, reach: i32) {
        let own = bee.get_entity().pos.load();
        let steered = bee.mob_entity.steered();
        let mut navigator = steered.navigator();
        navigator.set_progress(NavigatorGoal {
            current_progress: own,
            destination: pumpkin_util::math::vector3::Vector3::new(
                f64::from(pos.0.x),
                f64::from(pos.0.y),
                f64::from(pos.0.z),
            ),
            speed: 1.0,
            reach,
        });
    }
}

impl Goal for BeeGoToHiveGoal {
    fn can_start(&mut self, mob: &dyn Mob) -> bool {
        Self::can_bee_use(mob)
    }

    fn should_continue(&mut self, mob: &dyn Mob) -> bool {
        Self::can_bee_use(mob)
    }

    fn start(&mut self, _mob: &dyn Mob) {
        self.travelling_ticks = 0;
    }

    fn stop(&mut self, mob: &dyn Mob) {
        self.travelling_ticks = 0;
        mob.get_mob_entity().steered().navigator().stop();
    }

    fn tick(&mut self, mob: &dyn Mob) {
        let Some(bee) = bee_of(mob) else {
            return;
        };
        let Some(hive_pos) = bee.hive_pos() else {
            return;
        };
        self.travelling_ticks += 1;
        if self.travelling_ticks > self.get_tick_count(MAX_TRAVELLING_TICKS) {
            Self::drop_and_blacklist_hive(bee);
            return;
        }
        if !mob.get_mob_entity().steered().navigator().is_idle() {
            return;
        }
        if bee.closer_than(&hive_pos, PATHFIND_TO_HIVE_WHEN_CLOSER_THAN) {
            let reach = if bee.closer_than(&hive_pos, 3) { 1 } else { 2 };
            Self::move_to(bee, &hive_pos, reach);
        } else if bee.is_too_far_away(&hive_pos) {
            bee.drop_hive();
        } else {
            Self::move_to(bee, &hive_pos, 1);
        }
    }

    fn controls(&self) -> Controls {
        Controls::MOVE
    }
}

impl AgeableMob for BeeEntity {
    fn get_ageable_data(&self) -> &AgeableData {
        &self.ageable_data
    }
}

impl Animal for BeeEntity {
    fn is_food(&self, item_stack: &ItemStack) -> bool {
        item_stack.item.has_tag(&tag::Item::MINECRAFT_FLOWERS)
            || item_stack.item.has_tag(&tag::Item::MINECRAFT_BEE_FOOD)
    }
}

impl NeutralMob for BeeEntity {
    fn updates_anger_in_ai_step(&self) -> bool {
        true
    }

    fn get_neutral_data(&self) -> &NeutralData {
        &self.neutral_data
    }

    /// Bees calm down once the target is gone, unlike the other neutral mobs.
    fn stays_angry_with_target(&self) -> bool {
        false
    }
}

#[derive(Default)]
struct BeeLookControl(LookControl);

impl Control for BeeLookControl {}

impl LookControlTrait for BeeLookControl {
    fn tick(&mut self, mob: &dyn Mob) {
        if !is_angry(mob) {
            self.0.tick(mob);
        }
    }

    fn look_at_with_range(
        &mut self,
        x: f64,
        y: f64,
        z: f64,
        max_yaw_change: f32,
        max_pitch_change: f32,
    ) {
        self.0
            .look_at_with_range(x, y, z, max_yaw_change, max_pitch_change);
    }
}

impl Mob for BeeEntity {
    fn mob_is_flapping(&self) -> bool {
        let entity = self.get_entity();
        !entity.on_ground.load(Ordering::Relaxed)
            && entity.tick_count.load(Ordering::Relaxed) % TICKS_PER_FLAP == 0
    }

    /// Vanilla `Bee` steps silently.
    fn mob_play_step_sound(&self, _pos: &BlockPos, _state: &BlockState) {}

    fn omnidirectional_air_mover(&self) -> bool {
        true
    }

    fn as_ageable(&self) -> Option<&dyn AgeableMob> {
        Some(self)
    }

    fn as_animal(&self) -> Option<&dyn Animal> {
        Some(self)
    }

    fn as_neutral(&self) -> Option<&dyn NeutralMob> {
        Some(self)
    }

    fn mob_write_nbt(&self, nbt: &mut NbtCompound) {
        write_block_pos(nbt, "hive_pos", self.hive_pos());
        write_block_pos(
            nbt,
            "flower_pos",
            *self
                .saved_flower_pos
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        );
        nbt.put_bool("HasNectar", self.has_nectar());
        nbt.put_bool("HasStung", self.has_stung());
        nbt.put_int(
            "TicksSincePollination",
            self.ticks_without_nectar.load(Ordering::Relaxed),
        );
        nbt.put_int(
            "CannotEnterHiveTicks",
            self.cannot_enter_hive_ticks.load(Ordering::Relaxed),
        );
        nbt.put_int(
            "CropsGrownSincePollination",
            self.crops_grown_since_pollination.load(Ordering::Relaxed),
        );
    }

    fn mob_read_nbt(&self, nbt: &NbtCompound) {
        self.set_hive_pos(read_block_pos(nbt, "hive_pos"));
        *self
            .saved_flower_pos
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = read_block_pos(nbt, "flower_pos");
        if let Some(nectar) = nbt.get_bool("HasNectar") {
            self.set_has_nectar(nectar);
        }
        if let Some(stung) = nbt.get_bool("HasStung") {
            self.set_has_stung(stung);
        }
        if let Some(ticks) = nbt.get_int("TicksSincePollination") {
            self.ticks_without_nectar.store(ticks, Ordering::Relaxed);
        }
        if let Some(cannot) = nbt.get_int("CannotEnterHiveTicks") {
            self.cannot_enter_hive_ticks
                .store(cannot, Ordering::Relaxed);
        }
        if let Some(crops) = nbt.get_int("CropsGrownSincePollination") {
            self.crops_grown_since_pollination
                .store(crops, Ordering::Relaxed);
        }
    }

    fn get_mob_entity(&self) -> &MobEntity {
        &self.mob_entity
    }

    /// Vanilla `Bee.doHurtTarget`: a successful sting poisons a living target and spends the stinger.
    fn do_hurt_target(&self, target: &dyn EntityBase) -> bool {
        let hit = self.mob_entity.try_attack(self.get_entity(), target);
        if hit {
            let world = self.get_entity().world.load_full();
            let seconds = match world.level_info.load().difficulty {
                pumpkin_util::Difficulty::Normal => 10,
                pumpkin_util::Difficulty::Hard => 18,
                _ => 0,
            };
            if seconds > 0
                && let Some(living) = target.get_living_entity()
            {
                living.add_effect(pumpkin_data::potion::Effect {
                    effect_type: &pumpkin_data::effect::StatusEffect::POISON,
                    duration: seconds * 20,
                    amplifier: 0,
                    ambient: false,
                    show_particles: true,
                    show_icon: true,
                    blend: false,
                });
            }
            self.set_has_stung(true);
            self.stop_being_angry();
        }
        hit
    }

    /// Vanilla `Bee.customServerAiStep` followed by the server half of `Bee.aiStep` (timers after the goals ran).
    fn custom_server_ai_step(&self, caller: &dyn EntityBase) {
        let entity = self.get_entity();
        let living = &self.mob_entity.living_entity;
        let stung = self.has_stung();
        if entity.is_in_water() {
            self.under_water_ticks.fetch_add(1, Ordering::Relaxed);
        } else {
            self.under_water_ticks.store(0, Ordering::Relaxed);
        }
        if self.under_water_ticks.load(Ordering::Relaxed) > UNDER_WATER_DROWN_TICKS {
            living.damage(caller, 1.0, DamageType::DROWN);
        }
        if stung {
            let time = self.time_since_sting.fetch_add(1, Ordering::Relaxed) + 1;
            if time % 5 == 0
                && rand::random_range(0..(STING_DEATH_COUNTDOWN - time).clamp(1, STING_DEATH_COUNTDOWN))
                    == 0
            {
                living.damage(caller, living.health.load(), DamageType::GENERIC);
            }
        }
        if !self.has_nectar() {
            self.ticks_without_nectar.fetch_add(1, Ordering::Relaxed);
        }
        self.update_persistent_anger();

        // Bee.aiStep
        if self.cannot_enter_hive_ticks.load(Ordering::Relaxed) > 0 {
            self.cannot_enter_hive_ticks.fetch_sub(1, Ordering::Relaxed);
        }
        if self
            .remaining_cooldown_before_locating_new_hive
            .load(Ordering::Relaxed)
            > 0
        {
            self.remaining_cooldown_before_locating_new_hive
                .fetch_sub(1, Ordering::Relaxed);
        }
        if self
            .remaining_cooldown_before_locating_new_flower
            .load(Ordering::Relaxed)
            > 0
        {
            self.remaining_cooldown_before_locating_new_flower
                .fetch_sub(1, Ordering::Relaxed);
        }
        self.update_rolling();
        if entity.tick_count.load(Ordering::Relaxed) % 20 == 0 && !self.is_hive_valid() {
            self.set_hive_pos(None);
        }
    }

    fn mob_init_data_tracker(&self) {
        let entity = self.get_entity();
        let is_baby = entity.age.load(Ordering::Relaxed) < 0;
        if is_baby {
            entity.set_synced_data(pumpkin_data::tracked_data::bee::DATA_BABY_ID, true);
        }
        entity.set_synced_data(
            pumpkin_data::tracked_data::bee::DATA_FLAGS_ID,
            self.flags.load(Ordering::Relaxed) as i8,
        );
    }

    fn mob_interact(&self, player: &Arc<Player>, item_stack: &mut ItemStack) -> bool {
        self.animal_interact(player, item_stack)
    }
}
