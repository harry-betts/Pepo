use std::sync::{Arc, RwLock, Weak};

use pumpkin_inventory::crafting::cooking;
use pumpkin_inventory::crafting::recipe_provider::RecipeProvider;
pub use pumpkin_protocol::codec::recipe::DynamicRecipe;

use super::Server;
use pumpkin_data::dimension::Dimension;

pub struct RecipeManager {
    dynamic_recipes: RwLock<Vec<DynamicRecipe>>,
}

impl Default for RecipeManager {
    fn default() -> Self {
        Self::new()
    }
}

impl RecipeManager {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            dynamic_recipes: RwLock::new(Vec::new()),
        }
    }

    pub fn add_recipe(&self, recipe: DynamicRecipe) {
        let mut recipes = self
            .dynamic_recipes
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        cooking::add_data_pack_recipe(&recipe);
        pumpkin_inventory::brewing::recipes::add_data_pack_recipe(&recipe);
        recipes.push(recipe);
    }

    pub fn add_recipes(&self, new_recipes: impl IntoIterator<Item = DynamicRecipe>) {
        let mut recipes = self
            .dynamic_recipes
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for recipe in new_recipes {
            cooking::add_data_pack_recipe(&recipe);
            pumpkin_inventory::brewing::recipes::add_data_pack_recipe(&recipe);
            recipes.push(recipe);
        }
    }

    pub fn set_recipes(&self, new_recipes: Vec<DynamicRecipe>) {
        let mut recipes = self
            .dynamic_recipes
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        cooking::set_data_pack_recipes(&new_recipes);
        pumpkin_inventory::brewing::recipes::set_data_pack_recipes(&new_recipes);
        *recipes = new_recipes;
    }

    pub fn clear(&self) {
        let mut recipes = self
            .dynamic_recipes
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        recipes.clear();
        cooking::set_data_pack_recipes(&[]);
        pumpkin_inventory::brewing::recipes::set_data_pack_recipes(&[]);
    }

    pub fn get_dynamic_recipes_internal(&self) -> Vec<DynamicRecipe> {
        self.dynamic_recipes
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
}

impl RecipeProvider for RecipeManager {
    fn get_dynamic_recipes(&self) -> Vec<DynamicRecipe> {
        self.dynamic_recipes
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
}

pub struct WorldRecipeProvider {
    server: Weak<Server>,
    dimension: Dimension,
}

impl WorldRecipeProvider {
    #[must_use]
    pub fn new(server: &Arc<Server>, dimension: Dimension) -> Self {
        Self {
            server: Arc::downgrade(server),
            dimension,
        }
    }
}

impl RecipeProvider for WorldRecipeProvider {
    fn get_dynamic_recipes(&self) -> Vec<DynamicRecipe> {
        self.server
            .upgrade()
            .map(|server| server.recipe_manager.get_dynamic_recipes_internal())
            .unwrap_or_default()
    }

    fn get_map_scale(&self, map_id: i32) -> Option<i8> {
        self.server
            .upgrade()?
            .map_manager
            .get_map(map_id)?
            .lock()
            .ok()
            .filter(|map| map.dimension.minecraft_name == self.dimension.minecraft_name)
            .map(|map| map.scale)
    }
}
