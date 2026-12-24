use std::any::Any;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicI32, AtomicI64, AtomicU8, Ordering};

use crate::crafting::recipe_provider::{
    RecipeProvider, compare_recipe_ids, effective_dynamic_recipes, split_recipe_id,
};
use crate::inventory::Inventory;
use crate::inventory::SimpleInventory;
use crate::player::player_inventory::PlayerInventory;
use crate::screen_handler::{
    InventoryPlayer, PropertySyncListener, ScreenHandler, ScreenHandlerBehaviour, ScreenProperty,
};
use crate::slot::{NormalSlot, Slot};
use crate::window_property::PropertyDelegate;

use pumpkin_data::item::Item;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::recipes::RECIPES_STONECUTTING;
use pumpkin_data::screen::WindowType;
use pumpkin_data::sound::Sound;
use pumpkin_data::statistic::StatisticCategory;
use pumpkin_protocol::codec::recipe::DynamicRecipe;
use pumpkin_protocol::java::server::play::SlotActionType;

pub struct StonecutterRecipeChoice {
    pub recipe_id: String,
    pub result_id: String,
    pub count: u8,
    /// Component patch of the result template (data pack recipes).
    pub patch: pumpkin_protocol::codec::recipe::StaticComponents,
}

/// State shared between the menu and its result slot (`StonecutterMenu` fields `selectedRecipeIndex`,
/// `recipesForInput`, `input`, `lastSoundTime`, plus the two containers).
pub struct StonecutterCore {
    pub input_inventory: Arc<SimpleInventory>,
    pub output_inventory: Arc<SimpleInventory>,
    /// `selectedRecipeIndex` (a vanilla `DataSlot`, starts at 0, -1 means none).
    pub selected: AtomicI32,
    last_input: Mutex<ItemStack>,
    visible: Mutex<Vec<StonecutterRecipeChoice>>,
    last_sound_time: AtomicI64,
    recipe_provider: Option<Arc<dyn RecipeProvider>>,
}

impl StonecutterCore {
    /// The offered recipes for an input item in vanilla registry order (identifier path, then
    /// namespace), with data pack recipes merged by identifier and replacing built-ins of the same id.
    fn available_recipes(&self, input: &ItemStack) -> Vec<StonecutterRecipeChoice> {
        let item = input.item;
        let dynamic = self
            .recipe_provider
            .as_ref()
            .map(|p| p.get_dynamic_recipes())
            .unwrap_or_default();
        if dynamic.is_empty() {
            return RECIPES_STONECUTTING
                .iter()
                .filter(|r| r.ingredient.match_item(item))
                .map(|r| StonecutterRecipeChoice {
                    recipe_id: format!("minecraft:{}", r.id),
                        result_id: r.result.id.to_string(),
                    count: r.result.count,
                    patch: pumpkin_protocol::codec::recipe::StaticComponents(r.result.components),
                })
                .collect();
        }
        let (effective, overridden) = effective_dynamic_recipes(&dynamic);
        let mut entries: Vec<((&str, &str), StonecutterRecipeChoice)> = Vec::new();
        for r in RECIPES_STONECUTTING {
            if !overridden.contains(r.id) && r.ingredient.match_item(item) {
                entries.push((
                    ("minecraft", r.id),
                    StonecutterRecipeChoice {
                        recipe_id: format!("minecraft:{}", r.id),
                        result_id: r.result.id.to_string(),
                        count: r.result.count,
                        patch: pumpkin_protocol::codec::recipe::StaticComponents(
                            r.result.components,
                        ),
                    },
                ));
            }
        }
        for d in effective {
            if let DynamicRecipe::Stonecutting(r) = d
                && r.ingredient.match_item(item)
            {
                entries.push((
                    split_recipe_id(&r.recipe_id),
                    StonecutterRecipeChoice {
                        recipe_id: r.recipe_id.clone(),
                        result_id: r.result.item_id.clone(),
                        count: r.result.count,
                        patch: r.result.patch,
                    },
                ));
            }
        }
        entries.sort_by(|a, b| compare_recipe_ids(a.0, b.0));
        entries.into_iter().map(|e| e.1).collect()
    }

