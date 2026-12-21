use pumpkin_protocol::codec::recipe::DynamicRecipe;

pub trait RecipeProvider: Send + Sync {
    fn get_dynamic_recipes(&self) -> Vec<DynamicRecipe>;

    /// Returns the current scale for a server-owned map ID, when map data is available.
    fn get_map_scale(&self, _map_id: i32) -> Option<i8> {
        None
    }
}

#[derive(Clone, Copy)]
pub enum GenericRecipe<'a> {
    Vanilla(&'a pumpkin_data::recipes::CraftingRecipeTypes),
    Dynamic(&'a pumpkin_protocol::codec::recipe::OwnedCraftingRecipe),
}

#[derive(Clone, Copy)]
pub enum IngredientRef<'a> {
    Vanilla(&'a pumpkin_data::recipes::RecipeIngredientTypes),
    Dynamic(&'a pumpkin_protocol::codec::recipe::OwnedRecipeIngredient),
}

impl IngredientRef<'_> {
    #[must_use]
    pub fn match_item(&self, item: &pumpkin_data::item::Item) -> bool {
        match self {
            Self::Vanilla(v) => v.match_item(item),
            Self::Dynamic(d) => d.match_item(item),
        }
    }
}

/// Splits a recipe identifier into `(namespace, path)`; a missing namespace is `minecraft`.
#[must_use]
pub fn split_recipe_id(id: &str) -> (&str, &str) {
    id.split_once(':').unwrap_or(("minecraft", id))
}

/// Vanilla `Identifier.compareTo`: path first, then namespace.
///
/// The recipe registry is filled in this
/// order (`ResourceManagerRegistryLoadTask` sorts the loaded elements by identifier), so it is the
/// order in which recipes of a type are tried and offered.
#[must_use]
pub fn compare_recipe_ids(a: (&str, &str), b: (&str, &str)) -> std::cmp::Ordering {
    a.1.cmp(b.1).then_with(|| a.0.cmp(b.0))
}

/// Data pack recipes after identifier resolution: a later pack's file replaces an earlier one with
/// the same identifier, so only the last recipe per identifier is effective.
///
/// Returns them together
/// with the set of identifier paths in the `minecraft` namespace they replace among the built-in
/// recipes (a data pack file with a built-in's identifier replaces it whatever its recipe type).
#[must_use]
pub fn effective_dynamic_recipes(
    dynamic: &[DynamicRecipe],
) -> (Vec<&DynamicRecipe>, std::collections::HashSet<&str>) {
    let mut last: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    for (i, r) in dynamic.iter().enumerate() {
        if let Some(id) = r.recipe_id() {
            last.insert(id, i);
        }
    }
    let mut out = Vec::with_capacity(dynamic.len());
    let mut overridden = std::collections::HashSet::new();
    for (i, r) in dynamic.iter().enumerate() {
        let Some(id) = r.recipe_id() else { continue };
        if last.get(id) != Some(&i) {
            continue;
        }
        let (ns, path) = split_recipe_id(id);
        if ns == "minecraft" {
            overridden.insert(path);
        }
        out.push(r);
    }
    (out, overridden)
}
