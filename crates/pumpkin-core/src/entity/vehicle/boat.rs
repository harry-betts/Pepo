use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crossbeam::atomic::AtomicCell;

use crate::entity::player::Player;
use crate::entity::{Entity, EntityBase, living::LivingEntity};
use crate::server::Server;

use pumpkin_data::damage::DamageType;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::tag::Taggable;
use pumpkin_protocol::java::client::play::Metadata;

use pumpkin_data::Block;
use pumpkin_data::fluid::Fluid;
use pumpkin_util::math::boundingbox::BoundingBox;
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::math::vector3::Vector3;

use crate::entity::vehicle::minecart::container::{self, MinecartInventory};
use crate::entity::vehicle::vehicle::VehicleEntity;
use pumpkin_inventory::Inventory;
use pumpkin_util::GameMode;
use pumpkin_util::text::TextComponent;

const FRONT_SEAT_OFFSET: f32 = 0.2;
const BACK_SEAT_OFFSET: f32 = -0.6;
const ANIMAL_SEAT_SHIFT: f32 = 0.2;

/// Vanilla `AbstractBoat.Status`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum BoatStatus {
    /// Vanilla's fields start as `null`, which is not `IN_AIR` (a boat placed in water does not snap to the surface).
    Unset,
    InWater,
    UnderWater,
    UnderFlowingWater,
    OnLand,
    InAir,
}

pub struct BoatEntity {
    pub vehicle: VehicleEntity,
    status: AtomicCell<BoatStatus>,
    old_status: AtomicCell<BoatStatus>,
    water_level: AtomicCell<f64>,
    land_friction: AtomicCell<f32>,
    last_yd: AtomicCell<f64>,
    ticks_underwater: AtomicCell<f32>,
    /// Vanilla `DATA_ID_BUBBLE_TIME`: ticks left before a bubble column throws the boat.
    bubble_time: AtomicCell<i32>,
    left_paddle_moving: AtomicBool,
    right_paddle_moving: AtomicBool,
    /// The 27 slots of a chest boat or chest raft (`AbstractChestBoat`).
    chest: Option<Arc<MinecartInventory>>,
}

impl BoatEntity {
    /// Vanilla `AbstractBoat.getDefaultGravity`.
    const DEFAULT_GRAVITY: f64 = 0.04;

    pub fn new(mut entity: Entity) -> Self {
        entity.blocks_building = true;
        let name = entity.entity_type.resource_name;
        let chest = (name.ends_with("_chest_boat") || name.ends_with("_chest_raft"))
            .then(|| Arc::new(MinecartInventory::new(27)));
        Self {
            chest,
            vehicle: VehicleEntity::new(entity),
            status: AtomicCell::new(BoatStatus::Unset),
            old_status: AtomicCell::new(BoatStatus::Unset),
            water_level: AtomicCell::new(0.0),
            land_friction: AtomicCell::new(0.0),
            last_yd: AtomicCell::new(0.0),
            ticks_underwater: AtomicCell::new(0.0),
            bubble_time: AtomicCell::new(0),
            left_paddle_moving: AtomicBool::new(false),
            right_paddle_moving: AtomicBool::new(false),
        }
    }

    /// Vanilla `getMaxPassengers`: the chest takes the second seat.
    const fn max_passengers(&self) -> usize {
        if self.chest.is_some() { 1 } else { 2 }
    }

    /// Vanilla `AbstractChestBoat.openCustomInventoryScreen`; false for a boat without a chest.
    pub fn open_chest(&self, player: &Arc<Player>) -> bool {
        let Some(inventory) = &self.chest else {
            return false;
        };
        let entity = &self.vehicle.entity;
        let title = TextComponent::translate(
            format!("entity.minecraft.{}", entity.entity_type.resource_name),
            [],
        );
        if container::open(entity, player, inventory, title, false) {
            crate::entity::mob::piglin_ai::anger_nearby_piglins(player, true);
        }
        true
    }

