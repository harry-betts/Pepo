//! Loot functions that are stored as JSON (`LootFunctionKind::Raw`): `set_damage`, `set_enchantments`,
//! `enchant_randomly`, `enchant_with_levels`, `set_potion`, `set_instrument`, `set_ominous_bottle_amplifier`, `set_name`,
//! `set_components`, `copy_state`, `copy_components`, filtered and `exploration_map` (the rest: `functions.rs`).
//! Behaviour follows vanilla's `net.minecraft.world.level.storage.loot.functions` (including the order of random
//! draws); verified against vanilla by `tools/parity/harnesses/loot_gen.py`.

use std::borrow::Cow;

use pumpkin_data::Enchantment;
use pumpkin_data::data_component::DataComponent;
use pumpkin_data::data_component_impl::{
    BlockStateImpl, CustomNameImpl, DataComponentImpl, EnchantmentsImpl, InstrumentImpl,
    ItemNameImpl, MapIdImpl, OminousBottleAmplifierImpl, PotionContentsImpl,
    StoredEnchantmentsImpl,
};
use pumpkin_data::item::Item;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::potion::Potion;
use pumpkin_data::tag::RegistryKey;
use pumpkin_util::loot_table::parser::{parse_functions, provider};
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::random::RandomImpl;
use serde_json::Value;

use super::generation::{Generator, Stack};

pub(super) fn strip(name: &str) -> &str {
    name.strip_prefix("minecraft:").unwrap_or(name)
}

/// Members (registry names with namespace) of an `options`-style holder set: `#tag`, a single id or a list.
pub(super) fn holder_set(value: &Value, key: RegistryKey) -> Vec<String> {
    match value {
        Value::String(s) => s.strip_prefix('#').map_or_else(
            || {
                if s.contains(':') {
                    vec![s.clone()]
                } else {
                    vec![format!("minecraft:{s}")]
                }
            },
            |tag| {
                let tag = if tag.contains(':') {
                    tag.to_owned()
                } else {
                    format!("minecraft:{tag}")
                };
                pumpkin_data::tag::get_tag_values(key, &tag)
                    .map(|v| v.iter().map(|s| (*s).to_owned()).collect())
                    .unwrap_or_default()
            },
        ),
        Value::Array(a) => a.iter().flat_map(|v| holder_set(v, key)).collect(),
        _ => Vec::new(),
    }
}

/// Runs `edit` on a temporary `ItemStack` that owns the component patch of `stack`.
fn with_stack<R>(stack: &mut Stack, edit: impl FnOnce(&mut ItemStack) -> R) -> R {
    let mut t = ItemStack::new(1, stack.item);
    t.patch = std::mem::take(&mut stack.patch);
    let r = edit(&mut t);
    stack.patch = t.patch;
    r
}

fn mth_next_int(rng: &mut impl RandomImpl, min: i32, max: i32) -> i32 {
    if min >= max {
        min
    } else {
        rng.next_bounded_i32(max - min + 1) + min
    }
}

