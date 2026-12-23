#[allow(clippy::wildcard_imports)]
use super::*;

impl JavaClient {
    pub fn handle_set_creative_slot(
        &self,
        player: &Arc<Player>,
        packet: SSetCreativeSlot,
    ) -> Result<(), InventoryError> {
        let is_negative = packet.slot < 0;
        let valid_slot = packet.slot >= 1 && packet.slot as usize <= 45;
        let item_stack = packet
            .clicked_item
            .to_stack_for_version(&pumpkin_data::packet::CURRENT_MC_VERSION);
        // Vanilla's packet codec rejects an over-stacked item before the game sees it and drops the connection
        if !item_stack.is_empty() && item_stack.item_count > item_stack.get_max_stack_size() {
            self.try_kick(&TextComponent::text("Invalid creative item: over-stacked"));
            return Ok(());
        }
        // vanilla ignores the packet without infinite materials
        if player.gamemode.load() != GameMode::Creative {
            return Ok(());
        }
        let mut creative_event =
            crate::plugin::api::events::inventory::inventory_creative::InventoryCreativeEvent::new(
                player.clone(),
                packet.slot,
                item_stack.item.registry_key.to_string(),
                item_stack.item_count,
            );
        if let Some(server) = player.world().server.upgrade() {
            server
                .plugin_manager
                .fire_blocking(&server, &mut creative_event);
        }
        if creative_event.cancelled {
            return Ok(());
        }

        if valid_slot {
            let mut player_screen_handler = player
                .player_screen_handler
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);

            let is_armor_equipped = player_screen_handler
                .get_slot(packet.slot as usize)
                .get_stack()
                .are_equal(&item_stack);
            if !is_armor_equipped {
                player.sync_screen_slot_equipment(packet.slot as usize, &item_stack);
            }

            player_screen_handler
                .get_slot(packet.slot as usize)
                .set_stack(item_stack.clone());
            player_screen_handler.set_received_stack(packet.slot as usize, item_stack);
            player_screen_handler.send_content_updates();
            drop(player_screen_handler);
        } else if is_negative {
            // Item drop, rate limited like vanilla
            if self.movement.allow_creative_drop() {
                player.drop_item(item_stack);
            } else {
                warn!(
                    "Player {} was dropping items too fast in creative mode, ignoring",
                    player.gameprofile.name
                );
            }
        }
        Ok(())
    }
}
