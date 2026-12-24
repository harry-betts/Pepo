mod chest;
pub(super) mod container;
mod furnace;
mod hopper;
mod rideable;
mod tnt;

use std::sync::Arc;
use std::sync::atomic::Ordering;

use pumpkin_protocol::java::server::play::SPlayerInput;
use rand::RngExt;

use crate::{
    entity::{Entity, EntityBase, living::LivingEntity, player::Player},
    server::Server,
};
use pumpkin_data::Block;
use pumpkin_data::block_properties::PoweredRailLikeProperties;
use pumpkin_data::damage::DamageType;
use pumpkin_data::entity::EntityType;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::tag::{self, Taggable};
use pumpkin_inventory::Inventory;
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_util::GameMode;
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::math::vector3::Vector3;

use crate::block::entities::{
    BlockEntity, command_block::CommandBlockEntity, mob_spawner::MobSpawnerBlockEntity,
};
use crate::entity::vehicle::vehicle::VehicleEntity;
use chest::ChestMinecart;
use container::MinecartInventory;
use furnace::FurnaceMinecart;
use hopper::HopperMinecart;
use rideable::RideableMinecart;
use tnt::TntMinecart;

const fn get_exits(
    shape: pumpkin_data::block_properties::RailShape,
) -> (Vector3<f64>, Vector3<f64>) {
    use pumpkin_data::block_properties::RailShape;
    match shape {
        RailShape::NorthSouth => (Vector3::new(0.0, 0.0, -1.0), Vector3::new(0.0, 0.0, 1.0)),
        RailShape::EastWest => (Vector3::new(-1.0, 0.0, 0.0), Vector3::new(1.0, 0.0, 0.0)),
        RailShape::AscendingEast => (Vector3::new(-1.0, -1.0, 0.0), Vector3::new(1.0, 0.0, 0.0)),
        RailShape::AscendingWest => (Vector3::new(-1.0, 0.0, 0.0), Vector3::new(1.0, -1.0, 0.0)),
        RailShape::AscendingNorth => (Vector3::new(0.0, 0.0, -1.0), Vector3::new(0.0, -1.0, 1.0)),
        RailShape::AscendingSouth => (Vector3::new(0.0, -1.0, -1.0), Vector3::new(0.0, 0.0, 1.0)),
        RailShape::SouthEast => (Vector3::new(0.0, 0.0, 1.0), Vector3::new(1.0, 0.0, 0.0)),
        RailShape::SouthWest => (Vector3::new(0.0, 0.0, 1.0), Vector3::new(-1.0, 0.0, 0.0)),
        RailShape::NorthWest => (Vector3::new(0.0, 0.0, -1.0), Vector3::new(-1.0, 0.0, 0.0)),
        RailShape::NorthEast => (Vector3::new(0.0, 0.0, -1.0), Vector3::new(1.0, 0.0, 0.0)),
    }
}

fn is_rail_block(block: &Block) -> bool {
    block.id == Block::RAIL.id
        || block.id == Block::POWERED_RAIL.id
        || block.id == Block::DETECTOR_RAIL.id
        || block.id == Block::ACTIVATOR_RAIL.id
}

fn rail_shape(
    block: &Block,
    state_id: pumpkin_data::BlockStateId,
) -> pumpkin_data::block_properties::RailShape {
    use pumpkin_data::block_properties::{RailLikeProperties, RailShape, RailShapeStraight};
    if block.id == Block::RAIL.id {
        RailLikeProperties::from_state_id(state_id).shape
    } else {
        match PoweredRailLikeProperties::from_state_id(state_id).shape {
            RailShapeStraight::NorthSouth => RailShape::NorthSouth,
            RailShapeStraight::EastWest => RailShape::EastWest,
            RailShapeStraight::AscendingEast => RailShape::AscendingEast,
            RailShapeStraight::AscendingWest => RailShape::AscendingWest,
            RailShapeStraight::AscendingNorth => RailShape::AscendingNorth,
            RailShapeStraight::AscendingSouth => RailShape::AscendingSouth,
        }
    }
}

/// Vanilla `OldMinecartBehavior.getPos`: the point on the rail under `(x, y, z)`.
fn rail_pos(world: &crate::world::World, x: f64, y: f64, z: f64) -> Option<Vector3<f64>> {
    let xt = x.floor() as i32;
    let mut yt = y.floor() as i32;
    let zt = z.floor() as i32;
    if is_rail_block(world.get_block(&BlockPos(Vector3::new(xt, yt - 1, zt)))) {
        yt -= 1;
    }
    let (block, state_id) = world.get_block_and_state_id(&BlockPos(Vector3::new(xt, yt, zt)));
    if !is_rail_block(block) {
        return None;
    }
    let (e0, e1) = get_exits(rail_shape(block, state_id));
    let xa = f64::from(xt) + 0.5 + e0.x * 0.5;
    let ya = f64::from(yt) + 0.0625 + e0.y * 0.5;
    let za = f64::from(zt) + 0.5 + e0.z * 0.5;
    let xb = f64::from(xt) + 0.5 + e1.x * 0.5;
    let yb = f64::from(yt) + 0.0625 + e1.y * 0.5;
    let zb = f64::from(zt) + 0.5 + e1.z * 0.5;
    let xd = xb - xa;
    let yd = (yb - ya) * 2.0;
    let zd = zb - za;
    let progress = if xd == 0.0 {
        z - f64::from(zt)
    } else if zd == 0.0 {
        x - f64::from(xt)
    } else {
        ((x - xa) * xd + (z - za) * zd) * 2.0
    };
    let mut ny = ya + yd * progress;
    if yd < 0.0 {
        ny += 1.0;
    } else if yd > 0.0 {
        ny += 0.5;
    }
    Some(Vector3::new(xa + xd * progress, ny, za + zd * progress))
}

