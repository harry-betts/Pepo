use core::f32;
use std::sync::{
    Arc,
    atomic::{AtomicI32, AtomicU32, Ordering},
};

use pumpkin_data::{damage::DamageType, entity::EntityType, fluid::Fluid};
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_util::math::{
    boundingbox::BoundingBox,
    vector3::{Axis, Vector3},
};

use crate::{
    block::blocks::bubble_column::SURFACE_UPWARD_ACCELERATION,
    server::Server,
    world::{
        World,
        entity_islands::{self, AuditedReach},
    },
};

use super::{Entity, EntityBase, living::LivingEntity, player::Player, weak_slot::WeakSlot};

pub struct ExperienceOrbEntity {
    entity: Entity,
    amount: AtomicU32,
    health: AtomicI32,
    orb_age: AtomicU32,
    following_player: WeakSlot<Player>,
    /// Vanilla `count`: how many merged orbs of this value this entity stands for.
    count: AtomicI32,
}

impl ExperienceOrbEntity {
    const AIR_DRAG: f32 = 0.98;
    const DEFAULT_HEALTH: i32 = 5;

    pub fn new(entity: Entity, amount: u32) -> Self {
        entity.yaw.store(rand::random::<f32>() * 360.0);
        Self {
            entity,
            amount: AtomicU32::new(amount),
            health: AtomicI32::new(Self::DEFAULT_HEALTH),
            orb_age: AtomicU32::new(0),
            following_player: WeakSlot::new(),
            count: AtomicI32::new(1),
        }
    }

    /// Vanilla `canMerge`
    fn can_merge(&self, id: i32, value: u32) -> bool {
        !self.entity.is_removed()
            && self.entity.entity_id.wrapping_sub(id) % ORB_MERGE_DRAW_BOUND == 0
            && self.amount.load(Ordering::Relaxed) == value
    }

    /// Vanilla `tryMergeToExisting`: a new orb joins an equal one within a block of its spawn point.
    fn try_merge_to_existing(world: &World, position: Vector3<f64>, id: i32, value: u32) -> bool {
        let half = Vector3::new(0.5, 0.5, 0.5);
        let area = BoundingBox::new(position - half, position + half);
        for candidate in world.get_entities_at_box(&area) {
            if let Some(orb) = candidate.cast_any().downcast_ref::<Self>()
                && orb.can_merge(id, value)
            {
                orb.count.fetch_add(1, Ordering::Relaxed);
                orb.orb_age.store(0, Ordering::Relaxed);
                return true;
            }
        }
        false
    }

    /// Vanilla `scanForMerges`
    fn scan_for_merges(&self) {
        let world = self.entity.world.load();
        let area = self.entity.bounding_box.load().expand(0.5, 0.5, 0.5);
        for candidate in world.get_entities_at_box(&area) {
            if let Some(orb) = candidate.cast_any().downcast_ref::<Self>()
                && orb.entity.entity_id != self.entity.entity_id
                && orb.can_merge(self.entity.entity_id, self.amount.load(Ordering::Relaxed))
            {
                self.count
                    .fetch_add(orb.count.load(Ordering::Relaxed), Ordering::Relaxed);
                self.orb_age
                    .fetch_min(orb.orb_age.load(Ordering::Relaxed), Ordering::Relaxed);
                orb.entity.remove();
            }
        }
    }

    fn sync_value(&self) {
        self.entity.set_synced_data(
            pumpkin_data::tracked_data::experience_orb::DATA_VALUE,
            pumpkin_protocol::codec::var_int::VarInt(self.amount.load(Ordering::Relaxed) as i32),
        );
    }

    pub fn spawn(world: &Arc<World>, position: Vector3<f64>, amount: u32) {
        Self::spawn_with_direction(world, position, Vector3::new(0.0, 0.0, 0.0), amount);
    }

