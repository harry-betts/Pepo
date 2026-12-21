use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, Weak};

use pumpkin_data::BlockState;
use pumpkin_data::attributes::Attributes;
use pumpkin_data::entity::EntityType;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::sound::{Sound, SoundCategory};
use pumpkin_data::tag::{self, Taggable};
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::math::vector3::Vector3;
use rand::RngExt;

use crate::entity::ai::goal::{Controls, Goal};
use crate::entity::ai::pathfinder::NavigatorGoal;
use crate::entity::ai::util::land_random_pos;
use crate::entity::mob::retreat::{self, AvoidMemory, RetreatGoal};
use crate::entity::mob::spawn::SpawnGroupData;
use crate::entity::passive::animal::Animal;
use crate::entity::player::Player;
use crate::entity::{
    Entity, EntityBase,
    ageable::{AgeableData, AgeableMob},
    ai::goal::{
        active_target::ActiveTargetGoal, breed::BreedGoal, follow_parent::FollowParentGoal,
        look_around::RandomLookAroundGoal, look_at_entity::LookAtEntityGoal,
        melee_attack::MeleeAttackGoal, revenge::RevengeGoal, swim::SwimGoal,
        wander_around::WanderAroundGoal,
    },
    mob::{Mob, MobEntity},
};
use crate::plugin::api::events::entity::entity_target::TargetReason;
use crate::world::World;

pub struct HoglinEntity {
    pub mob_entity: MobEntity,
    pub immune_to_zombification: AtomicBool,
    pub time_in_overworld: AtomicI32,
    pub cannot_be_hunted: AtomicBool,
    pub ageable_data: AgeableData,
    /// Brain memory `pacified`, kept by [`HoglinRepelGoal`].
    pacified: AtomicBool,
    avoid: AvoidMemory,
}

impl HoglinEntity {
    pub const CONVERSION_TIME: i32 = 300;
    pub const XP_REWARD: u32 = 5;
    pub const BABY_XP_REWARD: u32 = 3;

    pub fn new(entity: Entity) -> Arc<Self> {
        let mob_entity = MobEntity::new(entity);
        {
            let mut attributes = mob_entity
                .living_entity
                .attributes
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(health) = attributes.get_mut(&Attributes::MAX_HEALTH.id) {
                health.base_value = 40.0;
                health.dirty.store(true, Ordering::Relaxed);
            }
            // movement speed 0.3F and knockback resistance 0.6F are the entity type defaults
            if let Some(attack_kb) = attributes.get_mut(&Attributes::ATTACK_KNOCKBACK.id) {
                attack_kb.base_value = 1.0;
                attack_kb.dirty.store(true, Ordering::Relaxed);
            }
            if let Some(damage) = attributes.get_mut(&Attributes::ATTACK_DAMAGE.id) {
                damage.base_value = 6.0;
                damage.dirty.store(true, Ordering::Relaxed);
            }
        }
        mob_entity.living_entity.health.store(40.0);

        let hoglin = Self {
            mob_entity,
            immune_to_zombification: AtomicBool::new(false),
            time_in_overworld: AtomicI32::new(0),
            cannot_be_hunted: AtomicBool::new(false),
            ageable_data: AgeableData::default(),
            pacified: AtomicBool::new(false),
            avoid: AvoidMemory::default(),
        };
        let mob_arc = Arc::new(hoglin);
        let mob_weak: Weak<dyn Mob> = {
            let mob_arc: Arc<dyn Mob> = mob_arc.clone();
            Arc::downgrade(&mob_arc)
        };

        {
            let goal_selector = &mob_arc.mob_entity.goals_selector;

            goal_selector.add_goal(0, Box::new(SwimGoal::default()));
            goal_selector.add_goal(1, Box::new(HoglinRepelGoal::new()));
            goal_selector.add_goal(2, Box::new(RetreatGoal::new(avoid_target, 1.3, 15.0)));
            goal_selector.add_goal(3, BreedGoal::new(0.6));
            goal_selector.add_goal(4, Box::new(MeleeAttackGoal::new(1.0, true)));
            goal_selector.add_goal(5, Box::new(FollowParentGoal::new(0.6)));
            goal_selector.add_goal(5, Box::new(WanderAroundGoal::new(1.0)));
            goal_selector.add_goal(
                6,
                LookAtEntityGoal::with_default(mob_weak.clone(), &EntityType::PLAYER, 8.0),
            );
            goal_selector.add_goal(7, Box::new(RandomLookAroundGoal::default()));

            let target_selector = &mob_arc.mob_entity.target_selector;
            target_selector.add_goal(1, Box::new(RevengeGoal::new(true)));
            target_selector.add_goal(
                2,
                ActiveTargetGoal::with_default(&mob_arc.mob_entity, &EntityType::PLAYER, true),
            );
        };

        mob_arc
    }

