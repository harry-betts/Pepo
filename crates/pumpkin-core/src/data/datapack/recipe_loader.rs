use super::context_provider_loader::json_value_to_nbt;
use pumpkin_data::data_component::DataComponent;
use pumpkin_data::item::Item;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::potion::Potion;
use pumpkin_data::recipes::{
    RecipeCategoryTypes, RecipeIngredientTypes, RecipeResultStruct, SpecialRecipe,
    SpecialRecipeKind,
};
use pumpkin_data::tag::{RegistryKey, get_tag_values};
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_protocol::codec::recipe::{
    DynamicRecipe, OwnedBrewingRecipe, OwnedCookingRecipe, OwnedCookingRecipeType,
    OwnedCraftingRecipe, OwnedDecoratedPotRecipe, OwnedRecipeIngredient, OwnedRecipeResult,
    OwnedSmithingTransformRecipe, OwnedSmithingTrimRecipe, OwnedSpecialCraftingRecipe,
    OwnedStonecutterRecipe, OwnedTransmuteRecipe, StaticComponents,
};
use serde_json::Value;

/// Splits a vanilla `Identifier` string (`namespace:path`; a missing or empty namespace is `minecraft`)
/// and validates its characters (`[a-z0-9_.-]` namespace, additionally `/` in the path).
fn parse_identifier(s: &str) -> Option<(&str, &str)> {
    let (ns, path) = s.split_once(':').unwrap_or(("minecraft", s));
    let ns = if ns.is_empty() { "minecraft" } else { ns };
    let ns_ok = ns
        .bytes()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'_' | b'-' | b'.'));
    let path_ok = path.bytes().all(|c| {
        c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'_' | b'-' | b'.' | b'/')
    });
    (ns_ok && path_ok).then_some((ns, path))
}

/// A registered, non-air item (`Item.CODEC`).
fn item_known(id: &str) -> bool {
    parse_identifier(id)
        .filter(|(ns, _)| *ns == "minecraft")
        .is_some_and(|(_, path)| path != "air" && Item::from_registry_key(path).is_some())
}

fn item_tag_known(tag: &str) -> bool {
    let Some((ns, path)) = parse_identifier(tag) else {
        return false;
    };
    let full = format!("{ns}:{path}");
    get_tag_values(RegistryKey::Item, &full).is_some()
        || (ns == "minecraft" && get_tag_values(RegistryKey::Item, path).is_some())
}

/// `Codec.INT` over a JSON number (Gson `intValue`: wraps instead of failing); non-numbers fail.
fn json_int(v: &Value) -> Option<i32> {
    let n = v.as_number()?;
    if let Some(i) = n.as_i64() {
        Some(i as i32)
    } else if let Some(u) = n.as_u64() {
        Some(u as i32)
    } else {
        let f = n.as_f64()?;
        Some((f.trunc() as i128) as i32)
    }
}

/// The component patch of a recipe result. The patch lives as long as the server, so results with the same
/// components share it and reloading the data packs does not leak another copy.
fn shared_patch(key: &str, compound: &NbtCompound) -> Option<StaticComponents> {
    static PATCHES: std::sync::LazyLock<
        std::sync::Mutex<std::collections::HashMap<String, StaticComponents>>,
    > = std::sync::LazyLock::new(Default::default);
    let mut patches = PATCHES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(patch) = patches.get(key) {
        return Some(StaticComponents(patch.0));
    }
    let decoded = ItemStack::read_item_stack(compound)?;
    let patch: Vec<_> = decoded
        .patch
        .iter()
        .map(|(id, v)| {
            let v: &'static dyn pumpkin_data::data_component_impl::DataComponentImpl = match v {
                Some(v) => Box::leak(v.clone_dyn()),
                // `"!minecraft:x"`: the marker the crafting handlers turn into a removal
                None => &pumpkin_data::data_component_impl::REMOVED_COMPONENT,
            };
            (*id, v)
        })
        .collect();
    let patch: &'static [_] = Box::leak(patch.into_boxed_slice());
    patches.insert(key.to_owned(), StaticComponents(patch));
    Some(StaticComponents(patch))
}

fn leak_str(s: &str) -> &'static str {
    Box::leak(s.to_owned().into_boxed_str())
}

