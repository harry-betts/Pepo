use std::sync::{
    Arc, Weak,
    atomic::{AtomicBool, AtomicI32, Ordering},
};

use pumpkin_data::damage::DamageType;
use pumpkin_data::effect::StatusEffect;
use pumpkin_data::entity::EntityType;
use pumpkin_data::item::Item;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::potion::Effect;
use pumpkin_data::sound::Sound;
use pumpkin_data::tag::{self, Taggable};
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_protocol::codec::var_int::VarInt;
use pumpkin_util::math::vector3::Vector3;
use rand::RngExt;

use crate::entity::ai::control::{
    smooth_swimming_look_control::SmoothSwimmingLookControl,
    smooth_swimming_move_control::SmoothSwimmingMoveControl,
};
use crate::entity::ai::pathfinder::{Navigator, node::PathType};
use crate::entity::{
    Entity, EntityBase,
    ageable::{AgeableData, AgeableMob},
    ai::goal::{
        active_target::ActiveTargetGoal, breed::BreedGoal, follow_parent::FollowParentGoal,
        look_around::RandomLookAroundGoal, look_at_entity::LookAtEntityGoal,
        melee_attack::MeleeAttackGoal, tempt::TemptGoal, try_find_water::TryFindWaterGoal,
        wander_around::WanderAroundGoal,
    },
    mob::{Mob, MobEntity},
    passive::animal::Animal,
    player::Player,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(i32)]
pub enum AxolotlVariant {
    #[default]
    Lucy = 0,
    Wild = 1,
    Gold = 2,
    Cyan = 3,
    Blue = 4,
}

impl AxolotlVariant {
    #[must_use]
    pub const fn from_id(id: i32) -> Self {
        match id {
            1 => Self::Wild,
            2 => Self::Gold,
            3 => Self::Cyan,
            4 => Self::Blue,
            _ => Self::Lucy,
        }
    }

    #[must_use]
    pub const fn id(self) -> i32 {
        self as i32
    }

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Lucy => "minecraft:lucy",
            Self::Wild => "minecraft:wild",
            Self::Gold => "minecraft:gold",
            Self::Cyan => "minecraft:cyan",
            Self::Blue => "minecraft:blue",
        }
    }

    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name.strip_prefix("minecraft:").unwrap_or(name) {
            "lucy" => Self::Lucy,
            "wild" => Self::Wild,
            "gold" => Self::Gold,
            "cyan" => Self::Cyan,
            "blue" => Self::Blue,
            _ => return None,
        })
    }

    /// Vanilla `Variant.getCommonSpawnVariant`: blue only comes from breeding.
    #[must_use]
    pub fn random_variant() -> Self {
        match rand::rng().random_range(0..4) {
            1 => Self::Wild,
            2 => Self::Gold,
            3 => Self::Cyan,
            _ => Self::Lucy,
        }
    }
}

pub struct AxolotlEntity {
    pub mob_entity: MobEntity,
    pub ageable_data: AgeableData,
    pub variant: AtomicI32,
    pub playing_dead: AtomicBool,
    pub from_bucket: AtomicBool,
    pub play_dead_ticks: AtomicI32,
    /// Entity id of the prey being fought, 0 when idle.
    prey_id: AtomicI32,
    /// Vanilla `HAS_HUNTING_COOLDOWN` (2400 ticks, set when a fight ends): no hunting of `#axolotl_hunt_targets` while it runs.
    hunting_cooldown: AtomicI32,
    was_fighting: AtomicBool,
}

/// Vanilla `AxolotlAttackablesSensor`: a prey is only picked when no hunting cooldown runs and it is in water.
fn can_hunt(mob: &dyn Mob) -> bool {
    mob.cast_any()
        .downcast_ref::<AxolotlEntity>()
        .is_none_or(|axolotl| axolotl.hunting_cooldown.load(Ordering::Relaxed) == 0)
}

