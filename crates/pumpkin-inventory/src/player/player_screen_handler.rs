//! Player inventory screen handler.
//!
//! This module handles the player's inventory screen (opened with E key).
//! It includes:
//! - The 2x2 crafting grid (inventory crafting)
//! - Armor slots (head, chest, legs, feet)
//! - Main inventory (27 slots)
//! - Hotbar (9 slots)
//! - Offhand slot
//!
//! # Slot Layout
//!
//! The player screen handler uses the following slot indices:
//! - 0: Crafting result
//! - 1-4: Crafting grid (2x2)
//! - 5-8: Armor slots (head, chest, legs, feet)
//! - 9-35: Main inventory
//! - 36-44: Hotbar
//! - 45: Offhand

use super::player_inventory::PlayerInventory;
use crate::crafting::crafting_inventory::CraftingInventory;
use crate::crafting::crafting_screen_handler::CraftingScreenHandler;
use crate::crafting::recipes::{RecipeFinderScreenHandler, RecipeInputInventory};
use crate::inventory::Inventory;
use crate::screen_handler::{InventoryPlayer, ScreenHandler, ScreenHandlerBehaviour};
use crate::slot::{ArmorSlot, NormalSlot, Slot};
use pumpkin_data::data_component_impl::{EquipmentSlot, EquipmentType, EquippableImpl};
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::screen::WindowType;
use std::any::Any;
use std::sync::Arc;

/// Screen handler for the player's inventory.
///
/// Manages the player's inventory UI including crafting, armor, and
/// the main inventory. This is the default screen shown when pressing E.
pub struct PlayerScreenHandler {
    /// Core screen handler behavior (slots, sync ID, listeners).
    behaviour: ScreenHandlerBehaviour,
    /// The 2x2 crafting grid inventory.
    crafting_inventory: Arc<dyn RecipeInputInventory>,
}

impl RecipeFinderScreenHandler for PlayerScreenHandler {}

impl CraftingScreenHandler<CraftingInventory> for PlayerScreenHandler {}

impl PlayerScreenHandler {
    /// Equipment slot order for armor display.
    const EQUIPMENT_SLOT_ORDER: [EquipmentSlot; 4] = [
        EquipmentSlot::HEAD,
        EquipmentSlot::CHEST,
        EquipmentSlot::LEGS,
        EquipmentSlot::FEET,
    ];

    /// Checks if a slot index is in the hotbar.
    ///
    /// Hotbar slots are 36-44 in the protocol (0-indexed 36-44).
    #[must_use]
    pub fn is_in_hotbar(slot: u8) -> bool {
        (36..=45).contains(&slot)
    }

    /// Gets a slot by its index.
    pub fn get_slot(&self, slot: usize) -> Arc<dyn Slot> {
        self.behaviour.slots[slot].clone()
    }

    /// Creates a new player screen handler.
    ///
    /// # Arguments
    /// - `player_inventory` - The player's inventory
    /// - `window_type` - The window type (usually None for player inventory)
    /// - `sync_id` - The synchronization ID
    pub fn new(
        player_inventory: &Arc<PlayerInventory>,
        window_type: Option<WindowType>,
        sync_id: u8,
        provider: Option<Arc<dyn crate::crafting::recipe_provider::RecipeProvider>>,
    ) -> Self {
        let crafting_inventory: Arc<dyn RecipeInputInventory> =
            Arc::new(CraftingInventory::new(2, 2));

        let mut player_screen_handler = Self {
            behaviour: ScreenHandlerBehaviour::new(sync_id, window_type),
            crafting_inventory: crafting_inventory.clone(),
        };

        player_screen_handler.add_recipe_slots(crafting_inventory, provider);

        // Add armor slots (head, chest, legs, feet)
        for i in 0..4 {
            player_screen_handler.add_slot(Arc::new(ArmorSlot::new(
                player_inventory.clone(),
                39 - i,
                Self::EQUIPMENT_SLOT_ORDER[i].clone(),
            )));
        }

        let player_inventory: Arc<dyn Inventory> = player_inventory.clone();

        // Add main inventory and hotbar
        player_screen_handler.add_player_slots(&player_inventory);

        // Offhand slot (index 40 in player inventory, 45 in screen handler)
        player_screen_handler.add_slot(Arc::new(NormalSlot::new(player_inventory.clone(), 40)));

        player_screen_handler
    }
}

impl ScreenHandler for PlayerScreenHandler {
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

    fn can_take_item_for_pick_all(&self, _stack: &ItemStack, slot_index: usize) -> bool {
        slot_index != 0
    }

