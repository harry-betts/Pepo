use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};

use pumpkin_data::Block;
use pumpkin_data::damage::DamageType;
use pumpkin_data::entity::EntityType;
use pumpkin_data::environment_attribute::EnvironmentAttribute;
use pumpkin_data::game_event::GameEvent;
use pumpkin_data::item::Item;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::sound::{Sound, SoundCategory};
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_util::math::position::BlockPos;
use pumpkin_world::world::BlockFlags;

use crate::entity::ai::behavior::hunting::{self, Hunt};
use crate::entity::ai::target_match::TargetMatch;
use crate::entity::{
    Entity, EntityBase,
    ai::goal::{
        look_around::RandomLookAroundGoal, look_at_entity::LookAtEntityGoal,
        ranged_attack::RangedAttackGoal, wander_around::WanderAroundGoal,
    },
    item::ItemEntity,
    mob::{Mob, MobEntity, RangedAttackMob},
    player::Player,
    projectile::snowball::SnowballEntity,
};

const SNOW_GOLEM_HUNTS: &[Hunt] = &[Hunt::new(1, TargetMatch::Enemy, true)];

pub struct SnowGolemEntity {
    pub mob_entity: MobEntity,
    pub has_pumpkin: AtomicBool,
}

impl SnowGolemEntity {
    pub fn new(entity: Entity) -> Arc<Self> {
        let mob_entity = MobEntity::new(entity);
        let snow_golem = Self {
            mob_entity,
            has_pumpkin: AtomicBool::new(true),
        };
        let mob_arc = Arc::new(snow_golem);
        let mob_weak: Weak<dyn Mob> = {
            let mob_arc: Arc<dyn Mob> = mob_arc.clone();
            Arc::downgrade(&mob_arc)
        };
        let ranged_weak: Weak<dyn RangedAttackMob> = {
            let ranged_arc: Arc<dyn RangedAttackMob> = mob_arc.clone();
            Arc::downgrade(&ranged_arc)
        };

        {
            let goal_selector = &mob_arc.mob_entity.goals_selector;
            let target_selector = &mob_arc.mob_entity.target_selector;

            goal_selector.add_goal(
                1,
                Box::new(RangedAttackGoal::new(ranged_weak, 1.25, 20, 10.0)),
            );
            goal_selector.add_goal(
                5,
                Box::new(WanderAroundGoal::water_avoiding_with_probability(
                    1.0,
                    1.000_000_1E-5,
                )),
            );
            goal_selector.add_goal(
                6,
                LookAtEntityGoal::with_default(mob_weak, &EntityType::PLAYER, 6.0),
            );
            goal_selector.add_goal(6, Box::new(RandomLookAroundGoal::default()));

            hunting::apply(target_selector, &mob_arc.mob_entity, SNOW_GOLEM_HUNTS);
        };

        mob_arc
    }

    #[must_use]
    pub fn has_pumpkin(&self) -> bool {
        self.has_pumpkin.load(Ordering::Relaxed)
    }

    pub fn set_has_pumpkin(&self, has_pumpkin: bool) {
        self.has_pumpkin.store(has_pumpkin, Ordering::Relaxed);
        let entity = self.get_entity();
        let flags = if has_pumpkin { 16u8 } else { 0u8 };
        entity.set_synced_data(
            pumpkin_data::tracked_data::snow_golem::DATA_PUMPKIN_ID,
            flags as i8,
        );
    }

    /// Vanilla `SnowGolem.shear`: drops the carved pumpkin.
    pub(crate) fn shear(&self, category: SoundCategory, tool: &ItemStack) {
        let entity = self.get_entity();
        let world = entity.world.load();
        self.set_has_pumpkin(false);
        let pos = entity.pos.load();
        // Vanilla `Level.playSound(null, entity, ..)`: an entity-bound sound.
        world.play_sound_at_entity(Sound::EntitySnowGolemShear, category, entity, 1.0, 1.0);
        let drops = world
            .get_loot_table("minecraft:shearing/snow_golem")
            .map_or_else(
                || vec![ItemStack::new(1, &Item::CARVED_PUMPKIN)],
                |handle| {
                    let params = crate::world::loot::LootContextParameters {
                        world: Some(&world),
                        position: Some(pos),
                        this_entity: Some(self as &dyn EntityBase),
                        tool: Some(tool.clone()),
                        ..Default::default()
                    };
                    crate::world::loot::generate_loot_from_handle(&handle, 0, &params)
                },
            );
        for drop_stack in drops {
            let item_entity = Arc::new(ItemEntity::new(
                // Vanilla `spawnAtLocation(level, stack, getEyeHeight())`.
                Entity::new(
                    world.clone(),
                    pos + pumpkin_util::math::vector3::Vector3::new(
                        0.0,
                        f64::from(entity.entity_dimension.load().eye_height),
                        0.0,
                    ),
                    &EntityType::ITEM,
                ),
                drop_stack,
            ));
            world.spawn_entity(item_entity);
        }
    }

