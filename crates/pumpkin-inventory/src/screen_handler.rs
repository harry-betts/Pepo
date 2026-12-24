//! Screen handler module.
//!
//! This module defines the core screen handler system for container UIs.
//! A screen handler manages the server-side state of a container interface,
//! handling slot layout, click processing, item transfer, and synchronization
//! with the client.
//!
//! # Core Components
//!
//! - [`ScreenHandler`] - The main trait for container screen handlers
//! - [`ScreenHandlerBehaviour`] - Shared state for all screen handlers
//! - [`InventoryPlayer`] - Interface for player interactions with containers
//! - [`ScreenProperty`] - Container UI properties (progress bars, etc.)
//!
//! # Screen Handler Lifecycle
//!
//! 1. Creation - Screen handler is created with slots and sync ID
//! 2. Opening - Player opens the container, sync handler attaches
//! 3. Interaction - Click packets are processed, items move between slots
//! 4. Closing - Container closes, cursor item is dropped/given to player
//!
//! # Slot Indexing
//!
//! Slots are indexed from 0 within each screen handler. Special values:
//! - `-1` - Cursor slot (held item)
//! - `-999` - Outside inventory (drop to world)

use crate::{
    inventory::{ComparableInventory, Inventory},
    window_property::PropertyDelegate,
};
use crate::{
    player::player_inventory::PlayerInventory,
    slot::{NormalSlot, Slot},
    sync_handler::{SyncHandler, TrackedStack},
};
use pumpkin_data::data_component_impl::BundleContentsImpl;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::{
    Enchantment, data_component_impl::EquipmentSlot, screen::WindowType, sound::Sound,
    statistic::StatisticCategory,
};
use pumpkin_protocol::{
    codec::item_stack_seralizer::OptionalItemStackHash,
    java::{
        client::play::{
            CSetContainerContent, CSetContainerProperty, CSetContainerSlot, CSetCursorItem,
            CSetPlayerInventory, CSetSelectedSlot,
        },
        server::play::SlotActionType,
    },
};
use pumpkin_util::text::TextComponent;

/// Offhand slot of the player screen handler
pub const OFF_HAND_SCREEN_SLOT: i32 = 45;

/// Equipment slot behind a player screen handler slot (armor 5-8, offhand 45)
#[must_use]
pub const fn player_screen_equipment_slot(screen_slot: usize) -> Option<EquipmentSlot> {
    match screen_slot {
        5 => Some(EquipmentSlot::HEAD),
        6 => Some(EquipmentSlot::CHEST),
        7 => Some(EquipmentSlot::LEGS),
        8 => Some(EquipmentSlot::FEET),
        45 => Some(EquipmentSlot::OFF_HAND),
        _ => None,
    }
}
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};
use std::{any::Any, collections::HashMap, sync::Arc};
use tracing::warn;

/// Slot index indicating a click outside the inventory.
const SLOT_INDEX_OUTSIDE: i32 = -999;

/// A tracked property for container UI elements.
///
/// Properties are used to synchronize UI state like furnace progress bars,
/// enchantment levels, and other visual indicators between server and client.
pub struct ScreenProperty {
    old_value: i32,
    index: u8,
    value: Arc<dyn PropertyDelegate>,
}

impl ScreenProperty {
    /// Creates a new screen property.
    ///
    /// # Arguments
    /// - `value` - The property delegate that holds the actual value
    /// - `index` - The property index for multi-value delegates
    pub fn new(value: Arc<dyn PropertyDelegate>, index: u8) -> Self {
        Self {
            old_value: value.get_property(i32::from(index)),
            index,
            value,
        }
    }

    /// Gets the current property value.
    #[must_use]
    pub fn get(&self) -> i32 {
        self.value.get_property(i32::from(self.index))
    }

    /// Sets the property value.
    pub fn set(&mut self, value: i32) {
        self.value.set_property(i32::from(self.index), value);
    }

    /// Checks if the value has changed since the last check.
    ///
    /// Updates the old value to the current value.
    pub fn has_changed(&mut self) -> bool {
        let value = self.get();
        let has_changed = !value.eq(&self.old_value);
        self.old_value = value;
        has_changed
    }
}

/// Interface for player interactions with containers.
///
/// This trait abstracts the player's ability to:
/// - Drop items into the world
/// - Receive inventory packets
/// - Change equipment
/// - Receive experience
///
/// Implementors are typically player entities that can open containers.
pub trait InventoryPlayer: Send + Sync {
    fn as_any(&self) -> &dyn std::any::Any;

    /// Vanilla `ServerPlayer.playSound` (`Level.playSound(this, x, y, z, ..)`, category players): every nearby player but this
    /// one hears it. `pitch = pitch_base + random * pitch_random` (`0.8 + nextFloat() * 0.4` for the bundle sounds).
    fn play_sound_to_others(
        &self,
        _sound: pumpkin_data::sound::Sound,
        _volume: f32,
        _pitch_base: f32,
        _pitch_random: f32,
    ) {
    }
    /// Drops an item into the world.
    ///
    /// # Arguments
    /// - `item` - The item to drop
    /// - `retain_ownership` - If true, the player keeps ownership (for pickup delay)
    fn drop_item(&self, item: ItemStack, retain_ownership: bool);

    /// Gets the player's inventory.
    fn get_inventory(&self) -> Arc<PlayerInventory>;

    /// Checks if the player has infinite materials (creative mode).
    fn has_infinite_materials(&self) -> bool;

    /// Checks if the player is in creative mode.
    fn is_creative(&self) -> bool;

    /// Checks if the player is in spectator mode.
    fn is_spectator(&self) -> bool {
        false
    }

    /// Gets the player's experience level.
    fn experience_level(&self) -> i32;

    /// Adds or removes experience levels.
    fn add_experience_levels(&self, levels: i32);

    /// Gets the player's enchantment seed.
    fn enchantment_seed(&self) -> i32;

    /// Sets the player's enchantment seed.
    fn set_enchantment_seed(&self, seed: i32);

    /// Sends a full container content packet.
    fn enqueue_inventory_packet(
        &self,
        packet: &CSetContainerContent,
        window_type: Option<WindowType>,
    );

    /// Sends a single slot update packet.
    fn enqueue_slot_packet(
        &self,
        packet: &CSetContainerSlot,
        window_type: Option<WindowType>,
        total_slots: usize,
    );

    /// Sends a cursor item update packet.
    fn enqueue_cursor_packet(&self, packet: &CSetCursorItem);

    /// Sends a property update packet.
    fn enqueue_property_packet(
        &self,
        packet: &CSetContainerProperty,
        window_type: Option<WindowType>,
    );

    /// Sends a player inventory slot update.
    fn enqueue_slot_set_packet(&self, packet: &CSetPlayerInventory);

    /// Sends a selected slot update.
    fn enqueue_set_held_item_packet(&self, packet: &CSetSelectedSlot);

    /// Sends an equipment change packet.
    fn enqueue_equipment_change(&self, slot: &EquipmentSlot, stack: &ItemStack);

    /// Main hand and off hand exchanged their items (vanilla `handleHandSwap`: observers get entity event 55).
    fn enqueue_hand_swap(&self, main: &ItemStack, off: &ItemStack) {
        self.enqueue_equipment_change(&EquipmentSlot::MAIN_HAND, main);
        self.enqueue_equipment_change(&EquipmentSlot::OFF_HAND, off);
    }

    /// Awards experience points to the player (used for furnace smelting, etc.)
    fn award_experience(&self, amount: i32);

