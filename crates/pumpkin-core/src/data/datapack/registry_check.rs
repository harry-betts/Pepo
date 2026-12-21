//! Up-front check of the selected data packs' loot registries (`predicate`, `item_modifier`), done before a (re)load replaces anything.
//!
//! Vanilla's `RegistryDataLoader` decodes every element with its codec and fails the whole load ("Registry loading errors:", the reload is dropped and the old data kept) when one does not parse.
//!
//! Pumpkin stores
//! these elements as raw JSON and reads them leniently, so this module checks the parts of the codecs whose failure is
//! common in practice: the dispatch key (`type`, the pre-26 `condition` / `function` keys are rejected), a known type,
//! the nested condition / function lists and the required fields of `time_check` (`clock`, `value`).

use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde_json::Value;

/// `LootItemConditionTypes.bootstrap` (26.3).
const CONDITION_TYPES: &[&str] = &[
    "inverted",
    "any_of",
    "all_of",
    "random_chance",
    "random_chance_with_enchanted_bonus",
    "entity_properties",
    "killed_by_player",
    "entity_scores",
    "match_block",
    "match_tool",
    "table_bonus",
    "survives_explosion",
    "damage_source_properties",
    "location_check",
    "weather_check",
    "time_check",
    "int_value_check",
    "float_value_check",
    "enchantment_active_check",
    "environment_attribute_check",
];

/// `LootItemFunctions.bootstrap` (26.3).
const FUNCTION_TYPES: &[&str] = &[
    "set_count",
    "set_item",
    "enchant_with_levels",
    "enchant_randomly",
    "set_enchantments",
    "set_custom_data",
    "set_components",
    "furnace_smelt",
    "enchanted_count_increase",
    "set_damage",
    "set_attributes",
    "set_name",
    "exploration_map",
    "set_stew_effect",
    "copy_name",
    "set_contents",
    "modify_contents",
    "filtered",
    "limit_count",
    "apply_bonus",
    "set_loot_table",
    "explosion_decay",
    "set_lore",
    "fill_player_head",
    "copy_custom_data",
    "copy_state",
    "set_banner_pattern",
    "set_potion",
    "set_random_dyes",
    "set_random_potion",
    "set_instrument",
    "sequence",
    "copy_components",
    "set_fireworks",
    "set_firework_explosion",
    "set_book_cover",
    "set_written_book_pages",
    "set_writable_book_pages",
    "toggle_tooltips",
    "set_ominous_bottle_amplifier",
    "set_custom_model_data",
    "discard",
];

/// An element of a selected pack that vanilla's registry codec rejects.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegistryLoadError {
    /// `minecraft:predicate`, `minecraft:item_modifier`.
    pub registry: &'static str,
    /// The element id, `namespace:path`.
    pub element: String,
    /// The pack the element was read from (`file/<name>`).
    pub pack: String,
    /// What the codec complained about.
    pub detail: String,
}

/// The `Registry loading errors:` log text of vanilla `RegistryDataLoader.printFullDetailsToLog`: grouped by registry,
/// registries and elements sorted by id.
#[must_use]
pub fn format_registry_errors(errors: &[RegistryLoadError]) -> String {
    let mut grouped: BTreeMap<&str, BTreeMap<&str, &RegistryLoadError>> = BTreeMap::new();
    for error in errors {
        grouped
            .entry(error.registry)
            .or_default()
            .insert(&error.element, error);
    }
    let mut out = String::from("Registry loading errors:");
    for (registry, elements) in grouped {
        let _ = write!(out, "\n> Errors in registry {registry}:");
        for (element, error) in elements {
            let _ = write!(
                out,
                "\n>> Errors in element {element}:\njava.lang.IllegalStateException: Failed to parse {element} from pack {}\nCaused by: java.lang.IllegalStateException: {}",
                error.pack, error.detail
            );
        }
    }
    out
}

fn type_id(value: &str) -> &str {
    value.strip_prefix("minecraft:").unwrap_or(value)
}

