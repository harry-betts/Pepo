use std::collections::HashMap;
use std::sync::{
    Arc, Mutex, Weak,
    atomic::{AtomicI32, Ordering},
};

use uuid::Uuid;

use pumpkin_data::BlockState;
use pumpkin_data::{
    effect::StatusEffect,
    entity::{EntityPose, EntityType},
    potion::Effect,
    sound::{Sound, SoundCategory},
};
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::{GameMode, math::vector3::Vector3};

use crate::entity::{
    Entity, EntityBase,
    ai::goal::{
        Controls, Goal, look_around::RandomLookAroundGoal,
        look_at_entity::LookAtEntityGoal, melee_attack::MeleeAttackGoal, swim::SwimGoal,
        wander_around::WanderAroundGoal,
    },
    mob::{Mob, MobEntity},
};
use crate::world::World;

const EMERGE_DURATION: i32 = 134;
const DARKNESS_DISPLAY_LIMIT: i32 = 200;
const DARKNESS_DURATION: i32 = 260;
/// Vanilla `AngerManagement.MAX_ANGER` and `AngerLevel` thresholds.
const MAX_ANGER: i32 = 150;
const ANGRY_MIN_ANGER: i32 = 80;
/// Vanilla `Warden.hurtServer`: `AngerLevel.ANGRY.getMinimumAnger() + 20`.
const HURT_ANGER: i32 = ANGRY_MIN_ANGER + 20;

type Suspects = Arc<Mutex<HashMap<Uuid, i32>>>;

pub struct WardenEntity {
    pub mob_entity: MobEntity,
    emerge_ticks: Arc<AtomicI32>,
    suspects: Suspects,
    /// Vanilla `DIG_COOLDOWN` memory (1200 ticks after spawn and after every anger increase).
    dig_cooldown: Arc<AtomicI32>,
    sniff_cooldown: Arc<AtomicI32>,
    last_fight_tick: Arc<AtomicI32>,
}

const DIGGING_DURATION: i32 = 100;
const SNIFFING_DURATION: i32 = 84;
const DIGGING_COOLDOWN: i32 = 1200;

/// Vanilla `Digging` behaviour (DIG activity): without a target, once the dig cooldown ran out, the warden digs into
/// the ground for 100 ticks and is discarded.
struct DigGoal {
    dig_cooldown: Arc<AtomicI32>,
    suspects: Suspects,
    ticks: i32,
}

impl Goal for DigGoal {
    fn can_start(&mut self, mob: &dyn Mob) -> bool {
        self.dig_cooldown.load(Ordering::Relaxed) <= 0
            && mob.get_mob_entity().get_target().is_none()
            && mob.get_entity().on_ground.load(Ordering::Relaxed)
            && !mob.get_entity().touching_water.load(Ordering::Relaxed)
            && !self
                .suspects
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .values()
                .any(|a| *a >= ANGRY_MIN_ANGER)
    }

    fn start(&mut self, mob: &dyn Mob) {
        self.ticks = 0;
        let entity = mob.get_entity();
        mob.get_mob_entity().steered().navigator().stop();
        entity.set_pose(EntityPose::Digging);
        entity.world.load().play_sound_fine(
            Sound::EntityWardenDig,
            SoundCategory::Hostile,
            &entity.pos.load(),
            5.0,
            1.0,
        );
    }

    fn should_continue(&mut self, mob: &dyn Mob) -> bool {
        mob.get_entity().is_alive()
    }

    fn tick(&mut self, mob: &dyn Mob) {
        self.ticks += 1;
        if self.ticks >= DIGGING_DURATION {
            mob.get_entity().remove();
        }
    }

    fn can_stop(&self) -> bool {
        false
    }

    fn should_run_every_tick(&self) -> bool {
        true
    }

    fn controls(&self) -> Controls {
        Controls::MOVE | Controls::LOOK | Controls::JUMP | Controls::TARGET
    }
}

/// Vanilla `TryToSniff` + `Sniffing` (IDLE/SNIFF activities): with a player near and nothing else to do the warden sniffs
/// for 84 ticks (pose SNIFFING), then raises the anger of a player within 6/20 blocks; the next sniff waits 100..200 ticks.
struct SniffGoal {
    sniff_cooldown: Arc<AtomicI32>,
    ticks: i32,
    suspects: Suspects,
    dig_cooldown: Arc<AtomicI32>,
    /// `tick_count` of the last tick the warden had an attack target (the IDLE activity only resumes two ticks later).
    last_fight_tick: Arc<AtomicI32>,
}

