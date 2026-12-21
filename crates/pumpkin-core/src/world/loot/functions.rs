//! The loot functions and the `slots` entry that built-in tables do not use (data packs, `/item modify`, `/loot`):
//! the rest of `net.minecraft.world.level.storage.loot.functions`. `toggle_tooltips` is not implemented
//! (`minecraft:tooltip_display` carries no data yet).

use std::borrow::Cow;

use pumpkin_data::data_component::DataComponent;
use pumpkin_data::data_component_impl::{
    AttributeModifiersImpl, BannerPatternsImpl, BundleContentsImpl, ChargedProjectilesImpl,
    ContainerImpl, ContainerLootImpl, CustomDataImpl, CustomModelDataImpl, CustomNameImpl,
    DataComponentImpl, DyedColorImpl, FireworkExplosionImpl, FireworkExplosionShape, FireworksImpl,
    LoreImpl, PotionContentsImpl, ProfileImpl, ProfileProperty, WritableBookContentImpl,
    WrittenBookContentImpl,
};
use pumpkin_data::dye_color::DyeColor;
use pumpkin_data::item::Item;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::potion::Potion;
use pumpkin_nbt::{compound::NbtCompound, tag::NbtTag};
use pumpkin_util::loot_table::parser::{parse_functions, parse_loot_table, provider};
use pumpkin_util::random::RandomImpl;
use pumpkin_util::text::TextComponent;
use serde_json::Value;

use super::generation::{Generator, Stack};
use super::numbers::{context_entity, nbt_path, storage_compound};
use super::predicates::{item_matches, json_to_nbt};
use crate::command::CommandSource;
use crate::command::argument_types::argument_type::ArgumentType;
use crate::command::argument_types::nbt::NbtCompoundArgumentType;
use crate::command::string_reader::StringReader;

/// `ListOperation.apply`: `replace_all` (default), `replace_section`, `insert`, `append`.
fn list_operation<T: Clone>(spec: &Value, old: Vec<T>, new: Vec<T>, max: usize) -> Vec<T> {
    let number = |key: &str| {
        spec.get(key)
            .and_then(Value::as_u64)
            .and_then(|value| usize::try_from(value).ok())
    };
    let offset = number("offset").unwrap_or(0);
    let mode = spec.get("mode").and_then(Value::as_str).unwrap_or_default();
    let result: Vec<T> = match mode {
        "append" => old.iter().cloned().chain(new).collect(),
        "insert" => {
            if offset > old.len() {
                return old;
            }
            let mut result = old.clone();
            result.splice(offset..offset, new);
            result
        }
        "replace_section" => {
            if offset > old.len() {
                return old;
            }
            let size = number("size").unwrap_or(new.len());
            let end = offset.saturating_add(size).min(old.len());
            let mut result = old.clone();
            result.splice(offset..end, new);
            result
        }
        _ => new,
    };
    if result.len() > max { old } else { result }
}

fn component<T: DataComponentImpl + Clone + 'static>(stack: &Stack) -> Option<T> {
    current(stack).get_data_component::<T>().cloned()
}

/// The stack as an `ItemStack` (prototype components included).
fn current(stack: &Stack) -> ItemStack {
    let mut item_stack = ItemStack::new(stack.count.clamp(1, 99) as u8, stack.item);
    item_stack.patch = stack
        .patch
        .iter()
        .map(|(id, value)| (*id, value.as_ref().map(|value| value.clone_dyn())))
        .collect();
    item_stack
}

fn set(stack: &mut Stack, id: DataComponent, value: Box<dyn DataComponentImpl>) {
    stack.patch.retain(|(c, _)| *c != id);
    stack.patch.push((id, Some(value)));
}

fn text(value: &Value) -> TextComponent {
    value.as_str().map_or_else(
        || serde_json::from_value(value.clone()).unwrap_or_else(|_| TextComponent::empty()),
        |text| TextComponent::text(text.to_owned()),
    )
}

/// `Filterable<T>`: the unfiltered value.
fn raw_value(value: &Value) -> &Value {
    value.get("raw").unwrap_or(value)
}