/// Recipes are compiled into `&'static` data once per load (leaked: a few hundred bytes per data pack recipe)
/// so the crafting handler can run them through the same assembly code as the built-in tables.
fn leak_ingredient(i: &OwnedRecipeIngredient) -> RecipeIngredientTypes {
    match i {
        OwnedRecipeIngredient::Simple(s) => RecipeIngredientTypes::Simple(leak_str(s)),
        OwnedRecipeIngredient::Tagged(s) => RecipeIngredientTypes::Tagged(leak_str(s)),
        OwnedRecipeIngredient::OneOf(l) => RecipeIngredientTypes::OneOf(Box::leak(
            l.iter()
                .map(|x| leak_str(x))
                .collect::<Vec<_>>()
                .into_boxed_slice(),
        )),
    }
}

fn leak_result(r: &OwnedRecipeResult) -> RecipeResultStruct {
    RecipeResultStruct {
        id: leak_str(&r.item_id),
        count: r.count,
        components: r.patch.0,
    }
}

fn compile_special(
    recipe_id: &str,
    kind: SpecialRecipeKind,
    ingredients: Vec<(String, &OwnedRecipeIngredient)>,
    result: Option<&OwnedRecipeResult>,
    material_count: Option<(i32, i32)>,
    add_material_count_to_result: bool,
) -> &'static SpecialRecipe {
    let ingredients: Vec<(&'static str, RecipeIngredientTypes)> = ingredients
        .into_iter()
        .map(|(role, i)| (leak_str(&role), leak_ingredient(i)))
        .collect();
    Box::leak(Box::new(SpecialRecipe {
        recipe_id: leak_str(recipe_id),
        kind,
        group: None,
        ingredients: Box::leak(ingredients.into_boxed_slice()),
        // an id-less result (transmute keeps the input item) still carries its components
        result: result
            .filter(|r| !r.item_id.is_empty() || !r.patch.0.is_empty())
            .map(leak_result),
        material_count,
        add_material_count_to_result,
    }))
}

/// An optional field: absent or JSON `null` is `None`.
fn optional<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    value.get(key).filter(|v| !v.is_null())
}

#[must_use]
pub fn parse_recipe(namespace: &str, name: &str, json_str: &str) -> Option<DynamicRecipe> {
    let json_str = json_str.strip_prefix('\u{feff}').unwrap_or(json_str);
    let value: Value = serde_json::from_str(json_str).ok()?;
    let recipe_id = format!("{namespace}:{name}");
    let raw_type = value.as_object()?.get("type")?.as_str()?;
    let (type_ns, recipe_type) = parse_identifier(raw_type)?;
    if type_ns != "minecraft" {
        return None;
    }
    let recipe = parse_typed(recipe_type, recipe_id, &value)?;
    Some(recipe)
}

fn parse_typed(recipe_type: &str, recipe_id: String, value: &Value) -> Option<DynamicRecipe> {
    match recipe_type {
        "crafting_shaped" => parse_shaped(recipe_id, value).map(DynamicRecipe::Crafting),
        "crafting_shapeless" => parse_shapeless(recipe_id, value).map(DynamicRecipe::Crafting),
        "crafting_transmute" => parse_transmute(recipe_id, value).map(DynamicRecipe::Transmute),
        "crafting_dye" => parse_dye(recipe_id, value).map(DynamicRecipe::SpecialCrafting),
        "crafting_decorated_pot" => {
            parse_decorated_pot(recipe_id, value).map(DynamicRecipe::DecoratedPot)
        }
        "crafting_imbue" => parse_imbue(recipe_id, value).map(DynamicRecipe::SpecialCrafting),
        "stonecutting" => parse_stonecutting(recipe_id, value).map(DynamicRecipe::Stonecutting),
        "smithing_transform" => {
            parse_smithing_transform(recipe_id, value).map(DynamicRecipe::SmithingTransform)
        }
        "smithing_trim" => parse_smithing_trim(recipe_id, value).map(DynamicRecipe::SmithingTrim),
        s if SPECIAL_TYPES.contains(&s) => {
            let compiled = parse_special(&recipe_id, s, value)?;
            Some(DynamicRecipe::SpecialCrafting(OwnedSpecialCraftingRecipe {
                recipe_id,
                category: RecipeCategoryTypes::Misc,
                group: None,
                result: None,
                compiled,
            }))
        }
        "smelting" => parse_cooking(recipe_id, value)
            .map(|c| DynamicRecipe::Cooking(OwnedCookingRecipeType::Smelting(c))),
        "blasting" => parse_cooking(recipe_id, value)
            .map(|c| DynamicRecipe::Cooking(OwnedCookingRecipeType::Blasting(c))),
        "smoking" => parse_cooking(recipe_id, value)
            .map(|c| DynamicRecipe::Cooking(OwnedCookingRecipeType::Smoking(c))),
        "campfire_cooking" => parse_cooking(recipe_id, value)
            .map(|c| DynamicRecipe::Cooking(OwnedCookingRecipeType::CampfireCooking(c))),
        "brewing" => parse_brewing(recipe_id, value).map(DynamicRecipe::Brewing),
        _ => None,
    }
}

