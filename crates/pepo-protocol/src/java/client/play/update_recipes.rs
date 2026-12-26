use super::recipe_book_add::{
    resolve_item_tag, write_dynamic_ingredient_holderset, write_dynamic_result_slot_display,
    write_ingredient_holderset, write_item_stack_slot_display,
};
use crate::codec::recipe::{
    DynamicRecipe, OwnedCookingRecipeType, OwnedRecipeIngredient, OwnedStonecutterRecipe,
};
use crate::codec::var_int::VarInt;
use crate::{
    ClientPacket, ServerPacket,
    ser::{NetworkReadSliceExt, NetworkWriteExt, ReadingError, WritingError},
};
use pepo_data::item::Item;
use pepo_data::packet::clientbound::play::UPDATE_RECIPES;
use pepo_data::potion_brewing::BREWING_RECIPES;
use pepo_data::recipes::{
    CookingRecipeType, RECIPES_COOKING, RECIPES_SMITHING_TRANSFORM, RECIPES_SMITHING_TRIM,
    RECIPES_STONECUTTING, RecipeIngredientTypes, StonecutterRecipe,
};
use pepo_macros::java_packet;
use pepo_util::version::JavaMinecraftVersion;
use std::collections::{BTreeSet, HashSet};

#[java_packet(UPDATE_RECIPES)]
pub struct CUpdateRecipes<'a> {
    pub raw_data: &'a [u8],
}

impl<'a> CUpdateRecipes<'a> {
    #[must_use]
    pub const fn new(raw_data: &'a [u8]) -> Self {
        Self { raw_data }
    }
}

impl ClientPacket for CUpdateRecipes<'_> {
    fn write_packet_data(
        &self,
        mut write: impl std::io::Write,
        _version: &JavaMinecraftVersion,
    ) -> Result<(), WritingError> {
        write.write_slice(self.raw_data)?;
        Ok(())
    }
}

impl<'a> ServerPacket<'a> for CUpdateRecipes<'a> {
    fn read(bytebuf: &mut &'a [u8], _version: &JavaMinecraftVersion) -> Result<Self, ReadingError> {
        let raw_data = bytebuf.read_remaining_slice_borrowed(usize::MAX)?;
        Ok(Self { raw_data })
    }
}

/// Items an ingredient accepts (tags expanded), by item id.
fn ingredient_items(
    ingredient: &RecipeIngredientTypes,
    version: JavaMinecraftVersion,
    out: &mut BTreeSet<u16>,
) {
    let by_name =
        |name: &str| Item::from_registry_key(name.strip_prefix("minecraft:").unwrap_or(name));
    match ingredient {
        RecipeIngredientTypes::Simple(name) => out.extend(by_name(name).map(|i| i.id)),
        RecipeIngredientTypes::OneOf(names) => {
            out.extend(names.iter().filter_map(|n| by_name(n)).map(|i| i.id));
        }
        RecipeIngredientTypes::Tagged(tag) => {
            out.extend(
                resolve_item_tag(tag, version)
                    .unwrap_or_default()
                    .iter()
                    .map(|i| i.id),
            );
        }
    }
}

fn owned_ingredient_items(
    ingredient: &OwnedRecipeIngredient,
    version: JavaMinecraftVersion,
    out: &mut BTreeSet<u16>,
) {
    let by_name =
        |name: &str| Item::from_registry_key(name.strip_prefix("minecraft:").unwrap_or(name));
    match ingredient {
        OwnedRecipeIngredient::Simple(name) => out.extend(by_name(name).map(|i| i.id)),
        OwnedRecipeIngredient::OneOf(names) => {
            out.extend(names.iter().filter_map(|n| by_name(n)).map(|i| i.id));
        }
        OwnedRecipeIngredient::Tagged(tag) => {
            out.extend(
                resolve_item_tag(tag, version)
                    .unwrap_or_default()
                    .iter()
                    .map(|i| i.id),
            );
        }
    }
}

/// `((path, namespace), built-in or data pack recipe)`, the key vanilla orders the stonecutter list by.
type StonecutterEntry<'a> = (
    (&'a str, &'a str),
    Result<&'a StonecutterRecipe, &'a OwnedStonecutterRecipe>,
);

