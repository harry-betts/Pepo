use pumpkin_data::item::Item;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::recipes::RecipeIngredientTypes;
use pumpkin_inventory::player::player_inventory::PlayerInventory;
use pumpkin_protocol::codec::recipe::{DynamicRecipe, OwnedRecipeIngredient};

#[must_use]
pub fn displayable_dynamic_recipes(recipes: &[DynamicRecipe]) -> Vec<&DynamicRecipe> {
    recipes
        .iter()
        .filter(|recipe| {
            matches!(
                recipe,
                DynamicRecipe::Crafting(_) | DynamicRecipe::Cooking(_)
            )
        })
        .collect()
}

#[derive(Clone, Copy)]
pub enum GenericIngredient<'a> {
    Vanilla(&'a RecipeIngredientTypes),
    Dynamic(&'a OwnedRecipeIngredient),
}

impl GenericIngredient<'_> {
    #[must_use]
    pub fn match_item(&self, item: &Item) -> bool {
        match self {
            Self::Vanilla(v) => v.match_item(item),
            Self::Dynamic(d) => d.match_item(item),
        }
    }
}

fn allocate_ingredients(
    ingredients: &[GenericIngredient<'_>],
    stacks: &[ItemStack],
    craft_count: u8,
) -> Option<Vec<ItemStack>> {
    if craft_count == 0 {
        return None;
    }

    // A crafting slot must contain one stackable item/component combination.
    // Keep those groups separate so a tag or one-of ingredient cannot merge
    // unrelated variants into an invalid stack.
    let mut groups: Vec<(ItemStack, u32)> = Vec::new();
    for stack in stacks.iter().filter(|stack| !stack.is_empty()) {
        if let Some((_, count)) = groups
            .iter_mut()
            .find(|(representative, _)| representative.are_items_and_components_equal(stack))
        {
            *count += u32::from(stack.item_count);
        } else {
            groups.push((stack.clone(), u32::from(stack.item_count)));
        }
    }

    let capacities: Vec<usize> = groups
        .iter()
        .map(|(stack, count)| {
            if craft_count > stack.get_max_stack_size() {
                0
            } else {
                (*count / u32::from(craft_count)) as usize
            }
        })
        .collect();
    let candidates: Vec<Vec<usize>> = ingredients
        .iter()
        .map(|ingredient| {
            groups
                .iter()
                .enumerate()
                .filter_map(|(index, (stack, _))| {
                    (capacities[index] > 0 && ingredient.match_item(stack.item)).then_some(index)
                })
                .collect()
        })
        .collect();
    if candidates.iter().any(Vec::is_empty) {
        return None;
    }

    // Assign the most constrained ingredients first. The augmenting search
    // can move earlier choices when overlapping ingredients need the same
    // inventory group (for example, a shared wood tag plus an oak-only slot).
    let mut order: Vec<usize> = (0..ingredients.len()).collect();
    order.sort_by_key(|index| candidates[*index].len());
    let mut assignments = vec![None; ingredients.len()];

    #[expect(
        clippy::items_after_statements,
        reason = "the helper sits next to its only use"
    )]
    fn assign(
        ingredient: usize,
        candidates: &[Vec<usize>],
        capacities: &[usize],
        assignments: &mut [Option<usize>],
        visited_groups: &mut [bool],
    ) -> bool {
        for &group in &candidates[ingredient] {
            if visited_groups[group] {
                continue;
            }
            visited_groups[group] = true;

            let occupants: Vec<usize> = assignments
                .iter()
                .enumerate()
                .filter_map(|(index, assigned)| (*assigned == Some(group)).then_some(index))
                .collect();
            if occupants.len() < capacities[group]
                || occupants
                    .into_iter()
                    .any(|other| assign(other, candidates, capacities, assignments, visited_groups))
            {
                assignments[ingredient] = Some(group);
                return true;
            }
        }
        false
    }

    for ingredient in order {
        if !assign(
            ingredient,
            &candidates,
            &capacities,
            &mut assignments,
            &mut vec![false; groups.len()],
        ) {
            return None;
        }
    }

    assignments
        .into_iter()
        .map(|group| group.map(|index| groups[index].0.clone()))
        .collect()
}

