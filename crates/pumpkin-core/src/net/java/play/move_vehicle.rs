#[allow(clippy::wildcard_imports)]
use super::*;
use crate::entity::Entity;
use pumpkin_protocol::java::client::play::CMoveVehicle;
use pumpkin_util::math::boundingbox::BoundingBox;
use pumpkin_util::math::wrap_degrees;

impl JavaClient {
    /// Vanilla `ServerGamePacketListenerImpl.handleMoveVehicle`.
    #[expect(
        clippy::too_many_lines,
        reason = "one flat sequence that follows vanilla's source"
    )]
    pub fn handle_move_vehicle(&self, player: &Arc<Player>, packet: &SMoveVehicle) {
        // A movement packet was received this tick — tracked for SClientTickEnd zeroing.
        self.received_movement_this_tick
            .store(true, Ordering::Relaxed);
        if packet.x.is_nan()
            || packet.y.is_nan()
            || packet.z.is_nan()
            || !packet.yaw.is_finite()
            || !packet.pitch.is_finite()
        {
            self.try_kick(&TextComponent::translate_cross(
                translation::java::MULTIPLAYER_DISCONNECT_INVALID_VEHICLE_MOVEMENT,
                translation::java::MULTIPLAYER_DISCONNECT_INVALID_VEHICLE_MOVEMENT,
                [],
            ));
            return;
        }
        let awaiting_teleport = player
            .awaiting_teleport
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_some();
        if awaiting_teleport || !player.has_client_loaded() {
            return;
        }
        let entity = player.get_entity();
        let Some(vehicle) = entity.get_root_vehicle() else {
            return;
        };
        let vehicle_entity = vehicle.get_entity();
        let requested = Vector3::new(packet.x, packet.y, packet.z);
        let controls = vehicle
            .get_controlling_passenger()
            .is_some_and(|rider| rider.get_entity().entity_id == entity.entity_id);
        if !controls {
            if vehicle_entity
                .pos
                .load()
                .squared_distance_to_vec(&requested)
                > 1.0
            {
                self.send_vehicle_position(vehicle_entity);
            }
            return;
        }

        let pos = Vector3::new(
            packet.x.clamp(-3.0E7, 3.0E7),
            packet.y.clamp(-2.0E7, 2.0E7),
            packet.z.clamp(-3.0E7, 3.0E7),
        );
        let first_good = self.movement.vehicle_start(vehicle_entity);
        let moved_sq = (pos - first_good).length_squared();
        if moved_sq - vehicle_entity.velocity.load().length_squared() > 100.0 {
            warn!(
                "Vehicle of {} moved too quickly: {pos:?}",
                player.gameprofile.name
            );
            self.send_vehicle_position(vehicle_entity);
            return;
        }

        let old_pos = vehicle_entity.pos.load();
        let world = player.world();
        // vanilla `isEntityCollidingWithAnythingNew`: refuse a move into a block the vehicle was not in
        let dimensions = vehicle_entity.entity_dimension.load();
        let box_at = |at: Vector3<f64>| {
            BoundingBox::new_from_pos(at.x, at.y, at.z, &dimensions).contract_all(1.0E-5)
        };
        if pos != old_pos
            && !world.is_space_empty(box_at(pos))
            && world.is_space_empty(box_at(old_pos))
        {
            self.send_vehicle_position(vehicle_entity);
            return;
        }
        // vanilla `handleMoveVehicle` "moved wrongly": the server moves the vehicle itself, so a path through a
        // wall ends elsewhere. Only the horizontal error counts.
        let wanted = pos - old_pos;
        let mut error =
            wanted - vehicle_entity.adjust_movement_for_collisions(wanted, vehicle.as_ref());
        error.y = 0.0;
        if error.length_squared() > 0.0625 && world.is_space_empty(box_at(old_pos)) {
            warn!(
                "Vehicle of {} moved wrongly: {pos:?}",
                player.gameprofile.name
            );
            self.send_vehicle_position(vehicle_entity);
            return;
        }

        let last_player_pos = entity.pos.load();
        vehicle_entity.set_pos(pos);
        vehicle_entity.set_rotation(wrap_degrees(packet.yaw), wrap_degrees(packet.pitch));
        vehicle_entity
            .on_ground
            .store(packet.on_ground, Ordering::Relaxed);
        vehicle_entity.emit_client_movement(vehicle.as_ref(), pos - old_pos);
        if let Some(living) = vehicle.get_living_entity() {
            living.fall(vehicle.as_ref(), pos.y - old_pos.y, packet.on_ground);
        }
        // `ride_entity_in_lava` is tracked every tick by `Player::track_entered_or_exited_lava_on_vehicle`

        // vanilla `clientVehicleIsFloating`
        let allow_flight = world.server.upgrade().is_some_and(|server| {
            server
                .management_hub
                .settings
                .allow_flight
                .load(Ordering::Relaxed)
        });
        self.movement.set_vehicle_floating(
            pos.y - old_pos.y >= -0.03125
                && !allow_flight
                && !vehicle_entity.has_no_gravity()
                // a happy ghast is a flying vehicle
                && vehicle_entity.entity_type != &pumpkin_data::entity::EntityType::HAPPY_GHAST
                && flying::no_blocks_around(&world, vehicle_entity.bounding_box.load()),
        );

        crate::entity::position_rider(vehicle.as_ref(), player.as_ref());
        let new_pos = entity.pos.load();
        let distance = last_player_pos.squared_distance_to_vec(&new_pos).sqrt();
        let cm = (distance * 100.0).round() as i32;
        if cm > 0 {
            let stat = player.get_movement_statistic();
            player.increment_stat(
                pumpkin_data::statistic::StatisticCategory::Custom,
                stat as i32,
                cm,
            );
        }
        chunker::update_position(player);
    }

    /// `ClientboundMoveVehiclePacket.fromEntity`.
    fn send_vehicle_position(&self, vehicle: &Entity) {
        let pos = vehicle.pos.load();
        self.try_send_packet(&CMoveVehicle::new(
            pos.x,
            pos.y,
            pos.z,
            vehicle.yaw.load(),
            vehicle.pitch.load(),
        ));
    }
}