    /// Vanilla `ExperienceOrb.award(level, player.position(), amount)`: the experience of a furnace take is spawned as
    /// orbs at the player (picked up on later ticks), not added directly. Defaults to a direct award.
    fn pop_experience(&self, amount: i32) {
        self.award_experience(amount);
    }

    /// One draw of the world random stream (vanilla `level.random.nextFloat()`), e.g. for fractional furnace XP.
    fn random_float(&self) -> f32 {
        rand::random::<f32>()
    }

    /// `ServerPlayer.hasDisconnected`: a leaving player's cursor and crafting items are dropped, not put away.
    fn has_disconnected(&self) -> bool {
        false
    }

    /// `Player.mayBuild` (false in adventure and spectator mode).
    fn may_build(&self) -> bool {
        true
    }

    /// Increments a statistic for the player.
    fn increment_stat(&self, category: StatisticCategory, stat_id: i32, amount: i32);

    /// Plays a block sound at the open container position.
    fn play_block_sound(&self, sound: Sound, pitch: f32);

    /// `Level.getGameTime()` of the player's world (vanilla menus throttle their take sound per game tick).
    fn game_time(&self) -> i64 {
        0
    }

    /// `Level.levelEvent(id, pos, 0)` at the open container block (smithing table take uses event 1044).
    fn play_world_event(&self, _event: pumpkin_data::world::WorldEvent) {}

    /// Fires a prepare item enchant event. Returns true if cancelled.
    fn fire_prepare_item_enchant_event(
        &self,
        _item: &ItemStack,
        _level_requirements: &mut [i32; 3],
        _enchantment_id: &mut [i32; 3],
        _enchantment_level: &mut [i32; 3],
        _bookshelf_count: i32,
    ) -> bool {
        false
    }

    /// Fires an enchant item event. Returns true if cancelled.
    fn fire_enchant_item_event(
        &self,
        _item: &ItemStack,
        _option: i32,
        _exp_level_cost: i32,
        _enchantments_to_add: &mut Vec<(&'static Enchantment, i32)>,
    ) -> bool {
        false
    }

    /// Closes the player's current handled screen.
    fn close_screen_handler(&self) {}

    /// Performs anvil block damage and plays anvil sound events.
    fn use_anvil(&self) {}

    /// Performs grindstone experience drop and plays grindstone sound events. `xp_sum` is the deterministic sum of the
    /// inputs' enchantment min costs; the implementation rolls the orb amount with
    /// `GrindstoneScreenHandler::experience_amount_from_sum` using the world random stream.
    fn use_grindstone(&self, _xp_sum: i32) {}

    /// `Player.onEnchantmentPerformed`: takes `levels` experience levels (clamped at 0, also in creative) and rerolls
    /// the enchantment seed.
    fn on_enchantment_performed(&self, levels: i32) {
        self.add_experience_levels(-levels);
        self.set_enchantment_seed(rand::random());
    }

    /// Called when the player successfully enchants an item in an enchanting table.
    fn on_enchanted_item(&self, _item: &ItemStack, _levels: i32) {}

    /// Called when the player takes a crafted item from a crafting result slot; `recipe_id` is the
    /// matched recipe (vanilla `RecipeCraftingHolder.getRecipeUsed`), `None` if nothing matched.
    fn on_recipe_crafted(
        &self,
        _item: &ItemStack,
        _recipe_id: Option<&str>,
        _ingredients: &[ItemStack],
    ) {
    }

    /// Applies vanilla's one-shot post-processing marker before a crafted item is transferred.
    fn on_crafted_item(&self, _item: &mut ItemStack) {}

    /// Called when the player takes a brewed potion from a brewing stand potion slot.
    fn on_brewed_potion(&self, _potion: &ItemStack) {}
}

/// `AbstractContainerMenu.dropOrPlaceInInventory`.
///
/// Inserts the stack into the player's inventory and drops what does not fit; a player who has
/// disconnected drops the whole stack.
pub fn offer_or_drop_stack(player: &dyn InventoryPlayer, stack: ItemStack) {
    if stack.is_empty() {
        return;
    }
    if player.has_disconnected() {
        player.drop_item(stack, false);
    } else {
        player.get_inventory().offer_or_drop_stack(stack, player);
    }
}

/// The main trait for container screen handlers.
///
/// Screen handlers manage the server-side state of container UIs like chests,
/// furnaces, crafting tables, etc. They handle:
/// - Slot layout and management
/// - Click processing
/// - Item transfer logic (shift-click)
/// - Client synchronization
///
/// # Implementation
///
/// Implementors must provide:
/// - [`get_behaviour`](ScreenHandler::get_behaviour) and [`get_behaviour_mut`](ScreenHandler::get_behaviour_mut)
/// - [`quick_move`](ScreenHandler::quick_move) for shift-click behavior
/// - [`as_any`](ScreenHandler::as_any) for downcasting
// ScreenHandler.java
pub trait ScreenHandler: Send + Sync {
    // --- Synchronous Methods ---

    /// Gets the window type for this screen handler.
    fn window_type(&self) -> Option<WindowType> {
        self.get_behaviour().window_type
    }

    /// Returns this screen handler as an Any reference.
    fn as_any(&self) -> &dyn Any;

    /// Returns this screen handler as a mutable Any reference.
    fn as_any_mut(&mut self) -> &mut dyn Any;

    /// Gets the sync ID for this screen handler.
    fn sync_id(&self) -> u8 {
        self.get_behaviour().sync_id
    }

    /// Checks if the player can use this container.
    fn can_use(&self, _player: &dyn InventoryPlayer) -> bool {
        true
    }

    /// Gets a reference to the screen handler behaviour.
    fn get_behaviour(&self) -> &ScreenHandlerBehaviour;

    /// Gets a mutable reference to the screen handler behaviour.
    fn get_behaviour_mut(&mut self) -> &mut ScreenHandlerBehaviour;

    /// Adds a slot to this screen handler.
    ///
    /// Assigns an ID and sets up tracking for the slot.
    fn add_slot(&mut self, slot: Arc<dyn Slot>) -> Arc<dyn Slot> {
        let behaviour = self.get_behaviour_mut();
        slot.set_id(behaviour.slots.len());
        behaviour.slots.push(slot.clone());
        behaviour.tracked_stacks.push(ItemStack::EMPTY.clone());
        behaviour.previous_tracked_stacks.push(TrackedStack::EMPTY);

        slot
    }

    /// Adds hotbar slots (0-8) from the player inventory.
    fn add_player_hotbar_slots(&mut self, player_inventory: &Arc<dyn Inventory>) {
        for i in 0..9 {
            self.add_slot(Arc::new(NormalSlot::new(player_inventory.clone(), i)));
        }
    }

    /// Adds main inventory slots (9-35) from the player inventory.
    fn add_player_inventory_slots(&mut self, player_inventory: &Arc<dyn Inventory>) {
        for i in 0..3 {
            for j in 0..9 {
                self.add_slot(Arc::new(NormalSlot::new(
                    player_inventory.clone(),
                    j + (i + 1) * 9,
                )));
            }
        }
    }

    /// Adds all player inventory slots (main + hotbar).
    fn add_player_slots(&mut self, player_inventory: &Arc<dyn Inventory>) {
        self.add_player_inventory_slots(player_inventory);
        self.add_player_hotbar_slots(player_inventory);
    }

