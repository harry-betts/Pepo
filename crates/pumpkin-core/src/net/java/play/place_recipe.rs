#[allow(clippy::wildcard_imports)]
use super::*;
use pumpkin_inventory::crafting::recipe_provider::RecipeProvider;

impl JavaClient {
    #[allow(clippy::too_many_lines)]
    pub fn handle_place_recipe(
        &self,
        server: &Arc<Server>,
        player: &Arc<Player>,
        packet: &SPlaceRecipe,
    ) {
        use crate::net::java::recipe_helper::{
            GenericIngredient, compute_biggest_craftable_in, displayable_dynamic_recipes,
            select_craft_ingredients_in, take_n_ingredient,
        };
        use crate::server::recipe::DynamicRecipe;
        use pumpkin_data::item_stack::ItemStack;
        use pumpkin_data::recipes::{
            CookingRecipeType, CraftingRecipeTypes, RECIPES_COOKING, RECIPES_CRAFTING,
        };
        use pumpkin_data::screen::WindowType;
        use pumpkin_protocol::codec::recipe::{OwnedCookingRecipeType, OwnedCraftingRecipe};
        use pumpkin_protocol::java::client::play::{CPlaceGhostRecipeDisplay, GhostRecipeDisplay};
        use pumpkin_util::GameMode;

        let target_id = packet.recipe_display_id.0 as usize;
        let use_max = packet.use_max_items;

        // Vanilla `handlePlaceRecipe`: ignored for spectators and for a stale container id.
        player.update_last_action_time();
        if player.gamemode.load() == GameMode::Spectator {
            return;
        }

        let mut click_event = crate::plugin::api::events::player::player_recipe_book_click::PlayerRecipeBookClickEvent::new(
            player.clone(),
            format!("display_{}", packet.recipe_display_id.0),
            use_max,
        );
        server
            .plugin_manager
            .fire_blocking(server, &mut click_event);
        if click_event.cancelled {
            return;
        }

        // Display ids are assigned in `CRecipeBookAdd` order: displayable crafting, cooking, dynamic.
        let crafting_display_count = RECIPES_CRAFTING
            .iter()
            .filter(|r| {
                !matches!(
                    r,
                    CraftingRecipeTypes::CraftingSpecial
                        | CraftingRecipeTypes::CraftingDecoratedPot { .. }
                )
            })
            .count();
        let cooking_display_count = RECIPES_COOKING.len();
        let dynamic_recipes = server.recipe_manager.get_dynamic_recipes();
        let displayable_dynamic_recipes = displayable_dynamic_recipes(&dynamic_recipes);

        // The menu: (sync id, window type, inventory holding the input slots).
        let (sync_id, window_type, menu_inv) = {
            let screen_handler_arc = player
                .current_screen_handler
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clone();
            let handler = screen_handler_arc
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if !handler.can_use(player.as_ref()) {
                return;
            }
            let window_type = handler.window_type();
            // mount menus have no window type either; only the player's own menu has a grid
            if window_type.is_none()
                && !handler
                    .as_any()
                    .is::<pumpkin_inventory::player::player_screen_handler::PlayerScreenHandler>()
            {
                return;
            }
            let slot_index = match window_type {
                Some(WindowType::Crafting) | None => 1,
                Some(WindowType::Furnace | WindowType::BlastFurnace | WindowType::Smoker) => 0,
                _ => return,
            };
            (
                handler.get_behaviour().sync_id,
                window_type,
                handler.get_behaviour().slots[slot_index].get_inventory(),
            )
        };
        if i32::from(packet.container_id) != i32::from(sync_id) {
            return;
        }

        #[expect(
            clippy::items_after_statements,
            reason = "the helper sits next to its only use"
        )]
        enum Source<'a> {
            Crafting(&'a CraftingRecipeTypes),
            Cooking(&'a CookingRecipeType),
            DynCrafting(&'a OwnedCraftingRecipe),
            DynCooking(&'a OwnedCookingRecipeType),
        }

        let source = if target_id < crafting_display_count {
            let mut counter = 0usize;
            let recipe = RECIPES_CRAFTING.iter().find(|r| {
                if matches!(
                    r,
                    CraftingRecipeTypes::CraftingSpecial
                        | CraftingRecipeTypes::CraftingDecoratedPot { .. }
                ) {
                    return false;
                }
                let found = counter == target_id;
                counter += 1;
                found
            });
            let Some(recipe) = recipe else { return };
            Source::Crafting(recipe)
        } else if target_id < crafting_display_count + cooking_display_count {
            Source::Cooking(&RECIPES_COOKING[target_id - crafting_display_count])
        } else {
            let dynamic_id = target_id - crafting_display_count - cooking_display_count;
            match displayable_dynamic_recipes.get(dynamic_id).copied() {
                Some(DynamicRecipe::Crafting(c)) => Source::DynCrafting(c),
                Some(DynamicRecipe::Cooking(c)) => Source::DynCooking(c),
                _ => return,
            }
        };

        // Input slots (indices into `menu_inv`) and the extra slots vanilla `clearGrid` also empties.
        let (input_idx, extra_clear_idx, grid_width): (Vec<usize>, Vec<usize>, usize) =
            match window_type {
                Some(WindowType::Crafting) => ((0..9).collect(), Vec::new(), 3),
                None => ((0..4).collect(), Vec::new(), 2),
                // `AbstractFurnaceMenu.handlePlacement`: inputs = [ingredient], cleared = [ingredient, result].
                _ => (vec![0], vec![2], 1),
            };
        let grid_size = input_idx.len();
        let mut ingredient_slots: Vec<Option<GenericIngredient<'_>>> = vec![None; grid_size];

        // The recipe kind has to belong to the menu.
        let is_crafting_menu = matches!(window_type, Some(WindowType::Crafting) | None);
        match (&source, window_type) {
            (Source::Crafting(_) | Source::DynCrafting(_), _) if is_crafting_menu => {}
            (
                Source::Cooking(CookingRecipeType::Smelting(_))
                | Source::DynCooking(OwnedCookingRecipeType::Smelting(_)),
                Some(WindowType::Furnace),
            )
            | (
                Source::Cooking(CookingRecipeType::Blasting(_))
                | Source::DynCooking(OwnedCookingRecipeType::Blasting(_)),
                Some(WindowType::BlastFurnace),
            )
            | (
                Source::Cooking(CookingRecipeType::Smoking(_))
                | Source::DynCooking(OwnedCookingRecipeType::Smoking(_)),
                Some(WindowType::Smoker),
            ) => {}
            _ => return,
        }

        match &source {
            Source::Crafting(recipe) => match recipe {
                CraftingRecipeTypes::CraftingShaped { pattern, key, .. } => {
                    if pattern.len() > grid_width
                        || pattern.iter().any(|row| row.chars().count() > grid_width)
                    {
                        return;
                    }
                    for (row, row_str) in pattern.iter().enumerate() {
                        for (col, ch) in row_str.chars().enumerate() {
                            if ch != ' '
                                && let Some(ing) =
                                    key.iter().find_map(|(k, v)| (*k == ch).then_some(v))
                                && row * grid_width + col < grid_size
                            {
                                ingredient_slots[row * grid_width + col] =
                                    Some(GenericIngredient::Vanilla(ing));
                            }
                        }
                    }
                }
                CraftingRecipeTypes::CraftingShapeless { ingredients, .. } => {
                    if ingredients.len() > grid_size {
                        return;
                    }
                    for (i, ing) in ingredients.iter().enumerate().take(grid_size) {
                        ingredient_slots[i] = Some(GenericIngredient::Vanilla(ing));
                    }
                }
                CraftingRecipeTypes::CraftingTransmute {
                    input, material, ..
                } => {
                    if grid_size >= 2 {
                        ingredient_slots[0] = Some(GenericIngredient::Vanilla(input));
                        ingredient_slots[1] = Some(GenericIngredient::Vanilla(material));
                    }
                }
                _ => return,
            },
            Source::Cooking(
                CookingRecipeType::Smelting(r)
                | CookingRecipeType::Blasting(r)
                | CookingRecipeType::Smoking(r)
                | CookingRecipeType::CampfireCooking(r),
            ) => {
                ingredient_slots[0] = Some(GenericIngredient::Vanilla(&r.ingredient));
            }
            Source::DynCooking(
                OwnedCookingRecipeType::Smelting(r)
                | OwnedCookingRecipeType::Blasting(r)
                | OwnedCookingRecipeType::Smoking(r)
                | OwnedCookingRecipeType::CampfireCooking(r),
            ) => {
                ingredient_slots[0] = Some(GenericIngredient::Dynamic(&r.ingredient));
            }
            Source::DynCrafting(OwnedCraftingRecipe::Shaped { pattern, key, .. }) => {
                if pattern.len() > grid_width
                    || pattern.iter().any(|row| row.chars().count() > grid_width)
                {
                    return;
                }
                for (row, row_str) in pattern.iter().enumerate() {
                    for (col, ch) in row_str.chars().enumerate() {
                        if ch != ' '
                            && let Some((_, ing)) = key.iter().find(|(k, _)| *k == ch)
                            && row * grid_width + col < grid_size
                        {
                            ingredient_slots[row * grid_width + col] =
                                Some(GenericIngredient::Dynamic(ing));
                        }
                    }
                }
            }
            Source::DynCrafting(OwnedCraftingRecipe::Shapeless { ingredients, .. }) => {
                if ingredients.len() > grid_size {
                    return;
                }
                for (i, ing) in ingredients.iter().enumerate().take(grid_size) {
                    ingredient_slots[i] = Some(GenericIngredient::Dynamic(ing));
                }
            }
        }

        let active_ingredients: Vec<GenericIngredient<'_>> =
            ingredient_slots.iter().flatten().copied().collect();
        if active_ingredients.is_empty() {
            return;
        }

        let flush = || {
            let screen_handler_arc = player
                .current_screen_handler
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clone();
            screen_handler_arc
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .send_content_updates();
        };

        // Vanilla `ServerPlaceRecipe.clearGrid`: every cleared slot goes back into the inventory.
        let clear_grid = || {
            for &i in input_idx.iter().chain(extra_clear_idx.iter()) {
                let stack = menu_inv.remove_stack(i);
                if !stack.is_empty() {
                    player.inventory.offer(stack, false, player.as_ref());
                }
            }
        };

        let grid_stacks: Vec<ItemStack> =
            input_idx.iter().map(|&i| menu_inv.get_stack(i)).collect();
        let main_stacks = || -> Vec<ItemStack> {
            player
                .inventory
                .main_inventory
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .to_vec()
        };

        // Vanilla `testClearGrid`: non-creative players need room to take the current inputs back.
        if player.gamemode.load() != GameMode::Creative {
            let inv = main_stacks();
            let free = inv.iter().filter(|s| s.is_empty()).count();
            let mut pending: Vec<ItemStack> = Vec::new();
            for grid_stack in &grid_stacks {
                if grid_stack.is_empty() {
                    continue;
                }
                let mut stack = grid_stack.clone();
                let has_room = inv.iter().any(|e| {
                    !e.is_empty()
                        && e.are_items_and_components_equal(&stack)
                        && e.is_stackable()
                        && e.item_count < e.get_max_stack_size()
                });
                if has_room {
                    continue;
                }
                if pending.len() > free {
                    return;
                }
                for other in &mut pending {
                    if other.are_items_and_components_equal(&stack)
                        && other.item_count != other.get_max_stack_size()
                        && u16::from(other.item_count) + u16::from(stack.item_count)
                            <= u16::from(other.get_max_stack_size())
                    {
                        other.item_count += stack.item_count;
                        stack = ItemStack::EMPTY.clone();
                        break;
                    }
                }
                if !stack.is_empty() {
                    if pending.len() >= free {
                        return;
                    }
                    pending.push(stack);
                }
            }
        }

        // `StackedItemContents`: the player's inventory plus what already sits in the input slots.
        let mut pool = main_stacks();
        pool.extend(grid_stacks.iter().filter(|s| !s.is_empty()).cloned());

        let biggest = compute_biggest_craftable_in(&active_ingredients, &pool);
        if biggest == 0 {
            // Vanilla ignores place requests for recipes the player has not unlocked, so a sweep over ids must not
            // wipe the grid for them. Pumpkin does not gate placement on the book (it advertises every recipe), so
            // only this clear+ghost path is skipped; recipes that are craftable still place.
            let recipe_key: Option<&str> = match &source {
                Source::Crafting(
                    CraftingRecipeTypes::CraftingShaped { result, .. }
                    | CraftingRecipeTypes::CraftingShapeless { result, .. }
                    | CraftingRecipeTypes::CraftingTransmute { result, .. },
                ) => Some(result.id),
                Source::Cooking(
                    CookingRecipeType::Smelting(r)
                    | CookingRecipeType::Blasting(r)
                    | CookingRecipeType::Smoking(r)
                    | CookingRecipeType::CampfireCooking(r),
                ) => Some(r.recipe_id),
                _ => None,
            };
            if let Some(key) = recipe_key
                && !player
                    .recipe_book
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .contains(key)
            {
                return;
            }
            // Vanilla `tryPlaceRecipe`: cannot craft -> clear the grid and show the ghost recipe.
            clear_grid();
            let display = match &source {
                Source::Crafting(r) => GhostRecipeDisplay::Crafting(r),
                Source::Cooking(r) => GhostRecipeDisplay::Cooking(r),
                Source::DynCrafting(r) => GhostRecipeDisplay::DynamicCrafting(r),
                Source::DynCooking(r) => GhostRecipeDisplay::DynamicCooking(r),
            };
            player.try_send_client_packet(&CPlaceGhostRecipeDisplay {
                window_id: sync_id,
                display,
            });
            flush();
            return;
        }

        // Does the recipe already sit in the input slots (vanilla `recipeMatches`)?
        let recipe_matches = ingredient_slots
            .iter()
            .zip(grid_stacks.iter())
            .all(|(ing, stack)| {
                ing.as_ref().map_or_else(
                    || stack.is_empty(),
                    |ingredient| !stack.is_empty() && ingredient.match_item(stack.item),
                )
            });

        if recipe_matches {
            // Cannot grow any slot beyond what is craftable / stackable: nothing changes.
            for (ing, stack) in ingredient_slots.iter().zip(grid_stacks.iter()) {
                if ing.is_some()
                    && !stack.is_empty()
                    && biggest.min(stack.get_max_stack_size()) < stack.item_count.saturating_add(1)
                {
                    return;
                }
            }
        }

        // Vanilla `calculateAmountToCraft`.
        let amount_to_craft = if use_max {
            biggest
        } else if recipe_matches {
            let min = ingredient_slots
                .iter()
                .zip(grid_stacks.iter())
                .filter(|(ing, stack)| ing.is_some() && !stack.is_empty())
                .map(|(_, stack)| stack.item_count)
                .min()
                .unwrap_or(0);
            min.saturating_add(1)
        } else {
            1
        };

        if select_craft_ingredients_in(&active_ingredients, &pool, amount_to_craft).is_none() {
            return;
        }

        clear_grid();

        let Some(selected_ingredients) =
            select_craft_ingredients_in(&active_ingredients, &main_stacks(), amount_to_craft)
        else {
            flush();
            return;
        };

        // Fill each input slot with exactly `amount_to_craft` matching items.
        let mut selected_ingredients = selected_ingredients.iter();
        for (idx, ingredient) in ingredient_slots.iter().enumerate() {
            if ingredient.is_none() {
                continue;
            }
            let Some(exemplar) = selected_ingredients.next() else {
                break;
            };
            let taken = take_n_ingredient(&player.inventory, exemplar, amount_to_craft);
            if !taken.is_empty() {
                menu_inv.set_stack(input_idx[idx], taken);
            }
        }

        flush();
    }
}