pub struct MinecartEntity {
    stored: std::sync::Mutex<NbtCompound>,
    pub vehicle: VehicleEntity,
    kind: MinecartKind,
    /// Vanilla `AbstractMinecart.onRails`, refreshed each tick.
    on_rails: std::sync::atomic::AtomicBool,
    /// Vanilla `AbstractMinecart.flipped` (`FlippedRotation`): the cart faces the opposite way along its track.
    flipped: std::sync::atomic::AtomicBool,
    /// `MinecartCommandBlock.lastActivated`: the game time of the last activator rail run of the command.
    last_activated: std::sync::atomic::AtomicI64,
    /// The spawner logic of a spawner minecart (`MinecartSpawner.spawner`), built from `stored` when it first ticks.
    spawner: std::sync::Mutex<Option<MobSpawnerBlockEntity>>,
}

enum MinecartKind {
    Rideable(RideableMinecart),
    Chest(ChestMinecart),
    Furnace(FurnaceMinecart),
    Hopper(HopperMinecart),
    Tnt(TntMinecart),
    Other,
}

/// Keys that a command block / spawner minecart keeps through save and load (vanilla `MinecartCommandBlock` and
/// `MinecartSpawner` -> `BaseSpawner`). The cart does not run the command or spawn mobs yet; its settings round-trip.
const COMMAND_BLOCK_KEYS: [&str; 3] = ["Command", "TrackOutput", "LastOutput"];
const SPAWNER_KEYS: [&str; 9] = [
    "Delay",
    "MinSpawnDelay",
    "MaxSpawnDelay",
    "SpawnCount",
    "MaxNearbyEntities",
    "RequiredPlayerRange",
    "SpawnRange",
    "SpawnData",
    "SpawnPotentials",
];

impl MinecartEntity {
    fn max_speed(&self) -> f64 {
        let in_water = self.vehicle.entity.is_in_water();
        let base = if in_water { 0.2 } else { 0.4 };
        // Vanilla `MinecartFurnace.getMaxSpeed`: 0.75 of the base speed in water, 0.5 otherwise.
        if matches!(self.kind, MinecartKind::Furnace(_)) {
            base * if in_water { 0.75 } else { 0.5 }
        } else {
            base
        }
    }

    fn has_passengers_now(&self) -> bool {
        self.vehicle
            .entity
            .passengers
            .try_lock()
            .is_ok_and(|p| !p.is_empty())
    }

    /// Vanilla `AbstractMinecart.comeOffTrack`.
    /// Vanilla `OldMinecartBehavior.tick`: the pitch is level and the yaw follows the movement of this tick, flipping
    /// the cart when that would turn it around (almost) completely.
    fn update_rotation(&self, yaw_o: f32, last_pos: Vector3<f64>) {
        let entity = &self.vehicle.entity;
        entity.pitch.store(0.0);
        let pos = entity.pos.load();
        let dx = last_pos.x - pos.x;
        let dz = last_pos.z - pos.z;
        if dx * dx + dz * dz > 0.001 {
            let mut yaw = (pumpkin_util::math::atan2(dz, dx) * 180.0 / std::f64::consts::PI) as f32;
            if self.flipped.load(Ordering::Relaxed) {
                yaw += 180.0;
            }
            entity.yaw.store(yaw);
        }
        let delta = f64::from(pumpkin_util::math::wrap_degrees(entity.yaw.load() - yaw_o));
        if !(-170.0..170.0).contains(&delta) {
            entity.yaw.store(entity.yaw.load() + 180.0);
            self.flipped.fetch_xor(true, Ordering::Relaxed);
        }
        entity.pitch.store(entity.pitch.load() % 360.0);
        entity.yaw.store(entity.yaw.load() % 360.0);
    }

    fn come_off_track(&self, caller: &dyn EntityBase) {
        let entity = &self.vehicle.entity;
        let max = self.max_speed();
        let mut v = entity.velocity.load();
        v.x = v.x.clamp(-max, max);
        v.z = v.z.clamp(-max, max);
        if entity.on_ground.load(Ordering::Relaxed) {
            v = v.multiply(0.5, 0.5, 0.5);
        }
        entity.velocity.store(v);
        self.move_entity(caller, v);
        if !entity.on_ground.load(Ordering::Relaxed) {
            let drag = f64::from(0.95f32);
            entity
                .velocity
                .store(entity.velocity.load().multiply(drag, drag, drag));
        }
    }

    /// `MinecartSpawner.tick` -> `BaseSpawner.serverTick(level, blockPosition())`.
    fn tick_spawner(&self) {
        let entity = &self.vehicle.entity;
        let world = entity.world.load_full();
        let pos = BlockPos::floored_v(entity.pos.load());
        let Ok(mut guard) = self.spawner.lock() else {
            return;
        };
        if guard.is_none() {
            let stored = self
                .stored
                .lock()
                .map(|stored| stored.clone())
                .unwrap_or_default();
            *guard = Some(MobSpawnerBlockEntity::from_nbt(&stored, pos));
        }
        if let Some(spawner) = guard.as_mut() {
            spawner.position = pos;
            spawner
                .owner_entity_id
                .store(entity.entity_id, Ordering::Relaxed);
            spawner.tick(&world);
        }
    }

    /// `MinecartCommandBlock.activateMinecart`: a powered activator rail runs the command, at most every 4 ticks.
    fn activate_command_block(&self, world: &Arc<crate::world::World>) {
        // vanilla compares the entity's own `tickCount`, so a fresh cart waits for its fourth tick
        let now = i64::from(self.vehicle.entity.tick_count.load(Ordering::Relaxed));
        if now - self.last_activated.load(Ordering::Relaxed) < 4 {
            return;
        }
        self.last_activated.store(now, Ordering::Relaxed);
        self.perform_command(world);
    }