fn write_stonecutter_list(
    out: &mut Vec<u8>,
    version: JavaMinecraftVersion,
    dynamic: &[DynamicRecipe],
    is_replaced: &dyn Fn(&str) -> bool,
) -> Result<(), WritingError> {
    // `((path, namespace), built-in index or data pack recipe)`
    let mut stonecutting: Vec<StonecutterEntry> = RECIPES_STONECUTTING
        .iter()
        .filter(|r| !is_replaced(r.id))
        .map(|r| ((r.id, "minecraft"), Ok(r)))
        .collect();
    for recipe in dynamic {
        if let DynamicRecipe::Stonecutting(r) = recipe {
            let (namespace, path) = r
                .recipe_id
                .split_once(':')
                .unwrap_or(("minecraft", &r.recipe_id));
            stonecutting.push(((path, namespace), Err(r)));
        }
    }
    stonecutting.sort_by_key(|(id, _)| *id);
    out.write_var_int(&VarInt(stonecutting.len() as i32))?;
    for (_, recipe) in stonecutting {
        match recipe {
            Ok(r) => {
                write_ingredient_holderset(out, &r.ingredient, version)?;
                match Item::from_registry_key(
                    r.result
                        .id
                        .strip_prefix("minecraft:")
                        .unwrap_or(r.result.id),
                ) {
                    Some(item) => {
                        write_item_stack_slot_display(out, item, r.result.count, version)?;
                    }
                    None => out.write_var_int(&VarInt(0))?,
                }
            }
            Err(r) => {
                write_dynamic_ingredient_holderset(out, &r.ingredient, version)?;
                write_dynamic_result_slot_display(out, &r.result, version)?;
            }
        }
    }
    Ok(())
}

fn add_dynamic_property_items(
    sets: &mut [(&str, BTreeSet<u16>)],
    version: JavaMinecraftVersion,
    dynamic: &[DynamicRecipe],
) {
    for recipe in dynamic {
        let mut add_owned = |key: &str, ingredient: &OwnedRecipeIngredient| {
            if let Some((_, set)) = sets.iter_mut().find(|(k, _)| *k == key) {
                owned_ingredient_items(ingredient, version, set);
            }
        };
        match recipe {
            DynamicRecipe::Cooking(cooking) => {
                let (key, recipe) = match cooking {
                    OwnedCookingRecipeType::Blasting(r) => ("blast_furnace_input", r),
                    OwnedCookingRecipeType::Smelting(r) => ("furnace_input", r),
                    OwnedCookingRecipeType::Smoking(r) => ("smoker_input", r),
                    OwnedCookingRecipeType::CampfireCooking(r) => ("campfire_input", r),
                };
                add_owned(key, &recipe.ingredient);
            }
            DynamicRecipe::SmithingTransform(r) => {
                if let Some(template) = &r.template {
                    add_owned("smithing_template", template);
                }
                add_owned("smithing_base", &r.base);
                if let Some(addition) = &r.addition {
                    add_owned("smithing_addition", addition);
                }
            }
            DynamicRecipe::SmithingTrim(r) => {
                if let Some(template) = &r.template {
                    add_owned("smithing_template", template);
                }
                add_owned("smithing_base", &r.base);
                if let Some(addition) = &r.addition {
                    add_owned("smithing_addition", addition);
                }
            }
            DynamicRecipe::Brewing(r) => {
                for (key, name) in [
                    ("brewing_input", &r.input_item),
                    ("brewing_reagent", &r.reagent),
                ] {
                    let ingredient = if name.starts_with('#') {
                        OwnedRecipeIngredient::Tagged(name.clone())
                    } else {
                        OwnedRecipeIngredient::Simple(name.clone())
                    };
                    add_owned(key, &ingredient);
                }
            }
            _ => {}
        }
    }
}