pub fn take_n_ingredient(
    inventory: &PlayerInventory,
    exemplar: &ItemStack,
    count: u8,
) -> ItemStack {
    let mut taken = 0u8;
    let mut result: Option<ItemStack> = None;

    let mut main_inventory = inventory
        .main_inventory
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    for stack in main_inventory.iter_mut() {
        if !stack.is_empty() && stack.are_items_and_components_equal(exemplar) {
            let to_take = (count - taken).min(stack.item_count);
            let sub_stack = stack.split(to_take);
            taken += sub_stack.item_count;

            match &mut result {
                None => result = Some(sub_stack),
                Some(r) => r.item_count += sub_stack.item_count,
            }

            if taken >= count {
                break;
            }
        }
    }
    result.unwrap_or_else(|| ItemStack::EMPTY.clone())
}

pub fn compute_biggest_craftable(
    ingredients: &[GenericIngredient<'_>],
    inventory: &PlayerInventory,
) -> u8 {
    let main_inventory = inventory
        .main_inventory
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);

    for amount in (1u8..=64).rev() {
        if allocate_ingredients(ingredients, main_inventory.as_slice(), amount).is_some() {
            return amount;
        }
    }
    0
}

pub fn select_craft_ingredients(
    ingredients: &[GenericIngredient<'_>],
    inventory: &PlayerInventory,
    craft_count: u8,
) -> Option<Vec<ItemStack>> {
    let main_inventory = inventory
        .main_inventory
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    allocate_ingredients(ingredients, main_inventory.as_slice(), craft_count)
}

/// Like [`compute_biggest_craftable`] but over an explicit stack pool (vanilla `StackedItemContents`
/// holding the player's inventory plus the current input slots).
#[must_use]
pub fn compute_biggest_craftable_in(
    ingredients: &[GenericIngredient<'_>],
    stacks: &[ItemStack],
) -> u8 {
    for amount in (1u8..=64).rev() {
        if allocate_ingredients(ingredients, stacks, amount).is_some() {
            return amount;
        }
    }
    0
}

/// Like [`select_craft_ingredients`] but over an explicit stack pool.
#[must_use]
pub fn select_craft_ingredients_in(
    ingredients: &[GenericIngredient<'_>],
    stacks: &[ItemStack],
    craft_count: u8,
) -> Option<Vec<ItemStack>> {
    allocate_ingredients(ingredients, stacks, craft_count)
}

#[cfg(test)]
mod tests {
    use super::{
        GenericIngredient, allocate_ingredients, compute_biggest_craftable,
        displayable_dynamic_recipes,
    };
    use pumpkin_data::item::Item;
    use pumpkin_data::item_stack::ItemStack;
    use pumpkin_data::recipes::RecipeIngredientTypes;
    use pumpkin_inventory::entity_equipment::EntityEquipment;
    use pumpkin_inventory::player::player_inventory::PlayerInventory;
    use pumpkin_protocol::codec::recipe::{
        DynamicRecipe, OwnedBrewingRecipe, OwnedCookingRecipe, OwnedCookingRecipeType,
        OwnedCraftingRecipe, OwnedRecipeIngredient, OwnedRecipeResult,
    };
    use std::sync::{Arc, Mutex};

    static FLEXIBLE: RecipeIngredientTypes =
        RecipeIngredientTypes::OneOf(&["minecraft:oak_planks", "minecraft:spruce_planks"]);
    static OAK_ONLY: RecipeIngredientTypes = RecipeIngredientTypes::Simple("minecraft:oak_planks");
    static SWORD_ONLY: RecipeIngredientTypes =
        RecipeIngredientTypes::Simple("minecraft:diamond_sword");

    #[test]
    fn allocation_reassigns_overlapping_ingredient_choices() {
        let ingredients = [
            GenericIngredient::Vanilla(&FLEXIBLE),
            GenericIngredient::Vanilla(&OAK_ONLY),
        ];
        // Oak is first in inventory order. A greedy allocator spends it on
        // the flexible slot and incorrectly concludes the oak-only slot fails.
        let stacks = [
            ItemStack::new(1, &Item::OAK_PLANKS),
            ItemStack::new(1, &Item::SPRUCE_PLANKS),
        ];

        let allocation = allocate_ingredients(&ingredients, &stacks, 1).unwrap();
        assert_eq!(allocation[0].item, &Item::SPRUCE_PLANKS);
        assert_eq!(allocation[1].item, &Item::OAK_PLANKS);
    }

    #[test]
    fn biggest_craftable_uses_a_feasible_overlapping_assignment() {
        let ingredients = [
            GenericIngredient::Vanilla(&FLEXIBLE),
            GenericIngredient::Vanilla(&OAK_ONLY),
        ];
        let inventory =
            PlayerInventory::new(Arc::new(Mutex::new(EntityEquipment::new())), Arc::default());
        {
            let mut slots = inventory.main_inventory.write().unwrap();
            slots[0] = ItemStack::new(1, &Item::OAK_PLANKS);
            slots[1] = ItemStack::new(1, &Item::SPRUCE_PLANKS);
        };

        assert_eq!(compute_biggest_craftable(&ingredients, &inventory), 1);
    }

    #[test]
    fn allocation_does_not_combine_different_items_into_one_slot() {
        let ingredients = [GenericIngredient::Vanilla(&FLEXIBLE)];
        let stacks = [
            ItemStack::new(1, &Item::OAK_PLANKS),
            ItemStack::new(1, &Item::SPRUCE_PLANKS),
        ];

        assert!(allocate_ingredients(&ingredients, &stacks, 2).is_none());

        let ingredients = [GenericIngredient::Vanilla(&OAK_ONLY)];
        let mut named_oak = ItemStack::new(1, &Item::OAK_PLANKS);
        named_oak.set_custom_name("Named oak".to_owned());
        let component_variants = [ItemStack::new(1, &Item::OAK_PLANKS), named_oak];
        assert!(allocate_ingredients(&ingredients, &component_variants, 2).is_none());
    }

    #[test]
    fn allocation_respects_the_ingredient_stack_limit() {
        let ingredients = [GenericIngredient::Vanilla(&SWORD_ONLY)];
        let stacks = [ItemStack::new(2, &Item::DIAMOND_SWORD)];

        assert!(allocate_ingredients(&ingredients, &stacks, 2).is_none());
        assert!(allocate_ingredients(&ingredients, &stacks, 1).is_some());
    }

    #[test]
    fn biggest_craftable_respects_non_stackable_ingredient_limits() {
        let ingredients = [GenericIngredient::Vanilla(&SWORD_ONLY)];
        let inventory =
            PlayerInventory::new(Arc::new(Mutex::new(EntityEquipment::new())), Arc::default());
        inventory.main_inventory.write().unwrap()[0] = ItemStack::new(2, &Item::DIAMOND_SWORD);

        assert_eq!(compute_biggest_craftable(&ingredients, &inventory), 1);
    }

    #[test]
    fn displayable_recipe_indices_skip_non_displayable_dynamic_recipes() {
        let recipes = [
            DynamicRecipe::Brewing(OwnedBrewingRecipe {
                recipe_id: "minecraft:test_brewing".to_owned(),
                input_item: "minecraft:potion".to_owned(),
                input_potion: None,
                reagent: "minecraft:nether_wart".to_owned(),
                output_item: "minecraft:potion".to_owned(),
                output_potion: None,
            }),
            DynamicRecipe::Cooking(OwnedCookingRecipeType::Smelting(OwnedCookingRecipe {
                recipe_id: "minecraft:test_smelting".to_owned(),
                category: pumpkin_data::recipes::RecipeCategoryTypes::Misc,
                group: None,
                ingredient: OwnedRecipeIngredient::Simple("minecraft:iron_ore".to_owned()),
                cooking_time: 200,
                experience: 0.7,
                result: OwnedRecipeResult {
                    item_id: "minecraft:iron_ingot".to_owned(),
                    count: 1,
                    components: None,
                    patch: pumpkin_protocol::codec::recipe::StaticComponents::default(),
                },
            })),
            DynamicRecipe::Crafting(OwnedCraftingRecipe::Shapeless {
                recipe_id: Some("minecraft:test_crafting".to_owned()),
                category: pumpkin_data::recipes::RecipeCategoryTypes::Misc,
                group: None,
                ingredients: Vec::new(),
                result: OwnedRecipeResult {
                    item_id: "minecraft:stone".to_owned(),
                    count: 1,
                    components: None,
                    patch: pumpkin_protocol::codec::recipe::StaticComponents::default(),
                },
            }),
        ];

        let displayable = displayable_dynamic_recipes(&recipes);
        assert_eq!(displayable.len(), 2);
        assert!(matches!(displayable[0], DynamicRecipe::Cooking(_)));
        assert!(matches!(displayable[1], DynamicRecipe::Crafting(_)));
    }
}
