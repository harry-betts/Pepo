use std::any::Any;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use crate::crafting::recipe_provider::RecipeProvider;
use crate::player::player_inventory::PlayerInventory;
use crate::screen_handler::{InventoryPlayer, ScreenHandler, ScreenHandlerBehaviour};
use crate::slot::Slot;

use crate::inventory::Inventory;
use crate::inventory::SimpleInventory;
use pumpkin_data::data_component_impl::{ProvidesTrimMaterialImpl, TrimImpl};
use pumpkin_data::item::Item;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::recipes::{
    RECIPES_SMITHING_TRANSFORM, RECIPES_SMITHING_TRIM, get_smithing_transform_recipe,
    get_smithing_trim_recipe,
};
use pumpkin_data::screen::WindowType;
use pumpkin_data::statistic::StatisticCategory;
use pumpkin_nbt::tag::NbtTag;
use pumpkin_protocol::codec::recipe::DynamicRecipe;
use pumpkin_protocol::java::server::play::SlotActionType;

pub struct SmithingTableScreenHandler {
    behaviour: ScreenHandlerBehaviour,
    pub input_inventory: Arc<SimpleInventory>,
    pub output_inventory: Arc<SimpleInventory>,
    pub recipe_provider: Option<Arc<dyn RecipeProvider>>,
    /// `hasRecipeError` data slot: all three inputs are filled but no recipe produced a result.
    pub has_recipe_error: AtomicBool,
}

/// Which input a [`SmithingInputSlot`] is (the `RecipePropertySet` its `mayPlace` tests).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SmithingInput {
    Template,
    Base,
    Addition,
}

/// `RecipePropertySet.test` for one smithing input: some smithing recipe accepts the item in that slot.
#[must_use]
pub fn smithing_input_accepts(
    kind: SmithingInput,
    item: &Item,
    provider: Option<&Arc<dyn RecipeProvider>>,
) -> bool {
    let pick = |t: &pumpkin_data::recipes::RecipeIngredientTypes,
                b: &pumpkin_data::recipes::RecipeIngredientTypes,
                a: &pumpkin_data::recipes::RecipeIngredientTypes| match kind {
        SmithingInput::Template => t.match_item(item),
        SmithingInput::Base => b.match_item(item),
        SmithingInput::Addition => a.match_item(item),
    };
    if RECIPES_SMITHING_TRANSFORM
        .iter()
        .any(|r| pick(&r.template, &r.base, &r.addition))
        || RECIPES_SMITHING_TRIM
            .iter()
            .any(|r| pick(&r.template, &r.base, &r.addition))
    {
        return true;
    }
    provider.is_some_and(|p| {
        p.get_dynamic_recipes().iter().any(|d| match d {
            DynamicRecipe::SmithingTransform(r) => match kind {
                SmithingInput::Template => r.template.match_item(item),
                SmithingInput::Base => r.base.match_item(item),
                SmithingInput::Addition => r.addition.match_item(item),
            },
            DynamicRecipe::SmithingTrim(r) => match kind {
                SmithingInput::Template => r.template.match_item(item),
                SmithingInput::Base => r.base.match_item(item),
                SmithingInput::Addition => r.addition.match_item(item),
            },
            _ => false,
        })
    })
}

/// Template / base / addition slot: `mayPlace` is the recipe property set of that input.
pub struct SmithingInputSlot {
    inventory: Arc<dyn Inventory>,
    index: usize,
    id: AtomicU8,
    kind: SmithingInput,
    recipe_provider: Option<Arc<dyn RecipeProvider>>,
}

impl Slot for SmithingInputSlot {
    fn get_inventory(&self) -> Arc<dyn Inventory> {
        self.inventory.clone()
    }

    fn get_index(&self) -> usize {
        self.index
    }

    fn set_id(&self, id: usize) {
        self.id.store(id as u8, Ordering::Relaxed);
    }

    fn can_insert(&self, stack: &ItemStack) -> bool {
        smithing_input_accepts(self.kind, stack.item, self.recipe_provider.as_ref())
    }

    fn mark_dirty(&self) {
        self.inventory.mark_dirty();
    }
}

