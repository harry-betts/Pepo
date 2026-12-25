#[allow(clippy::wildcard_imports)]
use super::*;
use crate::entity::player::{ClientMove, ClientMoveOutcome};

impl JavaClient {
    pub fn handle_rotation(
        &self,
        player: &Arc<Player>,
        server: &Arc<Server>,
        rotation: &SPlayerRotation,
    ) {
        if !player.has_client_loaded() {
            return;
        }
        self.received_movement_this_tick
            .store(true, Ordering::Relaxed);
        let before = player.get_entity().pos.load().y;
        let outcome = player.apply_client_move(
            server,
            ClientMove {
                position: None,
                yaw: Some(rotation.yaw),
                pitch: Some(rotation.pitch),
                head_yaw: Some(rotation.yaw),
                on_ground: rotation.ground,
                horizontal_collision: rotation.horizontal_collision,
            },
        );
        if outcome == ClientMoveOutcome::Applied {
            self.update_floating(player, server, player.get_entity().pos.load().y - before);
        }
    }
}