/// A dispatched object: `type` must name one of `types`.
fn check_typed<'a>(
    value: &'a Value,
    types: &[&str],
    type_registry: &str,
) -> Result<(&'a serde_json::Map<String, Value>, &'a str), String> {
    let Some(object) = value.as_object() else {
        return Err(format!("Not a map: {value}"));
    };
    let Some(kind) = object.get("type") else {
        return Err(format!("No key type in MapLike[{value}]"));
    };
    let Some(kind) = kind.as_str() else {
        return Err(format!("Not a string: {kind}"));
    };
    let id = type_id(kind);
    if (kind.contains(':') && !kind.starts_with("minecraft:")) || !types.contains(&id) {
        return Err(format!(
            "Unknown registry key in ResourceKey[minecraft:root / {type_registry}]: {kind}"
        ));
    }
    Ok((object, id))
}

/// `LootItemCondition.CODEC` (a reference by id or an inline condition) when `allow_reference`, else `DIRECT_CODEC`.
pub fn check_condition(value: &Value, allow_reference: bool) -> Result<(), String> {
    if allow_reference && value.is_string() {
        return Ok(());
    }
    let (object, kind) = check_typed(value, CONDITION_TYPES, "minecraft:loot_condition_type")?;
    let require = |key: &str| {
        object
            .get(key)
            .ok_or_else(|| format!("No key {key} in MapLike[{value}]"))
    };
    match kind {
        "inverted" => check_condition(require("term")?, true),
        "any_of" | "all_of" => check_condition_list(require("terms")?),
        "time_check" => {
            require("clock")?;
            require("value")?;
            Ok(())
        }
        _ => Ok(()),
    }
}

fn check_condition_list(value: &Value) -> Result<(), String> {
    let Some(list) = value.as_array() else {
        return Err(format!("Not a list: {value}"));
    };
    list.iter().try_for_each(|term| check_condition(term, true))
}

/// `LootItemFunctions.DIRECT_CODEC`: a typed function or an inline list (a `sequence`).
pub fn check_function(value: &Value) -> Result<(), String> {
    if let Some(list) = value.as_array() {
        return list.iter().try_for_each(check_typed_function);
    }
    check_typed_function(value)
}

fn check_typed_function(value: &Value) -> Result<(), String> {
    let (object, kind) = check_typed(value, FUNCTION_TYPES, "minecraft:loot_function_type")?;
    if let Some(conditions) = object.get("conditions") {
        check_condition_list(conditions)?;
    }
    if kind == "sequence" {
        let Some(functions) = object.get("functions") else {
            return Err(format!("No key functions in MapLike[{value}]"));
        };
        let Some(list) = functions.as_array() else {
            return Err(format!("Not a list: {functions}"));
        };
        list.iter().try_for_each(check_typed_function)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn pre_26_dispatch_keys_are_rejected() {
        assert!(check_function(&json!({"function": "minecraft:set_count", "count": 3})).is_err());
        assert!(check_function(&json!({"type": "minecraft:set_count", "count": 3})).is_ok());
        assert!(check_function(&json!([{"type": "set_count", "count": 3}])).is_ok());
        assert!(
            check_condition(
                &json!({"condition": "minecraft:time_check", "value": {"min": 0}}),
                false
            )
            .is_err()
        );
        // 26.x `time_check` needs the clock
        assert!(
            check_condition(&json!({"type": "minecraft:time_check", "value": 1}), false).is_err()
        );
        assert!(
            check_condition(
                &json!({"type": "minecraft:time_check", "clock": "minecraft:overworld", "value": 1}),
                false
            )
            .is_ok()
        );
        assert!(
            check_condition(
                &json!({"type": "minecraft:inverted", "term": "parity:p"}),
                false
            )
            .is_ok()
        );
        assert!(check_condition(&json!("parity:p"), false).is_err());
        assert!(check_condition(&json!({"type": "minecraft:nope"}), false).is_err());
    }

    #[test]
    fn errors_are_grouped_and_sorted() {
        let error = |registry, element: &str| RegistryLoadError {
            registry,
            element: element.to_string(),
            pack: "file/p".to_string(),
            detail: "x".to_string(),
        };
        let text = format_registry_errors(&[
            error("minecraft:predicate", "a:p1"),
            error("minecraft:item_modifier", "a:m1"),
        ]);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "Registry loading errors:");
        assert_eq!(lines[1], "> Errors in registry minecraft:item_modifier:");
        assert_eq!(
            lines[3],
            "java.lang.IllegalStateException: Failed to parse a:m1 from pack file/p"
        );
        assert_eq!(lines[5], "> Errors in registry minecraft:predicate:");
    }
}
