use std::sync::Arc;

use crate::command::argument_builder::{ArgumentBuilder, argument, command, literal};
use crate::command::argument_types::entity::EntityArgumentType;
use crate::command::argument_types::registry_id::RegistryIdArgumentType;
use crate::command::context::command_context::CommandContext;
use crate::command::errors::error_types::CommandErrorType;
use crate::command::node::dispatcher::CommandDispatcher;
use crate::command::node::{CommandExecutor, CommandExecutorResult};
use crate::command::suggestion::provider::{SuggestionProvider, SuggestionProviderResult};
use crate::command::suggestion::suggestions::SuggestionsBuilder;
use crate::entity::EntityBase;
use crate::entity::player::Player;
use crate::net::java::recipe_helper::displayable_dynamic_recipes;
use pumpkin_data::recipes::{CraftingRecipeTypes, RECIPE_IDS, RECIPES_COOKING, RECIPES_CRAFTING};
use pumpkin_data::translation;
use pumpkin_protocol::codec::recipe::DynamicRecipe;
use pumpkin_protocol::codec::var_int::VarInt;
use pumpkin_protocol::java::client::play::{CRecipeBookAdd, CRecipeBookRemove};
use pumpkin_util::PermissionLvl;
use pumpkin_util::identifier::Identifier;
use pumpkin_util::permission::{Permission, PermissionDefault, PermissionRegistry};
use pumpkin_util::text::TextComponent;

const DESCRIPTION: &str = "Gives or takes player recipes.";
const PERMISSION: &str = "minecraft:command.recipe";

static ERROR_RECIPE_NOT_FOUND: CommandErrorType<1> =
    CommandErrorType::new(translation::java::RECIPE_NOTFOUND, "Unknown recipe: %s");

/// Vanilla `RecipeCommand` feedback (`CommandResponseTracker`): counts the recipe-book entries
/// that changed and the players for whom anything changed; the result is that total.
#[derive(Default)]
struct RecipeTracker<'a> {
    total: usize,
    players: usize,
    only: Option<&'a Arc<Player>>,
}

impl<'a> RecipeTracker<'a> {
    fn track(&mut self, player: &'a Arc<Player>, count: usize) {
        if count > 0 {
            self.total += count;
            self.players += 1;
            self.only = Some(player);
        }
    }

    fn finish(
        self,
        context: &CommandContext,
        single_key: &'static str,
        multiple_key: &'static str,
        error: &'static CommandErrorType<0>,
    ) -> CommandExecutorResult {
        let Some(only) = self.only else {
            return Err(error.create_without_context());
        };
        let (key, subject) = if self.players == 1 {
            (single_key, only.get_display_name())
        } else {
            (multiple_key, TextComponent::text(self.players.to_string()))
        };
        context.source.send_feedback(
            TextComponent::translate_cross(
                key,
                key,
                [TextComponent::text(self.total.to_string()), subject],
            ),
            true,
        );
        Ok(self.total as i32)
    }
}

fn finish_give(context: &CommandContext, tracker: RecipeTracker) -> CommandExecutorResult {
    tracker.finish(
        context,
        translation::java::COMMANDS_RECIPE_GIVE_SUCCESS_SINGLE,
        translation::java::COMMANDS_RECIPE_GIVE_SUCCESS_MULTIPLE,
        &ERROR_GIVE_FAILED,
    )
}

fn finish_take(context: &CommandContext, tracker: RecipeTracker) -> CommandExecutorResult {
    tracker.finish(
        context,
        translation::java::COMMANDS_RECIPE_TAKE_SUCCESS_SINGLE,
        translation::java::COMMANDS_RECIPE_TAKE_SUCCESS_MULTIPLE,
        &ERROR_TAKE_FAILED,
    )
}

