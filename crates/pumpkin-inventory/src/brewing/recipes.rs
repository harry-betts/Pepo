//! The brewing recipes in effect.
//!
//! The built-in `BREWING_RECIPES` minus the ones a data pack recipe of the same identifier replaced (vanilla's recipe
//! registry holds one recipe per id whatever its type), plus the item ids the data pack brewing recipes accept (for the
//! stand's slot validity).
//!
//! While no data pack recipe exists the cost is one relaxed atomic load.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{PoisonError, RwLock};

use pumpkin_data::item::Item;
use pumpkin_data::potion_brewing::{BREWING_RECIPES, BrewingRecipe};
use pumpkin_protocol::codec::recipe::DynamicRecipe;

#[derive(Default)]
struct DataPack {
    /// Identifiers of every data pack recipe (any type).
    ids: HashSet<String>,
    /// Item ids of the data pack brewing recipes' inputs and reagents.
    inputs: HashSet<u16>,
    reagents: HashSet<u16>,
}

static ACTIVE: AtomicBool = AtomicBool::new(false);
static DATA_PACK: RwLock<Option<DataPack>> = RwLock::new(None);

fn item_id(name: &str) -> Option<u16> {
    Item::from_registry_key(name.strip_prefix("minecraft:").unwrap_or(name)).map(|i| i.id)
}

fn insert(data: &mut DataPack, recipe: &DynamicRecipe) {
    if let Some(id) = recipe.recipe_id() {
        data.ids.insert(id.to_owned());
    }
    if let DynamicRecipe::Brewing(r) = recipe {
        data.inputs.extend(item_id(&r.input_item));
        data.reagents.extend(item_id(&r.reagent));
    }
}

/// Replaces the data pack recipe set (a reload).
pub fn set_data_pack_recipes(recipes: &[DynamicRecipe]) {
    let mut data = DataPack::default();
    for recipe in recipes {
        insert(&mut data, recipe);
    }
    ACTIVE.store(!data.ids.is_empty(), Ordering::Release);
    *DATA_PACK.write().unwrap_or_else(PoisonError::into_inner) = Some(data);
}

/// Adds one recipe (plugins).
pub fn add_data_pack_recipe(recipe: &DynamicRecipe) {
    let mut guard = DATA_PACK.write().unwrap_or_else(PoisonError::into_inner);
    insert(guard.get_or_insert_with(DataPack::default), recipe);
    ACTIVE.store(true, Ordering::Release);
}

/// Whether a data pack recipe has the identifier of this built-in recipe.
#[must_use]
pub fn is_replaced(recipe: &BrewingRecipe) -> bool {
    ACTIVE.load(Ordering::Acquire)
        && DATA_PACK
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .is_some_and(|d| d.ids.contains(recipe.id))
}

/// The built-in recipes that no data pack recipe replaced.
pub fn built_in_recipes() -> impl Iterator<Item = &'static BrewingRecipe> {
    BREWING_RECIPES.iter().filter(|r| !is_replaced(r))
}

fn pack_contains(f: impl Fn(&DataPack) -> bool) -> bool {
    ACTIVE.load(Ordering::Acquire)
        && DATA_PACK
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .is_some_and(f)
}

/// Whether a recipe in effect (built-in or data pack) has this item as its reagent.
#[must_use]
pub fn is_reagent(item: &Item) -> bool {
    built_in_recipes().any(|r| r.ingredient().id == item.id)
        || pack_contains(|d| d.reagents.contains(&item.id))
}

/// Whether a recipe in effect has this item as its input.
#[must_use]
pub fn is_input(item: &Item) -> bool {
    built_in_recipes().any(|r| r.from_item().id == item.id)
        || pack_contains(|d| d.inputs.contains(&item.id))
}
