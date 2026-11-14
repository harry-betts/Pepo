//! Crafting screen handler implementation.
//!
//! This module provides screen handlers for crafting mechanics:
//! - [`CraftingScreenHandler`] - Trait for crafting screen handlers
//! - [`CraftingTableScreenHandler`] - The 3x3 crafting table UI
//! - [`ResultSlot`] - The special result slot that shows crafted items
//!
//! # Recipe Matching
//!
//! Crafting recipes are matched against the items in the crafting grid.
//! The system supports:
//! - Shaped recipes (specific patterns)
//! - Shapeless recipes (any arrangement)
//! - Transmute recipes (upgrading items)
//! - Special recipes (like decorated pots)

use pumpkin_data::data_component::DataComponent;
use pumpkin_data::data_component_impl::DataComponentImpl;
use std::any::Any;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex};

use super::recipe_provider::{GenericRecipe, RecipeProvider};
use super::recipes::{RecipeFinderScreenHandler, RecipeInputInventory};
use crate::crafting::crafting_inventory::CraftingInventory;
use crate::player::player_inventory::PlayerInventory;
use crate::screen_handler::{
    InventoryPlayer, ScreenHandler, ScreenHandlerBehaviour, ScreenHandlerListener,
};
use crate::slot::{NormalSlot, Slot};

use crate::inventory::Inventory;
use pumpkin_data::data_component_impl::BaseColorImpl;
use pumpkin_data::data_component_impl::{
    BannerPatternsImpl, PotDecorationsImpl, ProvidesPotteryPatternImpl,
};
use pumpkin_data::data_component_impl::{DamageImpl, MaxDamageImpl};
use pumpkin_data::data_component_impl::{
    DyeImpl, DyedColorImpl, FireworkExplosionImpl, FireworkExplosionShape, FireworksImpl,
    PotionContentsImpl, WrittenBookContentImpl,
};
use pumpkin_data::data_component_impl::{MapIdImpl, MapPostProcessingImpl};
use pumpkin_data::enchantment::Enchantment;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::recipes::{
    CraftingRecipeTypes, RECIPES_CRAFTING, RECIPES_SPECIAL, RecipeIngredientTypes,
    RecipeResultStruct, SpecialRecipeKind,
};
use pumpkin_data::screen::WindowType;
use pumpkin_data::statistic::StatisticCategory;
use pumpkin_data::tag;
use pumpkin_data::tag::Enchantment as EnchantmentTag;
use pumpkin_data::tag::Taggable;
use pumpkin_protocol::codec::recipe::{DynamicRecipe, OwnedCraftingRecipe};

/// The result slot in a crafting screen.
pub struct ResultSlot {
    /// The crafting inventory (grid) that provides recipe input.
    pub inventory: Arc<dyn RecipeInputInventory>,
    /// Protocol ID for this slot (assigned by screen handler).
    pub id: AtomicU8,
    /// The cached result item stack.
    pub result: Arc<Mutex<ItemStack>>,
    /// Provider for dynamic recipes.
    pub recipe_provider: Option<Arc<dyn RecipeProvider>>,
    /// Vanilla `ResultSlot.removeCount`: amount requested by `remove(amount)` since the last take (crafted stat).
    pub remove_count: std::sync::atomic::AtomicI32,
}

pub struct RecipeResult {
    pub item_id: String,
    pub count: u8,
    pub pot_decorations: Option<[u16; 4]>,
    /// Original or synthesized component patch applied to a recipe result.
    pub source: Option<ItemStack>,
    pub components: &'static [(DataComponent, &'static dyn DataComponentImpl)],
    /// Items returned to the crafting grid when the result is taken.
    pub remaining_items: Vec<(usize, ItemStack)>,
}

impl RecipeResult {
    #[must_use]
    pub fn to_item_stack(&self) -> ItemStack {
        let key = self
            .item_id
            .strip_prefix("minecraft:")
            .unwrap_or(&self.item_id);
        let item = pumpkin_data::item::Item::from_registry_key(key)
            .unwrap_or(&pumpkin_data::item::Item::AIR);
        let mut stack = ItemStack::new(self.count, item);
        if let Some(source) = &self.source {
            stack.patch.clone_from(&source.patch);
        }
        for (component, value) in self.components {
            stack.patch.retain(|(id, _)| id != component);
            stack.patch.push((*component, Some(value.clone_dyn())));
        }
        if let Some(sherds) = self.pot_decorations {
            let sherd_names = sherds
                .into_iter()
                .map(|id| {
                    let reg_key =
                        pumpkin_data::item::Item::from_id(id).map_or("brick", |it| it.registry_key);
                    if reg_key.starts_with("minecraft:") {
                        std::borrow::Cow::Borrowed(reg_key)
                    } else {
                        std::borrow::Cow::Owned(format!("minecraft:{reg_key}"))
                    }
                })
                .collect();
            stack.set_data_component(PotDecorationsImpl {
                sherds: sherd_names,
            });
        }
        stack
    }
}

/// True when every ingredient can be assigned its own distinct stack and every stack an ingredient
/// (`matrix[stack][ingredient]` = the stack satisfies the ingredient; counts must be equal).
fn perfect_matching(matrix: &[Vec<bool>], ingredients: usize) -> bool {
    if matrix.len() != ingredients {
        return false;
    }
    fn assign(matrix: &[Vec<bool>], stack: usize, used: &mut Vec<bool>) -> bool {
        if stack == matrix.len() {
            return true;
        }
        for (i, ok) in matrix[stack].iter().enumerate() {
            if *ok && !used[i] {
                used[i] = true;
                if assign(matrix, stack + 1, used) {
                    return true;
                }
                used[i] = false;
            }
        }
        false
    }
    assign(matrix, 0, &mut vec![false; ingredients])
}

/// Matches and assembles the data-driven vanilla transmute operation. Ingredient
/// counts refer to occupied slots, and input takes precedence over material when
/// the ingredient sets overlap, as in TransmuteRecipe.matches.
fn transmute_result(
    inventory: &dyn RecipeInputInventory,
    input: &RecipeIngredientTypes,
    material: &RecipeIngredientTypes,
    material_range: (i32, i32),
    result: Option<&RecipeResultStruct>,
    add_material_count: bool,
) -> Option<RecipeResult> {
    let mut source = None;
    let mut materials = 0;
    for slot in 0..inventory.size() {
        let stack = inventory.get_stack(slot);
        if stack.is_empty() {
            continue;
        }
        if input.match_item(stack.item) {
            if source.is_some() {
                return None;
            }
            source = Some(stack);
        } else if material.match_item(stack.item) {
            materials += 1;
        } else {
            return None;
        }
    }
    let source = source?;
    if !(material_range.0..=material_range.1).contains(&materials) {
        return None;
    }
    let count =
        i32::from(result.map_or(1, |r| r.count)) + if add_material_count { materials } else { 0 };
    let output = RecipeResult {
        item_id: result
            .filter(|r| !r.id.is_empty())
            .map_or_else(|| source.item.registry_key.to_owned(), |r| r.id.to_owned()),
        count: u8::try_from(count).ok()?,
        pot_decorations: None,
        components: result.map_or(&[], |r| r.components),
        source: Some(source.clone()),
        remaining_items: Vec::new(),
    };
    // Recoloring to the same effective item/components consumes no recipe.
    if count == 1 && source.are_items_and_components_equal(&output.to_item_stack()) {
        return None;
    }
    Some(output)
}

/// Data pack `crafting_decorated_pot`: back/left/right/front ingredients on the plus-shaped slots.
fn dynamic_pot_result(
    inventory: &dyn RecipeInputInventory,
    count: usize,
    pot: &pumpkin_protocol::codec::recipe::OwnedDecoratedPotRecipe,
) -> Option<RecipeResult> {
    if count != 4 || inventory.get_width() != 3 || inventory.get_height() != 3 {
        return None;
    }
    let ingredients = [&pot.back, &pot.left, &pot.right, &pot.front];
    let mut sherds = [0u16; 4];
    for (idx, position) in (1..=7).step_by(2).enumerate() {
        let slot = inventory.get_stack(position);
        if slot.is_empty() || !ingredients[idx].match_item(slot.item) {
            return None;
        }
        sherds[idx] = slot.item.id;
    }
    Some(RecipeResult {
        item_id: pot.result.item_id.clone(),
        count: pot.result.count,
        pot_decorations: Some(sherds),
        source: None,
        components: pot.result.patch.0,
        remaining_items: Vec::new(),
    })
}

/// Checks if a recipe pattern is symmetrical horizontally.
fn is_symmetrical_horizontally(pattern: &[&str]) -> bool {
    let width = pattern.first().map_or(0, |s| s.len());
    for row in pattern {
        if row.len() != width {
            return false;
        }
        for j in 0..width / 2 {
            if row.chars().nth(j) != row.chars().nth(width - j - 1) {
                return false;
            }
        }
    }
    true
}