    /// `acceptsInput`: any stonecutting recipe takes this item.
    fn accepts_input(&self, input: &ItemStack) -> bool {
        !self.available_recipes(input).is_empty()
    }

    fn is_valid_recipe_index(&self, index: i32) -> bool {
        index >= 0
            && (index as usize)
                < self
                    .visible
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .len()
    }

    /// `slotsChanged`: a different input item rebuilds the offered list and clears the selection and result.
    pub fn slots_changed(&self) {
        let mut input = self.input_inventory.get_stack(0);
        if input.is_empty() {
            input = ItemStack::EMPTY.clone();
        }
        let mut last = self
            .last_input
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if input.item.id != last.item.id {
            *last = input.clone();
            drop(last);
            self.setup_recipe_list(&input);
        }
    }

    fn setup_recipe_list(&self, input: &ItemStack) {
        self.selected.store(-1, Ordering::Relaxed);
        self.output_inventory.set_stack(0, ItemStack::EMPTY.clone());
        *self
            .visible
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = if input.is_empty() {
            Vec::new()
        } else {
            self.available_recipes(input)
        };
    }

    /// `setupResultSlot`.
    pub fn setup_result_slot(&self, index: i32) {
        let result = {
            let visible = self
                .visible
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if index >= 0 && (index as usize) < visible.len() {
                let recipe = &visible[index as usize];
                let id = recipe
                    .result_id
                    .strip_prefix("minecraft:")
                    .unwrap_or(&recipe.result_id);
                Item::from_registry_key(id).map(|item| {
                    let mut stack = ItemStack::new(recipe.count, item);
                    for (component, value) in recipe.patch.0 {
                        stack.apply_static_component(*component, *value);
                    }
                    stack
                })
            } else {
                None
            }
        };
        self.output_inventory
            .set_stack(0, result.unwrap_or_else(|| ItemStack::EMPTY.clone()));
    }

    /// `clickMenuButton`.
    pub fn click_menu_button(&self, id: i32) -> bool {
        if id == self.selected.load(Ordering::Relaxed) {
            return false;
        }
        if self.is_valid_recipe_index(id) {
            self.selected.store(id, Ordering::Relaxed);
            self.setup_result_slot(id);
        }
        true
    }

    /// Result slot `onTake`: consumes exactly one input item, rebuilds the result, plays the take sound once per tick.
    fn on_take(&self, player: &dyn InventoryPlayer, stack: &ItemStack) {
        // an emptied stack reports Items.AIR (vanilla ItemStack.getItem)
        let crafted_id = if stack.is_empty() {
            Item::AIR.id
        } else {
            stack.item.id
        };
        player.increment_stat(
            StatisticCategory::Crafted,
            crafted_id as i32,
            stack.item_count as i32,
        );
        let recipe_id = usize::try_from(self.selected.load(Ordering::Relaxed))
            .ok()
            .and_then(|i| {
                self.visible
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .get(i)
                    .map(|choice| choice.recipe_id.clone())
            });
        let ingredients = [self.input_inventory.get_stack(0)];
        player.on_recipe_crafted(stack, recipe_id.as_deref(), &ingredients);
        let removed = self.input_inventory.remove_stack_specific(0, 1);
        self.slots_changed();
        if !removed.is_empty() {
            self.setup_result_slot(self.selected.load(Ordering::Relaxed));
        }
        let now = player.game_time();
        if now != self.last_sound_time.load(Ordering::Relaxed) {
            player.play_block_sound(Sound::UiStonecutterTakeResult, 1.0);
            self.last_sound_time.store(now, Ordering::Relaxed);
        }
    }
}

/// The `selectedRecipeIndex` data slot.
struct StonecutterSelectedDelegate(Arc<StonecutterCore>);

impl PropertyDelegate for StonecutterSelectedDelegate {
    fn get_property(&self, index: i32) -> i32 {
        if index == 0 {
            self.0.selected.load(Ordering::Relaxed)
        } else {
            0
        }
    }

    fn set_property(&self, index: i32, value: i32) {
        if index == 0 {
            self.0.selected.store(value, Ordering::Relaxed);
        }
    }

