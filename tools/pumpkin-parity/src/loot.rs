use pumpkin_core::world::loot::{LootContextParameters, generate_loot_from_handle, get_loot_table};
use pumpkin_data::{Block, item::Item, item_stack::ItemStack};
use pumpkin_nbt::{compound::NbtCompound, tag::NbtTag};
use pumpkin_util::math::vector3::Vector3;
use std::io::Write;

fn json(tag: &NbtTag, out: &mut String) {
    match tag {
        NbtTag::Byte(v) => out.push_str(&v.to_string()),
        NbtTag::Short(v) => out.push_str(&v.to_string()),
        NbtTag::Int(v) => out.push_str(&v.to_string()),
        NbtTag::Long(v) => out.push_str(&v.to_string()),
        NbtTag::Float(v) => out.push_str(&format!("{v:?}")),
        NbtTag::Double(v) => out.push_str(&format!("{v:?}")),
        NbtTag::String(s) => out.push_str(&format!("{:?}", s.as_ref())),
        NbtTag::List(l) => {
            out.push('[');
            for (i, t) in l.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                json(t, out);
            }
            out.push(']');
        }
        NbtTag::Compound(c) => compound(c, out),
        NbtTag::IntArray(a) => out.push_str(&format!("{a:?}")),
        NbtTag::LongArray(a) => out.push_str(&format!("{a:?}")),
        NbtTag::ByteArray(a) => out.push_str(&format!("{a:?}")),
        NbtTag::End => out.push_str("null"),
    }
}

fn compound(c: &NbtCompound, out: &mut String) {
    let mut keys: Vec<_> = c.child_tags.keys().collect();
    keys.sort();
    out.push('{');
    for (i, k) in keys.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&format!("{:?}:", k.as_ref()));
        json(&c.child_tags[*k], out);
    }
    out.push('}');
}

/// Corpus lines "<table> <seed> <ctx>" like LootOracle. Prints "<line>|<json array of stacks>".
pub fn run(corpus: &str, out: &mut impl Write) {
    for line in corpus.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let p: Vec<&str> = line.split(' ').collect();
        let seed: i64 = p[1].parse().unwrap();
        let c: Vec<&str> = p[2].split(':').collect();
        let mut params = LootContextParameters {
            position: Some(Vector3::new(10.5, 64.0, -3.5)),
            ..Default::default()
        };
        if c[0] == "fill" {
            use pumpkin_inventory::inventory::{Inventory, SimpleInventory};
            let size: usize = c[1].parse().unwrap();
            let Some(handle) = get_loot_table(p[0]) else {
                writeln!(out, "{line}|ERR no table").unwrap();
                continue;
            };
            let inv: std::sync::Arc<dyn Inventory> = std::sync::Arc::new(SimpleInventory::new(size));
            let mut i = 2;
            while i + 1 < c.len() {
                inv.set_stack(c[i].parse().unwrap(), ItemStack::new(1, Item::from_registry_key(c[i + 1]).expect("item")));
                i += 2;
            }
            pumpkin_core::world::loot::fill_chest_inventory_handle(&inv, &handle, seed, &params);
            let mut s = String::from("[");
            for slot in 0..size {
                let st = inv.get_stack(slot);
                if st.is_empty() {
                    continue;
                }
                let mut comp = NbtCompound::new();
                st.write_item_stack(&mut comp);
                s.push_str(&format!("[{slot},"));
                compound(&comp, &mut s);
                s.push_str("],");
            }
            s.push(']');
            writeln!(out, "{line}|{s}").unwrap();
            continue;
        }
        if c[0] == "block" {
            let block = Block::from_name(c[1]).expect("block");
            params.block_state = Some(block.default_state);
            params.tool = Some(match c.get(2) {
                Some(t) => ItemStack::new(1, Item::from_registry_key(t).expect("tool")),
                None => ItemStack::EMPTY.clone(),
            });
        }
        let inline_table;
        let inline_handle;
        let handle = if let Some(mode) = p.get(3) {
            use pumpkin_data::data_component::DataComponent;
            use pumpkin_data::data_component_impl::{CustomNameImpl, DataComponentImpl, DamageImpl};
            params.block_entity_components = Some(std::sync::Arc::new(vec![
                (DataComponent::CustomName, CustomNameImpl { name: pumpkin_util::text::TextComponent::text("Loot source") }.to_dyn()),
                (DataComponent::Damage, DamageImpl { damage: 7 }.to_dyn()),
            ]));
            let mut function = serde_json::json!({"type": "minecraft:copy_components", "source": "block_entity"});
            match *mode {
                "all" => {},
                "empty" => function["include"] = serde_json::json!([]),
                "name" => function["include"] = serde_json::json!(["minecraft:custom_name"]),
                "exclude_name" => function["exclude"] = serde_json::json!(["minecraft:custom_name"]),
                "both" => {
                    function["include"] = serde_json::json!(["minecraft:custom_name", "minecraft:damage"]);
                    function["exclude"] = serde_json::json!(["minecraft:custom_name"]);
                },
                _ => panic!("unknown copy_components mode"),
            }
            let table = serde_json::json!({"type":"minecraft:block","pools":[{"rolls":1,"entries":[{
                "type":"minecraft:item","name":"minecraft:chest","modifier":function
            }]}]});
            inline_table = pumpkin_core::data::datapack::loot_table_loader::parse_loot_table(&table.to_string()).expect("inline loot table");
            inline_handle = pumpkin_core::world::loot::LootTableHandle::from(std::sync::Arc::new(inline_table));
            Some(inline_handle)
        } else { get_loot_table(p[0]) };
        let Some(handle) = handle else {
            writeln!(out, "{line}|ERR no table").unwrap();
            continue;
        };
        let stacks = generate_loot_from_handle(&handle, seed, &params);
        let mut s = String::from("[");
        for st in &stacks {
            let mut comp = NbtCompound::new();
            st.write_item_stack(&mut comp);
            compound(&comp, &mut s);
            s.push(',');
        }
        s.push(']');
        writeln!(out, "{line}|{s}").unwrap();
    }
}
