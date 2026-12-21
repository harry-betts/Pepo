#[allow(clippy::wildcard_imports)]
use super::*;
use crate::entity::player::{ClientMove, ClientMoveOutcome};
use pumpkin_util::version::JavaMinecraftVersion;

impl JavaClient {
    pub fn handle_confirm_teleport(
        &self,
        player: &Arc<Player>,
        server: &Arc<Server>,
        confirm_teleport: &SConfirmTeleport,
    ) {
        // since 26.3 the confirmation carries where the client ended up
        let reports_position = self.wire_version() >= JavaMinecraftVersion::V_26_3;
        {
            // Vanilla `handleAcceptTeleportPacket` ignores a confirmation whose id is not the latest pending teleport
            // (an older one confirmed late, or a duplicate) instead of disconnecting the client.
            let mut awaiting_teleport = player
                .awaiting_teleport
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let Some((id, position)) = awaiting_teleport.as_ref() else {
                return;
            };
            if id != &confirm_teleport.teleport_id {
                return;
            }
            if reports_position {
                let pos = confirm_teleport.position;
                if pos.x.is_nan()
                    || pos.y.is_nan()
                    || pos.z.is_nan()
                    || !confirm_teleport.yaw.is_finite()
                    || !confirm_teleport.pitch.is_finite()
                {
                    drop(awaiting_teleport);
                    player.kick_invalid_movement();
                    return;
                }
            }
            // We should set the position now to what we requested in the teleport packet.
            // This may fix issues when the client sends the position while being teleported.
            player.get_entity().set_pos(*position);
            *awaiting_teleport = None;
        };
        if reports_position {
            let before = player.get_entity().pos.load().y;
            let outcome = player.apply_client_move(
                server,
                ClientMove {
                    position: Some(confirm_teleport.position),
                    yaw: Some(confirm_teleport.yaw),
                    pitch: Some(confirm_teleport.pitch),
                    head_yaw: Some(confirm_teleport.yaw),
                    on_ground: false,
                    horizontal_collision: false,
                },
            );
            if outcome == ClientMoveOutcome::Applied {
                self.update_floating(player, server, player.get_entity().pos.load().y - before);
            }
        }
    }
}