    pub fn is_immune_to_zombification(&self) -> bool {
        self.immune_to_zombification.load(Ordering::Relaxed)
    }

    pub fn set_immune_to_zombification(&self, immune: bool) {
        self.immune_to_zombification
            .store(immune, Ordering::Relaxed);
        self.mob_entity.living_entity.entity.set_synced_data(
            pumpkin_data::tracked_data::hoglin::DATA_IMMUNE_TO_ZOMBIFICATION,
            immune,
        );
    }

    /// `HoglinAi.piglinsOutnumberHoglins`.
    fn piglins_outnumber_hoglins(&self) -> bool {
        if self.is_baby() {
            return false;
        }
        let piglins = retreat::visible_adults(self, &[&EntityType::PIGLIN]).len();
        let hoglins = retreat::visible_adults(self, &[&EntityType::HOGLIN]).len() + 1;
        piglins > hoglins
    }

    fn avoid(&self, threat: &dyn EntityBase) {
        self.mob_entity.set_target(None);
        self.mob_entity.steered().navigator().stop();
        self.avoid.set(self, threat, retreat::retreat_ticks());
    }

    /// `HoglinAi.retreatFromNearestTarget`.
    fn retreat_from_nearest(&self, threat: Arc<dyn EntityBase>) {
        let candidates = [
            self.avoid.get(self),
            self.mob_entity.get_target(),
            Some(threat),
        ];
        if let Some(nearest) = retreat::nearest(self, candidates.into_iter().flatten()) {
            self.avoid(nearest.as_ref());
        }
    }

    pub fn is_converting(&self, world: &World) -> bool {
        !self.is_immune_to_zombification()
            && !self.mob_entity.is_no_ai()
            && world.dimension.piglins_zombify
    }

    fn convert_to_zoglin(&self) {
        let entity = &self.mob_entity.living_entity.entity;
        let world = entity.world.load();
        let pos = entity.pos.load();

        if world.level_info.load().difficulty != pumpkin_util::Difficulty::Peaceful {
            world.play_sound(
                Sound::EntityHoglinConvertedToZombified,
                SoundCategory::Hostile,
                &pos,
            );
        }

        let zoglin = crate::entity::r#type::from_type(
            &EntityType::ZOGLIN,
            pos,
            &world,
            uuid::Uuid::new_v4(),
        );

        let zoglin_base = zoglin.get_entity();
        zoglin_base.set_rotation(entity.yaw.load(), entity.pitch.load());
        zoglin_base.head_yaw.store(entity.head_yaw.load());
        zoglin_base.velocity.store(entity.velocity.load());

        if let Some(living) = zoglin.get_living_entity() {
            living.set_health(self.mob_entity.living_entity.health.load());
        }

        if let Some(custom_name) = &**entity.custom_name.load() {
            zoglin_base.set_custom_name(custom_name.clone());
        }

        // Vanilla ConversionType.SINGLE keeps the baby state.
        if self.is_baby()
            && let Some(mob) = zoglin.get_mob()
        {
            mob.spawn_as_baby();
        }

        world.spawn_entity(zoglin);
        entity.remove();
    }
}

impl AgeableMob for HoglinEntity {
    fn get_ageable_data(&self) -> &AgeableData {
        &self.ageable_data
    }

    fn age_boundary_reached(&self) {
        let damage = if self.is_baby() { 0.5 } else { 6.0 };
        self.mob_entity
            .living_entity
            .set_attribute_base(&Attributes::ATTACK_DAMAGE, damage);
    }
}

fn avoid_target(mob: &dyn Mob) -> Option<Arc<dyn EntityBase>> {
    let hoglin = mob.cast_any().downcast_ref::<HoglinEntity>()?;
    hoglin.avoid.get(hoglin)
}

impl Animal for HoglinEntity {
    fn is_food(&self, item_stack: &ItemStack) -> bool {
        item_stack.item.has_tag(&tag::Item::MINECRAFT_HOGLIN_FOOD)
    }

    fn can_fall_in_love(&self) -> bool {
        !self.pacified.load(Ordering::Relaxed) && !self.mob_entity.is_in_love()
    }

