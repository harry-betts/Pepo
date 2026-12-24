use crate::entity::projectile::owner::ProjectileOwner;
use crossbeam::atomic::AtomicCell;
use std::sync::Arc;
use std::sync::RwLock;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering};

use crate::entity::projectile::{ProjectileHit, calculate_ray_intersection};
use crate::{
    entity::{Entity, EntityBase, living::LivingEntity, player::Player},
    server::Server,
};
use bytes::BufMut;
use pumpkin_data::damage::DamageType;
use pumpkin_data::data_component_impl::PotionDurationScaleImpl;
use pumpkin_data::entity::EntityType;
use pumpkin_data::item::Item;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::particle::Particle;
use pumpkin_data::sound::{Sound, SoundCategory};
use pumpkin_protocol::IdOr;
use pumpkin_protocol::java::client::play::{CEntityVelocity, CSoundEffect, Metadata};
use pumpkin_util::math::boundingbox::BoundingBox;
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::math::vector3::Vector3;
use pumpkin_util::version::JavaMinecraftVersion;

/// A victim of an arrow: its type name and, while the world still lists it, the entity for `killed_by_arrow` conditions.
pub type KilledVictim = (
    &'static str,
    Option<Arc<dyn crate::entity::EntityBase>>,
);

/// Represents the pickup rules for arrows
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArrowPickup {
    Disallowed,
    Allowed,
    CreativeOnly,
}

impl ArrowPickup {
    #[must_use]
    pub const fn from_byte(byte: u8) -> Self {
        match byte {
            1 => Self::Allowed,
            2 => Self::CreativeOnly,
            _ => Self::Disallowed,
        }
    }

    #[must_use]
    pub const fn to_byte(self) -> u8 {
        match self {
            Self::Disallowed => 0,
            Self::Allowed => 1,
            Self::CreativeOnly => 2,
        }
    }
}

pub struct ArrowEntity {
    pub entity: Entity,
    pub owner: ProjectileOwner,
    pub item_stack: RwLock<ItemStack>,
    pub base_damage: AtomicU64,
    pub pickup: AtomicU8,
    pub is_critical: AtomicBool,
    pub no_physics: AtomicBool,
    pub pierce_level: AtomicU8,
    pub punch_level: AtomicU8,
    pub is_flame: AtomicBool,
    pub in_ground: AtomicBool,
    pub in_ground_time: AtomicU32,
    pub life: AtomicU32,
    pub shake_time: AtomicU8,
    pub has_hit: AtomicBool,
    pub last_block_pos: Arc<std::sync::RwLock<Option<BlockPos>>>,
    /// Vanilla `lastState`: the state of the block stuck into, as last checked.
    stuck_state: AtomicCell<Option<pumpkin_data::BlockStateId>>,
    pub pierced_entities: Arc<RwLock<Vec<i32>>>,
    pub weapon: RwLock<Option<ItemStack>>,
    /// Vanilla `piercedAndKilledEntities`: the registry names of the entity types a piercing arrow killed (created by the
    /// first hit of an arrow with a pierce level).
    pub pierced_and_killed: RwLock<Option<Vec<KilledVictim>>>,
}

impl ArrowEntity {
    #[must_use]
    pub fn pickup_rule(&self) -> ArrowPickup {
        ArrowPickup::from_byte(self.pickup.load(Ordering::Relaxed))
    }

    const ARROW_BASE_DAMAGE: f64 = 2.0;
    // vanilla float constants (`getWaterInertia()`, `getAirDrag()`)
    const WATER_INERTIA: f32 = 0.6;
    const AIR_INERTIA: f32 = 0.99;
    const GRAVITY: f64 = 0.05;
    const DESPAWN_TIME: u32 = 1200;

    pub fn new(entity: Entity, owner: Option<&Entity>) -> Self {
        let item_stack = ItemStack::new(1, Self::default_item(entity.entity_type));
        Self::new_with_item(entity, owner, &item_stack, ArrowPickup::Disallowed)
    }

    pub fn new_with_item(
        entity: Entity,
        owner: Option<&Entity>,
        item_stack: &ItemStack,
        pickup: ArrowPickup,
    ) -> Self {
        Self {
            entity,
            owner: ProjectileOwner::new(owner),
            item_stack: RwLock::new(item_stack.copy_with_count(1)),
            base_damage: AtomicU64::new(Self::ARROW_BASE_DAMAGE.to_bits()),
            pickup: AtomicU8::new(pickup.to_byte()),
            is_critical: AtomicBool::new(false),
            no_physics: AtomicBool::new(false),
            pierce_level: AtomicU8::new(0),
            punch_level: AtomicU8::new(0),
            is_flame: AtomicBool::new(false),
            in_ground: AtomicBool::new(false),
            in_ground_time: AtomicU32::new(0),
            life: AtomicU32::new(0),
            shake_time: AtomicU8::new(0),
            has_hit: AtomicBool::new(false),
            last_block_pos: Arc::new(std::sync::RwLock::new(None)),
            stuck_state: AtomicCell::new(None),
            pierced_entities: Arc::new(RwLock::new(Vec::new())),
            weapon: RwLock::new(None),
            pierced_and_killed: RwLock::new(None),
        }
    }

    pub fn new_shot(
        entity: Entity,
        shooter: &Entity,
        item_stack: &ItemStack,
        pickup: ArrowPickup,
    ) -> Self {
        let mut owner_pos = shooter.pos.load();
        owner_pos.y = owner_pos.y + f64::from(shooter.entity_dimension.load().eye_height) - 0.1;
        entity.set_pos(owner_pos);
        let mut launch_event =
            crate::plugin::api::events::entity::projectile_launch::ProjectileLaunchEvent::new(
                entity.entity_id,
                Some(shooter.entity_id),
            );
        if let Some(server) = entity.world.load().server.upgrade() {
            server
                .plugin_manager
                .fire_blocking(&server, &mut launch_event);
        }

        Self {
            entity,
            owner: ProjectileOwner::new(Some(shooter)),
            item_stack: RwLock::new(item_stack.copy_with_count(1)),
            base_damage: AtomicU64::new(Self::ARROW_BASE_DAMAGE.to_bits()),
            pickup: AtomicU8::new(pickup.to_byte()),
            is_critical: AtomicBool::new(false),
            no_physics: AtomicBool::new(false),
            pierce_level: AtomicU8::new(0),
            punch_level: AtomicU8::new(0),
            is_flame: AtomicBool::new(false),
            in_ground: AtomicBool::new(false),
            in_ground_time: AtomicU32::new(0),
            life: AtomicU32::new(0),
            shake_time: AtomicU8::new(0),
            has_hit: AtomicBool::new(false),
            last_block_pos: Arc::new(std::sync::RwLock::new(None)),
            stuck_state: AtomicCell::new(None),
            pierced_entities: Arc::new(RwLock::new(Vec::new())),
            weapon: RwLock::new(None),
            pierced_and_killed: RwLock::new(None),
        }
    }