impl SniffGoal {
    fn nearest_player(mob: &dyn Mob) -> Option<Arc<crate::entity::player::Player>> {
        let entity = mob.get_entity();
        let pos = entity.pos.load();
        entity
            .world
            .load()
            .get_nearby_players(pos, 24.0)
            .into_iter()
            .filter(|p| {
                // a dead player still counts until vanilla removes the player entity (about 19 ticks after death, measured against Pumpkin's `death_time`): the warden sniffs
                // at the corpse of the bot it just killed and the sniff ends when the entity is gone
                matches!(p.gamemode.load(), GameMode::Survival | GameMode::Adventure)
                    && (p.living_entity.health.load() > 0.0
                        || p.living_entity.death_time.load(Ordering::Relaxed) < 22)
            })
            .min_by(|a, b| {
                a.position()
                    .squared_distance_to_vec(&pos)
                    .total_cmp(&b.position().squared_distance_to_vec(&pos))
            })
    }
}

impl Goal for SniffGoal {
    fn can_start(&mut self, mob: &dyn Mob) -> bool {
        if self.sniff_cooldown.load(Ordering::Relaxed) > 0 {
            return false;
        }
        // vanilla `TryToSniff` needs the `NEAREST_ATTACKABLE` memory, which the sensor first fills at tick 20 (observed: a warden
        // `/summon`ed beside a player does not sniff before its first fight), and a tick count of two ticks after the fight
        let tick_count = mob.get_entity().tick_count.load(Ordering::Relaxed);
        if tick_count < 20 || tick_count - self.last_fight_tick.load(Ordering::Relaxed) < 2 {
            return false;
        }
        mob.get_mob_entity().get_target().is_none() && Self::nearest_player(mob).is_some()
    }

    fn start(&mut self, mob: &dyn Mob) {
        self.ticks = 0;
        self.sniff_cooldown
            .store(rand::random_range(100..=200), Ordering::Relaxed);
        let entity = mob.get_entity();
        mob.get_mob_entity().steered().navigator().stop();
        entity.set_pose(EntityPose::Sniffing);
        entity.world.load().play_sound_fine(
            Sound::EntityWardenSniff,
            SoundCategory::Hostile,
            &entity.pos.load(),
            5.0,
            1.0,
        );
    }

    fn should_continue(&mut self, mob: &dyn Mob) -> bool {
        self.ticks < SNIFFING_DURATION
            && mob.get_mob_entity().get_target().is_none()
            && Self::nearest_player(mob).is_some()
    }

    fn tick(&mut self, _mob: &dyn Mob) {
        self.ticks += 1;
    }

    fn stop(&mut self, mob: &dyn Mob) {
        let entity = mob.get_entity();
        if entity.pose.load() == EntityPose::Sniffing {
            entity.set_pose(EntityPose::Standing);
        }
        // vanilla `Sniffing.stop`: a nearest attackable within 6 (xz) / 20 (y) gets anger
        if let Some(player) = Self::nearest_player(mob) {
            let p = player.position();
            let w = entity.pos.load();
            if (p.x - w.x).hypot(p.z - w.z) < 6.0 && (p.y - w.y).abs() < 20.0 {
                let mut suspects = self
                    .suspects
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                let anger = suspects.entry(player.gameprofile.id).or_insert(0);
                *anger = (*anger + 35).clamp(0, MAX_ANGER);
                self.dig_cooldown.store(DIGGING_COOLDOWN, Ordering::Relaxed);
            }
        }
    }

    fn should_run_every_tick(&self) -> bool {
        true
    }

    fn controls(&self) -> Controls {
        Controls::MOVE | Controls::LOOK | Controls::JUMP
    }
}

/// Vanilla `Warden.getEntityAngryAt`: the highest-anger suspect while the warden is angry.
struct AngerTargetGoal {
    suspects: Suspects,
}

impl AngerTargetGoal {
    fn angry_at(&self, mob: &dyn Mob) -> Option<Arc<dyn EntityBase>> {
        let uuid = {
            let suspects = self
                .suspects
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let (uuid, anger) = suspects.iter().max_by_key(|(_, anger)| **anger)?;
            if *anger < ANGRY_MIN_ANGER {
                return None;
            }
            *uuid
        };
        let world = mob.get_entity().world.load_full();
        world
            .get_player_by_uuid(uuid)
            .map(|p| p as Arc<dyn EntityBase>)
            .or_else(|| world.get_entity_by_uuid(uuid))
            .filter(|e| e.get_living_entity().is_some_and(|l| l.health.load() > 0.0))
    }
}

