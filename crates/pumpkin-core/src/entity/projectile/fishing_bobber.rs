use crate::entity::projectile::owner::ProjectileOwner;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};

use crate::entity::experience_orb::ExperienceOrbEntity;
use crate::entity::item::ItemEntity;
use crate::entity::projectile::{ProjectileHit, can_be_hit_by_projectile};
use crate::world::World;
use crate::world::loot::{LootContextParameters, LootTableHandle, generate_loot_from_handle};
use crate::{
    entity::{Entity, EntityBase, living::LivingEntity, player::Player},
    server::Server,
};
use pumpkin_data::Block;
use pumpkin_data::attributes::Attributes;
use pumpkin_data::entity::{EntityStatus, EntityType};
use pumpkin_data::fluid::Fluid;
use pumpkin_data::item::Item;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::particle::Particle;
use pumpkin_data::sound::{Sound, SoundCategory};
use pumpkin_data::tag::Taggable;
use pumpkin_protocol::bedrock::server::ActorEventID;
use pumpkin_util::math::boundingbox::BoundingBox;
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::math::vector3::Vector3;
use rand::RngExt;

pub struct FishingBobberEntity {
    pub entity: Entity,
    pub owner: ProjectileOwner,
    pub hooked_entity_id: AtomicI32,
    pub in_ground: AtomicBool,
    pub has_hit: AtomicBool,
    /// vanilla `timeUntilLured`
    pub wait_countdown: AtomicI32,
    /// vanilla `nibble`: ticks left in which a reel catches a fish
    pub bite_countdown: AtomicI32,
    /// vanilla `timeUntilHooked`
    pub time_until_hooked: AtomicI32,
    /// vanilla `fishAngle` (f32 bits)
    pub fish_angle: AtomicU32,
    /// vanilla `currentState == BOBBING`
    pub bobbing: AtomicBool,
    /// vanilla `biting` (`DATA_BITING`)
    pub biting: AtomicBool,
    /// vanilla `openWater`
    pub open_water: AtomicBool,
    pub out_of_water_time: AtomicI32,
    /// vanilla `lureSpeed`
    pub lure_speed: i32,
    /// vanilla `life`: ticks spent lying on the ground
    ground_life: AtomicI32,
}

impl FishingBobberEntity {
    const GRAVITY: f64 = 0.03;

    pub fn new(entity: Entity, owner: &Player) -> Self {
        Self::new_with_rod(entity, owner, 0)
    }

    pub fn new_with_rod(entity: Entity, owner: &Player, time_reduction: i32) -> Self {
        let mut owner_pos = owner.living_entity.entity.pos.load();
        owner_pos.y += owner.living_entity.entity.get_eye_height() - 0.1;
        entity.set_pos(owner_pos);

        Self {
            entity,
            owner: ProjectileOwner::new(Some(&owner.living_entity.entity)),
            hooked_entity_id: AtomicI32::new(0),
            in_ground: AtomicBool::new(false),
            has_hit: AtomicBool::new(false),
            wait_countdown: AtomicI32::new(0),
            bite_countdown: AtomicI32::new(0),
            time_until_hooked: AtomicI32::new(0),
            fish_angle: AtomicU32::new(0),
            bobbing: AtomicBool::new(false),
            biting: AtomicBool::new(false),
            open_water: AtomicBool::new(true),
            out_of_water_time: AtomicI32::new(0),
            lure_speed: time_reduction,
            ground_life: AtomicI32::new(0),
        }
    }

    /// Vanilla `FishingHook.shouldStopFishing` negated: the owner can still fish with this hook.
    fn can_keep_fishing(&self, player: &Player) -> bool {
        let inventory = player.inventory();
        player.get_entity().is_alive()
            && player.living_entity.health.load() > 0.0
            && !player.is_spectator()
            && (inventory.held_item().item.id == Item::FISHING_ROD.id
                || inventory.off_hand_item().item.id == Item::FISHING_ROD.id)
            && player
                .get_entity()
                .pos
                .load()
                .squared_distance_to_vec(&self.entity.pos.load())
                <= 1024.0
    }

