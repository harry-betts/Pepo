//! Vanilla `Fox` sleeping, sheltering, foraging and idling goals.

use std::sync::atomic::Ordering::Relaxed;

use pumpkin_data::Block;
use pumpkin_data::block_properties::{
    CaveVinesLikeProperties, CaveVinesPlantLikeProperties, NetherWartLikeProperties,
};
use pumpkin_data::entity::{EntityPose, EntityType};
use pumpkin_data::game_event::GameEvent;
use pumpkin_data::item::Item;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::sound::Sound;
use pumpkin_util::math::boundingbox::BoundingBox;
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::math::vector3::Vector3;
use pumpkin_world::chunk::ChunkHeightmapType;
use pumpkin_world::world::BlockFlags;
use rand::RngExt;

use super::goals::stop_navigation;
use super::{FoxEntity, as_fox};
use crate::block::blocks::plant::cave_vines::CaveVinesBlock;
use crate::entity::EntityBase;
use crate::entity::ai::goal::flee_sun::FleeSunGoal;
use crate::entity::ai::goal::move_to_target_pos::{MoveToTargetPos, MoveToTargetPosGoal};
use crate::entity::ai::goal::{Controls, Goal, ParentHandle, to_goal_ticks};
use crate::entity::ai::pathfinder::NavigatorGoal;
use crate::entity::ai::target_match::TargetMatch;
use crate::entity::ai::target_predicate::TargetPredicate;
use crate::entity::ai::util::land_random_pos;
use crate::entity::mob::Mob;
use crate::world::World;
use crate::world::game_event::GameEventContext;

/// Vanilla `FoxBehaviorGoal.alertableTargeting` range.
const ALERT_RANGE: f64 = 12.0;

/// Vanilla `FoxAlertableEntitiesSelector`.
fn is_alerting(fox: &FoxEntity, candidate: &dyn EntityBase) -> bool {
    let entity = candidate.get_entity();
    let entity_type = entity.entity_type;
    if entity_type == &EntityType::FOX {
        return false;
    }
    if entity_type == &EntityType::CHICKEN
        || entity_type == &EntityType::RABBIT
        || TargetMatch::Monster.matches(entity_type)
    {
        return true;
    }
    if let Some(tamable) = candidate.get_mob().and_then(Mob::as_tamable) {
        return !tamable.is_tame();
    }
    if candidate
        .get_player()
        .is_some_and(|player| player.is_spectator() || player.is_creative())
    {
        return false;
    }
    !fox.trusts(entity.entity_uuid)
        && entity.pose.load() != EntityPose::Sleeping
        && !entity.is_sneaking()
}

/// Vanilla `FoxBehaviorGoal.alertable`: something nearby that keeps a fox on its feet.
fn alertable(fox: &FoxEntity) -> bool {
    let entity = fox.get_entity();
    let world = entity.world.load();
    let area = entity
        .bounding_box
        .load()
        .expand(ALERT_RANGE, 6.0, ALERT_RANGE);
    let targeting = TargetPredicate::create_attackable()
        .set_base_max_distance(ALERT_RANGE)
        .ignore_visibility();
    world.get_all_at_box(&area).iter().any(|candidate| {
        is_alerting(fox, candidate.as_ref())
            && targeting.test(&world, Some(fox), candidate.as_ref())
    })
}

/// Vanilla `SleepGoal`: naps under cover by day while nothing is around.
pub struct SleepGoal {
    countdown: i32,
}

impl SleepGoal {
    /// Vanilla `WAIT_TIME_BEFORE_SLEEP`.
    const WAIT: i32 = to_goal_ticks(140);

    pub fn new(mob: &dyn Mob) -> Self {
        Self {
            countdown: mob.get_random().random_range(0..Self::WAIT),
        }
    }

    fn can_sleep(&mut self, mob: &dyn Mob) -> bool {
        if self.countdown > 0 {
            self.countdown -= 1;
            return false;
        }
        let Some(fox) = as_fox(mob) else {
            return false;
        };
        let entity = mob.get_entity();
        let world = entity.world.load();
        if !world.is_bright_outside() || entity.is_in_powder_snow.load(Relaxed) {
            return false;
        }
        let pos = entity.pos.load();
        let head = BlockPos::floored(pos.x, entity.bounding_box.load().max.y, pos.z);
        !world.can_see_sky(&head) && mob.get_walk_target_value(&head) >= 0.0 && !alertable(fox)
    }
}