fn explosion(value: &Value, base: FireworkExplosionImpl) -> FireworkExplosionImpl {
    let colors = |key: &str, old: Vec<i32>| {
        value
            .get(key)
            .and_then(Value::as_array)
            .map_or(old, |list| {
                list.iter()
                    .filter_map(Value::as_i64)
                    .map(|color| color as i32)
                    .collect()
            })
    };
    let flag = |keys: [&str; 2], old: bool| {
        keys.iter()
            .find_map(|key| value.get(key).and_then(Value::as_bool))
            .unwrap_or(old)
    };
    FireworkExplosionImpl {
        shape: value
            .get("shape")
            .and_then(Value::as_str)
            .and_then(FireworkExplosionShape::from_name)
            .unwrap_or(base.shape),
        colors: colors("colors", base.colors),
        fade_colors: colors("fade_colors", base.fade_colors),
        has_trail: flag(["trail", "has_trail"], base.has_trail),
        has_twinkle: flag(["twinkle", "has_twinkle"], base.has_twinkle),
    }
}

const fn small_ball() -> FireworkExplosionImpl {
    FireworkExplosionImpl {
        shape: FireworkExplosionShape::SmallBall,
        colors: Vec::new(),
        fade_colors: Vec::new(),
        has_trail: false,
        has_twinkle: false,
    }
}

fn compound_from(value: &Value) -> Option<NbtCompound> {
    match value {
        Value::String(snbt) => <NbtCompoundArgumentType as ArgumentType<CommandSource>>::parse(
            &NbtCompoundArgumentType,
            &mut StringReader::new(snbt.as_str()),
        )
        .ok(),
        other => match json_to_nbt(other)? {
            NbtTag::Compound(compound) => Some(compound),
            _ => None,
        },
    }
}

fn contents(stack: &Stack, component_name: &str) -> Vec<ItemStack> {
    match component_name {
        "container" => component::<ContainerImpl>(stack).map_or_else(Vec::new, |c| {
            c.items.into_iter().map(|(_, item)| item).collect()
        }),
        "bundle_contents" => {
            component::<BundleContentsImpl>(stack).map_or_else(Vec::new, |c| c.items)
        }
        "charged_projectiles" => {
            component::<ChargedProjectilesImpl>(stack).map_or_else(Vec::new, |c| {
                c.projectiles
                    .iter()
                    .filter_map(ItemStack::read_item_stack)
                    .collect()
            })
        }
        _ => Vec::new(),
    }
}

/// `ContainerComponentManipulator.setContents`.
fn set_contents(stack: &mut Stack, component_name: &str, items: Vec<ItemStack>) {
    let items = items.into_iter().filter(|item| !item.is_empty());
    match component_name {
        "container" => set(
            stack,
            DataComponent::Container,
            ContainerImpl {
                items: items
                    .take(256)
                    .enumerate()
                    .map(|(slot, item)| (slot as u8, item))
                    .collect(),
            }
            .to_dyn(),
        ),
        "bundle_contents" => set(
            stack,
            DataComponent::BundleContents,
            BundleContentsImpl {
                items: items.collect(),
                selected: -1,
            }
            .to_dyn(),
        ),
        "charged_projectiles" => set(
            stack,
            DataComponent::ChargedProjectiles,
            ChargedProjectilesImpl {
                projectiles: items
                    .map(|item| {
                        let mut compound = NbtCompound::new();
                        item.write_item_stack(&mut compound);
                        compound
                    })
                    .collect(),
            }
            .to_dyn(),
        ),
        _ => {}
    }
}

fn copied(item: &ItemStack) -> Stack {
    Stack {
        item: item.item,
        count: i32::from(item.item_count),
        patch: item
            .patch
            .iter()
            .map(|(id, value)| (*id, value.as_ref().map(|value| value.clone_dyn())))
            .collect(),
    }
}

impl Generator<'_, '_> {
    fn provided_int(&mut self, value: Option<&Value>) -> Option<i32> {
        Some(self.number_int(provider(value?)?))
    }

