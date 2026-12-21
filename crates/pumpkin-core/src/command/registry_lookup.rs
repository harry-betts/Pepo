//! The server side of [`pumpkin_command::resource_lookup`]: which ids the registries a command argument names hold.

use std::sync::{Arc, RwLock};

use crate::data::datapack::DatapackManager;
use crate::server::recipe::RecipeManager;

type Managers = (Arc<DatapackManager>, Arc<RecipeManager>);

static MANAGERS: RwLock<Option<Managers>> = RwLock::new(None);

/// Hands the lookup the managers that hold the data pack and recipe entries, and installs it for the command parser.
pub fn install(datapacks: Arc<DatapackManager>, recipes: Arc<RecipeManager>) {
    *MANAGERS
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some((datapacks, recipes));
    pumpkin_command::resource_lookup::set_resource_lookup(lookup);
}

/// Installs the lookup without a server: only the data built into the binary is known (parity probes, tools).
pub fn install_static() {
    pumpkin_command::resource_lookup::set_resource_lookup(lookup);
}

fn lookup(registry: &str, id: &str) -> Option<bool> {
    let managers = MANAGERS
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let datapacks = managers.as_ref().map(|(datapacks, _)| datapacks);
    let recipes = managers.as_ref().map(|(_, recipes)| recipes);
    let path = id.strip_prefix("minecraft:");
    Some(match registry {
        "advancement" => {
            path.is_some_and(|path| pumpkin_data::Advancement::from_name(path).is_some())
                || crate::entity::player::advancement::find_dynamic_advancement(id).is_some()
                || datapacks.is_some_and(|datapacks| {
                    datapacks
                        .get_advancement_ids()
                        .iter()
                        .any(|known| known == id)
                })
        }
        "recipe" => {
            pumpkin_data::recipes::RECIPE_IDS.contains(&id)
                || recipes.is_some_and(|recipes| {
                    recipes
                        .get_dynamic_recipes_internal()
                        .iter()
                        .any(|recipe| crate::command::commands::recipe::get_recipe_id(recipe) == id)
                })
        }
        "worldgen/structure" => pumpkin_data::structures::StructureKeys::all_names().contains(&id),
        "worldgen/template_pool" => {
            pumpkin_world::generation::structure::template::all_pool_names()
                .iter()
                .any(|name| {
                    if name.contains(':') {
                        *name == id
                    } else {
                        path == Some(*name)
                    }
                })
        }
        "loot_table" => {
            pumpkin_data::loot_table::get_loot_table(id).is_some()
                || datapacks.is_some_and(|datapacks| datapacks.get_loot_table(id).is_some())
        }
        "predicate" => {
            pumpkin_data::loot_table::get_loot_predicate(id).is_some()
                || datapacks.is_some_and(|datapacks| datapacks.get_predicate(id).is_some())
        }
        "item_modifier" => {
            datapacks.is_some_and(|datapacks| datapacks.get_item_modifier(id).is_some())
        }
        "slot_source" => datapacks.is_some_and(|datapacks| datapacks.get_slot_source(id).is_some()),
        "context_int_provider" => {
            datapacks.is_some_and(|datapacks| datapacks.get_context_int_provider(id).is_some())
        }
        "context_float_provider" => {
            datapacks.is_some_and(|datapacks| datapacks.get_context_float_provider(id).is_some())
        }
        _ => return None,
    })
}
