//! Generic container screen handler.
//!
//! This module provides a generic screen handler for simple containers like:
//! - Chests (single, double, ender chest)
//! - Hoppers
//! - Dispensers/Droppers
//! - Barrels
//!
//! These containers have a simple grid layout with no special behaviors
//! (no smelting, no crafting, just item storage).

use std::{
    any::Any,
    sync::{Arc, Mutex},
};

use crate::inventory::{Inventory, SimpleInventory};
use pumpkin_data::tag::Taggable;
use pumpkin_data::{item_stack::ItemStack, screen::WindowType};

use crate::{
    player::player_inventory::PlayerInventory,
    screen_handler::{InventoryPlayer, ScreenHandler, ScreenHandlerBehaviour, ScreenProperty},
    slot::NormalSlot,
    slot::Slot,
    window_property::PropertyDelegate,
};

/// `ShulkerBoxSlot`: `mayPlace` is `Item.canFitInsideContainerItems`, false for shulker boxes (a `BlockItem` of a
/// `ShulkerBoxBlock`).
pub struct ShulkerBoxSlot(NormalSlot);

impl Slot for ShulkerBoxSlot {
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
        !stack
            .item
            .has_tag(&pumpkin_data::tag::Item::MINECRAFT_SHULKER_BOXES)
    }

    fn mark_dirty(&self) {
        self.0.mark_dirty();
    }
}

/// `CrafterSlot`: a disabled slot of the grid accepts nothing.
struct CrafterSlot {
    slot: NormalSlot,
    /// The crafter menu data (0..9: slot disabled).
    data: Arc<dyn PropertyDelegate>,
}

impl Slot for CrafterSlot {
    fn get_inventory(&self) -> Arc<dyn Inventory> {
        self.slot.get_inventory()
    }

    fn get_index(&self) -> usize {
        self.slot.get_index()
    }

    fn set_id(&self, id: usize) {
        self.slot.set_id(id);
    }

    fn can_insert(&self, _stack: &ItemStack) -> bool {
        self.data.get_property(self.slot.get_index() as i32) == 0
    }

    fn mark_dirty(&self) {
        self.slot.mark_dirty();
    }
}

/// Computes the item the crafter would currently craft.
pub type CrafterResult = Box<dyn Fn() -> ItemStack + Send + Sync>;

/// `NonInteractiveResultSlot` of the crafter: a preview that can be neither taken nor filled.
struct CrafterResultSlot {
    result: Arc<SimpleInventory>,
    grid: Arc<dyn Inventory>,
    /// The grid the shown result was computed from (recipes are only matched when it changes).
    last_grid: Mutex<Vec<ItemStack>>,
    compute: CrafterResult,
}

impl CrafterResultSlot {
    fn refresh(&self) -> ItemStack {
        let grid: Vec<ItemStack> = (0..self.grid.size())
            .map(|i| self.grid.get_stack(i))
            .collect();
        let mut last = self
            .last_grid
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let unchanged = last.len() == grid.len()
            && last
                .iter()
                .zip(&grid)
                .all(|(a, b)| (a.is_empty() && b.is_empty()) || a.are_equal(b));
        if !unchanged {
            self.result.set_stack(0, (self.compute)());
            *last = grid;
        }
        self.result.get_stack(0)
    }
}

impl Slot for CrafterResultSlot {
    fn get_inventory(&self) -> Arc<dyn Inventory> {
        self.result.clone()
    }

    fn get_index(&self) -> usize {
        0
    }

    fn set_id(&self, _id: usize) {}

    fn get_stack(&self) -> ItemStack {
        self.refresh()
    }

    fn can_insert(&self, _stack: &ItemStack) -> bool {
        false
    }

    fn can_take_items(&self, _player: &dyn InventoryPlayer) -> bool {
        false
    }

    fn mark_dirty(&self) {}
}

/// Creates a shulker box container (`ShulkerBoxMenu`: 27 slots that refuse shulker boxes).
pub fn create_shulker_box(
    sync_id: u8,
    player_inventory: &Arc<PlayerInventory>,
    inventory: Arc<dyn Inventory>,
    player: &dyn InventoryPlayer,
) -> GenericContainerScreenHandler {
    GenericContainerScreenHandler::new(
        WindowType::ShulkerBox,
        sync_id,
        player_inventory,
        inventory,
        3,
        9,
        player.is_spectator(),
        true,
    )
}

