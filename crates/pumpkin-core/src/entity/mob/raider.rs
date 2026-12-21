use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};

use crossbeam::atomic::AtomicCell;
use pumpkin_data::attributes::Attributes;
use pumpkin_data::data_component_impl::EquipmentSlot;
use pumpkin_data::dye_color::DyeColor;
use pumpkin_data::entity::EntityType;
use pumpkin_data::item::Item;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::sound::Sound;
use pumpkin_data::tag::{self, Taggable};
use pumpkin_data::tracked_data;
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_util::Difficulty;
use pumpkin_util::math::vector3::Vector3;
use rand::RngExt;

use crate::entity::EntityBase;
use crate::entity::ai::behavior::fleeing::Flee;
use crate::entity::ai::goal::break_door::BreakDoorGoal;
use crate::entity::ai::goal::open_door::OpenDoorGoal;
use crate::entity::ai::goal::revenge::RevengeGoal;
use crate::entity::ai::goal::to_goal_ticks;
use crate::entity::ai::goal::{Controls, Goal};
use crate::entity::ai::pathfinder::NavigatorGoal;
use crate::entity::ai::target_match::TargetMatch;
use crate::entity::item::ItemEntity;
use crate::entity::mob::Mob;
use crate::entity::mob::patrol::{PatrolData, PatrollingMonster};
use crate::entity::mob::spawn::EntitySpawnReason;

#[must_use]
pub fn is_raider(entity_type: &'static EntityType) -> bool {
    entity_type.has_tag(&tag::EntityType::MINECRAFT_RAIDERS)
}

/// Vanilla `HurtByTargetGoal(this, Raider.class).setAlertOthers()`.
#[must_use]
pub fn revenge_goal() -> Box<RevengeGoal> {
    Box::new(RevengeGoal::new(true).ignoring(is_raider).alerting_others())
}

/// Illagers keep 8 blocks from a creaking.
#[must_use]
pub const fn flee_creaking(priority: u8, walk_speed: f64, sprint_speed: f64) -> Flee {
    Flee::new(
        priority,
        TargetMatch::Type(&EntityType::CREAKING),
        8.0,
        walk_speed,
        sprint_speed,
    )
}

#[must_use]
/// Vanilla `Raid.getOminousBannerInstance` (`getBannerComponentPatch`): banner patterns, a tooltip display that
/// hides them, the `block.minecraft.ominous_banner` item name and uncommon rarity.
pub fn create_ominous_banner() -> ItemStack {
    use pumpkin_data::data_component::DataComponent;
    use pumpkin_data::data_component_impl::{
        BannerPatternLayer, BannerPatternsImpl, DataComponentImpl, ItemNameImpl, ItemNameValue,
        Rarity, RarityImpl, TooltipDisplayImpl,
    };
    let mut stack = ItemStack::new(1, &Item::WHITE_BANNER);
    stack.patch.push((
        DataComponent::BannerPatterns,
        Some(
            BannerPatternsImpl {
                layers: OMINOUS_BANNER_LAYERS
                    .iter()
                    .map(|(pattern, color)| BannerPatternLayer {
                        pattern: (*pattern).to_string(),
                        color: *color,
                    })
                    .collect(),
            }
            .to_dyn(),
        ),
    ));
    stack.patch.push((
        DataComponent::TooltipDisplay,
        Some(
            TooltipDisplayImpl {
                split_lines: true,
                hide_tooltip: false,
                hidden_components: vec![DataComponent::BannerPatterns],
            }
            .to_dyn(),
        ),
    ));
    stack.patch.push((
        DataComponent::ItemName,
        Some(
            ItemNameImpl {
                name: ItemNameValue::translation(OMINOUS_BANNER_PATTERN_NAME),
            }
            .to_dyn(),
        ),
    ));
    stack.patch.push((
        DataComponent::Rarity,
        Some(
            RarityImpl {
                rarity: Rarity::Uncommon,
            }
            .to_dyn(),
        ),
    ));
    stack
}

/// Vanilla `Raid.OMINOUS_BANNER_PATTERN_NAME` (translation key).
const OMINOUS_BANNER_PATTERN_NAME: &str = "block.minecraft.ominous_banner";