    /// Records a received hash for a slot (for sync tracking).
    fn set_received_hash(&mut self, slot: usize, hash: OptionalItemStackHash) {
        let behaviour = self.get_behaviour_mut();
        if slot < behaviour.previous_tracked_stacks.len() {
            behaviour.previous_tracked_stacks[slot].set_received_hash(hash);
        } else {
            warn!(
                "Incorrect slot index: {} available slots: {}",
                slot,
                behaviour.previous_tracked_stacks.len()
            );
        }
    }

    /// Records a received stack for a slot (for sync tracking).
    fn set_received_stack(&mut self, slot: usize, stack: ItemStack) {
        let behaviour = self.get_behaviour_mut();
        behaviour.previous_tracked_stacks[slot].set_received_stack(stack);
    }

    /// Records a received cursor hash (for sync tracking).
    fn set_received_cursor_hash(&mut self, hash: OptionalItemStackHash) {
        let behaviour = self.get_behaviour_mut();
        behaviour.previous_cursor_stack.set_received_hash(hash);
    }

    /// Adds a property to track.
    fn add_property(&mut self, property: ScreenProperty) {
        let behaviour = self.get_behaviour_mut();
        behaviour.properties.push(property);
        behaviour.tracked_property_values.push(0);
    }

    /// Adds multiple properties to track.
    fn add_properties(&mut self, properties: Vec<ScreenProperty>) {
        for property in properties {
            self.add_property(property);
        }
    }

    /// Called when the container is closed by the player.
    ///
    /// Default implementation drops the cursor item.
    fn on_closed(&mut self, player: &dyn InventoryPlayer) {
        self.default_on_closed(player);
    }

    /// Default close behavior - drops the cursor item.
    fn default_on_closed(&mut self, player: &dyn InventoryPlayer) {
        let behaviour = self.get_behaviour_mut();

        let mut cursor_stack_lock = behaviour
            .cursor_stack
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);

        if !cursor_stack_lock.is_empty() {
            offer_or_drop_stack(player, cursor_stack_lock.clone());
            *cursor_stack_lock = ItemStack::EMPTY.clone();
        }
    }

    /// Drops all items from an inventory into the world.
    fn drop_inventory(&self, player: &dyn InventoryPlayer, inventory: Arc<dyn Inventory>) {
        for i in 0..inventory.size() {
            offer_or_drop_stack(player, inventory.remove_stack(i));
        }
    }

    /// Copies tracked slot state from another screen handler.
    ///
    /// Used when reopening a container to restore previous state.
    fn copy_shared_slots(&mut self, other: Arc<Mutex<dyn ScreenHandler>>) {
        let mut table: HashMap<ComparableInventory, HashMap<usize, usize>> = HashMap::new();
        let other_binding = other
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let other_behaviour = other_binding.get_behaviour();

        for (i, other_slot) in other_behaviour.slots.iter().enumerate() {
            // Vanilla `transferState` keys a (container, index) table; every slot must be kept, not only the last.
            table
                .entry(ComparableInventory(other_slot.get_inventory().clone()))
                .or_default()
                .insert(other_slot.get_index(), i);
        }

        for i in 0..self.get_behaviour().slots.len() {
            let slot = self.get_behaviour().slots[i].clone();
            let inventory = slot.get_inventory();
            let index = slot.get_index();

            if let Some(hash_map) = table.get(&ComparableInventory(inventory.clone()))
                && let Some(other_index) = hash_map.get(&index)
            {
                self.get_behaviour_mut().tracked_stacks[i] =
                    other_behaviour.tracked_stacks[*other_index].clone();
                self.get_behaviour_mut().previous_tracked_stacks[i] =
                    other_behaviour.previous_tracked_stacks[*other_index].clone();
            }
        }
    }

    /// Synchronizes the full state to the client.
    ///
    /// Captures current slot states and sends a full update packet.
    fn sync_state(&mut self) {
        let behaviour = self.get_behaviour_mut();
        let mut previous_tracked_stacks = Vec::new();

        for i in 0..behaviour.slots.len() {
            let stack = behaviour.slots[i].get_cloned_stack();
            previous_tracked_stacks.push(stack.clone());
            behaviour.previous_tracked_stacks[i].set_received_stack(stack);
        }

        let cursor_stack = behaviour
            .cursor_stack
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        behaviour
            .previous_cursor_stack
            .set_received_stack(cursor_stack.clone());

        for i in 0..behaviour.properties.len() {
            let property_val = behaviour.properties[i].get();
            behaviour.tracked_property_values[i] = property_val;
        }

        let next_revision = behaviour.next_revision();

        if let Some(sync_handler) = behaviour.sync_handler.as_ref() {
            sync_handler.update_state(
                behaviour,
                &previous_tracked_stacks,
                &cursor_stack,
                &behaviour.tracked_property_values,
                next_revision,
            );
        }
    }

    /// Adds a listener for slot and property changes.
    fn add_listener(&mut self, listener: Arc<dyn ScreenHandlerListener>) {
        self.get_behaviour_mut().listeners.push(listener);
        self.send_content_updates();
    }

    /// Attaches a sync handler and performs initial sync.
    fn update_sync_handler(&mut self, sync_handler: Arc<SyncHandler>) {
        let behaviour = self.get_behaviour_mut();
        behaviour.sync_handler = Some(sync_handler);
        self.sync_state();
    }

    /// Sends all updates to the client.
    ///
    /// Updates tracked slots and properties.
    fn update_to_client(&mut self) {
        for i in 0..self.get_behaviour().slots.len() {
            let behaviour = self.get_behaviour_mut();
            let slot = behaviour.slots[i].clone();
            let stack = slot.get_cloned_stack();
            self.update_tracked_slot(i, stack);
        }

        let behaviour = self.get_behaviour_mut();
        let mut prop_vec = vec![];
        for (idx, prop) in behaviour.properties.iter_mut().enumerate() {
            let value = prop.get();
            if prop.has_changed() {
                prop_vec.push((idx, value));
            }
        }

        for (idx, value) in prop_vec {
            self.update_tracked_properties(idx as i32, value);
            self.check_property_updates(idx as i32, value);
        }

        self.sync_state();
    }

    /// Updates a tracked property value.
    fn update_tracked_properties(&mut self, idx: i32, value: i32) {
        let behaviour = self.get_behaviour_mut();
        if idx <= behaviour.tracked_property_values.len() as i32 {
            behaviour.tracked_property_values[idx as usize] = value;
            for listener in &behaviour.listeners {
                listener.on_property_update(behaviour, idx as u8, value);
            }
        }
    }

    /// Checks if a property needs to be synced to the client.
    fn check_property_updates(&mut self, idx: i32, value: i32) {
        let behaviour = self.get_behaviour_mut();
        if !behaviour.disable_sync
            && let Some(old_value) = behaviour.tracked_property_values.get(idx as usize)
        {
            let old_value = *old_value;
            if old_value != value {
                behaviour
                    .tracked_property_values
                    .insert(idx as usize, value);
                if let Some(ref sync_handler) = behaviour.sync_handler {
                    sync_handler.update_property(behaviour, idx, value);
                }
            }
        }
    }

    /// Updates the tracked state of a slot.
    fn update_tracked_slot(&mut self, slot: usize, stack: ItemStack) {
        let behaviour = self.get_behaviour_mut();
        let other_stack = &behaviour.tracked_stacks[slot];
        if !(other_stack.are_equal(&stack) || other_stack.is_empty() && stack.is_empty()) {
            behaviour.tracked_stacks[slot] = stack.clone();

            for listener in &behaviour.listeners {
                listener.on_slot_update(behaviour, slot as u8, stack.clone());
            }
        }
    }

