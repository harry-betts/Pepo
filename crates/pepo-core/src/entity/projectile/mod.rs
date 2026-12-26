use super::{Entity, EntityBase, living::LivingEntity};
use crate::world::World;
use pepo_data::BlockDirection;
use pepo_data::entity::EntityType;
use pepo_protocol::java::client::play::CEntityVelocity;
use pepo_util::math::boundingbox::BoundingBox;
use pepo_util::math::{position::BlockPos, vector3::Vector3};
use std::{
    sync::Arc,
    sync::atomic::{AtomicBool, Ordering},
};
pub mod arrow;
pub mod dragon_fireball;
pub mod egg;
pub mod ender_pearl;
pub mod evoker_fangs;
pub mod experience_bottle;
pub mod eye_of_ender;
pub mod fireball;
pub mod firework_rocket;
pub mod fishing_bobber;
pub mod ice_ball;
pub mod lingering_potion;
pub mod llama_spit;
pub mod owner;
pub mod shulker_bullet;
pub mod small_fireball;
pub mod snowball;
pub mod splash_potion;
pub mod trident;
pub mod wind_charge;
pub mod wither_skull;

use pepo_data::item_stack::ItemStack;

#[must_use]
/// Vanilla `Projectile.lerpRotation`: 20 percent of the way to `new`, taking the short way round.
pub fn lerp_rotation(old: f32, new: f32) -> f32 {
    lerp_rotation_by(0.2, old, new)
}

fn lerp_rotation_by(factor: f32, mut old: f32, new: f32) -> f32 {
    while new - old < -180.0 {
        old -= 360.0;
    }
    while new - old >= 180.0 {
        old += 360.0;
    }
    old + factor * (new - old)
}

/// Vanilla `ProjectileUtil.rotateTowardsMovement`, the rotation of the hurting projectiles and the shulker bullet.
pub fn rotate_towards_movement(entity: &Entity, delta: Vector3<f64>, factor: f32) {
    if delta.length_squared() == 0.0 {
        return;
    }
    let yaw = (pepo_util::math::atan2(delta.z, delta.x) * 57.295_776_367_187_5) as f32 + 90.0;
    let pitch = (pepo_util::math::atan2(delta.horizontal_length(), delta.y) * 57.295_776_367_187_5)
        as f32
        - 90.0;
    entity.set_rotation(
        lerp_rotation_by(factor, entity.yaw.load(), yaw),
        lerp_rotation_by(factor, entity.pitch.load(), pitch),
    );
}

/// Vanilla `Projectile.updateRotation` / the rotation part of `AbstractArrow.tick`: turn 20 percent towards the
/// direction of `delta` (yaw from x/z, pitch from y over the horizontal length).
pub fn update_rotation_towards_motion(entity: &Entity, delta: Vector3<f64>) {
    let pitch = lerp_rotation(
        entity.pitch.load(),
        (pepo_util::math::atan2(delta.y, delta.horizontal_length()) * 57.295_776_367_187_5) as f32,
    );
    let yaw = lerp_rotation(
        entity.yaw.load(),
        (pepo_util::math::atan2(delta.x, delta.z) * 57.295_776_367_187_5) as f32,
    );
    entity.set_rotation(yaw, pitch);
}

/// Vanilla `ThrowableItemProjectile` / `Fireball` `addAdditionalSaveData`: the shown stack under `Item`.
pub fn write_item_key(
    nbt: &mut pepo_nbt::compound::NbtCompound,
    stack: &pepo_data::item_stack::ItemStack,
) {
    let mut item = pepo_nbt::compound::NbtCompound::new();
    stack.copy_with_count(1).write_item_stack(&mut item);
    nbt.put_compound("Item", item);
}

/// Vanilla `AbstractHurtingProjectile` subclasses.
fn is_hurting_projectile(entity_type: &EntityType) -> bool {
    [
        &EntityType::FIREBALL,
        &EntityType::SMALL_FIREBALL,
        &EntityType::DRAGON_FIREBALL,
        &EntityType::WITHER_SKULL,
        &EntityType::WIND_CHARGE,
        &EntityType::BREEZE_WIND_CHARGE,
    ]
    .contains(&entity_type)
}