/// `EnchantmentHelper.updateEnchantments`: books use the stored enchantments component.
fn update_enchantments(stack: &mut Stack, f: impl FnOnce(&mut Vec<(&'static Enchantment, i32)>)) {
    let book = stack.item == &Item::ENCHANTED_BOOK;
    with_stack(stack, |t| {
        let mut list: Vec<(&'static Enchantment, i32)> = if book {
            t.get_data_component::<StoredEnchantmentsImpl>()
                .map(|e| e.enchantment.to_vec())
        } else {
            t.get_data_component::<EnchantmentsImpl>()
                .map(|e| e.enchantment.to_vec())
        }
        .unwrap_or_default();
        f(&mut list);
        let id = if book {
            DataComponent::StoredEnchantments
        } else {
            DataComponent::Enchantments
        };
        t.patch.retain(|(c, _)| *c != id);
        if !list.is_empty() {
            let value: Box<dyn DataComponentImpl> = if book {
                StoredEnchantmentsImpl {
                    enchantment: Cow::Owned(list),
                }
                .to_dyn()
            } else {
                EnchantmentsImpl {
                    enchantment: Cow::Owned(list),
                }
                .to_dyn()
            };
            t.patch.push((id, Some(value)));
        }
    });
}

fn set_level(list: &mut Vec<(&'static Enchantment, i32)>, e: &'static Enchantment, level: i32) {
    list.retain(|(x, _)| *x != e);
    if level > 0 {
        list.push((e, level.min(255)));
    }
}

fn set_component(stack: &mut Stack, id: DataComponent, value: Box<dyn DataComponentImpl>) {
    stack.patch.retain(|(c, _)| *c != id);
    stack.patch.push((id, Some(value)));
}

impl Generator<'_, '_> {
    fn raw_int(&mut self, v: Option<&Value>) -> Option<i32> {
        Some(self.number_int(provider(v?)?))
    }

    /// Applies one raw function. Returns `false` when the stack must be discarded (`filtered`/`discard`).
    #[expect(
        clippy::too_many_lines,
        reason = "one flat sequence that follows vanilla's source"
    )]
    pub(super) fn raw(&mut self, kind: &str, params: &str, stack: &mut Stack) -> bool {
        let Ok(p) = serde_json::from_str::<Value>(params) else {
            return true;
        };
        match kind {
            "set_damage" => {
                let add = p.get("add").and_then(Value::as_bool).unwrap_or(false);
                let Some(max) =
                    with_stack(stack, |t| t.get_max_damage().filter(|_| t.is_damageable()))
                else {
                    return true;
                };
                let base = if add {
                    1.0 - with_stack(stack, |t| t.get_damage()) as f32 / max as f32
                } else {
                    0.0
                };
                let Some(d) = p.get("damage").and_then(provider) else {
                    return true;
                };
                let value = self.number_float(d);
                let f = 1.0 - (value + base).clamp(0.0, 1.0);
                let damage = (f * max as f32).floor() as i32;
                with_stack(stack, |t| t.set_damage(damage));
            }
            "set_enchantments" => {
                let add = p.get("add").and_then(Value::as_bool).unwrap_or(false);
                let mut levels = Vec::new();
                if let Some(Value::Object(m)) = p.get("enchantments") {
                    for (name, v) in m {
                        let level = provider(v).map_or(0, |pr| self.number_int(pr));
                        if let Some(e) = pumpkin_data::dynamic_enchantments::lookup(name) {
                            levels.push((e, level));
                        }
                    }
                }
                // vanilla `stack.transmuteCopy(ENCHANTED_BOOK)` for a book (count and components kept)
                if stack.item == &Item::BOOK {
                    stack.item = &Item::ENCHANTED_BOOK;
                }
                update_enchantments(stack, |list| {
                    for (e, level) in levels {
                        let old = list.iter().find(|(x, _)| *x == e).map_or(0, |(_, l)| *l);
                        let new = if add {
                            (old + level).clamp(0, 255)
                        } else {
                            level.clamp(0, 255)
                        };
                        set_level(list, e, new);
                    }
                });
            }
            "enchant_randomly" => {
                let only_compatible = p
                    .get("only_compatible")
                    .and_then(Value::as_bool)
                    .unwrap_or(true);
                let is_book = stack.item == &Item::BOOK;
                let any = !only_compatible || is_book;
                let names: Vec<&'static Enchantment> =
                    p.get("options")
                        .map_or_else(pumpkin_data::dynamic_enchantments::all, |o| {
                            holder_set(o, RegistryKey::Enchantment)
                                .iter()
                                .filter_map(|n| pumpkin_data::dynamic_enchantments::lookup(n))
                                .collect()
                        });
                let list: Vec<_> = names
                    .into_iter()
                    .filter(|e| any || e.can_enchant(stack.item))
                    .collect();
                if list.is_empty() {
                    tracing::warn!(
                        "Couldn't find a compatible enchantment for {}",
                        stack.item.registry_key
                    );
                    return true;
                }
                let e = list[self.rng.next_bounded_i32(list.len() as i32) as usize];
                let level = mth_next_int(&mut self.rng, 1, e.max_level);
                if is_book {
                    stack.item = &Item::ENCHANTED_BOOK;
                    stack.count = 1;
                    stack.patch.clear();
                }
                update_enchantments(stack, |list| {
                    let old = list.iter().find(|(x, _)| *x == e).map_or(0, |(_, l)| *l);
                    set_level(list, e, old.max(level));
                });
            }
            "enchant_with_levels" => {
                let Some(levels) = self.raw_int(p.get("levels")) else {
                    return true;
                };
                let candidates: Vec<&'static Enchantment> =
                    p.get("options")
                        .map_or_else(pumpkin_data::dynamic_enchantments::all, |o| {
                            holder_set(o, RegistryKey::Enchantment)
                                .iter()
                                .filter_map(|n| pumpkin_data::dynamic_enchantments::lookup(n))
                                .collect()
                        });
                let mut template = ItemStack::new(1, stack.item);
                template.patch = stack
                    .patch
                    .iter()
                    .map(|(c, v)| (*c, v.as_ref().map(|v| v.clone_dyn())))
                    .collect();
                let chosen = pumpkin_inventory::enchanting::offers::select_enchantments_from(
                    &mut self.rng,
                    &template,
                    levels,
                    &candidates,
                );
                if stack.item == &Item::BOOK {
                    stack.item = &Item::ENCHANTED_BOOK;
                    stack.count = 1;
                    stack.patch.clear();
                }
                for (e, level) in chosen {
                    update_enchantments(stack, |list| {
                        let old = list.iter().find(|(x, _)| *x == e).map_or(0, |(_, l)| *l);
                        set_level(list, e, old.max(level));
                    });
                }
            }
            "set_potion" => {
                let Some(id) = p
                    .get("id")
                    .and_then(Value::as_str)
                    .and_then(|s| Potion::from_name(strip(s)))
                else {
                    return true;
                };
                let mut contents = with_stack(stack, |t| {
                    t.get_data_component::<PotionContentsImpl>().cloned()
                })
                .unwrap_or(PotionContentsImpl {
                    potion_id: None,
                    custom_color: None,
                    custom_effects: Vec::new(),
                    custom_name: None,
                });
                contents.potion_id = Some(i32::from(id.id));
                set_component(stack, DataComponent::PotionContents, contents.to_dyn());
            }
            "set_ominous_bottle_amplifier" => {
                let Some(a) = self.raw_int(p.get("amplifier")) else {
                    return true;
                };
                set_component(
                    stack,
                    DataComponent::OminousBottleAmplifier,
                    OminousBottleAmplifierImpl {
                        amplifier: a.clamp(0, 4),
                    }
                    .to_dyn(),
                );
            }
            "set_instrument" => {
                let list = p
                    .get("options")
                    .map(|o| holder_set(o, RegistryKey::Instrument))
                    .unwrap_or_default();
                if list.is_empty() {
                    return true;
                }
                let mut name = list[self.rng.next_bounded_i32(list.len() as i32) as usize].clone();
                if !name.contains(':') {
                    name = format!("minecraft:{name}");
                }
                set_component(
                    stack,
                    DataComponent::Instrument,
                    InstrumentImpl {
                        instrument: Cow::Owned(name),
                    }
                    .to_dyn(),
                );
            }
            "set_name" => {
                let Some(name) = p.get("name") else {
                    return true;
                };
                let target = p
                    .get("target")
                    .and_then(Value::as_str)
                    .unwrap_or("custom_name");
                if target == "item_name" {
                    let component = serde_json::from_value(name.clone())
                        .unwrap_or_else(|_| pumpkin_util::text::TextComponent::empty());
                    set_component(
                        stack,
                        DataComponent::ItemName,
                        ItemNameImpl {
                            name: component.into(),
                        }
                        .to_dyn(),
                    );
                } else {
                    let text = name
                        .get("text")
                        .and_then(Value::as_str)
                        .or_else(|| name.get("translate").and_then(Value::as_str))
                        .or_else(|| name.as_str())
                        .unwrap_or_default()
                        .to_owned();
                    set_component(
                        stack,
                        DataComponent::CustomName,
                        CustomNameImpl {
                            name: pumpkin_util::text::TextComponent::text(text),
                        }
                        .to_dyn(),
                    );
                }
            }
            "set_components" => {
                if let Some(Value::Object(m)) = p.get("components") {
                    super::components::apply_json_components(stack, m);
                }
            }
            "copy_state" => {
                let Some(state) = self.params.block_state else {
                    return true;
                };
                let block = pumpkin_data::Block::from_state_id(state.id);
                let wanted = p.get("block").and_then(Value::as_str).map(strip);
                if wanted.is_some_and(|w| w != block.name) {
                    return true;
                }
                let names: Vec<&str> = p
                    .get("properties")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(Value::as_str).collect())
                    .unwrap_or_default();
                let Some(props) = block.properties(state.id) else {
                    return true;
                };
                let mut out: Vec<(Cow<'static, str>, Cow<'static, str>)> = Vec::new();
                for prop in props.to_props() {
                    let key = prop.key().to_str();
                    if names.contains(&key) {
                        out.push((Cow::Borrowed(key), Cow::Borrowed(prop.value_str())));
                    }
                }
                let mut existing =
                    with_stack(stack, |t| t.get_data_component::<BlockStateImpl>().cloned())
                        .map_or_else(Vec::new, |b| b.properties.to_vec());
                for (k, v) in out {
                    existing.retain(|(x, _)| *x != k);
                    existing.push((k, v));
                }
                let new = BlockStateImpl {
                    properties: Cow::Owned(existing),
                };
                // a value equal to the item's prototype is not part of the patch (vanilla drops it)
                let default_equal = ItemStack::new(1, stack.item)
                    .get_data_component::<BlockStateImpl>()
                    .is_some_and(|d| *d == new);
                if default_equal {
                    stack.patch.retain(|(c, _)| *c != DataComponent::BlockState);
                } else {
                    set_component(stack, DataComponent::BlockState, new.to_dyn());
                }
            }
            "copy_components" => {
                let Some(source) = self.params.block_entity_components.clone() else {
                    return true;
                };
                let include: Option<Vec<String>> =
                    p.get("include").and_then(Value::as_array).map(|a| {
                        a.iter()
                            .filter_map(Value::as_str)
                            .map(|s| strip(s).to_owned())
                            .collect()
                    });
                let exclude: Vec<String> = p
                    .get("exclude")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(Value::as_str)
                            .map(|s| strip(s).to_owned())
                            .collect()
                    })
                    .unwrap_or_default();
                for (id, value) in source.iter() {
                    let name = id.to_name();
                    let name = strip(name);
                    if include
                        .as_ref()
                        .is_some_and(|ids| !ids.iter().any(|i| i == name))
                        || exclude.iter().any(|e| e == name)
                    {
                        continue;
                    }
                    set_component(stack, *id, value.clone_dyn());
                }
            }
            "exploration_map" => {
                if stack.count <= 0 {
                    return true;
                }
                let Some(world) = self.params.world else {
                    return true;
                };
                let Some(position) = self.params.position else {
                    return true;
                };
                let Some(destination) = p.get("destination") else {
                    return true;
                };
                let decoration = p
                    .get("decoration")
                    .and_then(Value::as_str)
                    .map_or("woodland_mansion", strip);
                let Some(decoration) =
                    pumpkin_data::map_decoration::MapDecorationType::from_name(decoration)
                else {
                    return true;
                };

                let targets: Vec<_> = holder_set(destination, RegistryKey::WorldgenStructure)
                    .iter()
                    .filter_map(|name| pumpkin_data::structures::StructureKeys::from_name(name))
                    .collect();
                if targets.is_empty() {
                    return true;
                }
                let sets = pumpkin_data::structures::StructureSet::ALL;
                let matches: Vec<Vec<_>> = sets
                    .iter()
                    .map(|set| {
                        set.structures
                            .iter()
                            .filter_map(|entry| {
                                targets
                                    .contains(&entry.structure)
                                    .then_some(entry.structure)
                            })
                            .collect()
                    })
                    .collect();
                let searches: Vec<_> = sets
                    .iter()
                    .zip(&matches)
                    .filter(|(_, structures)| !structures.is_empty())
                    .map(|(set, structures)| (set, structures.as_slice()))
                    .collect();
                let origin = BlockPos(pumpkin_util::math::vector3::Vector3::new(
                    position.x.floor() as i32,
                    position.y.floor() as i32,
                    position.z.floor() as i32,
                ));
                let generator = world.level.world_gen.load_full();
                let radius = p
                    .get("search_radius")
                    .and_then(Value::as_i64)
                    .and_then(|value| i32::try_from(value).ok())
                    .unwrap_or(50);
                // vanilla `ExplorationMapFunction.skipKnownStructures` (default true): a start an earlier map already
                // used (`StructureStart.references >= 1`) is skipped, and the start chosen is marked as used
                let skip_known = p
                    .get("skip_existing_chunks")
                    .and_then(Value::as_bool)
                    .unwrap_or(true);
                let level = &world.level;
                let found = if skip_known {
                    pumpkin_world::generation::generator::structure_finder::find_nearest_unknown_structure_start_in_sets(
                        origin, &searches, radius, &generator,
                        &|key, x, z| level.is_structure_start_referenced(key, x, z))
                } else {
                    pumpkin_world::generation::generator::structure_finder::find_nearest_structure_start_in_sets(
                        origin, &searches, radius, &generator)
                };
                let Some((target, structure)) = found else {
                    return true;
                };
                if skip_known {
                    level.add_structure_start_reference(
                        structure,
                        target.0.x >> 4,
                        target.0.z >> 4,
                    );
                }
                let Some(server) = world.server.upgrade() else {
                    return true;
                };
                let map_id = server.next_map_id();
                let zoom = p
                    .get("zoom")
                    .and_then(Value::as_i64)
                    .and_then(|value| i8::try_from(value).ok())
                    .unwrap_or(2);
                let map = server.map_manager.create_map(
                    map_id,
                    world.dimension.clone(),
                    target.0.x,
                    target.0.z,
                    zoom,
                );
                let _ = map;
                // vanilla `MapItemSavedData.addTargetDecoration(stack, pos, "+", type)`: the marker rides in the item's component
                let mut decorations =
                    pumpkin_data::data_component_impl::MapDecorationsImpl::default();
                decorations.put(
                    "+",
                    pumpkin_data::data_component_impl::MapDecorationEntry {
                        decoration_type: decoration.id,
                        x: f64::from(target.0.x),
                        z: f64::from(target.0.z),
                        rotation: 180.0,
                    },
                );
                // 26.3 `ExplorationMapFunction` keeps the item (the tables name `buried_treasure_map`, ...)
                stack
                    .patch
                    .retain(|(component, _)| *component != DataComponent::MapId);
                stack.patch.push((
                    DataComponent::MapId,
                    Some(MapIdImpl { id: map_id }.to_dyn()),
                ));
                stack
                    .patch
                    .retain(|(component, _)| *component != DataComponent::MapDecorations);
                stack
                    .patch
                    .push((DataComponent::MapDecorations, Some(decorations.to_dyn())));
            }
            "filtered" => {
                let passes = p.get("item_filter").is_none_or(|f| item_filter(stack, f));
                let branch = if passes {
                    p.get("on_pass")
                } else {
                    p.get("on_fail")
                };
                if let Some(branch) = branch {
                    return self.apply_all(&parse_functions(branch), stack);
                }
            }
            other => return self.extra_function(other, &p, stack),
        }
        true
    }
}

/// `ItemPredicate` subset used by loot tables: item ids/tags and "component present" predicates.
#[expect(
    clippy::needless_pass_by_ref_mut,
    reason = "the signature matches its siblings"
)]
fn item_filter(stack: &mut Stack, filter: &Value) -> bool {
    if let Some(items) = filter.get("items") {
        let ok = holder_set(items, RegistryKey::Item)
            .iter()
            .any(|n| strip(n) == stack.item.registry_key);
        if !ok {
            return false;
        }
    }
    if let Some(Value::Object(preds)) = filter.get("predicates") {
        for (name, v) in preds {
            let present = stack
                .patch
                .iter()
                .any(|(c, value)| strip(c.to_name()) == strip(name) && value.is_some());
            if v.as_object().is_some_and(serde_json::Map::is_empty) && !present {
                return false;
            }
        }
    }
    true
}
