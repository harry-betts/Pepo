use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use uuid::Uuid;

use pepo_data::data_component_impl::EquipmentSlot;
use pepo_data::effect::StatusEffect;
use pepo_data::entity::EntityType;
use pepo_data::poi_type::PoiType;
use pepo_data::potion::Effect;
use pepo_data::sound::{Sound, SoundCategory};
use pepo_data::tag::{PointOfInterestType, Taggable};
use pepo_nbt::compound::NbtCompound;
use pepo_nbt::tag::NbtTag;
use pepo_util::difficulty::Difficulty;
use pepo_util::math::position::BlockPos;
use pepo_util::math::vector3::Vector3;
use pepo_util::text::TextComponent;
use pepo_world::poi::{Occupancy, SectionPos};

use crate::entity::EntityBase;
use crate::entity::mob::raider::{Raider, create_ominous_banner};
use crate::entity::mob::spawn::{EntitySpawnReason, finalize_spawn};
use crate::entity::r#type::from_type;
use crate::world::World;
use crate::world::bossbar::{Bossbar, BossbarColor, BossbarDivisions};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RaidStatus {
    Ongoing,
    Victory,
    Loss,
    Stopped,
}

impl RaidStatus {
    #[must_use]
    pub const fn get_serialized_name(self) -> &'static str {
        match self {
            Self::Ongoing => "ongoing",
            Self::Victory => "victory",
            Self::Loss => "loss",
            Self::Stopped => "stopped",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RaiderType {
    Vindicator,
    Evoker,
    Pillager,
    Witch,
    Ravager,
}

impl RaiderType {
    pub const VALUES: [Self; 5] = [
        Self::Vindicator,
        Self::Evoker,
        Self::Pillager,
        Self::Witch,
        Self::Ravager,
    ];

    #[must_use]
    pub const fn entity_type(self) -> &'static EntityType {
        match self {
            Self::Vindicator => &EntityType::VINDICATOR,
            Self::Evoker => &EntityType::EVOKER,
            Self::Pillager => &EntityType::PILLAGER,
            Self::Witch => &EntityType::WITCH,
            Self::Ravager => &EntityType::RAVAGER,
        }
    }

    #[must_use]
    pub const fn spawns_per_wave(self) -> &'static [i32; 8] {
        match self {
            Self::Vindicator => &[0, 0, 2, 0, 1, 4, 2, 5],
            Self::Evoker => &[0, 0, 0, 0, 0, 1, 1, 2],
            Self::Pillager => &[0, 4, 3, 3, 4, 4, 4, 2],
            Self::Witch => &[0, 0, 0, 0, 3, 0, 0, 1],
            Self::Ravager => &[0, 0, 0, 1, 0, 1, 0, 2],
        }
    }
}

/// Set when a raider with a saved `RaidId` is read, so `Raids::tick` re-enters it before the raids tick.
pub static RAIDERS_LOADED_IN_RAID: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

pub struct Raid {
    pub id: i32,
    pub center: BlockPos,
    pub status: RaidStatus,
    pub active: bool,
    pub started: bool,
    pub ticks_active: u64,
    pub raid_omen_level: i32,
    pub groups_spawned: i32,
    pub num_groups: i32,
    pub raid_cooldown_ticks: i32,
    pub post_raid_ticks: i32,
    pub celebration_ticks: u32,
    pub total_health: f32,
    pub bossbar: Bossbar,
    /// The progress and title the bar's viewers last got (vanilla `ServerBossEvent` only sends a changed value).
    sent_health: f32,
    sent_title: TextComponent,
    pub group_to_leader_map: HashMap<i32, Uuid>,
    pub group_raider_map: HashMap<i32, HashSet<Uuid>>,
    pub heroes_of_the_village: HashSet<Uuid>,
    /// Centres of the other active raids, set each tick.
    other_centers: Vec<BlockPos>,
    pub players_in_raid: HashSet<Uuid>,
    /// The entity id each viewer had when it got the bar: vanilla's `ServerBossEvent` holds `ServerPlayer` objects, so a
    /// player who logged out and back in is a new viewer and gets the bar again.
    viewer_entity_ids: HashMap<Uuid, i32>,
    /// Each raider's health when last seen: vanilla's `updateRaiders` takes a dropped raider's health off the total
    /// even when the entity is no longer in the level (it holds the `Raider` object, Pepo only the UUID).
    raider_health: HashMap<Uuid, f32>,
    pub wave_spawn_pos: Option<BlockPos>,
}

impl Raid {
    pub const VALID_RAID_RADIUS: f64 = 96.0;
    pub const VALID_RAID_RADIUS_SQR: f64 = 9216.0;
    pub const RAID_REMOVAL_THRESHOLD_SQR: f64 = 12544.0;
    pub const MAX_RAID_OMEN_LEVEL: i32 = 5;

    #[must_use]
    pub fn new(id: i32, center: BlockPos, difficulty: Difficulty) -> Self {
        let mut bossbar = Bossbar::new(TextComponent::translate("event.minecraft.raid", []));
        bossbar.color = BossbarColor::Red;
        bossbar.division = BossbarDivisions::Notches10;
        bossbar.health = 0.0;

        let num_groups = Self::get_num_groups(difficulty);

        Self {
            id,
            center,
            status: RaidStatus::Ongoing,
            active: true,
            started: false,
            ticks_active: 0,
            raid_omen_level: 0,
            groups_spawned: 0,
            num_groups,
            raid_cooldown_ticks: 300,
            post_raid_ticks: 0,
            celebration_ticks: 0,
            total_health: 0.0,
            raider_health: HashMap::new(),
            sent_health: bossbar.health,
            sent_title: bossbar.title.clone(),
            bossbar,
            group_to_leader_map: HashMap::new(),
            group_raider_map: HashMap::new(),
            heroes_of_the_village: HashSet::new(),
            other_centers: Vec::new(),
            players_in_raid: HashSet::new(),
            viewer_entity_ids: HashMap::new(),
            wave_spawn_pos: None,
        }
    }

