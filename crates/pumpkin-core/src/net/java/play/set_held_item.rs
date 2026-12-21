#[allow(clippy::wildcard_imports)]
use super::*;

impl JavaClient {
    pub fn handle_set_held_item(&self, server: &Arc<Server>, player: &Player, held: &SSetHeldItem) {
        player.update_last_action_time();
        let slot = held.slot;
        if !(0..=8).contains(&slot) {
            // Vanilla `handleSetCarriedItem` only logs `tried to set an invalid carried item`.
            warn!(
                "{} tried to set an invalid carried item",
                player.gameprofile.name
            );
            return;
        }
        let slot = slot as u8;
        let previous_slot = player.inventory.get_selected_slot();
        let Some(player_arc) = player.world().get_player_by_uuid(player.gameprofile.id) else {
            return;
        };
        let mut event = PlayerItemHeldEvent::new(player_arc, previous_slot, slot);
        server.plugin_manager.fire_blocking(server, &mut event);
        if event.cancelled {
            player.try_send_client_packet(&CSetSelectedSlot::new(previous_slot as i8));
            return;
        }

        // vanilla `handleSetCarriedItem`: switching slots stops the use of the main hand item
        if slot != previous_slot
            && *player
                .living_entity
                .active_hand
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                == Some(Hand::Right)
        {
            player.living_entity.clear_active_hand();
        }
        let inv = player.inventory();
        inv.set_selected_slot(slot);
        let stack = inv.held_item();
        let equipment = &[(EquipmentSlot::MAIN_HAND, stack)];
        player.living_entity.send_equipment_changes(equipment);
    }
}
