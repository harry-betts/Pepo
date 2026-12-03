//! Cooking recipe lookup over the built-in table and the data pack (or plugin) cooking recipes, used by
//! furnaces, blast furnaces, smokers, campfires and their menus (vanilla `RecipeManager.getRecipeFor`).
//!
//! Without data pack cooking recipes or overrides a lookup is one atomic load plus the built-in scan.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{PoisonError, RwLock};

use pumpkin_data::item::Item;
use pumpkin_data::recipes::{
    CookingRecipe, CookingRecipeKind, CookingRecipeType, RECIPES_COOKING, RecipeIngredientTypes,
    RecipeResultStruct, get_cooking_recipe_with_ingredient, get_recipe_experience,
};
use pumpkin_protocol::codec::recipe::{
    DynamicRecipe, OwnedCookingRecipe, OwnedCookingRecipeType, OwnedRecipeIngredient,
};

use super::recipe_provider::{compare_recipe_ids, split_recipe_id};

struct DataPackCooking {
    recipes: Vec<(CookingRecipeKind, &'static CookingRecipe)>,
    /// Identifiers of every data pack recipe: a built-in recipe with one of them is replaced.
    ids: Vec<String>,
}

/// Set while there is anything to merge with the built-in table.
static ACTIVE: AtomicBool = AtomicBool::new(false);
static DATA_PACK: RwLock<DataPackCooking> = RwLock::new(DataPackCooking {
    recipes: Vec::new(),
    ids: Vec::new(),
});

fn leak_str(s: &str) -> &'static str {
    Box::leak(s.to_owned().into_boxed_str())
}

fn leak_ingredient(ingredient: &OwnedRecipeIngredient) -> RecipeIngredientTypes {
    match ingredient {
        OwnedRecipeIngredient::Simple(s) => RecipeIngredientTypes::Simple(leak_str(s)),
        OwnedRecipeIngredient::Tagged(s) => RecipeIngredientTypes::Tagged(leak_str(s)),
        OwnedRecipeIngredient::OneOf(list) => RecipeIngredientTypes::OneOf(Box::leak(
            list.iter()
                .map(|x| leak_str(x))
                .collect::<Vec<_>>()
                .into_boxed_slice(),
        )),
    }
}

/// Compiled into `&'static` data like the built-in table (a few hundred bytes per recipe and load).
fn compile(recipe: &OwnedCookingRecipe) -> &'static CookingRecipe {
    Box::leak(Box::new(CookingRecipe {
        recipe_id: leak_str(&recipe.recipe_id),
        category: recipe.category.clone(),
        group: recipe.group.as_deref().map(leak_str),
        ingredient: leak_ingredient(&recipe.ingredient),
        cookingtime: recipe.cooking_time,
        experience: recipe.experience,
        result: RecipeResultStruct {
            id: leak_str(&recipe.result.item_id),
            count: recipe.result.count,
            components: recipe.result.patch.0,
        },
    }))
}

fn insert(data: &mut DataPackCooking, recipe: &DynamicRecipe) {
    if let Some(id) = recipe.recipe_id() {
        data.ids.push(id.to_owned());
        data.recipes.retain(|(_, r)| r.recipe_id != id);
    }
    if let DynamicRecipe::Cooking(cooking) = recipe {
        let (kind, owned) = match cooking {
            OwnedCookingRecipeType::Blasting(r) => (CookingRecipeKind::Blasting, r),
            OwnedCookingRecipeType::Smelting(r) => (CookingRecipeKind::Smelting, r),
            OwnedCookingRecipeType::Smoking(r) => (CookingRecipeKind::Smoking, r),
            OwnedCookingRecipeType::CampfireCooking(r) => (CookingRecipeKind::CampfireCooking, r),
        };
        data.recipes.push((kind, compile(owned)));
    }
}

/// Replaces the data pack recipe set (a reload). All recipe types are passed in, since any of them
/// can replace a built-in cooking recipe by identifier.
pub fn set_data_pack_recipes(recipes: &[DynamicRecipe]) {
    let mut data = DATA_PACK.write().unwrap_or_else(PoisonError::into_inner);
    data.recipes.clear();
    data.ids.clear();
    for recipe in recipes {
        insert(&mut data, recipe);
    }
    ACTIVE.store(
        !data.recipes.is_empty() || data.ids.iter().any(|id| is_built_in(id)),
        Ordering::Release,
    );
}

/// One more recipe (plugin registration).
pub fn add_data_pack_recipe(recipe: &DynamicRecipe) {
    let mut data = DATA_PACK.write().unwrap_or_else(PoisonError::into_inner);
    insert(&mut data, recipe);
    ACTIVE.store(
        !data.recipes.is_empty() || data.ids.iter().any(|id| is_built_in(id)),
        Ordering::Release,
    );
}

fn built_in(recipe: &CookingRecipeType) -> &CookingRecipe {
    match recipe {
        CookingRecipeType::Blasting(r)
        | CookingRecipeType::Smelting(r)
        | CookingRecipeType::Smoking(r)
        | CookingRecipeType::CampfireCooking(r) => r,
    }
}

fn is_built_in(id: &str) -> bool {
    RECIPES_COOKING.iter().any(|r| built_in(r).recipe_id == id)
}

/// The first recipe of `kind` matching `item`, in identifier order.
#[must_use]
pub fn find_cooking_recipe(
    item: &'static Item,
    kind: CookingRecipeKind,
) -> Option<&'static CookingRecipe> {
    if item.id == Item::AIR.id {
        return None;
    }
    if !ACTIVE.load(Ordering::Acquire) {
        return get_cooking_recipe_with_ingredient(item, kind);
    }
    let wanted = std::mem::discriminant(&kind);
    let data = DATA_PACK.read().unwrap_or_else(PoisonError::into_inner);
    let packs = data
        .recipes
        .iter()
        .filter(|(k, r)| std::mem::discriminant(k) == wanted && r.ingredient.match_item(item))
        .map(|(_, r)| *r);
    let built_ins = RECIPES_COOKING
        .iter()
        .filter(|r| std::mem::discriminant(&CookingRecipeKind::from(*r)) == wanted)
        .map(built_in)
        .filter(|r| {
            r.ingredient.match_item(item) && !data.ids.iter().any(|id| id.as_str() == r.recipe_id)
        });
    packs
        .chain(built_ins)
        .min_by(|a, b| {
            compare_recipe_ids(split_recipe_id(a.recipe_id), split_recipe_id(b.recipe_id))
        })
}

/// Experience of one use of the cooking recipe `recipe_id`, `None` if it no longer exists.
#[must_use]
pub fn cooking_recipe_experience(recipe_id: &str) -> Option<f32> {
    if ACTIVE.load(Ordering::Acquire) {
        let data = DATA_PACK.read().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, r)) = data.recipes.iter().find(|(_, r)| r.recipe_id == recipe_id) {
            return Some(r.experience);
        }
        if data.ids.iter().any(|id| id == recipe_id) {
            return None;
        }
    }
    get_recipe_experience(recipe_id)
}