    /// `BaseCommandBlock.performCommand` for the minecart: `SuccessCount` and `LastOutput` are updated.
    fn perform_command(&self, world: &Arc<crate::world::World>) {
        let (command, track_output) = {
            let Ok(stored) = self.stored.lock() else {
                return;
            };
            (
                stored.get_string("Command").unwrap_or("").to_string(),
                stored.get_bool("TrackOutput").unwrap_or(true),
            )
        };
        let output = Arc::new(CommandBlockEntity::new(
            BlockPos::floored_v(self.vehicle.entity.pos.load()),
            track_output,
            false,
        ));
        if world.level_info.load().game_rules.command_blocks_work
            && !command.is_empty()
            && let Some(server) = world.server.upgrade()
        {
            let entity = &self.vehicle.entity;
            let name = (**entity.custom_name.load())
                .clone()
                .unwrap_or_else(|| pumpkin_util::text::TextComponent::text("@"));
            let source = crate::command::CommandSource::new(
                crate::command::CommandSender::CommandBlock(output.clone(), world.clone()),
                world.clone(),
                world.get_entity_by_id(entity.entity_id),
                entity.pos.load(),
                pumpkin_util::math::vector2::Vector2::new(entity.pitch.load(), entity.yaw.load()),
                name.clone().get_text(),
                name,
                server.clone(),
            );
            server
                .command_dispatcher
                .load()
                .handle_command(&source, &command);
        }
        if let Ok(mut stored) = self.stored.lock() {
            stored.put_int(
                "SuccessCount",
                output.success_count.load(Ordering::SeqCst).cast_signed(),
            );
            let last = output
                .last_output
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clone();
            if track_output && !last.is_empty() {
                stored.put_string("LastOutput", last);
            }
        }
    }

    /// `ServerboundSetCommandMinecartPacket`: the command and whether its output is tracked.
    pub fn set_command(&self, command: &str, track_output: bool) {
        if let Ok(mut stored) = self.stored.lock() {
            stored.put_string("Command", command.to_string());
            stored.put_bool("TrackOutput", track_output);
            if !track_output {
                stored.child_tags.remove("LastOutput");
            }
        }
    }

    /// Vanilla `Minecart.activateMinecart` on a powered activator rail: eject the passengers and wobble. Vanilla calls it after
    /// `moveAlongTrack` of the same tick (with the rail block found before the move).
    fn activate_rideable(&self) {
        // the guard must be released before `remove_passenger` locks the passenger list again
        let p_ids: Vec<i32> = self
            .vehicle
            .entity
            .passengers
            .try_lock()
            .map(|passengers| {
                passengers
                    .iter()
                    .map(|p| p.get_entity().entity_id)
                    .collect()
            })
            .unwrap_or_default();
        if !p_ids.is_empty() {
            let world = self.vehicle.entity.world.load();
            let vid = self.vehicle.entity.entity_id;
            if let Some(v) = world.get_entity_by_id(vid) {
                for pid in p_ids {
                    v.get_entity().remove_passenger(pid);
                }
            }
        }
        if self.vehicle.get_hurt_time() == 0 {
            self.vehicle.set_hurt_dir(-self.vehicle.get_hurt_dir());
            self.vehicle.set_hurt_time(10);
            self.vehicle.set_damage(50.0);
            self.vehicle.send_wobble_metadata();
        }
    }