const OMINOUS_BANNER_LAYERS: [(&str, DyeColor); 8] = [
    ("minecraft:rhombus", DyeColor::Cyan),
    ("minecraft:stripe_bottom", DyeColor::LightGray),
    ("minecraft:stripe_center", DyeColor::Gray),
    ("minecraft:border", DyeColor::LightGray),
    ("minecraft:stripe_middle", DyeColor::Black),
    ("minecraft:half_horizontal", DyeColor::LightGray),
    ("minecraft:circle", DyeColor::LightGray),
    ("minecraft:border", DyeColor::Black),
];

/// Vanilla `ItemStack.matches(stack, Raid.getOminousBannerInstance(..))`: same count, item and components.
///
/// Pattern ids are compared namespaced (Pumpkin keeps the spelling it read: `rhombus` or `minecraft:rhombus`).
#[must_use]
pub fn is_ominous_banner(stack: &ItemStack) -> bool {
    use pumpkin_data::data_component_impl::BannerPatternsImpl;
    if stack.item.id != Item::WHITE_BANNER.id {
        return false;
    }
    let mut normalized = stack.clone();
    if let Some(mut patterns) = stack.get_data_component::<BannerPatternsImpl>().cloned() {
        for layer in &mut patterns.layers {
            if !layer.pattern.contains(':') {
                layer.pattern = format!("minecraft:{}", layer.pattern);
            }
        }
        normalized.set_data_component(patterns);
    }
    normalized.are_equal(&create_ominous_banner())
}

pub struct RaiderData {
    pub patrol_data: PatrolData,
    pub wave: AtomicI32,
    pub can_join_raid: AtomicBool,
    pub ticks_outside_raid: AtomicI32,
    pub is_celebrating: AtomicBool,
    pub raid_id: AtomicCell<Option<i32>>,
    /// Loaded with a `RaidId` and not yet entered into its wave again.
    pub loaded_in_raid: AtomicBool,
}

impl Default for RaiderData {
    fn default() -> Self {
        Self {
            patrol_data: PatrolData::default(),
            wave: AtomicI32::new(0),
            can_join_raid: AtomicBool::new(false),
            ticks_outside_raid: AtomicI32::new(0),
            is_celebrating: AtomicBool::new(false),
            raid_id: AtomicCell::new(None),
            loaded_in_raid: AtomicBool::new(false),
        }
    }
}

pub trait Raider: PatrollingMonster {
    fn get_raider_data(&self) -> &RaiderData;

    fn can_join_raid(&self) -> bool {
        self.get_raider_data().can_join_raid.load(Ordering::Relaxed)
    }

    fn set_can_join_raid(&self, can_join: bool) {
        self.get_raider_data()
            .can_join_raid
            .store(can_join, Ordering::Relaxed);
    }

    fn get_wave(&self) -> i32 {
        self.get_raider_data().wave.load(Ordering::Relaxed)
    }

    fn set_wave(&self, wave: i32) {
        self.get_raider_data().wave.store(wave, Ordering::Relaxed);
    }

    fn is_celebrating(&self) -> bool {
        self.get_raider_data()
            .is_celebrating
            .load(Ordering::Relaxed)
    }

    fn set_celebrating(&self, celebrating: bool) {
        self.get_raider_data()
            .is_celebrating
            .store(celebrating, Ordering::Relaxed);
        let entity = &self.get_mob_entity().living_entity.entity;
        entity.set_synced_data(tracked_data::pillager::IS_CELEBRATING, celebrating);
    }

    fn has_active_raid(&self) -> bool {
        self.get_raider_data().raid_id.load().is_some()
    }

    fn is_captain(&self) -> bool {
        self.is_patrol_leader()
    }

    fn get_celebrate_sound(&self) -> Sound;

    /// Vanilla `Raider.applyRaidBuffs`; `enchant_odds` is `Raid.getEnchantOdds`.
    fn apply_raid_buffs(&self, _wave: i32, _enchant_odds: f32) {}

    /// Vanilla `Raider.finalizeSpawn` over `PatrollingMonster.finalizeSpawn`.
    fn finalize_raider_spawn(&self, reason: EntitySpawnReason) {
        let natural_witch = reason == EntitySpawnReason::Natural
            && self.get_mob_entity().living_entity.entity.entity_type == &EntityType::WITCH;
        self.set_can_join_raid(!natural_witch);
        self.finalize_patrol_spawn(reason);
    }

    /// Vanilla 26.3 `Raider.die` only updates the active raid. The Bad Omen of earlier versions is gone: a captain
    /// drops an ominous bottle through its loot table instead.
    fn on_raider_die(&self, _source: Option<&dyn crate::entity::EntityBase>) {}