fn prey_in_water(target: &dyn Mob) -> bool {
    target.get_entity().is_in_water()
}

/// 8 blocks (`AxolotlAttackablesSensor.isClose`) of the 16 block follow range.
const PREY_RANGE_SCALE: f64 = 0.5;

impl AxolotlEntity {
    pub fn new(entity: Entity) -> Arc<Self> {
        let mut mob_entity = MobEntity::new(entity);
        // vanilla `Axolotl.<init>` / `createNavigation`: an amphibious path navigation (water costs 0), a smooth swimming move control
        // (turn 85 / 10, water speed 0.1, land speed 0.5, no gravity) and a smooth swimming look control (20 degrees)
        let mut navigator = Navigator::amphibious(false);
        navigator.set_pathfinding_malus(PathType::Water, 0.0);
        *mob_entity
            .navigator
            .get_mut()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = navigator;
        *mob_entity
            .move_control
            .get_mut()
            .unwrap_or_else(std::sync::PoisonError::into_inner) =
            Box::new(SmoothSwimmingMoveControl::new(85, 10, 0.1, 0.5, false));
        *mob_entity
            .look_control
            .get_mut()
            .unwrap_or_else(std::sync::PoisonError::into_inner) =
            Box::new(SmoothSwimmingLookControl::new(20));
        // vanilla default is LUCY; the random common variant is drawn by `finalizeSpawn` (not for buckets)
        let variant = AxolotlVariant::Lucy;
        let axolotl = Self {
            mob_entity,
            ageable_data: AgeableData::default(),
            variant: AtomicI32::new(variant.id()),
            playing_dead: AtomicBool::new(false),
            from_bucket: AtomicBool::new(false),
            play_dead_ticks: AtomicI32::new(0),
            prey_id: AtomicI32::new(0),
            hunting_cooldown: AtomicI32::new(0),
            was_fighting: AtomicBool::new(false),
        };
        let mob_arc = Arc::new(axolotl);
        let mob_weak: Weak<dyn Mob> = {
            let mob_arc: Arc<dyn Mob> = mob_arc.clone();
            Arc::downgrade(&mob_arc)
        };

        {
            let goal_selector = &mob_arc.mob_entity.goals_selector;

            goal_selector.add_goal(0, Box::new(TryFindWaterGoal::new()));
            // no float goal: `AxolotlAi` has no `Swim` behaviour, an axolotl in water keeps its depth (a float goal
            // made a dispensed one jump out of one-block water)
            // `AxolotlAi` has no panic and no retaliation: a hurt axolotl plays dead instead.
            goal_selector.add_goal(2, BreedGoal::new(1.0));
            goal_selector.add_goal(
                3,
                Box::new(TemptGoal::with_tag(
                    1.25,
                    &tag::Item::MINECRAFT_AXOLOTL_FOOD,
                    false,
                )),
            );
            goal_selector.add_goal(4, Box::new(FollowParentGoal::new(1.25)));
            goal_selector.add_goal(5, Box::new(MeleeAttackGoal::new(1.2, false)));
            goal_selector.add_goal(6, Box::new(WanderAroundGoal::new(1.0)));
            goal_selector.add_goal(
                7,
                LookAtEntityGoal::with_default(mob_weak, &EntityType::PLAYER, 6.0),
            );
            goal_selector.add_goal(8, Box::new(RandomLookAroundGoal::default()));
        };

        {
            let target_selector = &mob_arc.mob_entity.target_selector;

            target_selector.add_goal(
                2,
                ActiveTargetGoal::with_default(&mob_arc.mob_entity, &EntityType::DROWNED, false),
            );
            target_selector.add_goal(
                2,
                ActiveTargetGoal::with_default(&mob_arc.mob_entity, &EntityType::GUARDIAN, false),
            );
            target_selector.add_goal(
                2,
                ActiveTargetGoal::with_default(
                    &mob_arc.mob_entity,
                    &EntityType::ELDER_GUARDIAN,
                    false,
                ),
            );
            for prey in [
                &EntityType::SQUID,
                &EntityType::GLOW_SQUID,
                &EntityType::COD,
                &EntityType::SALMON,
                &EntityType::TROPICAL_FISH,
                &EntityType::PUFFERFISH,
                &EntityType::TADPOLE,
            ] {
                target_selector.add_goal(
                    3,
                    ActiveTargetGoal::with_default(&mob_arc.mob_entity, prey, false)
                        .gated_by(can_hunt)
                        .only_mobs(prey_in_water)
                        .scale_range(PREY_RANGE_SCALE),
                );
            }
        };

        mob_arc
    }