impl Goal for SleepGoal {
    fn can_start(&mut self, mob: &dyn Mob) -> bool {
        let input = mob.get_mob_entity().living_entity.movement_input.load();
        if input.length_squared() > 0.0 {
            return false;
        }
        self.can_sleep(mob) || as_fox(mob).is_some_and(FoxEntity::is_sleeping)
    }

    fn should_continue(&mut self, mob: &dyn Mob) -> bool {
        self.can_sleep(mob)
    }

    fn start(&mut self, mob: &dyn Mob) {
        if let Some(fox) = as_fox(mob) {
            fox.set_sitting(false);
            fox.set_crouching(false);
            fox.set_interested(false);
            mob.get_mob_entity()
                .living_entity
                .jumping
                .store(false, Relaxed);
            fox.set_sleeping(true);
        }
        stop_navigation(mob);
        let pos = mob.get_entity().pos.load();
        mob.get_mob_entity()
            .steered()
            .move_control()
            .set_wanted_position(pos.x, pos.y, pos.z, 0.0);
    }

    fn stop(&mut self, mob: &dyn Mob) {
        self.countdown = mob.get_random().random_range(0..Self::WAIT);
        if let Some(fox) = as_fox(mob) {
            fox.clear_states();
        }
    }

    fn controls(&self) -> Controls {
        Controls::MOVE | Controls::LOOK | Controls::JUMP
    }
}

/// Vanilla `SeekShelterGoal`: runs for cover in a thunderstorm, or by day outside villages.
pub struct SeekShelterGoal {
    flee: FleeSunGoal,
    speed: f64,
    interval: i32,
    wanted: Vector3<f64>,
}

impl SeekShelterGoal {
    const INTERVAL: i32 = 100;

    pub const fn new(speed: f64) -> Self {
        Self {
            flee: FleeSunGoal::new(speed),
            speed,
            interval: to_goal_ticks(Self::INTERVAL),
            wanted: Vector3::new(0.0, 0.0, 0.0),
        }
    }

    fn find_shelter(&mut self, mob: &dyn Mob) -> bool {
        FleeSunGoal::find_hide_pos(mob)
            .inspect(|pos| self.wanted = *pos)
            .is_some()
    }
}

impl Goal for SeekShelterGoal {
    fn can_start(&mut self, mob: &dyn Mob) -> bool {
        if as_fox(mob).is_none_or(FoxEntity::is_sleeping)
            || mob.get_mob_entity().get_target().is_some()
        {
            return false;
        }
        let entity = mob.get_entity();
        let world = entity.world.load();
        let pos = entity.block_pos.load();
        if world.is_thundering() && world.can_see_sky(&pos) {
            return self.find_shelter(mob);
        }
        if self.interval > 0 {
            self.interval -= 1;
            return false;
        }
        self.interval = Self::INTERVAL;
        world.is_bright_outside()
            && world.can_see_sky(&pos)
            && !world.is_village(&pos)
            && self.find_shelter(mob)
    }

    fn should_continue(&mut self, mob: &dyn Mob) -> bool {
        self.flee.should_continue(mob)
    }

    fn start(&mut self, mob: &dyn Mob) {
        if let Some(fox) = as_fox(mob) {
            fox.clear_states();
        }
        mob.get_mob_entity()
            .steered()
            .navigator()
            .set_progress(NavigatorGoal::new(
                mob.get_entity().pos.load(),
                self.wanted,
                self.speed,
            ));
    }

    fn controls(&self) -> Controls {
        Controls::MOVE
    }
}

/// Vanilla `StrollThroughVillageGoal` (interval 200) with the fox's extra checks.
#[derive(Default)]
pub struct StrollThroughVillageGoal {
    wanted: Option<BlockPos>,
}

impl StrollThroughVillageGoal {
    const INTERVAL: i32 = to_goal_ticks(200);