    fn write_raider_nbt(&self, nbt: &mut NbtCompound) {
        self.write_patrol_nbt(nbt);
        let data = self.get_raider_data();
        nbt.put_int("Wave", data.wave.load(Ordering::Relaxed));
        nbt.put_bool("CanJoinRaid", data.can_join_raid.load(Ordering::Relaxed));
        if let Some(raid_id) = data.raid_id.load() {
            nbt.put_int("RaidId", raid_id);
        }
    }

    fn read_raider_nbt(&self, nbt: &NbtCompound) {
        self.read_patrol_nbt(nbt);
        let data = self.get_raider_data();
        if let Some(wave) = nbt.get_int("Wave") {
            data.wave.store(wave, Ordering::Relaxed);
        }
        if let Some(can_join) = nbt.get_bool("CanJoinRaid") {
            data.can_join_raid.store(can_join, Ordering::Relaxed);
        }
        if let Some(raid_id) = nbt.get_int("RaidId") {
            data.raid_id.store(Some(raid_id));
            data.loaded_in_raid.store(true, Ordering::Relaxed);
            crate::world::raid::RAIDERS_LOADED_IN_RAID.store(true, Ordering::Release);
        }
    }
}

/// Goal for raiders holding ground during patrols when spotting distant targets, alerting nearby raiders.
pub struct HoldGroundAttackGoal {
    hostile_radius_sqr: f64,
}

impl HoldGroundAttackGoal {
    #[must_use]
    pub fn new(hostile_radius: f32) -> Self {
        Self {
            hostile_radius_sqr: f64::from(hostile_radius * hostile_radius),
        }
    }
}

impl Goal for HoldGroundAttackGoal {
    fn can_start(&mut self, mob: &dyn Mob) -> bool {
        let Some(raider) = mob.as_raider() else {
            return false;
        };
        if raider.has_active_raid() || !raider.is_patrolling() {
            return false;
        }
        let target = mob.get_mob_entity().get_target().clone();
        target.is_some()
    }

    fn should_continue(&mut self, mob: &dyn Mob) -> bool {
        let target = mob.get_mob_entity().get_target().clone();
        target.is_some()
    }

    fn start(&mut self, mob: &dyn Mob) {
        mob.get_mob_entity().steered().navigator().stop();

        let target = mob.get_mob_entity().get_target().clone();
        if let Some(target) = target {
            let entity = mob.get_entity();
            let world = entity.world.load();
            let bb = entity.bounding_box.load().expand(8.0, 8.0, 8.0);
            let nearby = world.get_entities_at_box(&bb);

            for cand in nearby {
                if cand.get_entity().entity_id != entity.entity_id
                    && let Some(cand_mob) = cand.get_mob()
                    && cand_mob.as_raider().is_some()
                {
                    cand_mob.get_mob_entity().set_target(Some(target.clone()));
                }
            }
        }
    }

    fn controls(&self) -> Controls {
        Controls::MOVE | Controls::LOOK
    }

    fn tick(&mut self, mob: &dyn Mob) {
        let target = mob.get_mob_entity().get_target().clone();
        if let Some(target) = target {
            let mob_pos = mob.get_entity().pos.load();
            let target_pos = target.get_entity().pos.load();
            let dist_sq = mob_pos.squared_distance_to_vec(&target_pos);

            if dist_sq > self.hostile_radius_sqr {
                mob.get_mob_entity()
                    .look_control
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .look_at_entity_with_range(&target, 30.0, 30.0);
            }
        }
    }
}

/// Vanilla `Raider.ObtainRaidLeaderBannerGoal`: a raider of a running raid whose wave has no
/// living leader fetches a dropped ominous banner.
#[derive(Default)]
pub struct ObtainRaidLeaderBannerGoal {
    banner: Option<Arc<dyn EntityBase>>,
}

impl ObtainRaidLeaderBannerGoal {
    fn cannot_pick_up_banner(mob: &dyn Mob) -> bool {
        let Some(raider) = mob.as_raider() else {
            return true;
        };
        let Some(raid_id) = raider.get_raider_data().raid_id.load() else {
            return true;
        };
        if !raider.can_be_leader() {
            return true;
        }
        let wearing = mob
            .get_mob_entity()
            .living_entity
            .entity_equipment
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .equipment
            .get(&EquipmentSlot::HEAD)
            .is_some_and(is_ominous_banner);
        if wearing {
            return true;
        }
        let world = mob.get_entity().world.load();
        let leader = {
            let raids = world
                .raids
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let Some(raid) = raids.get(raid_id) else {
                return true;
            };
            if raid.is_over() {
                return true;
            }
            raid.group_to_leader_map.get(&raider.get_wave()).copied()
        };
        leader
            .and_then(|uuid| world.get_entity_by_uuid(uuid))
            .is_some_and(|leader| leader.get_entity().is_alive())
    }