    /// Returns `false` when the stack must be discarded.
    #[allow(clippy::too_many_lines)]
    pub(super) fn extra_function(&mut self, kind: &str, p: &Value, stack: &mut Stack) -> bool {
        match kind {
            "discard" => return false,
            "sequence" => {
                if let Some(functions) = p.get("functions") {
                    return self.apply_all(&parse_functions(functions), stack);
                }
            }
            "set_item" => {
                if let Some(item) = p
                    .get("item")
                    .and_then(Value::as_str)
                    .and_then(|name| Item::from_registry_key(super::raw::strip(name)))
                {
                    stack.item = item;
                }
            }
            "set_custom_data" => {
                if let Some(tag) = p.get("tag").and_then(compound_from) {
                    let mut data = component::<CustomDataImpl>(stack)
                        .map_or_else(NbtCompound::new, |data| data.data);
                    data.merge(&tag);
                    set(
                        stack,
                        DataComponent::CustomData,
                        CustomDataImpl::new(data).to_dyn(),
                    );
                }
            }
            "copy_custom_data" => self.copy_custom_data(p, stack),
            "set_attributes" => self.set_attributes(p, stack),
            "copy_name" => {
                let Some(source) = p.get("source").and_then(Value::as_str) else {
                    return true;
                };
                let name = if source == "block_entity" {
                    let Some(components) = self.params.block_entity_components.as_ref() else {
                        return true;
                    };
                    components
                        .iter()
                        .find(|(id, _)| *id == DataComponent::CustomName)
                        .and_then(|(_, value)| value.as_any().downcast_ref::<CustomNameImpl>())
                        .map(|name| name.name.clone())
                } else {
                    let Some(entity) = context_entity(source, self.params) else {
                        return true;
                    };
                    (**entity.get_entity().custom_name.load()).clone()
                };
                match name {
                    Some(name) => set(
                        stack,
                        DataComponent::CustomName,
                        CustomNameImpl { name }.to_dyn(),
                    ),
                    None => stack.patch.retain(|(c, _)| *c != DataComponent::CustomName),
                }
            }
            "set_contents" => {
                let (Some(name), Some(entries)) =
                    (p.get("component").and_then(Value::as_str), p.get("entries"))
                else {
                    return true;
                };
                // reuse the table parser for the entry list
                let table = serde_json::json!({ "pools": [{ "entries": entries }] }).to_string();
                let Some(table) = parse_loot_table(&table) else {
                    return true;
                };
                let mut items = Vec::new();
                for pool in &table.pools {
                    for generated in self.all_entries(&pool.entries) {
                        let max = i32::from(current(&generated).get_max_stack_size()).max(1);
                        let mut left = generated.count;
                        while left > 0 {
                            let mut item = current(&generated);
                            item.item_count = left.min(max) as u8;
                            left -= max;
                            items.push(item);
                        }
                    }
                }
                set_contents(stack, super::raw::strip(name), items);
            }
            "modify_contents" => {
                let (Some(name), Some(modifier)) = (
                    p.get("component").and_then(Value::as_str),
                    p.get("modifier"),
                ) else {
                    return true;
                };
                let name = super::raw::strip(name);
                let old = contents(stack, name);
                if old.is_empty() {
                    return true;
                }
                let functions = parse_functions(modifier);
                let items = old
                    .iter()
                    .filter_map(|item| {
                        let mut inner = copied(item);
                        if !self.apply_all(&functions, &mut inner) || inner.count <= 0 {
                            return None;
                        }
                        Some(current(&inner))
                    })
                    .collect();
                set_contents(stack, name, items);
            }
            "set_loot_table" => {
                let Some(name) = p.get("name").and_then(Value::as_str) else {
                    return true;
                };
                let seed = p.get("seed").and_then(Value::as_i64).unwrap_or(0);
                set(
                    stack,
                    DataComponent::ContainerLoot,
                    ContainerLootImpl {
                        loot_table: name.to_owned(),
                        seed,
                    }
                    .to_dyn(),
                );
            }
            "set_lore" => {
                let new = p
                    .get("lore")
                    .and_then(Value::as_array)
                    .map(|lines| lines.iter().map(text).collect())
                    .unwrap_or_default();
                let old = component::<LoreImpl>(stack).map_or_else(Vec::new, |lore| lore.lines);
                set(
                    stack,
                    DataComponent::Lore,
                    LoreImpl {
                        lines: list_operation(p, old, new, 256),
                    }
                    .to_dyn(),
                );
            }
            "fill_player_head" => {
                if stack.item != &Item::PLAYER_HEAD {
                    return true;
                }
                let Some(player) = p
                    .get("entity")
                    .and_then(Value::as_str)
                    .and_then(|name| context_entity(name, self.params))
                    .and_then(|entity| entity.get_player())
                else {
                    return true;
                };
                let id = player.gameprofile.id.as_u128();
                let properties = player
                    .gameprofile
                    .properties
                    .load()
                    .iter()
                    .map(|property| ProfileProperty {
                        name: property.name.to_string(),
                        value: property.value.to_string(),
                        signature: property.signature.as_ref().map(ToString::to_string),
                    })
                    .collect();
                let profile = ProfileImpl {
                    name: Some(player.gameprofile.name.clone()),
                    id: Some([
                        (id >> 96) as i32,
                        (id >> 64) as i32,
                        (id >> 32) as i32,
                        id as i32,
                    ]),
                    properties,
                    ..Default::default()
                };
                set(stack, DataComponent::Profile, profile.to_dyn());
            }
            "set_banner_pattern" => {
                let Some(new) = p
                    .get("patterns")
                    .and_then(json_to_nbt)
                    .and_then(|tag| BannerPatternsImpl::read_data(&tag))
                else {
                    return true;
                };
                let mut layers = if p.get("append").and_then(Value::as_bool) == Some(true) {
                    component::<BannerPatternsImpl>(stack).map_or_else(Vec::new, |b| b.layers)
                } else {
                    Vec::new()
                };
                layers.extend(new.layers);
                set(
                    stack,
                    DataComponent::BannerPatterns,
                    BannerPatternsImpl { layers }.to_dyn(),
                );
            }
            "set_random_dyes" => {
                let Some(count) = self.provided_int(p.get("number_of_dyes")) else {
                    return true;
                };
                if count <= 0 {
                    return true;
                }
                let dyes: Vec<DyeColor> = (0..count.min(256))
                    .map(|_| {
                        DyeColor::ALL
                            [self.rng.next_bounded_i32(DyeColor::ALL.len() as i32) as usize]
                    })
                    .collect();
                let rgb = pumpkin_inventory::crafting::crafting_screen_handler::blend_dyed_color(
                    component::<DyedColorImpl>(stack).map(|color| color.rgb),
                    &dyes,
                );
                stack.count = 1;
                set(
                    stack,
                    DataComponent::DyedColor,
                    DyedColorImpl { rgb }.to_dyn(),
                );
            }
            "set_random_potion" => {
                let potions: Vec<&'static Potion> = p.get("options").map_or_else(
                    || (0..=u8::MAX).map_while(Potion::from_id).collect(),
                    |options| {
                        super::raw::holder_set(options, pumpkin_data::tag::RegistryKey::Potion)
                            .iter()
                            .filter_map(|name| Potion::from_name(super::raw::strip(name)))
                            .collect()
                    },
                );
                if potions.is_empty() {
                    return true;
                }
                let potion = potions[self.rng.next_bounded_i32(potions.len() as i32) as usize];
                let mut contents =
                    component::<PotionContentsImpl>(stack).unwrap_or(PotionContentsImpl {
                        potion_id: None,
                        custom_color: None,
                        custom_effects: Vec::new(),
                        custom_name: None,
                    });
                contents.potion_id = Some(i32::from(potion.id));
                set(stack, DataComponent::PotionContents, contents.to_dyn());
            }
            "set_fireworks" => {
                let old = component::<FireworksImpl>(stack)
                    .unwrap_or_else(|| FireworksImpl::new(0, Vec::new()));
                let flight_duration = p
                    .get("flight_duration")
                    .and_then(Value::as_i64)
                    .map_or(old.flight_duration, |duration| {
                        duration.clamp(0, 255) as i32
                    });
                let explosions = match p.get("explosions") {
                    Some(spec) => {
                        let new = spec
                            .get("values")
                            .and_then(Value::as_array)
                            .map(|list| {
                                list.iter()
                                    .map(|value| explosion(value, small_ball()))
                                    .collect()
                            })
                            .unwrap_or_default();
                        list_operation(spec, old.explosions, new, 256)
                    }
                    None => old.explosions,
                };
                set(
                    stack,
                    DataComponent::Fireworks,
                    FireworksImpl::new(flight_duration, explosions).to_dyn(),
                );
            }
            "set_firework_explosion" => {
                let base = component::<FireworkExplosionImpl>(stack).unwrap_or_else(small_ball);
                set(
                    stack,
                    DataComponent::FireworkExplosion,
                    explosion(p, base).to_dyn(),
                );
            }
            "set_book_cover" => {
                let mut book = component::<WrittenBookContentImpl>(stack).unwrap_or_else(|| {
                    WrittenBookContentImpl {
                        title: String::new(),
                        author: String::new(),
                        generation: 0,
                        pages: Vec::new(),
                        resolved: true,
                    }
                });
                if let Some(title) = p.get("title").and_then(|t| raw_value(t).as_str()) {
                    title.clone_into(&mut book.title);
                }
                if let Some(author) = p.get("author").and_then(Value::as_str) {
                    author.clone_into(&mut book.author);
                }
                if let Some(generation) = p.get("generation").and_then(Value::as_i64) {
                    book.generation = generation.clamp(0, 3) as i32;
                }
                set(stack, DataComponent::WrittenBookContent, book.to_dyn());
            }
            "set_written_book_pages" => {
                let mut book = component::<WrittenBookContentImpl>(stack).unwrap_or_else(|| {
                    WrittenBookContentImpl {
                        title: String::new(),
                        author: String::new(),
                        generation: 0,
                        pages: Vec::new(),
                        resolved: true,
                    }
                });
                let new = p
                    .get("pages")
                    .and_then(Value::as_array)
                    .map(|pages| pages.iter().map(|page| text(raw_value(page))).collect())
                    .unwrap_or_default();
                book.pages = list_operation(p, std::mem::take(&mut book.pages), new, usize::MAX);
                set(stack, DataComponent::WrittenBookContent, book.to_dyn());
            }
            "set_writable_book_pages" => {
                let old = component::<WritableBookContentImpl>(stack)
                    .map_or_else(Vec::new, |book| book.pages);
                let new = p
                    .get("pages")
                    .and_then(Value::as_array)
                    .map(|pages| {
                        pages
                            .iter()
                            .filter_map(|page| raw_value(page).as_str().map(str::to_owned))
                            .collect()
                    })
                    .unwrap_or_default();
                set(
                    stack,
                    DataComponent::WritableBookContent,
                    WritableBookContentImpl {
                        pages: list_operation(p, old, new, 100),
                    }
                    .to_dyn(),
                );
            }
            "set_custom_model_data" => self.set_custom_model_data(p, stack),
            other => {
                tracing::debug!("Unsupported loot function {other}");
            }
        }
        true
    }

    fn set_custom_model_data(&mut self, p: &Value, stack: &mut Stack) {
        let mut data = component::<CustomModelDataImpl>(stack).unwrap_or(CustomModelDataImpl {
            floats: Vec::new(),
            flags: Vec::new(),
            strings: Vec::new(),
            colors: Vec::new(),
        });
        let values = |spec: &Value| -> Vec<Value> {
            spec.get("values")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default()
        };
        if let Some(spec) = p.get("floats") {
            let new = values(spec)
                .iter()
                .filter_map(|value| Some(self.number_float(provider(value)?)))
                .collect();
            data.floats = list_operation(spec, data.floats, new, usize::MAX);
        }
        if let Some(spec) = p.get("flags") {
            let new = values(spec).iter().filter_map(Value::as_bool).collect();
            data.flags = list_operation(spec, data.flags, new, usize::MAX);
        }
        if let Some(spec) = p.get("strings") {
            let new = values(spec)
                .iter()
                .filter_map(|value| value.as_str().map(str::to_owned))
                .collect();
            data.strings = list_operation(spec, data.strings, new, usize::MAX);
        }
        if let Some(spec) = p.get("colors") {
            let new = values(spec)
                .iter()
                .filter_map(|value| Some(self.number_int(provider(value)?)))
                .collect();
            data.colors = list_operation(spec, data.colors, new, usize::MAX);
        }
        set(stack, DataComponent::CustomModelData, data.to_dyn());
    }

    /// `SetAttributesFunction`: the slot is drawn before the amount.
    fn set_attributes(&mut self, p: &Value, stack: &mut Stack) {
        let replace = p.get("replace").and_then(Value::as_bool).unwrap_or(true);
        let mut modifiers = if replace {
            Vec::new()
        } else {
            component::<AttributeModifiersImpl>(stack)
                .map_or_else(Vec::new, |c| c.attribute_modifiers.into_owned())
        };
        for modifier in p
            .get("modifiers")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let slots: Vec<&str> = match modifier.get("slot") {
                Some(Value::String(slot)) => vec![slot.as_str()],
                Some(Value::Array(slots)) => slots.iter().filter_map(Value::as_str).collect(),
                _ => Vec::new(),
            };
            if slots.is_empty() {
                continue;
            }
            let slot = slots[self.rng.next_bounded_i32(slots.len() as i32) as usize];
            let Some(amount) = modifier.get("amount").and_then(provider) else {
                continue;
            };
            let amount = self.number_float(amount);
            let field = |key: &str| modifier.get(key).and_then(Value::as_str);
            let (Some(attribute), Some(id), Some(operation)) =
                (field("attribute"), field("id"), field("operation"))
            else {
                continue;
            };
            let mut entry = NbtCompound::new();
            entry.put_string("type", attribute.to_owned());
            entry.put_string("id", id.to_owned());
            entry.put_double("amount", f64::from(amount));
            entry.put_string("operation", operation.to_owned());
            entry.put_string("slot", slot.to_owned());
            let Some(parsed) =
                AttributeModifiersImpl::read_data(&NbtTag::List(vec![NbtTag::Compound(entry)]))
            else {
                continue;
            };
            for new in parsed.attribute_modifiers.iter() {
                modifiers.retain(|old| !(old.id == new.id && old.r#type.name == new.r#type.name));
                modifiers.push(new.clone());
            }
        }
        set(
            stack,
            DataComponent::AttributeModifiers,
            AttributeModifiersImpl {
                attribute_modifiers: Cow::Owned(modifiers),
            }
            .to_dyn(),
        );
    }

    /// `CopyCustomDataFunction`: NBT paths from an entity, block entity or command storage into `custom_data`.
    #[expect(
        clippy::needless_pass_by_ref_mut,
        reason = "the signature matches its siblings"
    )]
    fn copy_custom_data(&mut self, p: &Value, stack: &mut Stack) {
        let Some(source) = p.get("source") else {
            return;
        };
        let context = source
            .as_str()
            .or_else(|| source.get("target").and_then(Value::as_str));
        let root = if source
            .get("type")
            .and_then(Value::as_str)
            .map(super::raw::strip)
            == Some("storage")
        {
            source
                .get("source")
                .and_then(Value::as_str)
                .and_then(|id| storage_compound(id, self.params))
        } else if context == Some("block_entity") {
            self.params
                .world
                .zip(self.params.position)
                .and_then(|(world, pos)| {
                    world.get_block_entity(&pumpkin_util::math::position::BlockPos::containing(
                        pos.x, pos.y, pos.z,
                    ))
                })
                .map(|block_entity| {
                    let mut nbt = NbtCompound::new();
                    block_entity.write_nbt(&mut nbt);
                    NbtTag::Compound(nbt)
                })
        } else {
            context
                .and_then(|name| context_entity(name, self.params))
                .map(|entity| {
                    let mut nbt = NbtCompound::new();
                    entity.write_nbt(&mut nbt);
                    NbtTag::Compound(nbt)
                })
        };
        let Some(root) = root else {
            return;
        };
        let mut data = NbtTag::Compound(
            component::<CustomDataImpl>(stack).map_or_else(NbtCompound::new, |data| data.data),
        );
        for op in p.get("ops").and_then(Value::as_array).into_iter().flatten() {
            let path = |key: &str| op.get(key).and_then(Value::as_str).and_then(nbt_path);
            let (Some(from), Some(to)) = (path("source"), path("target")) else {
                continue;
            };
            let Ok(found) = from.get(&root) else {
                continue;
            };
            match op.get("op").and_then(Value::as_str) {
                Some("append") => {
                    // a failed insert (target is not a list) leaves the data unchanged
                    let _ = to.insert(-1, &mut data, &found);
                }
                Some("merge") => {
                    let mut merged = to
                        .get(&data)
                        .ok()
                        .and_then(|tags| match tags.into_iter().next() {
                            Some(NbtTag::Compound(compound)) => Some(compound),
                            _ => None,
                        })
                        .unwrap_or_default();
                    for tag in found {
                        if let NbtTag::Compound(compound) = tag {
                            merged.merge(&compound);
                        }
                    }
                    let _ = to.set(&mut data, NbtTag::Compound(merged));
                }
                _ => {
                    if let Some(last) = found.into_iter().last() {
                        let _ = to.set(&mut data, last);
                    }
                }
            }
        }
        if let NbtTag::Compound(data) = data {
            if data.child_tags.is_empty() {
                stack.patch.retain(|(c, _)| *c != DataComponent::CustomData);
            } else {
                set(
                    stack,
                    DataComponent::CustomData,
                    CustomDataImpl::new(data).to_dyn(),
                );
            }
        }
    }

    /// `SlotLoot`: the items of a `slot_source` (`slot_range`, `contents`, `filtered`, `limit_slots`, `group`).
    pub(super) fn slot_items(&mut self, source: &str) -> Vec<Stack> {
        let Ok(source) = serde_json::from_str::<Value>(source) else {
            return Vec::new();
        };
        self.slot_source(&source, 0)
            .iter()
            .filter(|item| !item.is_empty())
            .map(copied)
            .collect()
    }

    fn slot_source(&mut self, source: &Value, depth: u8) -> Vec<ItemStack> {
        if depth > 16 {
            return Vec::new();
        }
        if let Some(list) = source.as_array() {
            return list
                .iter()
                .flat_map(|source| self.slot_source(source, depth + 1))
                .collect();
        }
        let kind = source
            .get("type")
            .and_then(Value::as_str)
            .map(super::raw::strip)
            .unwrap_or_default();
        let inner = |generator: &mut Self| {
            source
                .get("slot_source")
                .map_or_else(Vec::new, |s| generator.slot_source(s, depth + 1))
        };
        match kind {
            "group" => source
                .get("terms")
                .map_or_else(Vec::new, |terms| self.slot_source(terms, depth + 1)),
            "filtered" => {
                let mut items = inner(self);
                if let Some(filter) = source.get("item_filter") {
                    items.retain(|item| item_matches(item, filter));
                }
                items
            }
            "limit_slots" => {
                let mut items = inner(self);
                let limit = source.get("limit").and_then(Value::as_u64).unwrap_or(0);
                items.truncate(usize::try_from(limit).unwrap_or(usize::MAX));
                items
            }
            "contents" => {
                let Some(name) = source
                    .get("component")
                    .and_then(Value::as_str)
                    .map(super::raw::strip)
                else {
                    return Vec::new();
                };
                inner(self)
                    .iter()
                    .flat_map(|item| contents(&copied(item), name))
                    .collect()
            }
            "slot_range" => self.slot_range(source),
            _ => Vec::new(),
        }
    }

    fn slot_range(&self, source: &Value) -> Vec<ItemStack> {
        let Some(from) = source.get("source").and_then(Value::as_str) else {
            return Vec::new();
        };
        let names: Vec<&str> = match source.get("slots") {
            Some(Value::String(name)) => vec![name.as_str()],
            Some(Value::Array(names)) => names.iter().filter_map(Value::as_str).collect(),
            _ => Vec::new(),
        };
        let slots = names
            .iter()
            .filter_map(|name| pumpkin_data::slot_ranges::get_slot_range(name))
            .flatten()
            .copied();
        if from == "block_entity" {
            let Some(components) = self.params.block_entity_components.as_ref() else {
                return Vec::new();
            };
            let Some(container) = components
                .iter()
                .find_map(|(_, value)| value.as_any().downcast_ref::<ContainerImpl>())
            else {
                return Vec::new();
            };
            return slots
                .filter_map(|slot| {
                    container
                        .items
                        .iter()
                        .find(|(index, _)| usize::from(*index) == slot)
                        .map(|(_, item)| item.clone())
                })
                .collect();
        }
        let Some(entity) = context_entity(from, self.params) else {
            return Vec::new();
        };
        slots
            .filter_map(|slot| crate::command::commands::execute::entity_slot_stack(entity, slot))
            .collect()
    }
}