    /// Vanilla `new ExperienceOrb(level, x, y, z, value)` + `addFreshEntity`: one orb with the whole value, no
    /// size splitting and no merge draw (used by `Villager.rewardTradeXp`).
    pub fn spawn_single(world: &Arc<World>, position: Vector3<f64>, amount: u32) {
        if amount == 0 {
            return;
        }
        let orb = Arc::new(Self::new_with_direction(
            world,
            position,
            Vector3::new(0.0, 0.0, 0.0),
            amount,
        ));
        if crate::parity_trace() {
            crate::trace_line(format_args!(
                "[PARITY_TRACE orb] age={} spawn_single amount={amount} pos={position:?} vel={:?} id={}",
                world
                    .level_time
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .world_age,
                orb.entity.velocity.load(),
                orb.entity.entity_id
            ));
        }
        world.spawn_entity(orb);
    }

    fn new_with_direction(
        world: &Arc<World>,
        position: Vector3<f64>,
        direction: Vector3<f64>,
        amount: u32,
    ) -> Self {
        let entity = Entity::new(world.clone(), position, &EntityType::EXPERIENCE_ORB);
        let orb = Self::new(entity, amount);
        let mut velocity = Vector3::new(
            (rand::random::<f64>() * 0.2 - 0.1) * 2.0,
            rand::random::<f64>() * 0.2 * 2.0,
            (rand::random::<f64>() * 0.2 - 0.1) * 2.0,
        );
        if direction.length_squared() > 0.0 && direction.dot(&velocity) < 0.0 {
            velocity = velocity.multiply(-1.0, -1.0, -1.0);
        }
        let size = orb.entity.bounding_box.load().get_average_side_length();
        let offset = direction.normalize() * (size * 0.5);
        orb.entity.set_pos(position.add(&offset));
        orb.entity.set_velocity(velocity);
        if !world.is_space_empty(orb.entity.bounding_box.load()) {
            orb.unstuck_if_possible(size);
        }
        orb
    }

    fn unstuck_if_possible(&self, max_distance: f64) {
        let bounding_box = self.entity.bounding_box.load();
        let size = bounding_box.max - bounding_box.min;
        let center = (bounding_box.min + bounding_box.max) * 0.5;
        let half_distance = Vector3::new(max_distance, max_distance, max_distance) * 0.5;
        let allowed_centers = BoundingBox {
            min: center - half_distance,
            max: center + half_distance,
        };
        let world = self.entity.world.load();
        let (mut collisions, _) =
            world.get_block_collisions(allowed_centers.expand(size.x, size.y, size.z), self);
        {
            let border = world
                .worldborder
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let half = border.size * 0.5;
            let epsilon = f64::from(1.0e-5f32);
            collisions.retain(|shape| {
                shape.min.x >= border.center_x - half
                    && shape.max.x - epsilon < border.center_x + half
                    && shape.min.z >= border.center_z - half
                    && shape.max.z - epsilon < border.center_z + half
            });
        };
        let expanded_collisions = collisions
            .into_iter()
            .map(|shape| shape.expand(size.x * 0.5, size.y * 0.5, size.z * 0.5));
        if let Some(position) = closest_free_center(allowed_centers, center, expanded_collisions) {
            self.entity
                .set_pos(position.add_raw(0.0, -size.y * 0.5, 0.0));
        }
    }

    pub fn spawn_with_direction(
        world: &Arc<World>,
        position: Vector3<f64>,
        direction: Vector3<f64>,
        amount: u32,
    ) {
        let mut amount = amount;
        while amount > 0 {
            let i = Self::round_to_orb_size(amount);
            amount -= i;
            // vanilla `tryMergeToExisting` draws `level.random.nextInt(40)` for every orb chunk
            let id = world.random_int(ORB_MERGE_DRAW_BOUND);
            if Self::try_merge_to_existing(world, position, id, i) {
                continue;
            }
            let orb = Arc::new(Self::new_with_direction(world, position, direction, i));
            world.spawn_entity(orb);
        }
    }