/// The `crafting_special_*` recipe serializers of 26.3 (hard-coded behaviour, the file only supplies the
/// ingredients) with their required ingredient fields.
const SPECIAL_TYPES: &[&str] = &[
    "crafting_special_bannerduplicate",
    "crafting_special_bookcloning",
    "crafting_special_firework_rocket",
    "crafting_special_firework_star",
    "crafting_special_firework_star_fade",
    "crafting_special_mapextending",
    "crafting_special_repairitem",
    "crafting_special_shielddecoration",
];

/// Parses a special recipe (fixed behaviour, the file supplies the ingredients) into the built-in table shape.
fn parse_special(
    recipe_id: &str,
    type_name: &str,
    value: &Value,
) -> Option<&'static SpecialRecipe> {
    let (kind, roles): (SpecialRecipeKind, &[&str]) = match type_name {
        "crafting_special_bannerduplicate" => (SpecialRecipeKind::BannerDuplicate, &["banner"]),
        "crafting_special_bookcloning" => (SpecialRecipeKind::BookCloning, &["source", "material"]),
        "crafting_special_firework_rocket" => (
            SpecialRecipeKind::FireworkRocket,
            &["shell", "fuel", "star"],
        ),
        "crafting_special_firework_star" => (
            SpecialRecipeKind::FireworkStar,
            &["trail", "twinkle", "fuel", "dye"],
        ),
        "crafting_special_firework_star_fade" => {
            (SpecialRecipeKind::FireworkStarFade, &["target", "dye"])
        }
        "crafting_special_mapextending" => (SpecialRecipeKind::MapExtending, &["map", "material"]),
        "crafting_special_repairitem" => (SpecialRecipeKind::RepairItem, &[]),
        "crafting_special_shielddecoration" => {
            (SpecialRecipeKind::ShieldDecoration, &["banner", "target"])
        }
        _ => return None,
    };
    let mut parsed: Vec<(String, OwnedRecipeIngredient)> = Vec::new();
    for key in roles {
        parsed.push(((*key).to_string(), parse_ingredient(value.get(*key)?)?));
    }
    if kind == SpecialRecipeKind::FireworkStar {
        let shapes = value.get("shapes")?.as_object()?;
        for (shape, ingredient) in shapes {
            // `FireworkExplosion.Shape` names
            if !["small_ball", "large_ball", "star", "creeper", "burst"].contains(&shape.as_str()) {
                return None;
            }
            parsed.push((format!("shapes/{shape}"), parse_ingredient(ingredient)?));
        }
    }
    let result = match kind {
        SpecialRecipeKind::RepairItem => None,
        // the map extension result is a required optional-id template
        SpecialRecipeKind::MapExtending => Some(parse_transmute_result(value.get("result")?)?),
        _ => Some(parse_result(value.get("result")?)?),
    };
    Some(compile_special(
        recipe_id,
        kind,
        parsed.iter().map(|(r, i)| (r.clone(), i)).collect(),
        result.as_ref(),
        None,
        false,
    ))
}

fn normalize_id(id: &str) -> String {
    match id.split_once(':') {
        Some(("", path)) => format!("minecraft:{path}"),
        Some(_) => id.to_string(),
        None => format!("minecraft:{id}"),
    }
}

/// `Ingredient.CODEC`: an item id, `#tag`, or a non-empty list of item ids (all must exist).
fn parse_ingredient(value: &Value) -> Option<OwnedRecipeIngredient> {
    match value {
        Value::String(s) => parse_ingredient_entry(s, true),
        Value::Array(arr) => {
            let ids = arr
                .iter()
                .map(|item| {
                    let s = item.as_str()?;
                    item_known(s).then(|| normalize_id(s))
                })
                .collect::<Option<Vec<_>>>()?;
            (!ids.is_empty()).then_some(OwnedRecipeIngredient::OneOf(ids))
        }
        _ => None,
    }
}

fn parse_ingredient_entry(s: &str, allow_tag: bool) -> Option<OwnedRecipeIngredient> {
    if let Some(tag) = s.strip_prefix('#') {
        return (allow_tag && item_tag_known(tag)).then(|| {
            let (ns, path) = parse_identifier(tag).unwrap_or(("minecraft", tag));
            OwnedRecipeIngredient::Tagged(format!("#{ns}:{path}"))
        });
    }
    item_known(s).then(|| OwnedRecipeIngredient::Simple(normalize_id(s)))
}