/// The `update_recipes` payload of vanilla 26.3 (`ClientboundUpdateRecipesPacket`).
///
/// The nine recipe property sets the client uses to validate slot input (smithing, furnace family, campfire, brewing stand) and the stonecutter recipes it lists in its menu.
///
/// Vanilla writes the property sets in hash map order and the items of a set in hash set order (both vary between runs), here the sets
/// are sorted by key and the items by id. `dynamic` are the data pack and plugin recipes: they replace built-in recipes of
/// the same identifier, and the stonecutter list is in identifier order (path, then namespace).
///
/// # Errors
/// Fails when a write fails.
pub fn write_update_recipes(
    version: JavaMinecraftVersion,
    dynamic: &[DynamicRecipe],
) -> Result<Vec<u8>, WritingError> {
    let replaced: HashSet<&str> = dynamic
        .iter()
        .filter_map(DynamicRecipe::recipe_id)
        .collect();
    let is_replaced = |path: &str| {
        !replaced.is_empty() && replaced.contains(format!("minecraft:{path}").as_str())
    };
    let mut sets: Vec<(&str, BTreeSet<u16>)> = [
        "blast_furnace_input",
        "brewing_input",
        "brewing_reagent",
        "campfire_input",
        "furnace_input",
        "smithing_addition",
        "smithing_base",
        "smithing_template",
        "smoker_input",
    ]
    .iter()
    .map(|k| (*k, BTreeSet::new()))
    .collect();
    let mut add = |key: &str, ing: &RecipeIngredientTypes| {
        if let Some((_, set)) = sets.iter_mut().find(|(k, _)| *k == key) {
            ingredient_items(ing, version, set);
        }
    };
    for r in RECIPES_COOKING {
        let (key, recipe) = match r {
            CookingRecipeType::Blasting(r) => ("blast_furnace_input", r),
            CookingRecipeType::Smelting(r) => ("furnace_input", r),
            CookingRecipeType::Smoking(r) => ("smoker_input", r),
            CookingRecipeType::CampfireCooking(r) => ("campfire_input", r),
        };
        if !replaced.contains(recipe.recipe_id) {
            add(key, &recipe.ingredient);
        }
    }
    for r in RECIPES_SMITHING_TRANSFORM {
        if is_replaced(r.id) {
            continue;
        }
        add("smithing_template", &r.template);
        add("smithing_base", &r.base);
        add("smithing_addition", &r.addition);
    }
    for r in RECIPES_SMITHING_TRIM {
        if is_replaced(r.id) {
            continue;
        }
        add("smithing_template", &r.template);
        add("smithing_base", &r.base);
        add("smithing_addition", &r.addition);
    }
    for r in &BREWING_RECIPES {
        for (key, item) in [
            ("brewing_input", r.from_item),
            ("brewing_reagent", r.ingredient),
        ] {
            if let Some((_, set)) = sets.iter_mut().find(|(k, _)| *k == key) {
                set.insert(item.id);
            }
        }
    }
    add_dynamic_property_items(&mut sets, version, dynamic);
    let mut out = Vec::with_capacity(8192);
    out.write_var_int(&VarInt(sets.len() as i32))?;
    for (key, items) in &sets {
        out.write_string(&format!("minecraft:{key}"))?;
        out.write_var_int(&VarInt(items.len() as i32))?;
        for id in items {
            out.write_var_int(&VarInt(i32::from(crate::java::multiversion::item(
                version, *id,
            ))))?;
        }
    }
    write_stonecutter_list(&mut out, version, dynamic, &is_replaced)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::recipe::{OwnedCookingRecipe, OwnedRecipeResult, StaticComponents};
    use pepo_data::recipes::RecipeCategoryTypes;

    #[test]
    fn data_pack_recipes_reach_the_property_sets_and_the_stonecutter_list() {
        let version = JavaMinecraftVersion::V_26_4;
        let result = || OwnedRecipeResult {
            item_id: "minecraft:diamond".to_owned(),
            count: 1,
            components: None,
            patch: StaticComponents(&[]),
        };
        let smelting =
            DynamicRecipe::Cooking(OwnedCookingRecipeType::Smelting(OwnedCookingRecipe {
                recipe_id: "test:stick".to_owned(),
                category: RecipeCategoryTypes::Misc,
                group: None,
                ingredient: OwnedRecipeIngredient::Simple("minecraft:stick".to_owned()),
                cooking_time: 200,
                experience: 0.0,
                result: result(),
            }));
        let cutting = DynamicRecipe::Stonecutting(OwnedStonecutterRecipe {
            recipe_id: "test:dirt".to_owned(),
            group: None,
            ingredient: OwnedRecipeIngredient::Simple("minecraft:dirt".to_owned()),
            result: result(),
        });

        let plain = write_update_recipes(version, &[]).unwrap();
        let cooking = write_update_recipes(version, &[smelting]).unwrap();
        let with_cutting = write_update_recipes(version, &[cutting]).unwrap();

        // one more item id in `furnace_input`, one more entry in the stonecutter list
        assert!(cooking.len() > plain.len());
        assert!(with_cutting.len() > plain.len());
    }
}