    pub fn set_paddles(&self, left: bool, right: bool) {
        self.left_paddle_moving.store(left, Ordering::Relaxed);
        self.right_paddle_moving.store(right, Ordering::Relaxed);

        self.vehicle.entity.send_meta_data(
            &[
                Metadata::new(pumpkin_data::tracked_data::boat::ID_PADDLE_LEFT, left),
                Metadata::new(pumpkin_data::tracked_data::boat::ID_PADDLE_RIGHT, right),
            ],
            None,
        );
    }

    fn send_wobble_metadata(&self) {
        self.vehicle.send_wobble_metadata();
    }

    /// The drag direction of a bubble column whose surface the boat sits on (vanilla `onAboveBubbleColumn`).
    fn surface_bubble_column(&self) -> Option<bool> {
        let entity = &self.vehicle.entity;
        let world = entity.world.load();
        let bb = entity.bounding_box.load();
        let y = bb.min.y.floor() as i32;
        for x in (bb.min.x.floor() as i32)..(bb.max.x.ceil() as i32) {
            for z in (bb.min.z.floor() as i32)..(bb.max.z.ceil() as i32) {
                let pos = BlockPos::new(x, y, z);
                let (block, state_id) = world.get_block_and_state_id(&pos);
                if block == &Block::BUBBLE_COLUMN && world.get_block_state(&pos.up()).is_air() {
                    return Some(
                        pumpkin_data::block_properties::BubbleColumnLikeProperties::from_state_id(
                            state_id,
                        )
                        .r#drag,
                    );
                }
            }
        }
        None
    }

    fn set_bubble_time(&self, time: i32) {
        self.bubble_time.store(time);
        self.vehicle.entity.set_synced_data(
            pumpkin_data::tracked_data::boat::ID_BUBBLE_TIME,
            pumpkin_protocol::codec::var_int::VarInt(time),
        );
    }

    /// Vanilla `AbstractBoat.tickBubbleColumn`: after 60 ticks on a column the boat is sunk (its riders thrown out) or
    /// tossed up.
    fn tick_bubble_column(&self) {
        let time = self.bubble_time.load();
        let Some(drag) = self.surface_bubble_column() else {
            if time != 0 {
                self.set_bubble_time(0);
            }
            return;
        };
        let time = if time == 0 { 59 } else { time - 1 };
        self.set_bubble_time(time);
        if time != 0 {
            return;
        }
        let entity = &self.vehicle.entity;
        // the ids first: `remove_passenger` locks the list again
        let passengers: Vec<(i32, bool)> = entity
            .passengers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .map(|p| (p.get_entity().entity_id, p.get_player().is_some()))
            .collect();
        let mut v = entity.velocity.load();
        if drag {
            v.y -= 0.7;
            for (id, _) in &passengers {
                entity.remove_passenger(*id);
            }
        } else {
            v.y = if passengers.iter().any(|(_, player)| *player) {
                2.7
            } else {
                0.6
            };
        }
        entity.velocity.store(v);
        entity.velocity_dirty.store(true, Ordering::SeqCst);
    }

    /// Water fluid (`FluidTags.WATER`) at `pos` and its height (`FluidState.getHeight`).
    fn water_at(&self, pos: &BlockPos) -> Option<(f32, bool)> {
        let world = self.vehicle.entity.world.load();
        let (fluid, state) = world.get_fluid_and_fluid_state(pos);
        if state.is_empty || !fluid.matches_type(&Fluid::WATER) {
            return None;
        }
        Some((world.get_fluid_height(pos, fluid, &state), state.is_source))
    }

    /// Vanilla `AbstractBoat.isUnderwater`.
    fn underwater_status(&self) -> Option<BoatStatus> {
        let bb = self.vehicle.entity.bounding_box.load();
        let d0 = bb.max.y + 0.001;
        let mut found = false;
        for x in (bb.min.x.floor() as i32)..(bb.max.x.ceil() as i32) {
            for y in (bb.max.y.floor() as i32)..(d0.ceil() as i32) {
                for z in (bb.min.z.floor() as i32)..(bb.max.z.ceil() as i32) {
                    if let Some((height, source)) = self.water_at(&BlockPos::new(x, y, z))
                        && d0 < f64::from(y as f32 + height)
                    {
                        if !source {
                            return Some(BoatStatus::UnderFlowingWater);
                        }
                        found = true;
                    }
                }
            }
        }
        found.then_some(BoatStatus::UnderWater)
    }