/// `ItemStackTemplate.CODEC`: an item id string, or an object with a known non-air `id`, optional
/// `count` 1..=99 and `components`.
fn parse_result(value: &Value) -> Option<OwnedRecipeResult> {
    if let Value::String(id) = value {
        return item_known(id).then(|| OwnedRecipeResult {
            item_id: normalize_id(id),
            count: 1,
            components: None,
            patch: StaticComponents::default(),
        });
    }
    let map = value.as_object()?;
    let id = map.get("id")?.as_str()?;
    if !item_known(id) {
        return None;
    }
    parse_result_rest(normalize_id(id), map)
}

fn parse_result_rest(
    item_id: String,
    map: &serde_json::Map<String, Value>,
) -> Option<OwnedRecipeResult> {
    let count = match map.get("count").filter(|c| !c.is_null()) {
        None => 1,
        Some(c) => {
            let n = json_int(c)?;
            if !(1..=99).contains(&n) {
                return None;
            }
            n as u8
        }
    };
    let mut patch_out = StaticComponents::default();
    let components = match map.get("components").filter(|c| !c.is_null()) {
        None => None,
        Some(Value::Object(obj)) => {
            for k in obj.keys() {
                let name = k.strip_prefix('!').unwrap_or(k);
                parse_identifier(name)?;
                DataComponent::try_from_name(name)?;
            }
            // the component values must decode (the same reader the item stack loader uses)
            let mut compound = NbtCompound::new();
            // (a transmute result without an id keeps the input item: validate the components against any item)
            compound.put_string(
                "id",
                if item_id.is_empty() {
                    "minecraft:stone".to_owned()
                } else {
                    item_id.clone()
                },
            );
            compound.put_int("count", 1);
            let mut tags = NbtCompound::new();
            for (k, v) in obj {
                check_component_value(k, v)?;
                // integer components accept JSON floats (Gson truncates)
                let v = match (k.as_str(), v) {
                    (
                        "minecraft:damage" | "damage" | "minecraft:repair_cost" | "repair_cost",
                        Value::Number(_),
                    ) => Value::from(json_int(v)?),
                    _ => v.clone(),
                };
                tags.put(k, json_value_to_nbt(&v));
            }
            compound.put_compound("components", tags);
            patch_out = shared_patch(&Value::Object(obj.clone()).to_string(), &compound)?;
            Some(Value::Object(obj.clone()))
        }
        Some(_) => return None,
    };
    Some(OwnedRecipeResult {
        item_id,
        count,
        components,
        patch: patch_out,
    })
}

/// Value rules the generic component reader does not enforce (vanilla codec ranges / registries).
fn check_component_value(key: &str, v: &Value) -> Option<()> {
    let name = key.strip_prefix('!').unwrap_or(key);
    if key.starts_with('!') {
        return Some(());
    }
    match name.strip_prefix("minecraft:").unwrap_or(name) {
        "repair_cost" | "damage" => (json_int(v)? >= 0).then_some(()),
        "enchantment_glint_override" => v.as_bool().map(|_| ()),
        "trim" => {
            let o = v.as_object()?;
            let m = o.get("material")?.as_str()?;
            let p = o.get("pattern")?.as_str()?;
            let (mn, mp) = parse_identifier(m)?;
            let (pn, pp) = parse_identifier(p)?;
            (mn == "minecraft"
                && pn == "minecraft"
                && TRIM_MATERIALS.contains(&mp)
                && TRIM_PATTERNS.contains(&pp))
            .then_some(())
        }
        "potion_contents" => match v {
            Value::Object(o) => match o.get("potion") {
                None => Some(()),
                Some(p) => {
                    let (n, path) = parse_identifier(p.as_str()?)?;
                    (n == "minecraft" && Potion::from_name(path).is_some()).then_some(())
                }
            },
            Value::String(p) => {
                let (n, path) = parse_identifier(p)?;
                (n == "minecraft" && Potion::from_name(path).is_some()).then_some(())
            }
            _ => Some(()),
        },
        _ => Some(()),
    }
}

const TRIM_MATERIALS: &[&str] = &[
    "amethyst",
    "copper",
    "diamond",
    "emerald",
    "gold",
    "iron",
    "lapis",
    "netherite",
    "quartz",
    "redstone",
    "resin",
];

