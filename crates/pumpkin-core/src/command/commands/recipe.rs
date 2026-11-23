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

fn get_recipe_id(recipe: &DynamicRecipe) -> String {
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
fn is_special_recipe(id: &str) -> bool {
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
        "leather_helmet_dyed" | "leather_chestplate_dyed" | "leather_leggings_dyed" | "leather_boots_dyed"
        | "leather_horse_armor_dyed" | "wolf_armor_dyed" | "tipped_arrow" => 2,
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
            let mut newly = 0usize;
            if !is_special_recipe(&static_id) {
                for player in &targets {
                    newly += player.award_recipes([static_id.as_str()]);
                }
            }
            if newly == 0 {
                return Err(ERROR_GIVE_FAILED.create_without_context());
            }
            let msg = if targets.len() == 1 {
                TextComponent::translate_cross(
                    translation::java::COMMANDS_RECIPE_GIVE_SUCCESS_SINGLE,
                    translation::java::COMMANDS_RECIPE_GIVE_SUCCESS_SINGLE,
                    [TextComponent::text("1".to_string()), targets[0].get_display_name()],
                )
            } else {
                TextComponent::translate_cross(
                    translation::java::COMMANDS_RECIPE_GIVE_SUCCESS_MULTIPLE,
                    translation::java::COMMANDS_RECIPE_GIVE_SUCCESS_MULTIPLE,
                    [
                        TextComponent::text("1".to_string()),
                        TextComponent::text(targets.len().to_string()),
                    ],
                )
            };
            context.source.send_feedback(msg, true);
            return Ok((newly * recipe_display_count(&static_id)) as i32);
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
            let recipe_count = RECIPE_IDS.len() + matching_recipes.len();
            let mut result = 0usize;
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
                result += fresh.iter().map(|id| recipe_display_count(id)).sum::<usize>();
                player.award_recipes(fresh);
            }
            if result == 0 {
                return Err(ERROR_GIVE_FAILED.create_without_context());
            }
            let packet = CRecipeBookAdd::new(false, &matching_recipes);
            for player in &targets {
                player.try_send_client_packet(&packet);
            }
            let msg = if targets.len() == 1 {
                TextComponent::translate_cross(
                    translation::java::COMMANDS_RECIPE_GIVE_SUCCESS_SINGLE,
                    translation::java::COMMANDS_RECIPE_GIVE_SUCCESS_SINGLE,
                    [TextComponent::text(recipe_count.to_string()), targets[0].get_display_name()],
                )
            } else {
                TextComponent::translate_cross(
                    translation::java::COMMANDS_RECIPE_GIVE_SUCCESS_MULTIPLE,
                    translation::java::COMMANDS_RECIPE_GIVE_SUCCESS_MULTIPLE,
                    [
                        TextComponent::text(recipe_count.to_string()),
                        TextComponent::text(targets.len().to_string()),
                    ],
                )
            };
            context.source.send_feedback(msg, true);
            return Ok(result as i32);
        }

        let recipe_count = matching_recipes.len();
        for player in &targets {
            player.award_recipes(matching_recipes.iter().filter_map(|r| {
                let id = get_recipe_id(r);
                (!id.is_empty()).then_some(id)
            }).collect::<Vec<_>>().iter().map(String::as_str));
        }
        let packet = CRecipeBookAdd::new(false, &matching_recipes);
        for player in &targets {
            player.try_send_client_packet(&packet);
        }

        let recipe_count_str = recipe_count.to_string();
        if targets.len() == 1 {
            let msg = TextComponent::translate_cross(
                translation::java::COMMANDS_RECIPE_GIVE_SUCCESS_SINGLE,
                translation::java::COMMANDS_RECIPE_GIVE_SUCCESS_SINGLE,
                [
                    TextComponent::text(recipe_count_str),
                    targets[0].get_display_name(),
                ],
            );
            context.source.send_feedback(msg, true);
        } else {
            let msg = TextComponent::translate_cross(
                translation::java::COMMANDS_RECIPE_GIVE_SUCCESS_MULTIPLE,
                translation::java::COMMANDS_RECIPE_GIVE_SUCCESS_MULTIPLE,
                [
                    TextComponent::text(recipe_count_str),
                    TextComponent::text(targets.len().to_string()),
                ],
            );
            context.source.send_feedback(msg, true);
        }

        Ok((targets.len() * recipe_count) as i32)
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
            let shown = RECIPE_IDS.len() + all_recipes.len();
            let mut taken = 0usize;
            for player in &targets {
                let mut book = player
                    .recipe_book
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                taken += book.known_ids().iter().map(|id| recipe_display_count(id)).sum::<usize>();
                book.clear();
            }
            if taken == 0 {
                return Err(ERROR_TAKE_FAILED.create_without_context());
            }
            let packet = CRecipeBookRemove::new(&recipe_ids_to_remove);
            for player in &targets {
                player.try_send_client_packet(&packet);
            }
            let msg = if targets.len() == 1 {
                TextComponent::translate_cross(
                    translation::java::COMMANDS_RECIPE_TAKE_SUCCESS_SINGLE,
                    translation::java::COMMANDS_RECIPE_TAKE_SUCCESS_SINGLE,
                    [TextComponent::text(shown.to_string()), targets[0].get_display_name()],
                )
            } else {
                TextComponent::translate_cross(
                    translation::java::COMMANDS_RECIPE_TAKE_SUCCESS_MULTIPLE,
                    translation::java::COMMANDS_RECIPE_TAKE_SUCCESS_MULTIPLE,
                    [
                        TextComponent::text(shown.to_string()),
                        TextComponent::text(targets.len().to_string()),
                    ],
                )
            };
            context.source.send_feedback(msg, true);
            return Ok(taken as i32);
        }

        let static_id = normalized_recipe_id(&recipe_str);
        if !is_all && recipe_ids_to_remove.is_empty() && RECIPE_IDS.contains(&static_id.as_str()) {
            let mut taken = 0usize;
            for player in &targets {
                let mut book = player
                    .recipe_book
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                if book.remove(&static_id) {
                    taken += 1;
                }
            }
            if taken == 0 {
                return Err(ERROR_TAKE_FAILED.create_without_context());
            }
            let msg = if targets.len() == 1 {
                TextComponent::translate_cross(
                    translation::java::COMMANDS_RECIPE_TAKE_SUCCESS_SINGLE,
                    translation::java::COMMANDS_RECIPE_TAKE_SUCCESS_SINGLE,
                    [TextComponent::text("1".to_string()), targets[0].get_display_name()],
                )
            } else {
                TextComponent::translate_cross(
                    translation::java::COMMANDS_RECIPE_TAKE_SUCCESS_MULTIPLE,
                    translation::java::COMMANDS_RECIPE_TAKE_SUCCESS_MULTIPLE,
                    [
                        TextComponent::text("1".to_string()),
                        TextComponent::text(targets.len().to_string()),
                    ],
                )
            };
            context.source.send_feedback(msg, true);
            return Ok((taken * recipe_display_count(&static_id)) as i32);
        }

        if recipe_ids_to_remove.is_empty() {
            return Err(ERROR_RECIPE_NOT_FOUND
                .create_without_context(TextComponent::text(recipe_str.clone())));
        }

        let taken_count = recipe_ids_to_remove.len();
        for player in &targets {
            let mut book = player
                .recipe_book
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if is_all {
                book.clear();
            } else {
                book.remove(&recipe_str);
            }
        }

        let packet = CRecipeBookRemove::new(&recipe_ids_to_remove);
        for player in &targets {
            player.try_send_client_packet(&packet);
        }

        let taken_count_str = taken_count.to_string();
        if targets.len() == 1 {
            let msg = TextComponent::translate_cross(
                translation::java::COMMANDS_RECIPE_TAKE_SUCCESS_SINGLE,
                translation::java::COMMANDS_RECIPE_TAKE_SUCCESS_SINGLE,
                [
                    TextComponent::text(taken_count_str),
                    targets[0].get_display_name(),
                ],
            );
            context.source.send_feedback(msg, true);
        } else {
            let msg = TextComponent::translate_cross(
                translation::java::COMMANDS_RECIPE_TAKE_SUCCESS_MULTIPLE,
                translation::java::COMMANDS_RECIPE_TAKE_SUCCESS_MULTIPLE,
                [
                    TextComponent::text(taken_count_str),
                    TextComponent::text(targets.len().to_string()),
                ],
            );
            context.source.send_feedback(msg, true);
        }

        Ok((targets.len() * taken_count) as i32)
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
                            )),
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
                            )),
                        )
                        .suggests(RecipeSuggestionProvider)
                        .executes(RecipeTakeExecutor { all: false }),
                    ),
            ),
        );

    dispatcher.register(builder);
}