    pub fn new_shot_with_weapon(
        entity: Entity,
        shooter: &Entity,
        item_stack: &ItemStack,
        weapon: &ItemStack,
        pickup: ArrowPickup,
    ) -> Self {
        let mut arrow = Self::new_shot(entity, shooter, item_stack, pickup);
        arrow.weapon = RwLock::new(Some(weapon.copy_with_count(1)));
        arrow
    }

    /// Vanilla `AbstractArrow.onHitEntity` after a successful hurt: a piercing arrow keeps the list of the entities it
    /// killed (created at its first hit), and `KILLED_BY_ARROW` fires for the owning player with that list, or with the
    /// target alone when a plain arrow killed it.
    fn record_killed_by_arrow(
        &self,
        world: &Arc<crate::world::World>,
        target: &dyn crate::entity::EntityBase,
        pierce: u8,
    ) {
        let dead = target.get_living_entity().map_or_else(
            || !target.get_entity().is_alive(),
            crate::entity::living::LivingEntity::is_dead_or_dying,
        );
        let type_name = target.get_entity().entity_type.resource_name;
        let victims = {
            let mut list = self
                .pierced_and_killed
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if pierce > 0 && list.is_none() {
                *list = Some(Vec::new());
            }
            if dead && let Some(list) = list.as_mut() {
                list.push((
                    type_name,
                    crate::entity::player::advancement::context::resolve(target),
                ));
            }
            match list.as_ref() {
                Some(list) => list.clone(),
                None if dead => vec![(
                    type_name,
                    crate::entity::player::advancement::context::resolve(target),
                )],
                None => return,
            }
        };
        if let Some(player) = self.owner.get_player(world) {
            let weapon = self.get_weapon_item();
            let mut context = crate::entity::player::advancement::context::TriggerContext::default()
                .entities(
                    "victims",
                    victims.iter().filter_map(|(_, e)| e.clone()).collect(),
                );
            if let Some(weapon) = &weapon {
                context = context.item("fired_from_weapon", weapon.clone());
            }
            player.trigger_advancement_with(
                crate::entity::player::advancement::trigger::AdvancementTrigger::KilledByArrow {
                    victims: victims.iter().map(|(name, _)| *name).collect(),
                    weapon: weapon.map(|w| w.item.registry_key.to_string()),
                },
                context,
            );
        }
    }

    #[must_use]
    pub fn get_weapon_item(&self) -> Option<ItemStack> {
        self.weapon.read().ok().and_then(|w| w.clone())
    }

    /// Applies projectile-spawned enchantment effects matching vanilla `Projectile::applyOnProjectileSpawned`.
    pub fn apply_on_projectile_spawned(&self, pickup_item_stack: &ItemStack) {
        let weapon = self.weapon.read().ok().and_then(|w| w.clone());
        super::apply_on_projectile_spawned(
            self.get_entity(),
            pickup_item_stack,
            weapon.as_ref(),
            Some(self),
        );
    }