/// `TransmuteResult`: like a result but the item `id` is optional (absent = keep the input item).
/// `TransmuteResult`: like a result but the item `id` is optional (absent = keep the input item).
fn parse_transmute_result(value: &Value) -> Option<OwnedRecipeResult> {
    if value.is_string() {
        return parse_result(value);
    }
    let map = value.as_object()?;
    match map.get("id").filter(|v| !v.is_null()) {
        None => parse_result_rest(String::new(), map),
        Some(id) => {
            let id = id.as_str()?;
            if !item_known(id) {
                return None;
            }
            parse_result_rest(normalize_id(id), map)
        }
    }
}

fn parse_category(
    value: Option<&Value>,
    allowed: &[(&str, RecipeCategoryTypes)],
) -> Option<RecipeCategoryTypes> {
    let Some(val) = value.filter(|v| !v.is_null()) else {
        return Some(RecipeCategoryTypes::Misc);
    };
    let val = val.as_str()?;
    allowed
        .iter()
        .find(|(name, _)| *name == val)
        .map(|(_, c)| c.clone())
}

/// `CraftingBookCategory`: building, redstone, equipment, misc.
fn parse_crafting_category(value: &Value) -> Option<RecipeCategoryTypes> {
    parse_category(
        value.get("category"),
        &[
            ("building", RecipeCategoryTypes::Building),
            ("redstone", RecipeCategoryTypes::Restone),
            ("equipment", RecipeCategoryTypes::Equipment),
            ("misc", RecipeCategoryTypes::Misc),
        ],
    )
}

/// `CookingBookCategory`: food, blocks, misc.
fn parse_cooking_category(value: &Value) -> Option<RecipeCategoryTypes> {
    parse_category(
        value.get("category"),
        &[
            ("food", RecipeCategoryTypes::Food),
            ("blocks", RecipeCategoryTypes::Blocks),
            ("misc", RecipeCategoryTypes::Misc),
        ],
    )
}

/// `group`: an optional string.
#[expect(
    clippy::option_option,
    reason = "the outer option says whether it is known, the inner is the value"
)]
fn parse_group(value: &Value) -> Option<Option<String>> {
    match optional(value, "group") {
        None => Some(None),
        Some(Value::String(s)) => Some(Some(s.clone())),
        Some(_) => None,
    }
}

/// Vanilla `ShapedRecipePattern.MAX_SIZE`.
const MAX_SIZE: usize = 3;

/// Vanilla `ShapedRecipePattern.shrink`. Returns `None` for patterns vanilla rejects: more than
/// three rows or columns, rows of different widths, or no ingredients.
fn shrink(pattern: &[&str]) -> Option<Vec<String>> {
    if pattern.len() > MAX_SIZE {
        return None;
    }
    let rows: Vec<Vec<char>> = pattern.iter().map(|row| row.chars().collect()).collect();
    let width = rows.first()?.len();
    if width > MAX_SIZE || rows.iter().any(|row| row.len() != width) {
        return None;
    }

    let is_filled = |c: &char| *c != ' ';
    let top = rows.iter().position(|row| row.iter().any(is_filled))?;
    let bottom = rows.iter().rposition(|row| row.iter().any(is_filled))?;
    let left = rows
        .iter()
        .filter_map(|row| row.iter().position(is_filled))
        .min()?;
    let right = rows
        .iter()
        .filter_map(|row| row.iter().rposition(is_filled))
        .max()?;
    Some(
        rows[top..=bottom]
            .iter()
            .map(|row| row[left..=right].iter().collect())
            .collect(),
    )
}

fn parse_shaped(recipe_id: String, value: &Value) -> Option<OwnedCraftingRecipe> {
    let pattern = value
        .get("pattern")?
        .as_array()?
        .iter()
        .map(Value::as_str)
        .collect::<Option<Vec<_>>>()?;
    let pattern = shrink(&pattern)?;

    let key_map = value.get("key")?.as_object()?;
    let mut key = Vec::new();
    for (k, v) in key_map {
        let mut chars = k.chars();
        let ch = chars.next()?;
        // symbols are exactly one character and never the blank
        if chars.next().is_some() || ch == ' ' {
            return None;
        }
        key.push((ch, parse_ingredient(v)?));
    }
    // every pattern symbol needs a key and every key must be used (`ShapedRecipePattern.unpack`)
    let used = |c: char| pattern.iter().any(|row| row.contains(c));
    if pattern
        .iter()
        .flat_map(|row| row.chars())
        .any(|c| c != ' ' && !key.iter().any(|(k, _)| *k == c))
        || key.iter().any(|(k, _)| !used(*k))
    {
        return None;
    }

    let result = parse_result(value.get("result")?)?;
    let category = parse_crafting_category(value)?;
    let group = parse_group(value)?;
    let show_notification = match optional(value, "show_notification") {
        None => true,
        Some(v) => v.as_bool()?,
    };

    Some(OwnedCraftingRecipe::Shaped {
        recipe_id: Some(recipe_id),
        category,
        group,
        show_notification,
        key,
        pattern,
        result,
    })
}

