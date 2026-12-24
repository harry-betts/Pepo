//! Name-based tables between this plugin API version's enums and the server's data.
//!
//! The interface files and the server's data are generated at different times, so a value is
//! matched by its name and never by its position.

use std::{collections::HashMap, sync::LazyLock};

use pumpkin_wasm_host_common::wit_enum::{WitEnumMap, wit_enum_case_count};

use crate::pumpkin::plugin::{
    attributes::Attribute, biomes::Biome, damage_types::DamageType, data_components::DataComponent,
    enchantments::Enchantment, entity_statuses::EntityStatus, entity_types::EntityType,
    game_rules::GameRule, statistics::CustomStatistic,
};

macro_rules! case_count {
    ($file:literal, $name:literal) => {
        wit_enum_case_count(
            include_str!(concat!("../../pumpkin-plugin-wit/v0.1/", $file)),
            $name,
        )
        .unwrap_or(0)
    };
}

pub static ENTITY_TYPES: LazyLock<
    WitEnumMap<EntityType, &'static pumpkin_data::entity::EntityType>,
> = LazyLock::new(|| {
    let internal = pumpkin_data::entity::EntityType::ALL
        .iter()
        .map(|entity| (entity.resource_name, *entity));
    // SAFETY: `EntityType` is generated from the `entity-type` enum counted here.
    unsafe { WitEnumMap::new(case_count!("entity-types.wit", "entity-type"), internal) }
});

pub static BIOMES: LazyLock<WitEnumMap<Biome, &'static pumpkin_data::biome::Biome>> =
    LazyLock::new(|| {
        let internal = pumpkin_data::biome::Biome::ALL
            .iter()
            .map(|biome| (biome.registry_id, *biome));
        // SAFETY: `Biome` is generated from the `biome` enum counted here.
        unsafe { WitEnumMap::new(case_count!("biomes.wit", "biome"), internal) }
    });

pub static DATA_COMPONENTS: LazyLock<
    WitEnumMap<DataComponent, pumpkin_data::data_component::DataComponent>,
> = LazyLock::new(|| {
    let internal = (0..=u8::MAX)
        .filter_map(pumpkin_data::data_component::DataComponent::try_from_id)
        .map(|component| (component.to_name(), component));
    // SAFETY: `DataComponent` is generated from the `data-component` enum counted here.
    unsafe {
        WitEnumMap::new(
            case_count!("data-components.wit", "data-component"),
            internal,
        )
    }
});

pub static ENCHANTMENTS: LazyLock<WitEnumMap<Enchantment, &'static pumpkin_data::Enchantment>> =
    LazyLock::new(|| {
        let internal = pumpkin_data::Enchantment::ALL
            .iter()
            .map(|enchantment| (enchantment.name, *enchantment));
        // SAFETY: `Enchantment` is generated from the `enchantment` enum counted here.
        unsafe { WitEnumMap::new(case_count!("enchantments.wit", "enchantment"), internal) }
    });

/// Attributes by name; the server side is the attribute's id.
pub static ATTRIBUTES: LazyLock<WitEnumMap<Attribute, u8>> = LazyLock::new(|| {
    let internal = pumpkin_data::attributes::Attributes::ALL
        .iter()
        .map(|attribute| (attribute.name, attribute.id));
    // SAFETY: `Attribute` is generated from the `attribute` enum counted here.
    unsafe { WitEnumMap::new(case_count!("attributes.wit", "attribute"), internal) }
});

/// Damage types, which the server can only look up by name. Ask [`WitEnumMap::to_wit`] with
/// the damage type's id.
pub static DAMAGE_TYPES: LazyLock<WitEnumMap<DamageType, pumpkin_data::damage::DamageType>> =
    LazyLock::new(|| {
        let lookup = |name: &str| {
            pumpkin_data::damage::DamageType::from_name(name)
                .map(|damage_type| (damage_type.id.to_string(), damage_type))
        };
        // SAFETY: `DamageType` is generated from the `damage-type` enum counted here.
        unsafe { WitEnumMap::with_lookup(case_count!("damage-types.wit", "damage-type"), lookup) }
    });