    fn get_properties_size(&self) -> i32 {
        1
    }
}

pub struct StonecutterScreenHandler {
    behaviour: ScreenHandlerBehaviour,
    pub input_inventory: Arc<SimpleInventory>,
    pub output_inventory: Arc<SimpleInventory>,
    pub core: Arc<StonecutterCore>,
    pub recipe_provider: Option<Arc<dyn RecipeProvider>>,
}

impl StonecutterScreenHandler {
    pub fn new(
        sync_id: u8,
        player_inventory: &Arc<PlayerInventory>,
        recipe_provider: Option<Arc<dyn RecipeProvider>>,
    ) -> Self {
        let behaviour = ScreenHandlerBehaviour::new(sync_id, Some(WindowType::Stonecutter));
        let input_inventory = Arc::new(SimpleInventory::new(1));
        let output_inventory = Arc::new(SimpleInventory::new(1));
        let core = Arc::new(StonecutterCore {
            input_inventory: input_inventory.clone(),
            output_inventory: output_inventory.clone(),
            selected: AtomicI32::new(0),
            last_input: Mutex::new(ItemStack::EMPTY.clone()),
            visible: Mutex::new(Vec::new()),
            last_sound_time: AtomicI64::new(0),
            recipe_provider: recipe_provider.clone(),
        });

        let mut handler = Self {
            behaviour,
            input_inventory: input_inventory.clone(),
            output_inventory: output_inventory.clone(),
            core: core.clone(),
            recipe_provider,
        };

        handler.add_property(ScreenProperty::new(
            Arc::new(StonecutterSelectedDelegate(core.clone())),
            0,
        ));
        handler.add_listener(Arc::new(PropertySyncListener));
        handler.add_slot(Arc::new(NormalSlot::new(
            input_inventory as Arc<dyn Inventory>,
            0,
        )));
        handler.add_slot(Arc::new(StonecutterOutputSlot::new(
            output_inventory as Arc<dyn Inventory>,
            core,
            0,
        )));

        let player_inventory: Arc<dyn Inventory> = player_inventory.clone();

        handler.add_player_slots(&player_inventory);

        handler
    }

    /// Re-creates the result for the current selection (Bedrock request code).
    pub fn update_output(&self) {
        self.core.slots_changed();
        self.core
            .setup_result_slot(self.core.selected.load(Ordering::Relaxed));
    }

    /// Selects a recipe by index; `u8::MAX` clears the selection (Bedrock request code).
    pub fn set_selected_recipe(&self, index: u8) {
        self.core.slots_changed();
        if index == u8::MAX {
            self.core.selected.store(-1, Ordering::Relaxed);
            self.core.setup_result_slot(-1);
        } else {
            self.core.click_menu_button(i32::from(index));
        }
    }

    /// `getSelectedRecipeIndex`.
    #[must_use]
    pub fn selected_recipe_index(&self) -> i32 {
        self.core.selected.load(Ordering::Relaxed)
    }

    /// Offered `(result id, count)` pairs of the current input (`getVisibleRecipes`).
    #[must_use]
    pub fn visible_recipes(&self) -> Vec<(String, u8)> {
        self.core
            .visible
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .map(|r| (r.result_id.clone(), r.count))
            .collect()
    }

    #[must_use]
    pub fn get_available_recipes(&self, input: &ItemStack) -> Vec<StonecutterRecipeChoice> {
        self.core.available_recipes(input)
    }
}

impl ScreenHandler for StonecutterScreenHandler {
    fn get_behaviour(&self) -> &ScreenHandlerBehaviour {
        &self.behaviour
    }

    fn get_behaviour_mut(&mut self) -> &mut ScreenHandlerBehaviour {
        &mut self.behaviour
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }

    fn on_slots_changed(&mut self) {
        self.core.slots_changed();
    }

    fn on_button_click(&mut self, _player: &dyn InventoryPlayer, button_id: i32) -> bool {
        self.core.click_menu_button(button_id)
    }

    fn on_slot_click(
        &mut self,
        slot_index: i32,
        button: i32,
        action_type: SlotActionType,
        player: &dyn InventoryPlayer,
    ) {
        self.internal_on_slot_click(slot_index, button, action_type, player);
        self.core.slots_changed();
    }