    #[must_use]
    pub const fn get_num_groups(difficulty: Difficulty) -> i32 {
        match difficulty {
            Difficulty::Peaceful => 0,
            Difficulty::Easy => 3,
            Difficulty::Normal => 5,
            Difficulty::Hard => 7,
        }
    }

    #[must_use]
    pub const fn is_over(&self) -> bool {
        self.is_victory() || self.is_loss()
    }

    #[must_use]
    pub const fn is_stopped(&self) -> bool {
        matches!(self.status, RaidStatus::Stopped)
    }

    #[must_use]
    pub const fn is_victory(&self) -> bool {
        matches!(self.status, RaidStatus::Victory)
    }

    #[must_use]
    pub const fn is_loss(&self) -> bool {
        matches!(self.status, RaidStatus::Loss)
    }

    #[must_use]
    pub const fn is_started(&self) -> bool {
        self.started
    }

    #[must_use]
    pub const fn is_active(&self) -> bool {
        self.active
    }

    #[must_use]
    pub const fn get_groups_spawned(&self) -> i32 {
        self.groups_spawned
    }

    #[must_use]
    pub const fn get_raid_omen_level(&self) -> i32 {
        self.raid_omen_level
    }

    pub fn set_raid_omen_level(&mut self, level: i32) {
        self.raid_omen_level = level.clamp(0, Self::MAX_RAID_OMEN_LEVEL);
    }

    #[must_use]
    pub const fn has_more_waves(&self) -> bool {
        if self.has_bonus_wave() {
            !self.has_spawned_bonus_wave()
        } else {
            !self.is_final_wave()
        }
    }

    #[must_use]
    pub const fn is_final_wave(&self) -> bool {
        self.groups_spawned == self.num_groups
    }

    #[must_use]
    pub const fn has_bonus_wave(&self) -> bool {
        self.raid_omen_level > 1
    }

    #[must_use]
    pub const fn has_spawned_bonus_wave(&self) -> bool {
        self.groups_spawned > self.num_groups
    }

    #[must_use]
    pub fn should_spawn_bonus_group(&self) -> bool {
        self.is_final_wave() && self.get_total_raiders_alive() == 0 && self.has_bonus_wave()
    }

    #[must_use]
    pub fn should_spawn_group(&self) -> bool {
        self.raid_cooldown_ticks == 0
            && (self.groups_spawned < self.num_groups || self.should_spawn_bonus_group())
            && self.get_total_raiders_alive() == 0
    }

    #[must_use]
    pub fn get_total_raiders_alive(&self) -> usize {
        self.group_raider_map.values().map(HashSet::len).sum()
    }

    #[must_use]
    pub fn get_all_raiders(&self) -> HashSet<Uuid> {
        let mut set = HashSet::new();
        for wave_set in self.group_raider_map.values() {
            set.extend(wave_set);
        }
        set
    }

    pub fn stop(&mut self, world: &World) {
        self.active = false;
        self.status = RaidStatus::Stopped;
        self.remove_all_players(world);
    }

    pub fn remove_all_players(&mut self, world: &World) {
        let players = world.players.load();
        for player in players.iter() {
            if self.players_in_raid.contains(&player.gameprofile.id) {
                player.remove_bossbar(self.bossbar.uuid);
            }
        }
        self.players_in_raid.clear();
    }

    /// Vanilla `Raid.absorbRaidOmen`: the level grows by the player's Raid Omen amplifier plus one.
    pub fn absorb_raid_omen(&mut self, amplifier: i32) -> bool {
        self.raid_omen_level =
            (self.raid_omen_level + amplifier + 1).clamp(0, Self::MAX_RAID_OMEN_LEVEL);
        true
    }

    pub fn add_hero_of_the_village(&mut self, killer_uuid: Uuid) {
        self.heroes_of_the_village.insert(killer_uuid);
    }

    const fn get_default_num_spawns(
        &self,
        raider_type: RaiderType,
        wave: i32,
        is_bonus_wave: bool,
    ) -> i32 {
        let spawns = raider_type.spawns_per_wave();
        if is_bonus_wave {
            spawns[self.num_groups as usize]
        } else {
            spawns[wave as usize]
        }
    }

    fn get_potential_bonus_spawns(
        raider_type: RaiderType,
        wave: i32,
        difficulty: Difficulty,
        is_bonus_wave: bool,
    ) -> i32 {
        let is_easy = difficulty == Difficulty::Easy;
        let is_normal = difficulty == Difficulty::Normal;
        let bonus_spawns = match raider_type {
            RaiderType::Vindicator | RaiderType::Pillager => {
                if is_easy {
                    rand::random::<u32>() % 2
                } else if is_normal {
                    1
                } else {
                    2
                }
            }
            RaiderType::Evoker => 0,
            RaiderType::Witch => u32::from(!(is_easy || wave <= 2 || wave == 4)),
            RaiderType::Ravager => u32::from(!is_easy && is_bonus_wave),
        };
        if bonus_spawns > 0 {
            (rand::random::<u32>() % (bonus_spawns + 1)) as i32
        } else {
            0
        }
    }