impl Goal for AngerTargetGoal {
    fn can_start(&mut self, mob: &dyn Mob) -> bool {
        self.angry_at(mob).is_some()
    }

    fn start(&mut self, mob: &dyn Mob) {
        if let Some(target) = self.angry_at(mob) {
            mob.set_mob_target(
                Some(target),
                crate::plugin::api::events::entity::entity_target::TargetReason::Angry,
            );
        }
    }

    fn should_continue(&mut self, mob: &dyn Mob) -> bool {
        self.angry_at(mob).is_some()
    }

    fn tick(&mut self, mob: &dyn Mob) {
        if let Some(target) = self.angry_at(mob)
            && mob
                .get_mob_entity()
                .get_target()
                .is_none_or(|t| t.get_entity().entity_id != target.get_entity().entity_id)
        {
            mob.set_mob_target(
                Some(target),
                crate::plugin::api::events::entity::entity_target::TargetReason::Angry,
            );
        }
    }

    fn stop(&mut self, mob: &dyn Mob) {
        mob.set_mob_target(
            None,
            crate::plugin::api::events::entity::entity_target::TargetReason::ForgotTarget,
        );
    }

    fn should_run_every_tick(&self) -> bool {
        true
    }

    fn controls(&self) -> Controls {
        Controls::TARGET
    }
}

struct EmergeGoal {
    emerge_ticks: Arc<AtomicI32>,
}

impl Goal for EmergeGoal {
    fn can_start(&mut self, _mob: &dyn Mob) -> bool {
        self.emerge_ticks.load(Ordering::Relaxed) > 0
    }

    fn start(&mut self, mob: &dyn Mob) {
        mob.get_mob_entity().steered().navigator().stop();
    }

    fn stop(&mut self, mob: &dyn Mob) {
        let entity = &mob.get_mob_entity().living_entity.entity;
        if entity.pose.load() == EntityPose::Emerging {
            entity.set_pose(EntityPose::Standing);
        }
    }

    fn tick(&mut self, _mob: &dyn Mob) {
        self.emerge_ticks.fetch_sub(1, Ordering::Relaxed);
    }

    fn should_run_every_tick(&self) -> bool {
        true
    }

    fn can_stop(&self) -> bool {
        false
    }

    fn controls(&self) -> Controls {
        Controls::MOVE | Controls::LOOK | Controls::JUMP | Controls::TARGET
    }
}

impl WardenEntity {
    pub fn new(entity: Entity) -> Arc<Self> {
        let mob_entity = MobEntity::new(entity);
        let emerge_ticks = Arc::new(AtomicI32::new(0));
        let suspects: Suspects = Arc::new(Mutex::new(HashMap::new()));
        let dig_cooldown = Arc::new(AtomicI32::new(DIGGING_COOLDOWN));
        let sniff_cooldown = Arc::new(AtomicI32::new(0));
        let last_fight_tick = Arc::new(AtomicI32::new(i32::MIN / 2));
        let warden = Self {
            mob_entity,
            emerge_ticks: emerge_ticks.clone(),
            suspects: suspects.clone(),
            dig_cooldown: dig_cooldown.clone(),
            sniff_cooldown: sniff_cooldown.clone(),
            last_fight_tick: last_fight_tick.clone(),
        };
        let mob_arc = Arc::new(warden);
        let mob_weak: Weak<dyn Mob> = {
            let mob_arc: Arc<dyn Mob> = mob_arc.clone();
            Arc::downgrade(&mob_arc)
        };

        {
            let goal_selector = &mob_arc.mob_entity.goals_selector;

            goal_selector.add_goal(0, Box::new(EmergeGoal { emerge_ticks }));
            goal_selector.add_goal(0, Box::new(SwimGoal::default()));
            goal_selector.add_goal(
                1,
                Box::new(DigGoal {
                    dig_cooldown: dig_cooldown.clone(),
                    suspects: suspects.clone(),
                    ticks: 0,
                }),
            );
            goal_selector.add_goal(
                3,
                Box::new(SniffGoal {
                    sniff_cooldown: sniff_cooldown.clone(),
                    ticks: 0,
                    suspects: suspects.clone(),
                    dig_cooldown: dig_cooldown.clone(),
                    last_fight_tick: last_fight_tick.clone(),
                }),
            );
            // vanilla `FIGHT` activity: walk to the target at 1.2, `MeleeAttack(18)` (observed cadence 19 ticks)
            goal_selector.add_goal(
                4,
                Box::new(
                    MeleeAttackGoal::new(1.2, true)
                        .with_attack_interval(19)
                        .without_start_throttle()
                        .performing(|mob, target| {
                            if mob.do_hurt_target(target) {
                                mob.on_attack(target);
                            }
                        }),
                ),
            );
            goal_selector.add_goal(5, Box::new(WanderAroundGoal::new(0.5)));
            goal_selector.add_goal(
                6,
                LookAtEntityGoal::with_default(mob_weak.clone(), &EntityType::PLAYER, 8.0),
            );
            goal_selector.add_goal(7, Box::new(RandomLookAroundGoal::default()));

            let target_selector = &mob_arc.mob_entity.target_selector;
            target_selector.add_goal(1, Box::new(AngerTargetGoal { suspects }));
        };

        mob_arc
    }