#[must_use]
pub fn is_projectile(entity_type: &EntityType) -> bool {
    *entity_type == EntityType::ARROW
        || *entity_type == EntityType::TRIDENT
        || *entity_type == EntityType::EGG
        || *entity_type == EntityType::EXPERIENCE_BOTTLE
        || *entity_type == EntityType::SNOWBALL
        || *entity_type == EntityType::FIREWORK_ROCKET
        || *entity_type == EntityType::WIND_CHARGE
        || *entity_type == EntityType::SPLASH_POTION
        || *entity_type == EntityType::LINGERING_POTION
        || *entity_type == EntityType::ENDER_PEARL
        || *entity_type == EntityType::SHULKER_BULLET
        || *entity_type == EntityType::FIREBALL
        || *entity_type == EntityType::SMALL_FIREBALL
        || *entity_type == EntityType::DRAGON_FIREBALL
        || *entity_type == EntityType::FISHING_BOBBER
        || *entity_type == EntityType::WITHER_SKULL
        || *entity_type == EntityType::LLAMA_SPIT
        || *entity_type == EntityType::SPECTRAL_ARROW
        || *entity_type == EntityType::BREEZE_WIND_CHARGE
}

/// Vanilla `Entity.canBeHitByProjectile`: `isAlive() && isPickable()`. Projectiles pass through everything else.
#[must_use]
pub fn can_be_hit_by_projectile(target: &dyn EntityBase) -> bool {
    let entity = target.get_entity();
    if !entity.is_alive() {
        return false;
    }
    if let Some(living) = target.get_living_entity() {
        return living.health.load() > 0.0
            && !target
                .cast_any()
                .downcast_ref::<crate::entity::decoration::armor_stand::ArmorStandEntity>()
                .is_some_and(crate::entity::decoration::armor_stand::ArmorStandEntity::is_marker);
    }
    let entity_type = entity.entity_type;
    // `ShulkerBullet.isPickable` and the `#redirectable_projectile` types (`Projectile.isPickable`)
    if *entity_type == EntityType::SHULKER_BULLET
        || *entity_type == EntityType::FIREBALL
        || *entity_type == EntityType::WIND_CHARGE
        || *entity_type == EntityType::BREEZE_WIND_CHARGE
    {
        return true;
    }
    !(is_projectile(entity_type)
        || *entity_type == EntityType::AREA_EFFECT_CLOUD
        || *entity_type == EntityType::EXPERIENCE_ORB
        || *entity_type == EntityType::ITEM
        || *entity_type == EntityType::MARKER
        || *entity_type == EntityType::BLOCK_DISPLAY
        || *entity_type == EntityType::ITEM_DISPLAY
        || *entity_type == EntityType::TEXT_DISPLAY
        || *entity_type == EntityType::LIGHTNING_BOLT
        || *entity_type == EntityType::EVOKER_FANGS
        || *entity_type == EntityType::EYE_OF_ENDER
        || *entity_type == EntityType::OMINOUS_ITEM_SPAWNER)
}

/// Vanilla `AbstractArrow.canHitEntity`: an arrow of a player passes through the players it may not harm.
#[must_use]
pub fn spares_teammate(
    world: &World,
    owner: &owner::ProjectileOwner,
    target: &dyn EntityBase,
) -> bool {
    target.get_player().is_some()
        && owner.get_player(world).is_some_and(|owner| {
            let target_ref: &dyn EntityBase = owner.as_ref();
            !target_ref.do_teams_allow_damage(target)
        })
}