    pub fn spawn_group(&mut self, world: &Arc<World>, pos: BlockPos) {
        let mut leader_set = false;
        let group_number = self.groups_spawned + 1;
        self.total_health = 0.0;
        let is_bonus_group = self.should_spawn_bonus_group();

        let difficulty = world.level_info.load().difficulty;
        // vanilla `Raid.getEnchantOdds`
        let enchant_odds = match self.raid_omen_level {
            2 => 0.1,
            3 => 0.25,
            4 => 0.5,
            5 => 0.75,
            _ => 0.0,
        };

        for raider_type in RaiderType::VALUES {
            let num_spawns = self.get_default_num_spawns(raider_type, group_number, is_bonus_group)
                + Self::get_potential_bonus_spawns(
                    raider_type,
                    group_number,
                    difficulty,
                    is_bonus_group,
                );
            let mut ravagers_spawned = 0;

            for _ in 0..num_spawns {
                let uuid = Uuid::new_v4();
                let spawn_pos = Vector3::new(
                    f64::from(pos.0.x) + 0.5,
                    f64::from(pos.0.y) + 1.0,
                    f64::from(pos.0.z) + 0.5,
                );
                let entity_base = from_type(raider_type.entity_type(), spawn_pos, world, uuid);

                if let Some(mob) = entity_base.get_mob()
                    && let Some(raider) = mob.as_raider()
                {
                    if !leader_set && raider.can_be_leader() {
                        raider.set_patrol_leader(true);
                        // vanilla `Raid.setLeader`: the banner on the head always drops (chance 2.0)
                        let banner = create_ominous_banner();
                        let mob_entity = mob.get_mob_entity();
                        let living = &mob_entity.living_entity;
                        living
                            .entity_equipment
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner)
                            .put(&EquipmentSlot::HEAD, banner.clone());
                        living.send_equipment_changes(&[(EquipmentSlot::HEAD, banner)]);
                        mob_entity.set_guaranteed_drop(&EquipmentSlot::HEAD);
                        self.group_to_leader_map.insert(group_number, uuid);
                        leader_set = true;
                    }
                    raider.set_wave(group_number);
                    // vanilla `Raid.joinRaid`: `finalizeSpawn(EVENT)`, then the raid buffs
                    finalize_spawn(&entity_base, world, EntitySpawnReason::Event, None);
                    raider.set_can_join_raid(true);
                    raider.apply_raid_buffs(group_number, enchant_odds);
                }

                self.join_raid(group_number, uuid, &entity_base);
                world.spawn_entity_non_save(entity_base.clone());

                if *raider_type.entity_type() == EntityType::RAVAGER {
                    let mut riding_type: Option<&'static EntityType> = None;
                    if group_number == Self::get_num_groups(Difficulty::Normal) {
                        riding_type = Some(&EntityType::PILLAGER);
                    } else if group_number >= Self::get_num_groups(Difficulty::Hard) {
                        if ravagers_spawned == 0 {
                            riding_type = Some(&EntityType::EVOKER);
                        } else {
                            riding_type = Some(&EntityType::VINDICATOR);
                        }
                    }
                    ravagers_spawned += 1;

                    if let Some(riding_type) = riding_type {
                        let rider_uuid = Uuid::new_v4();
                        let rider_base = from_type(riding_type, spawn_pos, world, rider_uuid);
                        if let Some(mob) = rider_base.get_mob()
                            && let Some(raider) = mob.as_raider()
                        {
                            raider.set_wave(group_number);
                            finalize_spawn(&rider_base, world, EntitySpawnReason::Event, None);
                            raider.set_can_join_raid(true);
                            raider.apply_raid_buffs(group_number, enchant_odds);
                        }
                        self.join_raid(group_number, rider_uuid, &rider_base);
                        world.spawn_entity_non_save(rider_base.clone());
                        // vanilla `Raider.startRiding(ravager)`: the rider sits on the ravager
                        entity_base
                            .get_entity()
                            .add_passenger(entity_base.clone(), rider_base);
                    }
                }
            }
        }