fn parse_shapeless(recipe_id: String, value: &Value) -> Option<OwnedCraftingRecipe> {
    // `ingredients` is a list of 1..=9 ingredients
    let ingredients = value
        .get("ingredients")?
        .as_array()?
        .iter()
        .map(parse_ingredient)
        .collect::<Option<Vec<_>>>()?;
    if ingredients.is_empty() || ingredients.len() > 9 {
        return None;
    }
    let result = parse_result(value.get("result")?)?;
    let category = parse_crafting_category(value)?;
    let group = parse_group(value)?;

    Some(OwnedCraftingRecipe::Shapeless {
        recipe_id: Some(recipe_id),
        category,
        group,
        ingredients,
        result,
    })
}

fn parse_cooking(recipe_id: String, value: &Value) -> Option<OwnedCookingRecipe> {
    let ingredient = parse_ingredient(value.get("ingredient")?)?;
    let result = parse_result(value.get("result")?)?;
    let category = parse_cooking_category(value)?;
    let group = parse_group(value)?;
    let cooking_time = json_int(value.get("cookingtime")?)?;
    let experience = match optional(value, "experience") {
        None => 0.0,
        Some(v) => v.as_number()?.as_f64()? as f32,
    };

    Some(OwnedCookingRecipe {
        recipe_id,
        category,
        group,
        ingredient,
        cooking_time,
        experience,
        result,
    })
}

fn parse_brewing(recipe_id: String, value: &Value) -> Option<OwnedBrewingRecipe> {
    let input = value.get("input")?;
    let input_item = normalize_id(input.get("item")?.as_str()?);
    let input_potion = input
        .get("potion_contents")
        .and_then(|pc| pc.get("potions").or_else(|| pc.get("potion")))
        .and_then(Value::as_str)
        .map(normalize_id);

    let reagent = normalize_id(value.get("reagent")?.get("item")?.as_str()?);

    let output = value.get("output")?;
    if let Some(id) = output.as_str() {
        return item_known(id).then(|| OwnedBrewingRecipe {
            recipe_id,
            input_item,
            input_potion,
            reagent,
            output_item: normalize_id(id),
            output_potion: None,
        });
    }
    let output_item = normalize_id(output.get("id").or_else(|| output.get("item"))?.as_str()?);
    let output_potion = output
        .get("components")
        .and_then(|c| c.get("minecraft:potion_contents"))
        .and_then(|pc| pc.get("potion"))
        .and_then(Value::as_str)
        .map(normalize_id);

    Some(OwnedBrewingRecipe {
        recipe_id,
        input_item,
        input_potion,
        reagent,
        output_item,
        output_potion,
    })
}

fn parse_transmute(recipe_id: String, value: &Value) -> Option<OwnedTransmuteRecipe> {
    let category = parse_crafting_category(value)?;
    let group = parse_group(value)?;
    let input = parse_ingredient(value.get("input")?)?;
    let material = parse_ingredient(value.get("material")?)?;
    let result = parse_transmute_result(value.get("result")?)?;
    let material_count = match optional(value, "material_count") {
        None => None,
        Some(Value::Object(o)) => {
            let min = json_int(o.get("min")?)?;
            let max = json_int(o.get("max")?)?;
            (min >= 1 && min <= max).then_some((min, max))
        }
        Some(v) => {
            let n = json_int(v)?;
            (n >= 1).then_some((n, n))
        }
    };
    if optional(value, "material_count").is_some() && material_count.is_none() {
        return None;
    }
    let add_material_count_to_result = match optional(value, "add_material_count_to_result") {
        None => None,
        Some(v) => Some(v.as_bool()?),
    };
    let compiled = compile_special(
        &recipe_id,
        SpecialRecipeKind::MapCloning,
        vec![("input".into(), &input), ("material".into(), &material)],
        Some(&result),
        Some(material_count.unwrap_or((1, 1))),
        add_material_count_to_result.unwrap_or(false),
    );
    Some(OwnedTransmuteRecipe {
        recipe_id,
        category,
        group,
        input,
        material,
        material_count,
        add_material_count_to_result,
        result,
        compiled,
    })
}