    fn fox_can_move(mob: &dyn Mob) -> bool {
        as_fox(mob)
            .is_some_and(|fox| !fox.is_sleeping() && !fox.is_sitting() && !fox.is_defending())
            && mob.get_mob_entity().get_target().is_none()
    }

    fn move_to(mob: &dyn Mob, world: &World, x: i32, z: i32) -> bool {
        let y = world.get_heightmap_height(ChunkHeightmapType::MotionBlockingNoLeaves, x, z) + 1;
        let destination = Vector3::new(f64::from(x), f64::from(y), f64::from(z));
        let steered = mob.get_mob_entity().steered();
        let living = &steered.mob_entity().living_entity;
        let mut navigator = steered.navigator();
        let path = navigator.create_path(living, destination, 1);
        navigator.move_to_path(path, 1.0, living)
    }
}

impl Goal for StrollThroughVillageGoal {
    fn can_start(&mut self, mob: &dyn Mob) -> bool {
        let entity = mob.get_entity();
        let world = entity.world.load();
        if entity.has_passengers()
            || world.is_bright_outside()
            || mob.get_random().random_range(0..Self::INTERVAL) != 0
            || !world.is_close_to_village(&entity.block_pos.load(), 6)
        {
            return false;
        }
        self.wanted = land_random_pos::get_pos_weighted(mob, 15, 7, |pos| {
            -f64::from(world.sections_to_village(pumpkin_world::poi::SectionPos::of(&pos)))
        })
        .map(|pos| BlockPos::floored(pos.x, pos.y, pos.z));
        self.wanted.is_some() && Self::fox_can_move(mob)
    }

    fn should_continue(&mut self, mob: &dyn Mob) -> bool {
        self.wanted.is_some() && !mob.is_navigator_idle() && Self::fox_can_move(mob)
    }

    fn start(&mut self, mob: &dyn Mob) {
        if let Some(fox) = as_fox(mob) {
            fox.clear_states();
        }
        // vanilla `canContinueToUse` needs a path before the first `tick`
        self.tick(mob);
    }

    fn tick(&mut self, mob: &dyn Mob) {
        let Some(wanted) = self.wanted else {
            return;
        };
        if !mob.is_navigator_idle() {
            return;
        }
        let pos = mob.get_entity().pos.load();
        let center = Vector3::new(
            f64::from(wanted.0.x) + 0.5,
            f64::from(wanted.0.y) + 0.5,
            f64::from(wanted.0.z) + 0.5,
        );
        if center.squared_distance_to_vec(&pos) < 100.0 {
            return;
        }
        // vanilla heads for a point ten blocks along the way
        let bottom = Vector3::new(center.x, f64::from(wanted.0.y), center.z);
        let along = bottom + (pos - bottom) * 0.4;
        let offset = along - pos;
        let length = offset.length();
        let step = if length < 1.0e-5 {
            pos
        } else {
            pos + offset * (10.0 / length)
        };
        let step = BlockPos::floored(step.x, step.y, step.z);
        let world = mob.get_entity().world.load();
        if !Self::move_to(mob, &world, step.0.x, step.0.z) {
            let from = mob.get_entity().block_pos.load();
            let mut random = mob.get_random();
            let x = from.0.x - 8 + random.random_range(0..16);
            let z = from.0.z - 8 + random.random_range(0..16);
            Self::move_to(mob, &world, x, z);
        }
    }

    fn controls(&self) -> Controls {
        Controls::MOVE
    }
}

/// The blocks vanilla `FoxEatBerriesGoal` looks for.
pub struct BerryBush;

static BERRY_BUSH: BerryBush = BerryBush;

fn has_berries(world: &World, pos: &BlockPos) -> bool {
    let (block, state) = world.get_block_and_state_id(pos);
    if block == &Block::SWEET_BERRY_BUSH {
        NetherWartLikeProperties::from_state_id(state).age >= 2
    } else if block == &Block::CAVE_VINES {
        CaveVinesLikeProperties::from_state_id(state).berries
    } else if block == &Block::CAVE_VINES_PLANT {
        CaveVinesPlantLikeProperties::from_state_id(state).berries
    } else {
        false
    }
}