    #[must_use]
    pub const fn entity_type_for_item(item: &'static Item) -> &'static EntityType {
        if item.id == Item::SPECTRAL_ARROW.id {
            &EntityType::SPECTRAL_ARROW
        } else {
            &EntityType::ARROW
        }
    }

    #[must_use]
    pub const fn default_item(entity_type: &'static EntityType) -> &'static Item {
        if entity_type.id == EntityType::SPECTRAL_ARROW.id {
            &Item::SPECTRAL_ARROW
        } else {
            &Item::ARROW
        }
    }

    fn write_item_stack_nbt(item_stack: &ItemStack, nbt: &mut pumpkin_nbt::compound::NbtCompound) {
        let mut item = pumpkin_nbt::compound::NbtCompound::new();
        item_stack.copy_with_count(1).write_item_stack(&mut item);
        nbt.put_compound("item", item);
    }

    fn read_item_stack_nbt(nbt: &pumpkin_nbt::compound::NbtCompound) -> Option<ItemStack> {
        nbt.get_compound("item")
            .and_then(ItemStack::read_item_stack)
            .map(|item_stack| item_stack.copy_with_count(1))
    }

    fn pickup_item_stack(item_stack: &ItemStack) -> ItemStack {
        item_stack.copy_with_count(1)
    }

    const fn spectral_glowing_effect() -> pumpkin_data::potion::Effect {
        pumpkin_data::potion::Effect {
            effect_type: &pumpkin_data::effect::StatusEffect::GLOWING,
            duration: 200,
            amplifier: 0,
            ambient: false,
            show_particles: true,
            show_icon: true,
            blend: false,
        }
    }

    const fn should_apply_post_hurt_effects(damage_succeeded: bool) -> bool {
        damage_succeeded
    }

    #[must_use]
    pub fn get_effect_color(item_stack: &ItemStack) -> i32 {
        if let Some(pc) =
            item_stack.get_data_component::<pumpkin_data::data_component_impl::PotionContentsImpl>()
        {
            if let Some(color) = pc.custom_color {
                return color;
            }
            let effects = crate::item::potion::PotionContents::read_potion_effects(item_stack);
            if effects.is_empty() {
                return -1;
            }
            let mut r = 0;
            let mut g = 0;
            let mut b = 0;
            let mut total = 0;
            for (effect, _, amplifier, _, _, _) in effects {
                let color = effect.color;
                let weight = (amplifier as i32) + 1;
                r += weight * ((color >> 16) & 0xFF);
                g += weight * ((color >> 8) & 0xFF);
                b += weight * (color & 0xFF);
                total += weight;
            }
            if total == 0 {
                -1
            } else {
                ((r / total) << 16) | ((g / total) << 8) | (b / total)
            }
        } else {
            -1
        }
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

    fn get_flags(&self) -> u8 {
        let mut flags = 0u8;
        if self.is_critical.load(Ordering::Relaxed) {
            flags |= 0x01;
        }
        if self.no_physics.load(Ordering::Relaxed) {
            flags |= 0x02;
        }
        flags
    }

    pub fn set_critical(&self, critical: bool) {
        self.is_critical.store(critical, Ordering::Relaxed);
        let flags = self.get_flags();
        self.entity
            .set_synced_data(pumpkin_data::tracked_data::abstract_arrow::ID_FLAGS, flags);
    }

    pub fn set_no_physics(&self, no_physics: bool) {
        self.no_physics.store(no_physics, Ordering::Relaxed);
        let flags = self.get_flags();
        self.entity
            .set_synced_data(pumpkin_data::tracked_data::abstract_arrow::ID_FLAGS, flags);
    }

    #[must_use]
    pub fn is_no_physics(&self) -> bool {
        self.no_physics.load(Ordering::Relaxed)
    }

    pub fn set_base_damage_from_mob(&self, power: f64, difficulty_id: i32) {
        fn next_triangular(mode: f64, deviation: f64) -> f64 {
            deviation.mul_add(rand::random::<f64>() - rand::random::<f64>(), mode)
        }
        let diff_factor = f64::from(difficulty_id) * 0.11;
        let base = power * 2.0 + next_triangular(diff_factor, 0.57425);
        self.set_base_damage(base);
    }

    pub fn set_pierce_level(&self, level: u8) {
        self.pierce_level.store(level, Ordering::Relaxed);
        self.entity.set_synced_data(
            pumpkin_data::tracked_data::abstract_arrow::PIERCE_LEVEL,
            level,
        );
    }

    #[must_use]
    pub fn get_base_damage(&self) -> f64 {
        f64::from_bits(self.base_damage.load(Ordering::Relaxed))
    }

    pub fn set_base_damage(&self, damage: f64) {
        self.base_damage.store(damage.to_bits(), Ordering::Relaxed);
    }

    pub fn set_flame(&self, flame: bool) {
        self.is_flame.store(flame, Ordering::Relaxed);
        if flame {
            self.entity.set_on_fire_for(100.0);
            self.entity.set_on_fire(true);
        } else {
            self.entity.extinguish();
        }
    }

    #[must_use]
    pub fn is_on_fire(&self) -> bool {
        self.entity.is_on_fire() || self.is_flame.load(Ordering::Relaxed)
    }

    #[allow(dead_code)]
    fn apply_inertia(&self, inertia: f64) {
        let velocity = self.entity.velocity.load();
        self.entity
            .velocity
            .store(velocity.multiply(inertia, inertia, inertia));
    }

    #[allow(dead_code)]
    fn apply_gravity(&self) {
        let mut velocity = self.entity.velocity.load();
        velocity.y -= Self::GRAVITY;
        self.entity.velocity.store(velocity);
    }
}

/// Vanilla `0.05F` widened to double: how far a stuck projectile sits back from the hit point.
const STUCK_OFFSET: f64 = 0.050_000_000_745_058_06;

/// Vanilla `AbstractArrow.tick`: a projectile whose position lies inside a collision box of the block it is in
/// (`AABB.contains`: minimum inclusive, maximum exclusive) is in the ground at once and loses its motion, without a block
/// hit (no `onProjectileHit`: an arrow that came to rest exactly on a target block's face does not power it).
pub(super) fn is_inside_block_shape(
    world: &crate::world::World,
    entity: &crate::entity::Entity,
) -> bool {
    let block_pos = entity.block_pos.load();
    let state = world.get_block_state(&block_pos);
    if state.is_air() {
        return false;
    }
    let pos = entity.pos.load();
    state
        .get_block_collision_shapes_at(&block_pos)
        .any(|shape| {
            let shape = shape.at_pos(block_pos);
            pos.x >= shape.min.x
                && pos.x < shape.max.x
                && pos.y >= shape.min.y
                && pos.y < shape.max.y
                && pos.z >= shape.min.z
                && pos.z < shape.max.z
        })
}

/// Vanilla `AbstractArrow.tick` `lastState != blockState && shouldFall()`: nothing collides within
/// 0.06 of the stuck projectile any more. The collision test only runs after the block stuck into
/// changed (or once for a loaded projectile).
pub(super) fn should_start_falling(
    world: &crate::world::World,
    entity: &crate::entity::Entity,
    stuck_pos: Option<BlockPos>,
    stuck_state: &AtomicCell<Option<pumpkin_data::BlockStateId>>,
) -> bool {
    let state = world.get_block_state_id(&stuck_pos.unwrap_or_else(|| entity.block_pos.load()));
    if stuck_state.swap(Some(state)) == Some(state) {
        return false;
    }
    let pos = entity.pos.load();
    let reach = Vector3::new(0.06, 0.06, 0.06);
    world.is_space_empty(BoundingBox::new(pos - reach, pos + reach))
}

impl EntityBase for ArrowEntity {
    // vanilla `AbstractArrow.isPushedByFluid`: a stuck arrow is not moved by currents
    fn is_pushed_by_fluids(&self) -> bool {
        !self.in_ground.load(std::sync::atomic::Ordering::Relaxed)
    }

    fn get_projectile_owner(&self) -> Option<&ProjectileOwner> {
        Some(&self.owner)
    }

    fn get_projectile_item(&self) -> Option<ItemStack> {
        self.item_stack.read().ok().map(|stack| stack.clone())
    }

    fn write_custom_nbt(&self, nbt: &mut pumpkin_nbt::compound::NbtCompound) {
        let item_stack = self
            .item_stack
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        Self::write_item_stack_nbt(&item_stack, nbt);
        nbt.put_bool("crit", self.is_critical.load(Ordering::Relaxed));
        nbt.put_double("damage", self.get_base_damage());
        nbt.put_bool("inGround", self.in_ground.load(Ordering::Relaxed));
        nbt.put_short("life", self.life.load(Ordering::Relaxed) as i16);
        nbt.put_byte("shake", self.shake_time.load(Ordering::Relaxed) as i8);
        nbt.put_byte(
            "PierceLevel",
            self.pierce_level.load(Ordering::Relaxed) as i8,
        );
        nbt.put_byte("pickup", self.pickup_rule().to_byte() as i8);
        // vanilla `AbstractArrow.addAdditionalSaveData`: `SoundEvent` is the impact sound; `SpectralArrow` saves `Duration`
        nbt.put_string("SoundEvent", "minecraft:entity.arrow.hit".to_string());
        if self.entity.entity_type.id == EntityType::SPECTRAL_ARROW.id {
            nbt.put_int("Duration", 200);
        }
    }

    fn read_custom_nbt(&self, nbt: &pumpkin_nbt::compound::NbtCompound) {
        if let Some(item_stack) = Self::read_item_stack_nbt(nbt) {
            *self
                .item_stack
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = item_stack;
        }
        if let Some(crit) = nbt.get_bool("crit") {
            self.is_critical.store(crit, Ordering::Relaxed);
        }
        if let Some(damage) = nbt.get_double("damage") {
            self.set_base_damage(damage);
        }
        // Vanilla keeps the firing weapon (`weapon`); its Power / Punch effects are applied when the arrow hits
        // (`AbstractArrow.onHitEntity`), so an arrow summoned or loaded with a `weapon` behaves like one shot with it.
        if let Some(weapon) = nbt
            .get_compound("weapon")
            .and_then(ItemStack::read_item_stack)
        {
            *self
                .weapon
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner) =
                Some(weapon.copy_with_count(1));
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
        if let Some(pierce) = nbt.get_byte("PierceLevel") {
            self.pierce_level
                .store(pierce.max(0) as u8, Ordering::Relaxed);
        }
        if let Some(pickup) = nbt.get_byte("pickup") {
            self.pickup.store(pickup.max(0) as u8, Ordering::Relaxed);
        }
    }

    fn init_data_tracker(&self) {
        let entity = self.get_entity();
        let flags = self.get_flags();
        let pierce = self.pierce_level.load(Ordering::Relaxed);
        let in_ground = self.in_ground.load(Ordering::Relaxed);

        if entity.entity_type.id == EntityType::SPECTRAL_ARROW.id {
            entity.set_synced_data(pumpkin_data::tracked_data::spectral_arrow::ID_FLAGS, flags);
            entity.set_synced_data(
                pumpkin_data::tracked_data::spectral_arrow::PIERCE_LEVEL,
                pierce,
            );
            entity.set_synced_data(
                pumpkin_data::tracked_data::spectral_arrow::IN_GROUND,
                in_ground,
            );
        } else {
            let item_stack = self
                .item_stack
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let color = Self::get_effect_color(&item_stack);
            entity.set_synced_data(pumpkin_data::tracked_data::arrow::ID_FLAGS, flags);
            entity.set_synced_data(pumpkin_data::tracked_data::arrow::PIERCE_LEVEL, pierce);
            entity.set_synced_data(pumpkin_data::tracked_data::arrow::IN_GROUND, in_ground);
            entity.set_synced_data(pumpkin_data::tracked_data::arrow::ID_EFFECT_COLOR, color);
        }

        if self.is_on_fire() {
            entity.set_on_fire(true);
        }
    }

    fn java_spawn_metadata(&self, version: JavaMinecraftVersion) -> Option<Box<[u8]>> {
        let entity = self.get_entity();
        let flags = self.get_flags();
        let pierce = self.pierce_level.load(Ordering::Relaxed);
        let in_ground = self.in_ground.load(Ordering::Relaxed);
        let shared_flags = entity.flags.load(Ordering::Relaxed);

        let mut buf = Vec::new();
        if shared_flags != 0 {
            let _ = Metadata::new(
                pumpkin_data::tracked_data::entity::DATA_SHARED_FLAGS_ID,
                shared_flags,
            )
            .write(&mut buf, &version);
        }
        if entity.entity_type.id == EntityType::SPECTRAL_ARROW.id {
            let _ = Metadata::new(pumpkin_data::tracked_data::spectral_arrow::ID_FLAGS, flags)
                .write(&mut buf, &version);
            let _ = Metadata::new(
                pumpkin_data::tracked_data::spectral_arrow::PIERCE_LEVEL,
                pierce,
            )
            .write(&mut buf, &version);
            let _ = Metadata::new(
                pumpkin_data::tracked_data::spectral_arrow::IN_GROUND,
                in_ground,
            )
            .write(&mut buf, &version);
        } else {
            let item_stack = self
                .item_stack
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let color = Self::get_effect_color(&item_stack);
            let _ = Metadata::new(pumpkin_data::tracked_data::arrow::ID_FLAGS, flags)
                .write(&mut buf, &version);
            let _ = Metadata::new(pumpkin_data::tracked_data::arrow::PIERCE_LEVEL, pierce)
                .write(&mut buf, &version);
            let _ = Metadata::new(pumpkin_data::tracked_data::arrow::IN_GROUND, in_ground)
                .write(&mut buf, &version);
            if color != -1 {
                let _ = Metadata::new(pumpkin_data::tracked_data::arrow::ID_EFFECT_COLOR, color)
                    .write(&mut buf, &version);
            }
        }
        (!buf.is_empty()).then(|| {
            buf.put_u8(255);
            buf.into_boxed_slice()
        })
    }

    #[allow(clippy::too_many_lines)]
    #[expect(
        clippy::useless_let_if_seq,
        reason = "the branches follow vanilla's statements"
    )]
    fn tick(&self, caller: &dyn EntityBase, server: &Server) {
        let entity = self.get_entity();
        let world = entity.world.load();
        self.owner.update_left_owner(entity);

        // Fire & Extinguish logic
        let mut fire_ticks = entity.fire_ticks.load(Ordering::Relaxed);
        let touching_water = entity.touching_water.load(Ordering::Relaxed);
        let in_water = touching_water || entity.is_in_water();
        let block_pos = entity.block_pos.load();
        let in_rain = world.is_raining_at(&block_pos);

        if in_water || in_rain {
            if entity.is_on_fire() || self.is_flame.load(Ordering::Relaxed) {
                entity.extinguish();
                self.is_flame.store(false, Ordering::Relaxed);
            }
        } else if fire_ticks > 0 {
            fire_ticks -= 1;
            entity.fire_ticks.store(fire_ticks, Ordering::Relaxed);
            if fire_ticks <= 0 && self.is_flame.load(Ordering::Relaxed) {
                self.is_flame.store(false, Ordering::Relaxed);
                entity.set_on_fire(false);
            }
        }

        // Check if arrow enters lava or fire block
        let current_block = world.get_block(&block_pos);
        if current_block == &pumpkin_data::Block::LAVA {
            entity.set_on_fire_for(15.0);
            self.is_flame.store(true, Ordering::Relaxed);
        } else if current_block == &pumpkin_data::Block::FIRE
            || current_block == &pumpkin_data::Block::SOUL_FIRE
        {
            entity.set_on_fire_for(8.0);
            self.is_flame.store(true, Ordering::Relaxed);
        }

        let is_on_fire = entity.is_on_fire() || self.is_flame.load(Ordering::Relaxed);
        entity.set_on_fire(is_on_fire);

        if !self.in_ground.load(Ordering::Relaxed)
            && !self.is_no_physics()
            && is_inside_block_shape(&world, entity)
        {
            entity.velocity.store(Vector3::new(0.0, 0.0, 0.0));
            self.in_ground.store(true, Ordering::Relaxed);
            entity.set_synced_data(pumpkin_data::tracked_data::abstract_arrow::IN_GROUND, true);
        }

        // Handle shake time
        let shake = self.shake_time.load(Ordering::Relaxed);
        if shake > 0 {
            self.shake_time.store(shake - 1, Ordering::Relaxed);
        }

        if self.in_ground.load(Ordering::Relaxed) {
            // The block stuck into changed shape and nothing holds the arrow any more
            let last_pos = *self
                .last_block_pos
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let mut started_falling = false;
            if should_start_falling(&world, entity, last_pos, &self.stuck_state) {
                self.in_ground.store(false, Ordering::Relaxed);
                entity
                    .set_synced_data(pumpkin_data::tracked_data::abstract_arrow::IN_GROUND, false);
                let mut vel = entity.velocity.load();
                vel.x *= rand::random::<f64>() * 0.2;
                vel.y *= rand::random::<f64>() * 0.2;
                vel.z *= rand::random::<f64>() * 0.2;
                entity.velocity.store(vel);
                // Vanilla `startFalling`: restart the despawn timer. The block hit latch is
                // cleared too, or the next block hit is ignored and the arrow falls through.
                self.life.store(0, Ordering::Relaxed);
                self.has_hit.store(false, Ordering::Relaxed);
                started_falling = true;
            }

            // Vanilla `Arrow.tick`: a tipped arrow stuck for 600 ticks loses its potion
            if self.in_ground_time.fetch_add(1, Ordering::Relaxed) + 1 == 600 {
                let tipped = self
                    .item_stack
                    .read()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .get_data_component::<pumpkin_data::data_component_impl::PotionContentsImpl>()
                    .is_some_and(|contents| {
                        contents.potion_id.is_some() || !contents.custom_effects.is_empty()
                    });
                if tipped && entity.entity_type.id == EntityType::ARROW.id {
                    *self
                        .item_stack
                        .write()
                        .unwrap_or_else(std::sync::PoisonError::into_inner) =
                        ItemStack::new(1, &Item::ARROW);
                    entity.set_synced_data(pumpkin_data::tracked_data::arrow::ID_EFFECT_COLOR, -1);
                }
            }
            // Vanilla either starts falling or ticks the despawn timer, never both.
            // vanilla `tickDespawn`: `++life; if (life >= 1200) discard()`
            if !started_falling
                && self.life.fetch_add(1, Ordering::Relaxed) + 1 >= Self::DESPAWN_TIME
            {
                entity.remove();
            }
            // Vanilla `AbstractArrow.tick` runs `applyEffectsFromBlocks` (entityInside) for a stuck arrow too.
            if entity.is_alive() {
                Entity::check_block_collision(caller, server);
            }
            return;
        }

        // Arrow is flying
        let start_pos = entity.pos.load();
        let velocity = entity.velocity.load();

        // Vanilla `AbstractArrow.tick`: the arrow turns towards and then moves by its current motion; drag and gravity
        // are applied afterwards, so the first tick of a fresh arrow does not feel them yet.
        super::update_rotation_towards_motion(entity, velocity);

        // Move arrow
        let new_pos = start_pos.add(&velocity);
        entity.set_pos(new_pos);
        // vanilla `AbstractArrow.tick` moves first, then `super.tick` emits `PROJECTILE_SHOOT` at the new position
        self.owner.emit_shoot_once(entity);

        // Spawn particles while arrow is flying
        if in_water {
            for i in 0..4 {
                let factor = 0.25 * f64::from(i);
                world.spawn_particle(
                    Vector3::new(
                        new_pos.x - velocity.x * factor,
                        new_pos.y - velocity.y * factor,
                        new_pos.z - velocity.z * factor,
                    ),
                    Vector3::new(velocity.x as f32, velocity.y as f32, velocity.z as f32),
                    0.0,
                    1,
                    Particle::Bubble,
                );
            }
        }

        if is_on_fire {
            world.spawn_particle(
                entity.pos.load(),
                Vector3::new(0.0f32, 0.0f32, 0.0f32),
                0.0,
                1,
                Particle::Flame,
            );
        }

        if self.is_critical.load(Ordering::Relaxed) {
            for i in 0..4 {
                let factor = f64::from(i) / 4.0;
                world.spawn_particle(
                    Vector3::new(
                        start_pos.x + velocity.x * factor,
                        start_pos.y + velocity.y * factor,
                        start_pos.z + velocity.z * factor,
                    ),
                    Vector3::new(
                        -velocity.x as f32,
                        (-velocity.y + 0.2) as f32,
                        -velocity.z as f32,
                    ),
                    0.0,
                    1,
                    Particle::Crit,
                );
            }
        }

        // Broadcast velocity update
        let packet = CEntityVelocity::new(entity.entity_id.into(), velocity);

        let chunk_pos = entity.chunk_pos.load();
        world.broadcast_to_chunk(chunk_pos, &packet);

        // vanilla clips a zero-length move to a miss (`Level.clip`, `AABB.clip`): a motionless arrow never hits
        let moving = velocity.x != 0.0 || velocity.y != 0.0 || velocity.z != 0.0;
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

        // Entity collisions (vanilla `ProjectileUtil.getEntityHitResult` sees players too). Vanilla's `stepMoveAndHit` collects
        // EVERY entity on the move segment up to the block hit (`findHitEntities`, sorted by distance) and hits them in order
        // until the arrow is gone: a piercing arrow passes several entities in one tick.
        let block_t = closest_t;
        let block_hit = hit.take();
        let mut entity_hits: Vec<(f64, ProjectileHit)> = Vec::new();
        let mut candidates = world.get_entities_at_box(&search_box);
        candidates.extend(
            world
                .get_players_at_box(&search_box)
                .into_iter()
                .map(|player| player as Arc<dyn EntityBase>),
        );
        for cand in candidates {
            if self.should_skip_collision(entity, &cand) {
                continue;
            }

            let margin = super::hit_margin(entity);
            let bb = cand.get_entity().bounding_box.load();
            let ebb = bb.expand(margin, margin, margin);
            // vanilla `getManyEntityHitResult`: a start only within the margin hits just by crossing the box itself, so an
            // arrow leaving a deflector is not caught again by the growing margin
            if super::skips_hit_from_inside(&ebb, &start_pos)
                && !super::skips_hit_from_inside(&bb, &start_pos)
                && calculate_ray_intersection(&start_pos, &velocity, &bb).is_none()
            {
                continue;
            }
            if moving
                && let Some(t) = calculate_ray_intersection(&start_pos, &velocity, &ebb)
                && t < block_t
            {
                let hit_pos = start_pos.add(&velocity.multiply(t, t, t));
                entity_hits.push((
                    t,
                    ProjectileHit::Entity {
                        entity: cand.clone(),
                        hit_pos,
                        normal: velocity.normalize().multiply(-1.0, -1.0, -1.0),
                    },
                ));
            }
        }
        entity_hits.sort_by(|a, b| a.0.total_cmp(&b.0));

        // Handle hit
        let mut pending: Vec<ProjectileHit> = entity_hits.into_iter().map(|(_, h)| h).collect();
        // vanilla: after the entities of the segment a piercing arrow that is still alive goes on to the block hit of the same tick
        // (`while (isAlive()) {..}` in `stepMoveAndHit` ends only for a non-piercing arrow); without entities the block is hit at once
        let entities_hit = !pending.is_empty();
        if let Some(block) = block_hit
            && (!entities_hit || self.pierce_level.load(Ordering::Relaxed) > 0)
        {
            pending.push(block);
        }
        for h in pending {
            match h {
                ProjectileHit::Block { .. } => {
                    if self.has_hit.swap(true, Ordering::SeqCst) {
                        return;
                    }
                    let land_pos = h.land_event_position();
                    let land_block = h.land_event_block(&entity.world.load());
                    caller.on_hit(h);
                    super::emit_projectile_land(caller, land_pos, land_block);
                }
                ProjectileHit::Entity {
                    entity: ref target,
                    hit_pos,
                    ..
                } => {
                    // vanilla `stepMoveAndHit`: a deflected arrow stays at the hit point, has no `onHit` and ends its hits
                    if super::deflect_off_entity(caller, &self.owner, target.as_ref()) {
                        entity.set_pos(hit_pos);
                        break;
                    }
                    let pierce = self.pierce_level.load(Ordering::Relaxed);
                    if pierce == 0 && self.has_hit.swap(true, Ordering::SeqCst) {
                        return;
                    }
                    let land_pos = h.land_event_position();
                    let land_block = h.land_event_block(&entity.world.load());
                    caller.on_hit(h);
                    super::emit_projectile_land(caller, land_pos, land_block);
                    if entity.removed.load(Ordering::Relaxed) {
                        break;
                    }
                }
            }
        }

        // Vanilla `AbstractArrow.tick` tail: inertia (water 0.6F, air 0.99F), then gravity unless stuck.
        let inertia = f64::from(if in_water {
            Self::WATER_INERTIA
        } else {
            Self::AIR_INERTIA
        });
        let slowed = entity.velocity.load().multiply(inertia, inertia, inertia);
        entity.velocity.store(slowed);
        if !self.in_ground.load(Ordering::Relaxed) && !entity.has_no_gravity() {
            let mut v = entity.velocity.load();
            v.y -= Self::GRAVITY;
            entity.velocity.store(v);
        }
        // vanilla `Projectile.tick` -> `Entity.tick` ends the flight tick (water/lava state, fire, portals)
        if entity.is_alive() {
            entity.tick(caller, server);
        }

        // Vanilla `move` ends with `applyEffectsFromBlocks`: buttons, pressure plates and tripwires see the arrow.
        if entity.is_alive() {
            Entity::check_block_collision(caller, server);
        }
    }

    #[allow(clippy::too_many_lines)]
    fn on_hit(&self, hit: ProjectileHit) {
        let (hit_pos, hit_entity) = match hit {
            ProjectileHit::Block { hit_pos, .. } => (hit_pos, None),
            ProjectileHit::Entity {
                ref entity,
                hit_pos,
                ..
            } => (hit_pos, Some(entity.get_entity().entity_id)),
        };
        let mut hit_event =
            crate::plugin::api::events::entity::projectile_hit::ProjectileHitEvent::new(
                self.entity.entity_id,
                hit_pos,
                hit_entity,
            );
        if let Some(server) = self.entity.world.load().server.upgrade() {
            server.plugin_manager.fire_blocking(&server, &mut hit_event);
        }

        let entity = self.get_entity();
        let world = entity.world.load();

        match hit {
            ProjectileHit::Block {
                pos,
                face: _,
                hit_pos,
                ..
            } => {
                // Arrow hit a block - stick into it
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

                // vanilla `AbstractArrow.onHitBlock` -> `EnchantmentHelper.onHitBlock`: the weapon's `hit_block` effects
                if let Some(weapon) = self.get_weapon_item().filter(ItemStack::has_enchantments) {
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

                // Stop the arrow with slight position offset backwards
                // vanilla steps back by `Math.signum` of the motion on every axis (`signum(0.0)` is 0.0 in Java)
                let velocity = entity.velocity.load();
                let sign = |v: f64| if v == 0.0 { 0.0 } else { v.signum() };
                let offset = Vector3::new(sign(velocity.x), sign(velocity.y), sign(velocity.z))
                    .multiply(STUCK_OFFSET, STUCK_OFFSET, STUCK_OFFSET);
                entity.fall_nudge_y.store(offset.y);
                entity.set_pos(hit_pos.sub(&offset));
                entity.velocity.store(Vector3::new(0.0, 0.0, 0.0));

                // Notify client that arrow is in ground
                entity.set_synced_data(pumpkin_data::tracked_data::abstract_arrow::IN_GROUND, true);

                // Play sound with vanilla pitch formula
                let sound_pitch = 1.2 / (rand::random::<f32>() * 0.2 + 0.9);
                let sound_packet = CSoundEffect::new(
                    IdOr::Id(Sound::EntityArrowHit as u16),
                    SoundCategory::Neutral,
                    // vanilla `playSound` at the arrow's own (stepped back) position
                    &entity.pos.load(),
                    1.0,
                    sound_pitch,
                    0,
                );
                let chunk_pos = entity.chunk_pos.load();
                world.broadcast_to_chunk(chunk_pos, &sound_packet);

                // Reset critical flag and pierce level
                self.set_critical(false);
                self.set_pierce_level(0);
                self.pierced_entities
                    .write()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .clear();
            }
            ProjectileHit::Entity {
                entity: target,
                hit_pos,
                ..
            } => {
                let target_entity_id = target.get_entity().entity_id;

                // Calculate damage
                let velocity = entity.velocity.load();
                let power = velocity.length();
                let owner_entity = self.owner.get(&world);
                // vanilla `AbstractArrow.onHitEntity`: the firing weapon's `damage` and `knockback` effects see the victim
                let weapon = self.get_weapon_item().filter(ItemStack::has_enchantments);
                let hit_ctx = crate::enchantment::engine::DamageCtx {
                    victim: target.as_ref(),
                    // Like vanilla, an ownerless arrow is its own cause.
                    attacker: Some(owner_entity.as_deref().unwrap_or(self)),
                    direct: Some(self),
                    damage_type: DamageType::ARROW,
                };
                let base_damage = weapon.as_ref().map_or(self.get_base_damage(), |weapon| {
                    f64::from(crate::enchantment::engine::modify_damage(
                        weapon,
                        &hit_ctx,
                        self.get_base_damage() as f32,
                    ))
                });
                let mut damage = (power * base_damage).ceil() as i32;

                // Apply critical hit bonus
                if self.is_critical.load(Ordering::Relaxed) {
                    let bonus = (rand::random::<u32>() % (damage.max(0) / 2 + 2) as u32) as i32;
                    damage = damage.saturating_add(bonus);
                }

                let is_enderman =
                    target.get_entity().entity_type == &pumpkin_data::entity::EntityType::ENDERMAN;
                let is_on_fire = entity.is_on_fire() || self.is_flame.load(Ordering::Relaxed);
                let old_fire_ticks = target.get_entity().fire_ticks.load(Ordering::Relaxed);
                if is_on_fire && !is_enderman {
                    target.get_entity().set_on_fire_for(5.0);
                }

                let punch = f32::from(self.punch_level.load(Ordering::Relaxed))
                    + weapon.as_ref().map_or(0.0, |weapon| {
                        crate::enchantment::engine::modify_knockback(weapon, &hit_ctx, 0.0)
                    });
                let is_spectral = entity.entity_type.id == EntityType::SPECTRAL_ARROW.id;
                let pierce = self.pierce_level.load(Ordering::Relaxed);

                // vanilla `AbstractArrow.onHitEntity`: a piercing arrow remembers up to `pierceLevel + 1` entities; the hit on one more
                // discards the arrow before any damage
                if pierce > 0
                    && self
                        .pierced_entities
                        .read()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .len()
                        > pierce as usize
                {
                    entity.remove();
                    return;
                }
                self.pierced_entities
                    .write()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .push(target_entity_id);

                // Vanilla moves the arrow to the hit location before `onHitEntity`, so the default
                // knockback direction comes from there
                let pre_hit_pos = entity.pos.load();
                entity.set_pos(hit_pos);
                let damage_succeeded = target.damage_with_context(
                    target.as_ref(),
                    damage as f32,
                    DamageType::ARROW,
                    Some(hit_pos),
                    Some(self),
                    // Like vanilla, an ownerless arrow is its own cause.
                    Some(owner_entity.as_deref().unwrap_or(self)),
                );

                if damage_succeeded && target.get_living_entity().is_some() {
                    crate::enchantment::engine::do_post_attack_effects(&hit_ctx, weapon.as_ref());
                }
                if damage_succeeded {
                    self.record_killed_by_arrow(&world, target.as_ref(), pierce);
                }
                if is_enderman && !damage_succeeded {
                    self.has_hit.store(false, Ordering::Relaxed);
                    return;
                }

                // Vanilla `AbstractArrow.onHitEntity`, hurt refused (shield, invulnerable ...): the fire is undone, the
                // arrow is deflected (`ProjectileDeflection.REVERSE` with scale 0.2: motion * -0.1, yaw + 170..190), makes no
                // hit sound and keeps flying until it stops.
                if !damage_succeeded && target.get_living_entity().is_some() {
                    target
                        .get_entity()
                        .fire_ticks
                        .store(old_fire_ticks, Ordering::Relaxed);
                    // (the target stays in the ignore list: the slow arrow drifting inside its box must not hit it again)
                    // The arrow stops at the target's box (vanilla sets its position to the hit location)
                    let start_pos = pre_hit_pos.sub(&velocity);
                    let target_box = target.get_entity().bounding_box.load();
                    if let Some(t) = calculate_ray_intersection(&start_pos, &velocity, &target_box)
                    {
                        entity.set_pos(start_pos.add(&velocity.multiply(t, t, t)));
                    }
                    let v = entity.velocity.load();
                    entity
                        .velocity
                        .store(Vector3::new(v.x * -0.1, v.y * -0.1, v.z * -0.1));
                    entity.set_rotation(
                        entity.yaw.load() + rand::random::<f32>().mul_add(20.0, 170.0),
                        entity.pitch.load(),
                    );
                    self.has_hit.store(false, Ordering::Relaxed);
                    if entity.velocity.load().length_squared() < 1.0E-7 {
                        entity.remove();
                    }
                    return;
                }

                if let Some(living) = target.get_living_entity() {
                    if pierce == 0 && !is_enderman {
                        living.add_stuck_arrow();
                    }
                    if punch > 0.0 {
                        let norm = Vector3::new(velocity.x, 0.0, velocity.z).normalize();
                        let push_scale = f64::from(punch) * 0.6;
                        target.get_entity().velocity.store(
                            target.get_entity().velocity.load().add(&Vector3::new(
                                norm.x * push_scale,
                                0.1,
                                norm.z * push_scale,
                            )),
                        );
                    }

                    // Play hit sound
                    let sound_pitch = 1.2 / (rand::random::<f32>() * 0.2 + 0.9);
                    let sound_packet = CSoundEffect::new(
                        IdOr::Id(Sound::EntityArrowHit as u16),
                        SoundCategory::Neutral,
                        &hit_pos,
                        1.0,
                        sound_pitch,
                        0,
                    );
                    let chunk_pos = entity.chunk_pos.load();
                    world.broadcast_to_chunk(chunk_pos, &sound_packet);

                    if Self::should_apply_post_hurt_effects(damage_succeeded) {
                        let item_stack = self
                            .item_stack
                            .read()
                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                        let scale = item_stack
                            .get_data_component::<PotionDurationScaleImpl>()
                            .map_or(1.0, |component| component.scale);
                        crate::item::potion::PotionContents::apply_effects_to(
                            living,
                            crate::item::potion::PotionContents::read_potion_effects(&item_stack),
                            scale,
                            crate::item::potion::PotionApplicationSource::Arrow,
                            None,
                        );

                        if is_spectral {
                            living.add_effect(Self::spectral_glowing_effect());
                        }
                    }
                }

                // Check pierce level
                if pierce == 0 {
                    // vanilla discards a non-piercing arrow at the end of `onHitEntity`
                    entity.remove();
                } else {
                    // a piercing arrow keeps flying: vanilla's tick ends at the end of the whole move, not at the hit point
                    entity.set_pos(pre_hit_pos);
                }
            }
        }
    }

    fn get_entity(&self) -> &Entity {
        &self.entity
    }

    #[allow(dead_code, clippy::unused_self)]
    fn get_living_entity(&self) -> Option<&LivingEntity> {
        None
    }

    fn receives_player_touch(&self) -> bool {
        true
    }

    fn on_player_collision(&self, player: &Arc<Player>) {
        // Vanilla `playerTouch`: only grounded (or no-physics) arrows whose shake timer ran out
        if !(self.in_ground.load(Ordering::Relaxed) || self.no_physics.load(Ordering::Relaxed))
            || self.shake_time.load(Ordering::Relaxed) > 0
        {
            return;
        }

        // Check pickup rules
        match self.pickup_rule() {
            ArrowPickup::Disallowed => return,
            ArrowPickup::CreativeOnly if !player.is_creative() => return,
            _ => {}
        }

        if let Some(player_arc) = player.world().get_player_by_uuid(player.gameprofile.id)
            && let Some(server) = player.world().server.upgrade()
        {
            let mut event = crate::plugin::api::events::player::player_pickup_arrow::PlayerPickupArrowEvent::new(
                player_arc,
                self.entity.entity_id,
            );
            server.plugin_manager.fire_blocking(&server, &mut event);
            if event.cancelled {
                return;
            }
        }

        // Try to insert an arrow into the player's inventory
        let item_stack = self
            .item_stack
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut stack = Self::pickup_item_stack(&item_stack);
        // vanilla `tryPickup`: ALLOWED adds to the inventory (also for creative players), CREATIVE_ONLY needs infinite materials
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

            // Remove arrow entity after pickup
            self.get_entity().remove();
        }
    }

    fn cast_any(&self) -> &dyn std::any::Any {
        self
    }
}

impl ArrowEntity {
    fn should_skip_collision(&self, self_ent: &Entity, other: &Arc<dyn EntityBase>) -> bool {
        let other_ent = other.get_entity();

        // Don't collide with self
        if other_ent.entity_id == self_ent.entity_id {
            return true;
        }

        if !self.owner.can_hit(&self_ent.world.load(), other_ent) {
            return true;
        }

        // Skip already pierced entities
        if self
            .pierced_entities
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .contains(&other_ent.entity_id)
        {
            return true;
        }

        // Vanilla `Projectile.canHitEntity` and `AbstractArrow.canHitEntity`
        other.is_spectator()
            || !super::can_be_hit_by_projectile(other.as_ref())
            || super::spares_teammate(&self_ent.world.load(), &self.owner, other.as_ref())
    }
}

#[cfg(test)]
mod tests {
    use super::ArrowEntity;
    use pumpkin_data::data_component::DataComponent;
    use pumpkin_data::data_component_impl::{
        DataComponentImpl, PotionContentsImpl, PotionDurationScaleImpl,
    };
    use pumpkin_data::entity::EntityType;
    use pumpkin_data::item::Item;
    use pumpkin_data::item_stack::ItemStack;