    fn is_wanted_banner(candidate: &dyn EntityBase) -> bool {
        candidate.get_entity().is_alive()
            && candidate
                .cast_any()
                .downcast_ref::<ItemEntity>()
                .is_some_and(|item| {
                    item.get_pickup_delay() == 0
                        && is_ominous_banner(
                            &item
                                .get_item_stack()
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner),
                        )
                })
    }
}

impl Goal for ObtainRaidLeaderBannerGoal {
    fn can_start(&mut self, mob: &dyn Mob) -> bool {
        if Self::cannot_pick_up_banner(mob) {
            return false;
        }
        let entity = mob.get_entity();
        let range = mob
            .get_mob_entity()
            .living_entity
            .get_attribute_value(&Attributes::FOLLOW_RANGE);
        let area = entity.bounding_box.load().expand(range, 8.0, range);
        self.banner = entity
            .world
            .load()
            .get_entities_at_box(&area)
            .into_iter()
            .find(|candidate| Self::is_wanted_banner(candidate.as_ref()));
        self.banner.is_some()
    }

    fn should_continue(&mut self, mob: &dyn Mob) -> bool {
        self.banner
            .as_ref()
            .is_some_and(|banner| !banner.get_entity().is_removed())
            && !mob.is_navigator_idle()
            && !Self::cannot_pick_up_banner(mob)
    }

    fn start(&mut self, mob: &dyn Mob) {
        if let Some(banner) = &self.banner {
            let pos = banner.get_entity().pos.load();
            let mob_entity = mob.get_mob_entity();
            mob_entity.steered().navigator().move_to_coords(
                pos.x,
                pos.y,
                pos.z,
                f64::from(1.15f32),
                &mob_entity.living_entity,
            );
        }
    }

    fn stop(&mut self, _mob: &dyn Mob) {
        self.banner = None;
    }

    fn tick(&mut self, mob: &dyn Mob) {
        let Some(banner) = &self.banner else {
            return;
        };
        let entity = mob.get_entity();
        if banner.get_entity().is_removed()
            || banner
                .get_entity()
                .pos
                .load()
                .squared_distance_to_vec(&entity.pos.load())
                >= 1.414 * 1.414
            || Self::cannot_pick_up_banner(mob)
        {
            return;
        }
        let Some(raider) = mob.as_raider() else {
            return;
        };
        let Some(raid_id) = raider.get_raider_data().raid_id.load() else {
            return;
        };
        // vanilla `Raider.pickUpItem` then `Raid.setLeader`
        banner.get_entity().remove();
        let mob_entity = mob.get_mob_entity();
        mob_entity
            .set_item_slot_and_drop_when_killed(&EquipmentSlot::HEAD, create_ominous_banner());
        raider.set_patrol_leader(true);
        let world = entity.world.load();
        if let Some(raid) = world
            .raids
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get_mut(raid_id)
        {
            raid.group_to_leader_map
                .insert(raider.get_wave(), entity.entity_uuid);
        }
    }

    fn controls(&self) -> Controls {
        Controls::MOVE
    }
}

/// Vanilla `Vindicator.VindicatorBreakDoorGoal`: breaks doors on normal and hard, in a raid only.
pub struct RaidDoorBreakGoal(BreakDoorGoal);

impl Default for RaidDoorBreakGoal {
    fn default() -> Self {
        Self(BreakDoorGoal::new(Arc::new(|difficulty| {
            matches!(difficulty, Difficulty::Normal | Difficulty::Hard)
        })))
    }
}

fn in_raid(mob: &dyn Mob) -> bool {
    mob.as_raider().is_some_and(Raider::has_active_raid)
}

impl Goal for RaidDoorBreakGoal {
    fn can_start(&mut self, mob: &dyn Mob) -> bool {
        in_raid(mob)
            && mob.get_random().random_range(0..to_goal_ticks(10)) == 0
            && self.0.can_start(mob)
    }

    fn should_continue(&mut self, mob: &dyn Mob) -> bool {
        in_raid(mob) && self.0.should_continue(mob)
    }