    /// Vanilla `OldMinecartBehavior.moveAlongTrack`.
    #[allow(clippy::too_many_lines)]
    fn move_along_track(
        &self,
        caller: &dyn EntityBase,
        block_pos: BlockPos,
        block: &Block,
        state_id: pumpkin_data::BlockStateId,
    ) {
        use pumpkin_data::block_properties::RailShape;

        let entity = &self.vehicle.entity;
        let world = entity.world.load();
        let (bx, by, bz) = (block_pos.0.x, block_pos.0.y, block_pos.0.z);
        let shape = rail_shape(block, state_id);
        let pos = entity.pos.load();
        let old_pos = rail_pos(&world, pos.x, pos.y, pos.z);

        let mut y = f64::from(by);
        let is_powered_rail = block.id == Block::POWERED_RAIL.id;
        let power_rail =
            is_powered_rail && PoweredRailLikeProperties::from_state_id(state_id).powered;
        let mut halt = is_powered_rail && !power_rail;

        let mut slide = 0.007_812_5;
        if entity.is_in_water() {
            slide *= 0.2;
        }
        let mut v = entity.velocity.load();
        match shape {
            RailShape::AscendingEast => {
                v.x -= slide;
                y += 1.0;
            }
            RailShape::AscendingWest => {
                v.x += slide;
                y += 1.0;
            }
            RailShape::AscendingNorth => {
                v.z += slide;
                y += 1.0;
            }
            RailShape::AscendingSouth => {
                v.z -= slide;
                y += 1.0;
            }
            _ => {}
        }

        let (e0, e1) = get_exits(shape);
        let mut xd = e1.x - e0.x;
        let mut zd = e1.z - e0.z;
        let dd = xd.hypot(zd);
        if v.x * xd + v.z * zd < 0.0 {
            xd = -xd;
            zd = -zd;
        }
        let pow = v.x.hypot(v.z).min(2.0);
        v = Vector3::new(pow * xd / dd, v.y, pow * zd / dd);
        entity.velocity.store(v);

        // A rider pushing in a direction nudges a (nearly) stopped cart.
        if let Ok(passengers) = entity.passengers.try_lock()
            && let Some(passenger) = passengers.first()
            && let Some(player) = passenger.get_player()
        {
            let input = player.last_input.load(Ordering::Relaxed);
            let yaw = f64::from(player.get_entity().yaw.load()).to_radians();
            let (sin, cos) = yaw.sin_cos();
            let mut intent = Vector3::new(0.0, 0.0, 0.0);
            if input & SPlayerInput::FORWARD != 0 {
                intent.x += -sin;
                intent.z += cos;
            }
            if input & SPlayerInput::BACKWARD != 0 {
                intent.x += sin;
                intent.z -= cos;
            }
            if input & SPlayerInput::LEFT != 0 {
                intent.x += cos;
                intent.z += sin;
            }
            if input & SPlayerInput::RIGHT != 0 {
                intent.x -= cos;
                intent.z -= sin;
            }
            if intent.length_squared() > 0.0 {
                let norm = intent.normalize();
                let cur = entity.velocity.load();
                if cur.horizontal_length_squared() < 0.01 {
                    entity.velocity.store(cur.add(&Vector3::new(
                        norm.x * 0.001,
                        0.0,
                        norm.z * 0.001,
                    )));
                    halt = false;
                }
            }
        }

        if halt {
            let cur = entity.velocity.load();
            if cur.horizontal_length() < 0.03 {
                entity.velocity.store(Vector3::new(0.0, 0.0, 0.0));
            } else {
                entity.velocity.store(cur.multiply(0.5, 0.0, 0.5));
            }
        }

        let xa = f64::from(bx) + 0.5 + e0.x * 0.5;
        let za = f64::from(bz) + 0.5 + e0.z * 0.5;
        let xb = f64::from(bx) + 0.5 + e1.x * 0.5;
        let zb = f64::from(bz) + 0.5 + e1.z * 0.5;
        let xd = xb - xa;
        let zd = zb - za;
        let progress = if xd == 0.0 {
            pos.z - f64::from(bz)
        } else if zd == 0.0 {
            pos.x - f64::from(bx)
        } else {
            ((pos.x - xa) * xd + (pos.z - za) * zd) * 2.0
        };
        entity.set_pos(Vector3::new(xa + xd * progress, y, za + zd * progress));

        let factor = if self.has_passengers_now() { 0.75 } else { 1.0 };
        let max = self.max_speed();
        let cur = entity.velocity.load();
        let motion_x = (factor * cur.x).clamp(-max, max);
        let motion_z = (factor * cur.z).clamp(-max, max);
        if motion_x != 0.0 || motion_z != 0.0 {
            self.move_entity(caller, Vector3::new(motion_x, 0.0, motion_z));
        }

        let p = entity.pos.load();
        let fx = p.x.floor() as i32 - bx;
        let fz = p.z.floor() as i32 - bz;
        if e0.y != 0.0 && fx == e0.x as i32 && fz == e0.z as i32 {
            entity.set_pos(Vector3::new(p.x, p.y + e0.y, p.z));
        } else if e1.y != 0.0 && fx == e1.x as i32 && fz == e1.z as i32 {
            entity.set_pos(Vector3::new(p.x, p.y + e1.y, p.z));
        }

        // `applyNaturalSlowdown` (furnace and container carts override it).
        let cur = entity.velocity.load();
        let mut next = if let MinecartKind::Furnace(minecart) = &self.kind {
            minecart.velocity(entity, cur)
        } else if let Some(inventory) = self.container() {
            container::velocity(entity, inventory, cur)
        } else {
            let slowdown = if self.has_passengers_now() {
                0.997
            } else {
                0.96
            };
            let mut n = cur.multiply(slowdown, 0.0, slowdown);
            if entity.is_in_water() {
                let w = f64::from(0.95f32);
                n = n.multiply(w, w, w);
            }
            n
        };
        if next.length_squared() < 1.0e-12 {
            next = Vector3::new(0.0, 0.0, 0.0);
        }
        entity.velocity.store(next);

        let p = entity.pos.load();
        if let (Some(new_pos), Some(old_pos)) = (rail_pos(&world, p.x, p.y, p.z), old_pos) {
            let speed_adjust = (old_pos.y - new_pos.y) * 0.05;
            let m = entity.velocity.load();
            let speed = m.horizontal_length();
            if speed > 0.0 {
                let f = (speed + speed_adjust) / speed;
                entity.velocity.store(m.multiply(f, 1.0, f));
            }
            let p = entity.pos.load();
            entity.set_pos(Vector3::new(p.x, new_pos.y, p.z));
        }

        let p = entity.pos.load();
        let nbx = p.x.floor() as i32;
        let nbz = p.z.floor() as i32;
        if nbx != bx || nbz != bz {
            let m = entity.velocity.load();
            let s = m.horizontal_length();
            entity.velocity.store(Vector3::new(
                s * f64::from(nbx - bx),
                m.y,
                s * f64::from(nbz - bz),
            ));
        }

        if power_rail {
            let m = entity.velocity.load();
            let speed = m.horizontal_length();
            if speed > 0.01 {
                entity.velocity.store(m.add(&Vector3::new(
                    m.x / speed * 0.06,
                    0.0,
                    m.z / speed * 0.06,
                )));
            } else {
                let solid = |pos: BlockPos| world.get_block_state(&pos).is_solid_block();
                let (mut dx, mut dz) = (m.x, m.z);
                if shape == RailShape::EastWest {
                    if solid(BlockPos(Vector3::new(bx - 1, by, bz))) {
                        dx = 0.02;
                    } else if solid(BlockPos(Vector3::new(bx + 1, by, bz))) {
                        dx = -0.02;
                    }
                } else if shape == RailShape::NorthSouth {
                    if solid(BlockPos(Vector3::new(bx, by, bz - 1))) {
                        dz = 0.02;
                    } else if solid(BlockPos(Vector3::new(bx, by, bz + 1))) {
                        dz = -0.02;
                    }
                } else {
                    return;
                }
                entity.velocity.store(Vector3::new(dx, m.y, dz));
            }
        }
        if entity.velocity.load().length_squared() == 0.0 && entity.velocity_changed_since_sent() {
            entity.send_velocity();
        }
    }
}

