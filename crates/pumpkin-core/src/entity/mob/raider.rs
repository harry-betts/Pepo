use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};

use crossbeam::atomic::AtomicCell;
use pumpkin_data::data_component_impl::{BannerPatternsImpl, EquipmentSlot};
use pumpkin_data::dye_color::DyeColor;
use pumpkin_data::entity::EntityType;
use pumpkin_data::item::Item;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::sound::Sound;
use pumpkin_data::tag::{self, Taggable};
use pumpkin_data::tracked_data;
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_util::math::vector3::Vector3;
use pumpkin_util::text::TextComponent;

use crate::entity::ai::behavior::fleeing::Flee;
use crate::entity::ai::goal::revenge::RevengeGoal;
use crate::entity::ai::goal::{Controls, Goal};
use crate::entity::ai::pathfinder::NavigatorGoal;
use crate::entity::ai::target_match::TargetMatch;
use crate::entity::mob::Mob;
use crate::entity::mob::patrol::{PatrolData, PatrollingMonster};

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
pub fn create_ominous_banner() -> ItemStack {
    use pumpkin_data::data_component::DataComponent;
    use pumpkin_data::data_component_impl::{
        BannerPatternLayer, BannerPatternsImpl, CustomNameImpl, DataComponentImpl,
    };
    let mut stack = ItemStack::new(1, &Item::WHITE_BANNER);
    stack.patch.push((
        DataComponent::CustomName,
        Some(
            CustomNameImpl {
                name: TextComponent::translate("block.minecraft.ominous_banner", []),
            }
            .to_dyn(),
        ),
    ));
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
    stack
}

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

/// Vanilla compares the whole stack with `Raid.getOminousBannerInstance`; here the white banner must
/// carry the ominous pattern layers.
#[must_use]
pub fn is_ominous_banner(stack: &ItemStack) -> bool {
    if stack.item.id != Item::WHITE_BANNER.id {
        return false;
    }
    stack
        .get_data_component::<BannerPatternsImpl>()
        .is_some_and(|patterns| {
            patterns.layers.len() == OMINOUS_BANNER_LAYERS.len()
                && patterns
                    .layers
                    .iter()
                    .zip(OMINOUS_BANNER_LAYERS.iter())
                    .all(|(layer, (pattern, color))| {
                        layer.pattern.trim_start_matches("minecraft:")
                            == pattern.trim_start_matches("minecraft:")
                            && layer.color == *color
                    })
        })
}

pub struct RaiderData {
    pub patrol_data: PatrolData,
    pub wave: AtomicI32,
    pub can_join_raid: AtomicBool,
    pub ticks_outside_raid: AtomicI32,
    pub is_celebrating: AtomicBool,
    pub raid_id: AtomicCell<Option<i32>>,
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

    fn apply_raid_buffs(&self, _wave: i32, _is_captain: bool) {}

    /// Vanilla `Raider.die`: a patrol captain wearing the ominous banner, killed by a player outside
    /// a raid, gives that player Bad Omen (the level goes up by one per kill, up to 4).
    fn on_raider_die(&self, source: Option<&dyn crate::entity::EntityBase>) {
        if !self.is_patrol_leader() || self.has_active_raid() {
            return;
        }
        let head = self
            .get_mob_entity()
            .living_entity
            .entity_equipment
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(&EquipmentSlot::HEAD);
        if !is_ominous_banner(&head) {
            return;
        }
        let Some(player) = source.and_then(|s| s.get_player()) else {
            return;
        };
        let amplifier = player
            .get_effect(&pumpkin_data::effect::StatusEffect::BAD_OMEN)
            .map_or(0, |e| (i32::from(e.amplifier) + 1).min(4));
        player.add_effect(pumpkin_data::potion::Effect {
            effect_type: &pumpkin_data::effect::StatusEffect::BAD_OMEN,
            duration: 120_000,
            amplifier: amplifier as u8,
            ambient: false,
            show_particles: false,
            show_icon: true,
            blend: false,
        });
    }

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

/// Goal for raiders to pick up dropped ominous banners and become raid / patrol leaders.
pub struct ObtainRaidLeaderBannerGoal;

impl Goal for ObtainRaidLeaderBannerGoal {
    fn can_start(&mut self, mob: &dyn Mob) -> bool {
        let Some(raider) = mob.as_raider() else {
            return false;
        };
        if !raider.can_be_leader() || raider.is_patrol_leader() {
            return false;
        }
        // Check if dropped banner nearby
        let entity = mob.get_entity();
        let world = entity.world.load();
        let bb = entity.bounding_box.load().expand(16.0, 4.0, 16.0);
        let nearby = world.get_entities_at_box(&bb);

        nearby
            .iter()
            .any(|e| *e.get_entity().entity_type == EntityType::ITEM)
    }

    fn controls(&self) -> Controls {
        Controls::MOVE
    }

    fn tick(&mut self, mob: &dyn Mob) {
        let Some(raider) = mob.as_raider() else {
            return;
        };
        if !raider.can_be_leader() || raider.is_patrol_leader() {
            return;
        }

        let entity = mob.get_entity();
        let pos = entity.pos.load();
        let world = entity.world.load();
        let bb = entity.bounding_box.load().expand(16.0, 4.0, 16.0);
        let nearby = world.get_entities_at_box(&bb);

        for cand in nearby {
            if *cand.get_entity().entity_type == EntityType::ITEM {
                let cand_pos = cand.get_entity().pos.load();
                let dist = pos.squared_distance_to_vec(&cand_pos);
                if dist < 2.0 {
                    raider.set_patrol_leader(true);
                    let banner = create_ominous_banner();
                    let living = &mob.get_mob_entity().living_entity;
                    if let Ok(mut equipment) = living.entity_equipment.try_lock() {
                        equipment.put(&EquipmentSlot::HEAD, banner.clone());
                        drop(equipment);
                        living.send_equipment_changes(&[(EquipmentSlot::HEAD, banner)]);
                    }
                    cand.get_entity().remove();
                    break;
                }
                let steered = mob.get_mob_entity().steered();
                let mut nav = steered.navigator();
                nav.set_progress(NavigatorGoal {
                    current_progress: pos,
                    destination: cand_pos,
                    speed: 1.15,
                    reach: 1,
                });
                break;
            }
        }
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