/// Creates a generic 9x3 container (single chest).
///
/// Used for single chests, ender chests, and similar containers.
pub fn create_generic_9x3(
    sync_id: u8,
    player_inventory: &Arc<PlayerInventory>,
    inventory: Arc<dyn Inventory>,
    player: &dyn InventoryPlayer,
) -> GenericContainerScreenHandler {
    GenericContainerScreenHandler::new(
        WindowType::Generic9x3,
        sync_id,
        player_inventory,
        inventory,
        3,
        9,
        player.is_spectator(),
        false,
    )
}

pub fn create_jukebox(
    sync_id: u8,
    player_inventory: &Arc<PlayerInventory>,
    inventory: Arc<dyn Inventory>,
    player: &dyn InventoryPlayer,
    jukebox_data: Arc<dyn PropertyDelegate>,
) -> GenericContainerScreenHandler {
    let mut handler = GenericContainerScreenHandler::new(
        WindowType::Jukebox,
        sync_id,
        player_inventory,
        inventory,
        3,
        9,
        player.is_spectator(),
        false,
    );
    handler.add_property(ScreenProperty::new(jukebox_data, 0));
    handler
}

/// Creates a generic 9x6 container (double chest).
///
/// Used for double chests and similar large containers.
pub fn create_generic_9x6(
    sync_id: u8,
    player_inventory: &Arc<PlayerInventory>,
    inventory: Arc<dyn Inventory>,
    player: &dyn InventoryPlayer,
) -> GenericContainerScreenHandler {
    GenericContainerScreenHandler::new(
        WindowType::Generic9x6,
        sync_id,
        player_inventory,
        inventory,
        6,
        9,
        player.is_spectator(),
        false,
    )
}

/// Creates a generic 3x3 container.
///
/// Used for dispensers, droppers, and similar containers.
pub fn create_generic_3x3(
    sync_id: u8,
    player_inventory: &Arc<PlayerInventory>,
    inventory: Arc<dyn Inventory>,
    player: &dyn InventoryPlayer,
) -> GenericContainerScreenHandler {
    GenericContainerScreenHandler::new(
        WindowType::Generic3x3,
        sync_id,
        player_inventory,
        inventory,
        3,
        3,
        player.is_spectator(),
        false,
    )
}

/// Creates a crafter container (`CrafterMenu`: the 3x3 grid, the player inventory and the result preview).
#[expect(
    clippy::needless_range_loop,
    reason = "the indices also address other arrays"
)]
pub fn create_crafter_3x3(
    sync_id: u8,
    player_inventory: &Arc<PlayerInventory>,
    inventory: Arc<dyn Inventory>,
    data: &Arc<dyn PropertyDelegate>,
    result: CrafterResult,
    player: &dyn InventoryPlayer,
) -> GenericContainerScreenHandler {
    let mut handler = GenericContainerScreenHandler::new(
        WindowType::Crafter3x3,
        sync_id,
        player_inventory,
        inventory.clone(),
        3,
        3,
        player.is_spectator(),
        false,
    );
    for index in 0..9 {
        let slot: Arc<dyn Slot> = Arc::new(CrafterSlot {
            slot: NormalSlot::new(inventory.clone(), index),
            data: data.clone(),
        });
        slot.set_id(index);
        handler.behaviour.slots[index] = slot;
    }
    handler.add_slot(Arc::new(CrafterResultSlot {
        result: Arc::new(SimpleInventory::new(1)),
        grid: inventory,
        last_grid: Mutex::new(Vec::new()),
        compute: result,
    }));
    handler
}

/// Creates a hopper container (5 slots).
///
/// Hoppers have a single row of 5 slots.
pub fn create_hopper(
    sync_id: u8,
    player_inventory: &Arc<PlayerInventory>,
    inventory: Arc<dyn Inventory>,
    player: &dyn InventoryPlayer,
) -> GenericContainerScreenHandler {
    GenericContainerScreenHandler::new(
        WindowType::Hopper,
        sync_id,
        player_inventory,
        inventory,
        1,
        5,
        player.is_spectator(),
        false,
    )
}