impl MinecartEntity {
    pub fn new(mut entity: Entity) -> Self {
        entity.blocks_building = true;
        let kind = match entity.entity_type.id {
            id if id == EntityType::MINECART.id => MinecartKind::Rideable(RideableMinecart),
            id if id == EntityType::CHEST_MINECART.id => MinecartKind::Chest(ChestMinecart::new()),
            id if id == EntityType::FURNACE_MINECART.id => {
                MinecartKind::Furnace(FurnaceMinecart::new())
            }
            id if id == EntityType::HOPPER_MINECART.id => {
                MinecartKind::Hopper(HopperMinecart::new())
            }
            id if id == EntityType::TNT_MINECART.id => MinecartKind::Tnt(TntMinecart::new()),
            _ => MinecartKind::Other,
        };
        let mut stored = NbtCompound::new();
        if entity.entity_type.id == EntityType::COMMAND_BLOCK_MINECART.id {
            stored.put_string("Command", String::new());
            stored.put_bool("TrackOutput", true);
        } else if entity.entity_type.id == EntityType::SPAWNER_MINECART.id {
            // vanilla `BaseSpawner` defaults
            stored.put_short("Delay", 20);
            stored.put_short("MinSpawnDelay", 200);
            stored.put_short("MaxSpawnDelay", 800);
            stored.put_short("SpawnCount", 4);
            stored.put_short("MaxNearbyEntities", 6);
            stored.put_short("RequiredPlayerRange", 16);
            stored.put_short("SpawnRange", 4);
        }
        Self {
            stored: std::sync::Mutex::new(stored),
            vehicle: VehicleEntity::new(entity),
            kind,
            on_rails: std::sync::atomic::AtomicBool::new(false),
            flipped: std::sync::atomic::AtomicBool::new(false),
            last_activated: std::sync::atomic::AtomicI64::new(0),
            spawner: std::sync::Mutex::new(None),
        }
    }

    const fn container(&self) -> Option<&Arc<MinecartInventory>> {
        match &self.kind {
            MinecartKind::Chest(minecart) => Some(minecart.inventory()),
            MinecartKind::Hopper(minecart) => Some(minecart.inventory()),
            _ => None,
        }
    }
}

const LOWERED_PASSENGER_ATTACHMENT: Vector3<f64> = Vector3::new(0.0, 0.0, 0.0);

impl EntityBase for MinecartEntity {
    fn is_on_rails(&self) -> bool {
        self.on_rails.load(Ordering::Relaxed)
    }

    fn get_container_inventory(&self) -> Option<Arc<dyn Inventory>> {
        self.container().map(|inventory| {
            let inventory: Arc<dyn Inventory> = inventory.clone();
            inventory
        })
    }

    fn get_slot_inventory(&self) -> Option<(usize, Arc<dyn Inventory>)> {
        self.container().map(|inventory| {
            let inventory: Arc<dyn Inventory> = inventory.clone();
            (0, inventory)
        })
    }

    fn passenger_attachment_point(
        &self,
        passenger: &dyn EntityBase,
        _index: usize,
    ) -> Option<Vector3<f64>> {
        let passenger_type = passenger.get_entity().entity_type;
        (passenger_type == &EntityType::VILLAGER || passenger_type == &EntityType::WANDERING_TRADER)
            .then_some(LOWERED_PASSENGER_ATTACHMENT)
    }

    fn write_custom_nbt(&self, nbt: &mut NbtCompound) {
        // vanilla `AbstractMinecart.addAdditionalSaveData` (the new-behaviour minecart flags)
        nbt.put_bool("FlippedRotation", self.flipped.load(Ordering::Relaxed));
        nbt.put_bool("HasTicked", false);
        match &self.kind {
            MinecartKind::Chest(minecart) => minecart.write_nbt(nbt),
            MinecartKind::Furnace(minecart) => minecart.write_nbt(nbt),
            MinecartKind::Hopper(minecart) => minecart.write_nbt(nbt),
            MinecartKind::Tnt(minecart) => minecart.write_nbt(nbt),
            MinecartKind::Rideable(_) | MinecartKind::Other => {
                if let Ok(stored) = self.stored.lock() {
                    for (key, value) in &stored.child_tags {
                        nbt.put(key, value.clone());
                    }
                }
                // vanilla `MinecartCommandBlock` / `MinecartSpawner` (the command and the spawner logic are not run here:
                // only their saved state, D118): the keys a fresh minecart reports
                let id = self.vehicle.entity.entity_type.id;
                if id == EntityType::COMMAND_BLOCK_MINECART.id {
                    if !nbt.has("SuccessCount") {
                        nbt.put_int("SuccessCount", 0);
                    }
                    if !nbt.has("UpdateLastExecution") {
                        nbt.put_bool("UpdateLastExecution", true);
                    }
                } else if id == EntityType::SPAWNER_MINECART.id {
                    // the countdown and the chosen spawn data live in the spawner once it ticks
                    if let Ok(spawner) = self.spawner.lock()
                        && let Some(spawner) = spawner.as_ref()
                    {
                        nbt.put_short("Delay", spawner.delay.load(Ordering::Relaxed) as i16);
                        if let Some(data) = spawner.current_spawn_data() {
                            nbt.put_compound("SpawnData", data);
                        }
                    }
                    if !nbt.has("Delay") {
                        nbt.put_short("Delay", 20);
                    }
                    if !nbt.has("SpawnPotentials") {
                        // vanilla default: one entry whose spawn data has no entity yet
                        let mut data = NbtCompound::new();
                        data.put_compound("entity", NbtCompound::new());
                        let mut entry = NbtCompound::new();
                        entry.put_compound("data", data);
                        entry.put_int("weight", 1);
                        nbt.put_list(
                            "SpawnPotentials",
                            vec![pumpkin_nbt::tag::NbtTag::Compound(entry)],
                        );
                    }
                }
            }
        }
    }

