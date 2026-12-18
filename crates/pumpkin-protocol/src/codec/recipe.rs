use pumpkin_data::recipes::RecipeCategoryTypes;

use pumpkin_data::item::Item;
use pumpkin_data::tag::Taggable;

#[derive(Clone, Debug)]
pub enum OwnedRecipeIngredient {
    Simple(String),
    Tagged(String),
    OneOf(Vec<String>),
}

impl OwnedRecipeIngredient {
    #[must_use]
    pub fn match_item(&self, item: &Item) -> bool {
        match self {
            Self::Simple(id) => {
                let name = format!("minecraft:{}", item.registry_key);
                name == *id
            }
            Self::Tagged(tag) => item.is_tagged_with(tag).unwrap_or(false),
            Self::OneOf(ids) => {
                let name = format!("minecraft:{}", item.registry_key);
                ids.contains(&name)
            }
        }
    }
}

/// Component patch of a data pack recipe result (leaked once at load time so recipe matching can hand the
/// same `&'static` data to the built-in result machinery).
#[derive(Clone, Copy, Default)]
pub struct StaticComponents(
    pub  &'static [(
        pumpkin_data::data_component::DataComponent,
        &'static dyn pumpkin_data::data_component_impl::DataComponentImpl,
    )],
);

impl std::fmt::Debug for StaticComponents {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "StaticComponents({})", self.0.len())
    }
}

#[derive(Clone, Debug)]
pub struct OwnedRecipeResult {
    pub item_id: String,
    pub count: u8,
    /// The result's `components` object as written in the recipe file (component name -> value), when present.
    pub components: Option<serde_json::Value>,
    /// The decoded components of `components`; a removal (`"!minecraft:x"`) is a `RemovedComponent` marker.
    pub patch: StaticComponents,
}

#[derive(Clone, Debug)]
pub enum OwnedCraftingRecipe {
    Shaped {
        recipe_id: Option<String>,
        category: RecipeCategoryTypes,
        group: Option<String>,
        show_notification: bool,
        key: Vec<(char, OwnedRecipeIngredient)>,
        pattern: Vec<String>,
        result: OwnedRecipeResult,
    },
    Shapeless {
        recipe_id: Option<String>,
        category: RecipeCategoryTypes,
        group: Option<String>,
        ingredients: Vec<OwnedRecipeIngredient>,
        result: OwnedRecipeResult,
    },
}

#[derive(Clone, Debug)]
pub struct OwnedCookingRecipe {
    pub recipe_id: String,
    pub category: RecipeCategoryTypes,
    pub group: Option<String>,
    pub ingredient: OwnedRecipeIngredient,
    pub cooking_time: i32,
    pub experience: f32,
    pub result: OwnedRecipeResult,
}

#[derive(Clone, Debug)]
pub enum OwnedCookingRecipeType {
    Blasting(OwnedCookingRecipe),
    Smelting(OwnedCookingRecipe),
    Smoking(OwnedCookingRecipe),
    CampfireCooking(OwnedCookingRecipe),
}

#[derive(Clone, Debug)]
pub struct OwnedBrewingRecipe {
    pub recipe_id: String,
    pub input_item: String,
    pub input_potion: Option<String>,
    pub reagent: String,
    pub output_item: String,
    pub output_potion: Option<String>,
}

#[derive(Clone, Debug)]
pub struct OwnedStonecutterRecipe {
    pub recipe_id: String,
    pub group: Option<String>,
    pub ingredient: OwnedRecipeIngredient,
    pub result: OwnedRecipeResult,
}

#[derive(Clone, Debug)]
pub struct OwnedSmithingTransformRecipe {
    pub recipe_id: String,
    /// `None` = the recipe has no template slot ingredient (vanilla: optional, the slot must be empty).
    pub template: Option<OwnedRecipeIngredient>,
    pub base: OwnedRecipeIngredient,
    /// `None` = the recipe has no addition slot ingredient (vanilla: optional, the slot must be empty).
    pub addition: Option<OwnedRecipeIngredient>,
    pub result: OwnedRecipeResult,
}