/// Helper to apply projectile spawned enchantment effects matching vanilla `Projectile::applyOnProjectileSpawned`.
pub fn apply_on_projectile_spawned(
    projectile_entity: &Entity,
    pickup_item_stack: &ItemStack,
    weapon: Option<&ItemStack>,
    arrow: Option<&arrow::ArrowEntity>,
) {
    crate::enchantment::EnchantmentHelper::on_projectile_spawned(
        pickup_item_stack,
        projectile_entity,
        arrow,
    );
    if let Some(weapon) = weapon
        && weapon.item_count > 0
        && weapon.item.id != pickup_item_stack.item.id
    {
        crate::enchantment::EnchantmentHelper::on_projectile_spawned(
            weapon,
            projectile_entity,
            arrow,
        );
    }
}

pub struct ThrownItemEntity {
    pub entity: Entity,
    pub owner: owner::ProjectileOwner,
    pub collides_with_projectiles: bool,
    pub has_hit: AtomicBool,
    pub gravity: f64,
}

impl ThrownItemEntity {
    pub fn new(entity: Entity, owner: &Entity, gravity: f64) -> Self {
        let mut owner_pos = owner.pos.load();
        owner_pos.y += owner.get_eye_height() - 0.1;
        entity.set_pos(owner_pos);
        // Vanilla `Projectile.getAddEntityPacket`: the spawn packet's data is the owner's entity id.
        entity
            .data
            .store(owner.entity_id, std::sync::atomic::Ordering::Relaxed);
        Self {
            entity,
            owner: owner::ProjectileOwner::new(Some(owner)),
            collides_with_projectiles: false,
            has_hit: AtomicBool::new(false),
            gravity,
        }
    }

    pub fn set_velocity_from(&self, pitch: f32, yaw: f32, roll: f32, speed: f32, divergence: f32) {
        let yaw_rad = yaw.to_radians();
        let pitch_rad = pitch.to_radians();
        let roll_rad = (pitch + roll).to_radians();

        let x = -yaw_rad.sin() * pitch_rad.cos();
        let y = -roll_rad.sin();
        let z = yaw_rad.cos() * pitch_rad.cos();

        self.set_velocity(
            f64::from(x),
            f64::from(y),
            f64::from(z),
            f64::from(speed),
            f64::from(divergence),
        );
    }

    pub fn set_velocity(&self, x: f64, y: f64, z: f64, power: f64, uncertainty: f64) {
        fn next_triangular(mode: f64, deviation: f64) -> f64 {
            deviation.mul_add(rand::random::<f64>() - rand::random::<f64>(), mode)
        }
        let velocity = Vector3::new(x, y, z)
            .normalize()
            .add_raw(
                next_triangular(0.0, 0.017_227_5 * uncertainty),
                next_triangular(0.0, 0.017_227_5 * uncertainty),
                next_triangular(0.0, 0.017_227_5 * uncertainty),
            )
            .multiply(power, power, power);

        self.entity.velocity.store(velocity);
        let len = velocity.horizontal_length();
        self.entity.set_rotation(
            velocity.x.atan2(velocity.z) as f32 * 57.295_776,
            velocity.y.atan2(len) as f32 * 57.295_776,
        );
    }
}

/// Vanilla `ProjectileUtil.computeMargin`: the target box grows 0.05 per tick of age (after 2) up to 0.3.
#[must_use]
#[expect(clippy::manual_clamp, reason = "the NaN handling must match vanilla's")]
pub fn hit_margin(projectile: &Entity) -> f64 {
    let age = projectile.tick_count.load(Ordering::Relaxed) - 2;
    f64::from((age as f32 / 20.0).min(0.3).max(0.0))
}

impl ThrownItemEntity {
    /// Vanilla 26.4 `AbstractHurtingProjectile.killIfTooHigh`: a hurting projectile more than 30 blocks above the
    /// world is discarded before it moves (some kinds explode first).
    pub fn is_too_high(&self) -> bool {
        let entity = self.get_entity();
        entity.pos.load().y.floor() as i32 > entity.world.load().get_top_y() + 30
    }