pub static CUSTOM_STATISTICS: LazyLock<
    WitEnumMap<CustomStatistic, pumpkin_data::statistic::CustomStatistic>,
> = LazyLock::new(|| {
    let internal: Vec<_> = (0..=i32::from(u8::MAX))
        .filter_map(pumpkin_data::statistic::CustomStatistic::from_i32)
        .map(|statistic| (format!("{statistic:?}"), statistic))
        .collect();
    let internal = internal
        .iter()
        .map(|(name, statistic)| (name.as_str(), *statistic));
    // SAFETY: `CustomStatistic` is generated from the `custom-statistic` enum counted here.
    unsafe { WitEnumMap::new(case_count!("statistics.wit", "custom-statistic"), internal) }
});

pub static GAME_RULES: LazyLock<WitEnumMap<GameRule, pumpkin_data::game_rules::GameRule>> =
    LazyLock::new(|| {
        let internal: Vec<_> = pumpkin_data::game_rules::GameRule::all()
            .iter()
            .map(|rule| (rule.to_string(), rule.clone()))
            .collect();
        let internal = internal
            .iter()
            .map(|(name, rule)| (name.as_str(), rule.clone()));
        // SAFETY: `GameRule` is generated from the `game-rule` enum counted here.
        unsafe { WitEnumMap::new(case_count!("game-rules.wit", "game-rule"), internal) }
    });

/// Entity statuses by name; the server side is the status byte sent to clients.
pub static ENTITY_STATUSES: LazyLock<WitEnumMap<EntityStatus, u8>> = LazyLock::new(|| {
    let internal: HashMap<String, u8> =
        serde_json::from_str(include_str!("../../../assets/entity_statuses.json"))
            .unwrap_or_default();
    let internal = internal
        .iter()
        .map(|(name, status)| (name.as_str(), *status));
    // SAFETY: `EntityStatus` is generated from the `entity-status` enum counted here.
    unsafe {
        WitEnumMap::new(
            case_count!("entity-statuses.wit", "entity-status"),
            internal,
        )
    }
});

#[cfg(test)]
mod tests {
    use super::*;
    use pumpkin_wasm_host_common::wit_enum::canonical_name;

    /// Checks that every server value the interface has a case for maps to the case of the
    /// same name, and that the case maps back to a value of that name. Returns how many did.
    fn assert_round_trip<W: Copy + std::fmt::Debug, I: Clone>(
        map: &WitEnumMap<W, I>,
        names: impl IntoIterator<Item = String>,
        wit_as_u8: impl Fn(W) -> u8,
        name_of: impl Fn(&I) -> String,
    ) -> usize {
        let mut mapped = 0;
        for name in names {
            if let Some(case) = map.to_wit(&name) {
                assert_eq!(
                    canonical_name(&format!("{case:?}")),
                    canonical_name(&name),
                    "{name} got another value's case"
                );
                let back = map.from_wit(wit_as_u8(case));
                assert_eq!(
                    back.as_ref().map(|value| canonical_name(&name_of(value))),
                    Some(canonical_name(&name)),
                    "{name} did not map back"
                );
                mapped += 1;
            }
        }
        mapped
    }