    fn can_take_item_for_pick_all(&self, _stack: &ItemStack, slot_index: usize) -> bool {
        slot_index != 1
    }

    /// `StonecutterMenu.quickMoveStack`.
    fn quick_move(&mut self, player: &dyn InventoryPlayer, slot_index: i32) -> ItemStack {
        let Some(slot) = self.get_behaviour().slots.get(slot_index as usize).cloned() else {
            return ItemStack::EMPTY.clone();
        };
        if !slot.has_stack() {
            return ItemStack::EMPTY.clone();
        }
        let mut stack = slot.get_cloned_stack();
        let ret = stack.clone();
        if slot_index == 1 {
            if !self.insert_item(&mut stack, 2, 38, true) {
                return ItemStack::EMPTY.clone();
            }
            slot.on_quick_move_crafted(stack.clone(), ret.clone());
        } else if slot_index == 0 {
            if !self.insert_item(&mut stack, 2, 38, false) {
                return ItemStack::EMPTY.clone();
            }
        } else if self.core.accepts_input(&stack) {
            if !self.insert_item(&mut stack, 0, 1, false) {
                return ItemStack::EMPTY.clone();
            }
        } else if (2..29).contains(&slot_index) {
            if !self.insert_item(&mut stack, 29, 38, false) {
                return ItemStack::EMPTY.clone();
            }
        } else if (29..38).contains(&slot_index) && !self.insert_item(&mut stack, 2, 29, false) {
            return ItemStack::EMPTY.clone();
        }
        if stack.is_empty() {
            slot.set_stack(ItemStack::EMPTY.clone());
        } else {
            slot.set_stack(stack.clone());
        }
        slot.mark_dirty();
        self.core.slots_changed();
        if stack.item_count == ret.item_count {
            return ItemStack::EMPTY.clone();
        }
        slot.on_take_item(player, &stack);
        if slot_index == 1 {
            player.drop_item(stack, false);
        }
        ret
    }

    fn on_closed(&mut self, player: &dyn InventoryPlayer) {
        self.default_on_closed(player);
        self.output_inventory.remove_stack(0);
        self.drop_inventory(player, self.input_inventory.clone());
    }
}

pub struct StonecutterOutputSlot {
    pub inventory: Arc<dyn Inventory>,
    pub core: Arc<StonecutterCore>,
    pub index: usize,
    pub id: AtomicU8,
}

impl StonecutterOutputSlot {
    pub fn new(inventory: Arc<dyn Inventory>, core: Arc<StonecutterCore>, index: usize) -> Self {
        Self {
            inventory,
            core,
            index,
            id: AtomicU8::new(0),
        }
    }
}

impl Slot for StonecutterOutputSlot {
    fn get_inventory(&self) -> Arc<dyn Inventory> {
        self.inventory.clone()
    }

    fn get_index(&self) -> usize {
        self.index
    }

    fn set_id(&self, id: usize) {
        self.id.store(id as u8, Ordering::Relaxed);
    }

    /// `ResultContainer.removeItem` hands out the whole result whatever the requested amount.
    fn take_stack(&self, _amount: u8) -> ItemStack {
        self.inventory.remove_stack(self.index)
    }

    fn on_take_item(&self, player: &dyn InventoryPlayer, stack: &ItemStack) {
        self.core.on_take(player, stack);
        self.mark_dirty();
    }

    fn can_insert(&self, _stack: &ItemStack) -> bool {
        false
    }

    fn get_stack(&self) -> ItemStack {
        self.inventory.get_stack(self.index)
    }

    fn get_cloned_stack(&self) -> ItemStack {
        self.inventory.get_stack(self.index)
    }

    fn has_stack(&self) -> bool {
        !self.inventory.get_stack(self.index).is_empty()
    }

    fn set_stack(&self, stack: ItemStack) {
        self.inventory.set_stack(self.index, stack);
    }

    fn set_stack_prev(&self, _stack: ItemStack, _previous_stack: ItemStack) {
        // Do nothing
    }

    fn mark_dirty(&self) {
        self.inventory.mark_dirty();
    }
}