    /// Checks if a slot needs to be synced to the client.
    fn check_slot_updates(&mut self, slot: usize, stack: ItemStack) {
        let behaviour = self.get_behaviour_mut();
        if !behaviour.disable_sync {
            let prev_stack = &mut behaviour.previous_tracked_stacks[slot];

            if !prev_stack.is_in_sync(&stack) {
                prev_stack.set_received_stack(stack.clone());
                let next_revision = behaviour.next_revision();
                if let Some(sync_handler) = behaviour.sync_handler.as_ref() {
                    sync_handler.update_slot(behaviour, slot, &stack, next_revision);
                }
            }
        }
    }

    /// Checks if the cursor stack needs to be synced.
    fn check_cursor_stack_updates(&mut self) {
        let behaviour = self.get_behaviour_mut();
        if !behaviour.disable_sync {
            let cursor_stack = behaviour
                .cursor_stack
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if !behaviour.previous_cursor_stack.is_in_sync(&cursor_stack) {
                behaviour
                    .previous_cursor_stack
                    .set_received_stack(cursor_stack.clone());
                if let Some(sync_handler) = behaviour.sync_handler.as_ref() {
                    sync_handler.update_cursor_stack(&cursor_stack);
                }
            }
        }
    }

    /// Sends all content updates to listeners and sync handler.
    fn send_content_updates(&mut self) {
        let slots_len = self.get_behaviour().slots.len();

        // Two passes: slot listeners (the crafting result refill) run for every slot first, so a derived slot
        // listed before its inputs is diffed once against its fresh value (vanilla sends it once per change)
        for i in 0..slots_len {
            let slot = self.get_behaviour().slots[i].clone();
            let stack = slot.get_cloned_stack();
            self.update_tracked_slot(i, stack);
        }
        for i in 0..slots_len {
            let slot = self.get_behaviour().slots[i].clone();
            // `ResultSlot` take flow: vanilla sends the result slot on every grid change (before the diff pass)
            for pending in slot.take_pending_updates() {
                let behaviour = self.get_behaviour_mut();
                if !behaviour.disable_sync {
                    behaviour.previous_tracked_stacks[i].set_received_stack(pending.clone());
                    let next_revision = behaviour.next_revision();
                    if let Some(sync_handler) = behaviour.sync_handler.as_ref() {
                        sync_handler.update_slot(behaviour, i, &pending, next_revision);
                    }
                }
            }
            let stack = slot.get_cloned_stack();
            self.check_slot_updates(i, stack);
        }

        self.check_cursor_stack_updates();

        let behaviour = self.get_behaviour_mut();
        let mut prop_vec = vec![];
        for (idx, prop) in behaviour.properties.iter_mut().enumerate() {
            let value = prop.get();
            if prop.has_changed() {
                prop_vec.push((idx, value));
            }
        }

        for (idx, value) in prop_vec {
            self.update_tracked_properties(idx as i32, value);
            self.check_property_updates(idx as i32, value);
        }
    }

    /// Checks if a slot index is valid.
    fn is_slot_valid(&self, slot: i32) -> bool {
        slot == -1 || slot == -999 || slot < self.get_behaviour().slots.len() as i32
    }

    /// Disables synchronization (for batch operations).
    fn disable_sync(&mut self) {
        let behaviour = self.get_behaviour_mut();
        behaviour.disable_sync = true;
    }

    /// Re-enables synchronization.
    fn enable_sync(&mut self) {
        let behaviour = self.get_behaviour_mut();
        behaviour.disable_sync = false;
    }

    /// Gets the screen handler slot index for an inventory slot.
    fn get_slot_index(&self, inventory: &Arc<dyn Inventory>, slot: usize) -> Option<usize> {
        (0..self.get_behaviour().slots.len()).find(|&i| {
            Arc::ptr_eq(&self.get_behaviour().slots[i].get_inventory(), inventory)
                && self.get_behaviour().slots[i].get_index() == slot
        })
    }

    /// Performs a quick move (shift-click) from a slot.
    ///
    /// Must be implemented by concrete screen handlers to define
    /// where items go when shift-clicked from specific slots.
    fn quick_move(&mut self, player: &dyn InventoryPlayer, slot_index: i32) -> ItemStack;

    /// `AbstractContainerMenu.slotsChanged`: re-derive menu state (result slots, selection) from the slot contents.
    /// Called after every click, quick move and by tests after they fill slots directly.
    fn on_slots_changed(&mut self) {}

    /// Handles a button click event (e.g., enchantment selection, beacon effects).
    fn on_button_click(&mut self, _player: &dyn InventoryPlayer, _button_id: i32) -> bool {
        false
    }

    /// Inserts an item into a range of slots.
    ///
    /// First tries to stack with existing items, then fills empty slots.
    fn insert_item(
        &mut self,
        stack: &mut ItemStack,
        start_index: i32,
        end_index: i32,
        from_last: bool,
    ) -> bool {
        let mut success = false;
        let mut current_index = if from_last {
            end_index - 1
        } else {
            start_index
        };

        if stack.is_stackable() {
            while !stack.is_empty()
                && (if from_last {
                    current_index >= start_index
                } else {
                    current_index < end_index
                })
            {
                let slot = self.get_behaviour().slots[current_index as usize].clone();
                let mut slot_stack = slot.get_stack();

                if self.get_behaviour().can_put_in_slot(current_index as usize)
                    && !slot_stack.is_empty()
                    && slot_stack.are_items_and_components_equal(stack)
                {
                    // saturates: an oversized stack from saved data must not wrap to a small one
                    let combined_count = slot_stack.item_count.saturating_add(stack.item_count);
                    let max_slot_count = slot.get_max_item_count_for_stack(&slot_stack);
                    if combined_count <= max_slot_count {
                        stack.set_count(0);
                        slot_stack.set_count(combined_count);
                        slot.set_stack(slot_stack);
                        success = true;
                    } else if slot_stack.item_count < max_slot_count {
                        stack.decrement(max_slot_count - slot_stack.item_count);
                        slot_stack.set_count(max_slot_count);
                        slot.set_stack(slot_stack);
                        success = true;
                    }
                }

                if from_last {
                    current_index -= 1;
                } else {
                    current_index += 1;
                }
            }
        }

        if !stack.is_empty() {
            if from_last {
                current_index = end_index - 1;
            } else {
                current_index = start_index;
            }

            while if from_last {
                current_index >= start_index
            } else {
                current_index < end_index
            } {
                let slot = self.get_behaviour().slots[current_index as usize].clone();
                let slot_stack = slot.get_stack();

                if self.get_behaviour().can_put_in_slot(current_index as usize)
                    && slot_stack.is_empty()
                    && slot.can_insert(stack)
                {
                    let max_count = slot.get_max_item_count_for_stack(stack);
                    slot.set_stack(stack.split(max_count.min(stack.item_count)));
                    slot.mark_dirty();
                    success = true;
                    break;
                }

                if from_last {
                    current_index -= 1;
                } else {
                    current_index += 1;
                }
            }
        }

        success
    }

    /// Cancels any client-side changes and resynchronizes the state.
    fn cancel(&mut self) {
        self.sync_state();
    }

