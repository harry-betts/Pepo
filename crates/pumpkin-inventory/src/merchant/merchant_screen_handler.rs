use std::{
    any::Any,
    sync::{
        Arc, Mutex,
        atomic::{AtomicI32, AtomicU8, Ordering},
    },
};

use crate::inventory::Inventory;
use pumpkin_data::{
    item::Item,
    item_stack::ItemStack,
    screen::WindowType,
    statistic::{CustomStatistic, StatisticCategory},
};
use pumpkin_protocol::java::client::play::MerchantOffer;

use crate::{
    player::player_inventory::PlayerInventory,
    screen_handler::{InventoryPlayer, ScreenHandler, ScreenHandlerBehaviour, offer_or_drop_stack},
    slot::Slot,
};

type MerchantValidityCheck = Box<dyn Fn(&dyn InventoryPlayer) -> bool + Send + Sync>;
/// Called after a trade; `Some(offers)` replaces the menu's offers (a villager that levelled up inside the trade).
type TradeHook = Arc<dyn Fn(usize) -> Option<Vec<MerchantOffer>> + Send + Sync>;
type TradeUpdatedHook = Arc<dyn Fn(bool) + Send + Sync>;

const PAYMENT_SLOTS: usize = 2;
const RESULT_SLOT: usize = 2;
const INV_SLOT_START: i32 = 3;
const INV_SLOT_END: i32 = 39;
const USE_ROW_SLOT_START: i32 = 30;

/// `MerchantOffer.getModifiedCostCount` (java int arithmetic: wrapping, float product truncated by `Mth.floor`).
fn modified_cost_count(offer: &MerchantOffer) -> i32 {
    let cost = &offer.base_cost_a.0;
    let count = i32::from(cost.item_count);
    let demand = count.wrapping_mul(offer.demand) as f32 * offer.price_multiplier;
    let bonus = (demand.floor() as i32).max(0);
    count
        .wrapping_add(bonus)
        .wrapping_add(offer.special_price)
        .clamp(1, i32::from(cost.get_max_stack_size()))
}

/// `MerchantOffer.getCostA`.
#[must_use]
pub fn offer_cost_a(offer: &MerchantOffer) -> ItemStack {
    offer
        .base_cost_a
        .0
        .copy_with_count(modified_cost_count(offer) as u8)
}

/// `MerchantOffer.satisfiedBy`.
#[must_use]
pub fn offer_satisfied_by(offer: &MerchantOffer, a: &ItemStack, b: &ItemStack) -> bool {
    if !a.matches_item_cost(&offer.base_cost_a.0)
        || i32::from(a.item_count) < modified_cost_count(offer)
    {
        return false;
    }
    offer.cost_b.as_ref().map_or_else(
        || b.is_empty(),
        |cost_b| b.matches_item_cost(&cost_b.0) && b.item_count >= cost_b.0.item_count,
    )
}

/// `MerchantOffer.take`: shrinks both payments when they satisfy the offer.
fn offer_take(offer: &MerchantOffer, a: &mut ItemStack, b: &mut ItemStack) -> bool {
    if !offer_satisfied_by(offer, a, b) {
        return false;
    }
    a.decrement(offer_cost_a(offer).item_count);
    if let Some(cost_b) = &offer.cost_b
        && !cost_b.0.is_empty()
    {
        b.decrement(cost_b.0.item_count);
    }
    true
}

/// `MerchantOffers.getRecipeFor`.
fn recipe_for(offers: &[MerchantOffer], a: &ItemStack, b: &ItemStack, hint: i32) -> Option<usize> {
    if hint > 0 && (hint as usize) < offers.len() {
        return offer_satisfied_by(&offers[hint as usize], a, b).then_some(hint as usize);
    }
    offers.iter().position(|o| offer_satisfied_by(o, a, b))
}

fn normalized(stack: ItemStack) -> ItemStack {
    if stack.is_empty() {
        ItemStack::EMPTY.clone()
    } else {
        stack
    }
}

/// Shared state of a merchant menu: the `MerchantContainer` (two payment slots and the result slot) and everything its
/// slots need (`updateSellItem` runs whenever one of them changes, like vanilla `MerchantContainer.setChanged`).
struct MerchantCore {
    inventory: Arc<dyn Inventory>,
    offers: Mutex<Vec<MerchantOffer>>,
    selection_hint: AtomicI32,
    active_offer: Mutex<Option<usize>>,
    remove_count: AtomicI32,
    on_trade: Mutex<Option<TradeHook>>,
    on_trade_updated: Mutex<Option<TradeUpdatedHook>>,
}