    /// Vanilla `Warden.increaseAngerAt`.
    pub fn increase_anger_at(&self, entity: &dyn EntityBase, amount: i32) {
        let mut suspects = self
            .suspects
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let anger = suspects.entry(entity.get_entity().entity_uuid).or_insert(0);
        *anger = (*anger + amount).clamp(0, MAX_ANGER);
        self.dig_cooldown.store(DIGGING_COOLDOWN, Ordering::Relaxed);
    }

    fn is_digging_or_emerging(&self) -> bool {
        matches!(
            self.mob_entity.living_entity.entity.pose.load(),
            EntityPose::Digging | EntityPose::Emerging
        )
    }

    pub fn emerge(&self) {
        let entity = &self.mob_entity.living_entity.entity;
        entity.set_pose(EntityPose::Emerging);
        self.emerge_ticks.store(EMERGE_DURATION, Ordering::Relaxed);
        entity.world.load().play_sound_fine(
            Sound::EntityWardenAgitated,
            SoundCategory::Hostile,
            &entity.pos.load(),
            5.0,
            1.0,
        );
    }

    pub fn apply_darkness_around(world: &World, position: Vector3<f64>, radius: f64) {
        for player in world.get_nearby_players(position, radius) {
            if !matches!(
                player.gamemode.load(),
                GameMode::Survival | GameMode::Adventure
            ) {
                continue;
            }
            let current = player.living_entity.get_effect(&StatusEffect::DARKNESS);
            if current.is_some_and(|effect| {
                effect.duration < 0 || effect.duration >= DARKNESS_DISPLAY_LIMIT
            }) {
                continue;
            }
            let darkness = Effect {
                effect_type: &StatusEffect::DARKNESS,
                duration: DARKNESS_DURATION,
                amplifier: 0,
                ambient: false,
                show_particles: false,
                show_icon: false,
                blend: true,
            };
            player.send_effect(&darkness);
            player.living_entity.add_effect(darkness);
        }
    }
}

impl crate::entity::custom_sound::CustomSound for WardenEntity {
    fn death_sound(&self) -> Option<Sound> {
        Some(Sound::EntityWardenDeath)
    }

    fn hurt_sound(&self) -> Option<Sound> {
        Some(Sound::EntityWardenHurt)
    }

    /// Vanilla `Warden.getSoundVolume`.
    fn sound_volume(&self) -> f32 {
        4.0
    }
}

impl Mob for WardenEntity {
    fn as_custom_sound(&self) -> Option<&dyn crate::entity::custom_sound::CustomSound> {
        Some(self)
    }

    /// Vanilla `Warden.doHurtTarget`: attack animation event 4, the impact sound, the dig cooldown, then the damage.
    fn do_hurt_target(&self, target: &dyn EntityBase) -> bool {
        let entity = self.get_entity();
        let world = entity.world.load();
        world.send_entity_status(
            entity,
            pumpkin_data::entity::EntityStatus::StartAttacking,
            pumpkin_protocol::bedrock::server::ActorEventID::StartAttacking,
        );
        world.play_sound_fine(
            Sound::EntityWardenAttackImpact,
            SoundCategory::Hostile,
            &entity.pos.load(),
            10.0,
            self.mob_entity.living_entity.get_pitch(),
        );
        self.dig_cooldown.store(DIGGING_COOLDOWN, Ordering::Relaxed);
        self.mob_entity.try_attack(entity, target)
    }

