use crate::entity::player::Player;
use crate::entity::{Entity, EntityBase, living::LivingEntity};
use crate::world::World;
use pumpkin_data::entity::EntityType;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::sound::{Sound, SoundCategory};
use pumpkin_data::tag::Taggable;
use pumpkin_util::math::boundingbox::{BoundingBox, EntityDimensions};
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::math::vector3::Vector3;
use std::sync::Arc;

pub struct LeashKnotEntity {
    entity: Entity,
    /// vanilla `HangingEntity.checkInterval`: the support check runs on every 101st tick
    check_interval: std::sync::atomic::AtomicI32,
}

impl LeashKnotEntity {
    pub const OFFSET_Y: f64 = 0.375;

    pub const fn new(entity: Entity) -> Self {
        Self {
            entity,
            check_interval: std::sync::atomic::AtomicI32::new(0),
        }
    }

    pub fn get_or_create(world: &Arc<World>, pos: BlockPos) -> Arc<dyn EntityBase> {
        Self::get_knot(world, pos).unwrap_or_else(|| Self::create_knot(world, pos))
    }

    pub fn get_knot(world: &Arc<World>, pos: BlockPos) -> Option<Arc<dyn EntityBase>> {
        let center = Vector3::new(
            f64::from(pos.0.x) + 0.5,
            f64::from(pos.0.y) + Self::OFFSET_Y,
            f64::from(pos.0.z) + 0.5,
        );

        let search_dim = EntityDimensions {
            width: 2.0,
            height: 2.0,
            eye_height: 1.0,
        };

        let search_box = BoundingBox::new_from_pos(center.x, center.y, center.z, &search_dim);
        world
            .get_entities_at_box(&search_box)
            .into_iter()
            .find(|entity| {
                let entity = entity.get_entity();
                entity.entity_type == &EntityType::LEASH_KNOT && entity.block_pos.load() == pos
            })
    }

    pub fn create_knot(world: &Arc<World>, pos: BlockPos) -> Arc<dyn EntityBase> {
        let raw_pos = Vector3::new(
            f64::from(pos.0.x) + 0.5,
            f64::from(pos.0.y) + Self::OFFSET_Y,
            f64::from(pos.0.z) + 0.5,
        );

        let entity = Entity::new(world.clone(), raw_pos, &EntityType::LEASH_KNOT);
        let knot: Arc<dyn EntityBase> = Arc::new(Self::new(entity));
        world.spawn_entity(knot.clone());

        world.play_sound(Sound::ItemLeadTied, SoundCategory::Neutral, &raw_pos);

        knot
    }

    pub fn play_placement_sound(&self, world: &World) {
        let pos = self.entity.pos.load();
        world.play_sound(Sound::ItemLeadTied, SoundCategory::Neutral, &pos);
    }
}

use crate::server::Server;

impl EntityBase for LeashKnotEntity {
    fn get_entity(&self) -> &Entity {
        &self.entity
    }

    fn get_living_entity(&self) -> Option<&LivingEntity> {
        None
    }

    fn can_hit(&self) -> bool {
        self.entity.is_alive()
    }

    /// Vanilla `BlockAttachedEntity.hurtServer` with `LeashFenceKnotEntity.dropItem`: any hit unties the knot; the leashed
    /// mobs notice the missing holder on their own tick.
    fn damage_with_context(
        &self,
        _caller: &dyn EntityBase,
        _amount: f32,
        damage_type: pumpkin_data::damage::DamageType,
        _position: Option<Vector3<f64>>,
        _source: Option<&dyn EntityBase>,
        cause: Option<&dyn EntityBase>,
    ) -> bool {
        if self.entity.is_removed() || self.entity.is_invulnerable_to(&damage_type, cause) {
            return false;
        }
        let world = self.entity.world.load();
        world.play_sound(
            Sound::ItemLeadUntied,
            SoundCategory::Neutral,
            &self.entity.pos.load(),
        );
        self.entity.remove();
        true
    }