fn parse_dye(recipe_id: String, value: &Value) -> Option<OwnedSpecialCraftingRecipe> {
    let category = parse_crafting_category(value)?;
    let group = parse_group(value)?;
    let target = parse_ingredient(value.get("target")?)?;
    let dye = parse_ingredient(value.get("dye")?)?;
    let result = parse_result(value.get("result")?)?;
    let compiled = compile_special(
        &recipe_id,
        SpecialRecipeKind::Dye,
        vec![("target".into(), &target), ("dye".into(), &dye)],
        Some(&result),
        None,
        false,
    );
    Some(OwnedSpecialCraftingRecipe {
        recipe_id,
        category,
        group,
        result: Some(result),
        compiled,
    })
}

fn parse_decorated_pot(recipe_id: String, value: &Value) -> Option<OwnedDecoratedPotRecipe> {
    // category and group are not part of this recipe's codec
    let back = parse_ingredient(value.get("back")?)?;
    let left = parse_ingredient(value.get("left")?)?;
    let right = parse_ingredient(value.get("right")?)?;
    let front = parse_ingredient(value.get("front")?)?;
    let result = parse_result(value.get("result")?)?;
    Some(OwnedDecoratedPotRecipe {
        recipe_id,
        back,
        left,
        right,
        front,
        result,
    })
}

fn parse_imbue(recipe_id: String, value: &Value) -> Option<OwnedSpecialCraftingRecipe> {
    let category = parse_crafting_category(value)?;
    let group = parse_group(value)?;
    let material = parse_ingredient(value.get("material")?)?;
    let source = parse_ingredient(value.get("source")?)?;
    let result = parse_result(value.get("result")?)?;
    let compiled = compile_special(
        &recipe_id,
        SpecialRecipeKind::Imbue,
        vec![("source".into(), &source), ("material".into(), &material)],
        Some(&result),
        None,
        false,
    );
    Some(OwnedSpecialCraftingRecipe {
        recipe_id,
        category,
        group,
        result: Some(result),
        compiled,
    })
}

fn parse_stonecutting(recipe_id: String, value: &Value) -> Option<OwnedStonecutterRecipe> {
    // `group` is not part of the stonecutting codec
    let group = None;
    let ingredient = parse_ingredient(value.get("ingredient")?)?;
    let result = parse_result(value.get("result")?)?;
    Some(OwnedStonecutterRecipe {
        recipe_id,
        group,
        ingredient,
        result,
    })
}

/// An optional ingredient field: absent = `None`, present must be a valid ingredient.
#[expect(
    clippy::option_option,
    reason = "the outer option says whether it is known, the inner is the value"
)]
fn parse_optional_ingredient(value: &Value, key: &str) -> Option<Option<OwnedRecipeIngredient>> {
    optional(value, key).map_or(Some(None), |v| parse_ingredient(v).map(Some))
}

fn parse_smithing_transform(
    recipe_id: String,
    value: &Value,
) -> Option<OwnedSmithingTransformRecipe> {
    let template = parse_optional_ingredient(value, "template")?;
    let base = parse_ingredient(value.get("base")?)?;
    let addition = parse_optional_ingredient(value, "addition")?;
    let result = parse_result(value.get("result")?)?;
    Some(OwnedSmithingTransformRecipe {
        recipe_id,
        template,
        base,
        addition,
        result,
    })
}

fn parse_smithing_trim(recipe_id: String, value: &Value) -> Option<OwnedSmithingTrimRecipe> {
    let template = Some(parse_ingredient(value.get("template")?)?);
    let base = parse_ingredient(value.get("base")?)?;
    let addition = Some(parse_ingredient(value.get("addition")?)?);
    let pattern = value.get("pattern")?.as_str()?;
    let (ns, path) = parse_identifier(pattern)?;
    // trim patterns are a dynamic registry: the built-in ones are always known
    if !(ns == "minecraft" && TRIM_PATTERNS.contains(&path)) {
        return None;
    }
    Some(OwnedSmithingTrimRecipe {
        recipe_id,
        template,
        base,
        addition,
        pattern: format!("{ns}:{path}"),
    })
}