    pub fn throw_snowball(&self, target: &Arc<dyn EntityBase>) {
        let entity = self.get_entity();
        let world = entity.world.load_full();

        let snowball_entity = Entity::new(world.clone(), entity.pos.load(), &EntityType::SNOWBALL);
        let snowball = SnowballEntity::new_shot(snowball_entity, entity);

        let mob_pos = entity.pos.load();
        let target_entity = target.get_entity();
        let target_pos = target_entity.pos.load();

        let dx = target_pos.x - mob_pos.x;
        // Vanilla `performRangedAttack`: aims at the target's eye minus 1.1.
        let dy = (target_entity.get_eye_y() - 1.1) - snowball.get_entity().pos.load().y;
        let dz = target_pos.z - mob_pos.z;
        let horizontal_distance = dx.hypot(dz);
        let yo = horizontal_distance * 0.2;

        snowball.thrown.set_velocity(dx, dy + yo, dz, 1.6, 12.0);

        let snowball_arc: Arc<dyn EntityBase> = Arc::new(snowball);
        world.spawn_entity(snowball_arc);

        // Vanilla plays the snow golem's own shoot sound after spawning the snowball.
        self.play_entity_sound(
            Sound::EntitySnowGolemShoot,
            1.0,
            1.0 / (rand::random::<f32>() * 0.4 + 0.8),
        );
    }
}

impl Mob for SnowGolemEntity {
    fn is_sensitive_to_water(&self) -> bool {
        true
    }

    fn mob_write_nbt(&self, nbt: &mut NbtCompound) {
        nbt.put_bool("Pumpkin", self.has_pumpkin());
    }

    fn mob_read_nbt(&self, nbt: &NbtCompound) {
        if let Some(pumpkin) = nbt.get_bool("Pumpkin") {
            self.set_has_pumpkin(pumpkin);
        }
    }

    fn get_ambient_sound(&self) -> Option<pumpkin_data::sound::Sound> {
        Some(pumpkin_data::sound::Sound::EntitySnowGolemAmbient)
    }

    fn get_ambient_sound_interval(&self) -> i32 {
        120
    }

    fn get_mob_entity(&self) -> &MobEntity {
        &self.mob_entity
    }

    /// Vanilla `SnowGolem.aiStep` snow trail (any biome while `mobGriefing` is on). The melting damage from the
    /// `snow_golem_melts` environment attribute is not ported (no biome attribute lookup yet).
    fn mob_ai_step(&self) {
        let entity = self.get_entity();
        let world = entity.world.load_full();
        // Vanilla `LivingEntity.aiStep` (end): a water-sensitive mob in water or rain takes 1 drown damage.
        if entity.is_in_water_or_rain() {
            self.damage(self, 1.0, DamageType::DROWN);
        }
        // Vanilla `SnowGolem.aiStep`: the `snow_golem_melts` attribute (hot biomes / nether) burns it.
        if world.environment_attributes().get_value_bool(
            EnvironmentAttribute::GameplaySnowGolemMelts,
            &entity.block_pos.load(),
        ) {
            self.damage(self, 1.0, DamageType::ON_FIRE);
        }
        if !world.level_info.load().game_rules.mob_griefing {
            return;
        }
        let snow = Block::SNOW.default_state;
        let pos = entity.pos.load();
        for i in 0..4 {
            let x = (pos.x + f64::from((i % 2 * 2 - 1) as f32 * 0.25)).floor() as i32;
            let y = pos.y.floor() as i32;
            let z = (pos.z + f64::from((i / 2 % 2 * 2 - 1) as f32 * 0.25)).floor() as i32;
            let block_pos = BlockPos::new(x, y, z);
            if world.get_block_state(&block_pos).is_air()
                && world.block_registry.can_place_at(
                    None,
                    Some(&world),
                    world.as_ref(),
                    None,
                    &Block::SNOW,
                    snow,
                    &block_pos,
                    None,
                    None,
                )
            {
                world.set_block_state(&block_pos, snow.id, BlockFlags::NOTIFY_ALL);
                world.emit_game_event(GameEvent::BlockPlace.name(), block_pos.to_centered_f64());
            }
        }
    }

    fn mob_init_data_tracker(&self) {
        let entity = self.get_entity();
        // Vanilla default (pumpkin worn): only sent once it changes.
        entity.synched_data.define(
            pumpkin_data::tracked_data::snow_golem::DATA_PUMPKIN_ID,
            16i8,
        );
        let flags = if self.has_pumpkin() { 16u8 } else { 0u8 };
        entity.set_synced_data(
            pumpkin_data::tracked_data::snow_golem::DATA_PUMPKIN_ID,
            flags as i8,
        );
    }

    fn mob_interact(&self, player: &Arc<Player>, item_stack: &mut ItemStack) -> bool {
        if item_stack.get_item() == &Item::SHEARS && self.has_pumpkin() {
            let entity = self.get_entity();
            let world = entity.world.load();
            if let Some(server) = world.server.upgrade() {
                let mut event = crate::plugin::api::events::player::player_shear_entity::PlayerShearEntityEvent {
                    player: player.clone(),
                    entity_id: entity.entity_id,
                    hand: 0,
                    cancelled: false,
                };
                server.plugin_manager.fire_blocking(&server, &mut event);
                if event.cancelled {
                    return false;
                }
            }
            self.shear(SoundCategory::Players, item_stack);
            if player.gamemode.load() != pumpkin_util::GameMode::Creative {
                let _ = item_stack.damage_item(1);
            }
            return true;
        }
        false
    }
}

impl RangedAttackMob for SnowGolemEntity {
    fn perform_ranged_attack(&self, target: &Arc<dyn EntityBase>, _power: f32) {
        self.throw_snowball(target);
    }
}