impl MerchantCore {
    fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
        m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// `MerchantContainer.setItem`: limit the size, then recompute for the payment slots.
    fn set_item(&self, slot: usize, mut stack: ItemStack) {
        let max = self
            .inventory
            .get_max_count_per_stack()
            .min(stack.get_max_stack_size());
        if stack.item_count > max {
            stack.set_count(max);
        }
        self.inventory.set_stack(slot, normalized(stack));
        if slot < PAYMENT_SLOTS {
            self.update_sell_item();
        }
    }

    /// `MerchantContainer.updateSellItem`.
    fn update_sell_item(&self) {
        *Self::lock(&self.active_offer) = None;
        let first = self.inventory.get_stack(0);
        let second = self.inventory.get_stack(1);
        let (a, b) = if first.is_empty() {
            (second, ItemStack::EMPTY.clone())
        } else {
            (first, second)
        };
        if a.is_empty() {
            self.set_item(RESULT_SLOT, ItemStack::EMPTY.clone());
            return;
        }
        {
            let offers = Self::lock(&self.offers);
            if !offers.is_empty() {
                let hint = self.selection_hint.load(Ordering::Relaxed);
                let mut recipe = recipe_for(&offers, &a, &b, hint);
                if recipe.is_none_or(|i| offers[i].is_out_of_stock()) {
                    *Self::lock(&self.active_offer) = recipe;
                    recipe = recipe_for(&offers, &b, &a, hint);
                }
                match recipe {
                    Some(i) if !offers[i].is_out_of_stock() => {
                        *Self::lock(&self.active_offer) = Some(i);
                        let result = (*offers[i].output.0).clone();
                        drop(offers);
                        self.set_item(RESULT_SLOT, result);
                    }
                    _ => {
                        drop(offers);
                        self.set_item(RESULT_SLOT, ItemStack::EMPTY.clone());
                    }
                }
            }
        }
        let hook = Self::lock(&self.on_trade_updated).clone();
        if let Some(hook) = hook {
            hook(!self.inventory.get_stack(RESULT_SLOT).is_empty());
        }
    }

    /// `MerchantResultSlot.mayPickup`.
    fn may_pickup(&self) -> bool {
        let Some(i) = *Self::lock(&self.active_offer) else {
            return false;
        };
        let a = self.inventory.get_stack(0);
        let b = self.inventory.get_stack(1);
        let offers = Self::lock(&self.offers);
        offers
            .get(i)
            .is_some_and(|o| offer_satisfied_by(o, &a, &b) || offer_satisfied_by(o, &b, &a))
    }

    /// `MerchantResultSlot.checkTakeAchievements`: `ItemStack.onCraftedBy(player, removeCount)`.
    fn check_take_achievements(&self, player: &dyn InventoryPlayer, stack: &ItemStack) {
        // an emptied stack reports Items.AIR (vanilla ItemStack.getItem)
        let id = if stack.is_empty() {
            Item::AIR.id
        } else {
            stack.item.id
        };
        player.increment_stat(
            StatisticCategory::Crafted,
            id as i32,
            self.remove_count.swap(0, Ordering::Relaxed),
        );
    }

    /// The trade part of `MerchantResultSlot.onTake`: consume the payment, count the use, notify the merchant.
    fn complete_trade(&self, player: &dyn InventoryPlayer) -> bool {
        let Some(index) = *Self::lock(&self.active_offer) else {
            return false;
        };
        let offer = {
            let offers = Self::lock(&self.offers);
            let Some(offer) = offers.get(index) else {
                return false;
            };
            offer.clone()
        };
        let mut a = self.inventory.get_stack(0);
        let mut b = self.inventory.get_stack(1);
        if !(offer_take(&offer, &mut a, &mut b) || offer_take(&offer, &mut b, &mut a)) {
            return false;
        }
        // Merchant.notifyTrade (AbstractVillager: increaseUses, then the merchant specific reward)
        if let Some(o) = Self::lock(&self.offers).get_mut(index) {
            o.uses += 1;
        }
        let hook = Self::lock(&self.on_trade).clone();
        if let Some(hook) = hook
            && let Some(offers) = hook(index)
        {
            *Self::lock(&self.offers) = offers;
        }
        player.increment_stat(
            StatisticCategory::Custom,
            CustomStatistic::TradedWithVillager as i32,
            1,
        );
        // vanilla shrinks the container's own stacks in place, so both payments are already reduced when the
        // first setItem recomputes the sell item
        self.inventory.set_stack(0, normalized(a));
        self.inventory.set_stack(1, normalized(b));
        self.update_sell_item();
        true
    }
}