const TRIM_PATTERNS: &[&str] = &[
    "sentry",
    "dune",
    "coast",
    "wild",
    "ward",
    "eye",
    "vex",
    "tide",
    "snout",
    "rib",
    "spire",
    "wayfinder",
    "shaper",
    "silence",
    "raiser",
    "host",
    "flow",
    "bolt",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_shaped_recipe() {
        let json = r##"{
            "type": "minecraft:crafting_shaped",
            "group": "sword",
            "pattern": [" X ", " X ", " # "],
            "key": {
                "#": "minecraft:stick",
                "X": "minecraft:diamond"
            },
            "result": {
                "id": "minecraft:diamond_sword",
                "count": 1
            }
        }"##;

        let parsed = parse_recipe("test", "diamond_sword", json);
        assert!(parsed.is_some());
        if let Some(DynamicRecipe::Crafting(OwnedCraftingRecipe::Shaped {
            recipe_id,
            result,
            pattern,
            ..
        })) = parsed
        {
            assert_eq!(recipe_id.as_deref(), Some("test:diamond_sword"));
            assert_eq!(result.item_id, "minecraft:diamond_sword");
            assert_eq!(pattern, ["X", "X", "#"]);
        } else {
            panic!("Expected shaped recipe");
        }
    }

    #[test]
    fn shaped_pattern_is_shrunk_like_vanilla() {
        assert_eq!(
            shrink(&[" # ", " I "]),
            Some(vec!["#".to_string(), "I".to_string()])
        );
        assert_eq!(
            shrink(&["###", "   ", "###"]),
            Some(vec![
                "###".to_string(),
                "   ".to_string(),
                "###".to_string()
            ])
        );
        assert_eq!(shrink(&["   ", "  #"]), Some(vec!["#".to_string()]));
        assert_eq!(shrink(&["##", "#"]), None);
        assert_eq!(shrink(&["   "]), None);
        assert_eq!(shrink(&["  # "]), None);
        assert_eq!(shrink(&["#", "#", "#", "#"]), None);
    }

    #[test]
    fn parse_shapeless_recipe() {
        let json = r#"{
            "type": "minecraft:crafting_shapeless",
            "ingredients": ["minecraft:oak_log"],
            "result": {
                "id": "minecraft:oak_planks",
                "count": 4
            }
        }"#;

        let parsed = parse_recipe("minecraft", "oak_planks_from_oak_log", json);
        assert!(parsed.is_some());
        if let Some(DynamicRecipe::Crafting(OwnedCraftingRecipe::Shapeless {
            recipe_id,
            result,
            ingredients,
            ..
        })) = parsed
        {
            assert_eq!(
                recipe_id.as_deref(),
                Some("minecraft:oak_planks_from_oak_log")
            );
            assert_eq!(result.item_id, "minecraft:oak_planks");
            assert_eq!(result.count, 4);
            assert_eq!(ingredients.len(), 1);
        } else {
            panic!("Expected shapeless recipe");
        }
    }

    #[test]
    fn parse_smelting_recipe() {
        let json = r#"{
            "type": "minecraft:smelting",
            "ingredient": "minecraft:raw_iron",
            "result": {
                "id": "minecraft:iron_ingot"
            },
            "experience": 0.7,
            "cookingtime": 200
        }"#;

        let parsed = parse_recipe("minecraft", "iron_ingot_from_smelting_raw_iron", json);
        assert!(parsed.is_some());
        if let Some(DynamicRecipe::Cooking(OwnedCookingRecipeType::Smelting(cooking))) = parsed {
            assert_eq!(
                cooking.recipe_id,
                "minecraft:iron_ingot_from_smelting_raw_iron"
            );
            assert_eq!(cooking.result.item_id, "minecraft:iron_ingot");
            assert_eq!(cooking.cooking_time, 200);
        } else {
            panic!("Expected smelting recipe");
        }
    }

    #[test]
    fn parse_brewing_recipe() {
        let json = r#"{
            "type": "minecraft:brewing",
            "input": {
                "item": "minecraft:potion",
                "potion_contents": {
                    "potions": "minecraft:water"
                }
            },
            "output": {
                "components": {
                    "minecraft:potion_contents": {
                        "potion": "minecraft:awkward"
                    }
                },
                "id": "minecraft:potion"
            },
            "reagent": {
                "item": "minecraft:nether_wart"
            }
        }"#;

        let parsed = parse_recipe("minecraft", "brewing/potion_water_nether_wart", json);
        assert!(parsed.is_some());
        if let Some(DynamicRecipe::Brewing(brewing)) = parsed {
            assert_eq!(
                brewing.recipe_id,
                "minecraft:brewing/potion_water_nether_wart"
            );
            assert_eq!(brewing.input_item, "minecraft:potion");
            assert_eq!(brewing.input_potion.as_deref(), Some("minecraft:water"));
            assert_eq!(brewing.reagent, "minecraft:nether_wart");
            assert_eq!(brewing.output_item, "minecraft:potion");
            assert_eq!(brewing.output_potion.as_deref(), Some("minecraft:awkward"));
        } else {
            panic!("Expected brewing recipe");
        }
    }
}
