//! Data pack recipe parsing probe (see tools/parity/harnesses/recipe_parse.py): the canonical form of what
//! `recipe_loader::parse_recipe` accepted, in the shape of RecipeParseOracle.
use pumpkin_core::data::datapack::recipe_loader::parse_recipe;
use pumpkin_data::recipes::RecipeCategoryTypes;
use pumpkin_protocol::codec::recipe::{
    DynamicRecipe, OwnedCookingRecipe, OwnedCookingRecipeType, OwnedCraftingRecipe,
    OwnedDecoratedPotRecipe, OwnedRecipeIngredient, OwnedRecipeResult, OwnedTransmuteRecipe,
};
use serde_json::{Map, Value, json};
use std::io::Write;

fn ing(i: &OwnedRecipeIngredient) -> Value {
    match i {
        OwnedRecipeIngredient::Simple(s) | OwnedRecipeIngredient::Tagged(s) => json!(s),
        OwnedRecipeIngredient::OneOf(l) => {
            if l.len() == 1 {
                json!(l[0])
            } else {
                json!(l)
            }
        }
    }
}

fn compiled_ing(i: &pumpkin_data::recipes::RecipeIngredientTypes) -> Value {
    use pumpkin_data::recipes::RecipeIngredientTypes as T;
    match i {
        T::Simple(s) | T::Tagged(s) => json!(s),
        T::OneOf(l) => {
            if l.len() == 1 {
                json!(l[0])
            } else {
                json!(l)
            }
        }
    }
}

fn opt_ing(i: &Option<OwnedRecipeIngredient>) -> Option<Value> {
    i.as_ref().map(ing)
}

