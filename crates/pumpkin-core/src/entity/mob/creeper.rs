use std::sync::{
    Arc, Weak,
    atomic::{AtomicBool, AtomicI32, Ordering},
};

use pumpkin_data::damage::DamageType;
use pumpkin_data::game_event::GameEvent;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::tag::Taggable;
use pumpkin_data::{
    entity::EntityType,
    item::Item,
    sound::{Sound, SoundCategory},
};
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_protocol::codec::var_int::VarInt;

use crate::entity::ai::behavior::hunting::{self, Hunt};
use crate::entity::{
    Entity, EntityBase,
    ai::behavior::fleeing::{self, Flee},
    ai::goal::{
        creeper_ignite::CreeperIgniteGoal, look_around::RandomLookAroundGoal,
        look_at_entity::LookAtEntityGoal, melee_attack::MeleeAttackGoal, revenge::RevengeGoal,
        swim::SwimGoal, wander_around::WanderAroundGoal,
    },
    ai::target_match::TargetMatch,
    mob::{Mob, MobEntity},
    player::Player,
};

const DEFAULT_FUSE_TIME: i32 = 30;
const DEFAULT_EXPLOSION_RADIUS: i32 = 3;

const CREEPER_FLEES: &[Flee] = &[
    Flee::new(3, TargetMatch::Type(&EntityType::OCELOT), 6.0, 1.0, 1.2),
    Flee::new(3, TargetMatch::Type(&EntityType::CAT), 6.0, 1.0, 1.2),
];

const CREEPER_HUNTS: &[Hunt] = &[Hunt::new(1, TargetMatch::Type(&EntityType::PLAYER), true)];

pub struct CreeperEntity {
    pub mob_entity: MobEntity,
    pub fuse_speed: AtomicI32,
    pub current_fuse_time: AtomicI32,
    pub last_fuse_time: AtomicI32,
    pub fuse_time: AtomicI32,
    pub explosion_radius: AtomicI32,
    pub ignited: AtomicBool,
    pub charged: AtomicBool,
}

impl CreeperEntity {
    pub fn new(entity: Entity) -> Arc<Self> {
        let mob_entity = MobEntity::new(entity);
        let entity = Self {
            mob_entity,
            fuse_speed: AtomicI32::new(-1),
            current_fuse_time: AtomicI32::new(0),
            last_fuse_time: AtomicI32::new(0),
            fuse_time: AtomicI32::new(DEFAULT_FUSE_TIME),
            explosion_radius: AtomicI32::new(DEFAULT_EXPLOSION_RADIUS),
            ignited: AtomicBool::new(false),
            charged: AtomicBool::new(false),
        };
        let mob_arc = Arc::new(entity);
        {
            // Vanilla `defineSynchedData` defaults: not sent until they change.
            let data = &mob_arc.mob_entity.living_entity.entity.synched_data;
            data.define(pumpkin_data::tracked_data::creeper::CHARGED, false);
            data.define(pumpkin_data::tracked_data::creeper::IS_IGNITED, false);
            data.define(pumpkin_data::tracked_data::creeper::FUSE_ID, VarInt(-1));
        };
        let mob_weak: Weak<dyn Mob> = {
            let mob_arc: Arc<dyn Mob> = mob_arc.clone();
            Arc::downgrade(&mob_arc)
        };

        {
            let goal_selector = &mob_arc.mob_entity.goals_selector;
            let target_selector = &mob_arc.mob_entity.target_selector;

            goal_selector.add_goal(1, Box::new(SwimGoal::default()));
            goal_selector.add_goal(
                2,
                Box::new(CreeperIgniteGoal::new(Arc::downgrade(&mob_arc))),
            );
            fleeing::apply(goal_selector, CREEPER_FLEES);
            goal_selector.add_goal(4, Box::new(MeleeAttackGoal::new(1.0, false)));
            goal_selector.add_goal(5, Box::new(WanderAroundGoal::water_avoiding(0.8)));

            goal_selector.add_goal(
                6,
                LookAtEntityGoal::with_default(mob_weak, &EntityType::PLAYER, 8.0),
            );
            goal_selector.add_goal(6, Box::new(RandomLookAroundGoal::default()));

            hunting::apply(target_selector, &mob_arc.mob_entity, CREEPER_HUNTS);
            target_selector.add_goal(2, Box::new(RevengeGoal::new(true)));
        };

        mob_arc
    }

