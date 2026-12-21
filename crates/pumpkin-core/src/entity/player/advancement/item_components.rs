//! The `components` and `predicates` parts of an item predicate (vanilla `DataComponentMatchers`).
//!
//! Exact component values and the typed component predicates (`custom_data`, `potion_contents`, `container`, `bundle_contents`, `attribute_modifiers`, `stored_enchantments`), evaluated against an `ItemStack`.
//!
//! The collection predicates (`contains` / `counts` / `size`) follow vanilla's `CollectionPredicate`.

use pumpkin_data::data_component::DataComponent;
use pumpkin_data::data_component_impl::{
    AttributeModifiersImpl, BundleContentsImpl, ContainerImpl, CustomDataImpl, Operation,
    PotionContentsImpl, StoredEnchantmentsImpl,
};
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::potion::Potion;
use pumpkin_data::tag::RegistryKey;
use pumpkin_nbt::tag::NbtTag;
use serde_json::Value;

use super::predicate::{
    EnchantmentPredicate, IntBounds, ItemPredicate, TagOrIdMatcher, matches_tag_or_id,
};
use crate::data::datapack::context_provider_loader::json_value_to_nbt;

/// One entry of an item predicate's `components` / `predicates` objects.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ComponentCheck {
    /// `components`: the stack's value of the component equals this (decoded with the component's codec).
    Exact(DataComponent, Value),
    /// `predicates.minecraft:custom_data`: an NBT predicate (SNBT string or compound), partial list matching.
    CustomData(Value),
    /// `predicates.minecraft:potion_contents`: the `potions` holder set and `effects` collection.
    Potions {
        potions: Option<TagOrIdMatcher>,
        effects: Option<Value>,
    },
    /// `predicates.minecraft:container` (`items`: a collection predicate of item predicates).
    Container(Option<Value>),
    /// `predicates.minecraft:bundle_contents`.
    Bundle(Option<Value>),
    /// `predicates.minecraft:attribute_modifiers` (`modifiers`: a collection predicate of entry predicates).
    AttributeModifiers(Option<Value>),
    /// `predicates.minecraft:stored_enchantments`.
    StoredEnchantments(Vec<EnchantmentPredicate>),
    /// `predicates.minecraft:trim`: `material` and `pattern` holder sets.
    Trim {
        material: Option<TagOrIdMatcher>,
        pattern: Option<TagOrIdMatcher>,
    },
    /// `predicates.minecraft:jukebox_playable`: the `song` holder set.
    Jukebox(Option<TagOrIdMatcher>),
    /// `predicates.minecraft:written_book_content`: `author`, `title`, `generation`, `resolved` and the `pages`
    /// collection of text components.
    WrittenBook {
        author: Option<String>,
        title: Option<String>,
        generation: Option<IntBounds>,
        resolved: Option<bool>,
        pages: Option<Value>,
    },
    /// `predicates.minecraft:writable_book_content`: the `pages` collection of plain strings.
    WritableBook(Option<Value>),
    /// `predicates.minecraft:firework_explosion`: `shape`, `has_twinkle`, `has_trail`.
    FireworkExplosion {
        shape: Option<String>,
        twinkle: Option<bool>,
        trail: Option<bool>,
    },
    /// `predicates.minecraft:fireworks`: the `explosions` collection of firework explosion predicates and `flight_duration`.
    Fireworks {
        explosions: Option<Value>,
        flight_duration: Option<IntBounds>,
    },
    /// `predicates.minecraft:villager/variant`: a holder set of villager types.
    VillagerVariant(Option<TagOrIdMatcher>),
    /// A predicate type this evaluator does not implement: never matches.
    Unsupported,
}

/// Parses the entries of `components` (exact values).
#[must_use]
pub fn parse_components(components: &serde_json::Map<String, Value>) -> Vec<ComponentCheck> {
    components
        .iter()
        .map(|(name, value)| {
            // a `!` prefix asks for the absence of the component
            DataComponent::try_from_name(name).map_or(ComponentCheck::Unsupported, |c| {
                ComponentCheck::Exact(c, value.clone())
            })
        })
        .collect()
}