    /// Vanilla `Axolotl.onStopAttacking`: the player who finished the prey off nearby gets
    /// regeneration and loses mining fatigue.
    fn support_player_after_kill(&self, prey_id: i32) {
        if prey_id == 0 {
            return;
        }
        let entity = self.get_entity();
        let world = entity.world.load();
        let Some(prey) = world.get_entity_by_id(prey_id) else {
            return;
        };
        let Some(living) = prey.get_living_entity() else {
            return;
        };
        if !living.is_dead_or_dying() {
            return;
        }
        let Some((_, attacker_id)) = living.get_last_damage_source() else {
            return;
        };
        let Some(player) = world.get_player_by_id(attacker_id) else {
            return;
        };
        let area = entity.bounding_box.load().expand(20.0, 20.0, 20.0);
        if !area.intersects(&player.get_entity().bounding_box.load()) {
            return;
        }
        let current = player
            .living_entity
            .get_effect(&StatusEffect::REGENERATION)
            .map(|effect| effect.duration);
        // An infinite regeneration (negative duration) is left alone.
        if current.is_none_or(|duration| (0..=2399).contains(&duration)) {
            player.living_entity.add_effect_from(
                Effect {
                    effect_type: &StatusEffect::REGENERATION,
                    duration: (100 + current.unwrap_or(0)).min(2400),
                    amplifier: 0,
                    ambient: false,
                    show_particles: true,
                    show_icon: true,
                    blend: false,
                },
                Some(self),
            );
        }
        player.remove_effect(&StatusEffect::MINING_FATIGUE);
    }

    #[must_use]
    pub fn get_variant(&self) -> AxolotlVariant {
        AxolotlVariant::from_id(self.variant.load(Ordering::Relaxed))
    }

    pub fn set_variant(&self, variant: AxolotlVariant) {
        self.variant.store(variant.id(), Ordering::Relaxed);
        let entity = self.get_entity();
        entity.set_synced_data(
            pumpkin_data::tracked_data::axolotl::DATA_VARIANT,
            VarInt(variant.id()),
        );
    }

    #[must_use]
    pub fn is_playing_dead(&self) -> bool {
        self.playing_dead.load(Ordering::Relaxed)
    }

    pub fn set_playing_dead(&self, playing_dead: bool) {
        self.playing_dead.store(playing_dead, Ordering::Relaxed);
        let entity = self.get_entity();
        entity.set_synced_data(
            pumpkin_data::tracked_data::axolotl::DATA_PLAYING_DEAD,
            playing_dead,
        );
    }

    #[must_use]
    pub fn is_from_bucket(&self) -> bool {
        self.from_bucket.load(Ordering::Relaxed)
    }

    pub fn set_from_bucket(&self, from_bucket: bool) {
        self.from_bucket.store(from_bucket, Ordering::Relaxed);
        let entity = self.get_entity();
        entity.set_synced_data(
            pumpkin_data::tracked_data::axolotl::FROM_BUCKET,
            from_bucket,
        );
    }
}

impl AgeableMob for AxolotlEntity {
    fn get_ageable_data(&self) -> &AgeableData {
        &self.ageable_data
    }
}

impl Animal for AxolotlEntity {
    fn is_food(&self, item_stack: &ItemStack) -> bool {
        item_stack.item.has_tag(&tag::Item::MINECRAFT_AXOLOTL_FOOD)
    }