/// Generic container screen handler.
///
/// Handles simple grid-based containers without special behaviors.
/// The container grid is followed by the player's inventory (27 slots + 9 hotbar).
pub struct GenericContainerScreenHandler {
    /// The container's inventory.
    pub inventory: Arc<dyn Inventory>,
    /// Number of rows in the container grid.
    pub rows: u8,
    /// Number of columns in the container grid.
    pub columns: u8,
    /// Whether the opener is in spectator mode.
    pub is_spectator: bool,
    /// Shulker box menu: slots refuse shulker boxes.
    shulker: bool,
    /// Core screen handler behavior (slots, sync ID, listeners).
    behaviour: ScreenHandlerBehaviour,
}

impl GenericContainerScreenHandler {
    /// Creates a new generic container screen handler.
    ///
    /// # Arguments
    /// - `screen_type` - The window type for this container
    /// - `sync_id` - The sync ID for client-server matching
    /// - `player_inventory` - The player's inventory
    /// - `inventory` - The container's inventory
    /// - `rows` - Number of rows in the container
    /// - `columns` - Number of columns in the container
    /// - `is_spectator` - Whether the opener is a spectator
    #[expect(
        clippy::too_many_arguments,
        reason = "the arguments are the ones the vanilla method takes"
    )]
    fn new(
        screen_type: WindowType,
        sync_id: u8,
        player_inventory: &Arc<PlayerInventory>,
        inventory: Arc<dyn Inventory>,
        rows: u8,
        columns: u8,
        is_spectator: bool,
        shulker: bool,
    ) -> Self {
        let mut handler = Self {
            inventory,
            rows,
            columns,
            is_spectator,
            shulker,
            behaviour: ScreenHandlerBehaviour::new(sync_id, Some(screen_type)),
        };

        if !is_spectator {
            handler.inventory.on_open();
        }

        handler.add_inventory_slots();
        let player_inventory: Arc<dyn Inventory> = player_inventory.clone();
        handler.add_player_slots(&player_inventory);

        handler
    }

    /// Adds slots for the container's inventory grid.
    fn add_inventory_slots(&mut self) {
        for i in 0..self.rows {
            for j in 0..self.columns {
                let slot = NormalSlot::new(self.inventory.clone(), (j + i * self.columns) as usize);
                if self.shulker {
                    self.add_slot(Arc::new(ShulkerBoxSlot(slot)));
                } else {
                    self.add_slot(Arc::new(slot));
                }
            }
        }
    }
}

impl ScreenHandler for GenericContainerScreenHandler {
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

    fn on_closed(&mut self, player: &dyn InventoryPlayer) {
        self.default_on_closed(player);
        if !self.is_spectator && !player.is_spectator() {
            self.inventory.on_close();
        }
    }

    /// Quick move logic for generic containers.
    ///
    /// - From container: Move to player inventory (end first)
    /// - From player inventory: Move to container (start first)
    fn quick_move(&mut self, _player: &dyn InventoryPlayer, slot_index: i32) -> ItemStack {
        let mut stack_left = ItemStack::EMPTY.clone();
        // Assuming bounds check passed for slot_index by caller or within quick_move spec
        let slot = self.get_behaviour().slots[slot_index as usize].clone();

        if slot.has_stack() {
            let mut slot_stack = slot.get_stack();
            stack_left = slot_stack.clone();

            // the container part is rows x columns slots (chest rows * 9, hopper 5, dispenser 9, shulker 27)
            let size = i32::from(self.rows) * i32::from(self.columns);
            if slot_index < size {
                // Move from inventory to player area (end); the crafter's result preview follows it
                if !self.insert_item(&mut slot_stack, size, size + 36, true) {
                    return ItemStack::EMPTY.clone();
                }
            } else if !self.insert_item(&mut slot_stack, 0, size, false) {
                // Move from player area to inventory (start)
                return ItemStack::EMPTY.clone();
            }

            // Check the resulting state of the slot stack after insert_item
            if slot_stack.is_empty() {
                slot.set_stack(ItemStack::EMPTY.clone());
            } else {
                slot.set_stack(slot_stack);
            }
        }

        stack_left
    }
}