pub struct MerchantScreenHandler {
    pub inventory: Arc<dyn Inventory>,
    behaviour: ScreenHandlerBehaviour,
    core: Arc<MerchantCore>,
    pub on_close: Option<Box<dyn Fn() + Send + Sync>>,
    pub validity_check: Option<MerchantValidityCheck>,
}

impl MerchantScreenHandler {
    pub fn new(
        sync_id: u8,
        player_inventory: &Arc<PlayerInventory>,
        inventory: Arc<dyn Inventory>,
        offers: Vec<MerchantOffer>,
    ) -> Self {
        let mut behaviour = ScreenHandlerBehaviour::new(sync_id, Some(WindowType::Merchant));
        behaviour.container_slots = 3;
        // a fresh MerchantContainer per menu (the villager keeps one backing inventory across menus)
        inventory.set_stack(RESULT_SLOT, ItemStack::EMPTY.clone());
        let core = Arc::new(MerchantCore {
            inventory: inventory.clone(),
            offers: Mutex::new(offers),
            selection_hint: AtomicI32::new(0),
            active_offer: Mutex::new(None),
            remove_count: AtomicI32::new(0),
            on_trade: Mutex::new(None),
            on_trade_updated: Mutex::new(None),
        });
        let mut handler = Self {
            inventory,
            behaviour,
            core: core.clone(),
            on_close: None,
            validity_check: None,
        };

        handler.inventory.on_open();

        for i in 0..PAYMENT_SLOTS {
            handler.add_slot(Arc::new(MerchantPaymentSlot::new(core.clone(), i)));
        }
        handler.add_slot(Arc::new(MerchantResultSlot::new(core)));

        let player_inventory: Arc<dyn Inventory> = player_inventory.clone();
        handler.add_player_slots(&player_inventory);

        handler
    }

    /// Hook called after a trade was taken (`Merchant.notifyTrade`, the offer's use is already counted).
    pub fn set_on_trade(
        &self,
        hook: impl Fn(usize) -> Option<Vec<MerchantOffer>> + Send + Sync + 'static,
    ) {
        *MerchantCore::lock(&self.core.on_trade) = Some(Arc::new(hook));
    }

    /// Hook called whenever the sell item was recomputed with a payment present (`Merchant.notifyTradeUpdated`).
    pub fn set_on_trade_updated(&self, hook: impl Fn(bool) + Send + Sync + 'static) {
        *MerchantCore::lock(&self.core.on_trade_updated) = Some(Arc::new(hook));
    }

    /// Snapshot of the offers (with the uses counted by this menu).
    #[must_use]
    pub fn offers(&self) -> Vec<MerchantOffer> {
        MerchantCore::lock(&self.core.offers).clone()
    }

    #[must_use]
    pub fn offer_count(&self) -> usize {
        MerchantCore::lock(&self.core.offers).len()
    }

    /// `MerchantMenu.setOffers`.
    pub fn set_offers(&self, offers: Vec<MerchantOffer>) {
        *MerchantCore::lock(&self.core.offers) = offers;
        self.core.update_sell_item();
    }

    /// `MerchantMenu.setSelectionHint`.
    pub fn set_selection_hint(&self, index: i32) {
        self.core.selection_hint.store(index, Ordering::Relaxed);
        self.core.update_sell_item();
    }

    /// The select trade packet: `setSelectionHint` then `tryMoveItems`.
    pub fn set_selected_offer(&mut self, index: usize) {
        let index = i32::try_from(index).unwrap_or(i32::MAX);
        self.select_trade(index);
        self.send_content_updates();
    }

    pub fn select_trade(&mut self, index: i32) {
        self.set_selection_hint(index);
        self.try_move_items(index);
    }

    /// `MerchantMenu.tryMoveItems`.
    pub fn try_move_items(&mut self, index: i32) {
        let (cost_a, cost_b) = {
            let offers = MerchantCore::lock(&self.core.offers);
            if index < 0 || offers.len() <= index as usize {
                return;
            }
            let offer = &offers[index as usize];
            (
                offer.base_cost_a.0.as_ref().clone(),
                offer.cost_b.as_ref().map(|cost| cost.0.as_ref().clone()),
            )
        };

        for slot in 0..PAYMENT_SLOTS {
            let mut stack = self.inventory.get_stack(slot);
            if !stack.is_empty() {
                if !self.insert_item(&mut stack, INV_SLOT_START, INV_SLOT_END, true) {
                    return;
                }
                self.core.set_item(slot, stack);
            }
        }

        if self.inventory.get_stack(0).is_empty() && self.inventory.get_stack(1).is_empty() {
            self.move_from_inventory_to_payment_slot(0, &cost_a);
            if let Some(cost_b) = cost_b {
                self.move_from_inventory_to_payment_slot(1, &cost_b);
            }
        }
    }

