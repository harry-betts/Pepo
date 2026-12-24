use crate::entity::projectile::owner::ProjectileOwner;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, RwLock};

use crate::{
    entity::{Entity, EntityBase, projectile::ThrownItemEntity},
    server::Server,
};
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::{Block, BlockId};
use pumpkin_protocol::java::client::play::CWorldEvent;
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::math::vector3::Vector3;
use pumpkin_world::world::BlockFlags;

const GRAVITY: f64 = 0.05;

pub struct SplashPotionEntity {
    pub thrown: ThrownItemEntity,
    pub item_stack: RwLock<ItemStack>,
}

impl SplashPotionEntity {
    pub fn new(entity: Entity) -> Self {
        // vanilla constructs the entity with zero motion (a summoned one only falls)
        let thrown = ThrownItemEntity {
            entity,
            owner: ProjectileOwner::none(),
            collides_with_projectiles: false,
            has_hit: AtomicBool::new(false),
            gravity: GRAVITY,
        };

        Self {
            thrown,
            item_stack: RwLock::new(ItemStack::new(1, &pumpkin_data::item::Item::SPLASH_POTION)),
        }
    }

    pub fn new_shot(entity: Entity, shooter: &Entity) -> Self {
        let thrown = ThrownItemEntity::new(entity, shooter, GRAVITY);
        thrown.entity.set_velocity(Vector3::new(0.0, 0.1, 0.0));
        Self {
            thrown,
            item_stack: RwLock::new(ItemStack::new(1, &pumpkin_data::item::Item::SPLASH_POTION)),
        }
    }

    pub fn set_item_stack(&self, item_stack: ItemStack) {
        let mut write = self
            .item_stack
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *write = item_stack;
    }

    pub fn hurts_water_sensitive_entities(&self) -> bool {
        let stack = self
            .item_stack
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(potion) = stack
            .get_data_component::<pumpkin_data::data_component_impl::PotionContentsImpl>()
            .and_then(|contents| contents.potion_id)
            .and_then(|id| u8::try_from(id).ok())
            .and_then(pumpkin_data::potion::Potion::from_id)
        else {
            return false;
        };
        let tag = pumpkin_data::tag::Potion::MINECRAFT_HURTS_WATER_SENSITIVE_ENTITIES;
        tag.names().contains(&potion.name) || tag.contains(u16::from(potion.id))
    }
}

fn is_water_potion(stack: &ItemStack) -> bool {
    stack
        .get_data_component::<pumpkin_data::data_component_impl::PotionContentsImpl>()
        .and_then(|pc| pc.potion_id)
        == Some(pumpkin_data::potion::Potion::WATER.id as i32)
}

/// Extinguishes fire (including soul fire) at the hit position and its four horizontal neighbors.
fn extinguish_fire(world: &Arc<crate::world::World>, hit_pos: Vector3<f64>) {
    let air_state_id = Block::AIR.default_state.id;

    let neighbors = [
        hit_pos,
        Vector3::new(hit_pos.x + 1.0, hit_pos.y, hit_pos.z),
        Vector3::new(hit_pos.x - 1.0, hit_pos.y, hit_pos.z),
        Vector3::new(hit_pos.x, hit_pos.y, hit_pos.z + 1.0),
        Vector3::new(hit_pos.x, hit_pos.y, hit_pos.z - 1.0),
    ];

    for p in neighbors {
        let pos = BlockPos(Vector3::new(
            p.x.floor() as i32,
            p.y.floor() as i32,
            p.z.floor() as i32,
        ));
        let state_id = world.get_block_state_id(&pos);
        let raw_block_id = state_id.to_block_id();
        if raw_block_id == BlockId::FIRE || raw_block_id == BlockId::SOUL_FIRE {
            world.set_block_state(&pos, air_state_id, BlockFlags::NOTIFY_ALL);
        }
    }
}

pub(crate) fn extinguish_fire_if_water_potion(
    world: &Arc<crate::world::World>,
    hit_pos: Vector3<f64>,
    stack: &ItemStack,
) {
    if is_water_potion(stack) {
        extinguish_fire(world, hit_pos);
    }
}

impl EntityBase for SplashPotionEntity {
    fn get_projectile_owner(&self) -> Option<&ProjectileOwner> {
        Some(&self.thrown.owner)
    }

    /// Vanilla `ThrowableItemProjectile.addAdditionalSaveData`: the thrown stack is saved under `Item`.
    fn write_custom_nbt(&self, nbt: &mut pumpkin_nbt::compound::NbtCompound) {
        let mut item = pumpkin_nbt::compound::NbtCompound::new();
        self.item_stack
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .copy_with_count(1)
            .write_item_stack(&mut item);
        nbt.put_compound("Item", item);
    }