    /// Vanilla `AbstractHurtingProjectile.tick`: `applyInertia` first (`(delta + delta.normalize() * accelerationPower) *
    /// inertia`, inertia 0.8 in water), then the move and collisions; no further drag or gravity.
    pub fn process_hurting_tick(
        &self,
        caller: &dyn EntityBase,
        acceleration_power: f64,
        air_inertia: f64,
    ) {
        let entity = self.get_entity();
        // the water state of this tick (vanilla `applyInertia` reads `isInWater` set by the previous tick's update)
        // `getInertia()` is a float (0.95F / 0.8F), widened to double in the vector scale
        let inertia = f64::from(if entity.touching_water.load(Ordering::Relaxed) {
            0.8f32
        } else {
            air_inertia as f32
        });
        let velocity = entity.velocity.load();
        if velocity.length() > 1e-6 {
            let scaled = velocity
                .normalize()
                .multiply(acceleration_power, acceleration_power, acceleration_power)
                .add(&velocity)
                .multiply(inertia, inertia, inertia);
            entity.velocity.store(scaled);
        }
        self.process_tick_with_inertia(caller, Some(1.0));
    }

    /// Process a tick for projectile movement and collisions
    pub fn process_tick(&self, caller: &dyn EntityBase) {
        self.process_tick_with_inertia(caller, None);
    }