    /// Vanilla `Axolotl.getBreedOffspring`: a parent's variant, or blue once in 1200.
    fn get_breed_offspring(&self, partner: &dyn EntityBase) -> Arc<dyn EntityBase> {
        let entity = self.get_entity();
        let baby = Self::new(Entity::new(
            entity.world.load_full(),
            entity.pos.load(),
            &EntityType::AXOLOTL,
        ));
        let mut random = self.get_random();
        let variant = if random.random_range(0..1200) == 0 {
            AxolotlVariant::Blue
        } else if random.random::<bool>() {
            self.get_variant()
        } else {
            partner
                .cast_any()
                .downcast_ref::<Self>()
                .map_or_else(|| self.get_variant(), Self::get_variant)
        };
        baby.set_variant(variant);
        baby.mob_entity.set_persistence_required();
        baby
    }
}

impl Mob for AxolotlEntity {
    /// Vanilla `Axolotl.getMaxAirSupply`: 6000 ticks.
    fn mob_is_pushed_by_fluids(&self) -> bool {
        false
    }

    /// Vanilla `Axolotl.travelInWater`: move by the input at the movement speed, then keep 90 % of the velocity.
    fn travel_in_water(&self, caller: &dyn EntityBase, _gravity: f64, _falling: bool) {
        let living = &self.mob_entity.living_entity;
        living.entity.update_velocity_from_input(
            living.movement_input.load(),
            f64::from(living.get_speed()),
        );
        living.make_move(caller);
        living
            .entity
            .velocity
            .store(living.entity.velocity.load() * 0.9);
    }

    fn mob_max_air_supply(&self) -> i32 {
        6000
    }

    fn as_bucketable(&self) -> Option<&dyn crate::entity::bucketable::Bucketable> {
        Some(self)
    }

    fn as_ageable(&self) -> Option<&dyn AgeableMob> {
        Some(self)
    }

    fn as_animal(&self) -> Option<&dyn Animal> {
        Some(self)
    }

    fn mob_write_nbt(&self, nbt: &mut NbtCompound) {
        nbt.put_int("Variant", self.get_variant().id());
        nbt.put_bool("FromBucket", self.is_from_bucket());
    }

    fn finalize_spawn(
        &self,
        _world: &Arc<crate::world::World>,
        reason: crate::entity::mob::spawn::EntitySpawnReason,
        group_data: Option<crate::entity::mob::spawn::SpawnGroupData>,
    ) -> Option<crate::entity::mob::spawn::SpawnGroupData> {
        // vanilla `Axolotl.finalizeSpawn`: a bucket keeps the variant of its `axolotl/variant` component
        if reason == crate::entity::mob::spawn::EntitySpawnReason::Bucket {
            return group_data;
        }
        self.set_variant(AxolotlVariant::random_variant());
        self.finalize_spawn_super(group_data)
    }

    fn mob_set_variant_name(&self, name: &str) {
        if let Some(variant) = AxolotlVariant::from_name(name) {
            self.set_variant(variant);
        }
    }

    fn mob_get_component(
        &self,
        component: pumpkin_data::data_component::DataComponent,
    ) -> Option<Box<dyn pumpkin_data::data_component_impl::DataComponentImpl>> {
        match component {
            pumpkin_data::data_component::DataComponent::AxolotlVariant => Some(Box::new(
                pumpkin_data::data_component_impl::AxolotlVariantImpl {
                    value: self.get_variant().name().into(),
                },
            )),
            _ => None,
        }
    }

    fn mob_read_nbt(&self, nbt: &NbtCompound) {
        if let Some(variant) = nbt.get_int("Variant") {
            self.set_variant(AxolotlVariant::from_id(variant));
        }
        if let Some(from_bucket) = nbt.get_bool("FromBucket") {
            self.set_from_bucket(from_bucket);
        }
    }