pub(crate) fn get_recipe_id(recipe: &DynamicRecipe) -> String {
    recipe.recipe_id().map_or_else(
        || match recipe {
            DynamicRecipe::Crafting(
                pumpkin_protocol::codec::recipe::OwnedCraftingRecipe::Shaped { result, .. }
                | pumpkin_protocol::codec::recipe::OwnedCraftingRecipe::Shapeless { result, .. },
            ) => result.item_id.clone(),
            _ => String::new(),
        },
        str::to_string,
    )
}

/// Vanilla `Recipe.isSpecial()` recipes: `ServerRecipeBook.addRecipes` never adds them to the book (banner duplication, book cloning,
/// firework rocket/star/star fade, map extending, repair item, shield decoration and the decorated pot).
pub(crate) fn is_special_recipe(id: &str) -> bool {
    use pumpkin_data::recipes::{RECIPES_SPECIAL, SpecialRecipeKind as K};
    let id = normalized_recipe_id(id);
    id == "minecraft:decorated_pot"
        || RECIPES_SPECIAL.iter().any(|r| {
            r.recipe_id == id
                && matches!(
                    r.kind,
                    K::BannerDuplicate
                        | K::BookCloning
                        | K::FireworkRocket
                        | K::FireworkStar
                        | K::FireworkStarFade
                        | K::MapExtending
                        | K::RepairItem
                        | K::ShieldDecoration
                )
        })
}

/// Number of recipe-book display entries of a recipe: the result of `/recipe give|take` is the size of the display list
/// `ServerRecipeBook.addRecipes` / `removeRecipes` build (one entry per recipe, two for the dye and imbue recipes, measured
/// 2026-11-24: 1746 entries for the 1739 recipes of the book).
fn recipe_display_count(id: &str) -> usize {
    match id.strip_prefix("minecraft:").unwrap_or(id) {
        "leather_helmet_dyed"
        | "leather_chestplate_dyed"
        | "leather_leggings_dyed"
        | "leather_boots_dyed"
        | "leather_horse_armor_dyed"
        | "wolf_armor_dyed"
        | "tipped_arrow" => 2,
        _ => 1,
    }
}

static ERROR_GIVE_FAILED: CommandErrorType<0> = CommandErrorType::new(
    translation::java::COMMANDS_RECIPE_GIVE_FAILED,
    "Could not give any recipes",
);
static ERROR_TAKE_FAILED: CommandErrorType<0> = CommandErrorType::new(
    translation::java::COMMANDS_RECIPE_TAKE_FAILED,
    "Could not take any recipes",
);

/// `minecraft:` namespace for a bare recipe id.
fn normalized_recipe_id(id: &str) -> String {
    if id.contains(':') {
        id.to_string()
    } else {
        format!("minecraft:{id}")
    }
}

struct RecipeSuggestionProvider;

impl SuggestionProvider for RecipeSuggestionProvider {
    fn suggest(
        &self,
        context: &CommandContext,
        mut builder: SuggestionsBuilder,
    ) -> SuggestionProviderResult {
        // vanilla suggests every recipe id of the recipe registry (the built-in ones and the data pack ones)
        builder = builder.filter_and_suggest_iter(RECIPE_IDS.iter().map(|id| (*id).to_string()));
        if let Some(server) = &context.source.server {
            let recipes = server.recipe_manager.get_dynamic_recipes_internal();
            let extra: Vec<String> = recipes
                .iter()
                .map(get_recipe_id)
                .filter(|id| !RECIPE_IDS.contains(&id.as_str()))
                .collect();
            builder = builder.filter_and_suggest_iter(extra);
        }
        builder.build()
    }
}

struct RecipeGiveExecutor {
    all: bool,
}

