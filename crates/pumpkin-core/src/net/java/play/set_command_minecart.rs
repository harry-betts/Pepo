#[allow(clippy::wildcard_imports)]
use super::*;
use pumpkin_protocol::java::server::play::SSetCommandMinecart;

impl JavaClient {
    pub fn handle_set_command_minecart(&self, player: &Player, packet: &SSetCommandMinecart<'_>) {
        // Vanilla `ServerPlayer.canUseGameMasterBlocks` (creative and game master permission), refused with a message.
        if !player.is_creative() || player.permission_lvl.load() < PermissionLvl::Two {
            player.send_system_message(&TextComponent::translate("advMode.notAllowed", []));
            return;
        }

        let world = player.world();
        if let Some(entity) = world.get_entity_by_id(packet.entity_id.0) {
            if entity.get_entity().entity_type.id
                == pumpkin_data::entity::EntityType::COMMAND_BLOCK_MINECART.id
                && let Some(minecart) = entity
                    .cast_any()
                    .downcast_ref::<crate::entity::vehicle::minecart::MinecartEntity>(
                )
            {
                minecart.set_command(packet.command, packet.track_output);
            }
            debug!(
                "Player {} updated command minecart {} command to: {}",
                player.gameprofile.name,
                entity.get_entity().entity_id,
                packet.command
            );
        }
    }
}