    fn get_mob_entity(&self) -> &MobEntity {
        &self.mob_entity
    }

    fn custom_server_ai_step(&self, _caller: &dyn EntityBase) {
        // vanilla `AxolotlAi.updateActivity`: a fight that ended starts the hunting cooldown
        let target = self.mob_entity.get_target();
        let fighting = target.is_some();
        if let Some(target) = target {
            self.prey_id
                .store(target.get_entity().entity_id, Ordering::Relaxed);
        }
        if self.was_fighting.swap(fighting, Ordering::Relaxed) && !fighting {
            self.hunting_cooldown.store(2400, Ordering::Relaxed);
            self.support_player_after_kill(self.prey_id.swap(0, Ordering::Relaxed));
        } else if self.hunting_cooldown.load(Ordering::Relaxed) > 0 {
            self.hunting_cooldown.fetch_sub(1, Ordering::Relaxed);
        }
    }

    /// Vanilla `Axolotl.handleAirSupply`: out of water it dries out. Also runs the play dead timer.
    fn base_tick(&self) {
        let entity = self.get_entity();
        let living = &self.mob_entity.living_entity;
        let ticks = self.play_dead_ticks.load(Ordering::Relaxed);
        if ticks > 0 {
            let remaining = if entity.is_in_water() { ticks - 1 } else { 0 };
            self.play_dead_ticks.store(remaining, Ordering::Relaxed);
            if remaining == 0 {
                self.set_playing_dead(false);
            }
        }
        if self.mob_entity.is_no_ai() || !living.is_alive() {
            return;
        }
        if entity.is_in_water_or_rain() {
            entity.set_air_supply(self.mob_max_air_supply());
        } else {
            entity.set_air_supply(entity.air_supply.load(Ordering::Relaxed) - 1);
            if living.should_take_drowning_damage() {
                entity.set_air_supply(0);
                self.damage(self, 2.0, DamageType::DRY_OUT);
            }
        }
    }

    /// Vanilla `Axolotl.baseTick` runs `handleAirSupply` only for a mob with AI; without AI the generic
    /// `LivingEntity.baseTick` air regeneration (+4 a tick out of water) is all that applies.
    fn air_supply_managed(&self) -> bool {
        !self.mob_entity.is_no_ai()
    }

    /// A playing dead axolotl runs no AI.
    fn is_mob_immobile(&self) -> bool {
        self.mob_entity.living_entity.is_dead_or_dying() || self.is_playing_dead()
    }

    fn mob_can_be_seen_as_enemy(&self) -> bool {
        !self.is_playing_dead()
    }

    fn get_ambient_sound(&self) -> Option<Sound> {
        if self.is_playing_dead() {
            return None;
        }
        Some(if self.get_entity().is_in_water() {
            Sound::EntityAxolotlIdleWater
        } else {
            Sound::EntityAxolotlIdleAir
        })
    }

    /// Vanilla `Axolotl.hurtServer`: a hurt axolotl in water may play dead, then `PlayDead` heals it.
    fn mob_hurt_server(
        &self,
        amount: f32,
        _damage_type: DamageType,
        _position: Option<Vector3<f64>>,
        source: Option<&dyn EntityBase>,
        cause: Option<&dyn EntityBase>,
    ) -> Option<bool> {
        let living = &self.mob_entity.living_entity;
        let health = living.health.load();
        let mut random = self.get_random();
        if !self.mob_entity.is_no_ai()
            && random.random_range(0..3) == 0
            && ((random.random_range(0..3) as f32) < amount
                || health / living.get_max_health() < 0.5)
            && amount < health
            && self.get_entity().is_in_water()
            && (source.is_some() || cause.is_some())
            && !self.is_playing_dead()
        {
            self.play_dead_ticks.store(200, Ordering::Relaxed);
            self.set_playing_dead(true);
            self.mob_entity
                .navigator
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .stop();
            self.mob_entity.set_target(None);
            living.add_effect(Effect {
                effect_type: &StatusEffect::REGENERATION,
                duration: 200,
                amplifier: 0,
                ambient: false,
                show_particles: true,
                show_icon: true,
                blend: false,
            });
        }
        None
    }