/// Parses one entry of `predicates` (the typed component predicates), except `enchantments` and `damage` which the
/// item predicate holds as typed fields.
pub fn parse_predicate(name: &str, value: &Value) -> ComponentCheck {
    match name.strip_prefix("minecraft:").unwrap_or(name) {
        "custom_data" => ComponentCheck::CustomData(value.clone()),
        "potion_contents" => ComponentCheck::Potions {
            potions: value.get("potions").and_then(TagOrIdMatcher::from_value),
            effects: value.get("effects").cloned(),
        },
        "container" => ComponentCheck::Container(value.get("items").cloned()),
        "bundle_contents" => ComponentCheck::Bundle(value.get("items").cloned()),
        "attribute_modifiers" => {
            ComponentCheck::AttributeModifiers(value.get("modifiers").cloned())
        }
        "stored_enchantments" => ComponentCheck::StoredEnchantments(
            value
                .as_array()
                .map(|list| {
                    list.iter()
                        .filter_map(|cond| {
                            let enchantment = cond.get("enchantments")?;
                            let levels = cond.get("levels").and_then(IntBounds::from_value);
                            Some(EnchantmentPredicate {
                                enchantment: match enchantment {
                                    Value::String(s) => s.clone(),
                                    Value::Array(a) => a.first()?.as_str()?.to_owned(),
                                    _ => return None,
                                },
                                min_level: levels.as_ref().and_then(|l| l.min).unwrap_or(1),
                                max_level: levels.and_then(|l| l.max),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default(),
        ),
        "trim" => ComponentCheck::Trim {
            material: value.get("material").and_then(TagOrIdMatcher::from_value),
            pattern: value.get("pattern").and_then(TagOrIdMatcher::from_value),
        },
        "jukebox_playable" => {
            ComponentCheck::Jukebox(value.get("song").and_then(TagOrIdMatcher::from_value))
        }
        "written_book_content" => ComponentCheck::WrittenBook {
            author: value
                .get("author")
                .and_then(Value::as_str)
                .map(str::to_owned),
            title: value
                .get("title")
                .and_then(Value::as_str)
                .map(str::to_owned),
            generation: value.get("generation").and_then(IntBounds::from_value),
            resolved: value.get("resolved").and_then(Value::as_bool),
            pages: value.get("pages").cloned(),
        },
        "writable_book_content" => ComponentCheck::WritableBook(value.get("pages").cloned()),
        "firework_explosion" => ComponentCheck::FireworkExplosion {
            shape: value
                .get("shape")
                .and_then(Value::as_str)
                .map(str::to_owned),
            twinkle: value.get("has_twinkle").and_then(Value::as_bool),
            trail: value.get("has_trail").and_then(Value::as_bool),
        },
        "fireworks" => ComponentCheck::Fireworks {
            explosions: value.get("explosions").cloned(),
            flight_duration: value.get("flight_duration").and_then(IntBounds::from_value),
        },
        "villager/variant" => ComponentCheck::VillagerVariant(TagOrIdMatcher::from_value(value)),
        _ => ComponentCheck::Unsupported,
    }
}

impl ComponentCheck {
    #[must_use]
    #[expect(
        clippy::too_many_lines,
        reason = "one flat sequence that follows vanilla's source"
    )]
    pub fn matches(&self, stack: &ItemStack) -> bool {
        match self {
            Self::Exact(component, expected) => stack
                .get_data_component_by_id(*component)
                .zip(pumpkin_data::data_component_impl::read_data(
                    *component,
                    &json_value_to_nbt(expected),
                ))
                .is_some_and(|(actual, expected)| actual.equal(expected.as_ref())),
            Self::CustomData(expected) => {
                let Some(actual) = stack.get_data_component::<CustomDataImpl>() else {
                    return false;
                };
                nbt_predicate(expected).is_some_and(|expected| {
                    compare_nbt(&expected, &NbtTag::Compound(actual.data.clone()))
                })
            }
            Self::Potions { potions, effects } => {
                let Some(contents) = stack.get_data_component::<PotionContentsImpl>() else {
                    return false;
                };
                let potion = contents
                    .potion_id
                    .and_then(|id| u8::try_from(id).ok())
                    .and_then(Potion::from_id);
                potions.as_ref().is_none_or(|set| {
                    potion.is_some_and(|p| set.matches(RegistryKey::Potion, p.name))
                }) && effects.as_ref().is_none_or(|collection| {
                    // vanilla `PotionContents.getAllEffects`: the potion's own effects, then the custom ones
                    let mut all: Vec<EffectView> = potion
                        .map(|p| {
                            p.effects
                                .iter()
                                .map(|e| EffectView {
                                    id: e.effect_type.minecraft_name.to_string(),
                                    amplifier: i64::from(e.amplifier),
                                    duration: i64::from(e.duration),
                                    ambient: e.ambient,
                                    visible: e.show_particles,
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    all.extend(contents.custom_effects.iter().map(|e| EffectView {
                        id: e.effect_id.to_string(),
                        amplifier: i64::from(e.amplifier),
                        duration: i64::from(e.duration),
                        ambient: e.ambient,
                        visible: e.show_particles,
                    }));
                    collection_matches(collection, &all, effect_instance_matches)
                })
            }
            Self::Container(items) => {
                let Some(container) = stack.get_data_component::<ContainerImpl>() else {
                    return false;
                };
                let stacks: Vec<&ItemStack> = container
                    .items
                    .iter()
                    .map(|(_, s)| s)
                    .filter(|s| !s.is_empty())
                    .collect();
                items
                    .as_ref()
                    .is_none_or(|p| collection_matches(p, &stacks, item_matches))
            }
            Self::Bundle(items) => {
                let Some(bundle) = stack.get_data_component::<BundleContentsImpl>() else {
                    return false;
                };
                let stacks: Vec<&ItemStack> = bundle.items.iter().collect();
                items
                    .as_ref()
                    .is_none_or(|p| collection_matches(p, &stacks, item_matches))
            }
            Self::AttributeModifiers(modifiers) => {
                let Some(component) = stack.get_data_component::<AttributeModifiersImpl>() else {
                    return false;
                };
                let entries: Vec<_> = component.attribute_modifiers.iter().collect();
                modifiers
                    .as_ref()
                    .is_none_or(|p| collection_matches(p, &entries, modifier_matches))
            }
            Self::StoredEnchantments(wanted) => {
                let Some(stored) = stack.get_data_component::<StoredEnchantmentsImpl>() else {
                    return false;
                };
                wanted.iter().all(|w| {
                    stored.enchantment.iter().any(|(e, level)| {
                        matches_tag_or_id(RegistryKey::Enchantment, &w.enchantment, e.registry_key)
                            && i64::from(*level) >= w.min_level
                            && w.max_level.is_none_or(|max| i64::from(*level) <= max)
                    })
                })
            }
            Self::Trim { material, pattern } => {
                let Some(NbtTag::Compound(trim)) = stack
                    .get_data_component_by_id(DataComponent::Trim)
                    .map(pumpkin_data::data_component_impl::DataComponentImpl::write_data)
                else {
                    return false;
                };
                let holder = |name: &str| trim.get_string(name).map(str::to_owned);
                let ok = |set: &Option<TagOrIdMatcher>, actual: Option<String>| {
                    set.as_ref().is_none_or(|s| {
                        s.patterns.is_empty()
                            || actual.is_some_and(|a| {
                                s.patterns
                                    .iter()
                                    .any(|p| super::predicate::matches_id(p, &a))
                            })
                    })
                };
                ok(material, holder("material")) && ok(pattern, holder("pattern"))
            }
            Self::Jukebox(song) => {
                let Some(NbtTag::Compound(c)) = stack
                    .get_data_component_by_id(DataComponent::JukeboxPlayable)
                    .map(pumpkin_data::data_component_impl::DataComponentImpl::write_data)
                else {
                    return false;
                };
                song.as_ref().is_none_or(|s| {
                    s.patterns.is_empty()
                        || c.get_string("song").is_some_and(|actual| {
                            s.patterns
                                .iter()
                                .any(|p| super::predicate::matches_id(p, actual))
                        })
                })
            }
            Self::WrittenBook {
                author,
                title,
                generation,
                resolved,
                pages,
            } => {
                let Some(book) =
                    stack.get_data_component::<pumpkin_data::data_component_impl::WrittenBookContentImpl>()
                else {
                    return false;
                };
                author.as_ref().is_none_or(|a| *a == book.author)
                    && title.as_ref().is_none_or(|t| *t == book.title)
                    && generation
                        .as_ref()
                        .is_none_or(|g| g.matches(i64::from(book.generation)))
                    && resolved.is_none_or(|r| r == book.resolved)
                    && pages.as_ref().is_none_or(|p| {
                        let pages: Vec<&pumpkin_util::text::TextComponent> =
                            book.pages.iter().collect();
                        collection_matches(p, &pages, |expected, page| {
                            pumpkin_util::text::TextComponent::from_nbt(&json_value_to_nbt(
                                expected,
                            )) == **page
                        })
                    })
            }
            Self::WritableBook(pages) => {
                let Some(book) = stack
                    .get_data_component::<pumpkin_data::data_component_impl::WritableBookContentImpl>()
                else {
                    return false;
                };
                pages.as_ref().is_none_or(|p| {
                    let pages: Vec<&String> = book.pages.iter().collect();
                    collection_matches(p, &pages, |expected, page| {
                        expected.as_str() == Some(page.as_str())
                    })
                })
            }
            Self::FireworkExplosion {
                shape,
                twinkle,
                trail,
            } => stack
                .get_data_component::<pumpkin_data::data_component_impl::FireworkExplosionImpl>()
                .is_some_and(|e| explosion_matches(shape.as_deref(), *twinkle, *trail, e)),
            Self::Fireworks {
                explosions,
                flight_duration,
            } => {
                let Some(fireworks) =
                    stack.get_data_component::<pumpkin_data::data_component_impl::FireworksImpl>()
                else {
                    return false;
                };
                explosions.as_ref().is_none_or(|p| {
                    let list: Vec<&pumpkin_data::data_component_impl::FireworkExplosionImpl> =
                        fireworks.explosions.iter().collect();
                    collection_matches(p, &list, |expected, e| {
                        explosion_matches(
                            expected.get("shape").and_then(Value::as_str),
                            expected.get("has_twinkle").and_then(Value::as_bool),
                            expected.get("has_trail").and_then(Value::as_bool),
                            e,
                        )
                    })
                }) && flight_duration
                    .as_ref()
                    .is_none_or(|b| b.matches(i64::from(fireworks.flight_duration)))
            }
            Self::VillagerVariant(set) => stack
                .get_data_component::<pumpkin_data::data_component_impl::VillagerVariantImpl>()
                .is_some_and(|v| {
                    set.as_ref().is_none_or(|s| {
                        s.patterns
                            .iter()
                            .any(|p| super::predicate::matches_id(p, &v.value))
                    })
                }),
            Self::Unsupported => false,
        }
    }
}

/// `FireworkExplosionPredicate.FireworkPredicate`: every present field of `shape`, `has_twinkle`, `has_trail` equals the explosion's.
fn explosion_matches(
    shape: Option<&str>,
    twinkle: Option<bool>,
    trail: Option<bool>,
    explosion: &pumpkin_data::data_component_impl::FireworkExplosionImpl,
) -> bool {
    shape.is_none_or(|s| s == explosion.shape.to_name())
        && twinkle.is_none_or(|t| t == explosion.has_twinkle)
        && trail.is_none_or(|t| t == explosion.has_trail)
}

/// A mob effect instance as the `effects` collection of a potion predicate sees it.
struct EffectView {
    id: String,
    amplifier: i64,
    duration: i64,
    ambient: bool,
    visible: bool,
}

/// `MobEffectsPredicate.test`: the predicate (effect id -> `MobEffectInstancePredicate`) has an entry for the effect and it matches.
fn effect_instance_matches(predicate: &Value, effect: &EffectView) -> bool {
    let Some(entries) = predicate.as_object() else {
        return false;
    };
    entries.iter().any(|(id, requirement)| {
        super::predicate::matches_id(id, &effect.id)
            && requirement
                .get("amplifier")
                .and_then(IntBounds::from_value)
                .is_none_or(|b| b.matches(effect.amplifier))
            && requirement
                .get("duration")
                .and_then(IntBounds::from_value)
                .is_none_or(|b| b.matches(effect.duration))
            && requirement
                .get("ambient")
                .and_then(Value::as_bool)
                .is_none_or(|a| a == effect.ambient)
            && requirement
                .get("visible")
                .and_then(Value::as_bool)
                .is_none_or(|v| v == effect.visible)
    })
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "the signature matches its siblings and the trait"
)]
fn item_matches(predicate: &Value, stack: &&ItemStack) -> bool {
    ItemPredicate::from_value(predicate).matches_stack(stack)
}

/// `AttributeModifiersPredicate.EntryPredicate`: attribute (holder set), id, amount, operation, slot; every present one.
#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "the signature matches its siblings and the trait"
)]
fn modifier_matches(
    predicate: &Value,
    modifier: &&pumpkin_data::data_component_impl::Modifier,
) -> bool {
    if let Some(attribute) = predicate
        .get("attribute")
        .and_then(TagOrIdMatcher::from_value)
        && !attribute.patterns.is_empty()
        && !attribute
            .patterns
            .iter()
            .any(|p| super::predicate::matches_id(p, modifier.r#type.name))
    {
        return false;
    }
    if let Some(id) = predicate.get("id").and_then(Value::as_str)
        && !super::predicate::matches_id(id, modifier.id)
    {
        return false;
    }
    if let Some(bounds) = predicate.get("amount") {
        let min = bounds
            .get("min")
            .and_then(Value::as_f64)
            .or_else(|| bounds.as_f64());
        let max = bounds
            .get("max")
            .and_then(Value::as_f64)
            .or_else(|| bounds.as_f64());
        if min.is_some_and(|m| modifier.amount < m) || max.is_some_and(|m| modifier.amount > m) {
            return false;
        }
    }
    if let Some(operation) = predicate.get("operation").and_then(Value::as_str) {
        let actual = match modifier.operation {
            Operation::AddValue => "add_value",
            Operation::AddMultipliedBase => "add_multiplied_base",
            Operation::AddMultipliedTotal => "add_multiplied_total",
        };
        if operation != actual {
            return false;
        }
    }
    if let Some(slot) = predicate.get("slot").and_then(Value::as_str)
        && slot_name(&modifier.slot) != slot
    {
        return false;
    }
    true
}

/// The `EquipmentSlotGroup` serialized name of an attribute modifier slot.
const fn slot_name(slot: &pumpkin_data::AttributeModifierSlot) -> &'static str {
    use pumpkin_data::AttributeModifierSlot as S;
    match slot {
        S::Any => "any",
        S::MainHand => "mainhand",
        S::OffHand => "offhand",
        S::Hand => "hand",
        S::Armor => "armor",
        S::Feet => "feet",
        S::Legs => "legs",
        S::Chest => "chest",
        S::Head => "head",
        S::Body => "body",
        S::Saddle => "saddle",
    }
}

/// Vanilla `CollectionPredicate.test`: `contains` (every listed predicate matches some element; each element
/// removes all predicates it matches), `counts` (the number of elements matching a test is within its bounds) and `size`.
fn collection_matches<T>(
    predicate: &Value,
    items: &[T],
    test: impl Fn(&Value, &T) -> bool,
) -> bool {
    if let Some(contains) = predicate.get("contains") {
        let mut remaining: Vec<&Value> = match contains {
            Value::Array(list) => list.iter().collect(),
            single => vec![single],
        };
        if !remaining.is_empty() {
            let mut satisfied = false;
            for item in items {
                remaining.retain(|p| !test(p, item));
                if remaining.is_empty() {
                    satisfied = true;
                    break;
                }
            }
            if !satisfied {
                return false;
            }
        }
    }
    if let Some(counts) = predicate.get("count").or_else(|| predicate.get("counts")) {
        let entries: Vec<&Value> = match counts {
            Value::Array(list) => list.iter().collect(),
            single => vec![single],
        };
        for entry in entries {
            let Some(test_pred) = entry.get("test") else {
                continue;
            };
            let matching = items.iter().filter(|i| test(test_pred, i)).count() as i64;
            if let Some(bounds) = entry.get("count").and_then(IntBounds::from_value)
                && !bounds.matches(matching)
            {
                return false;
            }
        }
    }
    if let Some(size) = predicate.get("size").and_then(IntBounds::from_value)
        && !size.matches(items.len() as i64)
    {
        return false;
    }
    true
}

/// The NBT of an `NbtPredicate` (an SNBT string, or an object read as JSON-encoded NBT).
pub(crate) fn nbt_predicate(value: &Value) -> Option<NbtTag> {
    match value {
        Value::String(snbt) => {
            let mut reader = crate::command::string_reader::StringReader::new(snbt.as_str());
            crate::command::snbt::SnbtParser::parse_for_commands(&mut reader).ok()
        }
        other => Some(json_value_to_nbt(other)),
    }
}

/// Vanilla `NbtUtils.compareNbt(expected, actual, true)`.
///
/// Compounds match key by key (a missing key in `actual` fails), a non-empty expected list needs every element to match some actual element (an empty one needs an empty actual list), anything else must be equal and of the same type.
///
#[must_use]
pub fn compare_nbt(expected: &NbtTag, actual: &NbtTag) -> bool {
    match (expected, actual) {
        (NbtTag::Compound(e), NbtTag::Compound(a)) => e
            .child_tags
            .iter()
            .all(|(key, ev)| a.get(key).is_some_and(|av| compare_nbt(ev, av))),
        (NbtTag::List(e), NbtTag::List(a)) => {
            if e.is_empty() {
                a.is_empty()
            } else {
                e.iter().all(|ev| a.iter().any(|av| compare_nbt(ev, av)))
            }
        }
        (e, a) => std::mem::discriminant(e) == std::mem::discriminant(a) && e == a,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pumpkin_data::data_component_impl::{
        FireworkExplosionImpl, FireworksImpl, PotionContentsImpl, StatusEffectInstance,
        VillagerVariantImpl, WritableBookContentImpl, WrittenBookContentImpl,
    };
    use pumpkin_data::item::Item;
    use pumpkin_util::text::TextComponent;
    use serde_json::json;

    fn matches(stack: &ItemStack, predicate: &Value) -> bool {
        crate::world::loot::item_predicate_matches(stack, predicate)
    }

    #[test]
    fn potion_effects_use_the_potion_and_the_custom_effects() {
        let mut stack = ItemStack::new(1, &Item::POTION);
        stack.set_data_component(PotionContentsImpl {
            potion_id: Potion::from_name("healing").map(|p| i32::from(p.id)),
            custom_color: None,
            custom_effects: vec![StatusEffectInstance {
                effect_id: "minecraft:speed".into(),
                amplifier: 2,
                duration: 600,
                ambient: false,
                show_particles: true,
                show_icon: true,
            }],
            custom_name: None,
        });
        let predicate = |effects: Value| json!({"predicates": {"minecraft:potion_contents": {"effects": effects}}});
        // a custom effect (amplifier 2) and the potion's own instant health
        assert!(matches(
            &stack,
            &predicate(json!({"contains": [{"minecraft:speed": {"amplifier": {"min": 2}}}]}))
        ));
        assert!(!matches(
            &stack,
            &predicate(json!({"contains": [{"minecraft:speed": {"amplifier": {"min": 3}}}]}))
        ));
        assert!(matches(
            &stack,
            &predicate(json!({"contains": [{"minecraft:instant_health": {}}], "size": 2}))
        ));
        assert!(!matches(
            &stack,
            &predicate(json!({"contains": [{"minecraft:regeneration": {}}]}))
        ));
        assert!(matches(
            &stack,
            &predicate(
                json!({"count": [{"test": {"minecraft:speed": {"visible": true}}, "count": 1}]})
            )
        ));
    }

    #[test]
    fn firework_and_book_predicates() {
        let explosion = FireworkExplosionImpl::new(
            pumpkin_data::data_component_impl::FireworkExplosionShape::Star,
            vec![1],
            vec![],
            true,
            false,
        );
        let mut rocket = ItemStack::new(1, &Item::FIREWORK_ROCKET);
        rocket.set_data_component(FireworksImpl::new(2, vec![explosion.clone()]));
        assert!(matches(
            &rocket,
            &json!({"predicates": {"minecraft:fireworks": {
            "flight_duration": {"min": 2}, "explosions": {"contains": [{"shape": "star", "has_trail": true}]}}}})
        ));
        assert!(!matches(
            &rocket,
            &json!({"predicates": {"minecraft:fireworks": {
            "explosions": {"contains": [{"shape": "burst"}]}}}})
        ));
        assert!(!matches(
            &rocket,
            &json!({"predicates": {"minecraft:fireworks": {"flight_duration": {"min": 3}}}})
        ));
        let mut star = ItemStack::new(1, &Item::FIREWORK_STAR);
        star.set_data_component(explosion);
        assert!(matches(
            &star,
            &json!({"predicates": {"minecraft:firework_explosion": {"shape": "star", "has_twinkle": false}}})
        ));
        assert!(!matches(
            &star,
            &json!({"predicates": {"minecraft:firework_explosion": {"has_twinkle": true}}})
        ));

        let mut writable = ItemStack::new(1, &Item::WRITABLE_BOOK);
        writable.set_data_component(WritableBookContentImpl {
            pages: vec!["one".to_string(), "two".to_string()],
        });
        assert!(matches(
            &writable,
            &json!({"predicates": {"minecraft:writable_book_content": {
            "pages": {"contains": ["two"], "size": 2}}}})
        ));
        assert!(!matches(
            &writable,
            &json!({"predicates": {"minecraft:writable_book_content": {"pages": {"contains": ["three"]}}}})
        ));

        let mut written = ItemStack::new(1, &Item::WRITTEN_BOOK);
        written.set_data_component(WrittenBookContentImpl {
            title: "T".to_string(),
            author: "A".to_string(),
            generation: 1,
            pages: vec![TextComponent::text("hello")],
            resolved: false,
        });
        assert!(matches(
            &written,
            &json!({"predicates": {"minecraft:written_book_content": {
            "author": "A", "pages": {"contains": ["hello"]}}}})
        ));
        assert!(!matches(
            &written,
            &json!({"predicates": {"minecraft:written_book_content": {"pages": {"contains": ["bye"]}}}})
        ));
    }

    #[test]
    fn villager_variant_predicate() {
        let mut stack = ItemStack::new(1, &Item::STICK);
        stack.set_data_component(VillagerVariantImpl {
            value: "minecraft:desert".into(),
        });
        assert!(matches(
            &stack,
            &json!({"predicates": {"minecraft:villager/variant": "minecraft:desert"}})
        ));
        assert!(matches(
            &stack,
            &json!({"predicates": {"minecraft:villager/variant": ["minecraft:plains", "minecraft:desert"]}})
        ));
        assert!(!matches(
            &stack,
            &json!({"predicates": {"minecraft:villager/variant": "minecraft:plains"}})
        ));
    }
}