    fn get_breed_offspring(&self, _partner: &dyn EntityBase) -> Arc<dyn EntityBase> {
        let entity = &self.mob_entity.living_entity.entity;
        let baby = crate::entity::r#type::from_type(
            &EntityType::HOGLIN,
            entity.pos.load(),
            &entity.world.load(),
            uuid::Uuid::new_v4(),
        );
        if let Some(mob) = baby.get_mob() {
            mob.get_mob_entity().set_persistence_required();
        }
        baby
    }
}

impl Mob for HoglinEntity {
    fn as_animal(&self) -> Option<&dyn Animal> {
        Some(self)
    }

    fn mob_interact(&self, player: &Arc<Player>, item_stack: &mut ItemStack) -> bool {
        let used = self.animal_interact(player, item_stack);
        if used {
            self.mob_entity.set_persistence_required();
        }
        used
    }

    /// Unlike other animals, hoglins despawn.
    fn remove_when_far_away(&self, _distance_sq: f64) -> bool {
        true
    }

    fn mob_play_step_sound(&self, _pos: &BlockPos, _state: &BlockState) {
        self.play_entity_sound(Sound::EntityHoglinStep, 0.15, 1.0);
    }

    fn get_mob_entity(&self) -> &MobEntity {
        &self.mob_entity
    }

    fn as_ageable(&self) -> Option<&dyn AgeableMob> {
        Some(self)
    }

    fn finalize_spawn(
        &self,
        world: &Arc<World>,
        _reason: crate::entity::mob::spawn::EntitySpawnReason,
        group_data: Option<SpawnGroupData>,
    ) -> Option<SpawnGroupData> {
        if self.get_random().random::<f32>() < 0.2 {
            self.set_baby(true);
        }
        self.default_finalize_spawn(world, group_data)
    }

    fn should_drop_experience(&self) -> bool {
        true
    }

    fn get_base_experience_reward(&self) -> u32 {
        if self.is_baby() {
            Self::BABY_XP_REWARD
        } else {
            Self::XP_REWARD
        }
    }

    fn mob_write_nbt(&self, nbt: &mut NbtCompound) {
        nbt.put_bool("IsImmuneToZombification", self.is_immune_to_zombification());
        let time = self.time_in_overworld.load(Ordering::Relaxed);
        nbt.put_int("TimeInOverworld", time);
        nbt.put_bool(
            "CannotBeHunted",
            self.cannot_be_hunted.load(Ordering::Relaxed),
        );
    }

    fn mob_read_nbt(&self, nbt: &NbtCompound) {
        if let Some(immune) = nbt.get_bool("IsImmuneToZombification") {
            self.set_immune_to_zombification(immune);
        }
        if let Some(time) = nbt.get_int("TimeInOverworld") {
            self.time_in_overworld.store(time, Ordering::Relaxed);
        }
        if let Some(cannot_hunt) = nbt.get_bool("CannotBeHunted") {
            self.cannot_be_hunted.store(cannot_hunt, Ordering::Relaxed);
        }
    }

    fn mob_tick(&self, _caller: &dyn EntityBase) {
        let entity = &self.mob_entity.living_entity.entity;
        if !entity.is_alive() {
            return;
        }

        if self.avoid.is_set() {
            // `wantsToStopFleeing`, checked twice a second to spare the entity queries.
            if entity.tick_count.load(Ordering::Relaxed) % 10 == 0
                && !self.is_baby()
                && !self.piglins_outnumber_hoglins()
            {
                self.avoid.clear();
            } else if self.avoid.get(self).is_some() {
                self.mob_entity.set_target(None);
            }
        }

        let world = entity.world.load();
        if self.is_converting(&world) {
            let time = self.time_in_overworld.fetch_add(1, Ordering::Relaxed) + 1;
            if time > Self::CONVERSION_TIME {
                self.convert_to_zoglin();
            }
        } else {
            self.time_in_overworld.store(0, Ordering::Relaxed);
        }
    }