    #[test]
    fn entity_types_biomes_and_components_map_by_name() {
        let entities = pumpkin_data::entity::EntityType::ALL
            .iter()
            .map(|entity| entity.resource_name.to_string());
        let wit_cases = case_count!("entity-types.wit", "entity-type");
        assert!(wit_cases > 100);
        let mapped = assert_round_trip(
            &ENTITY_TYPES,
            entities,
            |case| case as u8,
            |entity| entity.resource_name.to_string(),
        );
        assert_eq!(
            mapped,
            wit_cases.min(pumpkin_data::entity::EntityType::ALL.len())
        );
        assert!(matches!(
            ENTITY_TYPES.to_wit("zombified_piglin"),
            Some(EntityType::ZombifiedPiglin)
        ));

        let biomes = pumpkin_data::biome::Biome::ALL
            .iter()
            .map(|biome| biome.registry_id.to_string());
        let mapped = assert_round_trip(
            &BIOMES,
            biomes,
            |case| case as u8,
            |biome| biome.registry_id.to_string(),
        );
        assert!(mapped > 50);

        let components = (0..=u8::MAX)
            .filter_map(pumpkin_data::data_component::DataComponent::try_from_id)
            .map(|component| component.to_name().to_string());
        let mapped = assert_round_trip(
            &DATA_COMPONENTS,
            components,
            |case| case as u8,
            |component| component.to_name().to_string(),
        );
        assert!(mapped > 100);
    }

    #[test]
    fn the_other_tables_map_by_name() {
        let enchantments = pumpkin_data::Enchantment::ALL
            .iter()
            .map(|enchantment| enchantment.name.to_string());
        let mapped = assert_round_trip(
            &ENCHANTMENTS,
            enchantments,
            |case| case as u8,
            |enchantment| enchantment.name.to_string(),
        );
        assert!(mapped > 30);

        let rules = pumpkin_data::game_rules::GameRule::all()
            .iter()
            .map(ToString::to_string);
        let mapped = assert_round_trip(&GAME_RULES, rules, |case| case as u8, ToString::to_string);
        assert!(mapped > 30);

        let statistics = (0..=i32::from(u8::MAX))
            .filter_map(pumpkin_data::statistic::CustomStatistic::from_i32)
            .map(|statistic| format!("{statistic:?}"));
        let mapped = assert_round_trip(
            &CUSTOM_STATISTICS,
            statistics,
            |case| case as u8,
            |statistic| format!("{statistic:?}"),
        );
        assert!(mapped > 50);

        let generic = pumpkin_data::damage::DamageType::GENERIC;
        assert!(matches!(
            DAMAGE_TYPES.to_wit(&generic.id.to_string()),
            Some(DamageType::Generic)
        ));
        assert_eq!(
            DAMAGE_TYPES
                .from_wit(DamageType::Generic as u8)
                .map(|damage_type| damage_type.id),
            Some(generic.id)
        );
        assert!(DAMAGE_TYPES.to_wit("255").is_none());

        let armor = &pumpkin_data::attributes::Attributes::ARMOR;
        assert!(matches!(
            ATTRIBUTES.to_wit(armor.name),
            Some(Attribute::Armor)
        ));
    }

    #[test]
    fn entity_statuses_map_to_the_byte_clients_expect() {
        assert_eq!(
            ENTITY_STATUSES.from_wit(EntityStatus::Death as u8),
            Some(pumpkin_data::entity_status::EntityStatus::Death as u8)
        );
        assert_eq!(
            ENTITY_STATUSES.from_wit(EntityStatus::ArmadilloPeek as u8),
            Some(pumpkin_data::entity_status::EntityStatus::ArmadilloPeek as u8)
        );
        let cases = case_count!("entity-statuses.wit", "entity-status");
        assert!(cases > 50);
        assert!((0..cases).all(|case| ENTITY_STATUSES.from_wit(case as u8).is_some()));
    }

    /// For one table: the interface cases the server has no value for, and the server values
    /// the interface has no case for.
    fn unmatched<W: Copy + std::fmt::Debug, I: Clone>(
        map: &WitEnumMap<W, I>,
        server_keys_and_names: impl IntoIterator<Item = (String, String)>,
    ) -> (Vec<String>, Vec<String>) {
        let cases = map
            .cases_without_value()
            .into_iter()
            .map(str::to_string)
            .collect();
        let mut values: Vec<String> = server_keys_and_names
            .into_iter()
            .filter(|(key, _)| map.to_wit(key).is_none())
            .map(|(_, name)| name)
            .collect();
        values.sort();
        (cases, values)
    }