    fn start(&mut self, mob: &dyn Mob) {
        self.0.start(mob);
        mob.get_mob_entity()
            .living_entity
            .no_action_time
            .store(0, Ordering::Relaxed);
    }

    fn stop(&mut self, mob: &dyn Mob) {
        self.0.stop(mob);
    }

    fn tick(&mut self, mob: &dyn Mob) {
        self.0.tick(mob);
    }

    fn should_run_every_tick(&self) -> bool {
        true
    }
}

/// Vanilla `AbstractIllager.RaiderOpenDoorGoal`.
pub struct RaidOpenDoorGoal(OpenDoorGoal);

impl Default for RaidOpenDoorGoal {
    fn default() -> Self {
        Self(OpenDoorGoal::new(false))
    }
}

impl Goal for RaidOpenDoorGoal {
    fn can_start(&mut self, mob: &dyn Mob) -> bool {
        in_raid(mob) && self.0.can_start(mob)
    }

    fn should_continue(&mut self, mob: &dyn Mob) -> bool {
        self.0.should_continue(mob)
    }

    fn start(&mut self, mob: &dyn Mob) {
        self.0.start(mob);
    }

    fn stop(&mut self, mob: &dyn Mob) {
        self.0.stop(mob);
    }

    fn tick(&mut self, mob: &dyn Mob) {
        self.0.tick(mob);
    }

    fn should_run_every_tick(&self) -> bool {
        true
    }
}

/// Goal for raiders celebrating victory.
pub struct RaiderCelebrationGoal;

impl Goal for RaiderCelebrationGoal {
    fn can_start(&mut self, mob: &dyn Mob) -> bool {
        let Some(raider) = mob.as_raider() else {
            return false;
        };
        let target = mob.get_mob_entity().get_target().clone();
        target.is_none() && raider.is_celebrating()
    }

    fn should_continue(&mut self, mob: &dyn Mob) -> bool {
        let Some(raider) = mob.as_raider() else {
            return false;
        };
        let target = mob.get_mob_entity().get_target().clone();
        target.is_none() && raider.is_celebrating()
    }

    fn start(&mut self, mob: &dyn Mob) {
        if let Some(raider) = mob.as_raider() {
            raider.set_celebrating(true);
        }
    }

    fn stop(&mut self, mob: &dyn Mob) {
        if let Some(raider) = mob.as_raider() {
            raider.set_celebrating(false);
        }
    }

    fn tick(&mut self, mob: &dyn Mob) {
        let Some(raider) = mob.as_raider() else {
            return;
        };
        let entity = mob.get_entity();
        let pos = entity.pos.load();
        let world = entity.world.load();

        let r: f32 = rand::random();
        if r < 0.02 && !entity.silent.load(Ordering::Relaxed) {
            world.play_sound(
                raider.get_celebrate_sound(),
                pumpkin_data::sound::SoundCategory::Hostile,
                &pos,
            );
        }
    }
}

/// Goal for moving through village homes during active raids.
pub struct RaiderMoveThroughVillageGoal {
    speed_modifier: f64,
}

impl RaiderMoveThroughVillageGoal {
    #[must_use]
    pub const fn new(speed_modifier: f64) -> Self {
        Self { speed_modifier }
    }
}

impl Goal for RaiderMoveThroughVillageGoal {
    fn can_start(&mut self, mob: &dyn Mob) -> bool {
        let Some(raider) = mob.as_raider() else {
            return false;
        };
        if !raider.has_active_raid() {
            return false;
        }
        let target = mob.get_mob_entity().get_target().clone();
        target.is_none()
    }

    fn controls(&self) -> Controls {
        Controls::MOVE
    }

    fn tick(&mut self, mob: &dyn Mob) {
        let entity = mob.get_entity();
        let pos = entity.pos.load();
        let steered = mob.get_mob_entity().steered();
        let mut nav = steered.navigator();

        if nav.is_idle() {
            let dx: f64 = (rand::random::<f64>() - 0.5) * 32.0;
            let dz: f64 = (rand::random::<f64>() - 0.5) * 32.0;
            let dest = Vector3::new(pos.x + dx, pos.y, pos.z + dz);
            nav.set_progress(NavigatorGoal {
                current_progress: pos,
                destination: dest,
                speed: self.speed_modifier,
                reach: 1,
            });
        }
    }
}

pub use crate::entity::ai::goal::pathfind_to_raid::PathfindToRaidGoal;
