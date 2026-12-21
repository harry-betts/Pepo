use crate::entity::projectile::owner::ProjectileOwner;
use crossbeam::atomic::AtomicCell;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use crate::{
    entity::{Entity, EntityBase, living::LivingEntity, player::Player},
    server::Server,
};
use pumpkin_data::damage::DamageType;
use pumpkin_data::item::Item;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::sound::{Sound, SoundCategory};
use pumpkin_protocol::IdOr;
use pumpkin_protocol::java::client::play::{CEntityVelocity, CSoundEffect};
use pumpkin_util::math::boundingbox::BoundingBox;
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::math::vector3::Vector3;

use super::arrow::ArrowPickup;
use super::{ProjectileHit, calculate_ray_intersection};

pub struct TridentEntity {
    pub entity: Entity,
    pub owner: ProjectileOwner,
    pub item_stack: Arc<Mutex<ItemStack>>,
    pub pickup: AtomicU8,
    pub in_ground: AtomicBool,
    pub in_ground_time: AtomicU32,
    pub life: AtomicU32,
    pub shake_time: AtomicU8,
    pub has_hit: AtomicBool,
    pub last_block_pos: Arc<std::sync::RwLock<Option<BlockPos>>>,
    /// Vanilla `lastState`: the state of the block stuck into, as last checked.
    stuck_state: AtomicCell<Option<pumpkin_data::BlockStateId>>,
    /// Vanilla `ThrownTrident.dealtDamage`: set by an entity hit or after 4 ticks in the ground.
    pub dealt_damage: AtomicBool,
    /// Vanilla `AbstractArrow` no-physics flag, set while a loyal trident returns.
    pub no_physics: AtomicBool,
    return_ticks: AtomicU32,
}

impl TridentEntity {
    #[must_use]
    pub fn pickup_rule(&self) -> ArrowPickup {
        ArrowPickup::from_byte(self.pickup.load(Ordering::Relaxed))
    }

    const BASE_DAMAGE: f64 = 8.0;
    const AIR_INERTIA: f32 = 0.99;
    // vanilla `ThrownTrident.getWaterInertia()` is 0.99F
    const WATER_INERTIA: f32 = 0.99;
    const GRAVITY: f64 = 0.05;
    const DESPAWN_TIME: u32 = 1200;

    pub fn new(entity: Entity, owner: Option<&Entity>) -> Self {
        Self {
            entity,
            owner: ProjectileOwner::new(owner),
            item_stack: Arc::new(Mutex::new(ItemStack::new(1, &Item::TRIDENT))),
            pickup: AtomicU8::new(ArrowPickup::Disallowed.to_byte()),
            in_ground: AtomicBool::new(false),
            in_ground_time: AtomicU32::new(0),
            life: AtomicU32::new(0),
            shake_time: AtomicU8::new(0),
            has_hit: AtomicBool::new(false),
            last_block_pos: Arc::new(std::sync::RwLock::new(None)),
            stuck_state: AtomicCell::new(None),
            dealt_damage: AtomicBool::new(false),
            no_physics: AtomicBool::new(false),
            return_ticks: AtomicU32::new(0),
        }
    }

    pub fn new_shot(
        entity: Entity,
        shooter: &Entity,
        item_stack: ItemStack,
        pickup: ArrowPickup,
    ) -> Self {
        let mut owner_pos = shooter.pos.load();
        owner_pos.y = owner_pos.y + f64::from(shooter.entity_dimension.load().eye_height) - 0.1;
        entity.set_pos(owner_pos);
        entity.set_velocity(Vector3::new(0.0, 0.1, 0.0));

        Self {
            entity,
            owner: ProjectileOwner::new(Some(shooter)),
            item_stack: Arc::new(Mutex::new(item_stack)),
            pickup: AtomicU8::new(pickup.to_byte()),
            in_ground: AtomicBool::new(false),
            in_ground_time: AtomicU32::new(0),
            life: AtomicU32::new(0),
            shake_time: AtomicU8::new(0),
            has_hit: AtomicBool::new(false),
            last_block_pos: Arc::new(std::sync::RwLock::new(None)),
            stuck_state: AtomicCell::new(None),
            dealt_damage: AtomicBool::new(false),
            no_physics: AtomicBool::new(false),
            return_ticks: AtomicU32::new(0),
        }
    }

