use std::any::Any;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::inventory::Inventory;
use pumpkin_data::data_component_impl::{EnchantableImpl, EnchantmentsImpl, StoredEnchantmentsImpl};
use pumpkin_data::item::Item;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::screen::WindowType;
use pumpkin_data::sound::Sound;
use pumpkin_data::statistic::{CustomStatistic, StatisticCategory};

use crate::{
    player::player_inventory::PlayerInventory,
    screen_handler::{InventoryPlayer, ScreenHandler, ScreenHandlerBehaviour, offer_or_drop_stack},
    slot::{NormalSlot, Slot},
    window_property::{EnchantmentTable, WindowProperty},
};

/// `EnchantmentMenu$2`: the item slot holds a single item.
struct ItemSlot(NormalSlot, Arc<AtomicBool>);

impl Slot for ItemSlot {
    fn get_inventory(&self) -> Arc<dyn Inventory> {
        self.0.get_inventory()
    }

    fn get_index(&self) -> usize {
        self.0.get_index()
    }

    fn set_id(&self, id: usize) {
        self.0.set_id(id);
    }

    fn get_max_item_count(&self) -> u8 {
        1
    }

    fn mark_dirty(&self) {
        // `Slot.setChanged` -> `Container.setChanged` -> `EnchantmentMenu.slotsChanged`
        self.1.store(true, Ordering::Relaxed);
        self.0.mark_dirty();
    }
}

struct LapisSlot(NormalSlot, Arc<AtomicBool>);

fn is_lapis(stack: &ItemStack) -> bool {
    stack.item == &Item::LAPIS_LAZULI
}

impl LapisSlot {
    fn new(inventory: Arc<dyn Inventory>, dirty: Arc<AtomicBool>) -> Self {
        Self(NormalSlot::new(inventory, 1), dirty)
    }
}

impl Slot for LapisSlot {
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
        is_lapis(stack)
    }

    fn mark_dirty(&self) {
        // `Slot.setChanged` -> `Container.setChanged` -> `EnchantmentMenu.slotsChanged`
        self.1.store(true, Ordering::Relaxed);
        self.0.mark_dirty();
    }
}

pub struct EnchantingTableScreenHandler {
    pub inventory: Arc<dyn Inventory>,
    behaviour: ScreenHandlerBehaviour,
    pub level_requirements: [i32; 3],
    pub enchantment_id: [i32; 3],
    pub enchantment_level: [i32; 3],
    pub enchantment_seed: i32,
    /// Bookshelf count of the last `slotsChanged` (vanilla recounts the shelves on every recompute).
    pub bookshelf_count: i32,
    power: Arc<dyn Fn() -> i32 + Send + Sync>,
    /// set by the enchant slots' `mark_dirty` (vanilla `Slot.setChanged`), consumed by the click handler
    dirty: Arc<AtomicBool>,
}

impl EnchantingTableScreenHandler {
    pub fn new(
        sync_id: u8,
        player_inventory: &Arc<PlayerInventory>,
        inventory: &Arc<dyn Inventory>,
        enchantment_seed: i32,
        power: Arc<dyn Fn() -> i32 + Send + Sync>,
    ) -> Self {
        let mut handler = Self {
            inventory: inventory.clone(),
            behaviour: ScreenHandlerBehaviour::new(sync_id, Some(WindowType::Enchantment)),
            level_requirements: [0; 3],
            enchantment_id: [-1; 3],
            enchantment_level: [-1; 3],
            enchantment_seed,
            bookshelf_count: 0,
            power,
            dirty: Arc::new(AtomicBool::new(false)),
        };

        // Enchanting slots: 0 is item, 1 is lapis
        handler.add_slot(Arc::new(ItemSlot(NormalSlot::new(inventory.clone(), 0), handler.dirty.clone())));
        handler.add_slot(Arc::new(LapisSlot::new(inventory.clone(), handler.dirty.clone())));

        let player_inventory: Arc<dyn Inventory> = player_inventory.clone();
        handler.add_player_slots(&player_inventory);

        handler
    }

    /// `ItemStack.isEnchantable`: has the `enchantable` component and an empty `enchantments` component.
    fn is_enchantable(item: &ItemStack) -> bool {
        item.get_data_component::<EnchantableImpl>().is_some()
            && item
                .get_data_component::<EnchantmentsImpl>()
                .is_some_and(|e| e.enchantment.is_empty())
    }