impl MoveToTargetPos for BerryBush {
    fn is_target_pos(&self, world: &World, block_pos: BlockPos) -> bool {
        has_berries(world, &block_pos)
    }

    fn get_desired_distance_to_target(&self) -> f64 {
        2.0
    }

    fn should_recalculate_path(&self, trying_time: i32) -> bool {
        trying_time % 100 == 0
    }
}

/// Vanilla `FoxEatBerriesGoal`.
pub struct EatBerriesGoal {
    inner: MoveToTargetPosGoal<BerryBush>,
    ticks_waited: i32,
}

pub fn eat_berries(speed: f64) -> EatBerriesGoal {
    EatBerriesGoal {
        inner: MoveToTargetPosGoal::new(ParentHandle::from_static(&BERRY_BUSH), speed, 12, 1),
        ticks_waited: 0,
    }
}

impl EatBerriesGoal {
    fn pick(&self, mob: &dyn Mob) {
        let Some(fox) = as_fox(mob) else {
            return;
        };
        let world = mob.get_entity().world.load_full();
        if !world.level_info.load().game_rules.mob_griefing {
            return;
        }
        let pos = self.inner.target_pos;
        let (block, state) = world.get_block_and_state_id(&pos);
        if block != &Block::SWEET_BERRY_BUSH {
            CaveVinesBlock::pick_berries(&world, &pos, fox);
            return;
        }
        let mut props = NetherWartLikeProperties::from_state_id(state);
        let mut count: u8 = 1 + mob.get_random().random_range(0..2) + u8::from(props.age == 3);
        if fox.mouth_item().is_empty() {
            fox.mob_entity.set_item_slot_and_drop_when_killed(
                &pumpkin_data::data_component_impl::EquipmentSlot::MAIN_HAND,
                ItemStack::new(1, &Item::SWEET_BERRIES),
            );
            count -= 1;
        }
        if count > 0 {
            world.drop_stack(&pos, ItemStack::new(count, &Item::SWEET_BERRIES));
        }
        fox.play_entity_sound(Sound::BlockSweetBerryBushPickBerries, 1.0, 1.0);
        props.age = 1;
        world.set_block_state(&pos, props.to_state_id(block), BlockFlags::NOTIFY_LISTENERS);
        world.emit_game_event_with_context(
            GameEvent::BlockChange.name(),
            pos.to_centered_f64(),
            &GameEventContext {
                source_entity: Some(fox),
            },
        );
    }
}

impl Goal for EatBerriesGoal {
    fn can_start(&mut self, mob: &dyn Mob) -> bool {
        as_fox(mob).is_some_and(|fox| !fox.is_sleeping()) && self.inner.can_start(mob)
    }

    fn should_continue(&mut self, mob: &dyn Mob) -> bool {
        self.inner.should_continue(mob)
    }

    fn start(&mut self, mob: &dyn Mob) {
        self.ticks_waited = 0;
        if let Some(fox) = as_fox(mob) {
            fox.set_sitting(false);
        }
        self.inner.reached = false;
        self.inner.start(mob);
    }

    fn tick(&mut self, mob: &dyn Mob) {
        if self.inner.is_reached_target() {
            if self.ticks_waited >= 40 {
                self.pick(mob);
            } else {
                self.ticks_waited += 1;
            }
        } else if mob.get_random().random::<f32>() < 0.05 {
            mob.get_entity().play_sound(Sound::EntityFoxSniff);
        }
        self.inner.tick(mob);
    }

    fn should_run_every_tick(&self) -> bool {
        true
    }

    fn controls(&self) -> Controls {
        self.inner.controls()
    }
}

/// Vanilla `FoxSearchForItemsGoal`: an empty-mouthed fox runs for dropped items.
pub struct SearchForItemsGoal;

