#[allow(clippy::wildcard_imports)]
use super::*;

impl JavaClient {
    pub fn handle_confirm_teleport(&self, player: &Player, confirm_teleport: &SConfirmTeleport) {
        // Vanilla `handleAcceptTeleportPacket` ignores a confirmation whose id is not the latest pending teleport (an
        // older one confirmed late, or a duplicate) instead of disconnecting the client.
        let mut awaiting_teleport = player
            .awaiting_teleport
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((id, position)) = awaiting_teleport.as_ref()
            && id == &confirm_teleport.teleport_id
        {
            // We should set the position now to what we requested in the teleport packet.
            // This may fix issues when the client sends the position while being teleported.
            player.get_entity().set_pos(*position);
            *awaiting_teleport = None;
        }
    }
}
