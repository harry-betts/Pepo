use std::{any::Any, sync::Arc};

use crate::inventory::Inventory;
use pumpkin_data::{item_stack::ItemStack, screen::WindowType};

use crate::{
    player::player_inventory::PlayerInventory,
    screen_handler::{InventoryPlayer, ScreenHandler, ScreenHandlerBehaviour, ScreenProperty},
    slot::{NormalSlot, Slot},
    window_property::PropertyDelegate,
};
use pumpkin_data::tag::Taggable;

/// `BeaconMenu.PaymentSlot`: one `#beacon_payment_items` item.
struct PaymentSlot(NormalSlot);

impl Slot for PaymentSlot {
    fn get_inventory(&self) -> Arc<dyn Inventory> {
        self.0.get_inventory()
    }

    fn get_index(&self) -> usize {
        self.0.get_index()
    }

    fn set_id(&self, id: usize) {
        self.0.set_id(id);
    }

    fn can_insert(&self, stack: &ItemStack) -> bool {
        stack
            .item
            .has_tag(&pumpkin_data::tag::Item::MINECRAFT_BEACON_PAYMENT_ITEMS)
    }

    fn get_max_item_count(&self) -> u8 {
        1
    }

    fn mark_dirty(&self) {
        self.0.mark_dirty();
    }
}

/// Creates a beacon container screen handler.
///
/// Beacons feature a single payment slot and a specialized UI for selecting status effects.
pub fn create_beacon_handler(
    sync_id: u8,
    player_inventory: &Arc<PlayerInventory>,
    inventory: Arc<dyn Inventory>,
    data: Arc<dyn PropertyDelegate>,
) -> BeaconScreenHandler {
    BeaconScreenHandler::new(sync_id, player_inventory, inventory, data)
}

/// Screen handler specifically for Beacon blocks.
pub struct BeaconScreenHandler {
    /// The beacon's inventory (contains exactly 1 slot for payment).
    pub inventory: Arc<dyn Inventory>,
    /// Core screen handler behavior (slots, sync ID, listeners).
    behaviour: ScreenHandlerBehaviour,
}

impl BeaconScreenHandler {
    /// Creates a new beacon screen handler.
    #[expect(
        clippy::needless_pass_by_value,
        reason = "the signature matches its siblings"
    )]
    fn new(
        sync_id: u8,
        player_inventory: &Arc<PlayerInventory>,
        inventory: Arc<dyn Inventory>,
        data: Arc<dyn PropertyDelegate>,
    ) -> Self {
        let mut handler = Self {
            inventory,
            behaviour: ScreenHandlerBehaviour::new(sync_id, Some(WindowType::Beacon)),
        };

        handler.inventory.on_open();

        // vanilla `BeaconMenu` data slots: levels, primary power, secondary power (`addDataSlots(containerData)`)
        for index in 0..3 {
            handler.add_property(ScreenProperty::new(data.clone(), index));
        }

        // vanilla `broadcastChanges` sends a changed data slot (the 80 tick level update, the chosen effects)
        handler.add_listener(Arc::new(crate::screen_handler::PropertySyncListener));

        // Add the single payment slot for the beacon (slot 0)
        handler.add_slot(Arc::new(PaymentSlot(NormalSlot::new(
            handler.inventory.clone(),
            0,
        ))));

        // Add the player's inventory slots (27 slots + 9 hotbar)
        let player_inventory_arc: Arc<dyn Inventory> = player_inventory.clone();
        handler.add_player_slots(&player_inventory_arc);

        handler
    }
}

impl ScreenHandler for BeaconScreenHandler {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }

    fn get_behaviour(&self) -> &ScreenHandlerBehaviour {
        &self.behaviour
    }

    fn get_behaviour_mut(&mut self) -> &mut ScreenHandlerBehaviour {
        &mut self.behaviour
    }

    /// `BeaconMenu.removed`: an unused payment is thrown out at the player.
    fn on_closed(&mut self, player: &dyn InventoryPlayer) {
        self.default_on_closed(player);
        let payment = self.inventory.remove_stack(0);
        if !payment.is_empty() {
            player.drop_item(payment, false);
        }
        self.inventory.on_close();
    }

    /// `BeaconMenu.quickMoveStack` (0 payment, 1..28 inventory, 28..37 hotbar).
    fn quick_move(&mut self, player: &dyn InventoryPlayer, slot_index: i32) -> ItemStack {
        let Some(slot) = self.get_behaviour().slots.get(slot_index as usize).cloned() else {
            return ItemStack::EMPTY.clone();
        };
        if !slot.has_stack() {
            return ItemStack::EMPTY.clone();
        }
        let mut stack = slot.get_stack();
        let original = stack.clone();
        let payment = self.get_behaviour().slots[0].clone();

        let moved = if slot_index == 0 {
            self.insert_item(&mut stack, 1, 37, true)
        } else if !payment.has_stack() && payment.can_insert(&stack) && stack.item_count == 1 {
            self.insert_item(&mut stack, 0, 1, false)
        } else if (1..28).contains(&slot_index) {
            self.insert_item(&mut stack, 28, 37, false)
        } else if (28..37).contains(&slot_index) {
            self.insert_item(&mut stack, 1, 28, false)
        } else {
            self.insert_item(&mut stack, 1, 37, false)
        };
        if !moved {
            return ItemStack::EMPTY.clone();
        }

        if stack.is_empty() {
            slot.set_stack(ItemStack::EMPTY.clone());
        } else {
            slot.set_stack(stack.clone());
        }
        if stack.item_count == original.item_count {
            return ItemStack::EMPTY.clone();
        }
        slot.on_take_item(player, &stack);

        original
    }
}