        self.wave_spawn_pos = None;
        self.groups_spawned += 1;
        self.update_bossbar(world);
    }

    /// Vanilla `Raid.joinRaid` / `addWaveMob`: the raider enters the wave set, counts into the total health and
    /// remembers the raid (`Raider.setCurrentRaid`).
    pub fn join_raid(&mut self, wave: i32, uuid: Uuid, entity_base: &Arc<dyn EntityBase>) {
        let set = self.group_raider_map.entry(wave).or_default();
        if set.insert(uuid)
            && let Some(living) = entity_base.get_living_entity()
        {
            let health = living.health.load();
            self.total_health += health;
            self.raider_health.insert(uuid, health);
        }

        if let Some(mob) = entity_base.get_mob()
            && let Some(raider) = mob.as_raider()
        {
            let data = raider.get_raider_data();
            data.raid_id.store(Some(self.id));
            data.ticks_outside_raid.store(0, Ordering::Relaxed);
        }
    }

    /// Vanilla `Raid.removeFromRaid`: `health` is the amount to take off the total (vanilla passes it only when the
    /// raider is removed while alive).
    pub fn remove_from_raid(
        &mut self,
        world: &World,
        uuid: Uuid,
        wave: i32,
        health: Option<f32>,
    ) -> bool {
        let removed = self
            .group_raider_map
            .get_mut(&wave)
            .is_some_and(|set| set.remove(&uuid));
        if removed {
            self.raider_health.remove(&uuid);
            if let Some(health) = health {
                self.total_health -= health;
            }
            self.update_bossbar(world);
        }
        removed
    }

    /// Vanilla `Raid.removeLeader`.
    pub fn remove_leader(&mut self, wave: i32) {
        self.group_to_leader_map.remove(&wave);
    }

    /// Vanilla `Raid.getValidSpawnPos`.
    #[must_use]
    pub fn get_valid_spawn_pos(&self, world: &Arc<World>) -> Option<BlockPos> {
        self.find_random_spawn_pos(world, 8)
    }

    /// Vanilla `Raid.findRandomSpawnPos`: the ring around the raid centre shrinks with the remaining wait
    /// (`seconds * 0.22 - 0.24` times 32 blocks), the points are `tries` angles at `pi / 8` steps, on the world surface,
    /// within 96 blocks of the centre's height, outside the village while more than 7 seconds remain.
    #[must_use]
    #[expect(clippy::approx_constant, reason = "the value is vanilla's literal")]
    pub fn find_random_spawn_pos(&self, world: &Arc<World>, tries: i32) -> Option<BlockPos> {
        let seconds = self.raid_cooldown_ticks / 20;
        let ring = seconds as f32 * 0.22 - 0.24;
        let start_angle = rand::random::<f32>() * 6.283_185_5f32;
        for i in 0..tries {
            let angle = start_angle + 3.141_592_7f32 * i as f32 / 8.0;
            let x = self.center.0.x
                + (pepo_util::math::cos(angle) * 32.0 * ring).floor() as i32
                + rand::random_range(0..3) * ring.floor() as i32;
            let z = self.center.0.z
                + (pepo_util::math::sin(angle) * 32.0 * ring).floor() as i32
                + rand::random_range(0..3) * ring.floor() as i32;
            // vanilla `getHeight` is the first free y above the top block
            let y = world.get_heightmap_height(
                pepo_world::chunk::ChunkHeightmapType::WorldSurface,
                x,
                z,
            ) + 1;
            if (y - self.center.0.y).abs() > 96 {
                continue;
            }
            let pos = BlockPos(Vector3::new(x, y, z));
            if world.is_village(&pos) && seconds > 7 {
                continue;
            }
            if !world.has_chunks_at(x - 10, z - 10, x + 10, z + 10) {
                continue;
            }
            // vanilla also needs the point entity ticking: loaded border chunks around a forced area or the players'
            // simulation distance (up to the 98 block ring) are not candidates
            if !world.is_position_entity_ticking(&pos) {
                continue;
            }
            if crate::world::natural_spawner::is_spawn_position_ok(
                world,
                &pos,
                &EntityType::RAVAGER,
            ) || (world.get_block_state(&pos.down()).id.to_block() == &pepo_data::Block::SNOW
                && world.get_block_state(&pos).is_air())
            {
                return Some(pos);
            }
        }
        None
    }

    /// Vanilla `Raid.moveRaidCenterToNearbyVillageSection`: the nearest village section centre within two sections.
    fn move_center_to_nearby_village_section(&mut self, world: &World) {
        let section = SectionPos::of(&self.center);
        let center_f64 = self.center.to_f64();
        let mut best: Option<(f64, BlockPos)> = None;
        for dx in -2..=2 {
            for dy in -2..=2 {
                for dz in -2..=2 {
                    let s = SectionPos::new(section.x + dx, section.y + dy, section.z + dz);
                    let c = BlockPos::new((s.x << 4) + 8, (s.y << 4) + 8, (s.z << 4) + 8);
                    if !world.is_village(&c) {
                        continue;
                    }
                    let d = c.to_f64().squared_distance_to_vec(&center_f64);
                    if best.is_none_or(|(best_d, _)| d < best_d) {
                        best = Some((d, c));
                    }
                }
            }
        }
        if let Some((_, c)) = best {
            self.center = c;
        }
    }

    /// Vanilla `Raid.playSound`: every player within 64 blocks (or in the raid bar) hears the horn 13 blocks away,
    /// in the direction of the wave spawn point.
    #[expect(clippy::imprecise_flops, reason = "the rounding must match vanilla's")]
    pub fn play_sound(&self, world: &World, pos: BlockPos) {
        let target = pos.to_centered_f64();
        let seed = rand::random::<i64>();
        let players = world.players.load();
        for player in players.iter() {
            let p = player.living_entity.entity.pos.load();
            let dx = target.x - p.x;
            let dz = target.z - p.z;
            let d = (dx * dx + dz * dz).sqrt();
            if d > 64.0 && !self.players_in_raid.contains(&player.gameprofile.id) {
                continue;
            }
            let at = Vector3::new(p.x + 13.0 / d * dx, p.y, p.z + 13.0 / d * dz);
            player.play_sound(
                Sound::EventRaidHorn as u16,
                SoundCategory::Neutral,
                &at,
                64.0,
                1.0,
                seed,
            );
        }
    }

    /// Vanilla `Raid.updatePlayers`: the bar shows for every living player whose nearest raid is this one.
    pub fn update_players(&mut self, world: &World) {
        let center_f64 = self.center.to_f64();
        let players = world.players.load();

        // vanilla drops viewers that are no longer valid players (logged out, or a stale object after a relog)
        let viewers = &self.viewer_entity_ids;
        self.players_in_raid.retain(|id| {
            players.iter().any(|p| {
                p.gameprofile.id == *id && viewers.get(id).is_none_or(|eid| *eid == p.entity_id())
            })
        });
        let in_raid = &self.players_in_raid;
        self.viewer_entity_ids.retain(|id, _| in_raid.contains(id));

        for player in players.iter() {
            let id = player.gameprofile.id;
            // vanilla `Raid.validPlayer`: alive and `ServerLevel.getRaidAt` is this raid
            let pos = player.living_entity.entity.block_pos.load().to_f64();
            let distance = center_f64.squared_distance_to_vec(&pos);
            let is_in = player.living_entity.is_alive()
                && distance < Self::VALID_RAID_RADIUS_SQR
                && self
                    .other_centers
                    .iter()
                    .all(|center| center.to_f64().squared_distance_to_vec(&pos) >= distance);
            let was_in = self.players_in_raid.contains(&id);

            if !was_in && is_in {
                player.send_bossbar(&self.bossbar);
                self.sent_health = self.bossbar.health;
                self.sent_title = self.bossbar.title.clone();
                self.players_in_raid.insert(id);
                self.viewer_entity_ids.insert(id, player.entity_id());
            } else if was_in && !is_in {
                player.remove_bossbar(self.bossbar.uuid);
                self.players_in_raid.remove(&id);
                self.viewer_entity_ids.remove(&id);
            }
        }
    }

    /// Vanilla `Raid.updateRaiders`: raiders that are gone, dead, 112 blocks from the centre or have idled outside a
    /// village for 30 checks leave the raid.
    pub fn update_living_raiders(&mut self, world: &Arc<World>) {
        let center_f64 = self.center.to_f64();
        let mut to_remove: Vec<(i32, Uuid, Option<f32>)> = Vec::new();

        for (&wave, raiders) in &self.group_raider_map {
            for &uuid in raiders {
                let Some(entity) = world.get_entity_by_uuid(uuid) else {
                    to_remove.push((
                        wave,
                        uuid,
                        Some(self.raider_health.get(&uuid).copied().unwrap_or(0.0)),
                    ));
                    continue;
                };
                let base = entity.get_entity();
                let living = entity.get_living_entity();
                let health = living.map(|l| l.health.load());
                if let Some(h) = health {
                    self.raider_health.insert(uuid, h);
                }
                let block_pos = base.block_pos.load();
                let dist_sq = block_pos.to_f64().squared_distance_to_vec(&center_f64);
                if base.is_removed()
                    || health.is_some_and(|h| h <= 0.0)
                    || dist_sq >= Self::RAID_REMOVAL_THRESHOLD_SQR
                {
                    to_remove.push((wave, uuid, health));
                    continue;
                }
                if base.tick_count.load(Ordering::Relaxed) <= 600 {
                    continue;
                }
                let Some(mob) = entity.get_mob() else {
                    continue;
                };
                let Some(raider) = mob.as_raider() else {
                    continue;
                };
                let data = raider.get_raider_data();
                if !world.is_village(&block_pos)
                    && living.is_some_and(|l| l.no_action_time.load(Ordering::Relaxed) > 2400)
                {
                    data.ticks_outside_raid.fetch_add(1, Ordering::Relaxed);
                }
                if data.ticks_outside_raid.load(Ordering::Relaxed) >= 30 {
                    to_remove.push((wave, uuid, health));
                }
            }
        }

        for (wave, uuid, health) in to_remove {
            if self.remove_from_raid(world, uuid, wave, health) {
                if let Some(entity) = world.get_entity_by_uuid(uuid)
                    && let Some(mob) = entity.get_mob()
                    && let Some(raider) = mob.as_raider()
                {
                    raider.get_raider_data().raid_id.store(None);
                }
                if self.group_to_leader_map.get(&wave) == Some(&uuid) {
                    self.remove_leader(wave);
                }
            }
        }
    }

    /// Vanilla `Raid.updateBossbar`: progress is the living raiders' health over the total.
    pub fn update_bossbar(&mut self, world: &World) {
        let living_health = self.get_health_of_living_raiders(world);
        // no guard: with no raider health counted yet vanilla divides 0 by 0 and sends NaN (`Mth.clamp` keeps it)
        let progress = (living_health / self.total_health).clamp(0.0, 1.0);
        // vanilla `ServerBossEvent.setProgress` sends when `progress != this.progress`: a NaN is sent again on every call
        let resend = progress != self.sent_health;
        self.bossbar.health = progress;
        self.send_bossbar_state(world, resend);
    }

    /// Sends the bar's progress and title to the players in the raid when they changed since the last send (a NaN
    /// progress that is still NaN counts as unchanged: no `setProgress` call ran).
    fn push_bossbar_state(&mut self, world: &World) {
        self.send_bossbar_state(world, false);
    }

    fn send_bossbar_state(&mut self, world: &World, force_health: bool) {
        let health_changed =
            force_health || self.bossbar.health.to_bits() != self.sent_health.to_bits();
        let title_changed = self.bossbar.title != self.sent_title;
        if !health_changed && !title_changed {
            return;
        }
        let players = world.players.load();
        for player in players.iter() {
            if self.players_in_raid.contains(&player.gameprofile.id) {
                if health_changed {
                    player.update_bossbar_health(&self.bossbar.uuid, self.bossbar.health);
                }
                if title_changed {
                    player.update_bossbar_title(&self.bossbar.uuid, self.bossbar.title.clone());
                }
            }
        }
        self.sent_health = self.bossbar.health;
        self.sent_title = self.bossbar.title.clone();
    }

    fn raid_title() -> TextComponent {
        TextComponent::translate("event.minecraft.raid", [])
    }

    #[must_use]
    pub fn get_health_of_living_raiders(&self, world: &World) -> f32 {
        let mut health = 0.0;
        for raiders in self.group_raider_map.values() {
            for &uuid in raiders {
                if let Some(e) = world.get_entity_by_uuid(uuid)
                    && let Some(living) = e.get_living_entity()
                {
                    health += living.health.load();
                }
            }
        }
        health
    }

    #[allow(clippy::too_many_lines)]
    #[expect(
        clippy::useless_let_if_seq,
        reason = "the branches follow vanilla's statements"
    )]
    pub fn tick(&mut self, world: &Arc<World>) {
        if self.is_stopped() {
            return;
        }

        if self.status == RaidStatus::Ongoing {
            let was_active = self.active;
            self.active = world.has_chunks_at(
                self.center.0.x,
                self.center.0.z,
                self.center.0.x,
                self.center.0.z,
            );
            if world.level_info.load().difficulty == Difficulty::Peaceful {
                self.stop(world);
                return;
            }
            if was_active && !self.active {
                // the bar is hidden while the raid centre is not loaded
                self.remove_all_players(world);
            }
            if !self.active {
                return;
            }

            if !world.is_village(&self.center) {
                self.move_center_to_nearby_village_section(world);
            }
            if !world.is_village(&self.center) {
                if self.groups_spawned > 0 {
                    self.status = RaidStatus::Loss;
                } else {
                    self.stop(world);
                    return;
                }
            }

            self.ticks_active += 1;
            if self.ticks_active >= 48000 {
                self.stop(world);
                return;
            }

            let raiders_alive = self.get_total_raiders_alive();
            if raiders_alive == 0 && self.has_more_waves() {
                if self.raid_cooldown_ticks > 0 {
                    let mut renew =
                        self.wave_spawn_pos.is_none() && self.raid_cooldown_ticks % 5 == 0;
                    // vanilla renews a kept spawn point once it is no longer entity ticking
                    if let Some(pos) = self.wave_spawn_pos
                        && !world.is_position_entity_ticking(&pos)
                    {
                        renew = true;
                    }
                    if renew {
                        self.wave_spawn_pos = self.get_valid_spawn_pos(world);
                    }

                    if self.raid_cooldown_ticks == 300 || self.raid_cooldown_ticks % 20 == 0 {
                        self.update_players(world);
                    }

                    self.raid_cooldown_ticks -= 1;
                    // vanilla `bar.setProgress` every tick of the pre-raid wait
                    self.bossbar.health =
                        ((300 - self.raid_cooldown_ticks) as f32 / 300.0).clamp(0.0, 1.0);
                    self.push_bossbar_state(world);
                } else if self.raid_cooldown_ticks == 0 && self.groups_spawned > 0 {
                    // vanilla restarts the wait between waves and ends the tick
                    self.raid_cooldown_ticks = 300;
                    self.bossbar.title = Self::raid_title();
                    self.push_bossbar_state(world);
                    return;
                }
            }

            if self.ticks_active.is_multiple_of(20) {
                self.update_players(world);
                self.update_living_raiders(world);
                let alive = self.get_total_raiders_alive();
                self.bossbar.title = if alive > 0 && alive <= 2 {
                    Self::raid_title()
                        .add_text(" - ")
                        .add_child(TextComponent::translate(
                            "event.minecraft.raid.raiders_remaining",
                            [TextComponent::text(alive.to_string())],
                        ))
                } else {
                    Self::raid_title()
                };
                // the progress is recomputed on hits, joins and removals only, like vanilla
                self.push_bossbar_state(world);
            }

            // vanilla: at most six failed attempts to find a spawn point end the raid
            let mut sound_played = false;
            let mut failures = 0;
            while self.should_spawn_group() {
                let spawn_pos = self
                    .wave_spawn_pos
                    .or_else(|| self.find_random_spawn_pos(world, 20));
                if let Some(spawn_pos) = spawn_pos {
                    self.started = true;
                    self.spawn_group(world, spawn_pos);
                    if !sound_played {
                        self.play_sound(world, spawn_pos);
                        sound_played = true;
                    }
                } else {
                    failures += 1;
                }
                if failures > 5 {
                    self.stop(world);
                    break;
                }
            }

            let raiders_alive = self.get_total_raiders_alive();
            if self.is_started() && !self.has_more_waves() && raiders_alive == 0 {
                if self.post_raid_ticks < 40 {
                    self.post_raid_ticks += 1;
                } else {
                    self.status = RaidStatus::Victory;
                    let effect = Effect {
                        effect_type: &StatusEffect::HERO_OF_THE_VILLAGE,
                        duration: 48000,
                        amplifier: (self.raid_omen_level - 1).max(0) as u8,
                        ambient: false,
                        show_particles: false,
                        show_icon: true,
                        blend: true,
                    };
                    let players = world.players.load();
                    for player in players.iter() {
                        if self.heroes_of_the_village.contains(&player.gameprofile.id)
                            && !player.is_spectator()
                        {
                            player.add_effect(effect.clone());
                            player.increment_stat(
                                pepo_data::statistic::StatisticCategory::Custom,
                                pepo_data::statistic::CustomStatistic::RaidWin as i32,
                                1,
                            );
                            player.trigger_advancement(
                                crate::entity::player::advancement::trigger::AdvancementTrigger::HeroOfTheVillage,
                            );
                        }
                    }
                }
            }
        } else if self.is_over() {
            self.celebration_ticks += 1;
            if self.celebration_ticks >= 600 {
                self.stop(world);
                return;
            }

            if self.celebration_ticks.is_multiple_of(20) {
                self.update_players(world);
                if self.is_victory() {
                    self.bossbar.health = 0.0;
                    self.bossbar.title =
                        TextComponent::translate("event.minecraft.raid.victory.full", []);
                } else {
                    self.bossbar.title =
                        TextComponent::translate("event.minecraft.raid.defeat.full", []);
                }
                self.push_bossbar_state(world);
            }
        }
    }
}