    pub fn set_fuse_speed(&self, speed: i32) {
        self.fuse_speed.store(speed, Ordering::Relaxed);
        self.mob_entity
            .living_entity
            .entity
            .set_synced_data(pumpkin_data::tracked_data::creeper::FUSE_ID, VarInt(speed));
    }

    /// Vanilla `Creeper.spawnLingeringCloud`: its active effects linger where it exploded.
    fn spawn_lingering_cloud(&self) {
        // `potionDurationScale` 0.25, applied here as the cloud takes it from a potion item only
        let effects: Vec<_> = self
            .mob_entity
            .living_entity
            .active_effects
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .values()
            .map(|effect| {
                let duration = if effect.duration == -1 {
                    -1
                } else {
                    ((effect.duration as f32 * 0.25) as i32).max(1)
                };
                (
                    effect.effect_type,
                    duration,
                    effect.amplifier,
                    effect.ambient,
                    effect.show_particles,
                    effect.show_icon,
                )
            })
            .collect();
        if effects.is_empty() {
            return;
        }
        let entity = &self.mob_entity.living_entity.entity;
        let world = entity.world.load_full();
        let cloud = crate::entity::area_effect_cloud::AreaEffectCloudEntity::create(
            Entity::from_uuid(
                uuid::Uuid::new_v4(),
                world.clone(),
                entity.pos.load(),
                &EntityType::AREA_EFFECT_CLOUD,
            ),
            ItemStack::new(0, &Item::GLASS_BOTTLE),
            effects,
            300,
            2.5,
            20,
            10,
            -0.5,
            0,
        );
        world.spawn_entity(cloud);
    }

    pub fn explode(&self) {
        let entity = &self.mob_entity.living_entity.entity;
        let radius = self.explosion_radius.load(Ordering::Relaxed) as f32;
        let multiplier = if self.charged.load(Ordering::Relaxed) {
            2.0
        } else {
            1.0
        };
        self.mob_entity
            .living_entity
            .dead
            .store(true, Ordering::Relaxed);
        let world = entity.world.load();
        let pos = entity.pos.load();
        let charged = self.charged.load(Ordering::Relaxed);
        // Vanilla `Creeper.canDropMobsSkull` (one head per charged creeper): remember who is already dead.
        let reach = f64::from(radius * multiplier) + 1.0;
        let area = pumpkin_util::math::boundingbox::BoundingBox::new(
            pumpkin_util::math::vector3::Vector3::new(pos.x - reach, pos.y - reach, pos.z - reach),
            pumpkin_util::math::vector3::Vector3::new(pos.x + reach, pos.y + reach, pos.z + reach),
        );
        let already_dead: Vec<i32> = if charged {
            world
                .get_entities_at_box(&area)
                .iter()
                .filter(|e| {
                    e.get_living_entity()
                        .is_some_and(|l| l.health.load() <= 0.0)
                })
                .map(|e| e.get_entity().entity_id)
                .collect()
        } else {
            Vec::new()
        };
        if let Some(source) = world.get_entity_by_id(entity.entity_id) {
            world.explode_from_entity(
                source,
                pos,
                radius * multiplier,
                crate::world::ExplosionInteraction::Mob,
            );
        } else {
            world.explode(
                pos,
                radius * multiplier,
                crate::world::ExplosionInteraction::Mob,
            );
        }
        if charged {
            for victim in world.get_entities_at_box(&area) {
                let victim_entity = victim.get_entity();
                if victim_entity.entity_id == entity.entity_id
                    || already_dead.contains(&victim_entity.entity_id)
                    || !victim
                        .get_living_entity()
                        .is_some_and(|l| l.health.load() <= 0.0)
                {
                    continue;
                }
                let t = victim_entity.entity_type;
                // vanilla `charged_creeper/root` loot table: the exact entity types zombie, skeleton, wither skeleton, creeper and
                // piglin (a husk, drowned, zombie villager or zombified piglin drops nothing)
                let head = if t == &EntityType::ZOMBIE {
                    &Item::ZOMBIE_HEAD
                } else if t == &EntityType::SKELETON {
                    &Item::SKELETON_SKULL
                } else if t == &EntityType::WITHER_SKELETON {
                    &Item::WITHER_SKELETON_SKULL
                } else if t == &EntityType::CREEPER {
                    &Item::CREEPER_HEAD
                } else if t == &EntityType::PIGLIN {
                    &Item::PIGLIN_HEAD
                } else {
                    continue;
                };
                world.drop_stack(&victim_entity.block_pos.load(), ItemStack::new(1, head));
                break;
            }
        }
        self.spawn_lingering_cloud();
        entity.remove();
    }
}