    fn mob_init_data_tracker(&self) {
        let entity = self.get_entity();
        let is_baby = entity.age.load(Ordering::Relaxed) < 0;
        if is_baby {
            entity.set_synced_data(pumpkin_data::tracked_data::axolotl::DATA_BABY_ID, true);
        }
        // vanilla defaults (lucy, not playing dead, not from a bucket) are only sent once they change
        entity
            .synched_data
            .define(pumpkin_data::tracked_data::axolotl::DATA_VARIANT, VarInt(0));
        entity.synched_data.define(
            pumpkin_data::tracked_data::axolotl::DATA_PLAYING_DEAD,
            false,
        );
        entity
            .synched_data
            .define(pumpkin_data::tracked_data::axolotl::FROM_BUCKET, false);
        entity.set_synced_data(
            pumpkin_data::tracked_data::axolotl::DATA_VARIANT,
            VarInt(self.get_variant().id()),
        );
        entity.set_synced_data(
            pumpkin_data::tracked_data::axolotl::DATA_PLAYING_DEAD,
            self.is_playing_dead(),
        );
        entity.set_synced_data(
            pumpkin_data::tracked_data::axolotl::FROM_BUCKET,
            self.is_from_bucket(),
        );
    }

    fn mob_interact(&self, player: &Arc<Player>, item_stack: &mut ItemStack) -> bool {
        let item = item_stack.get_item();

        // Vanilla `Bucketable.bucketMobPickup`: the water bucket becomes an axolotl bucket.
        if item == &Item::WATER_BUCKET {
            return crate::entity::bucketable::bucket_mob_pickup(player, item_stack, self)
                .unwrap_or(false);
        }

        self.animal_interact(player, item_stack)
    }
}

impl crate::entity::bucketable::Bucketable for AxolotlEntity {
    fn is_from_bucket(&self) -> bool {
        Self::is_from_bucket(self)
    }

    fn set_from_bucket(&self, from_bucket: bool) {
        Self::set_from_bucket(self, from_bucket);
    }

    fn bucket_item(&self) -> &'static Item {
        &Item::AXOLOTL_BUCKET
    }

    fn pickup_sound(&self) -> Sound {
        Sound::ItemBucketFillAxolotl
    }

    // Vanilla `Axolotl.loadFromBucketTag`: the default data, `Age` and `AgeLocked` (the variant is not read
    // from the tag: it comes from the `axolotl/variant` component).
    fn load_from_bucket_tag(&self, nbt: &NbtCompound) {
        self.load_default_data_from_bucket_tag(nbt);
        AgeableMob::set_age(self, nbt.get_int("Age").unwrap_or(0));
        AgeableMob::set_age_locked(self, nbt.get_bool("AgeLocked").unwrap_or(false));
    }

    // Vanilla `Axolotl.saveToBucketTag`: the default data, the `axolotl/variant` component and `Age`
    // / `AgeLocked`.
    fn save_to_bucket_tag(&self, bucket: &mut ItemStack) {
        use pumpkin_data::data_component_impl::BucketEntityDataImpl;
        self.save_default_data_to_bucket_tag(bucket);
        bucket.set_data_component(pumpkin_data::data_component_impl::AxolotlVariantImpl {
            value: self.get_variant().name().into(),
        });
        let mut nbt = bucket
            .get_data_component::<BucketEntityDataImpl>()
            .and_then(|data| data.nbt.clone())
            .unwrap_or_default();
        nbt.put_int("Age", self.get_age());
        nbt.put_bool("AgeLocked", AgeableMob::is_age_locked(self));
        bucket.set_data_component(BucketEntityDataImpl { nbt: Some(nbt) });
    }
}