/// Vanilla `Raider.die` (raid part): the raider leaves its raid at once, a captain's wave loses its leader and a
/// player kill makes the killer a hero of the village.
pub fn on_raider_died(world: &World, raider: &dyn Raider, uuid: Uuid, killer: Option<Uuid>) {
    let data = raider.get_raider_data();
    let Some(raid_id) = data.raid_id.load() else {
        return;
    };
    let wave = raider.get_wave();
    let was_leader = raider.is_patrol_leader();
    {
        let mut raids = world
            .raids
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(raid) = raids.get_mut(raid_id) {
            if was_leader {
                raid.remove_leader(wave);
            }
            if let Some(killer) = killer {
                raid.add_hero_of_the_village(killer);
            }
            raid.remove_from_raid(world, uuid, wave, None);
        }
    }
    data.raid_id.store(None);
}

/// Vanilla `Raider.hurtServer`: the bar is recomputed before the hit lands, for raiders of an active raid.
pub fn on_raider_hurt(world: &World, raider: &dyn Raider) {
    let Some(raid_id) = raider.get_raider_data().raid_id.load() else {
        return;
    };
    let mut raids = world
        .raids
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(raid) = raids.get_mut(raid_id)
        && raid.is_active()
    {
        raid.update_bossbar(world);
    }
}