    /// Vanilla `FishingHook.remove` (`updateOwnerInfo(null)`) and `discard`.
    fn discard(&self, owner: Option<&Player>) {
        if let Some(player) = owner {
            let _ = player.fishing_bobber.compare_exchange(
                self.entity.entity_id,
                -1,
                Ordering::Relaxed,
                Ordering::Relaxed,
            );
        }
        self.entity.remove();
    }

    fn set_biting(&self, entity: &Entity, biting: bool) {
        self.biting.store(biting, Ordering::Relaxed);
        entity.set_synced_data(
            pumpkin_data::tracked_data::fishing_bobber::DATA_BITING,
            biting,
        );
    }

    /// vanilla `FishingHook.catchingFish`
    #[expect(
        clippy::too_many_lines,
        reason = "one flat sequence that follows vanilla's source"
    )]
    fn catching_fish(&self, world: &Arc<World>, entity: &Entity, pos: &BlockPos) {
        let mut rng = rand::rng();
        let mut i = 1;
        let above = pos.up();
        if rng.random::<f32>() < 0.25 && world.is_raining_at(&above) {
            i += 1;
        }
        if rng.random::<f32>() < 0.5 && !world.can_see_sky(&above) {
            i -= 1;
        }
        let nibble = self.bite_countdown.load(Ordering::Relaxed);
        let hooked = self.time_until_hooked.load(Ordering::Relaxed);
        let lured = self.wait_countdown.load(Ordering::Relaxed);
        let pos_now = entity.pos.load();
        if nibble > 0 {
            self.bite_countdown.store(nibble - 1, Ordering::Relaxed);
            if nibble - 1 <= 0 {
                self.wait_countdown.store(0, Ordering::Relaxed);
                self.time_until_hooked.store(0, Ordering::Relaxed);
                self.set_biting(entity, false);
            }
        } else if hooked > 0 {
            let hooked = hooked - i;
            self.time_until_hooked.store(hooked, Ordering::Relaxed);
            if hooked > 0 {
                let angle = f32::from_bits(self.fish_angle.load(Ordering::Relaxed))
                    + rng.random_range(-1.0f32..1.0) * 9.188;
                self.fish_angle.store(angle.to_bits(), Ordering::Relaxed);
                let rad = angle * 0.017_453_292;
                let (sin, cos) = (rad.sin(), rad.cos());
                let x = pos_now.x + f64::from(sin * hooked as f32 * 0.1);
                let y = pos_now.y.floor() as f32 + 1.0;
                let z = pos_now.z + f64::from(cos * hooked as f32 * 0.1);
                let below = BlockPos::containing(x, f64::from(y) - 1.0, z);
                if world.get_block_state(&below).id.to_block() == &Block::WATER {
                    if rng.random::<f32>() < 0.15 {
                        world.spawn_particle(
                            Vector3::new(x, f64::from(y) - 0.1, z),
                            Vector3::new(sin, 0.1, cos),
                            0.0,
                            1,
                            Particle::Bubble,
                        );
                    }
                    let (a, b) = (sin * 0.04, cos * 0.04);
                    world.spawn_particle(
                        Vector3::new(x, f64::from(y), z),
                        Vector3::new(b, 0.01, -a),
                        1.0,
                        0,
                        Particle::Fishing,
                    );
                    world.spawn_particle(
                        Vector3::new(x, f64::from(y), z),
                        Vector3::new(-b, 0.01, a),
                        1.0,
                        0,
                        Particle::Fishing,
                    );
                }
            } else {
                world.play_sound_fine(
                    Sound::EntityFishingBobberSplash,
                    SoundCategory::Neutral,
                    &pos_now,
                    0.25,
                    1.0 + (rng.random::<f32>() - rng.random::<f32>()) * 0.4,
                );
                let y = pos_now.y + 0.5;
                world.spawn_particle(
                    Vector3::new(pos_now.x, y, pos_now.z),
                    Vector3::new(0.25, 0.0, 0.25),
                    0.2,
                    (1.0 + 0.25 * 20.0) as i32,
                    Particle::Bubble,
                );
                world.spawn_particle(
                    Vector3::new(pos_now.x, y, pos_now.z),
                    Vector3::new(0.25, 0.0, 0.25),
                    0.2,
                    (1.0 + 0.25 * 20.0) as i32,
                    Particle::Fishing,
                );
                self.bite_countdown
                    .store(rng.random_range(20..=40), Ordering::Relaxed);
                self.set_biting(entity, true);
            }
        } else if lured > 0 {
            let lured = lured - i;
            self.wait_countdown.store(lured, Ordering::Relaxed);
            let mut chance = 0.15f32;
            if lured < 20 {
                chance += (20 - lured) as f32 * 0.05;
            } else if lured < 40 {
                chance += (40 - lured) as f32 * 0.02;
            } else if lured < 60 {
                chance += (60 - lured) as f32 * 0.01;
            }
            if rng.random::<f32>() < chance {
                let angle = rng.random_range(0.0f32..360.0) * 0.017_453_292;
                let dist = rng.random_range(25.0f32..60.0);
                let x = pos_now.x + f64::from(angle.sin() * dist) * 0.1;
                let y = pos_now.y.floor() as f32 + 1.0;
                let z = pos_now.z + f64::from(angle.cos() * dist) * 0.1;
                let below = BlockPos::containing(x, f64::from(y) - 1.0, z);
                if world.get_block_state(&below).id.to_block() == &Block::WATER {
                    world.spawn_particle(
                        Vector3::new(x, f64::from(y), z),
                        Vector3::new(0.1, 0.0, 0.1),
                        0.0,
                        2 + rng.random_range(0..2),
                        Particle::Splash,
                    );
                }
            }
            if lured <= 0 {
                self.fish_angle
                    .store(rng.random_range(0.0f32..360.0).to_bits(), Ordering::Relaxed);
                self.time_until_hooked
                    .store(rng.random_range(20..=80), Ordering::Relaxed);
            }
        } else {
            let wait = rng.random_range(100..=600) - self.lure_speed;
            self.wait_countdown.store(wait, Ordering::Relaxed);
        }
    }

    /// vanilla `FishingHook.calculateOpenWater`: five layers of 5x5 around the hook, `INSIDE_WATER` layers below `ABOVE_WATER` layers
    fn calculate_open_water(world: &World, pos: &BlockPos) -> bool {
        // 0 = ABOVE_WATER, 1 = INSIDE_WATER, 2 = INVALID
        let mut prev = 2;
        for dy in -1..=2 {
            let mut layer: Option<i32> = None;
            for dx in -2..=2 {
                for dz in -2..=2 {
                    let p = BlockPos::new(pos.0.x + dx, pos.0.y + dy, pos.0.z + dz);
                    let state = world.get_block_state(&p);
                    let block = state.id.to_block();
                    let t = if state.is_air() || block == &Block::LILY_PAD {
                        0
                    } else if block == &Block::WATER
                        && world.get_fluid_and_fluid_state(&p).1.is_source
                        && state.collision_shapes.is_empty()
                    {
                        1
                    } else {
                        2
                    };
                    layer = Some(match layer {
                        None => t,
                        Some(l) if l == t => l,
                        _ => 2,
                    });
                }
            }
            match layer.unwrap_or(2) {
                2 => return false,
                0 if prev == 2 => return false,
                1 if prev == 0 => return false,
                t => prev = t,
            }
        }
        true
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one flat sequence that follows vanilla's source"
    )]
    pub fn reel_in(&self, player: &Player, rod: &ItemStack) -> i32 {
        let world = self.entity.world.load();
        let hooked_id = self.hooked_entity_id.load(Ordering::Relaxed);
        let mut dmg = 0;

        if hooked_id != 0
            && let Some(hooked) = world.get_entity_by_id(hooked_id)
        {
            let player_pos = player.get_entity().pos.load();
            let bobber_pos = self.entity.pos.load();
            // vanilla `pullEntity`: a tenth of the way to the owner, added to the motion
            hooked
                .get_entity()
                .add_velocity((player_pos - bobber_pos).multiply(0.1, 0.1, 0.1));
            // vanilla `FishingHook.retrieve`: `fishing_rod_hooked` also fires for a hooked entity (no loot); an item
            // condition is then tested against a hooked item entity
            let hooked_stack = hooked.cast_any().downcast_ref::<ItemEntity>().map(|item| {
                item.get_item_stack()
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .clone()
            });
            let item_id = hooked_stack.as_ref().map_or_else(String::new, |stack| {
                format!("minecraft:{}", stack.item.registry_key)
            });
            // vanilla `FishingRodHookedTrigger`: the `rod`, the hooked `entity` and the `item`
            let mut context =
                crate::entity::player::advancement::context::TriggerContext::complete()
                    .item("rod", rod.clone())
                    .entity("entity", hooked.clone());
            if let Some(stack) = hooked_stack {
                context = context.item("item", stack);
            }
            player.trigger_advancement_with(
                crate::entity::player::advancement::trigger::AdvancementTrigger::FishedItem {
                    item_id,
                },
                context,
            );
            world.send_entity_status(
                &self.entity,
                EntityStatus::FishingRodReelIn,
                ActorEventID::FishhookHookTime,
            );
            dmg = if hooked.get_entity().entity_type == &EntityType::ITEM {
                3
            } else {
                5
            };
        } else if self.bite_countdown.load(Ordering::Relaxed) > 0 {
            let luck = crate::enchantment::engine::fishing_luck_bonus(rod, player, 0.0)
                + player.living_entity.get_attribute_value(&Attributes::LUCK) as f32;
            let bobber_pos = self.entity.pos.load();
            let player_pos = player.get_entity().pos.load();
            let params = LootContextParameters {
                position: Some(bobber_pos),
                tool: Some(rod.clone()),
                this_entity: Some(self),
                world: Some(&world),
                luck,
                ..Default::default()
            };
            let handle = world
                .server
                .upgrade()
                .and_then(|s| {
                    s.datapack_manager
                        .get_loot_table("minecraft:gameplay/fishing")
                })
                .unwrap_or(LootTableHandle::Static(
                    &pumpkin_data::loot_table::GAMEPLAY_FISHING,
                ));
            let items = generate_loot_from_handle(&handle, 0, &params);
            let delta = player_pos - bobber_pos;
            let vy = delta.y * 0.1 + delta.length().sqrt() * 0.08;

            for item_stack in items {
                if item_stack.is_empty() {
                    continue;
                }
                if item_stack
                    .item
                    .has_tag(&pumpkin_data::tag::Item::MINECRAFT_FISHES)
                {
                    player.increment_stat(
                        pumpkin_data::statistic::StatisticCategory::Custom,
                        pumpkin_data::statistic::CustomStatistic::FishCaught as i32,
                        1,
                    );
                }
                player.trigger_advancement_with(
                    crate::entity::player::advancement::trigger::AdvancementTrigger::FishedItem {
                        item_id: format!("minecraft:{}", item_stack.item.registry_key),
                    },
                    // no hooked entity: an `entity` predicate with conditions cannot hold
                    crate::entity::player::advancement::context::TriggerContext::complete()
                        .item("rod", rod.clone())
                        .item("item", item_stack.clone())
                        .without_entity("entity"),
                );
                let item_entity = ItemEntity::new_with_velocity(
                    Entity::new(world.clone(), bobber_pos, &EntityType::ITEM),
                    item_stack,
                    Vector3::new(delta.x * 0.1, vy, delta.z * 0.1),
                    0,
                );
                world.spawn_entity(Arc::new(item_entity));
                // vanilla: one orb for every caught stack
                let xp_amount = rand::rng().random_range(1..=6);
                ExperienceOrbEntity::spawn(&world, player_pos.add_raw(0.0, 0.5, 0.5), xp_amount);
            }
            dmg = 1;
        }

        if self.in_ground.load(Ordering::Relaxed) {
            // vanilla `FishingHook.retrieve`: `if (this.onGround()) i = 2` overwrites the hooked (3/5) and catch (1) values
            dmg = 2;
        }

        dmg
    }

    #[expect(clippy::too_many_lines)]
    pub fn process_tick(&self, caller: &dyn EntityBase) {
        let entity = self.get_entity();
        let world = entity.world.load();
        self.owner.check_left_owner(entity);

        // vanilla `FishingHook.tick` runs `super.tick()` (`Entity.baseTick`) first: the generic in-water update plays
        // `entity.generic.splash` (`doWaterSplashEffect`) when the hook enters water after its first tick
        entity.update_fluid_state(caller);
        entity.first_tick.store(false, Ordering::Relaxed);

        let owner = self.owner.get_player(&world);
        let Some(owner) = owner else {
            self.discard(None);
            return;
        };
        if !self.can_keep_fishing(&owner) {
            self.discard(Some(&owner));
            return;
        }

        if self.in_ground.load(Ordering::Relaxed) {
            if self.ground_life.fetch_add(1, Ordering::Relaxed) + 1 >= 1200 {
                self.discard(Some(&owner));
            }
            return;
        }

        let hooked_id = self.hooked_entity_id.load(Ordering::Relaxed);
        if hooked_id != 0 {
            if let Some(hooked) = world.get_entity_by_id(hooked_id) {
                if hooked.get_entity().removed.load(Ordering::Relaxed) {
                    self.hooked_entity_id.store(0, Ordering::Relaxed);
                } else {
                    let mut hooked_pos = hooked.get_entity().pos.load();
                    hooked_pos.y +=
                        f64::from(hooked.get_entity().entity_dimension.load().height) * 0.8;
                    entity.set_pos(hooked_pos);
                    return;
                }
            } else {
                self.hooked_entity_id.store(0, Ordering::Relaxed);
            }
        }

        let mut velocity = entity.velocity.load();
        let start_pos = entity.pos.load();

        // vanilla `FishingHook.tick`: the fluid at the hook's block decides FLYING -> BOBBING
        let block_pos = BlockPos::containing_vec(start_pos);
        let (fluid, fluid_state) = world.get_fluid_and_fluid_state(&block_pos);
        let in_water_fluid = fluid.id == Fluid::WATER.id || fluid.id == Fluid::FLOWING_WATER.id;
        let water_f = if in_water_fluid {
            f64::from(world.get_fluid_height(&block_pos, fluid, &fluid_state))
        } else {
            0.0
        };
        let in_water = water_f > 0.0;
        let bobbing = self.bobbing.load(Ordering::Relaxed);

        if !bobbing && in_water {
            velocity = velocity.multiply(0.3, 0.2, 0.3);
            entity.velocity.store(velocity);
            self.bobbing.store(true, Ordering::Relaxed);
            return;
        }
        if bobbing {
            let mut d = start_pos.y + velocity.y - f64::from(block_pos.0.y) - water_f;
            if d.abs() < 0.01 {
                d += d.signum() * 0.1;
            }
            let r = f64::from(rand::rng().random::<f32>());
            velocity = Vector3::new(velocity.x * 0.9, velocity.y - d * r * 0.2, velocity.z * 0.9);
            if self.bite_countdown.load(Ordering::Relaxed) > 0
                || self.time_until_hooked.load(Ordering::Relaxed) > 0
            {
                let open = self.open_water.load(Ordering::Relaxed)
                    && self.out_of_water_time.load(Ordering::Relaxed) < 10
                    && Self::calculate_open_water(&world, &block_pos);
                self.open_water.store(open, Ordering::Relaxed);
            } else {
                self.open_water.store(true, Ordering::Relaxed);
            }
            let out_of_water = self.out_of_water_time.load(Ordering::Relaxed);
            if in_water {
                self.out_of_water_time
                    .store((out_of_water - 1).max(0), Ordering::Relaxed);
                if self.biting.load(Ordering::Relaxed) {
                    let mut rng = rand::rng();
                    velocity.y -=
                        0.1 * f64::from(rng.random::<f32>()) * f64::from(rng.random::<f32>());
                }
                self.catching_fish(&world, entity, &block_pos);
            } else {
                self.out_of_water_time
                    .store((out_of_water + 1).min(10), Ordering::Relaxed);
            }
        }
        if !in_water_fluid && !entity.on_ground.load(Ordering::Relaxed) {
            velocity.y -= Self::GRAVITY;
        }
        entity.velocity.store(velocity);

        let new_pos = start_pos.add(&velocity);

        // the entity search box is the swept hook box grown by the largest hit margin
        let search_box = BoundingBox::new(
            Vector3::new(
                start_pos.x.min(new_pos.x),
                start_pos.y.min(new_pos.y),
                start_pos.z.min(new_pos.z),
            ),
            Vector3::new(
                start_pos.x.max(new_pos.x),
                start_pos.y.max(new_pos.y),
                start_pos.z.max(new_pos.z),
            ),
        )
        .expand(0.3, 0.3, 0.3);

        let candidates = if bobbing {
            Vec::new()
        } else {
            let mut candidates = world.get_entities_at_box(&search_box);
            candidates.extend(
                world
                    .get_players_at_box(&search_box)
                    .into_iter()
                    .map(|player| player as Arc<dyn EntityBase>),
            );
            candidates
        };
        for cand in candidates {
            if !self.owner.can_hit(&world, cand.get_entity())
                || cand.get_entity().entity_id == entity.entity_id
            {
                continue;
            }

            // vanilla `FishingHook.canHitEntity`: whatever a projectile can hit, and item entities
            if cand.is_spectator()
                || !(can_be_hit_by_projectile(cand.as_ref())
                    || (cand.get_entity().entity_type == &EntityType::ITEM
                        && cand.get_entity().is_alive()))
            {
                continue;
            }

            // vanilla `ProjectileUtil.getHitResultOnMoveVector`: the move ray against the target box grown by `computeMargin`
            // (0 for the first two ticks, then 0.05 per tick up to 0.3), not a swept box
            let margin = super::hit_margin(entity);
            let ebb = cand
                .get_entity()
                .bounding_box
                .load()
                .expand(margin, margin, margin);
            if super::calculate_ray_intersection(&start_pos, &velocity, &ebb).is_some() {
                self.hooked_entity_id
                    .store(cand.get_entity().entity_id, Ordering::Relaxed);
                entity.set_synced_data(
                    pumpkin_data::tracked_data::fishing_bobber::HOOKED_ENTITY,
                    cand.get_entity().entity_id + 1,
                );
                return;
            }
        }

        // vanilla `FishingHook.tick`: `move(MoverType.SELF, delta)` with the real 0.25 box; the hook stops against the block
        // surface and `onGround` (a retrieve then costs 2 durability, the hook is removed after 1200 ticks) comes from that move
        entity.move_entity(caller, velocity);
        if !bobbing
            && (entity.on_ground.load(Ordering::Relaxed)
                || entity.horizontal_collision.load(Ordering::Relaxed))
        {
            self.in_ground.store(true, Ordering::Relaxed);
            entity.velocity.store(Vector3::new(0.0, 0.0, 0.0));
        } else {
            let v = entity.velocity.load();
            entity.velocity.store(v.multiply(0.92, 0.92, 0.92));
        }
    }
}