    fn read_custom_nbt(&self, nbt: &NbtCompound) {
        self.flipped.store(
            nbt.get_bool("FlippedRotation").unwrap_or(false),
            Ordering::Relaxed,
        );
        match &self.kind {
            MinecartKind::Chest(minecart) => minecart.read_nbt(nbt),
            MinecartKind::Furnace(minecart) => minecart.read_nbt(nbt),
            MinecartKind::Hopper(minecart) => minecart.read_nbt(nbt),
            MinecartKind::Tnt(minecart) => minecart.read_nbt(nbt),
            MinecartKind::Rideable(_) | MinecartKind::Other => {
                let keys: &[&str] = if self.vehicle.entity.entity_type.id
                    == EntityType::COMMAND_BLOCK_MINECART.id
                {
                    &COMMAND_BLOCK_KEYS
                } else if self.vehicle.entity.entity_type.id == EntityType::SPAWNER_MINECART.id {
                    &SPAWNER_KEYS
                } else {
                    &[]
                };
                if let Ok(mut stored) = self.stored.lock() {
                    for key in keys {
                        if let Some(value) = nbt.get(key) {
                            stored.put(key, value.clone());
                        }
                    }
                }
                // a changed spawner (`/data merge`) is rebuilt from the stored keys at its next tick
                if let Ok(mut spawner) = self.spawner.lock() {
                    *spawner = None;
                }
            }
        }
    }

    #[allow(clippy::too_many_lines)]
    fn tick(&self, caller: &dyn EntityBase, _server: &Server) {
        // vanilla `Entity.baseTick` counts the portal cooldown down for every entity
        self.get_entity().tick_portal_cooldown();
        self.vehicle.tick();
        if self.vehicle.entity.entity_type.id == EntityType::SPAWNER_MINECART.id {
            self.tick_spawner();
        }
        if let MinecartKind::Furnace(minecart) = &self.kind {
            minecart.tick(&self.vehicle.entity);
        }

        // Vanilla `yRotO`: the yaw this tick started with.
        let yaw_o = self.vehicle.entity.yaw.load();
        // Vanilla `xo`/`zo`: the position this tick started with (not `last_pos`, which can predate a position set by
        // loading the entity from NBT).
        let start_pos = self.vehicle.entity.pos.load();
        let world = self.vehicle.entity.world.load();
        let pos = self.vehicle.entity.pos.load();
        let (bx, by, bz) = (
            pos.x.floor() as i32,
            pos.y.floor() as i32,
            pos.z.floor() as i32,
        );
        // Vanilla `getCurrentBlockPosOrRailBelow`: the cell below when that is a rail, else the current cell.
        let mut block_pos = BlockPos(Vector3::new(bx, by, bz));
        let below_pos = BlockPos(Vector3::new(bx, by - 1, bz));
        if is_rail_block(world.get_block(&below_pos)) {
            block_pos = below_pos;
        }
        let (block, state_id) = world.get_block_and_state_id(&block_pos);

        let is_powered_rail = block.id == Block::POWERED_RAIL.id;
        let is_activator_rail = block.id == Block::ACTIVATOR_RAIL.id;
        let is_on_rails = is_rail_block(block);
        self.on_rails.store(is_on_rails, Ordering::Relaxed);

        if is_powered_rail || is_activator_rail {
            let props = PoweredRailLikeProperties::from_state_id(state_id);
            let powered = props.powered;

            if is_activator_rail && let MinecartKind::Hopper(minecart) = &self.kind {
                minecart.set_enabled(!powered);
            }

            if is_activator_rail
                && powered
                && let MinecartKind::Tnt(minecart) = &self.kind
            {
                minecart.prime(&self.vehicle.entity, 80);
            }
        } else if block.id == Block::DETECTOR_RAIL.id
            && let Some(server) = world.server.upgrade()
        {
            world.block_registry.on_entity_collision(
                block,
                &world,
                self,
                &block_pos,
                world.get_block_state(&block_pos),
                &server,
            );
        }

        if let MinecartKind::Tnt(minecart) = &self.kind
            && minecart.tick(&self.vehicle.entity)
        {
            return;
        }

        // Vanilla `applyGravity` (0.005 in water), then `moveAlongTrack` / `comeOffTrack`.
        let entity = &self.vehicle.entity;
        if !entity.has_no_gravity() {
            let gravity = if entity.is_in_water() { 0.005 } else { 0.04 };
            let mut v = entity.velocity.load();
            v.y -= gravity;
            entity.velocity.store(v);
        }

        let pre_move = entity.velocity.load();
        if is_on_rails {
            self.move_along_track(caller, block_pos, block, state_id);
            if is_activator_rail
                && matches!(self.kind, MinecartKind::Rideable(_))
                && PoweredRailLikeProperties::from_state_id(state_id).powered
            {
                self.activate_rideable();
            }
            if is_activator_rail
                && self.vehicle.entity.entity_type.id == EntityType::COMMAND_BLOCK_MINECART.id
                && PoweredRailLikeProperties::from_state_id(state_id).powered
            {
                self.activate_command_block(&world);
            }
        } else {
            self.come_off_track(caller);
        }

        if let MinecartKind::Tnt(minecart) = &self.kind
            && entity.horizontal_collision.load(Ordering::Relaxed)
            && pre_move.x.mul_add(pre_move.x, pre_move.z * pre_move.z) >= 0.01
        {
            minecart.explode(
                entity,
                pre_move.x.mul_add(pre_move.x, pre_move.z * pre_move.z),
            );
            return;
        }

        self.update_rotation(yaw_o, start_pos);

        // Vanilla `OldMinecartBehavior.tick` tail: `pushAndPickupEntities()` (its result is ignored).
        if let Some(dyn_self) = world.get_entity_by_id(entity.entity_id) {
            let _ = dyn_self.push_entities(caller);
        }

        if let MinecartKind::Hopper(minecart) = &self.kind {
            minecart.tick(&self.vehicle.entity);
        }
    }