#[derive(Default)]
pub struct Raids {
    pub raid_map: HashMap<i32, Raid>,
    pub next_id: i32,
    pub tick_counter: u64,
}

impl Raids {
    /// The `data` compound of `raids.dat` (vanilla `Raids.CODEC`).
    #[must_use]
    pub fn to_nbt(&self) -> NbtCompound {
        let raids = self
            .raid_map
            .iter()
            .filter(|(_, raid)| !raid.is_stopped())
            .map(|(&id, raid)| {
                let mut c = NbtCompound::new();
                c.put_int("id", id);
                c.put_bool("started", raid.started);
                c.put_bool("active", raid.active);
                c.put_long("ticks_active", raid.ticks_active as i64);
                c.put_int("raid_omen_level", raid.raid_omen_level);
                c.put_int("groups_spawned", raid.groups_spawned);
                c.put_int("cooldown_ticks", raid.raid_cooldown_ticks);
                c.put_int("post_raid_ticks", raid.post_raid_ticks);
                c.put_float("total_health", raid.total_health);
                c.put_int("group_count", raid.num_groups);
                c.put_string("status", raid.status.get_serialized_name().to_string());
                let center = raid.center.0;
                c.put(
                    "center",
                    NbtTag::IntArray(vec![center.x, center.y, center.z]),
                );
                c.put_list(
                    "heroes_of_the_village",
                    raid.heroes_of_the_village
                        .iter()
                        .map(|&uuid| NbtTag::uuid(uuid))
                        .collect(),
                );
                NbtTag::Compound(c)
            })
            .collect();
        let mut data = NbtCompound::new();
        data.put_list("raids", raids);
        data.put_int("next_id", self.next_id);
        data.put_int("tick", self.tick_counter as i32);
        data
    }