    /// Vanilla `ExperienceOrb.followNearbyPlayer`
    /// accelerate towards a player within 8 blocks.
    fn follow_nearby_player(&self) {
        let entity = &self.entity;
        let pos = entity.pos.load();
        let lost = self.following_player.get().is_none_or(|player| {
            player.get_entity().is_removed()
                || player.is_spectator()
                || player.get_entity().pos.load().squared_distance_to_vec(&pos) > 64.0
        });
        if lost {
            let nearest = entity.world.load().get_nearest_player(pos, 8.0, |player| {
                !player.is_spectator() && !player.living_entity.is_dead_or_dying()
            });
            match nearest {
                Some(player) => self.following_player.set(&player),
                None => self.following_player.clear(),
            }
        }
        let Some(player) = self.following_player.get() else {
            return;
        };

        let target = player.get_entity();
        let target_pos = target
            .pos
            .load()
            .add_raw(0.0, target.get_eye_height() / 2.0, 0.0);
        let delta = target_pos.sub(&pos);
        let power = 1.0 - delta.length() / 8.0;
        entity
            .velocity
            .store(entity.velocity.load() + delta.normalize() * (power * power * 0.1));
        entity.velocity_dirty.store(true, Ordering::SeqCst);
    }

    /// The `Level.random` draws `ExperienceOrb.award` makes for `amount` points (one `nextInt(40)` per orb chunk), for
    /// the parity probes; `spawn_with_direction` makes the same draws on the world stream.
    pub fn award_level_draws(mut amount: u32, mut next_int: impl FnMut(i32) -> i32) {
        while amount > 0 {
            amount -= Self::round_to_orb_size(amount);
            next_int(ORB_MERGE_DRAW_BOUND);
        }
    }

    const fn round_to_orb_size(value: u32) -> u32 {
        if value >= 2477 {
            2477
        } else if value >= 1237 {
            1237
        } else if value >= 617 {
            617
        } else if value >= 307 {
            307
        } else if value >= 149 {
            149
        } else if value >= 73 {
            73
        } else if value >= 37 {
            37
        } else if value >= 17 {
            17
        } else if value >= 7 {
            7
        } else if value >= 3 {
            3
        } else {
            1
        }
    }
}

const ORB_MERGE_DRAW_BOUND: i32 = 40;

fn closest_free_center(
    allowed_centers: BoundingBox,
    center: Vector3<f64>,
    collisions: impl Iterator<Item = BoundingBox>,
) -> Option<Vector3<f64>> {
    // Subtract expanded collision boxes, matching vanilla's ONLY_FIRST shape operation.
    let mut free_boxes = vec![allowed_centers];
    for collision in collisions {
        let mut remaining = Vec::new();
        for mut free in free_boxes {
            if !free.intersects(&collision) {
                remaining.push(free);
                continue;
            }
            for axis in [Axis::X, Axis::Y, Axis::Z] {
                if free.min.get_axis(axis) < collision.min.get_axis(axis) {
                    let mut piece = free;
                    piece.max.set_axis(axis, collision.min.get_axis(axis));
                    remaining.push(piece);
                    free.min.set_axis(axis, collision.min.get_axis(axis));
                }
                if free.max.get_axis(axis) > collision.max.get_axis(axis) {
                    let mut piece = free;
                    piece.min.set_axis(axis, collision.max.get_axis(axis));
                    remaining.push(piece);
                    free.max.set_axis(axis, collision.max.get_axis(axis));
                }
            }
        }
        free_boxes = remaining;
    }
    free_boxes
        .into_iter()
        .map(|free| {
            Vector3::new(
                center.x.clamp(free.min.x, free.max.x),
                center.y.clamp(free.min.y, free.max.y),
                center.z.clamp(free.min.z, free.max.z),
            )
        })
        .min_by(|a, b| {
            a.squared_distance_to_vec(&center)
                .total_cmp(&b.squared_distance_to_vec(&center))
        })
}

impl EntityBase for ExperienceOrbEntity {
    /// Vanilla `ExperienceOrb.doWaterSplashEffect` does nothing.
    fn do_water_splash_effect(&self, _caller: &dyn EntityBase) {}