    fn on_closed(&mut self, player: &dyn InventoryPlayer) {
        self.default_on_closed(player);
        self.drop_inventory(player, self.crafting_inventory.clone());
        // the grid is empty now, and so is the result
        self.get_slot(0).set_stack(ItemStack::EMPTY.clone());
    }

    /// Performs quick move (shift-click) for the given slot.
    ///
    /// The quick move logic depends on the source slot:
    /// - Crafting result (0) -> Player inventory (from end)
    /// - Crafting grid (1-4) -> Player inventory (from start)
    /// - Armor slots (5-8) -> Player inventory, unequips
    /// - Armor items -> Armor slots if empty
    /// - Offhand items -> Offhand slot if empty
    /// - Main inventory (9-35) -> Hotbar
    /// - Hotbar (36-44) -> Main inventory
    fn quick_move(&mut self, player: &dyn InventoryPlayer, slot_index: i32) -> ItemStack {
        let slot = self.get_behaviour().slots[slot_index as usize].clone();

        if slot.has_stack() {
            let mut slot_stack = slot.get_stack();
            let stack_prev = slot_stack.clone();

            let equipment_slot = slot_stack
                .get_data_component::<EquippableImpl>()
                .map_or(&EquipmentSlot::MAIN_HAND, |equippable| equippable.slot);

            // Quick move logic based on source slot
            let success = if slot_index == 0 {
                // From crafting result slot (0) -> Player Inventory (9-45, from end)
                self.insert_item(&mut slot_stack, 9, 45, true)
            } else if (1..5).contains(&slot_index) {
                // From craft ingredient slots (1-4) -> Player Inventory (9-45, from start)
                self.insert_item(&mut slot_stack, 9, 45, false)
            } else if (5..9).contains(&slot_index) {
                // From armour slots (5-8) -> Player Inventory (9-45, from start)
                self.insert_item(&mut slot_stack, 9, 45, false)
            } else if equipment_slot.slot_type() == EquipmentType::HumanoidArmor
                && self
                    .get_slot((8 - equipment_slot.get_entity_slot_id()) as usize)
                    .get_cloned_stack()
                    .is_empty()
            {
                // Into empty armour slots (5-8)
                let index = 8 - equipment_slot.get_entity_slot_id();
                self.insert_item(&mut slot_stack, index, index + 1, false)
            } else if matches!(equipment_slot, EquipmentSlot::OffHand(_))
                && slot_index != 45
                && self.get_slot(45).get_cloned_stack().is_empty()
            {
                // Into empty offhand slot (45)
                let index = 45;
                self.insert_item(&mut slot_stack, index, index + 1, false)
            } else if slot_index == 45 {
                // From offhand (45) -> Player Inventory (9-44)
                self.insert_item(&mut slot_stack, 9, 45, false)
            } else if (9..36).contains(&slot_index) {
                // From main inventory (9-35) -> Hotbar (36-44)
                self.insert_item(&mut slot_stack, 36, 45, false)
            } else if (36..45).contains(&slot_index) {
                // From hotbar (36-44) -> Main inventory (9-35)
                self.insert_item(&mut slot_stack, 9, 36, false)
            } else {
                // Fallback to moving into the player inventory area
                self.insert_item(&mut slot_stack, 9, 45, false)
            };

            if !success {
                return ItemStack::EMPTY.clone();
            }

            let stack = slot_stack.clone();

            if stack.is_empty() {
                slot.set_stack_prev(ItemStack::EMPTY.clone(), stack_prev.clone());
            } else {
                slot.set_stack(stack.clone());
            }

            if stack.item_count == stack_prev.item_count {
                return ItemStack::EMPTY.clone();
            }

            let mut taken_stack = stack_prev.clone();
            taken_stack.set_count(stack_prev.item_count - stack.item_count);
            slot.on_take_item(player, &taken_stack);

            if slot_index == 0 {
                // From crafting result slot (0)
                // Notify the result slot to refill
                slot.on_quick_move_crafted(stack.clone(), stack_prev.clone());
                // For crafting result slot, drop any remaining items
                if !stack.is_empty() {
                    player.drop_item(stack, false);
                }
            }

            return stack_prev;
        }

        // Nothing changed
        ItemStack::EMPTY.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::super::player_inventory::tests::RecordingPlayer;
    use super::*;
    use pumpkin_data::item::Item;
    use pumpkin_protocol::java::server::play::SlotActionType;

    const RESULT: usize = 0;
    const GRID: usize = 1;
    const FIRST_MAIN: usize = 9;

    /// A player with its inventory screen, `logs` oak logs in the first grid slot and the result worked out.
    fn crafting(logs: u8) -> (RecordingPlayer, PlayerScreenHandler) {
        let player = RecordingPlayer::new();
        let mut handler = PlayerScreenHandler::new(&player.inventory, None, 0, None);
        handler
            .get_slot(GRID)
            .set_stack(ItemStack::new(logs, &Item::OAK_LOG));
        handler.send_content_updates();
        let result = handler.get_slot(RESULT).get_stack();
        assert_eq!(result.item.id, Item::OAK_PLANKS.id);
        assert_eq!(result.item_count, 4);
        (player, handler)
    }

    /// Logs and planks the player has: in the grid, on the cursor, in the inventory and dropped.
    fn totals(player: &RecordingPlayer, handler: &PlayerScreenHandler) -> (u32, u32) {
        let mut logs = player.count(&Item::OAK_LOG);
        let mut planks = player.count(&Item::OAK_PLANKS);
        let mut stacks: Vec<ItemStack> = (GRID..GRID + 4)
            .map(|slot| handler.get_slot(slot).get_stack())
            .collect();
        stacks.push(handler.carried());
        for stack in stacks {
            if stack.item.id == Item::OAK_LOG.id {
                logs += u32::from(stack.item_count);
            } else if stack.item.id == Item::OAK_PLANKS.id {
                planks += u32::from(stack.item_count);
            }
        }
        (logs, planks)
    }

    /// Every way a player takes a stack out of a slot: left click, shift click, number key, drop key.
    fn takes() -> [(SlotActionType, i32); 5] {
        [
            (SlotActionType::Pickup, 0),
            (SlotActionType::Pickup, 1),
            (SlotActionType::QuickMove, 0),
            (SlotActionType::Swap, 4),
            (SlotActionType::Throw, 1),
        ]
    }

    #[test]
    fn taking_the_result_uses_up_the_ingredients() {
        let (player, mut handler) = crafting(1);
        handler.on_slot_click(RESULT as i32, 0, SlotActionType::Pickup, &player);
        assert_eq!(handler.carried().item.id, Item::OAK_PLANKS.id);
        assert_eq!(totals(&player, &handler), (0, 4));
        assert!(handler.get_slot(RESULT).get_stack().is_empty());

        let (player, mut handler) = crafting(3);
        handler.on_slot_click(RESULT as i32, 0, SlotActionType::QuickMove, &player);
        assert_eq!(totals(&player, &handler), (0, 12));
        assert!(handler.get_slot(RESULT).get_stack().is_empty());

        let (player, mut handler) = crafting(2);
        handler.on_slot_click(RESULT as i32, 4, SlotActionType::Swap, &player);
        assert_eq!(totals(&player, &handler), (1, 4));
        assert_eq!(player.inventory.get_stack(4).item_count, 4);

        // the drop key with control held crafts until the result changes
        let (player, mut handler) = crafting(2);
        handler.on_slot_click(RESULT as i32, 1, SlotActionType::Throw, &player);
        assert_eq!(totals(&player, &handler), (0, 8));
        assert_eq!(player.count(&Item::OAK_PLANKS), 8);
    }

    #[test]
    fn closing_the_screen_leaves_no_result_to_take() {
        for (action, button) in takes() {
            let (player, mut handler) = crafting(1);
            handler.on_closed(&player);
            assert_eq!(player.inventory.get_stack(0).item.id, Item::OAK_LOG.id);
            assert!(
                handler.get_slot(RESULT).get_stack().is_empty(),
                "{action:?}: a result is still shown"
            );
            handler.on_slot_click(RESULT as i32, button, action.clone(), &player);
            assert_eq!(
                totals(&player, &handler),
                (1, 0),
                "{action:?} {button}: logs and planks after the click"
            );
        }
    }

    #[test]
    fn a_result_is_only_given_for_what_is_in_the_grid_now() {
        // the grid changes without the result being worked out again in between
        for (action, button) in takes() {
            let (player, mut handler) = crafting(1);
            let log = handler.get_slot(GRID).get_stack();
            handler.get_slot(GRID).set_stack(ItemStack::EMPTY.clone());
            handler.get_slot(FIRST_MAIN).set_stack(log);
            handler.on_slot_click(RESULT as i32, button, action.clone(), &player);
            assert_eq!(
                totals(&player, &handler),
                (1, 0),
                "{action:?} {button}: logs and planks after the click"
            );
        }
        // another ingredient gives the result of that ingredient
        let (player, mut handler) = crafting(1);
        handler
            .get_slot(GRID)
            .set_stack(ItemStack::new(1, &Item::BIRCH_LOG));
        handler.on_slot_click(RESULT as i32, 0, SlotActionType::Pickup, &player);
        assert_eq!(handler.carried().item.id, Item::BIRCH_PLANKS.id);
        assert_eq!(handler.carried().item_count, 4);
        assert!(handler.get_slot(GRID).get_stack().is_empty());
    }
}