impl SmithingTableScreenHandler {
    pub fn new(
        sync_id: u8,
        player_inventory: &Arc<PlayerInventory>,
        recipe_provider: Option<Arc<dyn RecipeProvider>>,
    ) -> Self {
        let behaviour = ScreenHandlerBehaviour::new(sync_id, Some(WindowType::Smithing));
        let input_inventory = Arc::new(SimpleInventory::new(3));
        let output_inventory = Arc::new(SimpleInventory::new(1));

        let mut handler = Self {
            behaviour,
            input_inventory,
            output_inventory,
            recipe_provider,
            has_recipe_error: AtomicBool::new(false),
        };

        for (index, kind) in [
            SmithingInput::Template,
            SmithingInput::Base,
            SmithingInput::Addition,
        ]
        .into_iter()
        .enumerate()
        {
            handler.add_slot(Arc::new(SmithingInputSlot {
                inventory: handler.input_inventory.clone(),
                index,
                id: AtomicU8::new(0),
                kind,
                recipe_provider: handler.recipe_provider.clone(),
            }));
        }
        handler.add_slot(Arc::new(SmithingOutputSlot::new(
            handler.output_inventory.clone(),
            handler.input_inventory.clone(),
            0,
        )));

        let player_inventory: Arc<dyn Inventory> = player_inventory.clone();
        handler.add_player_slots(&player_inventory);

        handler
    }

    fn find_transform_result(
        &self,
        template: &ItemStack,
        base: &ItemStack,
        addition: &ItemStack,
    ) -> Option<ItemStack> {
        if let Some(recipe) = get_smithing_transform_recipe(template.item, base.item, addition.item)
        {
            let res_key = recipe
                .result
                .id
                .strip_prefix("minecraft:")
                .unwrap_or(recipe.result.id);
            if let Some(target_item) = Item::from_registry_key(res_key) {
                let mut result = base.clone();
                result.item = target_item;
                result.item_count = recipe.result.count;
                return Some(result);
            }
        }

        if let Some(provider) = &self.recipe_provider {
            for dynamic in provider.get_dynamic_recipes() {
                if let DynamicRecipe::SmithingTransform(recipe) = dynamic
                    && recipe.template.match_item(template.item)
                    && recipe.base.match_item(base.item)
                    && recipe.addition.match_item(addition.item)
                {
                    let res_key = recipe
                        .result
                        .item_id
                        .strip_prefix("minecraft:")
                        .unwrap_or(&recipe.result.item_id);
                    if let Some(target_item) = Item::from_registry_key(res_key) {
                        let mut result = base.clone();
                        result.item = target_item;
                        result.item_count = recipe.result.count;
                        return Some(result);
                    }
                }
            }
        }
        None
    }

    fn find_trim_pattern(
        &self,
        template: &ItemStack,
        base: &ItemStack,
        addition: &ItemStack,
    ) -> Option<String> {
        if let Some(recipe) = get_smithing_trim_recipe(template.item, base.item, addition.item) {
            return Some(recipe.pattern.to_string());
        }
        let provider = self.recipe_provider.as_ref()?;
        provider.get_dynamic_recipes().iter().find_map(|d| {
            if let DynamicRecipe::SmithingTrim(recipe) = d
                && recipe.template.match_item(template.item)
                && recipe.base.match_item(base.item)
                && recipe.addition.match_item(addition.item)
            {
                // the recipe names the pattern (the template item only does for the built-in trim recipes)
                Some(recipe.pattern.clone())
            } else {
                None
            }
        })
    }

    /// `SmithingMenu.canMoveIntoInputSlots`.
    fn can_move_into_input_slots(&self, stack: &ItemStack) -> bool {
        let provider = self.recipe_provider.as_ref();
        [
            SmithingInput::Template,
            SmithingInput::Base,
            SmithingInput::Addition,
        ]
        .into_iter()
        .enumerate()
        .any(|(i, kind)| {
            smithing_input_accepts(kind, stack.item, provider)
                && self.input_inventory.get_stack(i).is_empty()
        })
    }

    fn update_recipe_error(&self) {
        let filled = (0..3).all(|i| !self.input_inventory.get_stack(i).is_empty());
        let err = filled && self.output_inventory.get_stack(0).is_empty();
        self.has_recipe_error.store(err, Ordering::Relaxed);
    }