    fn audited_reach(&self) -> Option<AuditedReach> {
        let entity = &self.entity;
        let world = entity.world.load();
        let fluid_push = super::max_fluid_push_speed(world.dimension.fast_lava);
        let velocity = entity.velocity.load();
        let mut reach = AuditedReach {
            bounding_box: entity.bounding_box.load(),
            motion: (
                velocity.x.hypot(velocity.z) + fluid_push,
                velocity.y.abs() + self.get_gravity() + SURFACE_UPWARD_ACCELERATION + fluid_push,
            ),
            // `scan_for_merges`
            entities: 0.5,
            players: 0.0,
            block_reads: 1.0,
            route: None,
            changes_blocks: false,
            global: false,
            links: entity_islands::links_of(self),
        };
        reach.scan_contact_blocks(&world);
        Some(reach)
    }

    fn write_custom_nbt(&self, nbt: &mut NbtCompound) {
        nbt.put_short("Health", self.health.load(Ordering::Relaxed) as i16);
        nbt.put_short("Age", self.orb_age.load(Ordering::Relaxed) as i16);
        nbt.put_short("Value", self.amount.load(Ordering::Relaxed) as i16);
        nbt.put_int("Count", self.count.load(Ordering::Relaxed));
    }

    fn read_custom_nbt(&self, nbt: &NbtCompound) {
        self.health.store(
            nbt.get_short("Health")
                .map_or(Self::DEFAULT_HEALTH, i32::from),
            Ordering::Relaxed,
        );
        // Vanilla `ExperienceOrb.readAdditionalSaveData` also reads `Age` and `Value`.
        if let Some(age) = nbt.get_short("Age") {
            self.orb_age.store(age.max(0) as u32, Ordering::Relaxed);
        }
        if let Some(value) = nbt.get_short("Value") {
            self.amount.store(value.max(0) as u32, Ordering::Relaxed);
            self.sync_value();
        }
        self.count.store(
            nbt.get_int("Count").filter(|count| *count > 0).unwrap_or(1),
            Ordering::Relaxed,
        );
    }

    /// Vanilla `ExperienceOrb.DATA_VALUE` (`setValue`): the client draws the orb icon from the synced value.
    fn init_data_tracker(&self) {
        self.sync_value();
    }

    fn tick(&self, caller: &dyn EntityBase, server: &Server) {
        let entity = &self.entity;
        entity.tick(caller, server);
        let bounding_box = entity.bounding_box.load();

        let original_velo = entity.velocity.load();

        let mut velo = original_velo;

        let no_physics = !self
            .entity
            .world
            .load()
            .is_space_empty(bounding_box.expand(-1.0e-7, -1.0e-7, -1.0e-7));
        self.entity.no_physics.store(no_physics, Ordering::Relaxed);
        // Vanilla `ExperienceOrb.tick`: an orb whose eye is in water floats (float constants), otherwise it falls.
        if entity.is_submerged_in_water() {
            velo.x *= f64::from(0.99f32);
            velo.y = (velo.y + f64::from(5.0e-4f32)).min(f64::from(0.06f32));
            velo.z *= f64::from(0.99f32);
        } else if !no_physics && !entity.has_no_gravity() {
            velo.y -= self.get_gravity();
        }

        // Vanilla `ExperienceOrb.tick`: an orb in lava hops about
        let (fluid, fluid_state) = entity
            .world
            .load()
            .get_fluid_and_fluid_state(&entity.block_pos.load());
        if !fluid_state.is_empty && fluid.matches_type(&Fluid::LAVA) {
            let spread = || f64::from((rand::random::<f32>() - rand::random::<f32>()) * 0.2);
            velo = Vector3::new(spread(), f64::from(0.2f32), spread());
        }

        entity.velocity.store(velo);
        if entity.tick_count.load(Ordering::Relaxed) % 20 == 1 {
            self.scan_for_merges();
        }
        self.follow_nearby_player();
        let velo = entity.velocity.load();

        entity.move_entity(caller, velo);

        entity.tick_block_collisions(caller);

        let on_ground = entity.on_ground.load(Ordering::Relaxed);
        let mut friction = Self::AIR_DRAG;
        if on_ground {
            let pos = entity.get_pos_with_y_offset(f64::from(0.999_999f32)).0;
            let block = entity.world.load().get_block(&pos);
            friction *= block.slipperiness;
        }
        let mut velocity = entity.velocity.load() * f64::from(friction);
        if on_ground && velo.y < -self.get_gravity() {
            velocity.y = -velo.y * 0.4;
        }
        entity.velocity.store(velocity);

        // Vanilla `if (++this.age >= 6000) discard()`
        let age = self.orb_age.fetch_add(1, Ordering::Relaxed) + 1;
        if age >= 6000 {
            entity.remove();
        }
    }