    fn get_entity(&self) -> &Entity {
        &self.vehicle.entity
    }

    fn get_living_entity(&self) -> Option<&LivingEntity> {
        None
    }

    fn is_pushable(&self) -> bool {
        true
    }

    #[allow(clippy::too_many_lines)]
    fn push(&self, entity: &dyn EntityBase) {
        let self_entity = self.get_entity();
        let other_entity = entity.get_entity();

        if self_entity.no_physics.load(Ordering::Relaxed)
            || other_entity.no_physics.load(Ordering::Relaxed)
        {
            return;
        }

        {
            let passengers = self_entity
                .passengers
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if passengers
                .iter()
                .any(|p| p.get_entity().entity_id == other_entity.entity_id)
            {
                return;
            }
        }
        {
            let passengers = other_entity
                .passengers
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if passengers
                .iter()
                .any(|p| p.get_entity().entity_id == self_entity.entity_id)
            {
                return;
            }
        }

        let mut xa = other_entity.pos.load().x - self_entity.pos.load().x;
        let mut za = other_entity.pos.load().z - self_entity.pos.load().z;
        let (xa_raw, za_raw) = (xa, za);
        let mut dd = xa * xa + za * za;
        if dd >= f64::from(1.0E-4f32) {
            dd = dd.sqrt();
            xa /= dd;
            za /= dd;
            let mut pow = 1.0 / dd;
            if pow > 1.0 {
                pow = 1.0;
            }
            xa *= pow;
            za *= pow;
            xa *= f64::from(0.1f32);
            za *= f64::from(0.1f32);
            xa *= 0.5;
            za *= 0.5;

            let is_other_minecart = other_entity.entity_type.id == EntityType::MINECART.id
                || other_entity.entity_type.id == EntityType::CHEST_MINECART.id
                || other_entity.entity_type.id == EntityType::COMMAND_BLOCK_MINECART.id
                || other_entity.entity_type.id == EntityType::FURNACE_MINECART.id
                || other_entity.entity_type.id == EntityType::HOPPER_MINECART.id
                || other_entity.entity_type.id == EntityType::SPAWNER_MINECART.id
                || other_entity.entity_type.id == EntityType::TNT_MINECART.id;

            if is_other_minecart {
                // Vanilla `pushOtherMinecart` without the experimental minecart movement: the direction is the
                // position difference (the velocity is only used with the `minecart_improvements` feature).
                let xo = xa_raw;
                let zo = za_raw;

                let dir = Vector3::new(xo, 0.0, zo).normalize();
                let facing = Vector3::new(
                    f64::from(self_entity.yaw.load().to_radians().cos()),
                    0.0,
                    f64::from(self_entity.yaw.load().to_radians().sin()),
                )
                .normalize();

                let dot = dir.dot(&facing).abs();
                if crate::parity_trace() {
                    crate::trace_line(format_args!(
                        "[PARITY_TRACE minecart_push] self={} other={} dot={dot} pos={:?} opos={:?} vel={:?} ovel={:?} yaw={}",
                        self_entity.entity_id,
                        other_entity.entity_id,
                        self_entity.pos.load(),
                        other_entity.pos.load(),
                        self_entity.velocity.load(),
                        other_entity.velocity.load(),
                        self_entity.yaw.load()
                    ));
                }
                if dot >= 0.8 {
                    let vel = self_entity.velocity.load();
                    let ovel = other_entity.velocity.load();

                    let is_self_furnace =
                        self_entity.entity_type.id == EntityType::FURNACE_MINECART.id;
                    let is_other_furnace =
                        other_entity.entity_type.id == EntityType::FURNACE_MINECART.id;

                    if is_other_furnace && !is_self_furnace {
                        self_entity.velocity.store(vel.multiply(0.2, 1.0, 0.2));
                        let mut new_self_vel = self_entity.velocity.load();
                        new_self_vel.x += ovel.x - xa;
                        new_self_vel.z += ovel.z - za;
                        self_entity.velocity.store(new_self_vel);
                        self_entity.send_velocity();

                        other_entity.velocity.store(ovel.multiply(0.95, 1.0, 0.95));
                        other_entity.send_velocity();
                    } else if !is_other_furnace && is_self_furnace {
                        other_entity.velocity.store(ovel.multiply(0.2, 1.0, 0.2));
                        let mut new_other_vel = other_entity.velocity.load();
                        new_other_vel.x += vel.x + xa;
                        new_other_vel.z += vel.z + za;
                        other_entity.velocity.store(new_other_vel);
                        other_entity.send_velocity();

                        self_entity.velocity.store(vel.multiply(0.95, 1.0, 0.95));
                        self_entity.send_velocity();
                    } else {
                        #[allow(clippy::manual_midpoint)]
                        let xdd = (ovel.x + vel.x) / 2.0;
                        #[allow(clippy::manual_midpoint)]
                        let zdd = (ovel.z + vel.z) / 2.0;

                        self_entity.velocity.store(vel.multiply(0.2, 1.0, 0.2));
                        let mut new_self_vel = self_entity.velocity.load();
                        new_self_vel.x += xdd - xa;
                        new_self_vel.z += zdd - za;
                        self_entity.velocity.store(new_self_vel);
                        self_entity.send_velocity();

                        other_entity.velocity.store(ovel.multiply(0.2, 1.0, 0.2));
                        let mut new_other_vel = other_entity.velocity.load();
                        new_other_vel.x += xdd + xa;
                        new_other_vel.z += zdd + za;
                        other_entity.velocity.store(new_other_vel);
                        other_entity.send_velocity();
                    }
                }
            } else {
                // Vanilla `AbstractMinecart.push`
                self_entity.push_by(Vector3::new(-xa, 0.0, -za));
                other_entity.push_by(Vector3::new(xa / 4.0, 0.0, za / 4.0));
            }
        }
    }