fn res(r: &OwnedRecipeResult) -> Value {
    let mut names: Vec<String> = r
        .components
        .as_ref()
        .and_then(Value::as_object)
        .map(|o| {
            o.keys()
                .map(|k| {
                    if k.contains(':') {
                        k.clone()
                    } else {
                        format!("minecraft:{k}")
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    json!({"id": r.item_id, "n": r.count, "c": names})
}

fn cat(c: &RecipeCategoryTypes) -> &'static str {
    match c {
        RecipeCategoryTypes::Equipment => "equipment",
        RecipeCategoryTypes::Building => "building",
        RecipeCategoryTypes::Restone => "redstone",
        RecipeCategoryTypes::Misc => "misc",
        RecipeCategoryTypes::Food => "food",
        RecipeCategoryTypes::Blocks => "blocks",
    }
}

fn canon(type_name: &str, recipe: &DynamicRecipe) -> Value {
    let mut o = Map::new();
    o.insert("t".into(), json!(format!("minecraft:{type_name}")));
    let common = |o: &mut Map<String, Value>, c: &RecipeCategoryTypes, g: &Option<String>| {
        o.insert("cat".into(), json!(cat(c)));
        o.insert("grp".into(), json!(g.clone().unwrap_or_default()));
    };
    match recipe {
        DynamicRecipe::Crafting(OwnedCraftingRecipe::Shaped {
            category,
            group,
            show_notification,
            key,
            pattern,
            result,
            ..
        }) => {
            common(&mut o, category, group);
            o.insert("res".into(), res(result));
            match type_name {
                "crafting_decorated_pot" => {
                    for (k, name) in [('B', "back"), ('L', "left"), ('R', "right"), ('F', "front")]
                    {
                        o.insert(
                            name.into(),
                            ing(&key.iter().find(|(c, _)| *c == k).unwrap().1),
                        );
                    }
                }
                "crafting_imbue" => {
                    o.insert(
                        "material".into(),
                        ing(&key.iter().find(|(c, _)| *c == '#').unwrap().1),
                    );
                    o.insert(
                        "source".into(),
                        ing(&key.iter().find(|(c, _)| *c == 'X').unwrap().1),
                    );
                }
                _ => {
                    let h = pattern.len();
                    let w = pattern[0].chars().count();
                    o.insert("w".into(), json!(w));
                    o.insert("h".into(), json!(h));
                    let grid: Vec<Value> = pattern
                        .iter()
                        .flat_map(|row| row.chars())
                        .map(|c| {
                            key.iter()
                                .find(|(k, _)| *k == c)
                                .map_or(Value::Null, |(_, i)| ing(i))
                        })
                        .collect();
                    o.insert("grid".into(), Value::Array(grid));
                    o.insert("notify".into(), json!(show_notification));
                }
            }
        }
        DynamicRecipe::Crafting(OwnedCraftingRecipe::Shapeless {
            category,
            group,
            ingredients,
            result,
            ..
        }) => {
            common(&mut o, category, group);
            o.insert("res".into(), res(result));
            match type_name {
                "crafting_dye" => {
                    o.insert("target".into(), ing(&ingredients[0]));
                    o.insert("dye".into(), ing(&ingredients[1]));
                }
                _ => {
                    o.insert(
                        "ingredients".into(),
                        Value::Array(ingredients.iter().map(ing).collect()),
                    );
                }
            }
        }
        DynamicRecipe::Cooking(
            OwnedCookingRecipeType::Smelting(c)
            | OwnedCookingRecipeType::Blasting(c)
            | OwnedCookingRecipeType::Smoking(c)
            | OwnedCookingRecipeType::CampfireCooking(c),
        ) => {
            let OwnedCookingRecipe {
                category,
                group,
                ingredient,
                cooking_time,
                experience,
                result,
                ..
            } = c;
            common(&mut o, category, group);
            o.insert("ingredient".into(), ing(ingredient));
            o.insert("res".into(), res(result));
            o.insert("xp".into(), json!(i64::from(experience.to_bits() as i32)));
            o.insert("time".into(), json!(cooking_time));
        }
        DynamicRecipe::Stonecutting(r) => {
            o.insert("cat".into(), json!("misc"));
            o.insert("grp".into(), json!(r.group.clone().unwrap_or_default()));
            o.insert("ingredient".into(), ing(&r.ingredient));
            o.insert("res".into(), res(&r.result));
        }
        DynamicRecipe::SmithingTransform(r) => {
            o.insert("cat".into(), json!("misc"));
            o.insert("grp".into(), json!(""));
            if let Some(t) = opt_ing(&r.template) {
                o.insert("template".into(), t);
            }
            o.insert("base".into(), ing(&r.base));
            if let Some(a) = opt_ing(&r.addition) {
                o.insert("addition".into(), a);
            }
            o.insert("res".into(), res(&r.result));
        }
        DynamicRecipe::SmithingTrim(r) => {
            o.insert("cat".into(), json!("misc"));
            o.insert("grp".into(), json!(""));
            if let Some(t) = opt_ing(&r.template) {
                o.insert("template".into(), t);
            }
            o.insert("base".into(), ing(&r.base));
            if let Some(a) = opt_ing(&r.addition) {
                o.insert("addition".into(), a);
            }
            o.insert("pattern".into(), json!(r.pattern));
        }
        DynamicRecipe::SpecialCrafting(r) => {
            use pumpkin_data::recipes::SpecialRecipeKind;
            let role = |name: &str| {
                r.compiled
                    .ingredients
                    .iter()
                    .find(|(n, _)| *n == name)
                    .map(|(_, i)| compiled_ing(i))
            };
            match r.compiled.kind {
                SpecialRecipeKind::Dye | SpecialRecipeKind::Imbue => {
                    common(&mut o, &r.category, &r.group);
                    o.insert("res".into(), res(r.result.as_ref().unwrap()));
                    let names: &[&str] = if r.compiled.kind == SpecialRecipeKind::Dye {
                        &["target", "dye"]
                    } else {
                        &["material", "source"]
                    };
                    for n in names {
                        o.insert((*n).into(), role(n).unwrap());
                    }
                }
                _ => {
                    o.insert("cat".into(), json!("misc"));
                }
            }
        }
        DynamicRecipe::DecoratedPot(OwnedDecoratedPotRecipe {
            back,
            left,
            right,
            front,
            result,
            ..
        }) => {
            o.insert("cat".into(), json!("misc"));
            o.insert("grp".into(), json!(""));
            for (n, i) in [
                ("back", back),
                ("left", left),
                ("right", right),
                ("front", front),
            ] {
                o.insert(n.into(), ing(i));
            }
            o.insert("res".into(), res(result));
        }
        DynamicRecipe::Transmute(OwnedTransmuteRecipe {
            category,
            group,
            input,
            material,
            material_count,
            add_material_count_to_result,
            result,
            ..
        }) => {
            common(&mut o, category, group);
            o.insert("input".into(), ing(input));
            o.insert("material".into(), ing(material));
            if !result.item_id.is_empty() {
                o.insert("res".into(), res(result));
            }
            // the vanilla encoder omits the defaults (exactly one, false)
            if let Some((min, max)) = material_count.filter(|b| *b != (1, 1)) {
                o.insert("material_count".into(), json!({"min": min, "max": max}));
            }
            if let Some(b) = add_material_count_to_result.filter(|b| *b) {
                o.insert("add_count".into(), json!(b));
            }
        }
        DynamicRecipe::Brewing(r) => {
            o.remove("cat");
            o.insert("in_item".into(), json!(r.input_item));
            o.insert(
                "in_potion".into(),
                r.input_potion.as_ref().map_or(Value::Null, |p| json!(p)),
            );
            o.insert("reagent".into(), json!(r.reagent));
            o.insert("out_item".into(), json!(r.output_item));
            o.insert(
                "out_potion".into(),
                r.output_potion.as_ref().map_or(Value::Null, |p| json!(p)),
            );
        }
    }
    Value::Object(o)
}

pub fn run(corpus: &str, out: &mut impl Write) {
    for line in corpus.lines().filter(|l| !l.trim().is_empty()) {
        let case: Value = serde_json::from_str(line).unwrap();
        let text = case["text"].as_str().unwrap();
        let result = std::panic::catch_unwind(|| {
            let parsed = parse_recipe("acme", "probe", text)?;
            let v: Value =
                serde_json::from_str(text.strip_prefix('\u{feff}').unwrap_or(text)).ok()?;
            let t = v["type"].as_str()?;
            let t = t.strip_prefix("minecraft:").unwrap_or(t);
            Some(canon(t, &parsed).to_string())
        });
        match result {
            Ok(Some(s)) => writeln!(out, "{s}").unwrap(),
            Ok(None) => writeln!(out, "reject").unwrap(),
            Err(_) => writeln!(out, "panic").unwrap(),
        }
    }
}
