#[allow(clippy::wildcard_imports)]
use super::*;
use crate::block::entities::crafter::CrafterBlockEntity;
use pumpkin_inventory::generic_container_screen_handler::GenericContainerScreenHandler;
use pumpkin_protocol::java::server::play::SContainerSlotStateChanged;

impl JavaClient {
    pub fn handle_container_slot_state_changed(
        &self,
        player: &Player,
        packet: &SContainerSlotStateChanged,
    ) {
        debug!(
            "Player {} container {} slot {} state changed to {}",
            player.gameprofile.name, packet.container_id.0, packet.slot_id.0, packet.new_state
        );
        // vanilla `handleContainerSlotStateChanged`: only the open crafter menu of a non-spectator
        let Ok(slot) = usize::try_from(packet.slot_id.0) else {
            return;
        };
        if player.is_spectator() {
            return;
        }
        let screen_handler = player
            .current_screen_handler
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        let screen_handler = screen_handler
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if i32::from(screen_handler.sync_id()) != packet.container_id.0 {
            return;
        }
        if let Some(crafter) = screen_handler
            .as_any()
            .downcast_ref::<GenericContainerScreenHandler>()
            .and_then(|menu| menu.inventory.as_any().downcast_ref::<CrafterBlockEntity>())
        {
            crafter.set_slot_state(slot, packet.new_state);
        }
    }
}