    fn read_custom_nbt(&self, nbt: &pumpkin_nbt::compound::NbtCompound) {
        if let Some(item) = nbt
            .get_compound("Item")
            .and_then(ItemStack::read_item_stack)
        {
            self.set_item_stack(item.copy_with_count(1));
        }
    }

    fn init_data_tracker(&self) {
        let entity = self.get_entity();
        let stack = self
            .item_stack
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);

        // Sync the item stack
        entity.set_synced_data(
            pumpkin_data::tracked_data::splash_potion::ITEM_STACK,
            pumpkin_protocol::codec::item_stack_seralizer::ItemStackSerializer::from(stack.clone()),
        );
    }

    fn tick(&self, caller: &dyn EntityBase, _server: &Server) {
        // vanilla `Entity.baseTick` counts the portal cooldown down for every entity
        self.get_entity().tick_portal_cooldown();
        self.thrown.process_tick(caller);
    }

    fn get_entity(&self) -> &Entity {
        self.thrown.get_entity()
    }

    fn get_living_entity(&self) -> Option<&crate::entity::living::LivingEntity> {
        None
    }
    fn cast_any(&self) -> &dyn std::any::Any {
        self
    }

    #[allow(clippy::too_many_lines)]
    fn on_hit(&self, hit: crate::entity::projectile::ProjectileHit) {
        let world = self.get_entity().world.load();
        let hit_pos = hit.hit_pos();

        // Extinguish fire if it's a water potion
        let stack = self
            .item_stack
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        extinguish_fire_if_water_potion(&world, hit_pos, &stack);

        // vanilla `AbstractThrownPotion.onHit` sends the level event only, no entity event 3

        let effects = crate::item::potion::PotionContents::read_potion_effects(&stack);

        // Calculate color: custom_color if present, else blend of effects, else default water color
        let mut color = 0x385dc6; // default water-like color
        if let Some(pc) =
            stack.get_data_component::<pumpkin_data::data_component_impl::PotionContentsImpl>()
        {
            if let Some(c) = pc.custom_color {
                color = c;
            } else if !effects.is_empty() {
                let mut r_sum = 0.0;
                let mut g_sum = 0.0;
                let mut b_sum = 0.0;
                let count = effects.len() as f32;
                for (eff, _, _, _, _, _) in &effects {
                    let c = eff.color;
                    r_sum += ((c >> 16) & 0xFF) as f32;
                    g_sum += ((c >> 8) & 0xFF) as f32;
                    b_sum += (c & 0xFF) as f32;
                }
                let r = (r_sum / count) as i32;
                let g = (g_sum / count) as i32;
                let b = (b_sum / count) as i32;
                color = (r << 16) | (g << 8) | b;
            }
        } else if !effects.is_empty() {
            let mut r_sum = 0.0;
            let mut g_sum = 0.0;
            let mut b_sum = 0.0;
            let count = effects.len() as f32;
            for (eff, _, _, _, _, _) in &effects {
                let c = eff.color;
                r_sum += ((c >> 16) & 0xFF) as f32;
                g_sum += ((c >> 8) & 0xFF) as f32;
                b_sum += (c & 0xFF) as f32;
            }
            let r = (r_sum / count) as i32;
            let g = (g_sum / count) as i32;
            let b = (b_sum / count) as i32;
            color = (r << 16) | (g << 8) | b;
        }

        // Play splash particles
        // vanilla `AbstractThrownPotion.onHit`: the instant event pair (2007 / 1054) needs a named potion with instant effects
        let has_instant = stack
            .get_data_component::<pumpkin_data::data_component_impl::PotionContentsImpl>()
            .is_some_and(|pc| pc.potion_id.is_some())
            && effects.iter().any(|(e, _, _, _, _, _)| {
                e.id == pumpkin_data::effect::StatusEffect::INSTANT_DAMAGE.id
                    || e.id == pumpkin_data::effect::StatusEffect::INSTANT_HEALTH.id
            });
        let event_id = if has_instant { 2007 } else { 2002 };

        // Convert hit_pos to BlockPos
        let block_pos = BlockPos(Vector3::new(
            hit_pos.x.floor() as i32,
            hit_pos.y.floor() as i32,
            hit_pos.z.floor() as i32,
        ));
        world.broadcast_level_event(
            block_pos,
            // Vanilla `PotionContents.getColor` is opaque ARGB
            &CWorldEvent::new(event_id, block_pos, color | 0xFF00_0000u32 as i32, false),
        );
        // Vanilla `AbstractThrownPotion.onHit`: the glass-break sound event unless silent
        if !self
            .get_entity()
            .silent
            .load(std::sync::atomic::Ordering::Relaxed)
        {
            world.sync_world_event(
                if has_instant {
                    pumpkin_data::world::WorldEvent::SoundInstantPotionSplash
                } else {
                    pumpkin_data::world::WorldEvent::SoundSpellPotionSplash
                },
                block_pos,
                0,
            );
        }

        if self.hurts_water_sensitive_entities() {
            let owner = self.thrown.owner.get(&world);
            let potion_pos = self.get_entity().pos.load();
            let search_box = self.get_entity().bounding_box.load().expand(4.0, 2.0, 4.0);
            for entity in world.get_all_at_box(&search_box) {
                if entity.get_living_entity().is_some()
                    && entity.is_sensitive_to_water()
                    && entity
                        .get_entity()
                        .pos
                        .load()
                        .squared_distance_to_vec(&potion_pos)
                        < 16.0
                {
                    entity.damage_with_context(
                        entity.as_ref(),
                        1.0,
                        pumpkin_data::damage::DamageType::INDIRECT_MAGIC,
                        None,
                        Some(self),
                        owner.as_deref(),
                    );
                }
            }
        }

        // If no effects, just splash (like water bottles)
        if effects.is_empty() {
            return;
        }

        // Vanilla `ThrownSplashPotion.onHitAsPotion`: the potion's box moved to the hit location (inflated by 4/2/4)
        // finds the living entities; the scale is `1 - sqrt(distSq) / 4` where `distSq` is the squared distance between
        // the target's box (inflated by `ProjectileUtil.computeMargin`) and the potion's box.
        let entity = self.get_entity();
        let moved = entity
            .bounding_box
            .load()
            .shift(hit_pos - entity.pos.load());
        let aabb = moved.expand(4.0, 2.0, 4.0);
        let margin = f64::from(
            0.3f32
                .min(
                    (entity.tick_count.load(std::sync::atomic::Ordering::Relaxed) - 2) as f32
                        / 20.0,
                )
                .max(0.0),
        );

        // Gather entity and player candidates
        let mut candidates = world.get_entities_at_box(&aabb);
        let players = world.get_players_at_box(&aabb);
        for p in players {
            candidates.push(p as Arc<dyn EntityBase>);
        }

        let mut affected: Vec<(Arc<dyn EntityBase>, f32)> = Vec::new();
        for cand in candidates {
            if cand.get_living_entity().is_some() {
                let target = cand
                    .get_entity()
                    .bounding_box
                    .load()
                    .expand(margin, margin, margin);
                let dx = (target.min.x - moved.max.x)
                    .max(moved.min.x - target.max.x)
                    .max(0.0);
                let dy = (target.min.y - moved.max.y)
                    .max(moved.min.y - target.max.y)
                    .max(0.0);
                let dz = (target.min.z - moved.max.z)
                    .max(moved.min.z - target.max.z)
                    .max(0.0);
                let dist_sq = dx * dx + dy * dy + dz * dz;
                if dist_sq < 16.0 {
                    let scale = (1.0 - dist_sq.sqrt() / 4.0) as f32;
                    affected.push((cand, scale));
                }
            }
        }

        let affected_ids: Vec<i32> = affected
            .iter()
            .map(|(c, _)| c.get_entity().entity_id)
            .collect();
        if let Some(server) = world.server.upgrade() {
            let mut event =
                crate::plugin::api::events::entity::potion_splash::PotionSplashEvent::new(
                    self.get_entity().entity_id,
                    block_pos,
                    stack.item.registry_key.to_string(),
                    affected_ids,
                );
            server.plugin_manager.fire_blocking(&server, &mut event);
            if event.cancelled {
                return;
            }
            affected.retain(|(c, _)| event.affected_entities.contains(&c.get_entity().entity_id));
        }

        let owner = self.thrown.owner.get(&world);
        for (cand, scale) in affected {
            if let Some(living) = cand.get_living_entity() {
                crate::item::potion::PotionContents::apply_effects_to(
                    living,
                    effects.clone(),
                    scale,
                    crate::item::potion::PotionApplicationSource::Normal,
                    Some(crate::entity::living::EffectSource {
                        direct: self,
                        owner: owner.as_deref(),
                    }),
                );
            }
        }
    }
}