    /// Public entry point for slot click handling.
    fn on_slot_click(
        &mut self,
        slot_index: i32,
        button: i32,
        action_type: SlotActionType,
        player: &dyn InventoryPlayer,
    ) {
        self.internal_on_slot_click(slot_index, button, action_type, player);
    }

    /// The stack held by the cursor.
    fn carried(&self) -> ItemStack {
        self.get_behaviour()
            .cursor_stack
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// `AbstractContainerMenu.setCarried`.
    fn set_carried(&self, stack: ItemStack) {
        *self
            .get_behaviour()
            .cursor_stack
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = if stack.is_empty() {
            ItemStack::EMPTY.clone()
        } else {
            stack
        };
    }

    /// `AbstractContainerMenu.canTakeItemForPickAll`: double click may not collect from result slots.
    fn can_take_item_for_pick_all(&self, _stack: &ItemStack, _slot_index: usize) -> bool {
        true
    }

    /// `Slot.mayPickup` including the screen wide `allow_grab_items` restriction.
    fn may_pickup(&self, index: usize, player: &dyn InventoryPlayer) -> bool {
        let b = self.get_behaviour();
        b.can_grab_from_slot(index) && b.slots[index].can_take_items(player)
    }

    /// `Slot.mayPlace` including the screen wide `allow_put_items` restriction.
    fn may_place(&self, index: usize, stack: &ItemStack) -> bool {
        let b = self.get_behaviour();
        b.can_put_in_slot(index) && b.slots[index].can_insert(stack)
    }

    /// `AbstractContainerMenu.setSelectedBundleItemIndex`: the client picked an item inside the bundle in `slot_index`.
    fn set_selected_bundle_item_index(&mut self, slot_index: i32, selected: i32) {
        if slot_index < 0 || slot_index as usize >= self.get_behaviour().slots.len() {
            return;
        }
        let slot = self.get_behaviour().slots[slot_index as usize].clone();
        let mut stack = slot.get_stack();
        if let Some(mut contents) = stack.get_data_component::<BundleContentsImpl>().cloned() {
            contents.toggle_selected_item(selected);
            stack.set_data_component(contents);
            slot.set_stack_no_callbacks(stack);
        }
    }

    /// `AbstractContainerMenu.resetQuickCraft`.
    fn reset_quick_craft(&mut self) {
        let b = self.get_behaviour_mut();
        b.quickcraft_status = 0;
        b.drag_slots.clear();
    }

    /// Internal slot click handling implementation: a port of vanilla `AbstractContainerMenu.doClick`.
    ///
    /// Afterwards the equipment slots (armor, offhand) of the player screen are compared with their state before the
    /// click and any change is announced to the other players.
    fn internal_on_slot_click(
        &mut self,
        slot_index: i32,
        button: i32,
        action_type: SlotActionType,
        player: &dyn InventoryPlayer,
    ) {
        let watch = self.window_type().is_none() && self.get_behaviour().slots.len() > 45;
        // the selected hotbar slot is the main hand
        let held_screen_slot = 36 + player.get_inventory().get_selected_slot() as usize;
        let before: Vec<(usize, ItemStack)> = if watch {
            [5usize, 6, 7, 8, 45, held_screen_slot]
                .iter()
                .map(|&i| (i, self.get_behaviour().slots[i].get_stack()))
                .collect()
        } else {
            Vec::new()
        };
        self.do_click(slot_index, button, action_type, player);
        let mut changed: Vec<(usize, ItemStack, ItemStack)> = Vec::new();
        for (i, old) in before {
            let now = self.get_behaviour().slots[i].get_stack();
            if !(old.are_equal(&now) || old.is_empty() && now.is_empty()) {
                changed.push((i, old, now));
            }
        }
        // both hands changed and exchanged their stacks: one hand-swap event instead of two equipment entries
        let swap = {
            let main = changed.iter().find(|(i, _, _)| *i == held_screen_slot);
            let off = changed.iter().find(|(i, _, _)| *i == 45);
            match (main, off) {
                (Some((_, mo, mn)), Some((_, oo, on))) if mo.are_equal(on) && oo.are_equal(mn) => {
                    Some((mn.clone(), on.clone()))
                }
                _ => None,
            }
        };
        if let Some((main, off)) = &swap {
            player.enqueue_hand_swap(main, off);
        }
        for (i, _old, now) in changed {
            if swap.is_some() && (i == held_screen_slot || i == 45) {
                continue;
            }
            let eq = if i == held_screen_slot {
                Some(EquipmentSlot::MAIN_HAND)
            } else {
                player_screen_equipment_slot(i)
            };
            if let Some(eq) = eq {
                player.enqueue_equipment_change(
                    &eq,
                    if now.is_empty() {
                        ItemStack::EMPTY
                    } else {
                        &now
                    },
                );
            }
        }
    }

    /// `AbstractContainerMenu.doClick`.
    fn do_click(
        &mut self,
        slot_index: i32,
        button: i32,
        action_type: SlotActionType,
        player: &dyn InventoryPlayer,
    ) {
        if action_type == SlotActionType::QuickCraft {
            self.click_quick_craft(slot_index, button, player);
            return;
        }
        if self.get_behaviour().quickcraft_status != 0 {
            self.reset_quick_craft();
            return;
        }
        let slot_count = self.get_behaviour().slots.len();
        let valid = slot_index >= 0 && (slot_index as usize) < slot_count;
        match action_type {
            SlotActionType::Pickup | SlotActionType::QuickMove if button == 0 || button == 1 => {
                self.click_pickup(slot_index, button, action_type, player);
            }
            SlotActionType::Swap if (0..9).contains(&button) || button == 40 => {
                if valid {
                    self.click_swap(slot_index as usize, button as usize, player);
                }
            }
            SlotActionType::Clone => {
                if player.has_infinite_materials() && valid && self.carried().is_empty() {
                    let stack = self.get_behaviour().slots[slot_index as usize].get_stack();
                    if !stack.is_empty() {
                        let max = stack.get_max_stack_size();
                        self.set_carried(stack.copy_with_count(max));
                    }
                }
            }
            SlotActionType::Throw => {
                if valid && self.carried().is_empty() {
                    self.click_throw(slot_index as usize, button, player);
                }
            }
            SlotActionType::PickupAll if valid => {
                self.click_pickup_all(slot_index as usize, button, player);
            }
            _ => {}
        }
    }

    /// Drag (`QUICK_CRAFT`) state machine of `doClick`.
    #[expect(
        clippy::if_same_then_else,
        reason = "the branches follow vanilla's cases"
    )]
    fn click_quick_craft(&mut self, slot_index: i32, button: i32, player: &dyn InventoryPlayer) {
        let expected = self.get_behaviour().quickcraft_status;
        let status = (button & 3) as u8;
        self.get_behaviour_mut().quickcraft_status = status;
        if (expected != 1 || status != 2) && expected != status {
            self.reset_quick_craft();
        } else if self.carried().is_empty() {
            self.reset_quick_craft();
        } else if status == 0 {
            let drag_type = ((button >> 2) & 3) as u8;
            self.get_behaviour_mut().quickcraft_type = drag_type;
            if drag_type == 0
                || drag_type == 1
                || (drag_type == 2 && player.has_infinite_materials())
            {
                let b = self.get_behaviour_mut();
                b.quickcraft_status = 1;
                b.drag_slots.clear();
            } else {
                self.reset_quick_craft();
            }
        } else if status == 1 {
            if slot_index < 0 || slot_index as usize >= self.get_behaviour().slots.len() {
                return;
            }
            let idx = slot_index as usize;
            let carried = self.carried();
            let slot = self.get_behaviour().slots[idx].clone();
            let drag_type = self.get_behaviour().quickcraft_type;
            let size = self.get_behaviour().drag_slots.len();
            if can_item_quick_replace(Some(&slot), &carried, true)
                && self.may_place(idx, &carried)
                && (drag_type == 2 || usize::from(carried.item_count) > size)
                && !self.get_behaviour().drag_slots.contains(&(idx as u32))
            {
                self.get_behaviour_mut().drag_slots.push(idx as u32);
            }
        } else if status == 2 {
            if !self.get_behaviour().drag_slots.is_empty() {
                if self.get_behaviour().drag_slots.len() == 1 {
                    let first = self.get_behaviour().drag_slots[0] as i32;
                    let drag_type = i32::from(self.get_behaviour().quickcraft_type);
                    self.reset_quick_craft();
                    self.do_click(first, drag_type, SlotActionType::Pickup, player);
                    return;
                }
                let mut source = self.carried();
                if source.is_empty() {
                    self.reset_quick_craft();
                    return;
                }
                let carried = self.carried();
                let mut remaining = i32::from(carried.item_count);
                let drag_type = self.get_behaviour().quickcraft_type;
                let slots_list = self.get_behaviour().drag_slots.clone();
                let n = slots_list.len();
                for idx in slots_list {
                    let idx = idx as usize;
                    let slot = self.get_behaviour().slots[idx].clone();
                    if can_item_quick_replace(Some(&slot), &carried, true)
                        && self.may_place(idx, &carried)
                        && (drag_type == 2 || usize::from(carried.item_count) >= n)
                    {
                        let current = i32::from(slot.get_stack().item_count);
                        let max = i32::from(source.get_max_stack_size())
                            .min(i32::from(slot.get_max_item_count_for_stack(&source)));
                        let new_count =
                            (quick_craft_place_count(n, drag_type, &source) + current).min(max);
                        remaining -= new_count - current;
                        slot.set_stack(source.copy_with_count(new_count.clamp(0, 255) as u8));
                    }
                }
                source.set_count(remaining.clamp(0, 255) as u8);
                self.set_carried(source);
            }
            self.reset_quick_craft();
        } else {
            self.reset_quick_craft();
        }
    }

    /// `PICKUP` / `QUICK_MOVE` with the left (0) or right (1) button.
    fn click_pickup(
        &mut self,
        slot_index: i32,
        button: i32,
        action_type: SlotActionType,
        player: &dyn InventoryPlayer,
    ) {
        let secondary = button == 1;
        if slot_index == SLOT_INDEX_OUTSIDE {
            let mut carried = self.carried();
            if !carried.is_empty() {
                if secondary {
                    let one = carried.split(1);
                    self.set_carried(carried);
                    player.drop_item(one, true);
                } else {
                    self.set_carried(ItemStack::EMPTY.clone());
                    player.drop_item(carried, true);
                }
            }
            return;
        }
        if slot_index < 0 || slot_index as usize >= self.get_behaviour().slots.len() {
            return;
        }
        let idx = slot_index as usize;
        let slot = self.get_behaviour().slots[idx].clone();
        if action_type == SlotActionType::QuickMove {
            if !self.may_pickup(idx, player) {
                return;
            }
            let mut moved = self.quick_move(player, slot_index);
            while !moved.is_empty() && slot.get_stack().item.id == moved.item.id {
                moved = self.quick_move(player, slot_index);
            }
            return;
        }
        let clicked = slot.get_stack();
        let carried = self.carried();
        if self.try_item_click_behaviour_override(player, secondary, idx, &clicked, &carried) {
            slot.mark_dirty();
            return;
        }
        // vanilla changes the stacks in place (a bundle clears its selection on the way), so look again
        let clicked = slot.get_stack();
        let carried = self.carried();
        if clicked.is_empty() {
            if !carried.is_empty() {
                let n = if secondary { 1 } else { carried.item_count };
                let rest = self.safe_insert(idx, carried, n);
                self.set_carried(rest);
            }
        } else if slot.can_take_items(player) {
            // a screen that forbids grabbing (deposit-only plugin GUI) still merges matching stacks into the slot
            let grab = self.get_behaviour().can_grab_from_slot(idx);
            if carried.is_empty() {
                if grab {
                    let n = if secondary {
                        clicked.item_count.div_ceil(2)
                    } else {
                        clicked.item_count
                    };
                    if let Some(taken) = slot.try_take_stack_range(n, u8::MAX, player) {
                        self.set_carried(taken.clone());
                        slot.on_take_item(player, &taken);
                    }
                }
            } else if self.may_place(idx, &carried) {
                if clicked.are_items_and_components_equal(&carried) {
                    let n = if secondary { 1 } else { carried.item_count };
                    let rest = self.safe_insert(idx, carried, n);
                    self.set_carried(rest);
                } else if grab && carried.item_count <= slot.get_max_item_count_for_stack(&carried)
                {
                    self.set_carried(clicked);
                    slot.set_stack(carried);
                }
            } else if grab && clicked.are_items_and_components_equal(&carried) {
                let room = carried
                    .get_max_stack_size()
                    .saturating_sub(carried.item_count);
                if let Some(taken) = slot.try_take_stack_range(clicked.item_count, room, player) {
                    let mut carried = carried;
                    carried.increment(taken.item_count);
                    self.set_carried(carried);
                    slot.on_take_item(player, &taken);
                }
            }
        }
        slot.mark_dirty();
    }

    /// `Slot.safeInsert(stack, count)` honouring the screen wide `allow_put_items` restriction.
    fn safe_insert(&self, index: usize, stack: ItemStack, count: u8) -> ItemStack {
        if stack.is_empty() || !self.may_place(index, &stack) {
            return stack;
        }
        self.get_behaviour().slots[index].insert_stack_count(stack, count)
    }

    /// `AbstractContainerMenu.tryItemClickBehaviourOverride`: bundles on the cursor or in the clicked slot.
    fn try_item_click_behaviour_override(
        &self,
        player: &dyn InventoryPlayer,
        secondary: bool,
        index: usize,
        clicked: &ItemStack,
        carried: &ItemStack,
    ) -> bool {
        let slot = self.get_behaviour().slots[index].clone();
        let access = ScreenAccess {
            can_grab: self.get_behaviour().can_grab_from_slot(index),
            can_put: self.get_behaviour().can_put_in_slot(index),
        };
        if is_bundle_item(carried) {
            let mut bundle = carried.clone();
            if bundle_stacked_on_other(&mut bundle, &slot, secondary, player, access) {
                self.set_carried(bundle);
                return true;
            }
        }
        if is_bundle_item(clicked) {
            let mut bundle = clicked.clone();
            let mut carried_now = carried.clone();
            let handled = bundle_other_stacked_on_me(
                &mut bundle,
                &mut carried_now,
                &slot,
                secondary,
                player,
                access,
            );
            slot.set_stack_no_callbacks(bundle);
            self.set_carried(carried_now);
            return handled;
        }
        false
    }

    /// `SWAP` with a hotbar key (0-8) or the offhand key (40).
    fn click_swap(&mut self, slot_index: usize, key: usize, player: &dyn InventoryPlayer) {
        let inventory = player.get_inventory();
        let mut hotbar = inventory.get_stack(key);
        let slot = self.get_behaviour().slots[slot_index].clone();
        let slot_item = slot.get_stack();
        if hotbar.is_empty() && slot_item.is_empty() {
            return;
        }
        if hotbar.is_empty() {
            if self.may_pickup(slot_index, player) {
                inventory.set_stack(key, slot_item.clone());
                slot.set_stack(ItemStack::EMPTY.clone());
                slot.on_take_item(player, &slot_item);
            }
        } else if slot_item.is_empty() {
            if self.may_place(slot_index, &hotbar) {
                let max = slot.get_max_item_count_for_stack(&hotbar);
                if hotbar.item_count > max {
                    let part = hotbar.split(max);
                    inventory.set_stack(key, hotbar);
                    slot.set_stack(part);
                } else {
                    inventory.set_stack(key, ItemStack::EMPTY.clone());
                    slot.set_stack(hotbar);
                }
            }
        } else if self.may_pickup(slot_index, player) && self.may_place(slot_index, &hotbar) {
            let max = slot.get_max_item_count_for_stack(&hotbar);
            if hotbar.item_count > max {
                let part = hotbar.split(max);
                inventory.set_stack(key, hotbar);
                slot.set_stack(part);
                slot.on_take_item(player, &slot_item);
                let mut displaced = slot_item;
                inventory.insert_stack_anywhere(&mut displaced);
                if !displaced.is_empty() {
                    player.drop_item(displaced, true);
                }
            } else {
                inventory.set_stack(key, slot_item.clone());
                slot.set_stack(hotbar);
                slot.on_take_item(player, &slot_item);
            }
        }
    }

    /// `THROW` (Q key: one item, Ctrl+Q: the whole stack and every following stack of the same item).
    fn click_throw(&mut self, index: usize, button: i32, player: &dyn InventoryPlayer) {
        let slot = self.get_behaviour().slots[index].clone();
        let amount = if button == 0 {
            1
        } else {
            slot.get_stack().item_count
        };
        let mut taken = take_for_throw(self, index, &slot, amount, player);
        player.drop_item(taken.clone(), true);
        if button == 1 {
            while !taken.is_empty() && slot.get_stack().item.id == taken.item.id {
                taken = take_for_throw(self, index, &slot, amount, player);
                player.drop_item(taken.clone(), true);
            }
        }
    }

    /// `PICKUP_ALL` (double click): gather matching stacks onto the cursor, partial stacks first.
    fn click_pickup_all(&mut self, slot_index: usize, button: i32, player: &dyn InventoryPlayer) {
        let slot = self.get_behaviour().slots[slot_index].clone();
        let mut carried = self.carried();
        if carried.is_empty() || (slot.has_stack() && self.may_pickup(slot_index, player)) {
            return;
        }
        let len = self.get_behaviour().slots.len() as i32;
        let (start, step) = if button == 0 { (0, 1) } else { (len - 1, -1) };
        for pass in 0..2 {
            let mut i = start;
            while i >= 0 && i < len && carried.item_count < carried.get_max_stack_size() {
                let target = self.get_behaviour().slots[i as usize].clone();
                let idx = i as usize;
                if target.has_stack()
                    && can_item_quick_replace(Some(&target), &carried, true)
                    && self.may_pickup(idx, player)
                    && self.can_take_item_for_pick_all(&carried, idx)
                {
                    let item = target.get_stack();
                    if pass != 0 || item.item_count != item.get_max_stack_size() {
                        let room = carried
                            .get_max_stack_size()
                            .saturating_sub(carried.item_count);
                        let taken = target.safe_take(item.item_count, room, player);
                        carried.increment(taken.item_count);
                    }
                }
                i += step;
            }
        }
        self.set_carried(carried);
    }
}

