use pumpkin_data::data_component::DataComponent;
use pumpkin_data::data_component_impl::{ContainerImpl, DataComponentImpl};
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_nbt::tag::NbtTag;
use serde_json::{Map, Number, Value, json};
use std::io::Write;

fn json_to_nbt(value: &Value) -> NbtTag {
    match value {
        Value::Null => NbtTag::End,
        Value::Bool(value) => NbtTag::Byte(i8::from(*value)),
        Value::Number(value) => {
            if let Some(value) = value.as_i64() {
                i32::try_from(value).map_or(NbtTag::Long(value), NbtTag::Int)
            } else if let Some(value) = value.as_u64() {
                i64::try_from(value).map_or(NbtTag::Long(i64::MAX), NbtTag::Long)
            } else {
                NbtTag::Double(value.as_f64().unwrap_or_default())
            }
        }
        Value::String(value) => NbtTag::String(value.as_str().into()),
        Value::Array(values) => NbtTag::List(values.iter().map(json_to_nbt).collect()),
        Value::Object(values) => {
            let mut compound = NbtCompound::new();
            for (key, value) in values {
                if key == "item" {
                    compound.put(key, stack_json_to_nbt(value));
                } else {
                    compound.put(key, json_to_nbt(value));
                }
            }
            NbtTag::Compound(compound)
        }
    }
}

#[expect(
    clippy::if_same_then_else,
    reason = "the branches follow vanilla's cases"
)]
fn stack_json_to_nbt(value: &Value) -> NbtTag {
    if let Value::String(id) = value {
        let mut compound = NbtCompound::new();
        compound.put_string("id", id.clone());
        compound.put_int("count", 1);
        return NbtTag::Compound(compound);
    }
    let Some(fields) = value.as_object() else {
        return json_to_nbt(value);
    };
    let mut compound = NbtCompound::new();
    for (key, value) in fields {
        if key == "components" {
            let Some(components) = value.as_object() else {
                compound.put(key, json_to_nbt(value));
                continue;
            };
            let mut tags = NbtCompound::new();
            for (name, component_value) in components {
                let tag_name = DataComponent::try_from_name(name)
                    .map_or_else(|| name.as_str(), |component| component.to_name());
                tags.put(tag_name, json_to_nbt(component_value));
            }
            compound.put_compound(key, tags);
        } else if key == "count" {
            compound.put(key, json_to_nbt(value));
        } else {
            compound.put(key, json_to_nbt(value));
        }
    }
    if !fields.contains_key("count") {
        // ItemStackTemplate.CODEC defaults the omitted count to one.
        compound.put_int("count", 1);
    }
    NbtTag::Compound(compound)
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
        NbtTag::Compound(compound) => {
            let mut out = Map::new();
            for (key, value) in &compound.child_tags {
                let value = if key.as_ref() == "item" {
                    stack_nbt_to_json(value)
                } else {
                    nbt_to_json(value)
                };
                out.insert(key.to_string(), value);
            }
            Value::Object(out)
        }
        NbtTag::IntArray(values) => json!(values),
        NbtTag::LongArray(values) => json!(values),
    }
}

fn text_component_nbt_to_json(tag: &NbtTag) -> Value {
    match tag {
        NbtTag::Compound(compound) => {
            let mut out = Map::new();
            for (key, value) in &compound.child_tags {
                let value = if matches!(
                    key.as_ref(),
                    "bold" | "italic" | "underlined" | "strikethrough" | "obfuscated"
                ) {
                    match value {
                        NbtTag::Byte(0) => Value::Bool(false),
                        NbtTag::Byte(1) => Value::Bool(true),
                        _ => text_component_nbt_to_json(value),
                    }
                } else {
                    text_component_nbt_to_json(value)
                };
                out.insert(key.to_string(), value);
            }
            Value::Object(out)
        }
        NbtTag::List(values) => {
            Value::Array(values.iter().map(text_component_nbt_to_json).collect())
        }
        _ => nbt_to_json(tag),
    }
}

fn stack_nbt_to_json(tag: &NbtTag) -> Value {
    let NbtTag::Compound(stack) = tag else {
        return nbt_to_json(tag);
    };
    let mut out = Map::new();
    for (key, value) in &stack.child_tags {
        let name = if key.as_ref() == "components" {
            if let NbtTag::Compound(components) = value {
                let mut encoded = Map::new();
                for (name, data) in &components.child_tags {
                    let component_name = DataComponent::try_from_name(name).map_or_else(
                        || name.to_string(),
                        |component| component.to_name().to_owned(),
                    );
                    let encoded_data = if matches!(
                        component_name.as_str(),
                        "minecraft:custom_name" | "minecraft:item_name" | "minecraft:lore"
                    ) {
                        text_component_nbt_to_json(data)
                    } else {
                        nbt_to_json(data)
                    };
                    encoded.insert(component_name, encoded_data);
                }
                out.insert(key.to_string(), Value::Object(encoded));
                continue;
            }
            key.to_string()
        } else {
            key.to_string()
        };
        out.insert(name, nbt_to_json(value));
    }
    Value::Object(out)
}

fn case(line: &str) -> String {
    let input: Value = serde_json::from_str(line).unwrap();
    let component = ContainerImpl::read_data(&json_to_nbt(&input));
    let Some(component) = component else {
        return "ERR".to_owned();
    };
    let encoded = nbt_to_json(&component.write_data());
    format!("OK {}", serde_json::to_string(&encoded).unwrap())
}

pub fn run(corpus: &str, out: &mut impl Write) {
    for (index, line) in corpus
        .lines()
        .filter(|line| !line.trim().is_empty())
        .enumerate()
    {
        let result = std::panic::catch_unwind(|| case(line)).unwrap_or_else(|_| "ERR".to_string());
        writeln!(out, "{result}").unwrap_or_else(|_| panic!("failed writing case {index}"));
    }
}