impl Mob for CreeperEntity {
    fn cause_fall_damage(
        &self,
        caller: &dyn EntityBase,
        fall_distance: f64,
        damage_modifier: f32,
        damage_type: DamageType,
    ) -> bool {
        let damaged = self.mob_entity.living_entity.cause_fall_damage(
            caller,
            fall_distance,
            damage_modifier,
            damage_type,
        );
        let max_swell = self.fuse_time.load(Ordering::Relaxed) - 5;
        let swell = self.current_fuse_time.load(Ordering::Relaxed) + (fall_distance * 1.5) as i32;
        self.current_fuse_time
            .store(swell.min(max_swell), Ordering::Relaxed);
        damaged
    }

    fn mob_write_nbt(&self, nbt: &mut NbtCompound) {
        nbt.put_bool("powered", self.charged.load(Ordering::Relaxed));
        nbt.put_short("Fuse", self.fuse_time.load(Ordering::Relaxed) as i16);
        nbt.put_byte(
            "ExplosionRadius",
            self.explosion_radius.load(Ordering::Relaxed) as i8,
        );
        nbt.put_bool("ignited", self.ignited.load(Ordering::Relaxed));
    }

    fn mob_read_nbt(&self, nbt: &NbtCompound) {
        if let Some(powered) = nbt.get_bool("powered") {
            self.charged.store(powered, Ordering::Relaxed);
            self.mob_entity
                .living_entity
                .entity
                .set_synced_data(pumpkin_data::tracked_data::creeper::CHARGED, powered);
        }
        if let Some(fuse) = nbt.get_numeric_short("Fuse") {
            self.fuse_time.store(i32::from(fuse), Ordering::Relaxed);
        }
        if let Some(radius) = nbt.get_byte("ExplosionRadius") {
            self.explosion_radius
                .store(i32::from(radius), Ordering::Relaxed);
        }
        if let Some(ignited) = nbt.get_bool("ignited") {
            self.ignited.store(ignited, Ordering::Relaxed);
            if ignited {
                // Vanilla `Creeper.readAdditionalSaveData` calls `ignite()`, which syncs DATA_IS_IGNITED.
                self.mob_entity
                    .living_entity
                    .entity
                    .set_synced_data(pumpkin_data::tracked_data::creeper::IS_IGNITED, true);
            }
        }
    }

    fn get_mob_entity(&self) -> &MobEntity {
        &self.mob_entity
    }

    fn mob_metadata(&self) -> Option<crate::entity::mob::MobMetadata> {
        let mut meta = crate::entity::mob::MobMetadata::new();
        if self.is_charged() {
            meta = meta.charged(true);
        }
        if self.is_ignited() {
            meta = meta.ignited(true);
        }
        let fuse = self.fuse_speed.load(Ordering::Relaxed);
        if fuse != -1 {
            meta = meta.fuse_speed(fuse);
        }
        Some(meta)
    }

    fn mob_on_lightning_strike(
        &self,
        caller: &dyn EntityBase,
        lightning: &crate::entity::lightning::LightningBoltEntity,
    ) {
        self.charged.store(true, Ordering::Relaxed);
        self.mob_entity
            .living_entity
            .entity
            .set_synced_data(pumpkin_data::tracked_data::creeper::CHARGED, true);
        self.mob_entity
            .living_entity
            .on_lightning_strike(caller, lightning);
    }