/// `Slot.safeTake(amount, MAX_VALUE)` for throwing (the player can always drop).
fn take_for_throw<H: ScreenHandler + ?Sized>(
    handler: &H,
    index: usize,
    slot: &Arc<dyn Slot>,
    amount: u8,
    player: &dyn InventoryPlayer,
) -> ItemStack {
    if !handler.may_pickup(index, player) {
        return ItemStack::EMPTY.clone();
    }
    slot.safe_take(amount, u8::MAX, player)
}

/// `AbstractContainerMenu.canItemQuickReplace`.
fn can_item_quick_replace(
    slot: Option<&Arc<dyn Slot>>,
    stack: &ItemStack,
    ignore_size: bool,
) -> bool {
    let target = slot.map(|s| s.get_stack());
    let empty = target.as_ref().is_none_or(ItemStack::is_empty);
    if !empty
        && let Some(target) = &target
        && stack.are_items_and_components_equal(target)
    {
        let extra = if ignore_size {
            0
        } else {
            i32::from(stack.item_count)
        };
        return i32::from(target.item_count) + extra <= i32::from(stack.get_max_stack_size());
    }
    empty
}

/// `AbstractContainerMenu.getQuickCraftPlaceCount`.
fn quick_craft_place_count(slot_count: usize, drag_type: u8, stack: &ItemStack) -> i32 {
    match drag_type {
        0 => (f32::from(stack.item_count) / slot_count as f32).floor() as i32,
        1 => 1,
        2 => i32::from(stack.get_max_stack_size()),
        _ => i32::from(stack.item_count),
    }
}