    /// Like [`Self::process_tick`], with the velocity multiplier overridden (`Some(1.0)` for no drag).
    #[expect(
        clippy::too_many_lines,
        reason = "one flat sequence that follows vanilla's source"
    )]
    pub fn process_tick_with_inertia(
        &self,
        caller: &dyn EntityBase,
        inertia_override: Option<f64>,
    ) {
        let entity = self.get_entity();
        let world = entity.world.load();

        self.owner.check_left_owner(entity);
        entity.update_last_pos();
        // vanilla `Projectile.tick` -> `Entity.baseTick` -> `updateInWaterStateAndDoFluidPushing` runs before the
        // movement: thrown items never refreshed their water state, so the 0.8 water inertia never applied (effx06)
        entity.update_fluid_interaction(caller);

        // Apply gravity and inertia
        let mut velocity = entity.velocity.load();
        if !entity.has_no_gravity() {
            velocity.y -= self.get_gravity();
        }

        // vanilla `ThrowableProjectile.applyInertia`: float 0.8F in water, `getAirDrag()` float 0.99F otherwise
        let inertia = inertia_override.unwrap_or_else(|| {
            f64::from(if entity.touching_water.load(Ordering::Relaxed) {
                0.8f32
            } else {
                0.99f32
            })
        });
        velocity = velocity.multiply(inertia, inertia, inertia);

        // Store velocity
        entity.velocity.store(velocity);
        // vanilla `ThrowableProjectile.tick`: `setPos` then `updateRotation`, both from the slowed delta
        if is_hurting_projectile(entity.entity_type) {
            rotate_towards_movement(entity, velocity, 0.2);
        } else {
            update_rotation_towards_motion(entity, velocity);
        }

        let start_pos = entity.pos.load();
        let delta = velocity;

        // Update position
        let new_pos = start_pos.add(&delta);
        entity.set_pos(new_pos);

        // Send updated velocity to clients
        let packet = CEntityVelocity::new(entity.entity_id.into(), velocity);
        let chunk_pos = entity.chunk_pos.load();
        world.broadcast_to_chunk(chunk_pos, &packet);

        // vanilla `ProjectileUtil.getHitResultOnMoveVector` clips a zero-length move: `Level.clip` and `AABB.clip` return a
        // miss, so a motionless projectile (NoGravity, no motion) never hits anything and is never discarded
        if delta.x == 0.0 && delta.y == 0.0 && delta.z == 0.0 {
            return;
        }

        // Calculate search box for collisions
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

        let mut closest_t = 1.0f64;
        let mut hit = None;

        // Block collisions
        let (block_cols, block_positions) = world.get_block_collisions(search_box, caller);
        for (idx, bb) in block_cols.iter().enumerate() {
            if let Some(t) = calculate_ray_intersection(&start_pos, &delta, bb)
                && t < closest_t
            {
                closest_t = t;
                // Map back to block pos
                for (len, pos) in &block_positions {
                    if idx < *len {
                        let hit_pos = start_pos.add(&delta.multiply(t, t, t));
                        hit = Some(ProjectileHit::Block {
                            pos: *pos,
                            face: box_hit_face(&start_pos, &delta, bb),
                            hit_pos,
                            normal: delta.normalize().multiply(-1.0, -1.0, -1.0),
                        });
                        break;
                    }
                }
            }
        }

        // Entity collisions
        let mut candidates = world.get_entities_at_box(&search_box);
        candidates.extend(
            world
                .get_players_at_box(&search_box)
                .into_iter()
                .map(|player| player as Arc<dyn EntityBase>),
        );
        for cand in candidates {
            if self.should_skip_collision(&world, entity, &cand) {
                continue;
            }

            let margin = hit_margin(entity);
            let ebb = cand
                .get_entity()
                .bounding_box
                .load()
                .expand(margin, margin, margin);
            if skips_hit_from_inside(&ebb, &start_pos) {
                continue;
            }
            if let Some(t) = calculate_ray_intersection(&start_pos, &delta, &ebb)
                && t < closest_t
            {
                closest_t = t;
                let hit_pos = start_pos.add(&delta.multiply(t, t, t));
                hit = Some(ProjectileHit::Entity {
                    entity: cand.clone(),
                    hit_pos,
                    normal: delta.normalize().multiply(-1.0, -1.0, -1.0),
                });
            }
        }

        // Handle hit or continue
        if let Some(h) = hit {
            // Vanilla `FireworkRocketEntity.onHitBlock`: a rocket without explosions is not spent on a block, it stays
            // against it until its lifetime ends (an elytra boost must survive brushing the ground).
            if let ProjectileHit::Block { hit_pos, .. } = &h
                && caller
                    .cast_any()
                    .downcast_ref::<firework_rocket::FireworkRocketEntity>()
                    .is_some_and(|rocket| !rocket.has_explosion())
            {
                entity.set_pos(*hit_pos);
                return;
            }
            if let ProjectileHit::Entity { entity: target, .. } = &h
                && deflect_off_entity(caller, &self.owner, target.as_ref())
            {
                return;
            }
            // Ensure hit is only processed once per projectile
            if self.has_hit.swap(true, Ordering::SeqCst) {
                return;
            }

            if let ProjectileHit::Block { pos, hit_pos, .. } = &h {
                let block = world.get_block(pos);
                let state = world.get_block_state(pos);
                if let Some(server) = world.server.upgrade() {
                    world
                        .block_registry
                        .on_projectile_hit(block, &world, caller, pos, state, hit_pos, &server);
                }
            }

            // Just trigger hit effects and remove
            let land_pos = h.land_event_position();
            let land_block = h.land_event_block(&world);
            caller.on_hit(h);
            emit_projectile_land(caller, land_pos, land_block);
            entity.remove();
        }
    }

    /// Returns if collision should be skipped (e.g. owner or projectile vs projectile)
    fn should_skip_collision(
        &self,
        world: &World,
        self_ent: &Entity,
        other: &Arc<dyn EntityBase>,
    ) -> bool {
        let other_ent = other.get_entity();
        if other_ent.entity_id == self_ent.entity_id {
            return true;
        }

        if other.is_spectator() {
            return true;
        }

        if !self.owner.can_hit(world, other_ent) {
            return true;
        }

        if !can_be_hit_by_projectile(other.as_ref()) {
            return true;
        }

        false
    }

    const fn get_entity(&self) -> &Entity {
        &self.entity
    }

    #[allow(dead_code, clippy::unused_self)]
    const fn get_living_entity(&self) -> Option<&LivingEntity> {
        None
    }
    const fn get_gravity(&self) -> f64 {
        self.gravity
    }
}