    /// `EnchantmentMenu.slotsChanged` for the enchant container.
    pub fn update_enchantments(&mut self, player: &dyn InventoryPlayer) {
        self.dirty.store(false, Ordering::Relaxed);
        let item = self.inventory.get_stack(0);

        if item.is_empty() || !Self::is_enchantable(&item) {
            for i in 0..3 {
                self.level_requirements[i] = 0;
                self.enchantment_id[i] = -1;
                self.enchantment_level[i] = -1;
            }
        } else {
            self.bookshelf_count = (self.power)();
            let offers =
                super::offers::compute_offers(self.enchantment_seed, self.bookshelf_count, &item);
            for i in 0..3 {
                self.level_requirements[i] = offers.costs[i];
                if let Some((e, l)) = offers.clues[i] {
                    self.enchantment_id[i] = e.id as i32;
                    self.enchantment_level[i] = l;
                } else {
                    self.enchantment_id[i] = -1;
                    self.enchantment_level[i] = -1;
                }
            }

            if player.fire_prepare_item_enchant_event(
                &item,
                &mut self.level_requirements,
                &mut self.enchantment_id,
                &mut self.enchantment_level,
                self.bookshelf_count,
            ) {
                for i in 0..3 {
                    self.level_requirements[i] = 0;
                    self.enchantment_id[i] = -1;
                    self.enchantment_level[i] = -1;
                }
            }
        }
        self.send_property_updates();
    }

    /// `ItemStack.enchant`: `EnchantmentHelper.updateEnchantments` with `upgrade` (keeps the higher level) on the
    /// `stored_enchantments` component of enchanted books and on `enchantments` otherwise.
    fn enchant(stack: &mut ItemStack, stored: bool, enchant: &'static pumpkin_data::Enchantment, level: i32) {
        use std::borrow::Cow;
        let mut list: Vec<(&'static pumpkin_data::Enchantment, i32)> = if stored {
            stack
                .get_data_component::<StoredEnchantmentsImpl>()
                .map(|e| e.enchantment.to_vec())
                .unwrap_or_default()
        } else {
            stack
                .get_data_component::<EnchantmentsImpl>()
                .map(|e| e.enchantment.to_vec())
                .unwrap_or_default()
        };
        if let Some(e) = list.iter_mut().find(|(e, _)| e.id == enchant.id) {
            e.1 = e.1.max(level);
        } else {
            list.push((enchant, level));
        }
        if stored {
            stack.set_data_component(StoredEnchantmentsImpl { enchantment: Cow::Owned(list) });
        } else {
            stack.set_data_component(EnchantmentsImpl { enchantment: Cow::Owned(list) });
        }
    }

    fn send_property_updates(&self) {
        if let Some(sync_handler) = self.behaviour.sync_handler.as_ref() {
            for i in 0..3 {
                let (id, val) = WindowProperty::new(
                    EnchantmentTable::LevelRequirement { slot: i as u8 },
                    self.level_requirements[i] as i16,
                )
                .into_tuple();
                sync_handler.update_property(&self.behaviour, id as i32, val as i32);

                let (id, val) = WindowProperty::new(
                    EnchantmentTable::EnchantmentId { slot: i as u8 },
                    self.enchantment_id[i] as i16,
                )
                .into_tuple();
                sync_handler.update_property(&self.behaviour, id as i32, val as i32);

                let (id, val) = WindowProperty::new(
                    EnchantmentTable::EnchantmentLevel { slot: i as u8 },
                    self.enchantment_level[i] as i16,
                )
                .into_tuple();
                sync_handler.update_property(&self.behaviour, id as i32, val as i32);
            }

            let (id, val) = WindowProperty::new(
                EnchantmentTable::EnchantmentSeed,
                (self.enchantment_seed & 0xFFFF) as i16,
            )
            .into_tuple();
            sync_handler.update_property(&self.behaviour, id as i32, val as i32);
        }
    }
}