impl SearchForItemsGoal {
    /// The first item within 8 blocks that can be picked up now.
    fn find_item(mob: &dyn Mob) -> Option<Vector3<f64>> {
        let entity = mob.get_entity();
        let area: BoundingBox = entity.bounding_box.load().expand(8.0, 8.0, 8.0);
        entity
            .world
            .load()
            .get_entities_at_box(&area)
            .iter()
            .find(|candidate| {
                candidate.get_item_entity().is_some_and(|item| {
                    item.get_pickup_delay() == 0 && !item.get_entity().is_removed()
                })
            })
            .map(|item| item.get_entity().pos.load())
    }

    fn move_to(mob: &dyn Mob, item: Vector3<f64>) {
        mob.get_mob_entity()
            .steered()
            .navigator()
            .set_progress(NavigatorGoal::new(
                mob.get_entity().pos.load(),
                item,
                f64::from(1.2f32),
            ));
    }
}

impl Goal for SearchForItemsGoal {
    fn can_start(&mut self, mob: &dyn Mob) -> bool {
        let Some(fox) = as_fox(mob) else {
            return false;
        };
        fox.mouth_item().is_empty()
            && fox.mob_entity.get_target().is_none()
            && fox
                .mob_entity
                .living_entity
                .get_last_hurt_by_mob()
                .is_none()
            && fox.can_move()
            && mob.get_random().random_range(0..to_goal_ticks(10)) == 0
            && Self::find_item(mob).is_some()
    }

    fn start(&mut self, mob: &dyn Mob) {
        if let Some(item) = Self::find_item(mob) {
            Self::move_to(mob, item);
        }
    }

    fn tick(&mut self, mob: &dyn Mob) {
        if as_fox(mob).is_some_and(|fox| fox.mouth_item().is_empty())
            && let Some(item) = Self::find_item(mob)
        {
            Self::move_to(mob, item);
        }
    }

    fn controls(&self) -> Controls {
        Controls::MOVE
    }
}

/// Vanilla `PerchAndSearchGoal`: sits down and looks around.
#[derive(Default)]
pub struct PerchAndSearchGoal {
    rel_x: f64,
    rel_z: f64,
    look_time: i32,
    looks_remaining: i32,
}

impl PerchAndSearchGoal {
    fn reset_look(&mut self, mob: &dyn Mob) {
        let mut random = mob.get_random();
        let angle = std::f64::consts::TAU * random.random::<f64>();
        self.rel_x = angle.cos();
        self.rel_z = angle.sin();
        self.look_time = self.get_tick_count(80 + random.random_range(0..20));
    }
}

impl Goal for PerchAndSearchGoal {
    fn can_start(&mut self, mob: &dyn Mob) -> bool {
        let Some(fox) = as_fox(mob) else {
            return false;
        };
        fox.mob_entity
            .living_entity
            .get_last_hurt_by_mob()
            .is_none()
            && mob.get_random().random::<f32>() < 0.02
            && !fox.is_sleeping()
            && fox.mob_entity.get_target().is_none()
            && mob.is_navigator_idle()
            && !alertable(fox)
            && !fox.is_pouncing()
            && !fox.is_crouching()
    }

    fn should_continue(&mut self, _mob: &dyn Mob) -> bool {
        self.looks_remaining > 0
    }

    fn start(&mut self, mob: &dyn Mob) {
        self.reset_look(mob);
        self.looks_remaining = 2 + mob.get_random().random_range(0..3);
        if let Some(fox) = as_fox(mob) {
            fox.set_sitting(true);
        }
        stop_navigation(mob);
    }

    fn stop(&mut self, mob: &dyn Mob) {
        if let Some(fox) = as_fox(mob) {
            fox.set_sitting(false);
        }
    }

    fn tick(&mut self, mob: &dyn Mob) {
        self.look_time -= 1;
        if self.look_time <= 0 {
            self.looks_remaining -= 1;
            self.reset_look(mob);
        }
        let entity = mob.get_entity();
        let pos = entity.pos.load();
        mob.get_mob_entity()
            .look_control
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .look_at_with_range(
                pos.x + self.rel_x,
                entity.get_eye_y(),
                pos.z + self.rel_z,
                mob.get_max_head_rotation(),
                mob.get_max_look_pitch_change(),
            );
    }

    fn controls(&self) -> Controls {
        Controls::MOVE | Controls::LOOK
    }
}