/// `BundleItem` (the stack is one of the `#bundles` items).
fn is_bundle_item(stack: &ItemStack) -> bool {
    !stack.is_empty()
        && pumpkin_data::tag::Item::MINECRAFT_BUNDLES.contains(stack.item.id)
        && stack.get_data_component::<BundleContentsImpl>().is_some()
}

/// The screen wide put/grab restrictions of a slot (deposit-only or withdraw-only plugin screens).
#[derive(Clone, Copy)]
struct ScreenAccess {
    can_grab: bool,
    can_put: bool,
}

/// `BundleItem.playInsertSound` / `playRemoveOneSound` (volume 0.8, pitch 0.8 + 0.4 * random) and `playInsertFailSound` (1.0, 1.0).
fn bundle_sound(player: &dyn InventoryPlayer, sound: pumpkin_data::sound::Sound) {
    if matches!(sound, pumpkin_data::sound::Sound::ItemBundleInsertFail) {
        player.play_sound_to_others(sound, 1.0, 1.0, 0.0);
    } else {
        player.play_sound_to_others(sound, 0.8, 0.8, 0.4);
    }
}

/// `BundleItem.overrideStackedOnOther`: the bundle is on the cursor and the slot is clicked.
fn bundle_stacked_on_other(
    bundle_stack: &mut ItemStack,
    slot: &Arc<dyn Slot>,
    secondary: bool,
    player: &dyn InventoryPlayer,
    access: ScreenAccess,
) -> bool {
    let Some(mut contents) = bundle_stack
        .get_data_component::<BundleContentsImpl>()
        .cloned()
    else {
        return false;
    };
    let target = slot.get_stack();
    if !secondary && !target.is_empty() {
        // `BundleItem.overrideStackedOnOther`: insert sound when something moved, the fail sound otherwise
        if bundle_try_transfer(&mut contents, slot, player, access) > 0 {
            bundle_sound(player, pumpkin_data::sound::Sound::ItemBundleInsert);
        } else {
            bundle_sound(player, pumpkin_data::sound::Sound::ItemBundleInsertFail);
        }
    } else if secondary && target.is_empty() {
        if let Some(removed) = contents.remove_one() {
            let count = removed.item_count;
            let mut leftover = if access.can_put {
                slot.insert_stack_count(removed, count)
            } else {
                removed
            };
            if leftover.item_count > 0 {
                contents.try_insert(&mut leftover);
            } else {
                bundle_sound(player, pumpkin_data::sound::Sound::ItemBundleRemoveOne);
            }
        }
    } else {
        return false;
    }
    bundle_stack.set_data_component(contents);
    true
}