    /// Vanilla `AbstractBoat.checkInWater` (also records the water level).
    fn check_in_water(&self) -> bool {
        let bb = self.vehicle.entity.bounding_box.load();
        let mut in_water = false;
        let mut level = -f64::MAX;
        for x in (bb.min.x.floor() as i32)..(bb.max.x.ceil() as i32) {
            for y in (bb.min.y.floor() as i32)..((bb.min.y + 0.001).ceil() as i32) {
                for z in (bb.min.z.floor() as i32)..(bb.max.z.ceil() as i32) {
                    if let Some((height, _)) = self.water_at(&BlockPos::new(x, y, z)) {
                        let f = y as f32 + height;
                        level = level.max(f64::from(f));
                        in_water |= bb.min.y < f64::from(f);
                    }
                }
            }
        }
        self.water_level.store(level);
        in_water
    }

    /// Vanilla `AbstractBoat.getGroundFriction`: the mean friction of the blocks touching the underside.
    fn ground_friction(&self, caller: &dyn EntityBase) -> f32 {
        let world = self.vehicle.entity.world.load();
        let bb = self.vehicle.entity.bounding_box.load();
        let under = BoundingBox::new(
            Vector3::new(bb.min.x, bb.min.y - 0.001, bb.min.z),
            Vector3::new(bb.max.x, bb.min.y, bb.max.z),
        );
        let (i, j) = (
            under.min.x.floor() as i32 - 1,
            under.max.x.ceil() as i32 + 1,
        );
        let (k, l) = (
            under.min.y.floor() as i32 - 1,
            under.max.y.ceil() as i32 + 1,
        );
        let (i1, j1) = (
            under.min.z.floor() as i32 - 1,
            under.max.z.ceil() as i32 + 1,
        );
        let mut sum = 0.0f32;
        let mut count = 0;
        for x in i..j {
            for z in i1..j1 {
                let edges = i32::from(x == i || x == j - 1) + i32::from(z == i1 || z == j1 - 1);
                if edges == 2 {
                    continue;
                }
                for y in k..l {
                    if edges > 0 && (y == k || y == l - 1) {
                        continue;
                    }
                    let pos = BlockPos::new(x, y, z);
                    let state = world.get_block_state(&pos);
                    if Block::from_state_id(state.id) == &Block::LILY_PAD {
                        continue;
                    }
                    if state
                        .get_block_collision_shapes_at(&pos)
                        .any(|shape| shape.at_pos(pos).intersects(&under))
                    {
                        sum += Block::from_state_id(state.id).slipperiness;
                        count += 1;
                    }
                }
            }
        }
        let _ = caller;
        sum / count as f32
    }

    /// Vanilla `AbstractBoat.getStatus`.
    fn compute_status(&self, caller: &dyn EntityBase) -> BoatStatus {
        if let Some(status) = self.underwater_status() {
            self.water_level
                .store(self.vehicle.entity.bounding_box.load().max.y);
            return status;
        }
        if self.check_in_water() {
            return BoatStatus::InWater;
        }
        let friction = self.ground_friction(caller);
        if friction > 0.0 {
            self.land_friction.store(friction);
            BoatStatus::OnLand
        } else {
            BoatStatus::InAir
        }
    }