impl CommandExecutor for RecipeGiveExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let targets = EntityArgumentType::get_players(context, "targets")?;
        let recipe_str = if self.all {
            "*".to_string()
        } else {
            context.get_argument::<Identifier>("recipe")?.to_string()
        };

        let server = context.source.server.as_ref().ok_or_else(|| {
            ERROR_RECIPE_NOT_FOUND.create_without_context(TextComponent::text(recipe_str.clone()))
        })?;

        let all_recipes = server.recipe_manager.get_dynamic_recipes_internal();

        let is_all = recipe_str == "*";
        let matching_recipes = if is_all {
            all_recipes
        } else {
            all_recipes
                .iter()
                .filter(|r| {
                    let id = get_recipe_id(r);
                    id == recipe_str || id.strip_prefix("minecraft:").unwrap_or(&id) == recipe_str
                })
                .cloned()
                .collect::<Vec<_>>()
        };

        // a built-in recipe (the generated tables carry no per-recipe object here, only the id list): the recipe book
        // is id based, so unlock it directly (vanilla `RecipeCommand.giveRecipes`: fails when nothing was new)
        let static_id = normalized_recipe_id(&recipe_str);
        if !is_all && matching_recipes.is_empty() && RECIPE_IDS.contains(&static_id.as_str()) {
            let mut tracker = RecipeTracker::default();
            if !is_special_recipe(&static_id) {
                for player in &targets {
                    let newly = player.award_recipes([static_id.as_str()]);
                    tracker.track(player, newly * recipe_display_count(&static_id));
                }
            }
            return finish_give(context, tracker);
        }

        if !is_all && matching_recipes.is_empty() {
            return Err(ERROR_RECIPE_NOT_FOUND
                .create_without_context(TextComponent::text(recipe_str.clone())));
        }

        // vanilla `RecipeCommand.giveRecipes` with `*`: every recipe of the manager except the smithing trim recipes
        // (which have no recipe-book entry); the result is the number of recipes that were new to the players
        if is_all {
            let mut ids: Vec<String> = RECIPE_IDS
                .iter()
                .filter(|id| !is_special_recipe(id))
                .map(|id| (*id).to_string())
                .collect();
            for r in &matching_recipes {
                let id = get_recipe_id(r);
                if !id.is_empty() {
                    ids.push(id);
                }
            }
            let mut tracker = RecipeTracker::default();
            for player in &targets {
                let fresh: Vec<&str> = {
                    let book = player
                        .recipe_book
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    ids.iter()
                        .map(String::as_str)
                        .filter(|id| !book.contains(id))
                        .collect()
                };
                tracker.track(
                    player,
                    fresh.iter().map(|id| recipe_display_count(id)).sum(),
                );
                player.award_recipes(fresh);
            }
            if tracker.players > 0 {
                let packet = CRecipeBookAdd::new(false, &matching_recipes);
                for player in &targets {
                    player.try_send_client_packet(&packet);
                }
            }
            return finish_give(context, tracker);
        }

        let ids: Vec<String> = matching_recipes
            .iter()
            .map(get_recipe_id)
            .filter(|id| !id.is_empty())
            .collect();
        let mut tracker = RecipeTracker::default();
        for player in &targets {
            tracker.track(player, player.award_recipes(ids.iter().map(String::as_str)));
        }
        if tracker.players > 0 {
            let packet = CRecipeBookAdd::new(false, &matching_recipes);
            for player in &targets {
                player.try_send_client_packet(&packet);
            }
        }
        finish_give(context, tracker)
    }
}

struct RecipeTakeExecutor {
    all: bool,
}