    pub fn update_output(&self) {
        let template_stack = self.input_inventory.get_stack(0);
        let base_stack = self.input_inventory.get_stack(1);
        let addition_stack = self.input_inventory.get_stack(2);

        if template_stack.is_empty() || base_stack.is_empty() || addition_stack.is_empty() {
            self.output_inventory.set_stack(0, ItemStack::EMPTY.clone());
            return;
        }

        if let Some(result) =
            self.find_transform_result(&template_stack, &base_stack, &addition_stack)
        {
            self.output_inventory.set_stack(0, result);
            return;
        }

        if let Some(pattern) = self.find_trim_pattern(&template_stack, &base_stack, &addition_stack)
            && let Some(provides) = addition_stack.get_data_component::<ProvidesTrimMaterialImpl>()
        {
            let material = provides.material.as_ref();
            if let Some(trim) = base_stack.get_data_component::<TrimImpl>() {
                let curr_mat = match &trim.material {
                    NbtTag::String(s) => s.as_ref(),
                    _ => "",
                };
                let curr_pat = match &trim.pattern {
                    NbtTag::String(s) => s.as_ref(),
                    _ => "",
                };
                if curr_mat == material && curr_pat == pattern {
                    self.output_inventory.set_stack(0, ItemStack::EMPTY.clone());
                    return;
                }
            }

            let mut result = base_stack;
            result.item_count = 1;
            result.set_data_component(TrimImpl {
                material: NbtTag::String(material.to_string().into()),
                pattern: NbtTag::String(pattern.into()),
            });

            self.output_inventory.set_stack(0, result);
            return;
        }

        self.output_inventory.set_stack(0, ItemStack::EMPTY.clone());
    }
}

impl ScreenHandler for SmithingTableScreenHandler {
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
        self.update_output();
        self.update_recipe_error();
    }

    fn on_slot_click(
        &mut self,
        slot_index: i32,
        button: i32,
        action_type: SlotActionType,
        player: &dyn InventoryPlayer,
    ) {
        self.internal_on_slot_click(slot_index, button, action_type, player);
        self.on_slots_changed();
    }

    fn can_take_item_for_pick_all(&self, _stack: &ItemStack, slot_index: usize) -> bool {
        slot_index != 3
    }

    /// `ItemCombinerMenu.quickMoveStack` (smithing layout: 0..3 inputs, 3 result, 4..31 inventory, 31..40 hotbar).
    fn quick_move(&mut self, player: &dyn InventoryPlayer, slot_index: i32) -> ItemStack {
        let Some(slot) = self.get_behaviour().slots.get(slot_index as usize).cloned() else {
            return ItemStack::EMPTY.clone();
        };
        if !slot.has_stack() {
            return ItemStack::EMPTY.clone();
        }
        let mut stack = slot.get_cloned_stack();
        let ret = stack.clone();
        if slot_index == 3 {
            if !self.insert_item(&mut stack, 4, 40, true) {
                return ItemStack::EMPTY.clone();
            }
            slot.on_quick_move_crafted(stack.clone(), ret.clone());
        } else if (0..3).contains(&slot_index) {
            if !self.insert_item(&mut stack, 4, 40, false) {
                return ItemStack::EMPTY.clone();
            }
        } else if self.can_move_into_input_slots(&stack) && (4..40).contains(&slot_index) {
            if !self.insert_item(&mut stack, 0, 3, false) {
                return ItemStack::EMPTY.clone();
            }
        } else if (4..31).contains(&slot_index) {
            if !self.insert_item(&mut stack, 31, 40, false) {
                return ItemStack::EMPTY.clone();
            }
        } else if (31..40).contains(&slot_index) && !self.insert_item(&mut stack, 4, 31, false) {
            return ItemStack::EMPTY.clone();
        }
        if stack.is_empty() {
            slot.set_stack(ItemStack::EMPTY.clone());
        } else {
            slot.set_stack(stack.clone());
        }
        slot.mark_dirty();
        self.on_slots_changed();
        if stack.item_count == ret.item_count {
            return ItemStack::EMPTY.clone();
        }
        slot.on_take_item(player, &stack);
        self.on_slots_changed();
        ret
    }

    fn on_closed(&mut self, player: &dyn InventoryPlayer) {
        self.default_on_closed(player);
        self.drop_inventory(player, self.input_inventory.clone());
    }
}

pub struct SmithingOutputSlot {
    pub inventory: Arc<dyn Inventory>,
    pub input_inventory: Arc<dyn Inventory>,
    pub index: usize,
    pub id: AtomicU8,
}

impl SmithingOutputSlot {
    pub fn new(
        inventory: Arc<dyn Inventory>,
        input_inventory: Arc<dyn Inventory>,
        index: usize,
    ) -> Self {
        Self {
            inventory,
            input_inventory,
            index,
            id: AtomicU8::new(0),
        }
    }
}

impl Slot for SmithingOutputSlot {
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
        // an emptied stack reports Items.AIR (vanilla ItemStack.getItem)
        let crafted_id = if stack.is_empty() { Item::AIR.id } else { stack.item.id };
        player.increment_stat(StatisticCategory::Crafted, crafted_id as i32, stack.item_count as i32);
        self.input_inventory.remove_stack_specific(0, 1);
        self.input_inventory.remove_stack_specific(1, 1);
        self.input_inventory.remove_stack_specific(2, 1);
        player.play_world_event(pumpkin_data::world::WorldEvent::SoundSmithingTableUsed);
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