    /// Vanilla `AbstractBoat.getWaterLevelAbove`.
    fn water_level_above(&self) -> f32 {
        let bb = self.vehicle.entity.bounding_box.load();
        let (i, j) = (bb.min.x.floor() as i32, bb.max.x.ceil() as i32);
        let k = bb.max.y.floor() as i32;
        let l = (bb.max.y - self.last_yd.load()).ceil() as i32;
        let (i1, j1) = (bb.min.z.floor() as i32, bb.max.z.ceil() as i32);
        'rows: for y in k..l {
            let mut f = 0.0f32;
            for x in i..j {
                for z in i1..j1 {
                    if let Some((height, _)) = self.water_at(&BlockPos::new(x, y, z)) {
                        f = f.max(height);
                    }
                    if f >= 1.0 {
                        continue 'rows;
                    }
                }
            }
            if f < 1.0 {
                return y as f32 + f;
            }
        }
        (l + 1) as f32
    }

    /// Vanilla `AbstractBoat.floatBoat`: buoyancy, water/air/land drag.
    fn float_boat(&self) {
        let entity = &self.vehicle.entity;
        let mut gravity = -self.get_gravity();
        let mut buoyancy = 0.0f64;
        let mut friction = 0.05f32;
        let status = self.status.load();
        if self.old_status.load() == BoatStatus::InAir
            && status != BoatStatus::InAir
            && status != BoatStatus::OnLand
        {
            self.water_level.store(entity.get_y(1.0));
            let height =
                f64::from(self.water_level_above() - entity.entity_dimension.load().height) + 0.101;
            let pos = entity.pos.load();
            let shifted = entity
                .bounding_box
                .load()
                .shift(Vector3::new(0.0, height - pos.y, 0.0));
            if entity.world.load().is_space_empty(shifted) {
                entity.set_pos(Vector3::new(pos.x, height, pos.z));
                let v = entity.velocity.load();
                entity.velocity.store(Vector3::new(v.x, 0.0, v.z));
                self.last_yd.store(0.0);
            }
            self.status.store(BoatStatus::InWater);
            return;
        }
        match status {
            BoatStatus::InWater => {
                buoyancy = (self.water_level.load() - entity.pos.load().y)
                    / f64::from(entity.entity_dimension.load().height);
                friction = 0.9;
            }
            BoatStatus::UnderFlowingWater => {
                gravity = -7.0E-4;
                friction = 0.9;
            }
            BoatStatus::UnderWater => {
                buoyancy = f64::from(0.01f32);
                friction = 0.45;
            }
            BoatStatus::InAir => friction = 0.9,
            BoatStatus::Unset => {}
            BoatStatus::OnLand => {
                friction = self.land_friction.load();
                if self
                    .get_controlling_passenger()
                    .is_some_and(|passenger| passenger.get_player().is_some())
                {
                    self.land_friction.store(self.land_friction.load() / 2.0);
                }
            }
        }
        let v = entity.velocity.load();
        entity.velocity.store(Vector3::new(
            v.x * f64::from(friction),
            v.y + gravity,
            v.z * f64::from(friction),
        ));
        if buoyancy > 0.0 {
            let v = entity.velocity.load();
            entity.velocity.store(Vector3::new(
                v.x,
                (v.y + buoyancy * (Self::DEFAULT_GRAVITY / 0.65)) * 0.75,
                v.z,
            ));
        }
    }
}

impl EntityBase for BoatEntity {
    fn passenger_attachment_point(
        &self,
        passenger: &dyn EntityBase,
        index: usize,
    ) -> Option<Vector3<f64>> {
        let entity = self.get_entity();
        let seats = entity.entity_type.boat?;
        let mut offset = seats.single_passenger_x_offset;
        let passenger_count = entity
            .passengers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .len();
        if passenger_count > 1 {
            offset = if index == 0 {
                FRONT_SEAT_OFFSET
            } else {
                BACK_SEAT_OFFSET
            };
            if passenger
                .get_mob()
                .and_then(|mob| mob.as_animal())
                .is_some()
            {
                offset += ANIMAL_SEAT_SHIFT;
            }
        }
        Some(crate::entity::attachment_point(
            [0.0, seats.ride_height, f64::from(offset)],
            1.0,
            entity.yaw.load(),
        ))
    }

    fn get_controlling_passenger(&self) -> Option<Arc<dyn EntityBase>> {
        self.get_entity()
            .passengers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .first()
            .filter(|passenger| passenger.get_living_entity().is_some())
            .cloned()
    }

    fn get_entity(&self) -> &Entity {
        &self.vehicle.entity
    }

    /// Vanilla `AbstractChestBoat.addAdditionalSaveData`: `Items` or `LootTable`.
    fn write_custom_nbt(&self, nbt: &mut pumpkin_nbt::compound::NbtCompound) {
        if let Some(chest) = &self.chest {
            chest.write_nbt(nbt);
        }
    }