    /// Vanilla `Warden.addAdditionalSaveData`: `anger` (`AngerManagement.codec`: the suspects) and `listener`
    /// (`VibrationSystem.Data.CODEC`: pending vibration `selector` and `event_delay`).
    fn mob_write_nbt(&self, nbt: &mut pumpkin_nbt::compound::NbtCompound) {
        use pumpkin_nbt::{compound::NbtCompound, tag::NbtTag};
        let suspects = self.suspects.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if !suspects.is_empty() {
            let list: Vec<NbtTag> = suspects
                .iter()
                .map(|(uuid, anger)| {
                    let mut suspect = NbtCompound::new();
                    suspect.put_uuid("uuid", *uuid);
                    suspect.put_int("anger", *anger);
                    NbtTag::Compound(suspect)
                })
                .collect();
            let mut anger = NbtCompound::new();
            anger.put_list("suspects", list);
            nbt.put_compound("anger", anger);
        }
        drop(suspects);
        let mut selector = NbtCompound::new();
        selector.put_long("tick", -1);
        let mut listener = NbtCompound::new();
        listener.put_compound("selector", selector);
        listener.put_int("event_delay", 0);
        nbt.put_compound("listener", listener);
    }

    fn mob_read_nbt(&self, nbt: &pumpkin_nbt::compound::NbtCompound) {
        if let Some(list) = nbt
            .get_compound("anger")
            .and_then(|anger| anger.get_list("suspects"))
        {
            let mut suspects = self.suspects.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            suspects.clear();
            for tag in list {
                if let Some(c) = tag.extract_compound()
                    && let Some(uuid) = c.get_uuid("uuid")
                {
                    suspects.insert(uuid, c.get_int("anger").unwrap_or(0).clamp(0, MAX_ANGER));
                }
            }
        }
    }

    fn mob_is_pushable(&self) -> bool {
        let pose = self.mob_entity.living_entity.entity.pose.load();
        pose != EntityPose::Digging
            && pose != EntityPose::Emerging
            && self.mob_entity.living_entity.is_pushable()
    }

    fn mob_play_step_sound(&self, _pos: &BlockPos, _state: &BlockState) {
        self.play_entity_sound(Sound::EntityWardenStep, 10.0, 1.0);
    }

    fn get_mob_entity(&self) -> &MobEntity {
        &self.mob_entity
    }

    /// Vanilla `Warden.hurtServer`: being hurt by a living entity makes the warden angry at it.
    fn post_damage_with_context(
        &self,
        _damage_type: pumpkin_data::damage::DamageType,
        source: Option<&dyn EntityBase>,
        cause: Option<&dyn EntityBase>,
    ) {
        if self.is_digging_or_emerging() {
            return;
        }
        if let Some(attacker) = cause.or(source)
            && attacker.get_living_entity().is_some()
            && attacker.get_entity().entity_id != self.mob_entity.living_entity.entity.entity_id
        {
            self.increase_anger_at(attacker, HURT_ANGER);
        }
    }

    /// Vanilla `AngerManagement.tick`: every 20 ticks each suspect's anger drops by one.
    fn mob_tick(&self, _caller: &dyn EntityBase) {
        // vanilla memory expiry of `DIG_COOLDOWN`
        if self.dig_cooldown.load(Ordering::Relaxed) > 0 {
            self.dig_cooldown.fetch_sub(1, Ordering::Relaxed);
        }
        if self.sniff_cooldown.load(Ordering::Relaxed) > 0 {
            self.sniff_cooldown.fetch_sub(1, Ordering::Relaxed);
        }
        if self.mob_entity.get_target().is_some() {
            self.last_fight_tick.store(
                self.mob_entity.living_entity.entity.tick_count.load(Ordering::Relaxed),
                Ordering::Relaxed,
            );
        }
        if self.mob_entity.living_entity.entity.tick_count.load(Ordering::Relaxed) % 20 == 0 {
            self.suspects
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .retain(|_, anger| {
                    *anger -= 1;
                    *anger > 1
                });
        }
    }

    fn check_spawn_obstruction(&self, world: &World) -> bool {
        let entity = &self.mob_entity.living_entity.entity;
        let bounding_box = entity.bounding_box.load();
        !world.contains_any_liquid(bounding_box)
            && world.get_entities_at_box(&bounding_box).is_empty()
            && world.is_space_empty(bounding_box)
    }
}