    fn named(names: impl IntoIterator<Item = String>) -> Vec<(String, String)> {
        names.into_iter().map(|name| (name.clone(), name)).collect()
    }

    /// What does not match by name between this API version and the server, per table.
    fn all_unmatched() -> Vec<(&'static str, Vec<String>, Vec<String>)> {
        let statuses: HashMap<String, u8> =
            serde_json::from_str(include_str!("../../../assets/entity_statuses.json")).unwrap();
        let damage_types = (0..=u8::MAX)
            .filter_map(pumpkin_data::damage::DamageType::from_id)
            .map(|damage_type| {
                (
                    damage_type.id.to_string(),
                    damage_type.message_id.to_string(),
                )
            });
        let tables = vec![
            (
                "entity types",
                unmatched(
                    &ENTITY_TYPES,
                    named(
                        pumpkin_data::entity::EntityType::ALL
                            .iter()
                            .map(|entity| entity.resource_name.to_string()),
                    ),
                ),
            ),
            (
                "biomes",
                unmatched(
                    &BIOMES,
                    named(
                        pumpkin_data::biome::Biome::ALL
                            .iter()
                            .map(|biome| biome.registry_id.to_string()),
                    ),
                ),
            ),
            (
                "data components",
                unmatched(
                    &DATA_COMPONENTS,
                    named(
                        (0..=u8::MAX)
                            .filter_map(pumpkin_data::data_component::DataComponent::try_from_id)
                            .map(|component| component.to_name().to_string()),
                    ),
                ),
            ),
            (
                "enchantments",
                unmatched(
                    &ENCHANTMENTS,
                    named(
                        pumpkin_data::Enchantment::ALL
                            .iter()
                            .map(|enchantment| enchantment.name.to_string()),
                    ),
                ),
            ),
            (
                "attributes",
                unmatched(
                    &ATTRIBUTES,
                    named(
                        pumpkin_data::attributes::Attributes::ALL
                            .iter()
                            .map(|attribute| attribute.name.to_string()),
                    ),
                ),
            ),
            ("damage types", unmatched(&DAMAGE_TYPES, damage_types)),
            (
                "custom statistics",
                unmatched(
                    &CUSTOM_STATISTICS,
                    named(
                        (0..=i32::from(u8::MAX))
                            .filter_map(pumpkin_data::statistic::CustomStatistic::from_i32)
                            .map(|statistic| format!("{statistic:?}")),
                    ),
                ),
            ),
            (
                "game rules",
                unmatched(
                    &GAME_RULES,
                    named(
                        pumpkin_data::game_rules::GameRule::all()
                            .iter()
                            .map(ToString::to_string),
                    ),
                ),
            ),
            (
                "entity statuses",
                unmatched(&ENTITY_STATUSES, named(statuses.into_keys())),
            ),
        ];
        tables
            .into_iter()
            .map(|(table, (cases, values))| (table, cases, values))
            .filter(|(_, cases, values)| !(cases.is_empty() && values.is_empty()))
            .collect()
    }

    #[test]
    fn the_values_without_a_counterpart_are_the_known_ones() {
        let expected: Vec<(&str, Vec<String>, Vec<String>)> = EXPECTED_UNMATCHED
            .iter()
            .map(|(table, cases, values)| {
                (
                    *table,
                    cases.iter().map(ToString::to_string).collect(),
                    values.iter().map(ToString::to_string).collect(),
                )
            })
            .collect();
        assert_eq!(all_unmatched(), expected);
    }

    /// Per table: interface cases the server has no value for, then server values this API
    /// version has no case for.
    const EXPECTED_UNMATCHED: &[(&str, &[&str], &[&str])] = &[
        ("entity types", &[], &["frostbite", "ice_ball"]),
        ("biomes", &[], &["ice_caves"]),
        ("data components", &[], &["minecraft:dispense_behavior"]),
    ];
}