#[derive(Clone, Debug)]
pub struct OwnedSmithingTrimRecipe {
    pub recipe_id: String,
    pub template: Option<OwnedRecipeIngredient>,
    pub base: OwnedRecipeIngredient,
    pub addition: Option<OwnedRecipeIngredient>,
    pub pattern: String,
}

#[derive(Clone, Debug)]
pub struct OwnedSpecialCraftingRecipe {
    pub recipe_id: String,
    pub category: RecipeCategoryTypes,
    pub group: Option<String>,
    pub result: Option<OwnedRecipeResult>,
    /// The recipe in the shape of the built-in special table (kind, ingredients by role, result), built once
    /// at load time: special / dye / imbue recipes run through the same assembly code as the built-in ones.
    pub compiled: &'static pumpkin_data::recipes::SpecialRecipe,
}

/// `crafting_decorated_pot`: the four sherd/brick ingredients (back, left, right, front) and the result.
#[derive(Clone, Debug)]
pub struct OwnedDecoratedPotRecipe {
    pub recipe_id: String,
    pub back: OwnedRecipeIngredient,
    pub left: OwnedRecipeIngredient,
    pub right: OwnedRecipeIngredient,
    pub front: OwnedRecipeIngredient,
    pub result: OwnedRecipeResult,
}

#[derive(Clone, Debug)]
pub enum DynamicRecipe {
    Crafting(OwnedCraftingRecipe),
    Cooking(OwnedCookingRecipeType),
    Brewing(OwnedBrewingRecipe),
    Stonecutting(OwnedStonecutterRecipe),
    SmithingTransform(OwnedSmithingTransformRecipe),
    SmithingTrim(OwnedSmithingTrimRecipe),
    SpecialCrafting(OwnedSpecialCraftingRecipe),
    Transmute(OwnedTransmuteRecipe),
    DecoratedPot(OwnedDecoratedPotRecipe),
}

impl DynamicRecipe {
    #[must_use]
    pub fn recipe_id(&self) -> Option<&str> {
        match self {
            Self::Crafting(
                OwnedCraftingRecipe::Shaped { recipe_id, .. }
                | OwnedCraftingRecipe::Shapeless { recipe_id, .. },
            ) => recipe_id.as_deref(),
            Self::Cooking(
                OwnedCookingRecipeType::Blasting(r)
                | OwnedCookingRecipeType::Smelting(r)
                | OwnedCookingRecipeType::Smoking(r)
                | OwnedCookingRecipeType::CampfireCooking(r),
            ) => Some(&r.recipe_id),
            Self::Brewing(r) => Some(&r.recipe_id),
            Self::Stonecutting(r) => Some(&r.recipe_id),
            Self::SmithingTransform(r) => Some(&r.recipe_id),
            Self::SmithingTrim(r) => Some(&r.recipe_id),
            Self::SpecialCrafting(r) => Some(&r.recipe_id),
            Self::Transmute(r) => Some(&r.recipe_id),
            Self::DecoratedPot(r) => Some(&r.recipe_id),
        }
    }
}

/// `crafting_transmute`: the result is a copy of the `input` stack (components kept) turned into the
/// result item (or the input item when `result.id` is absent), with `material` items consumed.
#[derive(Clone, Debug)]
pub struct OwnedTransmuteRecipe {
    pub recipe_id: String,
    pub category: RecipeCategoryTypes,
    pub group: Option<String>,
    pub input: OwnedRecipeIngredient,
    pub material: OwnedRecipeIngredient,
    /// `material_count` bounds (min, max), default exactly one.
    pub material_count: Option<(i32, i32)>,
    pub add_material_count_to_result: Option<bool>,
    /// `item_id` is empty when the recipe keeps the input item.
    pub result: OwnedRecipeResult,
    /// Generic transmute in the shape of the built-in special table (`MapCloning` kind runs `transmute_result`).
    pub compiled: &'static pumpkin_data::recipes::SpecialRecipe,
}