    /// Applies projectile-spawned enchantment effects matching vanilla `Projectile::applyOnProjectileSpawned`.
    pub fn apply_on_projectile_spawned(&self, pickup_item_stack: &ItemStack) {
        super::apply_on_projectile_spawned(self.get_entity(), pickup_item_stack, None, None);
    }

    pub fn set_velocity_from_rotation(
        &self,
        pitch: f32,
        yaw: f32,
        roll: f32,
        speed: f32,
        divergence: f32,
    ) {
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

    /// Vanilla `EnchantmentHelper.getTridentReturnToOwnerAcceleration`: the `trident_return_acceleration` effects of the
    /// trident's enchantments (Loyalty: its level).
    fn loyalty(&self) -> u32 {
        let stack = self
            .item_stack
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        if !stack.has_enchantments() {
            return 0;
        }
        crate::enchantment::engine::trident_return_acceleration(&stack, self, 0.0).max(0.0) as u32
    }

    /// Vanilla `AbstractArrow` flag byte: only the no-physics bit matters for a trident.
    fn sync_no_physics(&self, no_physics: bool) {
        let flags: u8 = if no_physics { 0x02 } else { 0 };
        self.entity
            .set_synced_data(pumpkin_data::tracked_data::trident::ID_FLAGS, flags);
    }

    /// Vanilla `ThrownTrident.tick` head: loyalty pulls the trident back to a valid owner.
    /// Returns false when the trident was discarded.
    fn tick_loyalty(&self, entity: &Entity) -> bool {
        if self.in_ground_time.load(Ordering::Relaxed) > 4 {
            self.dealt_damage.store(true, Ordering::Relaxed);
        }
        let loyalty = self.loyalty();
        if loyalty == 0
            || !(self.dealt_damage.load(Ordering::Relaxed)
                || self.no_physics.load(Ordering::Relaxed))
        {
            return true;
        }
        let world = entity.world.load();
        let Some(owner) = self.owner.get(&world) else {
            return true;
        };
        let owner_entity = owner.get_entity();
        // `isAcceptibleReturnOwner`: alive, and a player owner must not be a spectator
        let acceptable = owner_entity.is_alive()
            && owner
                .get_player()
                .is_none_or(|p| p.gamemode.load() != pumpkin_util::GameMode::Spectator);
        if !acceptable {
            if matches!(self.pickup_rule(), ArrowPickup::Allowed) {
                let stack = self
                    .item_stack
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .clone();
                entity.spawn_at_location(stack);
            }
            entity.remove();
            return false;
        }
        let pos = entity.pos.load();
        let to_owner = owner_entity.get_eye_pos().sub(&pos);
        if owner.get_player().is_none()
            && pos.sub(&owner_entity.get_eye_pos()).length()
                < f64::from(owner_entity.entity_dimension.load().width) + 1.0
        {
            entity.remove();
            return false;
        }
        if !self.no_physics.swap(true, Ordering::Relaxed) {
            self.sync_no_physics(true);
        }
        self.in_ground.store(false, Ordering::Relaxed);
        let level = f64::from(loyalty);
        entity.set_pos(Vector3::new(
            pos.x,
            to_owner.y.mul_add(0.015 * level, pos.y),
            pos.z,
        ));
        let v = entity.velocity.load().multiply(0.95, 0.95, 0.95);
        let pull = to_owner
            .normalize()
            .multiply(0.05 * level, 0.05 * level, 0.05 * level);
        entity.velocity.store(v.add(&pull));
        if self.return_ticks.fetch_add(1, Ordering::Relaxed) == 0 {
            world.play_sound(
                Sound::ItemTridentReturn,
                SoundCategory::Neutral,
                &entity.pos.load(),
            );
        }
        true
    }

    fn should_skip_collision(&self, self_ent: &Entity, other: &Arc<dyn EntityBase>) -> bool {
        let other_ent = other.get_entity();

        // Don't collide with self
        if other_ent.entity_id == self_ent.entity_id {
            return true;
        }

        if !self.owner.can_hit(&self_ent.world.load(), other_ent) {
            return true;
        }

        other.is_spectator()
            || !super::can_be_hit_by_projectile(other.as_ref())
            || super::spares_teammate(&self_ent.world.load(), &self.owner, other.as_ref())
    }
}

impl EntityBase for TridentEntity {
    // vanilla `AbstractArrow.isPushedByFluid`: a stuck arrow is not moved by currents
    fn is_pushed_by_fluids(&self) -> bool {
        !self.in_ground.load(std::sync::atomic::Ordering::Relaxed)
    }

