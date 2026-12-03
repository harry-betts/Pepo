#[allow(clippy::wildcard_imports)]
use super::*;
use crate::entity::player::{ClientMove, ClientMoveOutcome};

impl JavaClient {
    pub fn handle_player_ground(
        &self,
        player: &Arc<Player>,
        server: &Arc<Server>,
        ground: &SSetPlayerGround,
    ) {
        self.received_movement_this_tick
            .store(true, Ordering::Relaxed);
        let before = player.get_entity().pos.load().y;
        let outcome = player.apply_client_move(
            server,
            ClientMove {
                position: None,
                yaw: None,
                pitch: None,
                head_yaw: None,
                on_ground: ground.on_ground,
                horizontal_collision: ground.horizontal_collision,
            },
        );
        if outcome == ClientMoveOutcome::Applied {
            self.update_floating(player, server, player.get_entity().pos.load().y - before);
        }
    }
}