    fn is_collidable(&self, _entity: Option<Box<dyn EntityBase>>) -> bool {
        true
    }

    fn init_data_tracker(&self) {
        self.vehicle.send_wobble_metadata();
        if let MinecartKind::Furnace(minecart) = &self.kind {
            minecart.init_data_tracker(&self.vehicle.entity);
        }
    }

    fn can_hit(&self) -> bool {
        self.vehicle.entity.is_alive()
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

        let creative = source
            .and_then(EntityBase::get_player)
            .is_some_and(|player| player.gamemode.load() == GameMode::Creative);

        if let MinecartKind::Tnt(minecart) = &self.kind
            && damage_type == DamageType::ARROW
            && self.vehicle.entity.fire_ticks.load(Ordering::Relaxed) > 0
        {
            let projectile_speed_squared = cause
                .map(|entity| entity.get_entity().velocity.load().length_squared())
                .unwrap_or_default();
            minecart.explode(&self.vehicle.entity, projectile_speed_squared);
            if self.vehicle.entity.is_removed() {
                return true;
            }
        }

        let will_break = self.vehicle.entity.is_alive()
            && (creative || self.vehicle.get_damage() + amount * 10.0 > 40.0);

        if let MinecartKind::Tnt(minecart) = &self.kind
            && will_break
            && !creative
        {
            let velocity = self.vehicle.entity.velocity.load();
            let speed_squared = velocity.x.mul_add(velocity.x, velocity.z * velocity.z);
            let ignites = damage_type.has_tag(&tag::DamageType::MINECRAFT_IS_FIRE)
                || damage_type.has_tag(&tag::DamageType::MINECRAFT_IS_EXPLOSION)
                || self.vehicle.entity.fire_ticks.load(Ordering::Relaxed) > 0;
            if ignites || speed_squared >= 0.01 {
                self.vehicle.apply_damage_wobble(amount);
                let fuse = rand::rng().random_range(0..20) + rand::rng().random_range(0..20);
                if self
                    .vehicle
                    .entity
                    .world
                    .load()
                    .level_info
                    .load()
                    .game_rules
                    .tnt_explodes
                {
                    minecart.prime(&self.vehicle.entity, fuse);
                } else {
                    minecart.set_fuse(fuse);
                }
                return true;
            }
        }

        let damaged = self.vehicle.damage_with_context(amount, source);

        if will_break && self.vehicle.entity.is_removed() {
            let world = self.vehicle.entity.world.load();
            let entity_drops = world.level_info.load().game_rules.entity_drops;
            let position = self.vehicle.entity.block_pos.load();
            // vanilla `AbstractMinecartContainer.remove`: the contents drop on a destroying removal; since 26.4
            // only with `entity_drops` (MC-312690)
            if let Some(container) = self.container()
                && entity_drops
                && container.claim_drops()
            {
                container.unpack_loot(&crate::world::loot::LootContextParameters {
                    world: Some(&world),
                    position: Some(self.vehicle.entity.pos.load()),
                    ..Default::default()
                });
                let inventory: Arc<dyn Inventory> = container.clone();
                world.scatter_inventory(&position, &inventory);
            }
            // the cart's own item is dropped by `VehicleEntity::kill_and_drop_self`
            // vanilla `ContainerEntity.chestVehicleDestroyed`
            if !creative
                && entity_drops
                && self.container().is_some()
                && let Some(player) = source
                    .and_then(EntityBase::get_player)
                    .and_then(|player| world.get_player_by_id(player.entity_id()))
            {
                crate::entity::mob::piglin_ai::anger_nearby_piglins(&player, true);
            }
        }

        damaged
    }

    fn interact(&self, player: &Arc<Player>, item_stack: &mut ItemStack) -> bool {
        match &self.kind {
            MinecartKind::Chest(minecart) => {
                minecart.interact(&self.vehicle.entity, player);
                true
            }
            MinecartKind::Furnace(minecart) => {
                minecart.interact(&self.vehicle.entity, player, item_stack)
            }
            MinecartKind::Hopper(minecart) => {
                minecart.interact(&self.vehicle.entity, player);
                true
            }
            MinecartKind::Rideable(_) => RideableMinecart::interact(&self.vehicle.entity, player),
            MinecartKind::Tnt(_) | MinecartKind::Other => false,
        }
    }

    fn move_entity(&self, caller: &dyn EntityBase, motion: Vector3<f64>) {
        // Vanilla `OldMinecartBehavior`: `pushAndPickupEntities` runs at the end of `tick` (after `moveAlongTrack`
        // including the natural slowdown), see `MinecartEntity::tick`; the move itself does not push.
        self.vehicle.entity.move_entity(caller, motion);
    }

    fn cast_any(&self) -> &dyn std::any::Any {
        self
    }
}