    fn get_projectile_owner(&self) -> Option<&ProjectileOwner> {
        Some(&self.owner)
    }

    fn get_projectile_item(&self) -> Option<ItemStack> {
        self.item_stack.lock().ok().map(|stack| stack.clone())
    }

    fn write_custom_nbt(&self, nbt: &mut pumpkin_nbt::compound::NbtCompound) {
        let mut item = pumpkin_nbt::compound::NbtCompound::new();
        self.item_stack
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .copy_with_count(1)
            .write_item_stack(&mut item);
        nbt.put_compound("item", item);
        nbt.put_bool("DealtDamage", self.dealt_damage.load(Ordering::Relaxed));
        nbt.put_bool("inGround", self.in_ground.load(Ordering::Relaxed));
        nbt.put_short("life", self.life.load(Ordering::Relaxed) as i16);
        nbt.put_byte("shake", self.shake_time.load(Ordering::Relaxed) as i8);
        nbt.put_byte("pickup", self.pickup_rule().to_byte() as i8);
        // vanilla `AbstractArrow.addAdditionalSaveData` keys of a trident (base damage 2, impact sound)
        nbt.put_bool("crit", false);
        nbt.put_double("damage", 2.0);
        nbt.put_byte("PierceLevel", 0);
        // vanilla `AbstractArrow.onHitBlock` plays `getHitGroundSoundEvent()` and then sets the arrow's impact sound
        // (`soundEvent`) to `ARROW_HIT`, also for a trident: a stuck trident saves that
        nbt.put_string(
            "SoundEvent",
            if self.in_ground.load(Ordering::Relaxed) {
                "minecraft:entity.arrow.hit"
            } else {
                "minecraft:item.trident.hit_ground"
            }
            .to_string(),
        );
    }

    fn read_custom_nbt(&self, nbt: &pumpkin_nbt::compound::NbtCompound) {
        if let Some(item) = nbt
            .get_compound("item")
            .and_then(ItemStack::read_item_stack)
        {
            *self
                .item_stack
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = item.copy_with_count(1);
        }
        if let Some(dealt) = nbt
            .get_bool("DealtDamage")
            .or_else(|| nbt.get_byte("DealtDamage").map(|b| b != 0))
        {
            self.dealt_damage.store(dealt, Ordering::Relaxed);
        }
        if let Some(in_ground) = nbt
            .get_bool("inGround")
            .or_else(|| nbt.get_byte("inGround").map(|b| b != 0))
        {
            self.in_ground.store(in_ground, Ordering::Relaxed);
        }
        if let Some(life) = nbt
            .get_int("life")
            .or_else(|| nbt.get_short("life").map(i32::from))
        {
            self.life.store(life.max(0) as u32, Ordering::Relaxed);
        }
        if let Some(shake) = nbt.get_byte("shake") {
            self.shake_time.store(shake.max(0) as u8, Ordering::Relaxed);
        }
        if let Some(pickup) = nbt.get_byte("pickup") {
            self.pickup.store(pickup.max(0) as u8, Ordering::Relaxed);
        }
    }

