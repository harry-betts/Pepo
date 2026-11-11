//! JSON component patches (`set_components` loot function) -> typed data components, through the item stack NBT
//! reader so every component keeps its own parser.

use pumpkin_data::item_stack::ItemStack;
use pumpkin_nbt::{compound::NbtCompound, tag::NbtTag};
use serde_json::{Map, Value};

use super::generation::Stack;

fn to_nbt(v: &Value) -> NbtTag {
    match v {
        Value::Null => NbtTag::End,
        Value::Bool(b) => NbtTag::Byte(i8::from(*b)),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                i32::try_from(i).map_or(NbtTag::Long(i), NbtTag::Int)
            } else {
                NbtTag::Double(n.as_f64().unwrap_or(0.0))
            }
        }
        Value::String(s) => NbtTag::String(s.as_str().into()),
        Value::Array(a) => NbtTag::List(a.iter().map(to_nbt).collect()),
        Value::Object(m) => {
            let mut c = NbtCompound::new();
            for (k, v) in m {
                c.put(k, to_nbt(v));
            }
            NbtTag::Compound(c)
        }
    }
}

pub(super) fn apply_json_components(stack: &mut Stack, components: &Map<String, Value>) {
    let mut comps = NbtCompound::new();
    for (k, v) in components {
        comps.put(k, to_nbt(v));
    }
    let mut root = NbtCompound::new();
    root.put_string("id", format!("minecraft:{}", stack.item.registry_key));
    root.put_int("count", 1);
    root.put_compound("components", comps);
    let Some(parsed) = ItemStack::read_item_stack(&root) else {
        tracing::warn!("set_components: could not parse {components:?}");
        return;
    };
    for (id, value) in parsed.patch {
        stack.patch.retain(|(c, _)| *c != id);
        stack.patch.push((id, value));
    }
}
