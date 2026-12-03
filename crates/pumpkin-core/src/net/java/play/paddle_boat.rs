#[allow(clippy::wildcard_imports)]
use super::*;

impl JavaClient {
    pub fn handle_paddle_boat(&self, player: &Arc<Player>, packet: &SPaddleBoat) {
        // vanilla `getControlledVehicle`: only the rider in control paddles
        let entity_id = player.entity_id();
        if let Some(vehicle) = player.get_entity().get_vehicle()
            && vehicle
                .get_controlling_passenger()
                .is_some_and(|rider| rider.get_entity().entity_id == entity_id)
        {
            vehicle.set_paddle_state(packet.left_paddle, packet.right_paddle);
        }
    }
}