    fn init_data_tracker(&self) {
        let loyalty = self.loyalty().min(127) as u8;
        let foil = self
            .item_stack
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get_data_component::<pumpkin_data::data_component_impl::EnchantmentsImpl>()
            .is_some_and(|e| !e.enchantment.is_empty());
        self.entity
            .set_synced_data(pumpkin_data::tracked_data::trident::ID_LOYALTY, loyalty);
        self.entity
            .set_synced_data(pumpkin_data::tracked_data::trident::ID_FOIL, foil);
        self.entity.set_synced_data(
            pumpkin_data::tracked_data::trident::IN_GROUND,
            self.in_ground.load(Ordering::Relaxed),
        );
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one flat sequence that follows vanilla's source"
    )]
    fn tick(&self, caller: &dyn EntityBase, server: &Server) {
        let entity = self.get_entity();
        let world = entity.world.load();
        if !self.tick_loyalty(entity) {
            return;
        }
        self.owner.check_left_owner(entity);

        // Vanilla `AbstractArrow.tick`: inside the collision shape of its own block = in the ground, without a block hit
        if !self.in_ground.load(Ordering::Relaxed)
            && !self.no_physics.load(Ordering::Relaxed)
            && crate::entity::projectile::arrow::is_inside_block_shape(&world, entity)
        {
            entity.velocity.store(Vector3::new(0.0, 0.0, 0.0));
            self.in_ground.store(true, Ordering::Relaxed);
            entity.set_synced_data(pumpkin_data::tracked_data::trident::IN_GROUND, true);
        }

        // Handle shake time
        let shake = self.shake_time.load(Ordering::Relaxed);
        if shake > 0 {
            self.shake_time.store(shake - 1, Ordering::Relaxed);
        }

        if self.in_ground.load(Ordering::Relaxed) {
            let last_pos = *self
                .last_block_pos
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if crate::entity::projectile::arrow::should_start_falling(
                &world,
                entity,
                last_pos,
                &self.stuck_state,
            ) {
                // Vanilla `AbstractArrow.startFalling`
                self.in_ground.store(false, Ordering::Relaxed);
                entity.set_synced_data(pumpkin_data::tracked_data::trident::IN_GROUND, false);
                let mut v = entity.velocity.load();
                v.x *= rand::random::<f64>() * 0.2;
                v.y *= rand::random::<f64>() * 0.2;
                v.z *= rand::random::<f64>() * 0.2;
                entity.velocity.store(v);
                self.life.store(0, Ordering::Relaxed);
                self.has_hit.store(false, Ordering::Relaxed);
            } else {
                self.in_ground_time.fetch_add(1, Ordering::Relaxed);
                // vanilla `ThrownTrident.tickDespawn`: a loyal trident that can be picked up never despawns
                if (!matches!(self.pickup_rule(), ArrowPickup::Allowed) || self.loyalty() == 0)
                    && self.life.fetch_add(1, Ordering::Relaxed) + 1 >= Self::DESPAWN_TIME
                {
                    entity.remove();
                }
            }
            if entity.is_alive() {
                Entity::check_block_collision(caller, server);
            }
            return;
        }

        // Trident is flying
        let start_pos = entity.pos.load();
        let velocity = entity.velocity.load();

        // Vanilla `AbstractArrow.tick`: turn towards and move by the current motion; drag and gravity come after.
        super::update_rotation_towards_motion(entity, velocity);

        // Move trident
        let new_pos = start_pos.add(&velocity);
        entity.set_pos(new_pos);
        let no_physics = self.no_physics.load(Ordering::Relaxed);

        // Broadcast velocity update
        let packet = CEntityVelocity::new(entity.entity_id.into(), velocity);
        let chunk_pos = entity.chunk_pos.load();
        world.broadcast_to_chunk(chunk_pos, &packet);

        // Check for collisions using raycasting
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

        // vanilla clips a zero-length move to a miss: a motionless trident never hits
        let moving = velocity.x != 0.0 || velocity.y != 0.0 || velocity.z != 0.0;
        // Block collisions
        let (block_cols, block_positions) =
            world.get_block_collisions(search_box, self.get_entity());
        for (idx, bb) in block_cols.iter().enumerate() {
            if moving
                && let Some(t) = calculate_ray_intersection(&start_pos, &velocity, bb)
                && t < closest_t
            {
                closest_t = t;

                // Map back to block pos
                for (len, pos) in &block_positions {
                    if idx < *len {
                        let hit_pos = start_pos.add(&velocity.multiply(t, t, t));
                        hit = Some(ProjectileHit::Block {
                            pos: *pos,
                            face: super::box_hit_face(&start_pos, &velocity, bb),
                            hit_pos,
                            normal: velocity.normalize().multiply(-1.0, -1.0, -1.0),
                        });
                        break;
                    }
                }
            }
        }

        // Entity collisions (vanilla `ThrownTrident.findHitEntity` finds none once it dealt damage)
        let candidates = if self.dealt_damage.load(Ordering::Relaxed) {
            Vec::new()
        } else {
            let mut c = world.get_entities_at_box(&search_box);
            c.extend(
                world
                    .get_players_at_box(&search_box)
                    .into_iter()
                    .map(|player| player as Arc<dyn EntityBase>),
            );
            c
        };
        for cand in candidates {
            if self.should_skip_collision(entity, &cand) {
                continue;
            }

            let margin = super::hit_margin(entity);
            let ebb = cand
                .get_entity()
                .bounding_box
                .load()
                .expand(margin, margin, margin);
            if moving
                && let Some(t) = calculate_ray_intersection(&start_pos, &velocity, &ebb)
                && t < closest_t
            {
                closest_t = t;
                let hit_pos = start_pos.add(&velocity.multiply(t, t, t));
                hit = Some(ProjectileHit::Entity {
                    entity: cand.clone(),
                    hit_pos,
                    normal: velocity.normalize().multiply(-1.0, -1.0, -1.0),
                });
            }
        }

        // Handle hit (a returning trident has no physics: it moves without hits)
        if !no_physics
            && let Some(h) = hit
            && !matches!(&h, ProjectileHit::Entity { entity: target, .. } if super::deflect_off_entity(caller, &self.owner, target.as_ref()))
            && !self.has_hit.swap(true, Ordering::SeqCst)
        {
            let land_pos = h.land_event_position();
            let land_block = h.land_event_block(&entity.world.load());
            caller.on_hit(h);
            super::emit_projectile_land(caller, land_pos, land_block);
        }

        // Vanilla `AbstractArrow.tick` tail: inertia (0.99F both in water and air), then gravity unless stuck.
        let inertia = f64::from(if entity.touching_water.load(Ordering::Relaxed) {
            Self::WATER_INERTIA
        } else {
            Self::AIR_INERTIA
        });
        let mut v = entity.velocity.load().multiply(inertia, inertia, inertia);
        if !no_physics && !self.in_ground.load(Ordering::Relaxed) && !entity.has_no_gravity() {
            v.y -= Self::GRAVITY;
        }
        entity.velocity.store(v);
        if entity.is_alive() {
            entity.tick(caller, server);
        }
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

    #[expect(
        clippy::too_many_lines,
        reason = "one flat sequence that follows vanilla's source"
    )]
    fn on_hit(&self, hit: ProjectileHit) {
        let entity = self.get_entity();
        let world = entity.world.load();

        match hit {
            ProjectileHit::Block { pos, hit_pos, .. } => {
                self.in_ground.store(true, Ordering::Relaxed);
                self.in_ground_time.store(0, Ordering::Relaxed);
                self.shake_time.store(7, Ordering::Relaxed);
                *self
                    .last_block_pos
                    .write()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(pos);
                self.stuck_state.store(Some(world.get_block_state_id(&pos)));

                let block = world.get_block(&pos);
                let state = world.get_block_state(&pos);
                if let Some(server) = world.server.upgrade() {
                    world
                        .block_registry
                        .on_projectile_hit(block, &world, self, &pos, state, &hit_pos, &server);
                }

                entity.set_synced_data(pumpkin_data::tracked_data::trident::IN_GROUND, true);
                // vanilla `AbstractArrow.onHitBlock` -> `EnchantmentHelper.onHitBlock`: the trident's `hit_block` effects
                // (Channeling on a lightning rod)
                {
                    let weapon = self
                        .item_stack
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .clone();
                    if weapon.has_enchantments() {
                        let owner = self.owner.get(&world);
                        crate::enchantment::engine::on_hit_block(
                            &weapon,
                            entity,
                            Some(self),
                            owner.as_deref(),
                            hit_pos,
                            state,
                        );
                    }
                }

                // Stop the trident
                // vanilla `AbstractArrow.onHitBlock`: step back 0.05F along `Math.signum` of the motion
                let velocity = entity.velocity.load();
                let sign = |v: f64| if v == 0.0 { 0.0 } else { v.signum() };
                let back = 0.050_000_000_745_058_06;
                entity.velocity.store(Vector3::new(0.0, 0.0, 0.0));
                entity.fall_nudge_y.store(sign(velocity.y) * back);
                entity.set_pos(Vector3::new(
                    hit_pos.x - sign(velocity.x) * back,
                    hit_pos.y - sign(velocity.y) * back,
                    hit_pos.z - sign(velocity.z) * back,
                ));

                // Play sound
                let sound_packet = CSoundEffect::new(
                    IdOr::Id(Sound::ItemTridentHitGround as u16),
                    SoundCategory::Neutral,
                    &hit_pos,
                    1.0,
                    1.0,
                    0,
                );
                let chunk_pos = entity.chunk_pos.load();
                world.broadcast_to_chunk(chunk_pos, &sound_packet);
            }
            ProjectileHit::Entity {
                entity: target,
                hit_pos,
                ..
            } => {
                let mut damage = Self::BASE_DAMAGE;
                // vanilla moves the trident to the hit location before `onHitEntity`
                entity.set_pos(hit_pos);

                let owner = self.owner.get(&world);
                // vanilla `ThrownTrident.onHitEntity`: the trident's `damage` effects see the victim
                let weapon = self
                    .item_stack
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .clone();
                let hit_ctx = crate::enchantment::engine::DamageCtx {
                    victim: target.as_ref(),
                    attacker: owner.as_deref(),
                    direct: Some(self),
                    damage_type: DamageType::TRIDENT,
                };
                if weapon.has_enchantments() {
                    damage = f64::from(crate::enchantment::engine::modify_damage(
                        &weapon,
                        &hit_ctx,
                        damage as f32,
                    ));
                }

                let damage_val = damage as f32;
                // vanilla `damageSources().trident(this, owner)`; the trident counts as having dealt damage
                self.dealt_damage.store(true, Ordering::Relaxed);
                if target.damage_with_context(
                    &*target,
                    damage_val,
                    DamageType::TRIDENT,
                    None,
                    Some(self),
                    owner.as_deref(),
                ) {
                    // vanilla `doPostAttackEffectsWithItemSource` (Thorns of the victim, Channeling's `post_attack`)
                    crate::enchantment::engine::do_post_attack_effects(&hit_ctx, Some(&weapon));
                }

                // Play hit sound
                let sound_packet = CSoundEffect::new(
                    IdOr::Id(Sound::ItemTridentHit as u16),
                    SoundCategory::Neutral,
                    &hit_pos,
                    1.0,
                    1.0,
                    0,
                );
                let chunk_pos = entity.chunk_pos.load();
                world.broadcast_to_chunk(chunk_pos, &sound_packet);

                // vanilla `deflect(ProjectileDeflection.REVERSE, .., (0.02, 0.2, 0.02))`: motion * -0.5 * that
                let v = entity.velocity.load();
                entity
                    .velocity
                    .store(Vector3::new(v.x * -0.01, v.y * -0.1, v.z * -0.01));
                entity.set_rotation(
                    entity.yaw.load() + rand::random::<f32>().mul_add(20.0, 170.0),
                    entity.pitch.load(),
                );
                self.has_hit.store(false, Ordering::Relaxed); // Let it hit the ground
            }
        }
    }

    fn receives_player_touch(&self) -> bool {
        true
    }

    fn on_player_collision(&self, player: &Arc<Player>) {
        // vanilla `ThrownTrident.playerTouch`: only the owner (or anyone for an ownerless trident);
        // `AbstractArrow.playerTouch`: in the ground or returning, and not shaking
        let world = self.entity.world.load();
        let owned_by_player = self
            .owner
            .get(&world)
            .is_some_and(|o| o.get_entity().entity_uuid == player.gameprofile.id);
        if !(owned_by_player || self.owner.get(&world).is_none()) {
            return;
        }
        let no_physics = self.no_physics.load(Ordering::Relaxed);
        if !(self.in_ground.load(Ordering::Relaxed) || no_physics)
            || self.shake_time.load(Ordering::Relaxed) > 0
        {
            return;
        }

        // `ThrownTrident.tryPickup`: the pickup rule, or a returning trident reaching its owner
        let returning_to_owner = no_physics && owned_by_player;
        match self.pickup_rule() {
            ArrowPickup::Disallowed if !returning_to_owner => return,
            ArrowPickup::CreativeOnly if !player.is_creative() && !returning_to_owner => return,
            _ => {}
        }

        let mut stack = self
            .item_stack
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        // vanilla `tryPickup`: CREATIVE_ONLY needs infinite materials, otherwise the stack is added to the inventory
        let picked = match self.pickup_rule() {
            ArrowPickup::CreativeOnly => player.is_creative(),
            _ => player.inventory.insert_stack_anywhere(&mut stack),
        };
        if picked {
            player.increment_stat(
                pumpkin_data::statistic::StatisticCategory::PickedUp,
                stack.item.id as i32,
                1,
            );
            player.living_entity.pickup(&self.entity, 1);
            self.get_entity().remove();
        }
    }
}