impl ScreenHandler for EnchantingTableScreenHandler {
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
        self.inventory.on_close();
        // Return items to player
        for i in 0..2 {
            let stack = self.inventory.remove_stack(i);
            if !stack.is_empty() {
                offer_or_drop_stack(player, stack);
            }
        }
    }

    /// `EnchantmentMenu.clickMenuButton`.
    fn on_button_click(&mut self, player: &dyn InventoryPlayer, id: i32) -> bool {
        if !(0..3).contains(&id) {
            return false;
        }
        let cost = id + 1;
        let mut item_stack = self.inventory.get_stack(0);
        let mut lapis_stack = self.inventory.get_stack(1);
        if (lapis_stack.is_empty() || i32::from(lapis_stack.item_count) < cost)
            && !player.has_infinite_materials()
        {
            return false;
        }
        let level_req = self.level_requirements[id as usize];
        if level_req <= 0
            || item_stack.is_empty()
            || !((player.experience_level() >= cost && player.experience_level() >= level_req)
                || player.has_infinite_materials())
        {
            return false;
        }

        let (mut enchantments, _) =
            super::offers::enchantment_list(self.enchantment_seed, id, level_req, &item_stack);
        if enchantments.is_empty() {
            return true;
        }
        if player.fire_enchant_item_event(&item_stack, id, level_req, &mut enchantments)
            || enchantments.is_empty()
        {
            return false;
        }

        // Player.onEnchantmentPerformed: levels are taken (and the seed rerolled) in creative too
        player.on_enchantment_performed(cost);

        if item_stack.item == &Item::BOOK {
            // ItemStack.transmuteCopy keeps the book's data components
            item_stack.item = &Item::ENCHANTED_BOOK;
            item_stack.set_count(1);
        }
        let stored = item_stack.item == &Item::ENCHANTED_BOOK;
        for (enchant, level) in enchantments {
            Self::enchant(&mut item_stack, stored, enchant, level);
        }
        self.inventory.set_stack(0, item_stack.clone());

        // ItemStack.consume(cost, player)
        if !player.has_infinite_materials() {
            lapis_stack.decrement(cost as u8);
        }
        if lapis_stack.is_empty() {
            self.inventory.set_stack(1, ItemStack::EMPTY.clone());
        } else {
            self.inventory.set_stack(1, lapis_stack);
        }

        player.increment_stat(
            StatisticCategory::Custom,
            CustomStatistic::EnchantItem as i32,
            1,
        );
        player.on_enchanted_item(cost);

        self.update_enchantments(player);
        self.enchantment_seed = player.enchantment_seed();
        self.update_enchantments(player);
        self.send_content_updates();

        // Vanilla plays the table use sound at a random pitch in [0.9, 1.0)
        let pitch = rand::random::<f32>().mul_add(0.1, 0.9);
        player.play_block_sound(Sound::BlockEnchantmentTableUse, pitch);

        true
    }

    fn quick_move(&mut self, player: &dyn InventoryPlayer, slot_index: i32) -> ItemStack {
        let slot = self.get_behaviour().slots[slot_index as usize].clone();
        if !slot.has_stack() {
            return ItemStack::EMPTY.clone();
        }
        let mut slot_stack = slot.get_stack();
        let stack_left = slot_stack.clone();

        if slot_index < 2 {
            if !self.insert_item(&mut slot_stack, 2, 38, true) {
                return ItemStack::EMPTY.clone();
            }
        } else if is_lapis(&slot_stack) {
            if !self.insert_item(&mut slot_stack, 1, 2, true) {
                return ItemStack::EMPTY.clone();
            }
        } else {
            let first = self.get_behaviour().slots[0].clone();
            if !first.has_stack() && first.can_insert(&slot_stack) {
                let mut one = slot_stack.clone();
                one.set_count(1);
                slot_stack.decrement(1);
                first.set_stack(one);
            } else {
                return ItemStack::EMPTY.clone();
            }
        }

        if slot_stack.is_empty() {
            slot.set_stack(ItemStack::EMPTY.clone());
        } else {
            slot.set_stack(slot_stack.clone());
        }
        if slot_stack.item_count == stack_left.item_count {
            return ItemStack::EMPTY.clone();
        }
        slot.on_take_item(player, &slot_stack);
        self.update_enchantments(player);
        stack_left
    }

    fn on_slot_click(
        &mut self,
        slot_index: i32,
        button: i32,
        action_type: pumpkin_protocol::java::server::play::SlotActionType,
        player: &dyn InventoryPlayer,
    ) {
        self.internal_on_slot_click(slot_index, button, action_type, player);
        // vanilla recomputes through `slotsChanged` whenever the enchant container is written (`Slot.setChanged`:
        // drags, swaps, quick moves, empty pickups too) and only then; the offers are a pure function of item,
        // seed and shelves
        if self.dirty.swap(false, Ordering::Relaxed) {
            self.update_enchantments(player);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lapis_slot_only_accepts_lapis_lazuli() {
        assert!(is_lapis(&ItemStack::new(1, &Item::LAPIS_LAZULI)));
        assert!(!is_lapis(&ItemStack::new(1, &Item::DIRT)));
    }
}