    fn get_entity(&self) -> &Entity {
        &self.entity
    }

    fn receives_player_touch(&self) -> bool {
        true
    }

    fn damage_with_context(
        &self,
        _caller: &dyn EntityBase,
        amount: f32,
        damage_type: DamageType,
        _position: Option<Vector3<f64>>,
        _source: Option<&dyn EntityBase>,
        cause: Option<&dyn EntityBase>,
    ) -> bool {
        if self.entity.is_invulnerable_to(&damage_type, cause) {
            return false;
        }

        let mut event = crate::plugin::api::events::entity::entity_damage::EntityDamageEvent::new(
            self.entity.entity_id,
            damage_type,
            amount,
        );
        if let Some(server) = self.entity.world.load().server.upgrade() {
            server.plugin_manager.fire_blocking(&server, &mut event);
        }
        if event.cancelled {
            return false;
        }
        if !event.damage.is_finite() || event.damage <= 0.0 {
            return false;
        }

        self.entity.velocity_dirty.store(true, Ordering::Relaxed);
        let mut health = self.health.load(Ordering::Relaxed);
        loop {
            let remaining = (health as f32 - event.damage) as i32;
            match self.health.compare_exchange_weak(
                health,
                remaining,
                Ordering::AcqRel,
                Ordering::Relaxed,
            ) {
                Ok(_) => {
                    if remaining <= 0 {
                        self.entity.remove();
                    }
                    return true;
                }
                Err(current) => health = current,
            }
        }
    }

    fn on_player_collision(&self, player: &Arc<Player>) {
        if crate::parity_trace() {
            crate::trace_line(format_args!(
                "[PARITY_TRACE orb] age={} touch id={} pos={:?} player={:?} delay={:?}",
                self.entity
                    .world
                    .load()
                    .level_time
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .world_age,
                self.entity.entity_id,
                self.entity.pos.load(),
                player.living_entity.entity.pos.load(),
                player.experience_pick_up_delay.try_lock().map(|d| *d).ok()
            ));
        }
        let can_pickup = if let Ok(mut delay) = player.experience_pick_up_delay.try_lock()
            && *delay == 0
        {
            *delay = 2;
            true
        } else {
            false
        };
        if can_pickup {
            player.living_entity.pickup(&self.entity, 1);
            if self.count.fetch_sub(1, Ordering::Relaxed) <= 1 {
                self.entity.remove();
            }
            let amount = self.amount.load(Ordering::Relaxed) as i32;
            let remaining = player.apply_mending_from_xp(amount);
            if remaining > 0 {
                player.add_experience_points(remaining);
            }
        }
    }

    fn get_living_entity(&self) -> Option<&LivingEntity> {
        None
    }
    fn get_gravity(&self) -> f64 {
        0.03
    }

    fn cast_any(&self) -> &dyn std::any::Any {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unstuck_selects_nearest_free_center_and_leaves_enclosed_orbs_in_place() {
        let allowed = BoundingBox {
            min: Vector3::new(0.0, 0.0, 0.0),
            max: Vector3::new(1.0, 1.0, 1.0),
        };
        let center = Vector3::new(0.5, 0.5, 0.5);
        let wall = BoundingBox {
            min: Vector3::new(-1.0, -1.0, -1.0),
            max: Vector3::new(0.75, 2.0, 2.0),
        };
        let floor = BoundingBox {
            min: Vector3::new(-1.0, -1.0, -1.0),
            max: Vector3::new(2.0, 0.625, 2.0),
        };
        assert_eq!(
            closest_free_center(allowed, center, [wall, floor].into_iter()),
            Some(Vector3::new(0.75, 0.625, 0.5))
        );
        assert_eq!(
            closest_free_center(allowed, center, [allowed].into_iter()),
            None
        );
    }
}