impl CommandExecutor for RecipeTakeExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let targets = EntityArgumentType::get_players(context, "targets")?;
        let recipe_str = if self.all {
            "*".to_string()
        } else {
            context.get_argument::<Identifier>("recipe")?.to_string()
        };

        let server = context.source.server.as_ref().ok_or_else(|| {
            ERROR_RECIPE_NOT_FOUND.create_without_context(TextComponent::text(recipe_str.clone()))
        })?;

        let all_recipes = server.recipe_manager.get_dynamic_recipes_internal();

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

        let dynamic_recipe_offset = crafting_display_count + RECIPES_COOKING.len();

        let displayable_recipes = displayable_dynamic_recipes(&all_recipes);

        let is_all = recipe_str == "*";

        let recipe_ids_to_remove: Vec<VarInt> = if is_all {
            (0..(dynamic_recipe_offset + displayable_recipes.len()))
                .map(|id| VarInt(id as i32))
                .collect()
        } else {
            displayable_recipes
                .iter()
                .enumerate()
                .filter_map(|(idx, r)| {
                    let id = get_recipe_id(r);
                    let is_match = id == recipe_str
                        || id.strip_prefix("minecraft:").unwrap_or(&id) == recipe_str;

                    is_match.then_some(VarInt((dynamic_recipe_offset + idx) as i32))
                })
                .collect()
        };

        // vanilla `RecipeCommand.takeRecipes` with `*`: the result is the number of recipes the players actually knew
        if is_all {
            let mut tracker = RecipeTracker::default();
            for player in &targets {
                let mut book = player
                    .recipe_book
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                let taken = book
                    .known_ids()
                    .iter()
                    .map(|id| recipe_display_count(id))
                    .sum();
                book.clear();
                drop(book);
                tracker.track(player, taken);
            }
            if tracker.players > 0 {
                let packet = CRecipeBookRemove::new(&recipe_ids_to_remove);
                for player in &targets {
                    player.try_send_client_packet(&packet);
                }
            }
            return finish_take(context, tracker);
        }

        let static_id = normalized_recipe_id(&recipe_str);
        if !is_all && recipe_ids_to_remove.is_empty() && RECIPE_IDS.contains(&static_id.as_str()) {
            let mut tracker = RecipeTracker::default();
            for player in &targets {
                let removed = player
                    .recipe_book
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .remove(&static_id);
                if removed {
                    tracker.track(player, recipe_display_count(&static_id));
                }
            }
            return finish_take(context, tracker);
        }

        if recipe_ids_to_remove.is_empty() {
            return Err(ERROR_RECIPE_NOT_FOUND
                .create_without_context(TextComponent::text(recipe_str.clone())));
        }

        let taken_count = recipe_ids_to_remove.len();
        let mut tracker = RecipeTracker::default();
        for player in &targets {
            let removed = player
                .recipe_book
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .remove(&recipe_str);
            if removed {
                tracker.track(player, taken_count);
            }
        }

        if tracker.players > 0 {
            let packet = CRecipeBookRemove::new(&recipe_ids_to_remove);
            for player in &targets {
                player.try_send_client_packet(&packet);
            }
        }

        finish_take(context, tracker)
    }
}

pub fn register(dispatcher: &mut CommandDispatcher, registry: &PermissionRegistry) {
    registry.register_permission_or_panic(Permission::new(
        PERMISSION,
        DESCRIPTION,
        PermissionDefault::Op(PermissionLvl::Two),
    ));

    let builder = command("recipe", DESCRIPTION)
        .requires(PERMISSION)
        .then(
            literal("give").then(
                argument("targets", EntityArgumentType::Players)
                    .then(literal("*").executes(RecipeGiveExecutor { all: true }))
                    .then(
                        argument(
                            "recipe",
                            RegistryIdArgumentType::resource_key(Identifier::vanilla_static(
                                "recipe",
                            ))
                            .checked("recipe", false),
                        )
                        .suggests(RecipeSuggestionProvider)
                        .executes(RecipeGiveExecutor { all: false }),
                    ),
            ),
        )
        .then(
            literal("take").then(
                argument("targets", EntityArgumentType::Players)
                    .then(literal("*").executes(RecipeTakeExecutor { all: true }))
                    .then(
                        argument(
                            "recipe",
                            RegistryIdArgumentType::resource_key(Identifier::vanilla_static(
                                "recipe",
                            ))
                            .checked("recipe", false),
                        )
                        .suggests(RecipeSuggestionProvider)
                        .executes(RecipeTakeExecutor { all: false }),
                    ),
            ),
        );

    dispatcher.register(builder);
}