/// Checks if a crafting recipe matches the current inventory state.
#[expect(clippy::too_many_lines)]
fn recipe_matches(
    recipe: GenericRecipe<'_>,
    input_height: usize,
    input_width: usize,
    top_x: usize,
    top_y: usize,
    count: usize,
    inventory: &dyn RecipeInputInventory,
) -> Option<RecipeResult> {
    match recipe {
        GenericRecipe::Vanilla(CraftingRecipeTypes::CraftingShaped {
            key,
            pattern,
            result,
            ..
        }) => {
            #[allow(clippy::redundant_closure_for_method_calls)]
            if pattern.len() != input_height
                || pattern.first().map_or(0, |f| f.len()) != input_width
            {
                return None;
            }

            if count
                != pattern
                    .iter()
                    .map(|l| l.chars().filter(|c| *c != ' ').count())
                    .sum::<usize>()
            {
                return None;
            }

            let x_offset = top_x;
            let y_offset = top_y;

            let mut matched = true;
            'outer: for (y, row_str) in pattern.iter().enumerate() {
                for (x, current_key) in row_str.chars().enumerate() {
                    let slot = inventory
                        .get_stack((y + y_offset) * inventory.get_width() + (x + x_offset));
                    if current_key == ' ' {
                        if !slot.is_empty() {
                            matched = false;
                            break 'outer;
                        }
                        continue;
                    }

                    let Some(ingredient) = key
                        .iter()
                        .find_map(|(k, v)| (*k == current_key).then_some(v))
                    else {
                        matched = false;
                        break 'outer;
                    };

                    if !ingredient.match_item(slot.item) {
                        matched = false;
                        break 'outer;
                    }
                }
            }

            if !matched && !is_symmetrical_horizontally(pattern) {
                matched = true;
                'outer: for y in 0..pattern.len() {
                    for x in 0..pattern[y].len() {
                        let Some(current_key) = pattern[y].chars().nth(x) else {
                            matched = false;
                            break 'outer;
                        };
                        let slot = inventory.get_stack(
                            (y + y_offset) * inventory.get_width()
                                + (x_offset + input_width - 1 - x),
                        );
                        if current_key == ' ' {
                            if !slot.is_empty() {
                                matched = false;
                                break 'outer;
                            }
                            continue;
                        }
                        let Some(ingredient) = key
                            .iter()
                            .find_map(|(k, v)| (*k == current_key).then_some(v))
                        else {
                            matched = false;
                            break 'outer;
                        };
                        if !ingredient.match_item(slot.item) {
                            matched = false;
                            break 'outer;
                        }
                    }
                }
            }

            matched.then_some(RecipeResult {
                item_id: result.id.to_string(),
                count: result.count,
                pot_decorations: None,
                source: None,
                components: result.components,
                remaining_items: Vec::new(),
            })
        }
        GenericRecipe::Vanilla(CraftingRecipeTypes::CraftingShapeless {
            ingredients,
            result,
            ..
        }) => {
            if count != ingredients.len() {
                return None;
            }
            // Vanilla matches ingredients to stacks as a bipartite assignment, not first-fit.
            let stacks: Vec<_> = (0..inventory.size())
                .map(|i| inventory.get_stack(i))
                .filter(|s| !s.is_empty())
                .collect();
            let matrix: Vec<Vec<bool>> = stacks
                .iter()
                .map(|s| ingredients.iter().map(|g| g.match_item(s.item)).collect())
                .collect();
            if !perfect_matching(&matrix, ingredients.len()) {
                return None;
            }
            Some(RecipeResult {
                item_id: result.id.to_string(),
                count: result.count,
                pot_decorations: None,
                source: None,
                components: result.components,
                remaining_items: Vec::new(),
            })
        }
        GenericRecipe::Vanilla(CraftingRecipeTypes::CraftingTransmute {
            input,
            material,
            result,
            ..
        }) => transmute_result(inventory, input, material, (1, 1), Some(result), false),
        GenericRecipe::Vanilla(CraftingRecipeTypes::CraftingDecoratedPot { .. }) => {
            if count != 4 || inventory.get_width() != 3 || inventory.get_height() != 3 {
                return None;
            }
            let mut sherds = [0u16; 4];
            for (idx, position) in (1..=7).step_by(2).enumerate() {
                let slot = inventory.get_stack(position);
                if slot.is_empty()
                    || (!slot
                        .item
                        .has_tag(&tag::Item::MINECRAFT_DECORATED_POT_INGREDIENTS)
                        && slot
                            .get_data_component::<ProvidesPotteryPatternImpl>()
                            .is_none())
                {
                    return None;
                }
                sherds[idx] = slot.item.id;
            }
            Some(RecipeResult {
                item_id: "minecraft:decorated_pot".to_string(),
                count: 1,
                pot_decorations: Some(sherds),
                source: None,
                components: &[],
                remaining_items: Vec::new(),
            })
        }
        GenericRecipe::Dynamic(OwnedCraftingRecipe::Shaped {
            pattern,
            key,
            result,
            ..
        }) => {
            #[allow(clippy::redundant_closure_for_method_calls)]
            if pattern.len() != input_height
                || pattern.first().map_or(0, |f| f.len()) != input_width
            {
                return None;
            }
            if count
                != pattern
                    .iter()
                    .map(|l| l.chars().filter(|c| *c != ' ').count())
                    .sum::<usize>()
            {
                return None;
            }
            let x_offset = top_x;
            let y_offset = top_y;
            let mut matched = true;
            'outer: for (y, row_str) in pattern.iter().enumerate() {
                for (x, current_key) in row_str.chars().enumerate() {
                    let slot = inventory
                        .get_stack((y + y_offset) * inventory.get_width() + (x + x_offset));
                    if current_key == ' ' {
                        if !slot.is_empty() {
                            matched = false;
                            break 'outer;
                        }
                        continue;
                    }
                    let Some(ingredient) =
                        key.iter().find(|(k, _)| *k == current_key).map(|(_, v)| v)
                    else {
                        matched = false;
                        break 'outer;
                    };
                    if !ingredient.match_item(slot.item) {
                        matched = false;
                        break 'outer;
                    }
                }
            }
            matched.then_some(RecipeResult {
                item_id: result.item_id.clone(),
                count: result.count,
                pot_decorations: None,
                source: None,
                components: result.patch.0,
                remaining_items: Vec::new(),
            })
        }
        GenericRecipe::Dynamic(OwnedCraftingRecipe::Shapeless {
            ingredients,
            result,
            ..
        }) => {
            if count != ingredients.len() {
                return None;
            }
            // Vanilla matches ingredients to stacks as a bipartite assignment, not first-fit.
            let stacks: Vec<_> = (0..inventory.size())
                .map(|i| inventory.get_stack(i))
                .filter(|s| !s.is_empty())
                .collect();
            let matrix: Vec<Vec<bool>> = stacks
                .iter()
                .map(|s| ingredients.iter().map(|g| g.match_item(s.item)).collect())
                .collect();
            if !perfect_matching(&matrix, ingredients.len()) {
                return None;
            }
            Some(RecipeResult {
                item_id: result.item_id.clone(),
                count: result.count,
                pot_decorations: None,
                source: None,
                components: result.patch.0,
                remaining_items: Vec::new(),
            })
        }
        _ => None,
    }
}