    fn read_custom_nbt(&self, nbt: &pumpkin_nbt::compound::NbtCompound) {
        if let Some(chest) = &self.chest {
            chest.read_nbt(nbt);
        }
    }

    fn get_container_inventory(&self) -> Option<Arc<dyn Inventory>> {
        self.chest.as_ref().map(|chest| {
            let inventory: Arc<dyn Inventory> = chest.clone();
            inventory
        })
    }

    fn get_slot_inventory(&self) -> Option<(usize, Arc<dyn Inventory>)> {
        self.get_container_inventory()
            .map(|inventory| (0, inventory))
    }

    fn get_living_entity(&self) -> Option<&LivingEntity> {
        None
    }

    fn get_gravity(&self) -> f64 {
        // vanilla `Entity.getGravity`: 0 with `NoGravity`
        if self.vehicle.entity.has_no_gravity() {
            0.0
        } else {
            Self::DEFAULT_GRAVITY
        }
    }

    fn tick(&self, caller: &dyn EntityBase, server: &Server) {
        // Vanilla `AbstractBoat.tick`: status first, then `VehicleEntity.tick` / `Entity.tick`, then (for an
        // uncontrolled boat) buoyancy and the move. Paddling/steering is client-simulated and not modelled here.
        self.old_status.store(self.status.load());
        self.status.store(self.compute_status(caller));
        self.vehicle.tick();
        self.vehicle.entity.tick(caller, server);
        self.tick_bubble_column();
        let unmanned = self
            .vehicle
            .entity
            .passengers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .all(|passenger| passenger.get_player().is_none());
        // Vanilla `isControlledByLocalInstance`: only a player passenger (client simulated) takes the boat's physics
        // away from the server; a mob riding it does not.
        if unmanned {
            self.float_boat();
            let velocity = self.vehicle.entity.velocity.load();
            self.vehicle.entity.move_entity(caller, velocity);
            self.vehicle.entity.tick_block_collisions(caller);
        } else {
            // Vanilla `AbstractBoat.tick`: a boat steered by a client keeps no server-side motion.
            self.vehicle
                .entity
                .velocity
                .store(Vector3::new(0.0, 0.0, 0.0));
        }

        // vanilla `AbstractBoat.tick`: every pushable entity in the box inflated by (0.2, -0.01, 0.2) is pushed apart
        // (`this.push(entity)`), except that a living entity narrower than the boat boards it when the boat has a free seat
        // and is not steered by a player (`startRiding`, refused for 60 ticks after a dismount: nothing is pushed then)
        let own_id = self.vehicle.entity.entity_id;
        let push_box = self.vehicle.entity.bounding_box.load().expand(
            0.200_000_002_98,
            -0.009_999_999_776_482_582,
            0.200_000_002_98,
        );
        let world = self.vehicle.entity.world.load();
        for other in world.get_all_at_box(&push_box) {
            if other.get_entity().entity_id == own_id
                || other.is_spectator()
                || !other.is_pushable()
            {
                continue;
            }
            let controlled_by_player = self
                .vehicle
                .entity
                .passengers
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .iter()
                .any(|p| p.get_player().is_some());
            let other_entity = other.get_entity();
            if !controlled_by_player {
                let (seats_used, is_passenger_here) = {
                    let passengers = self
                        .vehicle
                        .entity
                        .passengers
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    (
                        passengers.len(),
                        passengers
                            .iter()
                            .any(|p| p.get_entity().entity_id == other_entity.entity_id),
                    )
                };
                if is_passenger_here {
                    continue;
                }
                if seats_used < self.max_passengers()
                    && !other_entity.has_vehicle()
                    && other_entity.entity_dimension.load().width
                        < self.vehicle.entity.entity_dimension.load().width
                    && other.get_living_entity().is_some()
                    && !other_entity.entity_type.has_tag(
                        &pumpkin_data::tag::EntityType::MINECRAFT_CANNOT_BE_PUSHED_ONTO_BOATS,
                    )
                {
                    if !other_entity.is_sneaking()
                        && other_entity.riding_cooldown.load(Ordering::Relaxed) <= 0
                        && let Some(vehicle) = world.get_entity_by_id(own_id)
                    {
                        self.vehicle.entity.add_passenger(vehicle, other.clone());
                    }
                    continue;
                }
            }
            caller.push(other.as_ref());
        }

        let underwater = self.ticks_underwater.load();
        if self.vehicle.entity.touching_water.load(Ordering::Relaxed) {
            self.ticks_underwater.store((underwater + 1.0).min(60.0));
        } else if underwater > 0.0 {
            self.ticks_underwater.store((underwater - 1.0).max(0.0));
        }
    }