    fn on_attack(&self, target: &dyn EntityBase) {
        // Vanilla HoglinBase.hurtAndThrowTarget: babies don't throw.
        if self.is_baby() {
            return;
        }
        throw_target(&self.mob_entity.living_entity.entity, target);

        // `HoglinAi.onHitTarget`
        let entity = &self.mob_entity.living_entity.entity;
        let Some(target) = retreat::resolve(&entity.world.load(), target.get_entity().entity_uuid)
        else {
            return;
        };
        let is_piglin = target.get_entity().entity_type == &EntityType::PIGLIN;
        let herd = retreat::visible_adults(self, &[&EntityType::HOGLIN]);
        if is_piglin && self.piglins_outnumber_hoglins() {
            self.avoid(target.as_ref());
            for other in &herd {
                if let Some(hoglin) = other.cast_any().downcast_ref::<Self>() {
                    hoglin.retreat_from_nearest(target.clone());
                }
            }
        } else {
            for other in &herd {
                if let Some(hoglin) = other.cast_any().downcast_ref::<Self>()
                    && !hoglin.pacified.load(Ordering::Relaxed)
                {
                    let candidates = [hoglin.mob_entity.get_target(), Some(target.clone())];
                    let nearest = retreat::nearest(hoglin, candidates.into_iter().flatten());
                    hoglin.set_mob_target(nearest, TargetReason::TargetAttackedNearbyEntity);
                }
            }
        }
    }

    /// `HoglinAi.wasHurtBy`.
    fn on_damage_with_context(
        &self,
        _damage_type: pumpkin_data::damage::DamageType,
        source: Option<&dyn EntityBase>,
        cause: Option<&dyn EntityBase>,
    ) -> bool {
        let Some(attacker) = cause.or(source) else {
            return true;
        };
        if attacker.get_living_entity().is_none() {
            return true;
        }
        // `wasHurtBy` erases `PACIFIED`; `HoglinRepelGoal` notices on its next refresh.
        self.pacified.store(false, Ordering::Relaxed);
        let entity = &self.mob_entity.living_entity.entity;
        let Some(attacker) =
            retreat::resolve(&entity.world.load(), attacker.get_entity().entity_uuid)
        else {
            return true;
        };
        if self.is_baby() {
            self.retreat_from_nearest(attacker);
            return true;
        }
        let attacker_type = attacker.get_entity().entity_type;
        if attacker_type == &EntityType::HOGLIN
            || (self.avoid.is_set() && attacker_type == &EntityType::PIGLIN)
        {
            return true;
        }
        // `maybeRetaliate`: not on an attacker 4 blocks further off than the current target.
        let pos = entity.pos.load();
        let too_far = self.mob_entity.get_target().is_some_and(|current| {
            pos.squared_distance_to_vec(&attacker.get_entity().pos.load())
                > pos.squared_distance_to_vec(&current.get_entity().pos.load()) + 16.0
        });
        if !too_far && self.can_attack(attacker.as_ref()) {
            self.avoid.clear();
            self.set_mob_target(Some(attacker), TargetReason::TargetAttackedEntity);
        }
        true
    }
}

/// Vanilla `HoglinBase.throwTarget`, shared with zoglins.
pub fn throw_target(attacker: &Entity, target: &dyn EntityBase) {
    let my_pos = attacker.pos.load();
    let target_pos = target.get_entity().pos.load();
    let dx = target_pos.x - my_pos.x;
    let dz = target_pos.z - my_pos.z;
    let dist = dx.hypot(dz).max(0.001);
    let vel = target.get_entity().velocity.load();
    target.get_entity().velocity.store(Vector3::new(
        vel.x + (dx / dist) * 0.5,
        0.5,
        vel.z + (dz / dist) * 0.5,
    ));
}

/// Vanilla hoglin brain `NEAREST_REPELLENT` sensor plus the retreat activity.
///
/// A hoglin within 8 blocks (4 vertically) of a hoglin repellent (warped fungus, nether portal, respawn anchor) walks away from it instead of attacking.
///
pub struct HoglinRepelGoal {
    scan_cooldown: i32,
    /// Vanilla `Sensor.randomlyDelayStart`: the first scan comes after `nextInt(scanRate)` ticks.
    started: bool,
    repellent: Option<BlockPos>,
    target: Option<Vector3<f64>>,
    /// Vanilla `PACIFIED` memory: tick until which the hoglin may not hold a target.
    pacified_until: i32,
}

impl HoglinRepelGoal {
    const HORIZONTAL: i32 = 8;
    const VERTICAL: i32 = 4;
    /// `HoglinSpecificSensor` uses the default sensor scan rate (20 ticks).
    const SCAN_INTERVAL: i32 = 20;
    const PACIFY_TIME: i32 = 200;

    #[must_use]
    pub const fn new() -> Self {
        Self {
            scan_cooldown: 0,
            started: false,
            repellent: None,
            target: None,
            pacified_until: i32::MIN,
        }
    }