impl EntityBase for FishingBobberEntity {
    fn get_projectile_owner(&self) -> Option<&ProjectileOwner> {
        Some(&self.owner)
    }

    fn entity_bedrock_spawn_metadata(
        &self,
    ) -> Option<pumpkin_protocol::bedrock::client::set_actor_data::SyncedActorDataList> {
        let mut meta =
            pumpkin_protocol::bedrock::client::set_actor_data::SyncedActorDataList::new();
        meta.set(
            pumpkin_protocol::bedrock::client::set_actor_data::entity_data_key::OWNER,
            pumpkin_protocol::bedrock::client::set_actor_data::MetadataValue::Int64(i64::from(
                self.owner
                    .get(&self.entity.world.load())
                    .map_or(0, |owner| owner.get_entity().entity_id),
            )),
        );
        Some(meta)
    }

    fn get_entity(&self) -> &Entity {
        &self.entity
    }

    fn get_living_entity(&self) -> Option<&LivingEntity> {
        None
    }

    fn cast_any(&self) -> &dyn std::any::Any {
        self
    }
    fn on_hit(&self, _hit: ProjectileHit) {
        self.has_hit.store(true, Ordering::Relaxed);
    }

    fn tick(&self, caller: &dyn EntityBase, _server: &Server) {
        self.process_tick(caller);
    }
}