    /// Vanilla `LeashFenceKnotEntity.getAddEntityPacket`: the spawn position is the fence's block position (lower corner).
    fn send_java_spawn_packet(&self, client: &crate::net::java::JavaClient) {
        let mut spawn_packet = self.entity.create_spawn_packet();
        let block_pos = self.entity.block_pos.load();
        spawn_packet.position = Vector3::new(
            f64::from(block_pos.0.x),
            f64::from(block_pos.0.y),
            f64::from(block_pos.0.z),
        );
        if let Ok(data) = client.serialize_packet(&spawn_packet) {
            client.try_enqueue_packet(data);
        }
    }

    fn recalculate_hanging_position(&self) {
        let cell = self.entity.block_pos.load();
        self.entity.set_pos(Vector3::new(
            f64::from(cell.0.x) + 0.5,
            f64::from(cell.0.y) + Self::OFFSET_Y,
            f64::from(cell.0.z) + 0.5,
        ));
    }

    fn tick(&self, _caller: &dyn EntityBase, _server: &Server) {
        if self
            .check_interval
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            != 100
        {
            return;
        }
        self.check_interval
            .store(0, std::sync::atomic::Ordering::Relaxed);
        let world = self.entity.world.load();
        let block = world.get_block(&self.entity.block_pos.load());
        if !block.has_tag(&pumpkin_data::tag::Block::MINECRAFT_FENCES) {
            // the mobs leashed to this knot notice the missing holder on their own tick (`Leashable.tickLeash`) and drop the lead
            let pos = self.entity.pos.load();
            world.play_sound(Sound::ItemLeadUntied, SoundCategory::Neutral, &pos);
            self.entity.remove();
        }
    }

    fn interact(&self, player: &Arc<Player>, item_stack: &mut ItemStack) -> bool {
        if item_stack.item.id == pumpkin_data::item::Item::SHEARS.id
            && crate::item::items::shears::shear_off_all_leashes(self, player.sound_source())
        {
            let _ = player.damage_item_stack(item_stack, 1);
            return true;
        }
        let world = player.world();
        let knot_id = self.entity.entity_id;
        let player_id = player.entity_id();

        let search_dim = EntityDimensions {
            width: 32.0,
            height: 32.0,
            eye_height: 16.0,
        };
        let pos = self.entity.pos.load();
        let search_box = BoundingBox::new_from_pos(pos.x, pos.y, pos.z, &search_dim);
        let entities = world.get_entities_at_box(&search_box);

        let mut attached_mob = false;
        let mut player_leashed_mobs = Vec::new();

        for entity_base in &entities {
            let ent = entity_base.get_entity();
            if let Ok(guard) = ent.leashed_to.try_lock()
                && let Some(holder) = guard.as_ref().and_then(std::sync::Weak::upgrade)
                && holder.get_entity().entity_id == player_id
            {
                player_leashed_mobs.push(ent);
            }
        }

        if let Some(self_knot) = Self::get_knot(&world, self.entity.block_pos.load()) {
            for mob in player_leashed_mobs {
                mob.leash_to(self_knot.clone());
                attached_mob = true;
            }
        }

        let mut any_dropped = false;
        if !attached_mob {
            for entity_base in &entities {
                let ent = entity_base.get_entity();
                if let Ok(guard) = ent.leashed_to.try_lock()
                    && let Some(holder) = guard.as_ref().and_then(std::sync::Weak::upgrade)
                    && holder.get_entity().entity_id == knot_id
                {
                    ent.leash_to(player.clone() as Arc<dyn EntityBase>);
                    any_dropped = true;
                }
            }
        }

        if attached_mob || any_dropped {
            self.play_placement_sound(&world);
            true
        } else {
            false
        }
    }
    fn cast_any(&self) -> &dyn std::any::Any {
        self
    }
}