    /// `MerchantMenu.moveFromInventoryToPaymentSlot`.
    fn move_from_inventory_to_payment_slot(&self, payment_slot: usize, cost: &ItemStack) {
        for slot in &self.get_behaviour().slots[INV_SLOT_START as usize..INV_SLOT_END as usize] {
            let mut source = slot.get_stack();
            if source.is_empty() || !source.matches_item_cost(cost) {
                continue;
            }
            let payment = self.inventory.get_stack(payment_slot);
            if !(payment.is_empty()
                || source.are_items_and_components_equal(&payment)
                    && payment.are_items_and_components_equal(&source))
            {
                continue;
            }
            let max = i32::from(source.get_max_stack_size());
            let to_move = (max - i32::from(payment.item_count)).min(i32::from(source.item_count));
            let moved = source.copy_with_count((i32::from(payment.item_count) + to_move) as u8);
            source.decrement(to_move as u8);
            slot.set_stack(normalized(source));
            self.core.set_item(payment_slot, moved.clone());
            if i32::from(moved.item_count) >= max {
                break;
            }
        }
    }

    pub fn update_result_slot(&mut self) {
        self.core.update_sell_item();
    }

    /// Completes a trade selected through Bedrock's item-stack request protocol.
    ///
    /// Bedrock moves the result directly between named containers instead of
    /// sending Java's slot-click action, so the caller has already validated
    /// that the result can be inserted into its destination.
    pub fn complete_bedrock_trade(&mut self, player: &dyn InventoryPlayer) -> bool {
        if !self.core.complete_trade(player) {
            return false;
        }
        self.send_content_updates();
        true
    }
}