#[must_use]
pub fn match_crafting_recipe(
    inventory: &dyn RecipeInputInventory,
    provider: Option<&dyn RecipeProvider>,
) -> Option<RecipeResult> {
    let mut count: usize = 0;
    let inventory_width = inventory.get_width();
    let mut top_x = 9;
    let mut top_y = 9;
    let mut bottom_x = 0;
    let mut bottom_y = 0;
    for i in 0..inventory.size() {
        let x = i % inventory_width;
        let y = i / inventory_width;
        let slot = inventory.get_stack(i);
        if !slot.is_empty() {
            top_x = top_x.min(x);
            top_y = top_y.min(y);
            bottom_x = bottom_x.max(x);
            bottom_y = bottom_y.max(y);
            count += 1;
        }
    }
    if count == 0 {
        return None;
    }
    let input_width = bottom_x + 1 - top_x;
    let input_height = bottom_y + 1 - top_y;

    for recipe in RECIPES_CRAFTING {
        if let Some(result) = recipe_matches(
            GenericRecipe::Vanilla(recipe),
            input_height,
            input_width,
            top_x,
            top_y,
            count,
            inventory,
        ) {
            return Some(result);
        }
    }

    // Map cloning is the transmute form whose empty result keeps the input
    // item and whose material range allows more than one occupied map slot.
    // data pack special / dye / imbue / transmute recipes, compiled to the built-in table shape at load time
    let dyn_recipes = provider.map(RecipeProvider::get_dynamic_recipes).unwrap_or_default();
    let dyn_specials: Vec<&'static pumpkin_data::recipes::SpecialRecipe> = dyn_recipes
        .iter()
        .filter_map(|d| match d {
            DynamicRecipe::SpecialCrafting(r) => Some(r.compiled),
            DynamicRecipe::Transmute(r) => Some(r.compiled),
            _ => None,
        })
        .collect();
    for recipe in RECIPES_SPECIAL.iter().chain(dyn_specials.iter().copied()) {
        if recipe.kind == SpecialRecipeKind::BookCloning {
            let Some(source_ingredient) = recipe
                .ingredients
                .iter()
                .find(|(role, _)| *role == "source")
                .map(|(_, ingredient)| ingredient)
            else {
                continue;
            };
            let Some(material_ingredient) = recipe
                .ingredients
                .iter()
                .find(|(role, _)| *role == "material")
                .map(|(_, ingredient)| ingredient)
            else {
                continue;
            };

            let mut source = None;
            let mut source_slot = 0usize;
            let mut materials = 0usize;
            let mut valid = true;
            for slot in 0..inventory.size() {
                let stack = inventory.get_stack(slot);
                if stack.is_empty() {
                    continue;
                }
                if source_ingredient.match_item(stack.item) {
                    if source.is_some() {
                        valid = false;
                        break;
                    }
                    source = Some(stack);
                    source_slot = slot;
                } else if material_ingredient.match_item(stack.item) {
                    materials += 1;
                } else {
                    valid = false;
                    break;
                }
            }

            let Some(mut source) = source else {
                continue;
            };
            let Some(content) = source
                .get_data_component::<WrittenBookContentImpl>()
                .cloned()
            else {
                continue;
            };
            // WrittenBookContent#canBeCopied allows original and first-generation copies.
            if !valid || materials == 0 || !(0..=1).contains(&content.generation) {
                continue;
            }
            let Some(count) = u8::try_from(materials).ok() else {
                continue;
            };
            // `BookCloningRecipe.getRemainingItems`: the source book stays in its slot unchanged
            let mut kept = source.clone();
            kept.set_count(1);
            source.set_data_component(WrittenBookContentImpl {
                generation: content.generation + 1,
                ..content
            });
            return Some(RecipeResult {
                item_id: "minecraft:written_book".to_string(),
                count,
                pot_decorations: None,
                source: Some(source),
                components: &[],
                remaining_items: vec![(source_slot, kept)],
            });
        }

        if recipe.kind == SpecialRecipeKind::RepairItem {
            if count != 2 {
                continue;
            }
            let mut pair = Vec::with_capacity(2);
            let mut valid = true;
            for slot in 0..inventory.size() {
                let stack = inventory.get_stack(slot);
                if stack.is_empty() {
                    continue;
                }
                if stack.item_count != 1
                    || stack.get_data_component::<MaxDamageImpl>().is_none()
                    || stack.get_data_component::<DamageImpl>().is_none()
                {
                    valid = false;
                    break;
                }
                pair.push(stack);
            }
            let [first, second] = pair.as_slice() else {
                continue;
            };
            if !valid || first.item != second.item {
                continue;
            }

            let first_max = first.get_max_damage().unwrap_or(0);
            let second_max = second.get_max_damage().unwrap_or(0);
            let max_damage = first_max.max(second_max);
            let remaining_durability = (first_max - first.get_damage())
                + (second_max - second.get_damage())
                + max_damage * 5 / 100;
            let mut result = ItemStack::new(1, first.item);
            result.set_data_component(MaxDamageImpl { max_damage });
            result.set_damage((max_damage - remaining_durability).max(0));

            let first_enchantments =
                crate::grindstone_screen_handler::get_enchantments_for_crafting(first);
            let second_enchantments =
                crate::grindstone_screen_handler::get_enchantments_for_crafting(second);
            let mut curses = Vec::<(&'static Enchantment, i32)>::new();
            for (enchantment, level) in first_enchantments.into_iter().chain(second_enchantments) {
                if !enchantment.has_tag(&EnchantmentTag::MINECRAFT_CURSE) {
                    continue;
                }
                if let Some((_, current)) = curses
                    .iter_mut()
                    .find(|(candidate, _)| *candidate == enchantment)
                {
                    *current = (*current).max(level);
                } else {
                    curses.push((enchantment, level));
                }
            }
            crate::grindstone_screen_handler::set_enchantments(&mut result, curses);
            return Some(RecipeResult {
                item_id: format!("minecraft:{}", first.item.registry_key),
                count: 1,
                pot_decorations: None,
                source: Some(result),
                components: &[],
                remaining_items: Vec::new(),
            });
        }

        if recipe.kind == SpecialRecipeKind::Dye {
            let ingredient = |role: &str| {
                recipe
                    .ingredients
                    .iter()
                    .find(|(candidate, _)| *candidate == role)
                    .map(|(_, ingredient)| ingredient)
            };
            let (Some(target_ingredient), Some(dye_ingredient), Some(result_template)) = (
                ingredient("target"),
                ingredient("dye"),
                recipe.result.as_ref(),
            ) else {
                continue;
            };

            let mut target = None;
            let mut dyes = Vec::new();
            let mut valid = true;
            for slot in 0..inventory.size() {
                let stack = inventory.get_stack(slot);
                if stack.is_empty() {
                    continue;
                }
                if target_ingredient.match_item(stack.item) {
                    if target.is_some() {
                        valid = false;
                        break;
                    }
                    target = Some(stack);
                } else if dye_ingredient.match_item(stack.item) {
                    if let Some(dye) = stack.get_data_component::<DyeImpl>() {
                        dyes.push(dye.color);
                    } else {
                        valid = false;
                        break;
                    }
                } else {
                    valid = false;
                    break;
                }
            }
            let Some(mut target) = target else {
                continue;
            };
            if !valid || dyes.is_empty() {
                continue;
            }
            let blended = blend_dyed_color(
                target
                    .get_data_component::<DyedColorImpl>()
                    .map(|color| color.rgb),
                &dyes,
            );
            target.set_count(result_template.count);
            target.set_data_component(DyedColorImpl { rgb: blended });
            return Some(RecipeResult {
                item_id: result_template.id.to_string(),
                count: result_template.count,
                pot_decorations: None,
                source: Some(target.clone()),
                components: result_template.components,
                remaining_items: Vec::new(),
            });
        }

        if recipe.kind == SpecialRecipeKind::BannerDuplicate {
            let Some((_, ingredient)) = recipe
                .ingredients
                .iter()
                .find(|(role, _)| *role == "banner")
            else {
                continue;
            };
            let Some(result_template) = recipe.result.as_ref() else {
                continue;
            };
            if count != 2 {
                continue;
            }

            let mut banners = Vec::with_capacity(2);
            let mut matched = true;
            for slot in 0..inventory.size() {
                let stack = inventory.get_stack(slot);
                if stack.is_empty() {
                    continue;
                }
                if !ingredient.match_item(stack.item) {
                    matched = false;
                    break;
                }
                let layers = stack
                    .get_data_component::<BannerPatternsImpl>()
                    .map_or(0, |patterns| patterns.layers.len());
                banners.push((slot, stack, layers));
            }
            if !matched || banners.len() != 2 {
                continue;
            }

            let (source_index, source) = match (banners[0].2, banners[1].2) {
                (1..=6, 0) => (banners[0].0, &banners[0].1),
                (0, 1..=6) => (banners[1].0, &banners[1].1),
                _ => continue,
            };
            let mut remaining = source.clone();
            remaining.set_count(1);
            return Some(RecipeResult {
                item_id: result_template.id.to_string(),
                count: result_template.count,
                pot_decorations: None,
                source: Some(source.clone()),
                components: result_template.components,
                remaining_items: vec![(source_index, remaining)],
            });
        }

        if recipe.kind == SpecialRecipeKind::FireworkRocket {
            let ingredient = |role: &str| {
                recipe
                    .ingredients
                    .iter()
                    .find(|(candidate, _)| *candidate == role)
                    .map(|(_, ingredient)| ingredient)
            };
            let (Some(shell), Some(fuel), Some(star), Some(result_template)) = (
                ingredient("shell"),
                ingredient("fuel"),
                ingredient("star"),
                recipe.result.as_ref(),
            ) else {
                continue;
            };

            let mut shell_count = 0;
            let mut fuel_count = 0;
            let mut explosions = Vec::new();
            let mut valid = true;
            for slot in 0..inventory.size() {
                let stack = inventory.get_stack(slot);
                if stack.is_empty() {
                    continue;
                }
                if shell.match_item(stack.item) {
                    shell_count += 1;
                } else if fuel.match_item(stack.item) {
                    fuel_count += 1;
                } else if star.match_item(stack.item) {
                    if let Some(explosion) = stack.get_data_component::<FireworkExplosionImpl>() {
                        explosions.push(explosion.clone());
                    }
                } else {
                    valid = false;
                    break;
                }
            }
            if !valid || shell_count != 1 || !(1..=3).contains(&fuel_count) {
                continue;
            }

            let item_id = result_template
                .id
                .strip_prefix("minecraft:")
                .unwrap_or(result_template.id);
            let result_item = pumpkin_data::item::Item::from_registry_key(item_id)
                .unwrap_or(&pumpkin_data::item::Item::AIR);
            let mut result_source = ItemStack::new(result_template.count, result_item);
            result_source.set_data_component(FireworksImpl::new(fuel_count, explosions));
            return Some(RecipeResult {
                item_id: result_template.id.to_string(),
                count: result_template.count,
                pot_decorations: None,
                source: Some(result_source),
                components: result_template.components,
                remaining_items: Vec::new(),
            });
        }

        if recipe.kind == SpecialRecipeKind::FireworkStar {
            let ingredient = |role: &str| {
                recipe
                    .ingredients
                    .iter()
                    .find(|(candidate, _)| *candidate == role)
                    .map(|(_, ingredient)| ingredient)
            };
            let (Some(fuel), Some(dye), Some(result_template)) = (
                ingredient("fuel"),
                ingredient("dye"),
                recipe.result.as_ref(),
            ) else {
                continue;
            };
            if count < 2 {
                continue;
            }

            let mut fuel_count = 0;
            let mut colors = Vec::new();
            let mut shape = FireworkExplosionShape::SmallBall;
            let mut shape_count = 0;
            let mut has_trail = false;
            let mut has_twinkle = false;
            let mut valid = true;
            for slot in 0..inventory.size() {
                let stack = inventory.get_stack(slot);
                if stack.is_empty() {
                    continue;
                }
                if ingredient("twinkle").is_some_and(|kind| kind.match_item(stack.item)) {
                    if has_twinkle {
                        valid = false;
                        break;
                    }
                    has_twinkle = true;
                } else if ingredient("trail").is_some_and(|kind| kind.match_item(stack.item)) {
                    if has_trail {
                        valid = false;
                        break;
                    }
                    has_trail = true;
                } else if fuel.match_item(stack.item) {
                    fuel_count += 1;
                    if fuel_count > 1 {
                        valid = false;
                        break;
                    }
                } else if dye.match_item(stack.item)
                    && let Some(color) = stack.get_data_component::<DyeImpl>()
                {
                    colors.push(color.color.firework_color() as i32);
                } else {
                    let found_shape = recipe.ingredients.iter().find_map(|(role, kind)| {
                        let shape_name = role.strip_prefix("shapes/")?;
                        kind.match_item(stack.item)
                            .then(|| FireworkExplosionShape::from_name(shape_name))
                            .flatten()
                    });
                    if let Some(found_shape) = found_shape {
                        shape_count += 1;
                        if shape_count > 1 {
                            valid = false;
                            break;
                        }
                        shape = found_shape;
                    } else {
                        valid = false;
                        break;
                    }
                }
            }
            if !valid || fuel_count != 1 || colors.is_empty() {
                continue;
            }

            let item_id = result_template
                .id
                .strip_prefix("minecraft:")
                .unwrap_or(result_template.id);
            let result_item = pumpkin_data::item::Item::from_registry_key(item_id)
                .unwrap_or(&pumpkin_data::item::Item::AIR);
            let mut result_source = ItemStack::new(result_template.count, result_item);
            result_source.set_data_component(FireworkExplosionImpl::new(
                shape,
                colors,
                Vec::new(),
                has_trail,
                has_twinkle,
            ));
            return Some(RecipeResult {
                item_id: result_template.id.to_string(),
                count: result_template.count,
                pot_decorations: None,
                source: Some(result_source),
                components: result_template.components,
                remaining_items: Vec::new(),
            });
        }

        if recipe.kind == SpecialRecipeKind::FireworkStarFade {
            let ingredient = |role: &str| {
                recipe
                    .ingredients
                    .iter()
                    .find(|(candidate, _)| *candidate == role)
                    .map(|(_, ingredient)| ingredient)
            };
            let (Some(target), Some(dye), Some(result_template)) = (
                ingredient("target"),
                ingredient("dye"),
                recipe.result.as_ref(),
            ) else {
                continue;
            };
            if count < 2 {
                continue;
            }

            let mut target_stack = None;
            let mut fade_colors = Vec::new();
            let mut valid = true;
            for slot in 0..inventory.size() {
                let stack = inventory.get_stack(slot);
                if stack.is_empty() {
                    continue;
                }
                if dye.match_item(stack.item)
                    && let Some(color) = stack.get_data_component::<DyeImpl>()
                {
                    fade_colors.push(color.color.firework_color() as i32);
                } else if target.match_item(stack.item) {
                    if target_stack.is_some() {
                        valid = false;
                        break;
                    }
                    target_stack = Some(stack);
                } else {
                    valid = false;
                    break;
                }
            }
            let Some(mut source) = target_stack else {
                continue;
            };
            if !valid || fade_colors.is_empty() {
                continue;
            }
            let mut explosion = source
                .get_data_component::<FireworkExplosionImpl>()
                .cloned()
                .unwrap_or_else(|| {
                    FireworkExplosionImpl::new(
                        FireworkExplosionShape::SmallBall,
                        Vec::new(),
                        Vec::new(),
                        false,
                        false,
                    )
                });
            explosion.fade_colors = fade_colors;
            source.set_data_component(explosion);
            return Some(RecipeResult {
                item_id: result_template.id.to_string(),
                count: result_template.count,
                pot_decorations: None,
                source: Some(source),
                components: result_template.components,
                remaining_items: Vec::new(),
            });
        }

        if recipe.kind == SpecialRecipeKind::ShieldDecoration {
            let ingredient = |role: &str| {
                recipe
                    .ingredients
                    .iter()
                    .find(|(candidate, _)| *candidate == role)
                    .map(|(_, ingredient)| ingredient)
            };
            let (Some(banner_ingredient), Some(target_ingredient), Some(result_template)) = (
                ingredient("banner"),
                ingredient("target"),
                recipe.result.as_ref(),
            ) else {
                continue;
            };
            if count != 2 {
                continue;
            }

            let mut banner = None;
            let mut target = None;
            let mut valid = true;
            for slot in 0..inventory.size() {
                let stack = inventory.get_stack(slot);
                if stack.is_empty() {
                    continue;
                }
                if banner_ingredient.match_item(stack.item) {
                    if banner.is_some() || !stack.item.registry_key.ends_with("_banner") {
                        valid = false;
                        break;
                    }
                    banner = Some(stack);
                } else if target_ingredient.match_item(stack.item) {
                    if target.is_some()
                        || stack
                            .get_data_component::<BannerPatternsImpl>()
                            .is_some_and(|patterns| !patterns.layers.is_empty())
                    {
                        valid = false;
                        break;
                    }
                    target = Some(stack);
                } else {
                    valid = false;
                    break;
                }
            }
            let (Some(banner), Some(mut target)) = (banner, target) else {
                continue;
            };
            if !valid {
                continue;
            }

            let color_name = banner
                .item
                .registry_key
                .strip_suffix("_banner")
                .unwrap_or("white");
            let Some(color) = pumpkin_data::dye_color::DyeColor::by_name(color_name) else {
                continue;
            };
            let patterns = banner
                .get_data_component::<BannerPatternsImpl>()
                .cloned()
                .unwrap_or_default();
            target.set_data_component(patterns);
            target.set_data_component(BaseColorImpl {
                color: color.name().to_string(),
            });
            return Some(RecipeResult {
                item_id: result_template.id.to_string(),
                count: result_template.count,
                pot_decorations: None,
                source: Some(target),
                components: result_template.components,
                remaining_items: Vec::new(),
            });
        }

        if recipe.kind == SpecialRecipeKind::Imbue {
            let ingredient = |role: &str| {
                recipe
                    .ingredients
                    .iter()
                    .find(|(candidate, _)| *candidate == role)
                    .map(|(_, ingredient)| ingredient)
            };
            let (Some(source_ingredient), Some(material_ingredient), Some(result_template)) = (
                ingredient("source"),
                ingredient("material"),
                recipe.result.as_ref(),
            ) else {
                continue;
            };
            if inventory.get_width() != 3 || inventory.get_height() != 3 || count != 9 {
                continue;
            }

            let source = inventory.get_stack(4);
            if !source_ingredient.match_item(source.item) {
                continue;
            }
            let mut valid = true;
            for slot in 0..inventory.size() {
                if slot == 4 {
                    continue;
                }
                let stack = inventory.get_stack(slot);
                if stack.is_empty() || !material_ingredient.match_item(stack.item) {
                    valid = false;
                    break;
                }
            }
            let Some(contents) = source.get_data_component::<PotionContentsImpl>().cloned() else {
                continue;
            };
            if !valid {
                continue;
            }
            let item_id = result_template
                .id
                .strip_prefix("minecraft:")
                .unwrap_or(result_template.id);
            let result_item = pumpkin_data::item::Item::from_registry_key(item_id)
                .unwrap_or(&pumpkin_data::item::Item::AIR);
            let mut result_source = ItemStack::new(result_template.count, result_item);
            result_source.set_data_component(contents);
            return Some(RecipeResult {
                item_id: result_template.id.to_string(),
                count: result_template.count,
                pot_decorations: None,
                source: Some(result_source),
                components: result_template.components,
                remaining_items: Vec::new(),
            });
        }

        if recipe.kind == SpecialRecipeKind::MapExtending {
            let ingredient = |role: &str| {
                recipe
                    .ingredients
                    .iter()
                    .find(|(candidate, _)| *candidate == role)
                    .map(|(_, ingredient)| ingredient)
            };
            let (Some(map_ingredient), Some(material_ingredient)) =
                (ingredient("map"), ingredient("material"))
            else {
                continue;
            };
            if inventory.get_width() != 3 || inventory.get_height() != 3 || count != 9 {
                continue;
            }

            let map = inventory.get_stack(4);
            if !map_ingredient.match_item(map.item) {
                continue;
            }
            let Some(map_id) = map.get_data_component::<MapIdImpl>() else {
                continue;
            };
            let Some(scale) = provider.and_then(|provider| provider.get_map_scale(map_id.id))
            else {
                continue;
            };
            if scale >= 4 {
                continue;
            }

            let mut valid = true;
            for slot in 0..inventory.size() {
                if slot == 4 {
                    continue;
                }
                let stack = inventory.get_stack(slot);
                if stack.is_empty() || !material_ingredient.match_item(stack.item) {
                    valid = false;
                    break;
                }
            }
            if !valid {
                continue;
            }

            let mut map = map.clone();
            map.set_count(1);
            map.set_data_component(MapPostProcessingImpl::SCALE);
            return Some(RecipeResult {
                item_id: format!("minecraft:{}", map.item.registry_key),
                count: 1,
                pot_decorations: None,
                source: Some(map),
                components: &[],
                remaining_items: Vec::new(),
            });
        }

        if recipe.kind != SpecialRecipeKind::MapCloning {
            continue;
        }
        let input = recipe
            .ingredients
            .iter()
            .find(|(role, _)| *role == "input")
            .map(|(_, ingredient)| ingredient)?;
        let material = recipe
            .ingredients
            .iter()
            .find(|(role, _)| *role == "material")
            .map(|(_, ingredient)| ingredient)?;
        if let Some(result) = transmute_result(
            inventory,
            input,
            material,
            recipe.material_count.unwrap_or((1, 1)),
            recipe.result.as_ref(),
            recipe.add_material_count_to_result,
        ) {
            return Some(result);
        }
    }

    {
        for recipe in &dyn_recipes {
            if let DynamicRecipe::DecoratedPot(pot) = recipe
                && let Some(result) = dynamic_pot_result(inventory, count, pot)
            {
                return Some(result);
            }
            if let DynamicRecipe::Crafting(crafting) = recipe
                && let Some(result) = recipe_matches(
                    GenericRecipe::Dynamic(crafting),
                    input_height,
                    input_width,
                    top_x,
                    top_y,
                    count,
                    inventory,
                )
            {
                return Some(result);
            }
        }
    }

    None
}

/// Matches vanilla `DyedItemColor.applyDyes`, including its brightness normalization.
fn blend_dyed_color(original: Option<i32>, dyes: &[pumpkin_data::dye_color::DyeColor]) -> i32 {
    let mut red = 0i32;
    let mut green = 0i32;
    let mut blue = 0i32;
    let mut brightness = 0i32;
    let mut count = 0i32;
    if let Some(rgb) = original {
        let r = (rgb >> 16) & 0xff;
        let g = (rgb >> 8) & 0xff;
        let b = rgb & 0xff;
        red += r;
        green += g;
        blue += b;
        brightness += r.max(g).max(b);
        count += 1;
    }
    for dye in dyes {
        let rgb = dye.texture_diffuse_color() as i32;
        let r = (rgb >> 16) & 0xff;
        let g = (rgb >> 8) & 0xff;
        let b = rgb & 0xff;
        red += r;
        green += g;
        blue += b;
        brightness += r.max(g).max(b);
        count += 1;
    }
    let red = red / count;
    let green = green / count;
    let blue = blue / count;
    let average_brightness = brightness as f32 / count as f32;
    let max_component = red.max(green).max(blue) as f32;
    let red = (red as f32 * average_brightness / max_component) as i32;
    let green = (green as f32 * average_brightness / max_component) as i32;
    let blue = (blue as f32 * average_brightness / max_component) as i32;
    (red << 16) | (green << 8) | blue
}

impl ResultSlot {
    pub fn new(
        inventory: Arc<dyn RecipeInputInventory>,
        provider: Option<Arc<dyn RecipeProvider>>,
    ) -> Self {
        Self {
            inventory,
            id: AtomicU8::new(0),
            result: Arc::new(Mutex::new(ItemStack::EMPTY.clone())),
            recipe_provider: provider,
            remove_count: std::sync::atomic::AtomicI32::new(0),
        }
    }

    fn match_recipe(&self) -> Option<RecipeResult> {
        match_crafting_recipe(&*self.inventory, self.recipe_provider.as_deref())
    }

    fn refill_output(&self) -> ItemStack {
        let result = self.match_recipe().map_or_else(
            || ItemStack::EMPTY.clone(),
            |matched| matched.to_item_stack(),
        );
        *self
            .result
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = result.clone();
        result
    }
}

impl Slot for ResultSlot {
    fn get_inventory(&self) -> Arc<dyn Inventory> {
        self.inventory.clone()
    }
    fn get_index(&self) -> usize {
        999
    }
    fn set_id(&self, id: usize) {
        self.id.store(id as u8, Ordering::Relaxed);
    }
    fn on_quick_move_crafted(&self, _stack: ItemStack, _stack_prev: ItemStack) {
        self.refill_output();
    }
    fn on_take_item(&self, player: &dyn InventoryPlayer, stack: &ItemStack) {
        let recipe_remaining = self
            .match_recipe()
            .map_or_else(Vec::new, |recipe| recipe.remaining_items);
        // `CraftingRecipe.defaultCraftingReminder`: every ingredient's own crafting remainder (bucket, bottle ...);
        // recipes with their own remainder (banner duplication) replace the entry of that slot
        let mut remaining_items: Vec<(usize, ItemStack)> = Vec::new();
        for i in 0..self.inventory.size() {
            let ingredient = self.inventory.get_stack(i);
            if ingredient.is_empty() {
                continue;
            }
            if let Some((_, own)) = recipe_remaining.iter().find(|(slot, _)| *slot == i) {
                remaining_items.push((i, own.clone()));
            } else if let Some(rem) = ingredient.item.crafting_remainder {
                remaining_items.push((i, ItemStack::new(1, rem)));
            }
        }
        for (slot, own) in &recipe_remaining {
            if !remaining_items.iter().any(|(s, _)| s == slot) {
                remaining_items.push((*slot, own.clone()));
            }
        }
        let requested = self.remove_count.swap(0, Ordering::Relaxed);
        player.increment_stat(
            StatisticCategory::Crafted,
            stack.item.id as i32,
            if requested > 0 { requested } else { stack.item_count as i32 },
        );
        player.on_recipe_crafted(stack);
        for i in 0..self.inventory.size() {
            let ingredient = self.inventory.get_stack(i);
            if ingredient.is_empty() {
                continue;
            }
            let remainder = ingredient.crafting_remainder();
            self.inventory.remove_stack_specific(i, 1);
            let Some(remainder) = remainder else {
                continue;
            };

            let remaining = self.inventory.get_stack(i);
            if remaining.is_empty() {
                self.inventory.set_stack(i, remainder);
            } else if remaining.are_items_and_components_equal(&remainder) {
                let mut merged = remaining;
                merged.increment(remainder.item_count);
                self.inventory.set_stack(i, merged);
            } else {
                let mut leftover = remainder;
                if !player.get_inventory().insert_stack_anywhere(&mut leftover) {
                    player.drop_item(leftover, false);
                }
            }
        }
        for (slot, mut remaining) in remaining_items {
            let current = self.inventory.get_stack(slot);
            if current.is_empty() {
                self.inventory.set_stack(slot, remaining);
            } else if current.are_items_and_components_equal(&remaining) {
                let count = current.item_count.saturating_add(remaining.item_count);
                let max_count = current.get_max_stack_size();
                if count <= max_count {
                    let mut restored = current;
                    restored.set_count(count);
                    self.inventory.set_stack(slot, restored);
                } else {
                    remaining.set_count(count - max_count);
                    let mut restored = current;
                    restored.set_count(max_count);
                    self.inventory.set_stack(slot, restored);
                    let inventory = player.get_inventory();
                    inventory.insert_stack_anywhere(&mut remaining);
                    if !remaining.is_empty() {
                        player.drop_item(remaining, false);
                    }
                }
            } else {
                let inventory = player.get_inventory();
                inventory.insert_stack_anywhere(&mut remaining);
                if !remaining.is_empty() {
                    player.drop_item(remaining, false);
                }
            }
        }
        self.mark_dirty();
        // vanilla recomputes the result synchronously on every grid change (repeat-craft loops depend on it)
        self.refill_output();
    }
    fn can_insert(&self, _stack: &ItemStack) -> bool {
        false
    }
    fn get_stack(&self) -> ItemStack {
        self.result
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
    fn get_cloned_stack(&self) -> ItemStack {
        self.result
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
    fn has_stack(&self) -> bool {
        !self
            .result
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_empty()
    }
    fn set_stack(&self, _stack: ItemStack) {
        self.refill_output();
    }
    fn set_stack_prev(&self, _stack: ItemStack, _previous_stack: ItemStack) {
        self.refill_output();
    }
    fn mark_dirty(&self) {
        self.inventory.mark_dirty();
    }
    fn get_max_item_count(&self) -> u8 {
        let mut count = u8::MAX;
        for i in 0..self.inventory.size() {
            let slot = self.inventory.get_stack(i);
            if !slot.is_empty() {
                count = count.min(slot.item_count);
            }
        }
        count
    }
    fn take_stack(&self, amount: u8) -> ItemStack {
        if self.has_stack() {
            let have = self.get_stack().item_count as i32;
            self.remove_count
                .fetch_add(i32::from(amount).min(have), Ordering::Relaxed);
            self.result
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clone()
        } else {
            ItemStack::EMPTY.clone()
        }
    }
}

impl ScreenHandlerListener for ResultSlot {
    fn on_slot_update(&self, screen_handler: &ScreenHandlerBehaviour, slot: u8, _stack: ItemStack) {
        if (0..=(self.inventory.get_width() * self.inventory.get_height()))
            .contains(&(slot as usize))
        {
            let result = self.refill_output();
            let next_revision = screen_handler.next_revision();
            if let Some(sync_handler) = screen_handler.sync_handler.as_ref() {
                sync_handler.update_slot(screen_handler, 0, &result, next_revision);
            }
        }
    }
}

pub trait CraftingScreenHandler<I: RecipeInputInventory>:
    RecipeFinderScreenHandler + ScreenHandler
{
    fn add_recipe_slots(
        &mut self,
        crafing_inventory: Arc<dyn RecipeInputInventory>,
        provider: Option<Arc<dyn RecipeProvider>>,
    ) {
        let result_slot = Arc::new(ResultSlot::new(crafing_inventory.clone(), provider));
        self.add_slot(result_slot.clone());
        let width = crafing_inventory.get_width();
        let height = crafing_inventory.get_height();
        for i in 0..width {
            for j in 0..height {
                let input_slot = NormalSlot::new(crafing_inventory.clone(), j + i * width);
                self.add_slot(Arc::new(input_slot));
            }
        }
        self.add_listener(result_slot);
    }
}

pub struct CraftingTableScreenHandler {
    behaviour: ScreenHandlerBehaviour,
    crafting_inventory: Arc<dyn RecipeInputInventory>,
}

impl CraftingTableScreenHandler {
    pub fn new(
        sync_id: u8,
        player_inventory: &Arc<PlayerInventory>,
        provider: Option<Arc<dyn RecipeProvider>>,
    ) -> Self {
        let crafting_inventory: Arc<dyn RecipeInputInventory> =
            Arc::new(CraftingInventory::new(3, 3));
        let mut crafting_table_handler = Self {
            behaviour: ScreenHandlerBehaviour::new(sync_id, Some(WindowType::Crafting)),
            crafting_inventory: crafting_inventory.clone(),
        };
        crafting_table_handler.add_recipe_slots(crafting_inventory, provider);
        let player_inventory: Arc<dyn Inventory> = player_inventory.clone();
        crafting_table_handler.add_player_slots(&player_inventory);
        crafting_table_handler
    }
}

impl RecipeFinderScreenHandler for CraftingTableScreenHandler {}

impl ScreenHandler for CraftingTableScreenHandler {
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
        self.drop_inventory(player, self.crafting_inventory.clone());
    }
    fn quick_move(&mut self, player: &dyn InventoryPlayer, slot_index: i32) -> ItemStack {
        let slot = self.get_behaviour().slots[slot_index as usize].clone();
        if slot.has_stack() {
            let mut slot_stack = slot.get_stack();
            let stack_prev = slot_stack.clone();
            if slot_index == 0 {
                if slot_stack
                    .get_data_component::<MapPostProcessingImpl>()
                    .is_some_and(|marker| marker.processing.is_some())
                {
                    let has_empty_slot = (10..46).any(|index| {
                        let target = self.get_behaviour().slots[index as usize].clone();
                        target.get_stack().is_empty() && target.can_insert(&slot_stack)
                    });
                    if !has_empty_slot {
                        return ItemStack::EMPTY.clone();
                    }
                    player.on_crafted_item(&mut slot_stack);
                }
                if !self.insert_item(&mut slot_stack, 10, 46, true) {
                    return ItemStack::EMPTY.clone();
                }
            } else if (1..=9).contains(&slot_index) {
                if !self.insert_item(&mut slot_stack, 10, 46, false) {
                    return ItemStack::EMPTY.clone();
                }
            } else if (10..46).contains(&slot_index) {
                if !self.insert_item(&mut slot_stack, 1, 10, false) {
                    if slot_index < 37 {
                        if !self.insert_item(&mut slot_stack, 37, 46, false) {
                            return ItemStack::EMPTY.clone();
                        }
                    } else if !self.insert_item(&mut slot_stack, 10, 37, false) {
                        return ItemStack::EMPTY.clone();
                    }
                }
            } else if !self.insert_item(&mut slot_stack, 10, 46, false) {
                return ItemStack::EMPTY.clone();
            }
            let stack = slot_stack.clone();
            drop(slot_stack);
            if stack.is_empty() {
                slot.set_stack_prev(ItemStack::EMPTY.clone(), stack_prev.clone());
            } else {
                slot.mark_dirty();
            }
            if stack.item_count == stack_prev.item_count {
                return ItemStack::EMPTY.clone();
            }

            let mut taken_stack = stack_prev.clone();
            taken_stack.set_count(stack_prev.item_count - stack.item_count);
            slot.on_take_item(player, &taken_stack);

            if slot_index == 0 {
                slot.on_quick_move_crafted(stack.clone(), stack_prev.clone());
                if !stack.is_empty() {
                    player.drop_item(stack, false);
                }
            }
            return stack_prev;
        }
        ItemStack::EMPTY.clone()
    }
}

impl CraftingScreenHandler<CraftingInventory> for CraftingTableScreenHandler {}

#[cfg(test)]
mod matching_tests {
    use super::{match_crafting_recipe, perfect_matching};
    use crate::crafting::crafting_inventory::CraftingInventory;
    use crate::crafting::recipe_provider::RecipeProvider;
    use crate::inventory::Inventory;
    use pumpkin_data::data_component_impl::{
        BannerPatternLayer, BannerPatternsImpl, BaseColorImpl, DyeImpl, FireworkExplosionImpl,
        FireworkExplosionShape, FireworksImpl, MapIdImpl, MapPostProcessing, MapPostProcessingImpl,
        PotionContentsImpl, WrittenBookContentImpl,
    };
    use pumpkin_data::dye_color::DyeColor;
    use pumpkin_data::item::Item;
    use pumpkin_data::item_stack::ItemStack;
    use pumpkin_util::text::TextComponent;

    struct MapScaleProvider {
        map_id: i32,
        scale: i8,
    }

    impl RecipeProvider for MapScaleProvider {
        fn get_dynamic_recipes(&self) -> Vec<pumpkin_protocol::codec::recipe::DynamicRecipe> {
            Vec::new()
        }

        fn get_map_scale(&self, map_id: i32) -> Option<i8> {
            (map_id == self.map_id).then_some(self.scale)
        }
    }

    #[test]
    fn matching_is_not_first_fit() {
        // stack 0 fits both ingredients, stack 1 only ingredient 0: first-fit would fail.
        assert!(perfect_matching(&[vec![true, true], vec![true, false]], 2));
        assert!(!perfect_matching(
            &[vec![true, false], vec![true, false]],
            2
        ));
        assert!(!perfect_matching(&[vec![true, true]], 2));
    }

    #[test]
    fn written_book_cloning_increments_generation_and_counts_material_stacks() {
        let inventory = CraftingInventory::new(2, 2);
        let mut source = ItemStack::new(1, &Item::WRITTEN_BOOK);
        source.set_data_component(WrittenBookContentImpl {
            title: "Title".to_string(),
            author: "Author".to_string(),
            generation: 0,
            pages: vec![TextComponent::text("page")],
        });
        inventory.set_stack(0, source);
        inventory.set_stack(1, ItemStack::new(64, &Item::WRITABLE_BOOK));
        inventory.set_stack(2, ItemStack::new(1, &Item::WRITABLE_BOOK));

        let result = match_crafting_recipe(&inventory, None)
            .unwrap()
            .to_item_stack();
        assert_eq!(result.item.id, Item::WRITTEN_BOOK.id);
        assert_eq!(result.item_count, 2);
        assert_eq!(
            result
                .get_data_component::<WrittenBookContentImpl>()
                .unwrap()
                .generation,
            1
        );
    }

    #[test]
    fn written_book_cloning_rejects_generation_two_and_unrelated_items() {
        let inventory = CraftingInventory::new(2, 2);
        let mut source = ItemStack::new(1, &Item::WRITTEN_BOOK);
        source.set_data_component(WrittenBookContentImpl {
            title: "Title".to_string(),
            author: "Author".to_string(),
            generation: 2,
            pages: vec![TextComponent::text("page")],
        });
        inventory.set_stack(0, source);
        inventory.set_stack(1, ItemStack::new(1, &Item::WRITABLE_BOOK));
        assert!(match_crafting_recipe(&inventory, None).is_none());

        let mut source = ItemStack::new(1, &Item::WRITTEN_BOOK);
        source.set_data_component(WrittenBookContentImpl {
            title: "Title".to_string(),
            author: "Author".to_string(),
            generation: 0,
            pages: vec![TextComponent::text("page")],
        });
        inventory.set_stack(0, source);
        inventory.set_stack(2, ItemStack::new(1, &Item::DIAMOND));
        assert!(match_crafting_recipe(&inventory, None).is_none());
    }

    #[test]
    fn banner_duplication_preserves_patterned_banner_and_returns_its_remainder() {
        let inventory = CraftingInventory::new(2, 2);
        let mut patterned = ItemStack::new(1, &Item::WHITE_BANNER);
        patterned.set_data_component(BannerPatternsImpl {
            layers: vec![BannerPatternLayer {
                pattern: "minecraft:stripe_bottom".to_string(),
                color: DyeColor::Red,
            }],
        });
        inventory.set_stack(0, patterned);
        inventory.set_stack(1, ItemStack::new(1, &Item::WHITE_BANNER));

        let result = match_crafting_recipe(&inventory, None).unwrap();
        let output = result.to_item_stack();
        assert_eq!(output.item.id, Item::WHITE_BANNER.id);
        assert_eq!(output.item_count, 1);
        assert_eq!(
            output
                .get_data_component::<BannerPatternsImpl>()
                .unwrap()
                .layers
                .len(),
            1
        );
        assert_eq!(result.remaining_items.len(), 1);
        assert_eq!(result.remaining_items[0].0, 0);
        assert_eq!(result.remaining_items[0].1.item_count, 1);

        inventory.set_stack(1, ItemStack::new(1, &Item::BLUE_BANNER));
        assert!(match_crafting_recipe(&inventory, None).is_none());

        inventory.set_stack(1, ItemStack::new(1, &Item::WHITE_BANNER));
        inventory.set_stack(0, {
            let mut overlaid = ItemStack::new(1, &Item::WHITE_BANNER);
            overlaid.set_data_component(BannerPatternsImpl {
                layers: vec![
                    BannerPatternLayer {
                        pattern: "minecraft:stripe_bottom".to_string(),
                        color: DyeColor::Red,
                    };
                    7
                ],
            });
            overlaid
        });
        assert!(match_crafting_recipe(&inventory, None).is_none());
    }

    #[test]
    fn firework_rocket_crafting_sets_flight_and_copies_star_explosion() {
        let inventory = CraftingInventory::new(2, 2);
        inventory.set_stack(0, ItemStack::new(1, &Item::PAPER));
        inventory.set_stack(1, ItemStack::new(1, &Item::GUNPOWDER));
        inventory.set_stack(2, ItemStack::new(1, &Item::GUNPOWDER));
        let mut star = ItemStack::new(1, &Item::FIREWORK_STAR);
        star.set_data_component(FireworkExplosionImpl::new(
            FireworkExplosionShape::LargeBall,
            vec![0x12_3456],
            vec![],
            true,
            false,
        ));
        inventory.set_stack(3, star);

        let result = match_crafting_recipe(&inventory, None)
            .unwrap()
            .to_item_stack();
        assert_eq!(result.item.id, Item::FIREWORK_ROCKET.id);
        assert_eq!(result.item_count, 3);
        let fireworks = result.get_data_component::<FireworksImpl>().unwrap();
        assert_eq!(fireworks.flight_duration, 2);
        assert_eq!(fireworks.explosions.len(), 1);
        assert_eq!(
            fireworks.explosions[0].shape,
            FireworkExplosionShape::LargeBall
        );
        assert_eq!(fireworks.explosions[0].colors, [0x12_3456]);

        inventory.set_stack(2, ItemStack::new(1, &Item::DIAMOND));
        assert!(match_crafting_recipe(&inventory, None).is_none());
    }

    #[test]
    fn firework_star_crafting_builds_explosion_component() {
        let inventory = CraftingInventory::new(3, 3);
        inventory.set_stack(0, ItemStack::new(1, &Item::GUNPOWDER));
        let mut dye = ItemStack::new(1, &Item::RED_DYE);
        dye.set_data_component(DyeImpl {
            color: DyeColor::Red,
        });
        inventory.set_stack(1, dye);
        inventory.set_stack(2, ItemStack::new(1, &Item::FEATHER));
        inventory.set_stack(3, ItemStack::new(1, &Item::DIAMOND));
        inventory.set_stack(4, ItemStack::new(1, &Item::GLOWSTONE_DUST));

        let result = match_crafting_recipe(&inventory, None)
            .unwrap()
            .to_item_stack();
        assert_eq!(result.item.id, Item::FIREWORK_STAR.id);
        let explosion = result
            .get_data_component::<FireworkExplosionImpl>()
            .unwrap();
        assert_eq!(explosion.shape, FireworkExplosionShape::Burst);
        assert_eq!(explosion.colors, [DyeColor::Red.firework_color() as i32]);
        assert!(explosion.has_trail);
        assert!(explosion.has_twinkle);

        inventory.set_stack(5, ItemStack::new(1, &Item::FIRE_CHARGE));
        assert!(match_crafting_recipe(&inventory, None).is_none());
    }

    #[test]
    fn firework_star_fade_adds_colors_and_preserves_existing_explosion() {
        let inventory = CraftingInventory::new(2, 2);
        let mut star = ItemStack::new(1, &Item::FIREWORK_STAR);
        star.set_data_component(FireworkExplosionImpl::new(
            FireworkExplosionShape::Creeper,
            vec![0x00_1122],
            Vec::new(),
            true,
            true,
        ));
        inventory.set_stack(0, star);
        let mut dye = ItemStack::new(1, &Item::BLUE_DYE);
        dye.set_data_component(DyeImpl {
            color: DyeColor::Blue,
        });
        inventory.set_stack(1, dye);

        let result = match_crafting_recipe(&inventory, None)
            .unwrap()
            .to_item_stack();
        let explosion = result
            .get_data_component::<FireworkExplosionImpl>()
            .unwrap();
        assert_eq!(explosion.shape, FireworkExplosionShape::Creeper);
        assert_eq!(explosion.colors, [0x00_1122]);
        assert_eq!(
            explosion.fade_colors,
            [DyeColor::Blue.firework_color() as i32]
        );
        assert!(explosion.has_trail);
        assert!(explosion.has_twinkle);
    }

    #[test]
    fn shield_decoration_copies_banner_patterns_and_base_color() {
        let inventory = CraftingInventory::new(2, 2);
        let mut banner = ItemStack::new(1, &Item::RED_BANNER);
        banner.set_data_component(BannerPatternsImpl {
            layers: vec![BannerPatternLayer {
                pattern: "minecraft:stripe_bottom".to_string(),
                color: DyeColor::Blue,
            }],
        });
        inventory.set_stack(0, banner);
        inventory.set_stack(1, ItemStack::new(1, &Item::SHIELD));

        let result = match_crafting_recipe(&inventory, None)
            .unwrap()
            .to_item_stack();
        assert_eq!(result.item.id, Item::SHIELD.id);
        assert_eq!(
            result.get_data_component::<BaseColorImpl>().unwrap().color,
            "red"
        );
        assert_eq!(
            result
                .get_data_component::<BannerPatternsImpl>()
                .unwrap()
                .layers[0]
                .pattern,
            "minecraft:stripe_bottom"
        );

        let mut decorated_shield = ItemStack::new(1, &Item::SHIELD);
        decorated_shield.set_data_component(BannerPatternsImpl {
            layers: vec![BannerPatternLayer {
                pattern: "minecraft:stripe_top".to_string(),
                color: DyeColor::Blue,
            }],
        });
        inventory.set_stack(1, decorated_shield);
        assert!(match_crafting_recipe(&inventory, None).is_none());
    }

    #[test]
    fn imbue_recipe_transfers_lingering_potion_contents_to_tipped_arrows() {
        let inventory = CraftingInventory::new(3, 3);
        let mut potion = ItemStack::new(1, &Item::LINGERING_POTION);
        let contents = PotionContentsImpl {
            potion_id: Some(1),
            custom_color: Some(0x12_3456),
            custom_effects: Vec::new(),
            custom_name: None,
        };
        potion.set_data_component(contents.clone());
        inventory.set_stack(4, potion);
        for slot in [0, 1, 2, 3, 5, 6, 7, 8] {
            inventory.set_stack(slot, ItemStack::new(1, &Item::ARROW));
        }

        let result = match_crafting_recipe(&inventory, None)
            .unwrap()
            .to_item_stack();
        assert_eq!(result.item.id, Item::TIPPED_ARROW.id);
        assert_eq!(result.item_count, 8);
        assert_eq!(
            result.get_data_component::<PotionContentsImpl>().unwrap(),
            &contents
        );

        inventory.set_stack(4, ItemStack::new(1, &Item::ARROW));
        inventory.set_stack(0, ItemStack::new(1, &Item::LINGERING_POTION));
        assert!(match_crafting_recipe(&inventory, None).is_none());
    }

    #[test]
    fn repair_item_combines_durability_and_keeps_only_curses() {
        use pumpkin_data::data_component_impl::{DamageImpl, EnchantmentsImpl, MaxDamageImpl};
        use pumpkin_data::enchantment::Enchantment;
        use std::borrow::Cow;

        let inventory = CraftingInventory::new(3, 3);
        let mut first = ItemStack::new(1, &Item::DIAMOND_PICKAXE);
        first.set_data_component(MaxDamageImpl { max_damage: 100 });
        first.set_data_component(DamageImpl { damage: 80 });
        first.set_data_component(EnchantmentsImpl {
            enchantment: Cow::Owned(vec![
                (&Enchantment::MENDING, 1),
                (&Enchantment::VANISHING_CURSE, 1),
            ]),
        });
        let mut second = ItemStack::new(1, &Item::DIAMOND_PICKAXE);
        second.set_data_component(MaxDamageImpl { max_damage: 120 });
        second.set_data_component(DamageImpl { damage: 60 });
        inventory.set_stack(1, first);
        inventory.set_stack(7, second);

        let result = match_crafting_recipe(&inventory, None)
            .unwrap()
            .to_item_stack();
        assert_eq!(result.item, &Item::DIAMOND_PICKAXE);
        assert_eq!(result.get_max_damage(), Some(120));
        assert_eq!(result.get_damage(), 34);
        let enchantments = result.get_data_component::<EnchantmentsImpl>().unwrap();
        assert_eq!(enchantments.enchantment.len(), 1);
        assert!(enchantments.enchantment[0].0 == &Enchantment::VANISHING_CURSE);
        assert_eq!(enchantments.enchantment[0].1, 1);

        // Vanilla rejects stacks containing more than one item.
        inventory.set_stack(7, ItemStack::new(2, &Item::DIAMOND_PICKAXE));
        assert!(match_crafting_recipe(&inventory, None).is_none());
    }

    #[test]
    fn dye_recipe_blends_target_color_and_copies_target_components() {
        use pumpkin_data::data_component_impl::DyedColorImpl;

        let inventory = CraftingInventory::new(3, 3);
        let mut boots = ItemStack::new(1, &Item::LEATHER_BOOTS);
        boots.set_data_component(DyedColorImpl { rgb: 0x00_00ff00 });
        boots.set_data_component(pumpkin_data::data_component_impl::CustomNameImpl {
            name: pumpkin_util::text::TextComponent::text("kept"),
        });
        inventory.set_stack(0, boots);
        inventory.set_stack(1, ItemStack::new(1, &Item::RED_DYE));
        inventory.set_stack(2, ItemStack::new(1, &Item::BLUE_DYE));

        let result = match_crafting_recipe(&inventory, None)
            .unwrap()
            .to_item_stack();
        assert_eq!(result.item, &Item::LEATHER_BOOTS);
        assert_eq!(
            result.get_data_component::<DyedColorImpl>().unwrap().rgb,
            0x00_7fc870
        );
        assert!(
            result
                .get_data_component::<pumpkin_data::data_component_impl::CustomNameImpl>()
                .is_some()
        );

        inventory.set_stack(3, ItemStack::new(1, &Item::DIAMOND));
        assert!(match_crafting_recipe(&inventory, None).is_none());
    }

    #[test]
    fn map_extending_requires_map_data_below_maximum_scale() {
        let inventory = CraftingInventory::new(3, 3);
        let mut map = ItemStack::new(1, &Item::FILLED_MAP);
        map.set_data_component(MapIdImpl { id: 42 });
        inventory.set_stack(4, map);
        for slot in [0, 1, 2, 3, 5, 6, 7, 8] {
            inventory.set_stack(slot, ItemStack::new(1, &Item::PAPER));
        }

        let scale_three = MapScaleProvider {
            map_id: 42,
            scale: 3,
        };
        let result = match_crafting_recipe(&inventory, Some(&scale_three))
            .unwrap()
            .to_item_stack();
        assert_eq!(result.item, &Item::FILLED_MAP);
        assert_eq!(result.item_count, 1);
        assert_eq!(result.get_data_component::<MapIdImpl>().unwrap().id, 42);
        assert_eq!(
            result
                .get_data_component::<MapPostProcessingImpl>()
                .unwrap()
                .processing,
            Some(MapPostProcessing::Scale)
        );

        let scale_four = MapScaleProvider {
            map_id: 42,
            scale: 4,
        };
        assert!(match_crafting_recipe(&inventory, Some(&scale_four)).is_none());
        let wrong_map_id = MapScaleProvider {
            map_id: 43,
            scale: 3,
        };
        assert!(match_crafting_recipe(&inventory, Some(&wrong_map_id)).is_none());
        assert!(match_crafting_recipe(&inventory, None).is_none());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pumpkin_data::data_component_impl::EquipmentSlot;
    use pumpkin_data::item::Item;
    use pumpkin_data::sound::Sound;
    use pumpkin_protocol::java::client::play::{
        CSetContainerContent, CSetContainerProperty, CSetContainerSlot, CSetCursorItem,
        CSetPlayerInventory, CSetSelectedSlot,
    };
    use pumpkin_protocol::java::server::play::SlotActionType;

    use crate::entity_equipment::EntityEquipment;
    use crate::screen_handler::InventoryPlayer;

    struct TestPlayer {
        inventory: Arc<PlayerInventory>,
        drops: Mutex<Vec<ItemStack>>,
    }

    impl TestPlayer {
        fn new(inventory: Arc<PlayerInventory>) -> Self {
            Self {
                inventory,
                drops: Mutex::new(Vec::new()),
            }
        }
    }

    impl InventoryPlayer for TestPlayer {
        fn as_any(&self) -> &dyn Any {
            self
        }

        fn drop_item(&self, item: ItemStack, _retain_ownership: bool) {
            self.drops
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(item);
        }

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

        fn award_experience(&self, _amount: i32) {}

        fn increment_stat(&self, _category: StatisticCategory, _stat_id: i32, _amount: i32) {}

        fn play_block_sound(&self, _sound: Sound, _pitch: f32) {}
    }

    fn test_handler() -> (CraftingTableScreenHandler, Arc<PlayerInventory>, TestPlayer) {
        let player_inventory = Arc::new(PlayerInventory::new(
            Arc::new(Mutex::new(EntityEquipment::new())),
            Arc::new(rustc_hash::FxHashMap::default()),
        ));
        let player = TestPlayer::new(player_inventory.clone());
        let handler = CraftingTableScreenHandler::new(1, &player_inventory, None);
        (handler, player_inventory, player)
    }

    fn set_slot(handler: &CraftingTableScreenHandler, slot: usize, stack: ItemStack) {
        handler.get_behaviour().slots[slot].set_stack(stack);
    }

    fn grid_stack(handler: &CraftingTableScreenHandler, slot: usize) -> ItemStack {
        handler.get_behaviour().slots[slot].get_stack()
    }

    fn refresh_result(handler: &CraftingTableScreenHandler) {
        handler.get_behaviour().slots[0].set_stack(ItemStack::EMPTY.clone());
    }

    fn place_cake(handler: &CraftingTableScreenHandler) {
        for slot in 1..=3 {
            set_slot(handler, slot, ItemStack::new(1, &Item::MILK_BUCKET));
        }
        set_slot(handler, 4, ItemStack::new(1, &Item::SUGAR));
        set_slot(handler, 5, ItemStack::new(1, &Item::EGG));
        set_slot(handler, 6, ItemStack::new(1, &Item::SUGAR));
        for slot in 7..=9 {
            set_slot(handler, slot, ItemStack::new(1, &Item::WHEAT));
        }
    }

    fn mace_result(grid_size: u8, top_slot: usize) -> Option<String> {
        let inventory = CraftingInventory::new(grid_size, grid_size);
        inventory.set_stack(top_slot, ItemStack::new(1, &Item::HEAVY_CORE));
        inventory.set_stack(
            top_slot + usize::from(grid_size),
            ItemStack::new(1, &Item::BREEZE_ROD),
        );
        match_crafting_recipe(&inventory, None).map(|result| result.item_id)
    }

    #[test]
    fn padded_shaped_recipe_matches_in_any_column() {
        for (grid_size, top_slot) in [(2, 0), (2, 1), (3, 0), (3, 1), (3, 5)] {
            assert_eq!(
                mace_result(grid_size, top_slot).as_deref(),
                Some("minecraft:mace"),
                "grid {grid_size}x{grid_size}, top slot {top_slot}"
            );
        }
    }

    #[test]
    fn taking_cake_returns_empty_buckets_and_consumes_other_ingredients() {
        let (mut handler, _, player) = test_handler();
        place_cake(&handler);
        refresh_result(&handler);
        assert_eq!(grid_stack(&handler, 0).item.id, Item::CAKE.id);

        handler.on_slot_click(0, 0, SlotActionType::Pickup, &player);

        for slot in 1..=3 {
            assert_eq!(grid_stack(&handler, slot).item.id, Item::BUCKET.id);
        }
        for slot in 4..=9 {
            assert!(grid_stack(&handler, slot).is_empty());
        }
    }

    #[test]
    fn taking_honey_block_returns_glass_bottles() {
        let (mut handler, _, player) = test_handler();
        for slot in [1, 2, 4, 5] {
            set_slot(&handler, slot, ItemStack::new(1, &Item::HONEY_BOTTLE));
        }
        refresh_result(&handler);
        assert_eq!(grid_stack(&handler, 0).item.id, Item::HONEY_BLOCK.id);

        handler.on_slot_click(0, 0, SlotActionType::Pickup, &player);

        for slot in [1, 2, 4, 5] {
            assert_eq!(grid_stack(&handler, slot).item.id, Item::GLASS_BOTTLE.id);
        }
    }

    #[test]
    fn taking_sugar_returns_the_honey_bottle_remainder() {
        let (mut handler, _, player) = test_handler();
        set_slot(&handler, 1, ItemStack::new(1, &Item::HONEY_BOTTLE));
        refresh_result(&handler);
        assert_eq!(grid_stack(&handler, 0).item.id, Item::SUGAR.id);

        handler.on_slot_click(0, 0, SlotActionType::Pickup, &player);

        assert_eq!(grid_stack(&handler, 1).item.id, Item::GLASS_BOTTLE.id);
    }

    #[test]
    fn taking_a_recipe_without_remainders_still_consumes_the_grid() {
        let (mut handler, _, player) = test_handler();
        set_slot(&handler, 1, ItemStack::new(1, &Item::OAK_LOG));
        refresh_result(&handler);
        assert_eq!(grid_stack(&handler, 0).item.id, Item::OAK_PLANKS.id);

        handler.on_slot_click(0, 0, SlotActionType::Pickup, &player);

        assert!(grid_stack(&handler, 1).is_empty());
    }

    #[test]
    fn occupied_input_slot_drops_the_remainder() {
        let (mut handler, player_inventory, player) = test_handler();
        place_cake(&handler);
        set_slot(&handler, 1, ItemStack::new(2, &Item::MILK_BUCKET));
        for slot in 0..player_inventory.size() {
            player_inventory.set_stack(slot, ItemStack::new(64, &Item::DIRT));
        }
        refresh_result(&handler);

        handler.on_slot_click(0, 0, SlotActionType::Pickup, &player);

        let milk = grid_stack(&handler, 1);
        assert_eq!(milk.item.id, Item::MILK_BUCKET.id);
        assert_eq!(milk.item_count, 1);
        let drops = player
            .drops
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        assert_eq!(drops.len(), 1);
        assert_eq!(drops[0].item.id, Item::BUCKET.id);
    }

    #[test]
    fn shift_clicking_the_result_returns_remainders() {
        let (mut handler, _, player) = test_handler();
        place_cake(&handler);
        refresh_result(&handler);

        handler.on_slot_click(0, 0, SlotActionType::QuickMove, &player);

        for slot in 1..=3 {
            assert_eq!(grid_stack(&handler, slot).item.id, Item::BUCKET.id);
        }
    }
}