/// Vanilla `Projectile.hitTargetOrDeflectSelf` for an entity hit.
///
/// `Entity.deflection` is `REVERSE` for the `deflects_projectiles` types (the breeze), and `Breeze.deflection` lets its own and ordinary wind charges through.
///
/// A deflected projectile has no `onHit`,
/// and the same entity (`lastDeflectedBy`) does not turn it a second time.
pub fn deflect_off_entity(
    projectile: &dyn EntityBase,
    owner: &owner::ProjectileOwner,
    target: &dyn EntityBase,
) -> bool {
    use pepo_data::sound::{Sound, SoundCategory};
    use pepo_data::tag::{self, Taggable};

    let target_entity = target.get_entity();
    if !target_entity
        .entity_type
        .has_tag(&tag::EntityType::MINECRAFT_DEFLECTS_PROJECTILES)
    {
        return false;
    }
    let projectile_type = projectile.get_entity().entity_type;
    if *target_entity.entity_type == EntityType::BREEZE
        && (*projectile_type == EntityType::WIND_CHARGE
            || *projectile_type == EntityType::BREEZE_WIND_CHARGE)
    {
        return false;
    }
    if !owner.note_deflected_by(target_entity.entity_id) {
        return true;
    }
    if *target_entity.entity_type == EntityType::BREEZE {
        target_entity.world.load().play_sound(
            Sound::EntityBreezeDeflect,
            SoundCategory::Hostile,
            &target_entity.pos.load(),
        );
    }
    crate::entity::projectile_deflection::ProjectileDeflectionType::Simple
        .deflect(projectile, Some(target));
    true
}

/// Whether a ray starting inside `bb` skips this entity: vanilla `AABB.clip` is empty for a start inside the box.
fn skips_hit_from_inside(bb: &BoundingBox, start: &Vector3<f64>) -> bool {
    (bb.min.x..bb.max.x).contains(&start.x)
        && (bb.min.y..bb.max.y).contains(&start.y)
        && (bb.min.z..bb.max.z).contains(&start.z)
}

/// Ray intersection algorithm for AABBs, returning a t value
fn calculate_ray_intersection(
    start: &Vector3<f64>,
    dir: &Vector3<f64>,
    bb: &BoundingBox,
) -> Option<f64> {
    let mut t_min = 0.0f64;
    let mut t_max = 1.0f64;

    let b_min = [bb.min.x, bb.min.y, bb.min.z];
    let b_max = [bb.max.x, bb.max.y, bb.max.z];
    let s = [start.x, start.y, start.z];
    let d = [dir.x, dir.y, dir.z];

    for i in 0..3 {
        if d[i].abs() < 1e-9 {
            if s[i] < b_min[i] || s[i] > b_max[i] {
                return None;
            }
        } else {
            let t1 = (b_min[i] - s[i]) / d[i];
            let t2 = (b_max[i] - s[i]) / d[i];
            t_min = t_min.max(t1.min(t2));
            t_max = t_max.min(t1.max(t2));
        }
    }

    // a start on the far face moving away (t_max == 0) only touches the box, it does not enter it (a rocket lifting off a floor)
    (t_min <= t_max && t_max > 0.0 && (0.0..=1.0).contains(&t_min)).then_some(t_min)
}

/// The face of the collision box `bb` through which the move `start + t * dir` enters it (vanilla `AABB.clip`): the axis whose
/// slab is entered last, ties going to x, then y, then z. Derived from the box rather than from the block grid, so a hit on a
/// fence gate, bell, button, ... (a box inside the block cell) reports the face actually struck.
pub(crate) fn box_hit_face(
    start: &Vector3<f64>,
    dir: &Vector3<f64>,
    bb: &BoundingBox,
) -> BlockDirection {
    let b_min = [bb.min.x, bb.min.y, bb.min.z];
    let b_max = [bb.max.x, bb.max.y, bb.max.z];
    let s = [start.x, start.y, start.z];
    let d = [dir.x, dir.y, dir.z];
    let mut best: Option<(usize, f64)> = None;
    for i in 0..3 {
        if d[i].abs() < 1e-9 {
            continue;
        }
        let entry = if d[i] > 0.0 {
            (b_min[i] - s[i]) / d[i]
        } else {
            (b_max[i] - s[i]) / d[i]
        };
        if best.is_none_or(|(_, t)| entry > t) {
            best = Some((i, entry));
        }
    }
    match best {
        Some((0, _)) if d[0] > 0.0 => BlockDirection::West,
        Some((0, _)) => BlockDirection::East,
        Some((1, _)) if d[1] > 0.0 => BlockDirection::Down,
        Some((1, _)) => BlockDirection::Up,
        Some((_, _)) if d[2] > 0.0 => BlockDirection::North,
        _ => BlockDirection::South,
    }
}