impl ScreenHandler for MerchantScreenHandler {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }

    fn can_use(&self, player: &dyn InventoryPlayer) -> bool {
        self.validity_check
            .as_ref()
            .is_none_or(|check| check(player))
    }

    fn get_behaviour(&self) -> &ScreenHandlerBehaviour {
        &self.behaviour
    }

    fn get_behaviour_mut(&mut self) -> &mut ScreenHandlerBehaviour {
        &mut self.behaviour
    }

    /// `MerchantMenu.canTakeItemForPickAll`: a double click never collects anything.
    fn can_take_item_for_pick_all(&self, _stack: &ItemStack, _slot_index: usize) -> bool {
        false
    }

    /// `MerchantMenu.removed`: the cursor first, then both payments back to the player (no recompute).
    fn on_closed(&mut self, player: &dyn InventoryPlayer) {
        self.default_on_closed(player);
        if let Some(on_close) = &self.on_close {
            on_close();
        }
        self.inventory.on_close();
        for i in 0..PAYMENT_SLOTS {
            let stack = self.inventory.remove_stack(i);
            if !stack.is_empty() {
                offer_or_drop_stack(player, stack);
            }
        }
    }

    /// `MerchantMenu.quickMoveStack`.
    fn quick_move(&mut self, player: &dyn InventoryPlayer, slot_index: i32) -> ItemStack {
        let slot = self.get_behaviour().slots[slot_index as usize].clone();
        let mut stack = slot.get_cloned_stack();
        if stack.is_empty() {
            return ItemStack::EMPTY.clone();
        }
        let original = stack.clone();

        if slot_index == RESULT_SLOT as i32 {
            if !self.insert_item(&mut stack, INV_SLOT_START, INV_SLOT_END, true) {
                return ItemStack::EMPTY.clone();
            }
            // Slot.onQuickCraft(picked, original)
            let removed = i32::from(original.item_count) - i32::from(stack.item_count);
            if removed > 0 {
                self.core.remove_count.fetch_add(removed, Ordering::Relaxed);
            }
            self.core.check_take_achievements(player, &original);
            // (MerchantMenu.playTradeSound: a sound, not compared)
        } else if slot_index < INV_SLOT_START {
            if !self.insert_item(&mut stack, INV_SLOT_START, INV_SLOT_END, false) {
                return ItemStack::EMPTY.clone();
            }
        } else if slot_index < USE_ROW_SLOT_START {
            if !self.insert_item(&mut stack, USE_ROW_SLOT_START, INV_SLOT_END, false) {
                return ItemStack::EMPTY.clone();
            }
        } else if slot_index < INV_SLOT_END
            && !self.insert_item(&mut stack, INV_SLOT_START, USE_ROW_SLOT_START, false)
        {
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

    fn on_slot_click(
        &mut self,
        slot_index: i32,
        button: i32,
        action_type: pumpkin_protocol::java::server::play::SlotActionType,
        player: &dyn InventoryPlayer,
    ) {
        self.internal_on_slot_click(slot_index, button, action_type, player);
        self.send_content_updates();
    }
}

/// A payment slot: every change recomputes the sell item (`MerchantContainer.setChanged`/`removeItem`).
struct MerchantPaymentSlot {
    core: Arc<MerchantCore>,
    index: usize,
    id: AtomicU8,
}

impl MerchantPaymentSlot {
    const fn new(core: Arc<MerchantCore>, index: usize) -> Self {
        Self {
            core,
            index,
            id: AtomicU8::new(0),
        }
    }
}

impl Slot for MerchantPaymentSlot {
    fn get_inventory(&self) -> Arc<dyn Inventory> {
        self.core.inventory.clone()
    }

    fn get_index(&self) -> usize {
        self.index
    }

    fn set_id(&self, id: usize) {
        self.id.store(id as u8, Ordering::Relaxed);
    }

    fn set_stack_no_callbacks(&self, stack: ItemStack) {
        self.core.set_item(self.index, stack);
    }

    fn take_stack(&self, amount: u8) -> ItemStack {
        let removed = self
            .core
            .inventory
            .remove_stack_specific(self.index, amount);
        if !removed.is_empty() {
            self.core.update_sell_item();
        }
        removed
    }

    fn mark_dirty(&self) {
        self.core.update_sell_item();
    }
}

struct MerchantResultSlot {
    core: Arc<MerchantCore>,
    id: AtomicU8,
}

impl MerchantResultSlot {
    const fn new(core: Arc<MerchantCore>) -> Self {
        Self {
            core,
            id: AtomicU8::new(0),
        }
    }
}

impl Slot for MerchantResultSlot {
    fn get_inventory(&self) -> Arc<dyn Inventory> {
        self.core.inventory.clone()
    }

    fn get_index(&self) -> usize {
        RESULT_SLOT
    }

    fn set_id(&self, id: usize) {
        self.id.store(id as u8, Ordering::Relaxed);
    }

    /// `MerchantResultSlot.remove`: counts the requested amount, `MerchantContainer.removeItem(2, _)` hands out everything.
    fn take_stack(&self, amount: u8) -> ItemStack {
        let stack = self.core.inventory.get_stack(RESULT_SLOT);
        if !stack.is_empty() {
            self.core
                .remove_count
                .fetch_add(i32::from(amount.min(stack.item_count)), Ordering::Relaxed);
        }
        self.core.inventory.remove_stack(RESULT_SLOT)
    }

    fn on_take_item(&self, player: &dyn InventoryPlayer, stack: &ItemStack) {
        self.core.check_take_achievements(player, stack);
        self.core.complete_trade(player);
    }

    fn can_take_items(&self, _player: &dyn InventoryPlayer) -> bool {
        self.core.may_pickup()
    }

    fn can_insert(&self, _stack: &ItemStack) -> bool {
        false
    }

    fn mark_dirty(&self) {
        self.core.update_sell_item();
    }
}

#[cfg(test)]
mod tests {
    use std::{
        borrow::Cow,
        sync::atomic::{AtomicI32, AtomicUsize, Ordering},
    };

    use crate::inventory::SimpleInventory;
    use pumpkin_data::{data_component_impl::EquipmentSlot, item::Item};
    use pumpkin_protocol::{
        codec::item_stack_seralizer::ItemStackSerializer,
        java::{
            client::play::{
                CSetContainerContent, CSetContainerProperty, CSetContainerSlot, CSetCursorItem,
                CSetPlayerInventory, CSetSelectedSlot,
            },
            server::play::SlotActionType,
        },
    };
    use std::sync::Mutex;

    use crate::{entity_equipment::EntityEquipment, screen_handler::InventoryPlayer};

    use super::*;

    fn single_cost_offer(
        cost: &'static Item,
        cost_count: u8,
        output: &'static Item,
        max_uses: i32,
    ) -> pumpkin_protocol::java::client::play::MerchantOffer {
        pumpkin_protocol::java::client::play::MerchantOffer {
            base_cost_a: ItemStackSerializer(Cow::Owned(ItemStack::new(cost_count, cost))),
            output: ItemStackSerializer(Cow::Owned(ItemStack::new(1, output))),
            cost_b: None,
            reward_exp: true,
            uses: 0,
            max_uses,
            xp: 2,
            special_price: 0,
            price_multiplier: 0.05,
            demand: 0,
        }
    }

    fn bookshelf_offer() -> pumpkin_protocol::java::client::play::MerchantOffer {
        single_cost_offer(&Item::EMERALD, 9, &Item::BOOKSHELF, 12)
    }

    struct TestPlayer {
        inventory: Arc<PlayerInventory>,
        experience: AtomicI32,
        traded: AtomicI32,
    }

    impl TestPlayer {
        fn new(inventory: Arc<PlayerInventory>) -> Self {
            Self {
                inventory,
                experience: AtomicI32::new(0),
                traded: AtomicI32::new(0),
            }
        }
    }

    impl InventoryPlayer for TestPlayer {
        fn as_any(&self) -> &dyn Any {
            self
        }

        fn drop_item(&self, _item: ItemStack, _retain_ownership: bool) {}

        fn get_inventory(&self) -> Arc<PlayerInventory> {
            self.inventory.clone()
        }

        fn has_infinite_materials(&self) -> bool {
            false
        }

        fn is_creative(&self) -> bool {
            false
        }

        fn experience_level(&self) -> i32 {
            0
        }

        fn add_experience_levels(&self, _levels: i32) {}

        fn enchantment_seed(&self) -> i32 {
            0
        }

        fn set_enchantment_seed(&self, _seed: i32) {}

        fn enqueue_inventory_packet(
            &self,
            _packet: &CSetContainerContent,
            _window_type: Option<WindowType>,
        ) {
        }

        fn enqueue_slot_packet(
            &self,
            _packet: &CSetContainerSlot,
            _window_type: Option<WindowType>,
            _total_slots: usize,
        ) {
        }

        fn enqueue_cursor_packet(&self, _packet: &CSetCursorItem) {}

        fn enqueue_property_packet(
            &self,
            _packet: &CSetContainerProperty,
            _window_type: Option<WindowType>,
        ) {
        }

        fn enqueue_slot_set_packet(&self, _packet: &CSetPlayerInventory) {}

        fn enqueue_set_held_item_packet(&self, _packet: &CSetSelectedSlot) {}

        fn enqueue_equipment_change(&self, _slot: &EquipmentSlot, _stack: &ItemStack) {}

        fn award_experience(&self, amount: i32) {
            self.experience.fetch_add(amount, Ordering::Relaxed);
        }

        fn increment_stat(&self, category: StatisticCategory, stat_id: i32, amount: i32) {
            if category == StatisticCategory::Custom
                && stat_id == CustomStatistic::TradedWithVillager as i32
            {
                self.traded.fetch_add(amount, Ordering::Relaxed);
            }
        }

        fn play_block_sound(&self, _sound: pumpkin_data::sound::Sound, _pitch: f32) {}
    }

    fn inventories() -> (Arc<PlayerInventory>, Arc<SimpleInventory>) {
        (
            Arc::new(PlayerInventory::new(
                Arc::new(Mutex::new(EntityEquipment::new())),
                Arc::new(rustc_hash::FxHashMap::default()),
            )),
            Arc::new(SimpleInventory::new(3)),
        )
    }

    #[test]
    fn numeric_hotbar_key_swaps_occupied_stacks() {
        let (player_inventory, merchant_inventory) = inventories();
        player_inventory.set_stack(0, ItemStack::new(1, &Item::WOODEN_PICKAXE));
        player_inventory.set_stack(1, ItemStack::new(1, &Item::WOODEN_SWORD));
        let player = TestPlayer::new(player_inventory.clone());
        let mut handler =
            MerchantScreenHandler::new(1, &player_inventory, merchant_inventory, Vec::new());

        // Merchant screen slots 30-38 map to hotbar slots 0-8. First move the
        // sword from hotbar slot 1 to the empty hotbar slot 2.
        handler.on_slot_click(31, 2, SlotActionType::Swap, &player);
        assert!(player_inventory.get_stack(1).is_empty());
        assert_eq!(player_inventory.get_stack(2).item.id, Item::WOODEN_SWORD.id);

        // Then reproduce #3059 by swapping that sword with the occupied slot 0.
        handler.on_slot_click(32, 0, SlotActionType::Swap, &player);
        assert_eq!(player_inventory.get_stack(0).item.id, Item::WOODEN_SWORD.id);
        assert_eq!(
            player_inventory.get_stack(2).item.id,
            Item::WOODEN_PICKAXE.id
        );
    }

    #[test]
    fn selecting_bookshelf_trade_moves_payment_and_creates_result() {
        let (player_inventory, merchant_inventory) = inventories();
        player_inventory.set_stack(0, ItemStack::new(12, &Item::EMERALD));
        let mut handler = MerchantScreenHandler::new(
            1,
            &player_inventory,
            merchant_inventory.clone(),
            vec![bookshelf_offer()],
        );

        handler.set_selected_offer(0);

        let payment = merchant_inventory.get_stack(0);
        assert_eq!(payment.item_count, 12);
        let result = merchant_inventory.get_stack(2);
        assert_eq!(result.item.id, Item::BOOKSHELF.id);
        assert!(player_inventory.get_stack(0).is_empty());
    }

    #[test]
    fn taking_result_commits_payment_after_delivery() {
        let (player_inventory, merchant_inventory) = inventories();
        merchant_inventory.set_stack(0, ItemStack::new(12, &Item::EMERALD));
        let player = TestPlayer::new(player_inventory.clone());
        let mut handler = MerchantScreenHandler::new(
            1,
            &player_inventory,
            merchant_inventory.clone(),
            vec![bookshelf_offer()],
        );
        let trade_count = Arc::new(AtomicUsize::new(0));
        handler.set_on_trade({
            let trade_count = trade_count.clone();
            move |_| {
                trade_count.fetch_add(1, Ordering::Relaxed);
                None
            }
        });
        handler.update_result_slot();

        handler.on_slot_click(2, 0, SlotActionType::Pickup, &player);

        assert_eq!(handler.offers()[0].uses, 1);
        assert_eq!(merchant_inventory.get_stack(0).item_count, 3);
        assert_eq!(
            handler
                .get_behaviour()
                .cursor_stack
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .item
                .id,
            Item::BOOKSHELF.id
        );
        assert_eq!(player.traded.load(Ordering::Relaxed), 1);
        assert_eq!(trade_count.load(Ordering::Relaxed), 1);
        assert_eq!(player.experience.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn bedrock_result_request_commits_the_trade() {
        let (player_inventory, merchant_inventory) = inventories();
        merchant_inventory.set_stack(0, ItemStack::new(12, &Item::EMERALD));
        let player = TestPlayer::new(player_inventory.clone());
        let mut handler = MerchantScreenHandler::new(
            1,
            &player_inventory,
            merchant_inventory.clone(),
            vec![bookshelf_offer()],
        );
        let trade_count = Arc::new(AtomicUsize::new(0));
        handler.set_on_trade({
            let trade_count = trade_count.clone();
            move |_| {
                trade_count.fetch_add(1, Ordering::Relaxed);
                None
            }
        });
        handler.update_result_slot();

        assert!(handler.complete_bedrock_trade(&player));

        assert_eq!(handler.offers()[0].uses, 1);
        assert_eq!(merchant_inventory.get_stack(0).item_count, 3);
        assert_eq!(player.traded.load(Ordering::Relaxed), 1);
        assert_eq!(trade_count.load(Ordering::Relaxed), 1);
        assert!(merchant_inventory.get_stack(2).is_empty());
    }

    #[test]
    fn selection_hint_zero_resolves_matching_offer() {
        let (player_inventory, merchant_inventory) = inventories();
        merchant_inventory.set_stack(0, ItemStack::new(64, &Item::PAPER));
        let player = TestPlayer::new(player_inventory.clone());
        let mut handler = MerchantScreenHandler::new(
            1,
            &player_inventory,
            merchant_inventory.clone(),
            vec![
                bookshelf_offer(),
                single_cost_offer(&Item::PAPER, 24, &Item::EMERALD, 16),
            ],
        );
        let traded_offer = Arc::new(AtomicUsize::new(usize::MAX));
        handler.set_on_trade({
            let traded_offer = traded_offer.clone();
            move |offer_index| {
                traded_offer.store(offer_index, Ordering::Relaxed);
                None
            }
        });
        handler.update_result_slot();

        handler.on_slot_click(2, 0, SlotActionType::Pickup, &player);

        assert_eq!(handler.offers()[0].uses, 0);
        assert_eq!(handler.offers()[1].uses, 1);
        assert_eq!(traded_offer.load(Ordering::Relaxed), 1);
        assert_eq!(merchant_inventory.get_stack(0).item_count, 40);
        assert_eq!(
            handler
                .get_behaviour()
                .cursor_stack
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .item
                .id,
            Item::EMERALD.id
        );
    }

    #[test]
    fn invalid_payment_does_not_notify_the_merchant() {
        let (player_inventory, merchant_inventory) = inventories();
        merchant_inventory.set_stack(0, ItemStack::new(8, &Item::EMERALD));
        let player = TestPlayer::new(player_inventory.clone());
        let mut handler = MerchantScreenHandler::new(
            1,
            &player_inventory,
            merchant_inventory.clone(),
            vec![bookshelf_offer()],
        );
        let trade_count = Arc::new(AtomicUsize::new(0));
        handler.set_on_trade({
            let trade_count = trade_count.clone();
            move |_| {
                trade_count.fetch_add(1, Ordering::Relaxed);
                None
            }
        });

        handler.on_slot_click(2, 0, SlotActionType::Pickup, &player);

        assert_eq!(handler.offers()[0].uses, 0);
        assert_eq!(trade_count.load(Ordering::Relaxed), 0);
        assert_eq!(player.traded.load(Ordering::Relaxed), 0);
        assert_eq!(merchant_inventory.get_stack(0).item_count, 8);
        assert!(
            handler
                .get_behaviour()
                .cursor_stack
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .is_empty()
        );
    }

    #[test]
    fn full_inventory_does_not_commit_quick_moved_trade() {
        let (player_inventory, merchant_inventory) = inventories();
        player_inventory
            .main_inventory
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .fill_with(|| ItemStack::new(64, &Item::COBBLESTONE));
        merchant_inventory.set_stack(0, ItemStack::new(9, &Item::EMERALD));
        let player = TestPlayer::new(player_inventory.clone());
        let mut handler = MerchantScreenHandler::new(
            1,
            &player_inventory,
            merchant_inventory.clone(),
            vec![bookshelf_offer()],
        );
        handler.update_result_slot();

        handler.on_slot_click(2, 0, SlotActionType::QuickMove, &player);

        assert_eq!(handler.offers()[0].uses, 0);
        assert_eq!(merchant_inventory.get_stack(0).item_count, 9);
        assert_eq!(merchant_inventory.get_stack(2).item.id, Item::BOOKSHELF.id);
        assert_eq!(player.traded.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn quick_move_repeats_while_payment_and_stock_remain() {
        let (player_inventory, merchant_inventory) = inventories();
        merchant_inventory.set_stack(0, ItemStack::new(64, &Item::EMERALD));
        let player = TestPlayer::new(player_inventory.clone());
        let mut handler = MerchantScreenHandler::new(
            1,
            &player_inventory,
            merchant_inventory.clone(),
            vec![bookshelf_offer()],
        );
        handler.update_result_slot();

        handler.on_slot_click(2, 0, SlotActionType::QuickMove, &player);

        assert_eq!(handler.offers()[0].uses, 7);
        assert_eq!(player.traded.load(Ordering::Relaxed), 7);
        assert_eq!(merchant_inventory.get_stack(0).item_count, 1);
        assert_eq!(player_inventory.get_stack(8).item_count, 7);
    }

    #[test]
    fn swapped_payment_slots_are_accepted_and_consumed() {
        let (player_inventory, merchant_inventory) = inventories();
        let mut offer = bookshelf_offer();
        offer.base_cost_a = ItemStackSerializer(Cow::Owned(ItemStack::new(5, &Item::EMERALD)));
        offer.cost_b = Some(ItemStackSerializer(Cow::Owned(ItemStack::new(
            1,
            &Item::BOOK,
        ))));
        merchant_inventory.set_stack(0, ItemStack::new(1, &Item::BOOK));
        merchant_inventory.set_stack(1, ItemStack::new(5, &Item::EMERALD));
        let player = TestPlayer::new(player_inventory.clone());
        let mut handler = MerchantScreenHandler::new(
            1,
            &player_inventory,
            merchant_inventory.clone(),
            vec![offer],
        );
        handler.update_result_slot();

        handler.on_slot_click(2, 0, SlotActionType::Pickup, &player);

        assert_eq!(handler.offers()[0].uses, 1);
        assert!(merchant_inventory.get_stack(0).is_empty());
        assert!(merchant_inventory.get_stack(1).is_empty());
    }
}
