use pumpkin_data::data_component::DataComponent;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_inventory::crafting::crafting_inventory::CraftingInventory;
use pumpkin_inventory::crafting::crafting_screen_handler::match_crafting_recipe;
use pumpkin_inventory::inventory::Inventory;
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_nbt::tag::NbtTag;
use serde_json::{Map, Number, Value, json};
use std::io::Write;

fn required<'a>(value: &'a Value, key: &str) -> &'a Value {
    value.get(key).unwrap_or_else(|| panic!("missing {key}"))
}

fn stack_compound(value: &Value) -> NbtCompound {
    let id = required(value, "id")
        .as_str()
        .unwrap_or_else(|| panic!("item id must be a string"));
    let count = required(value, "count")
        .as_u64()
        .unwrap_or_else(|| panic!("item count must be a nonnegative integer"));
    let mut compound = NbtCompound::new();
    compound.put_string("id", id.to_owned());
    compound.put_int("count", count as i32);

    if let Some(components) = value.get("components").and_then(Value::as_object) {
        let mut tags = NbtCompound::new();
        for (name, component_value) in components {
            let component = DataComponent::try_from_name(name)
                .unwrap_or_else(|| panic!("unknown item component {name}"));
            tags.put(
                component.to_name(),
                json_to_nbt(component_value, Some(component)),
            );
        }
        compound.put_compound("components", tags);
    }
    compound
}

fn json_to_nbt(value: &Value, component: Option<DataComponent>) -> NbtTag {
    if component == Some(DataComponent::CustomName) {
        let name = value
            .as_str()
            .or_else(|| value.get("text").and_then(Value::as_str))
            .unwrap_or_else(|| panic!("custom_name must be a text component"));
        return NbtTag::String(name.into());
    }

    match value {
        Value::Null => NbtTag::End,
        Value::Bool(value) => NbtTag::Byte(i8::from(*value)),
        Value::Number(value) => {
            if let Some(value) = value.as_i64() {
                NbtTag::Int(value as i32)
            } else if let Some(value) = value.as_u64() {
                NbtTag::Long(value as i64)
            } else {
                NbtTag::Double(value.as_f64().unwrap_or_default())
            }
        }
        Value::String(value) => NbtTag::String(value.as_str().into()),
        Value::Array(values) => NbtTag::List(
            values
                .iter()
                .map(|value| json_to_nbt(value, None))
                .collect(),
        ),
        Value::Object(values) => {
            if values.contains_key("id") && values.contains_key("count") {
                return NbtTag::Compound(stack_compound(value));
            }
            let mut compound = NbtCompound::new();
            for (key, value) in values {
                compound.put(key, json_to_nbt(value, None));
            }
            NbtTag::Compound(compound)
        }
    }
}

fn nbt_to_json(tag: &NbtTag) -> Value {
    match tag {
        NbtTag::End => Value::Null,
        NbtTag::Byte(value) => json!(*value),
        NbtTag::Short(value) => json!(*value),
        NbtTag::Int(value) => json!(*value),
        NbtTag::Long(value) => json!(*value),
        NbtTag::Float(value) => {
            Number::from_f64(f64::from(*value)).map_or(Value::Null, Value::Number)
        }
        NbtTag::Double(value) => Number::from_f64(*value).map_or(Value::Null, Value::Number),
        NbtTag::ByteArray(values) => json!(values),
        NbtTag::String(value) => json!(value.as_ref()),
        NbtTag::List(values) => Value::Array(values.iter().map(nbt_to_json).collect()),
        NbtTag::Compound(compound) => Value::Object(
            compound
                .child_tags
                .iter()
                .map(|(key, value)| (key.to_string(), nbt_to_json(value)))
                .collect::<Map<_, _>>(),
        ),
        NbtTag::IntArray(values) => json!(values),
        NbtTag::LongArray(values) => json!(values),
    }
}

pub(crate) fn stack_from_json(value: &Value) -> ItemStack {
    if value.is_null() {
        return ItemStack::EMPTY.clone();
    }
    ItemStack::read_item_stack(&stack_compound(value))
        .unwrap_or_else(|| panic!("invalid item stack"))
}

pub(crate) fn stack_to_json(stack: &ItemStack) -> Value {
    if stack.is_empty() {
        return Value::Null;
    }
    let id = if stack.item.registry_key.starts_with("minecraft:") {
        stack.item.registry_key.to_owned()
    } else {
        format!("minecraft:{}", stack.item.registry_key)
    };
    let mut out = Map::new();
    out.insert("id".into(), json!(id));
    out.insert("count".into(), json!(stack.item_count));
    let components: Map<String, Value> = stack
        .patch
        .iter()
        .map(|(component, value)| {
            (
                component.to_name().to_owned(),
                value
                    .as_ref()
                    .map_or(Value::Null, |value| nbt_to_json(&value.write_data())),
            )
        })
        .collect();
    if !components.is_empty() {
        out.insert("components".into(), Value::Object(components));
    }
    Value::Object(out)
}

fn case(line: &str) -> String {
    let mut fields = line.splitn(4, ' ');
    let _recipe_id = fields.next().unwrap();
    let width: u8 = fields.next().unwrap().parse().unwrap();
    let height: u8 = fields.next().unwrap().parse().unwrap();
    let grid: Value = serde_json::from_str(fields.next().unwrap()).unwrap();
    let slots = grid.as_array().unwrap();
    assert_eq!(slots.len(), usize::from(width) * usize::from(height));

    let inventory = CraftingInventory::new(width, height);
    for (slot, stack) in slots.iter().enumerate() {
        inventory.set_stack(slot, stack_from_json(stack));
    }
    match match_crafting_recipe(&inventory, None) {
        Some(result) => serde_json::to_string(&stack_to_json(&result.to_item_stack())).unwrap(),
        None => "none".to_owned(),
    }
}

pub fn run(corpus: &str, out: &mut impl Write) {
    for line in corpus.lines().filter(|line| !line.trim().is_empty()) {
        let result = case(line);
        writeln!(out, "{result}").unwrap();
    }
}