pub enum ProjectileHit {
    Block {
        pos: BlockPos,
        face: BlockDirection,
        hit_pos: Vector3<f64>,
        normal: Vector3<f64>,
    },
    Entity {
        entity: Arc<dyn EntityBase>,
        hit_pos: Vector3<f64>,
        normal: Vector3<f64>,
    },
}

impl ProjectileHit {
    /// Vanilla `Projectile.onHit` tail: `PROJECTILE_LAND` at the hit location for an entity, at the block centre for a
    /// block, with the projectile as the source.
    #[must_use]
    pub fn land_event_position(&self) -> Vector3<f64> {
        match self {
            Self::Block { pos, .. } => pos.to_centered_f64(),
            Self::Entity { hit_pos, .. } => *hit_pos,
        }
    }

    /// Vanilla `Context.of(projectile, level.getBlockState(pos))` of a block hit (`None` for an entity hit): the block
    /// that sculk listeners test against `#dampens_vibrations`.
    #[must_use]
    pub fn land_event_block(
        &self,
        world: &crate::world::World,
    ) -> Option<&'static pepo_data::Block> {
        match self {
            Self::Block { pos, .. } => Some(world.get_block(pos)),
            Self::Entity { .. } => None,
        }
    }

    /// Returns the exact impact coordinates regardless of what was hit.
    #[must_use]
    pub const fn hit_pos(&self) -> Vector3<f64> {
        match self {
            Self::Block { hit_pos, .. } | Self::Entity { hit_pos, .. } => *hit_pos,
        }
    }

    /// Returns the surface normal of the impact.
    #[must_use]
    pub const fn normal(&self) -> Vector3<f64> {
        match self {
            Self::Block { normal, .. } | Self::Entity { normal, .. } => *normal,
        }
    }

    /// Safely returns the face hit if it was a block, otherwise None.
    #[must_use]
    pub const fn face(&self) -> Option<BlockDirection> {
        match self {
            Self::Block { face, .. } => Some(*face),
            Self::Entity { .. } => None,
        }
    }
}

/// Emits `PROJECTILE_LAND` (vanilla `Projectile.onHit`) for `caller` at `position`; `affected` is the block that was
/// hit (see `ProjectileHit::land_event_block`).
pub fn emit_projectile_land(
    caller: &dyn EntityBase,
    position: Vector3<f64>,
    affected: Option<&pepo_data::Block>,
) {
    let world = caller.get_entity().world.load();
    let context = crate::world::game_event::GameEventContext {
        source_entity: Some(caller),
    };
    let key = pepo_data::game_event::GameEvent::ProjectileLand.name();
    match affected {
        Some(block) => world.emit_game_event_affecting_block(key, position, &context, block),
        None => world.emit_game_event_with_context(key, position, &context),
    }
}

#[cfg(test)]
mod rotation_tests {
    use super::*;

    #[test]
    fn hurting_projectiles_turn_their_own_way() {
        // moving +z: vanilla `rotateTowardsMovement` aims at yaw 180, `updateRotation` at yaw 0
        assert!((lerp_rotation_by(0.2, 90.0, 180.0) - 108.0).abs() < 1e-4);
        assert!((lerp_rotation_by(0.5, 90.0, 180.0) - 135.0).abs() < 1e-4);
        assert!((lerp_rotation(90.0, 0.0) - 72.0).abs() < 1e-4);
    }
}
