#[allow(clippy::wildcard_imports)]
use super::*;
use pumpkin_protocol::java::server::play::SSetCommandMinecart;

impl JavaClient {
    pub fn handle_set_command_minecart(&self, player: &Player, packet: &SSetCommandMinecart<'_>) {
        // Vanilla `ServerPlayer.canUseGameMasterBlocks` (creative and game master permission), refused with a message.
        // The command block minecart itself does not run commands in Pumpkin (no `BaseCommandBlock` on the entity yet).
        if !player.is_creative() || player.permission_lvl.load() < PermissionLvl::Two {
            player.send_system_message(&TextComponent::translate("advMode.notAllowed", []));
            return;
        }

        let world = player.world();
        if let Some(entity) = world.get_entity_by_id(packet.entity_id.0) {
            debug!(
                "Player {} updated command minecart {} command to: {}",
                player.gameprofile.name,
                entity.get_entity().entity_id,
                packet.command
            );
        }
    }
}