/// `BundleContents.Mutable.tryTransfer`.
fn bundle_try_transfer(
    contents: &mut BundleContentsImpl,
    slot: &Arc<dyn Slot>,
    player: &dyn InventoryPlayer,
    access: ScreenAccess,
) -> u8 {
    if !access.can_grab {
        return 0;
    }
    let item = slot.get_stack();
    let Some(weight) = BundleContentsImpl::item_weight(&item) else {
        return 0;
    };
    let max = contents.max_amount_to_add(weight).clamp(0, 255) as u8;
    if BundleContentsImpl::can_item_be_in_bundle(&item) {
        let mut taken = slot.safe_take(item.item_count, max, player);
        contents.try_insert(&mut taken)
    } else {
        0
    }
}

/// `BundleItem.overrideOtherStackedOnMe`: the bundle is in the clicked slot and `carried` is on the cursor.
fn bundle_other_stacked_on_me(
    bundle_stack: &mut ItemStack,
    carried: &mut ItemStack,
    slot: &Arc<dyn Slot>,
    secondary: bool,
    player: &dyn InventoryPlayer,
    access: ScreenAccess,
) -> bool {
    let Some(mut contents) = bundle_stack
        .get_data_component::<BundleContentsImpl>()
        .cloned()
    else {
        return false;
    };
    let modifiable = access.can_grab && access.can_put && slot.allow_modification(player);
    if !secondary && carried.is_empty() {
        contents.toggle_selected_item(-1);
        bundle_stack.set_data_component(contents);
        return false;
    }
    let handled = if !secondary && !carried.is_empty() {
        if modifiable && contents.try_insert(carried) > 0 {
            bundle_sound(player, pumpkin_data::sound::Sound::ItemBundleInsert);
        } else {
            bundle_sound(player, pumpkin_data::sound::Sound::ItemBundleInsertFail);
        }
        true
    } else if secondary && carried.is_empty() {
        if modifiable && let Some(removed) = contents.remove_one() {
            bundle_sound(player, pumpkin_data::sound::Sound::ItemBundleRemoveOne);
            *carried = removed;
        }
        true
    } else {
        contents.toggle_selected_item(-1);
        false
    };
    bundle_stack.set_data_component(contents);
    handled
}

pub trait ScreenHandlerListener: Send + Sync {
    fn on_slot_update(
        &self,
        _screen_handler: &ScreenHandlerBehaviour,
        _slot: u8,
        _stack: ItemStack,
    ) {
    }
    fn on_property_update(
        &self,
        _screen_handler: &ScreenHandlerBehaviour,
        _property: u8,
        _value: i32,
    ) {
    }
}

/// Sends a changed data slot to the client (vanilla `ClientboundContainerSetDataPacket`), for menus whose properties
/// are not covered by their own listener (loom, stonecutter).
pub struct PropertySyncListener;

impl ScreenHandlerListener for PropertySyncListener {
    fn on_property_update(
        &self,
        screen_handler: &ScreenHandlerBehaviour,
        property: u8,
        value: i32,
    ) {
        if let Some(sync_handler) = screen_handler.sync_handler.as_ref() {
            sync_handler.update_property(screen_handler, i32::from(property), value);
        }
    }
}

pub type SharedScreenHandler = Arc<Mutex<dyn ScreenHandler>>;

pub trait ScreenHandlerFactory: Send + Sync {
    fn create_screen_handler(
        &self,
        sync_id: u8,
        player_inventory: &Arc<PlayerInventory>,
        player: &dyn InventoryPlayer,
    ) -> Option<SharedScreenHandler>;
    fn get_display_name(&self) -> TextComponent;
}

pub struct ScreenHandlerBehaviour {
    /// Slots in this screen handler (includes both container and player slots).
    pub slots: Vec<Arc<dyn Slot>>,
    /// Sync ID for client-server matching (matches the window ID in protocol).
    pub sync_id: u8,
    /// Registered listeners for slot/property changes.
    pub listeners: Vec<Arc<dyn ScreenHandlerListener>>,
    /// Sync handler for sending updates to the client.
    pub sync_handler: Option<Arc<SyncHandler>>,
    /// Current tracked stacks for comparison with previous state.
    pub tracked_stacks: Vec<ItemStack>,
    /// The item currently held by the player's cursor (held item).
    pub cursor_stack: Arc<Mutex<ItemStack>>,
    /// Previous tracked stacks for detecting changes that need syncing.
    pub previous_tracked_stacks: Vec<TrackedStack>,
    /// Previous cursor stack for detecting cursor changes.
    pub previous_cursor_stack: TrackedStack,
    /// Revision counter for sync tracking (increments on each change).
    pub revision: AtomicU32,
    /// Whether sync is temporarily disabled (for batch operations).
    pub disable_sync: bool,
    /// Container properties (furnace progress, enchantment levels, etc.).
    pub properties: Vec<ScreenProperty>,
    /// Tracked property values for detecting changes.
    pub tracked_property_values: Vec<i32>,
    /// The window type for this container ( determines client UI).
    pub window_type: Option<WindowType>,
    /// Slots selected during a drag operation (for multi-slot distribution).
    pub drag_slots: Vec<u32>,
    /// Drag state (`quickcraftStatus`: 0 start, 1 adding slots, 2 end) and drag type (0 even split, 1 single, 2 clone).
    pub quickcraft_status: u8,
    pub quickcraft_type: u8,
    /// Whether players can grab items out of the inventory.
    pub allow_grab_items: bool,
    /// Whether players can put items into the inventory from their own.
    pub allow_put_items: bool,
    /// Number of slots that belong to the container (not the player inventory).
    pub container_slots: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClickType {
    Left,
    Right,
    ShiftLeft,
    ShiftRight,
    Middle,
    Drop,
    ControlDrop,
    DoubleClick,
    NumberKey(u8),
    Unknown,
}

impl ScreenHandlerBehaviour {
    #[must_use]
    pub fn new(sync_id: u8, window_type: Option<WindowType>) -> Self {
        Self {
            slots: Vec::new(),
            sync_id,
            listeners: Vec::new(),
            sync_handler: None,
            tracked_stacks: Vec::new(),
            cursor_stack: Arc::new(Mutex::new(ItemStack::EMPTY.clone())),
            previous_tracked_stacks: Vec::new(),
            previous_cursor_stack: TrackedStack::EMPTY,
            revision: AtomicU32::new(0),
            disable_sync: false,
            properties: Vec::new(),
            tracked_property_values: Vec::new(),
            window_type,
            drag_slots: Vec::new(),
            quickcraft_status: 0,
            quickcraft_type: 0,
            allow_grab_items: true,
            allow_put_items: true,
            container_slots: 0,
        }
    }

    const fn can_put_in_slot(&self, index: usize) -> bool {
        index >= self.container_slots || self.allow_put_items
    }

    const fn can_grab_from_slot(&self, index: usize) -> bool {
        index >= self.container_slots || self.allow_grab_items
    }

    pub fn next_revision(&self) -> u32 {
        self.revision.fetch_add(1, Ordering::Relaxed);
        self.revision.fetch_and(32767, Ordering::Relaxed) & 32767
    }
}