    #[must_use]
    pub fn from_nbt(data: &NbtCompound) -> Self {
        let mut result = Self {
            raid_map: HashMap::new(),
            next_id: data.get_int("next_id").unwrap_or(0),
            tick_counter: data.get_int("tick").unwrap_or(0).max(0) as u64,
        };
        for c in data
            .get_list("raids")
            .unwrap_or_default()
            .iter()
            .filter_map(NbtTag::extract_compound)
        {
            let (Some(id), Some(&[x, y, z])) = (c.get_int("id"), c.get_int_array("center")) else {
                continue;
            };
            let mut raid = Raid::new(id, BlockPos::new(x, y, z), Difficulty::Peaceful);
            raid.started = c.get_bool("started").unwrap_or(false);
            raid.active = c.get_bool("active").unwrap_or(true);
            raid.ticks_active = c.get_long("ticks_active").unwrap_or(0).max(0) as u64;
            raid.raid_omen_level = c.get_int("raid_omen_level").unwrap_or(0);
            raid.groups_spawned = c.get_int("groups_spawned").unwrap_or(0).clamp(0, 8);
            raid.raid_cooldown_ticks = c.get_int("cooldown_ticks").unwrap_or(0);
            raid.post_raid_ticks = c.get_int("post_raid_ticks").unwrap_or(0);
            raid.total_health = c.get_float("total_health").unwrap_or(0.0);
            // the wave tables have one entry per group count up to Hard
            raid.num_groups = c.get_int("group_count").unwrap_or(0).clamp(0, 7);
            raid.status = match c.get_string("status") {
                Some("victory") => RaidStatus::Victory,
                Some("loss") => RaidStatus::Loss,
                Some("stopped") => RaidStatus::Stopped,
                _ => RaidStatus::Ongoing,
            };
            raid.heroes_of_the_village = c
                .get_list("heroes_of_the_village")
                .unwrap_or_default()
                .iter()
                .filter_map(NbtTag::extract_uuid)
                .collect();
            result.raid_map.insert(id, raid);
        }
        result
    }

    #[must_use]
    pub fn get(&self, raid_id: i32) -> Option<&Raid> {
        self.raid_map.get(&raid_id)
    }

    pub fn get_mut(&mut self, raid_id: i32) -> Option<&mut Raid> {
        self.raid_map.get_mut(&raid_id)
    }

    /// Vanilla `ServerLevel.getRaidAt`: the nearest active raid within 96 blocks.
    #[must_use]
    pub fn get_raid_at(&self, pos: &BlockPos) -> Option<&Raid> {
        self.get_nearby_raid(pos, Raid::VALID_RAID_RADIUS_SQR)
    }

    pub fn get_raid_at_mut(&mut self, pos: &BlockPos) -> Option<&mut Raid> {
        let id = self.get_raid_at(pos)?.id;
        self.raid_map.get_mut(&id)
    }

    #[must_use]
    pub fn get_nearby_raid(&self, pos: &BlockPos, max_dist_sqr: f64) -> Option<&Raid> {
        let pos_f64 = pos.to_f64();
        let mut closest = None;
        let mut closest_dist = max_dist_sqr;

        for raid in self.raid_map.values() {
            let dist = raid.center.to_f64().squared_distance_to_vec(&pos_f64);
            if raid.is_active() && dist < closest_dist {
                closest = Some(raid);
                closest_dist = dist;
            }
        }
        closest
    }

    /// Vanilla `Raids.createOrExtendRaid` centre: the average of the occupied village points of interest within 64
    /// blocks, else the given position.
    fn raid_center(world: &World, pos: BlockPos) -> BlockPos {
        let records = world
            .portal_poi
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get_records_in_range(
                &|poi_type: PoiType| poi_type.has_tag(&PointOfInterestType::MINECRAFT_VILLAGE),
                pos,
                64,
                Occupancy::IsOccupied,
            );
        if records.is_empty() {
            return pos;
        }
        let (mut x, mut y, mut z) = (0.0f64, 0.0f64, 0.0f64);
        for record in &records {
            x += f64::from(record.pos.0.x);
            y += f64::from(record.pos.0.y);
            z += f64::from(record.pos.0.z);
        }
        let n = records.len() as f64;
        BlockPos(Vector3::new(
            (x * (1.0 / n)).floor() as i32,
            (y * (1.0 / n)).floor() as i32,
            (z * (1.0 / n)).floor() as i32,
        ))
    }

    /// Vanilla `Raids.createOrExtendRaid`. `omen_amplifier` is the player's Raid Omen amplifier (`None` for the
    /// `/raid` command, whose caller has no Raid Omen and sets the level itself).
    pub fn create_or_extend_raid(
        &mut self,
        raid_position: BlockPos,
        world: &Arc<World>,
        omen_amplifier: Option<i32>,
    ) -> Option<i32> {
        if !world.level_info.load().game_rules.raids {
            return None;
        }
        let center = Self::raid_center(world, raid_position);

        let existing = self
            .get_nearby_raid(&center, Raid::VALID_RAID_RADIUS_SQR)
            .map(|raid| raid.id);
        let id = if let Some(id) = existing {
            id
        } else {
            self.next_id += 1;
            let id = self.next_id;
            self.raid_map.insert(
                id,
                Raid::new(id, center, world.level_info.load().difficulty),
            );
            id
        };

        if let Some(raid) = self.raid_map.get_mut(&id)
            && let Some(amplifier) = omen_amplifier
            && (!raid.is_started() || raid.get_raid_omen_level() < Raid::MAX_RAID_OMEN_LEVEL)
        {
            raid.absorb_raid_omen(amplifier);
        }
        Some(id)
    }