    fn scan(mob: &dyn Mob) -> Option<BlockPos> {
        let entity = mob.get_entity();
        let world = entity.world.load();
        let center = entity.block_pos.load();
        let mut best: Option<(i32, BlockPos)> = None;
        for dy in -Self::VERTICAL..=Self::VERTICAL {
            for dx in -Self::HORIZONTAL..=Self::HORIZONTAL {
                for dz in -Self::HORIZONTAL..=Self::HORIZONTAL {
                    let pos = BlockPos::new(center.0.x + dx, center.0.y + dy, center.0.z + dz);
                    let (block, _) = world.get_block_and_state(&pos);
                    if !block.has_tag(&tag::Block::MINECRAFT_HOGLIN_REPELLENTS) {
                        continue;
                    }
                    // `findBlocksInBoxByManhattanDistance`: nearest by Manhattan distance first.
                    let dist = dx.abs() + dy.abs() + dz.abs();
                    if best.is_none_or(|(d, _)| dist < d) {
                        best = Some((dist, pos));
                    }
                }
            }
        }
        best.map(|(_, pos)| pos)
    }
}

impl Default for HoglinRepelGoal {
    fn default() -> Self {
        Self::new()
    }
}

impl HoglinRepelGoal {
    /// Sensor scan plus vanilla `BecomePassiveIfMemoryPresent(NEAREST_REPELLENT, 200)`: with a repellent in range a
    /// targeting hoglin is pacified for 200 ticks and drops its target; while pacified it finds none. Runs every tick,
    /// also while the retreat is under way (the memory acts in the brain whatever activity runs).
    fn refresh(&mut self, mob: &dyn Mob) {
        let now = mob
            .get_entity()
            .tick_count
            .load(std::sync::atomic::Ordering::Relaxed);
        if !self.started {
            self.started = true;
            self.scan_cooldown = now + mob.get_random().random_range(0..Self::SCAN_INTERVAL);
        }
        // Time based (the goal selector only asks every other tick while the goal is not running).
        if now >= self.scan_cooldown {
            self.scan_cooldown = now + Self::SCAN_INTERVAL;
            self.repellent = Self::scan(mob);
        }
        let mob_entity = mob.get_mob_entity();
        let hoglin = mob.cast_any().downcast_ref::<HoglinEntity>();
        // Between refreshes the flag mirrors the timer unless being hurt erased the memory.
        if now < self.pacified_until
            && hoglin.is_some_and(|hoglin| !hoglin.pacified.load(Ordering::Relaxed))
        {
            self.pacified_until = i32::MIN;
        }
        // `BecomePassiveIfMemoryPresent`: needs only the repellent memory and no PACIFIED memory (an attack
        // target is not required), it sets PACIFIED for 200 ticks and erases the target.
        if self.repellent.is_some() && now >= self.pacified_until {
            self.pacified_until = now + Self::PACIFY_TIME;
        }
        let pacified = now < self.pacified_until;
        if let Some(hoglin) = hoglin {
            hoglin.pacified.store(pacified, Ordering::Relaxed);
        }
        if pacified {
            mob_entity.set_target(None);
        }
    }
}

impl Goal for HoglinRepelGoal {
    fn can_start(&mut self, mob: &dyn Mob) -> bool {
        self.refresh(mob);
        let Some(repellent) = self.repellent else {
            return false;
        };
        // `SetWalkTargetAwayFrom.pos(NEAREST_REPELLENT, 1.0, 8, true)`: only within 8 blocks of the block centre,
        // then up to 10 `LandRandomPos.getPosAway(16, 7)` attempts.
        let away = Vector3::new(
            f64::from(repellent.0.x) + 0.5,
            f64::from(repellent.0.y) + 0.5,
            f64::from(repellent.0.z) + 0.5,
        );
        let pos = mob.get_entity().pos.load();
        let (dx, dy, dz) = (pos.x - away.x, pos.y - away.y, pos.z - away.z);
        if dx * dx + dy * dy + dz * dz >= 64.0 {
            return false;
        }
        self.target = (0..10).find_map(|_| land_random_pos::get_pos_away(mob, 16, 7, away));
        self.target.is_some()
    }

    fn should_continue(&mut self, mob: &dyn Mob) -> bool {
        self.refresh(mob);
        !mob.is_navigator_idle()
    }

    fn start(&mut self, mob: &dyn Mob) {
        if let Some(target) = self.target {
            let pos = mob.get_entity().pos.load();
            mob.get_mob_entity()
                .steered()
                .navigator()
                .set_progress(NavigatorGoal::new(pos, target, 1.0));
        }
    }

    fn stop(&mut self, _mob: &dyn Mob) {
        self.target = None;
    }

    fn controls(&self) -> Controls {
        Controls::MOVE
    }
}