    fn mob_tick(&self, _caller: &dyn EntityBase) {
        let entity = &self.mob_entity.living_entity.entity;
        if !entity.is_alive() {
            return;
        }

        self.last_fuse_time.store(
            self.current_fuse_time.load(Ordering::Relaxed),
            Ordering::Relaxed,
        );

        if self.ignited.load(Ordering::Relaxed) {
            self.set_fuse_speed(1);
        }

        let fuse_speed = self.fuse_speed.load(Ordering::Relaxed);
        let current = self.current_fuse_time.load(Ordering::Relaxed);

        if fuse_speed > 0 && current == 0 {
            let world = entity.world.load();
            world.play_sound_fine(
                Sound::EntityCreeperPrimed,
                SoundCategory::Hostile,
                &entity.pos.load(),
                1.0,
                0.5,
            );
            world.emit_game_event(GameEvent::PrimeFuse.name(), entity.pos.load());
        }

        let fuse_time = self.fuse_time.load(Ordering::Relaxed);
        let new_fuse = (current + fuse_speed).max(0);
        self.current_fuse_time.store(new_fuse, Ordering::Relaxed);

        if new_fuse >= fuse_time {
            self.current_fuse_time.store(fuse_time, Ordering::Relaxed);
            self.explode();
        }
    }

    fn mob_interact(&self, player: &Arc<Player>, item_stack: &mut ItemStack) -> bool {
        if !item_stack
            .item
            .has_tag(&pumpkin_data::tag::Item::MINECRAFT_CREEPER_IGNITERS)
        {
            return self
                .mob_entity
                .mob_interact(player, item_stack, self.can_be_leashed());
        }

        let entity = &self.mob_entity.living_entity.entity;
        let world = entity.world.load();
        let pos = entity.pos.load();

        let fire_charge = item_stack.item.id == Item::FIRE_CHARGE.id;
        world.play_sound_fine(
            if fire_charge {
                Sound::ItemFirechargeUse
            } else {
                Sound::ItemFlintandsteelUse
            },
            SoundCategory::Hostile,
            &pos,
            1.0,
            rand::random::<f32>() * 0.4 + 0.8,
        );

        self.ignited.store(true, Ordering::Relaxed);
        entity.set_synced_data(pumpkin_data::tracked_data::creeper::IS_IGNITED, true);

        if item_stack.is_damageable() {
            let _ = player.damage_item_stack(item_stack, 1);
        } else {
            item_stack.decrement_unless_creative(player.gamemode.load(), 1);
        }

        true
    }
}

impl CreeperEntity {
    pub fn is_charged(&self) -> bool {
        self.charged.load(Ordering::Relaxed)
    }

    pub fn set_charged(&self, charged: bool) {
        self.charged.store(charged, Ordering::Relaxed);
        let entity = &self.mob_entity.living_entity.entity;
        entity.set_synced_data(pumpkin_data::tracked_data::creeper::CHARGED, charged);
        if let Some(meta) = self.mob_metadata() {
            entity.send_bedrock_actor_data(&meta.to_bedrock_actor_data());
        }
    }

    pub fn is_ignited(&self) -> bool {
        self.ignited.load(Ordering::Relaxed)
    }

    pub fn set_ignited(&self, ignited: bool) {
        self.ignited.store(ignited, Ordering::Relaxed);
        let entity = &self.mob_entity.living_entity.entity;
        entity.set_synced_data(pumpkin_data::tracked_data::creeper::IS_IGNITED, ignited);
        if let Some(meta) = self.mob_metadata() {
            entity.send_bedrock_actor_data(&meta.to_bedrock_actor_data());
        }
    }

    pub fn get_fuse(&self) -> i32 {
        self.fuse_time.load(Ordering::Relaxed)
    }

    pub fn set_fuse(&self, fuse: i32) {
        self.fuse_time.store(fuse, Ordering::Relaxed);
    }

    pub fn get_explosion_radius(&self) -> i32 {
        self.explosion_radius.load(Ordering::Relaxed)
    }

    pub fn set_explosion_radius(&self, radius: i32) {
        self.explosion_radius.store(radius, Ordering::Relaxed);
    }
}
