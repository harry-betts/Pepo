use pumpkin_data::recipes::*;
use std::io::Write;

fn ing(i: &RecipeIngredientTypes) -> String {
    match i {
        RecipeIngredientTypes::Simple(s) => (*s).to_string(),
        RecipeIngredientTypes::Tagged(t) => {
            if t.starts_with('#') {
                (*t).to_string()
            } else {
                format!("#{t}")
            }
        }
        RecipeIngredientTypes::OneOf(l) => {
            let mut v: Vec<&str> = l.to_vec();
            v.sort_unstable();
            if v.len() == 1 {
                v[0].to_string()
            } else {
                v.join(",")
            }
        }
    }
}

fn res(r: &RecipeResultStruct) -> String {
    format!("{}x{}", r.id, r.count)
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

/// Canonical recipe lines of the generated recipe tables (see harnesses/recipes_data.py for the vanilla side).
pub fn run(out: &mut impl Write) {
    for r in RECIPES_CRAFTING {
        match r {
            CraftingRecipeTypes::CraftingShaped {
                category,
                group,
                show_notification,
                key,
                pattern,
                result,
            } => {
                let mut k: Vec<String> =
                    key.iter().map(|(c, i)| format!("{c}={}", ing(i))).collect();
                k.sort();
                writeln!(
                    out,
                    "shaped|{}|{}|{}|{}|{}|{}",
                    group.unwrap_or(""),
                    cat(category),
                    show_notification,
                    pattern.join("/"),
                    k.join(";"),
                    res(result)
                )
                .unwrap();
            }
            CraftingRecipeTypes::CraftingShapeless {
                category,
                group,
                ingredients,
                result,
            } => {
                let mut k: Vec<String> = ingredients.iter().map(ing).collect();
                k.sort();
                writeln!(
                    out,
                    "shapeless|{}|{}|{}|{}",
                    group.unwrap_or(""),
                    cat(category),
                    k.join(";"),
                    res(result)
                )
                .unwrap();
            }
            CraftingRecipeTypes::CraftingTransmute {
                category,
                group,
                input,
                material,
                result,
            } => {
                writeln!(
                    out,
                    "transmute|{}|{}|{}|{}|{}",
                    group.unwrap_or(""),
                    cat(category),
                    ing(input),
                    ing(material),
                    res(result)
                )
                .unwrap();
            }
            CraftingRecipeTypes::CraftingDecoratedPot { category } => {
                writeln!(out, "decorated_pot|{}", cat(category)).unwrap()
            }
            CraftingRecipeTypes::CraftingSpecial => writeln!(out, "special").unwrap(),
        }
    }
    for r in RECIPES_COOKING {
        let (kind, c) = match r {
            CookingRecipeType::Blasting(c) => ("blasting", c),
            CookingRecipeType::Smelting(c) => ("smelting", c),
            CookingRecipeType::Smoking(c) => ("smoking", c),
            CookingRecipeType::CampfireCooking(c) => ("campfire_cooking", c),
        };
        writeln!(
            out,
            "{kind}|{}|{}|{}|{}|{}|{:08x}|{}",
            c.recipe_id,
            c.group.unwrap_or(""),
            cat(&c.category),
            ing(&c.ingredient),
            c.cookingtime,
            c.experience.to_bits(),
            res(&c.result)
        )
        .unwrap();
    }
    for r in RECIPES_STONECUTTING {
        writeln!(
            out,
            "stonecutting|{}|{}|{}",
            r.group.unwrap_or(""),
            ing(&r.ingredient),
            res(&r.result)
        )
        .unwrap();
    }
    for r in RECIPES_SMITHING_TRIM {
        writeln!(
            out,
            "smithing_trim|{}|{}|{}|{}",
            ing(&r.template),
            ing(&r.base),
            ing(&r.addition),
            r.pattern
        )
        .unwrap();
    }
    for r in RECIPES_SMITHING_TRANSFORM {
        writeln!(
            out,
            "smithing_transform|{}|{}|{}|{}",
            ing(&r.template),
            ing(&r.base),
            ing(&r.addition),
            res(&r.result)
        )
        .unwrap();
    }
    for r in RECIPES_SPECIAL {
        let mut ing_s: Vec<String> = r
            .ingredients
            .iter()
            .map(|(role, i)| format!("{role}={}", ing(i)))
            .collect();
        ing_s.sort();
        writeln!(
            out,
            "special|{:?}|{}|{}|{}|{:?}|{}",
            r.kind,
            r.group.unwrap_or(""),
            ing_s.join(";"),
            r.result.as_ref().map_or_else(|| "-".to_string(), res),
            r.material_count,
            r.add_material_count_to_result
        )
        .unwrap();
    }
}
