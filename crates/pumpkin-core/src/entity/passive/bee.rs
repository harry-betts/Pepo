use std::collections::HashMap;
use std::sync::{
    Arc, LazyLock, Mutex, Weak,
    atomic::{AtomicBool, AtomicI32, AtomicU8, Ordering},
};

use pumpkin_data::block_properties::DoubleBlockHalf;
use pumpkin_data::world::WorldEvent;
use pumpkin_data::{Block, BlockState, BlockStateId, Property};
use pumpkin_data::damage::DamageType;
use pumpkin_data::effect::StatusEffect;
use pumpkin_data::entity::EntityType;
use pumpkin_data::item::Item;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::sound::Sound;
use pumpkin_data::tag::{self, Taggable};
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_nbt::tag::NbtTag;
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::math::vector3::Vector3;
use pumpkin_world::world::BlockFlags;
use rand::RngExt;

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
        revenge::RevengeGoal, swim::SwimGoal, tempt::TemptGoal,
    },
    ai::pathfinder::{Navigator, NavigatorGoal},
    ai::util::{air_and_water_random_pos, hover_random_pos},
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
const TICKS_WITHOUT_NECTAR_BEFORE_GOING_TO_KNOWN_FLOWER: i32 = 600;
const MAX_CROPS_GROWN_SINCE_POLLINATION: i32 = 10;
const COOLDOWN_BEFORE_LOCATING_NEW_FLOWER: i32 = 200;
const FLOWER_SEARCH_RADIUS: i32 = 5;
const MIN_POLLINATION_TICKS: i32 = 400;
const MAX_POLLINATING_TICKS: i32 = 600;
const UNREACHABLE_FLOWER_CACHE_TICKS: i64 = 600;
const POLLINATE_SPEED_MODIFIER: f64 = 0.35;
const POLLINATE_TRAVEL_SPEED: f64 = 1.2;
const HOVER_HEIGHT_WITHIN_FLOWER: f64 = 0.6;
const HOVER_POS_OFFSET: f32 = 0.333_333_34;
const GROW_CROP_CHANCE: i32 = 30;
const GROW_CROP_ATTEMPTS: i32 = 2;
/// Vanilla `Bee.pathfindRandomlyTowards` passes `0.1 * PI` to `AirRandomPos.getPosTowards`.
const PATHFIND_TOWARDS_MAX_RADIANS: f64 = 0.314_159_274_101_257_3;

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
    /// Vanilla `BeePollinateGoal.isPollinating`, read by `Bee.wantsToEnterHive`.
    pub pollinating: AtomicBool,
    /// Hives the bee failed to reach, shared by `BeeGoToHiveGoal` and `BeeLocateHiveGoal`.
    pub blacklisted_hives: Mutex<Vec<BlockPos>>,
}