    /// Vanilla `Raider.readAdditionalSaveData` re-enters a saved raider into its wave while it loads, before the raid
    /// ticks again: without this the raid would see no raiders after a restart and restart its pre-wave wait.
    fn rejoin_loaded_raiders(&mut self, world: &Arc<World>) {
        let entities = world.entities.load();
        for entity in entities.iter() {
            let Some(mob) = entity.get_mob() else {
                continue;
            };
            let Some(raider) = mob.as_raider() else {
                continue;
            };
            let data = raider.get_raider_data();
            if !data.loaded_in_raid.swap(false, Ordering::Relaxed) {
                continue;
            }
            let Some(raid_id) = data.raid_id.load() else {
                continue;
            };
            if let Some(raid) = self.raid_map.get_mut(&raid_id) {
                let uuid = entity.get_entity().entity_uuid;
                let wave = raider.get_wave();
                raid.group_raider_map.entry(wave).or_default().insert(uuid);
                if raider.is_patrol_leader() {
                    raid.group_to_leader_map.insert(wave, uuid);
                }
                raid.update_bossbar(world);
            } else {
                data.raid_id.store(None);
            }
        }
    }

    /// Vanilla `Raider.aiStep` joining (every 20 ticks): a raider that may join and stands in an active raid joins its
    /// current wave. A raider recruited by `PathfindToRaidGoal` (raid id set, not yet in a wave) is entered too.
    fn join_stray_raiders(&mut self, world: &Arc<World>) {
        let entities = world.entities.load();
        for entity in entities.iter() {
            let Some(mob) = entity.get_mob() else {
                continue;
            };
            let Some(raider) = mob.as_raider() else {
                continue;
            };
            let living = &mob.get_mob_entity().living_entity;
            let data = raider.get_raider_data();
            // vanilla `Raider.readAdditionalSaveData`: a saved member re-enters its own wave without adding to the
            // total health; a raid that no longer exists is forgotten
            if data.loaded_in_raid.swap(false, Ordering::Relaxed)
                && let Some(raid_id) = data.raid_id.load()
            {
                if let Some(raid) = self.raid_map.get_mut(&raid_id) {
                    let uuid = entity.get_entity().entity_uuid;
                    let wave = raider.get_wave();
                    raid.group_raider_map.entry(wave).or_default().insert(uuid);
                    if raider.is_patrol_leader() {
                        raid.group_to_leader_map.insert(wave, uuid);
                    }
                    raid.update_bossbar(world);
                } else {
                    data.raid_id.store(None);
                }
                continue;
            }
            if !raider.can_join_raid() {
                continue;
            }
            // vanilla `Raider.aiStep`: a raid member hunting a player or iron golem does not idle (once a second
            // here, far below the 2400 tick threshold)
            if raider.has_active_raid()
                && mob.get_mob_entity().get_target().is_some_and(|target| {
                    let kind = target.get_entity().entity_type;
                    kind == &EntityType::PLAYER || kind == &EntityType::IRON_GOLEM
                })
            {
                living.no_action_time.store(0, Ordering::Relaxed);
            }
            if !living.is_alive() || living.no_action_time.load(Ordering::Relaxed) > 2400 {
                continue;
            }
            let uuid = entity.get_entity().entity_uuid;
            let pos = entity.get_entity().block_pos.load();
            let raid = match raider.get_raider_data().raid_id.load() {
                Some(raid_id) => self.raid_map.get_mut(&raid_id).filter(|raid| {
                    !raid
                        .group_raider_map
                        .values()
                        .any(|set| set.contains(&uuid))
                }),
                None => self.get_raid_at_mut(&pos),
            };
            if let Some(raid) = raid {
                let wave = raid.groups_spawned;
                raider.set_wave(wave);
                raider.set_can_join_raid(true);
                raid.join_raid(wave, uuid, entity);
                raid.update_bossbar(world);
            }
        }
    }

    pub fn tick(&mut self, world: &Arc<World>) {
        self.tick_counter += 1;
        if !self.raid_map.is_empty() && RAIDERS_LOADED_IN_RAID.swap(false, Ordering::Acquire) {
            self.rejoin_loaded_raiders(world);
        }

        let raids_enabled = world.level_info.load().game_rules.raids;
        let mut stopped_ids = Vec::new();
        // for `Raid::update_players`: a player near two raids sees the bar of the nearer one
        let centers: Vec<(i32, BlockPos)> = self
            .raid_map
            .iter()
            .filter(|(_, raid)| raid.is_active())
            .map(|(&id, raid)| (id, raid.center))
            .collect();
        for (&id, raid) in &mut self.raid_map {
            raid.other_centers.clear();
            raid.other_centers.extend(
                centers
                    .iter()
                    .filter(|(other, _)| *other != id)
                    .map(|&(_, center)| center),
            );
            if !raids_enabled {
                raid.stop(world);
            }
            if raid.is_stopped() {
                stopped_ids.push(id);
                continue;
            }
            raid.tick(world);
            if raid.is_stopped() {
                stopped_ids.push(id);
            }
        }

        for id in stopped_ids {
            if let Some(mut raid) = self.raid_map.remove(&id) {
                raid.remove_all_players(world);
            }
        }

        if self.tick_counter.is_multiple_of(20) && !self.raid_map.is_empty() {
            self.join_stray_raiders(world);
        }
    }
}