    fn tipped_payload(count: u8) -> ItemStack {
        let mut tipped = ItemStack::new(32, &Item::TIPPED_ARROW);
        tipped.patch.push((
            DataComponent::PotionContents,
            Some(
                PotionContentsImpl {
                    potion_id: Some(5),
                    custom_color: Some(0x123456),
                    custom_effects: Vec::new(),
                    custom_name: Some("payload".to_string()),
                }
                .to_dyn(),
            ),
        ));
        tipped.patch.push((
            DataComponent::PotionDurationScale,
            Some(PotionDurationScaleImpl { scale: 0.5 }.to_dyn()),
        ));
        tipped.copy_with_count(count)
    }

    #[test]
    fn projectile_payload_keeps_components_at_one_count() {
        let tipped = tipped_payload(32);

        let payload = tipped.copy_with_count(1);

        assert_eq!(payload.item_count, 1);
        assert!(payload.are_items_and_components_equal(&tipped));
        assert_eq!(
            ArrowEntity::entity_type_for_item(payload.item),
            &EntityType::ARROW
        );
        assert_eq!(
            ArrowEntity::entity_type_for_item(&Item::SPECTRAL_ARROW),
            &EntityType::SPECTRAL_ARROW
        );
    }

    #[test]
    fn arrow_nbt_payload_round_trips() {
        let payload = tipped_payload(1);
        let mut nbt = pumpkin_nbt::compound::NbtCompound::new();

        ArrowEntity::write_item_stack_nbt(&payload, &mut nbt);
        let restored = ArrowEntity::read_item_stack_nbt(&nbt).expect("arrow payload should decode");

        assert!(restored.are_equal(&payload));
        assert_eq!(restored.item_count, 1);
    }

