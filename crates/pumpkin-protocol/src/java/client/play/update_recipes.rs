use super::recipe_book_add::{
    resolve_item_tag, write_ingredient_holderset, write_item_stack_slot_display,
};
use crate::codec::var_int::VarInt;
use crate::{
    ClientPacket, ServerPacket,
    ser::{NetworkReadSliceExt, NetworkWriteExt, ReadingError, WritingError},
};
use pumpkin_data::item::Item;
use pumpkin_data::packet::clientbound::play::UPDATE_RECIPES;
use pumpkin_data::potion_brewing::BREWING_RECIPES;
use pumpkin_data::recipes::{
    CookingRecipeType, RECIPES_COOKING, RECIPES_SMITHING_TRANSFORM, RECIPES_SMITHING_TRIM,
    RECIPES_STONECUTTING, RecipeIngredientTypes,
};
use pumpkin_macros::java_packet;
use pumpkin_util::version::JavaMinecraftVersion;
use std::collections::BTreeSet;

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

/// The `update_recipes` payload of vanilla 26.3 (`ClientboundUpdateRecipesPacket`).
///
/// The nine recipe property sets the client uses to validate slot input (smithing, furnace family, campfire, brewing stand) and the stonecutter recipes it lists in its menu.
///
/// Vanilla writes the property sets in hash map order and the items of a set in hash set order (both vary between runs), here the sets
/// are sorted by key and the items by id. Data pack recipes are not part of it (they are sent as recipe book entries only).
///
/// # Errors
/// Fails when a write fails.
pub fn write_update_recipes(version: JavaMinecraftVersion) -> Result<Vec<u8>, WritingError> {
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
        add(key, &recipe.ingredient);
    }
    for r in RECIPES_SMITHING_TRANSFORM {
        add("smithing_template", &r.template);
        add("smithing_base", &r.base);
        add("smithing_addition", &r.addition);
    }
    for r in RECIPES_SMITHING_TRIM {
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
    out.write_var_int(&VarInt(RECIPES_STONECUTTING.len() as i32))?;
    for r in RECIPES_STONECUTTING {
        write_ingredient_holderset(&mut out, &r.ingredient, version)?;
        match Item::from_registry_key(
            r.result
                .id
                .strip_prefix("minecraft:")
                .unwrap_or(r.result.id),
        ) {
            Some(item) => write_item_stack_slot_display(&mut out, item, r.result.count, version)?,
            None => out.write_var_int(&VarInt(0))?,
        }
    }
    Ok(out)
}
