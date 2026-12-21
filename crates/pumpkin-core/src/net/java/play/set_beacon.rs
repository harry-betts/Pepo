#[allow(clippy::wildcard_imports)]
use super::*;
use crate::block::entities::beacon::BeaconBlockEntity;
use pumpkin_inventory::Inventory;
use pumpkin_inventory::beacon_screen_handler::BeaconScreenHandler;
use pumpkin_protocol::java::server::play::SSetBeacon;

impl JavaClient {
    pub fn handle_set_beacon(&self, player: &Arc<Player>, packet: &SSetBeacon) {
        let is_valid = {
            let screen_handler_lock = player
                .current_screen_handler
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clone();
            let mut screen_handler = screen_handler_lock
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);

            if !screen_handler.can_use(player.as_ref()) {
                return;
            }
            let Some(beacon_handler) = screen_handler
                .as_any_mut()
                .downcast_mut::<BeaconScreenHandler>()
            else {
                debug!(
                    "Player {} interacted with invalid menu (expected beacon)",
                    player.gameprofile.name
                );
                return;
            };

            let Some(beacon_entity) = beacon_handler
                .inventory
                .as_any()
                .downcast_ref::<BeaconBlockEntity>()
            else {
                return;
            };

            // vanilla `BeaconMenu.updateEffects` returns false without a payment item, which also disconnects
            let has_payment = !beacon_entity
                .payment
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .is_empty();

            let levels = beacon_entity.levels.load(Ordering::Relaxed);
            let primary_id = packet.primary_effect.map(|v| v.0);
            let secondary_id = packet.secondary_effect.map(|v| v.0);

            if has_payment && BeaconBlockEntity::validate_effects(primary_id, secondary_id, levels)
            {
                beacon_entity
                    .primary_effect
                    .store(primary_id.unwrap_or(-1), Ordering::Relaxed);
                beacon_entity
                    .secondary_effect
                    .store(secondary_id.unwrap_or(-1), Ordering::Relaxed);

                // Remove 1 item from payment slot
                beacon_entity.remove_stack_specific(0, 1);
                beacon_entity.mark_dirty();
                // vanilla `BeaconBlockEntity` data slot 1 setter: `block.beacon.power_select` while a beam is active
                if !beacon_entity
                    .beam_sections
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .is_empty()
                {
                    let world = player.world();
                    world.play_sound(
                        pumpkin_data::sound::Sound::BlockBeaconPowerSelect,
                        pumpkin_data::sound::SoundCategory::Blocks,
                        &beacon_entity.position.to_centered_f64(),
                    );
                }
                // vanilla sends nothing here: the menu's per tick `broadcastChanges` carries the changed data slot and
                // the emptied payment slot

                info!(
                    "Player {} updated beacon effects: primary {:?}, secondary {:?}",
                    player.gameprofile.name, primary_id, secondary_id
                );
                true
            } else {
                false
            }
        };

        if !is_valid {
            let primary_id = packet.primary_effect.map(|v| v.0);
            let secondary_id = packet.secondary_effect.map(|v| v.0);
            warn!(
                "Player {} tried to set invalid beacon effects: primary {:?}, secondary {:?}",
                player.gameprofile.name, primary_id, secondary_id
            );
            self.try_kick(&TextComponent::translate(
                "multiplayer.disconnect.generic",
                &[],
            ));
        }
    }
}

/// The `ContainerData` of the vanilla `BeaconMenu` (levels, primary power, secondary power), read from the beacon block
/// entity that backs the menu's payment slot.
pub struct BeaconMenuData(pub Arc<dyn Inventory>);

impl pumpkin_inventory::PropertyDelegate for BeaconMenuData {
    fn get_property(&self, index: i32) -> i32 {
        self.0
            .as_any()
            .downcast_ref::<BeaconBlockEntity>()
            .map_or(0, |beacon| beacon.get_data(index as usize))
    }

    fn set_property(&self, index: i32, value: i32) {
        if let Some(beacon) = self.0.as_any().downcast_ref::<BeaconBlockEntity>() {
            beacon.set_data(index as usize, value);
        }
    }

    fn get_properties_size(&self) -> i32 {
        3
    }
}