impl BeeEntity {
    /// Server half of vanilla `Bee.aiStep`: runs every tick, also for a `NoAI` bee (then from `mob_tick`).
    fn tick_ai_step_timers(&self) {
        let entity = self.get_entity();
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
            pollinating: AtomicBool::new(false),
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
            goal_selector.add_goal(
                3,
                Box::new(TemptGoal::with_tag(
                    1.25,
                    &tag::Item::MINECRAFT_BEE_FOOD,
                    false,
                )),
            );
            goal_selector.add_goal(3, Box::new(ValidateHiveGoal::new()));
            goal_selector.add_goal(3, Box::new(ValidateFlowerGoal::new()));
            goal_selector.add_goal(4, Box::new(BeePollinateGoal::default()));
            goal_selector.add_goal(5, Box::new(FollowParentGoal::new(1.25)));
            goal_selector.add_goal(5, Box::new(BeeLocateHiveGoal));
            goal_selector.add_goal(5, Box::new(BeeGoToHiveGoal::default()));
            goal_selector.add_goal(6, Box::new(BeeGoToKnownFlowerGoal::default()));
            goal_selector.add_goal(7, Box::new(BeeGrowCropGoal));
            goal_selector.add_goal(8, Box::new(BeeWanderGoal));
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

    /// Vanilla `Bee.setHasNectar`: gaining nectar restarts the time without nectar.
    pub fn set_has_nectar(&self, val: bool) {
        if val {
            self.reset_ticks_without_nectar_since_exiting_hive();
        }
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
    pub fn saved_flower_pos(&self) -> Option<BlockPos> {
        *self
            .saved_flower_pos
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub fn set_saved_flower_pos(&self, pos: Option<BlockPos>) {
        *self
            .saved_flower_pos
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = pos;
    }

    /// Vanilla `Bee.dropFlower`.
    pub fn drop_flower(&self) {
        self.set_saved_flower_pos(None);
        self.remaining_cooldown_before_locating_new_flower
            .store(rand::random_range(20..=60), Ordering::Relaxed);
    }

    /// Vanilla `Bee.resetTicksWithoutNectarSinceExitingHive`.
    pub fn reset_ticks_without_nectar_since_exiting_hive(&self) {
        self.ticks_without_nectar.store(0, Ordering::Relaxed);
    }

    /// Vanilla `Bee.dropOffNectar`.
    pub fn drop_off_nectar(&self) {
        self.set_has_nectar(false);
        self.crops_grown_since_pollination
            .store(0, Ordering::Relaxed);
    }

    /// Vanilla `Bee.attractsBees`.
    #[must_use]
    pub fn attracts_bees(world: &crate::world::World, pos: &BlockPos) -> bool {
        let (block, state_id) = world.get_block_and_state_id(pos);
        if !block.has_tag(&tag::Block::MINECRAFT_BEE_ATTRACTIVE) {
            return false;
        }
        let Some(props) = block.properties(state_id) else {
            return true;
        };
        let props = props.to_props();
        if props
            .iter()
            .any(|p| matches!(p, Property::Waterlogged(true)))
        {
            return false;
        }
        if block.id == Block::SUNFLOWER.id {
            return props
                .iter()
                .any(|p| matches!(p, Property::DoubleBlockHalf(DoubleBlockHalf::Upper)));
        }
        true
    }

    /// Vanilla `Bee.pathfindRandomlyTowards`.
    fn pathfind_randomly_towards(&self, pos: &BlockPos) {
        let entity = self.get_entity();
        let target = Vector3::new(
            f64::from(pos.0.x) + 0.5,
            f64::from(pos.0.y),
            f64::from(pos.0.z) + 0.5,
        );
        let own = entity.block_pos.load();
        let dy = target.y as i32 - own.0.y;
        let flying_height = if dy > 2 {
            4
        } else if dy < -2 {
            -4
        } else {
            0
        };
        let mut horizontal = 6;
        let mut vertical = 8;
        let dist = own.manhattan_distance(*pos);
        if dist < 15 {
            horizontal = dist / 2;
            vertical = dist / 2;
        }
        let own_pos = entity.pos.load();
        let Some(towards) = air_and_water_random_pos::get_pos(
            self,
            horizontal,
            vertical,
            flying_height,
            target.x - own_pos.x,
            target.z - own_pos.z,
            PATHFIND_TOWARDS_MAX_RADIANS,
        ) else {
            return;
        };
        let steered = self.mob_entity.steered();
        let mut navigator = steered.navigator();
        navigator.set_max_visited_nodes_multiplier(0.5);
        navigator.move_to_coords(
            towards.x,
            towards.y,
            towards.z,
            1.0,
            &self.mob_entity.living_entity,
        );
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

    /// Vanilla `Bee.wantsToEnterHive`.
    fn wants_to_enter_hive(&self) -> bool {
        if self.cannot_enter_hive_ticks.load(Ordering::Relaxed) > 0
            || self.pollinating.load(Ordering::Relaxed)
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

/// Vanilla `Bee$ValidateFlowerGoal`: forget the saved flower once it stops attracting bees.
struct ValidateFlowerGoal {
    validate_flower_cooldown: i64,
    last_validate_tick: i64,
}

impl ValidateFlowerGoal {
    fn new() -> Self {
        Self {
            validate_flower_cooldown: i64::from(rand::random_range(20..=40)),
            last_validate_tick: -1,
        }
    }
}

impl Goal for ValidateFlowerGoal {
    fn can_start(&mut self, mob: &dyn Mob) -> bool {
        if is_angry(mob) {
            return false;
        }
        let world = mob.get_entity().world.load();
        world.get_world_age() > self.last_validate_tick + self.validate_flower_cooldown
    }

    fn should_continue(&mut self, _mob: &dyn Mob) -> bool {
        false
    }

    fn start(&mut self, mob: &dyn Mob) {
        let Some(bee) = bee_of(mob) else {
            return;
        };
        let world = bee.get_entity().world.load_full();
        if let Some(flower_pos) = bee.saved_flower_pos()
            && world.is_loaded(&flower_pos)
            && !BeeEntity::attracts_bees(&world, &flower_pos)
        {
            bee.drop_flower();
        }
        self.last_validate_tick = world.get_world_age();
    }
}

/// Offsets within `FLOWER_SEARCH_RADIUS` Manhattan distance, nearest first
/// (vanilla `Level.findBlocksInBoxByManhattanDistance`).
static FLOWER_SEARCH_OFFSETS: LazyLock<Vec<(i32, i32, i32)>> = LazyLock::new(|| {
    let r = FLOWER_SEARCH_RADIUS;
    let mut offsets = Vec::new();
    for dx in -r..=r {
        for dy in -r..=r {
            for dz in -r..=r {
                if dx.abs() + dy.abs() + dz.abs() <= r {
                    offsets.push((dx, dy, dz));
                }
            }
        }
    }
    offsets.sort_by_key(|(x, y, z)| x.abs() + y.abs() + z.abs());
    offsets
});

/// Vanilla `Bee$BeePollinateGoal`: hover over a flower until nectar is collected.
#[derive(Default)]
struct BeePollinateGoal {
    successful_pollinating_ticks: i32,
    last_sound_played_tick: i32,
    pollinating_ticks: i32,
    hover_pos: Option<Vector3<f64>>,
    /// Flowers the bee could not path to, with the game time the entry expires.
    unreachable_flower_cache: HashMap<BlockPos, i64>,
}

impl BeePollinateGoal {
    fn has_pollinated_long_enough(&self) -> bool {
        self.successful_pollinating_ticks > MIN_POLLINATION_TICKS
    }

    fn flower_center(pos: &BlockPos) -> Vector3<f64> {
        Vector3::new(
            f64::from(pos.0.x) + 0.5,
            f64::from(pos.0.y) + 0.5,
            f64::from(pos.0.z) + 0.5,
        )
    }

    /// Vanilla `findNearbyFlower`.
    fn find_nearby_flower(&mut self, mob: &dyn Mob, bee: &BeeEntity) -> Option<BlockPos> {
        let entity = bee.get_entity();
        let world = entity.world.load_full();
        let origin = entity.block_pos.load();
        let game_time = world.get_world_age();
        let mut visited: HashMap<BlockPos, i64> = HashMap::new();
        let mut found = None;
        for &(dx, dy, dz) in FLOWER_SEARCH_OFFSETS.iter() {
            let pos = BlockPos::new(origin.0.x + dx, origin.0.y + dy, origin.0.z + dz);
            if !world.is_loaded(&pos) || !BeeEntity::attracts_bees(&world, &pos) {
                continue;
            }
            let expiry = self
                .unreachable_flower_cache
                .get(&pos)
                .copied()
                .unwrap_or(i64::MIN);
            if game_time < expiry {
                visited.insert(pos, expiry);
                continue;
            }
            let reachable = mob
                .get_mob_entity()
                .steered()
                .navigator()
                .create_path(
                    &mob.get_mob_entity().living_entity,
                    Self::flower_center(&pos),
                    1,
                )
                .is_some_and(|path| path.can_reach());
            if reachable {
                found = Some(pos);
                break;
            }
            visited.insert(pos, game_time + UNREACHABLE_FLOWER_CACHE_TICKS);
        }
        self.unreachable_flower_cache = visited;
        found
    }

    /// Vanilla `setWantedPos`.
    fn set_wanted_pos(&self, mob: &dyn Mob) {
        if let Some(hover) = self.hover_pos {
            mob.get_mob_entity().steered().move_control().set_wanted_position(
                hover.x,
                hover.y,
                hover.z,
                POLLINATE_SPEED_MODIFIER,
            );
        }
    }

    fn can_bee_use(&mut self, mob: &dyn Mob, bee: &BeeEntity) -> bool {
        if bee
            .remaining_cooldown_before_locating_new_flower
            .load(Ordering::Relaxed)
            > 0
        {
            return false;
        }
        if bee.has_nectar() {
            return false;
        }
        if bee.get_entity().world.load().is_raining() {
            return false;
        }
        if let Some(flower) = self.find_nearby_flower(mob, bee) {
            bee.set_saved_flower_pos(Some(flower));
            let center = Self::flower_center(&flower);
            mob.get_mob_entity().steered().navigator().move_to_coords(
                center.x,
                center.y,
                center.z,
                POLLINATE_TRAVEL_SPEED,
                &mob.get_mob_entity().living_entity,
            );
            return true;
        }
        bee.remaining_cooldown_before_locating_new_flower
            .store(rand::random_range(20..=60), Ordering::Relaxed);
        false
    }

    fn can_bee_continue_to_use(&self, bee: &BeeEntity) -> bool {
        if !bee.pollinating.load(Ordering::Relaxed) {
            return false;
        }
        if bee.saved_flower_pos().is_none() {
            return false;
        }
        if bee.get_entity().world.load().is_raining() {
            return false;
        }
        if self.has_pollinated_long_enough() {
            return rand::random::<f32>() < 0.2;
        }
        true
    }

    fn offset() -> f64 {
        f64::from((rand::random::<f32>() * 2.0 - 1.0) * HOVER_POS_OFFSET)
    }
}

impl Goal for BeePollinateGoal {
    fn can_start(&mut self, mob: &dyn Mob) -> bool {
        let Some(bee) = bee_of(mob) else {
            return false;
        };
        self.can_bee_use(mob, bee) && !is_angry(mob)
    }

    fn should_continue(&mut self, mob: &dyn Mob) -> bool {
        let Some(bee) = bee_of(mob) else {
            return false;
        };
        self.can_bee_continue_to_use(bee) && !is_angry(mob)
    }

    fn start(&mut self, mob: &dyn Mob) {
        let Some(bee) = bee_of(mob) else {
            return;
        };
        self.successful_pollinating_ticks = 0;
        self.pollinating_ticks = 0;
        self.last_sound_played_tick = 0;
        bee.pollinating.store(true, Ordering::Relaxed);
        bee.reset_ticks_without_nectar_since_exiting_hive();
    }

    fn stop(&mut self, mob: &dyn Mob) {
        let Some(bee) = bee_of(mob) else {
            return;
        };
        if self.has_pollinated_long_enough() {
            bee.set_has_nectar(true);
        }
        bee.pollinating.store(false, Ordering::Relaxed);
        mob.get_mob_entity().steered().navigator().stop();
        bee.remaining_cooldown_before_locating_new_flower
            .store(COOLDOWN_BEFORE_LOCATING_NEW_FLOWER, Ordering::Relaxed);
    }

    fn should_run_every_tick(&self) -> bool {
        true
    }

    fn tick(&mut self, mob: &dyn Mob) {
        let Some(bee) = bee_of(mob) else {
            return;
        };
        let Some(flower_pos) = bee.saved_flower_pos() else {
            return;
        };
        self.pollinating_ticks += 1;
        if self.pollinating_ticks > MAX_POLLINATING_TICKS {
            bee.drop_flower();
            bee.pollinating.store(false, Ordering::Relaxed);
            bee.remaining_cooldown_before_locating_new_flower
                .store(COOLDOWN_BEFORE_LOCATING_NEW_FLOWER, Ordering::Relaxed);
            return;
        }
        let flower_hover = Vector3::new(
            f64::from(flower_pos.0.x) + 0.5,
            f64::from(flower_pos.0.y) + HOVER_HEIGHT_WITHIN_FLOWER,
            f64::from(flower_pos.0.z) + 0.5,
        );
        let own = bee.get_entity().pos.load();
        if flower_hover.squared_distance_to_vec(&own).sqrt() > 1.0 {
            self.hover_pos = Some(flower_hover);
            self.set_wanted_pos(mob);
            return;
        }
        let hover = *self.hover_pos.get_or_insert(flower_hover);
        let arrived = own.squared_distance_to_vec(&hover).sqrt() <= 0.1;
        let mut update_wanted = true;
        if arrived {
            if mob.get_random().random_range(0..25) == 0 {
                self.hover_pos = Some(Vector3::new(
                    flower_hover.x + Self::offset(),
                    flower_hover.y,
                    flower_hover.z + Self::offset(),
                ));
                mob.get_mob_entity().steered().navigator().stop();
            } else {
                update_wanted = false;
            }
            mob.get_mob_entity()
                .look_control
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .look_at(mob, flower_hover.x, flower_hover.y, flower_hover.z);
        }
        if update_wanted {
            self.set_wanted_pos(mob);
        }
        self.successful_pollinating_ticks += 1;
        if rand::random::<f32>() < 0.05
            && self.successful_pollinating_ticks > self.last_sound_played_tick + 60
        {
            self.last_sound_played_tick = self.successful_pollinating_ticks;
            bee.get_entity().play_sound(Sound::EntityBeePollinate);
        }
    }

    fn controls(&self) -> Controls {
        Controls::MOVE
    }
}

/// Vanilla `Bee$BeeGoToKnownFlowerGoal`: fly back to the flower the bee last pollinated.
#[derive(Default)]
struct BeeGoToKnownFlowerGoal {
    travelling_ticks: i32,
}

impl BeeGoToKnownFlowerGoal {
    fn can_bee_use(bee: &BeeEntity, mob: &dyn Mob) -> bool {
        bee.saved_flower_pos().is_some_and(|flower| {
            !mob.get_mob_entity().has_position_target()
                && bee.ticks_without_nectar.load(Ordering::Relaxed)
                    > TICKS_WITHOUT_NECTAR_BEFORE_GOING_TO_KNOWN_FLOWER
                && !bee.closer_than(&flower, 2)
        })
    }
}

impl Goal for BeeGoToKnownFlowerGoal {
    fn can_start(&mut self, mob: &dyn Mob) -> bool {
        bee_of(mob).is_some_and(|bee| Self::can_bee_use(bee, mob)) && !is_angry(mob)
    }

    fn should_continue(&mut self, mob: &dyn Mob) -> bool {
        bee_of(mob).is_some_and(|bee| Self::can_bee_use(bee, mob)) && !is_angry(mob)
    }

    fn start(&mut self, _mob: &dyn Mob) {
        self.travelling_ticks = 0;
    }

    fn stop(&mut self, mob: &dyn Mob) {
        self.travelling_ticks = 0;
        let steered = mob.get_mob_entity().steered();
        let mut navigator = steered.navigator();
        navigator.stop();
        navigator.reset_max_visited_nodes_multiplier();
    }

    fn tick(&mut self, mob: &dyn Mob) {
        let Some(bee) = bee_of(mob) else {
            return;
        };
        let Some(flower) = bee.saved_flower_pos() else {
            return;
        };
        self.travelling_ticks += 1;
        if self.travelling_ticks > self.get_tick_count(MAX_TRAVELLING_TICKS) {
            bee.drop_flower();
            return;
        }
        if mob
            .get_mob_entity()
            .steered()
            .navigator()
            .is_in_progress()
        {
            return;
        }
        if bee.is_too_far_away(&flower) {
            bee.drop_flower();
        } else {
            bee.pathfind_randomly_towards(&flower);
        }
    }

    fn controls(&self) -> Controls {
        Controls::MOVE
    }
}

/// Vanilla `Bee$BeeWanderGoal`: hover 1 to 3 blocks above the ground, drifting back towards the hive when far.
struct BeeWanderGoal;

impl BeeWanderGoal {
    /// Vanilla `getWanderThreshold`.
    fn wander_threshold(bee: &BeeEntity) -> i32 {
        let near = bee.has_hive() || bee.saved_flower_pos().is_some();
        TOO_FAR_DISTANCE - if near { 24 } else { 16 }
    }

    /// Vanilla `findPos`.
    fn find_pos(bee: &BeeEntity) -> Option<Vector3<f64>> {
        let direction = match bee.hive_pos() {
            Some(hive) if bee.is_hive_valid() && !bee.closer_than(&hive, Self::wander_threshold(bee)) => {
                let own = bee.get_entity().pos.load();
                Vector3::new(
                    f64::from(hive.0.x) + 0.5 - own.x,
                    f64::from(hive.0.y) + 0.5 - own.y,
                    f64::from(hive.0.z) + 0.5 - own.z,
                )
                .normalize()
            }
            _ => {
                let entity = bee.get_entity();
                Vector3::rotation_vector(
                    f64::from(entity.pitch.load()),
                    f64::from(entity.yaw.load()),
                )
            }
        };
        hover_random_pos::get_pos(
            bee,
            8,
            7,
            direction.x,
            direction.z,
            f64::from(std::f32::consts::FRAC_PI_2),
            3,
            1,
        )
        .or_else(|| {
            air_and_water_random_pos::get_pos(
                bee,
                8,
                4,
                -2,
                direction.x,
                direction.z,
                std::f64::consts::FRAC_PI_2,
            )
        })
    }
}

impl Goal for BeeWanderGoal {
    fn can_start(&mut self, mob: &dyn Mob) -> bool {
        let steered = mob.get_mob_entity().steered();
        let done = steered.navigator().is_done();
        done && mob.get_random().random_range(0..10) == 0
    }

    fn should_continue(&mut self, mob: &dyn Mob) -> bool {
        let steered = mob.get_mob_entity().steered();
        let in_progress = steered.navigator().is_in_progress();
        in_progress
    }

    fn start(&mut self, mob: &dyn Mob) {
        let Some(bee) = bee_of(mob) else {
            return;
        };
        let Some(pos) = Self::find_pos(bee) else {
            return;
        };
        let living = &mob.get_mob_entity().living_entity;
        let steered = mob.get_mob_entity().steered();
        let mut navigator = steered.navigator();
        let path = navigator.create_path(living, pos, 1);
        navigator.move_to_path(path, 1.0, living);
    }

    fn controls(&self) -> Controls {
        Controls::MOVE
    }
}

/// Vanilla `Bee$BeeGrowCropGoal`: a nectar-laden bee with a hive nudges crops below it one stage on.
struct BeeGrowCropGoal;

impl BeeGrowCropGoal {
    fn can_bee_use(bee: &BeeEntity) -> bool {
        if bee.crops_grown_since_pollination.load(Ordering::Relaxed)
            >= MAX_CROPS_GROWN_SINCE_POLLINATION
        {
            return false;
        }
        if rand::random::<f32>() < 0.3 {
            return false;
        }
        bee.has_nectar() && bee.is_hive_valid()
    }

    fn bump_age(block: &Block, state_id: BlockStateId, max_age: u8) -> Option<BlockStateId> {
        let mut props = block.properties(state_id)?.to_props();
        let age = props.iter_mut().find_map(|p| match p {
            Property::Age(age) => Some(age),
            _ => None,
        })?;
        if *age >= max_age {
            return None;
        }
        *age += 1;
        Some(block.from_properties(&props).to_state_id(block))
    }

    /// The state the bee grows `block` into, `None` when the block cannot grow further.
    fn grown_state(block: &Block, state_id: BlockStateId) -> Option<BlockStateId> {
        if block.id == Block::WHEAT.id
            || block.id == Block::CARROTS.id
            || block.id == Block::POTATOES.id
            || block.id == Block::MELON_STEM.id
            || block.id == Block::PUMPKIN_STEM.id
        {
            Self::bump_age(block, state_id, 7)
        } else if block.id == Block::BEETROOTS.id || block.id == Block::SWEET_BERRY_BUSH.id {
            Self::bump_age(block, state_id, 3)
        } else if block.id == Block::TORCHFLOWER_CROP.id {
            // `TorchflowerCropBlock.getStateForAge(2)` is the grown flower.
            match Self::bump_age(block, state_id, 1) {
                Some(next) => Some(next),
                None => {
                    let props = block.properties(state_id)?.to_props();
                    props
                        .iter()
                        .any(|p| matches!(p, Property::Age(1)))
                        .then_some(Block::TORCHFLOWER.default_state.id)
                }
            }
        } else if block.id == Block::CAVE_VINES.id || block.id == Block::CAVE_VINES_PLANT.id {
            // `BonemealableBlock.performBonemeal` grows the glow berries.
            let mut props = block.properties(state_id)?.to_props();
            let berries = props.iter_mut().find_map(|p| match p {
                Property::Berries(berries) => Some(berries),
                _ => None,
            })?;
            if *berries {
                return None;
            }
            *berries = true;
            Some(block.from_properties(&props).to_state_id(block))
        } else {
            None
        }
    }
}

impl Goal for BeeGrowCropGoal {
    fn can_start(&mut self, mob: &dyn Mob) -> bool {
        bee_of(mob).is_some_and(Self::can_bee_use) && !is_angry(mob)
    }

    fn should_continue(&mut self, mob: &dyn Mob) -> bool {
        bee_of(mob).is_some_and(Self::can_bee_use) && !is_angry(mob)
    }

    fn tick(&mut self, mob: &dyn Mob) {
        let Some(bee) = bee_of(mob) else {
            return;
        };
        if mob
            .get_random()
            .random_range(0..self.get_tick_count(GROW_CROP_CHANCE))
            != 0
        {
            return;
        }
        let entity = bee.get_entity();
        let world = entity.world.load_full();
        let block_pos = entity.block_pos.load();
        for i in 1..=GROW_CROP_ATTEMPTS {
            let pos = block_pos.down_height(i);
            let (block, state_id) = world.get_block_and_state_id(&pos);
            if !block.has_tag(&tag::Block::MINECRAFT_BEE_GROWABLES) {
                continue;
            }
            let Some(new_state) = Self::grown_state(block, state_id) else {
                continue;
            };
            world.sync_world_event(WorldEvent::ParticlesBeeGrowth, pos, 15);
            world.set_block_state(&pos, new_state, BlockFlags::NOTIFY_ALL);
            bee.crops_grown_since_pollination
                .fetch_add(1, Ordering::Relaxed);
        }
    }

    fn controls(&self) -> Controls {
        Controls::empty()
    }
}

impl AgeableMob for BeeEntity {
    fn get_ageable_data(&self) -> &AgeableData {
        &self.ageable_data
    }
}

impl Animal for BeeEntity {
    fn is_food(&self, item_stack: &ItemStack) -> bool {
        item_stack.item.has_tag(&tag::Item::MINECRAFT_BEE_FOOD)
    }

    /// Vanilla `Bee.getWalkTargetValue`: bees fly between open blocks.
    fn animal_walk_target_value(&self, pos: &BlockPos) -> f32 {
        let world = self.get_entity().world.load();
        if world.get_block_state(pos).is_air() {
            10.0
        } else {
            0.0
        }
    }
}

impl NeutralMob for BeeEntity {
    fn updates_anger_in_ai_step(&self) -> bool {
        true
    }

    fn anger_end_time_tracked(&self) -> Option<pumpkin_data::tracked_data::TrackedData> {
        Some(pumpkin_data::tracked_data::bee::DATA_ANGER_END_TIME)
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
        if crate::parity_trace() {
            eprintln!("[PARITY_TRACE bee_sting] bee={} hit={hit} pos={:?}", self.get_entity().entity_id, self.get_entity().pos.load());
        }
        if hit {
            if let Some(living) = target.get_living_entity() {
                living.add_stinger();
            }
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

        self.tick_ai_step_timers();
    }

    fn mob_tick(&self, _caller: &dyn EntityBase) {
        // `server_ai_step` (and its `custom_server_ai_step`) is skipped for a `NoAI` bee.
        if self.mob_entity.is_no_ai() {
            self.tick_ai_step_timers();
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
        self.init_anger_end_time_data();
    }

    /// Vanilla `Bee.mobInteract`: a bee food flower with a bee interaction effect (wither rose, eyeblossoms) applies it.
    fn mob_interact(&self, player: &Arc<Player>, item_stack: &mut ItemStack) -> bool {
        if self.is_food(item_stack) {
            let item = item_stack.get_item();
            let effect = if item == &Item::WITHER_ROSE {
                Some((&StatusEffect::WITHER, 40))
            } else if item == &Item::OPEN_EYEBLOSSOM || item == &Item::CLOSED_EYEBLOSSOM {
                Some((&StatusEffect::POISON, 25))
            } else {
                None
            };
            if let Some((effect_type, duration)) = effect {
                item_stack.decrement_unless_creative(player.gamemode.load(), 1);
                self.mob_entity
                    .living_entity
                    .add_effect(pumpkin_data::potion::Effect {
                        effect_type,
                        duration,
                        amplifier: 0,
                        ambient: false,
                        show_particles: true,
                        show_icon: true,
                        blend: false,
                    });
                return true;
            }
        }
        self.animal_interact(player, item_stack)
    }

    /// Vanilla `Bee.hurtServer`: any hit breaks off pollination.
    fn on_damage(&self, _damage_type: DamageType, _source: Option<&dyn EntityBase>) {
        self.pollinating.store(false, Ordering::Relaxed);
    }
}