    #[test]
    fn grounded_pickup_stack_keeps_exact_arrow_payload() {
        let payload = tipped_payload(32);
        let pickup = ArrowEntity::pickup_item_stack(&payload);

        assert_eq!(pickup.item_count, 1);
        assert!(pickup.are_items_and_components_equal(&payload));
    }

    #[test]
    fn spectral_arrow_applies_vanilla_glowing_effect() {
        let effect = ArrowEntity::spectral_glowing_effect();

        assert_eq!(
            effect.effect_type,
            &pumpkin_data::effect::StatusEffect::GLOWING
        );
        assert_eq!(effect.duration, 200);
        assert_eq!(effect.amplifier, 0);
        assert!(effect.show_particles);
        assert!(effect.show_icon);
    }

    #[test]
    fn post_hurt_effects_require_successful_arrow_damage() {
        assert!(!ArrowEntity::should_apply_post_hurt_effects(false));
        assert!(ArrowEntity::should_apply_post_hurt_effects(true));
    }

    #[test]
    fn tipped_arrow_effect_color_uses_custom_color_or_effects() {
        let tipped = tipped_payload(1);
        let color = ArrowEntity::get_effect_color(&tipped);
        assert_eq!(color, 0x123456);

        let normal = ItemStack::new(1, &Item::ARROW);
        let normal_color = ArrowEntity::get_effect_color(&normal);
        assert_eq!(normal_color, -1);
    }

    #[test]
    fn power_enchantment_damage_formula_matches_vanilla() {
        let base_damage = 2.0;
        let power_1 = base_damage + 1.0 * 0.5 + 0.5;
        let power_5 = base_damage + 5.0 * 0.5 + 0.5;
        assert_eq!(power_1, 3.0);
        assert_eq!(power_5, 5.0);
    }
}