    fn init_data_tracker(&self) {
        self.send_wobble_metadata();
    }

    fn can_hit(&self) -> bool {
        self.vehicle.entity.is_alive()
    }

    fn is_collidable(&self, _entity: Option<Box<dyn EntityBase>>) -> bool {
        true
    }

    fn damage_with_context(
        &self,
        _caller: &dyn EntityBase,
        amount: f32,
        damage_type: DamageType,
        _position: Option<Vector3<f64>>,
        source: Option<&dyn EntityBase>,
        cause: Option<&dyn EntityBase>,
    ) -> bool {
        // vanilla `VehicleEntity.hurtServer`
        if self.vehicle.entity.is_invulnerable_to(&damage_type, cause) {
            return false;
        }
        let was_alive = self.vehicle.entity.is_alive();
        let damaged = self.vehicle.damage_with_context(amount, source);

        // vanilla `AbstractChestBoat.remove` / `chestVehicleDestroyed`
        if let Some(chest) = &self.chest
            && was_alive
            && self.vehicle.entity.is_removed()
            // since 26.4 the contents stay put without `entity_drops`
            && self.vehicle.entity.world.load().level_info.load().game_rules.entity_drops
            && chest.claim_drops()
        {
            let world = self.vehicle.entity.world.load_full();
            chest.unpack_loot(&crate::world::loot::LootContextParameters {
                world: Some(&world),
                position: Some(self.vehicle.entity.pos.load()),
                ..Default::default()
            });
            let inventory: Arc<dyn Inventory> = chest.clone();
            world.scatter_inventory(&self.vehicle.entity.block_pos.load(), &inventory);

            if world.level_info.load().game_rules.entity_drops
                && let Some(player) = source
                    .and_then(EntityBase::get_player)
                    .filter(|player| player.gamemode.load() != GameMode::Creative)
                    .and_then(|player| world.get_player_by_id(player.entity_id()))
            {
                crate::entity::mob::piglin_ai::anger_nearby_piglins(&player, true);
            }
        }

        damaged
    }

    fn interact(&self, player: &Arc<Player>, item_stack: &mut ItemStack) -> bool {
        // Vanilla `Entity.interact`: shears cut the leashes first
        if item_stack.item.id == pumpkin_data::item::Item::SHEARS.id
            && crate::item::items::shears::shear_off_all_leashes(self, player.sound_source())
        {
            let _ = player.damage_item_stack(item_stack, 1);
            return true;
        }
        let sneaking = player.get_entity().is_sneaking();
        let seats_full = self
            .vehicle
            .entity
            .passengers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .len()
            >= self.max_passengers();

        // vanilla `AbstractBoat.interact`: board unless sneaking, out of control or full
        if !sneaking
            && !seats_full
            && self.ticks_underwater.load() < 60.0
            && !player.get_entity().has_vehicle()
        {
            let world = self.vehicle.entity.world.load();
            if let Some(vehicle) = world.get_entity_by_id(self.vehicle.entity.entity_id)
                && let Some(passenger) = world.get_player_by_id(player.entity_id())
            {
                self.vehicle
                    .entity
                    .add_passenger(vehicle, passenger as Arc<dyn EntityBase>);
                return true;
            }
        }

        // vanilla `AbstractChestBoat.interact`: otherwise the chest opens
        (sneaking || seats_full) && self.open_chest(player)
    }

    fn set_paddle_state(&self, left: bool, right: bool) {
        self.set_paddles(left, right);
    }
    fn cast_any(&self) -> &dyn std::any::Any {
        self
    }

    fn is_pushable(&self) -> bool {
        true
    }
}
