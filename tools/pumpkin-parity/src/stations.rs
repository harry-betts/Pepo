//! Crafting-station menu probes: anvil, grindstone, stonecutter, smithing (see tools/parity/harnesses/anvil.py etc.).
use crate::crafting::{stack_from_json, stack_to_json};
use pumpkin_data::data_component_impl::{EnchantmentsImpl, StoredEnchantmentsImpl};
use pumpkin_data::item_stack::ItemStack;
use pumpkin_inventory::anvil::anvil_screen_handler::AnvilScreenHandler;
use pumpkin_inventory::entity_equipment::EntityEquipment;
use pumpkin_inventory::inventory::{Inventory, SimpleInventory};
use pumpkin_inventory::player::player_inventory::PlayerInventory;
use serde_json::{Value, json};
use std::io::Write;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

fn levels(list: Option<Vec<(&'static pumpkin_data::Enchantment, i32)>>) -> Value {
    let mut v: Vec<(String, i32)> = list
        .unwrap_or_default()
        .into_iter()
        .map(|(e, l)| (format!("minecraft:{}", e.registry_key), l))
        .collect();
    v.sort();
    Value::Array(v.into_iter().map(|(k, l)| json!([k, l])).collect())
}

/// Semantic view of a stack, identical in shape to StationFixtures.view on the Java side.
pub(crate) fn view(s: &ItemStack) -> Value {
    if s.is_empty() {
        return Value::Null;
    }
    let mut o = serde_json::Map::new();
    o.insert("id".into(), json!(format!("minecraft:{}", s.item.registry_key)));
    o.insert("n".into(), json!(s.item_count));
    o.insert("dmg".into(), json!(s.get_damage()));
    o.insert("rc".into(), json!(s.get_repair_cost()));
    o.insert(
        "ench".into(),
        levels(s.get_data_component::<EnchantmentsImpl>().map(|e| e.enchantment.to_vec())),
    );
    o.insert(
        "stored".into(),
        levels(s.get_data_component::<StoredEnchantmentsImpl>().map(|e| e.enchantment.to_vec())),
    );
    if let Some(t) = s.get_data_component::<pumpkin_data::data_component_impl::TrimImpl>() {
        let ns = |tag: &pumpkin_nbt::tag::NbtTag| {
            let v = match tag {
                pumpkin_nbt::tag::NbtTag::String(v) => v.to_string(),
                _ => String::new(),
            };
            if v.contains(':') { v } else { format!("minecraft:{v}") }
        };
        o.insert("trim".into(), json!({"material": ns(&t.material), "pattern": ns(&t.pattern)}));
    }
    if let Some(b) = s.get_data_component::<pumpkin_data::data_component_impl::BannerPatternsImpl>()
        && !b.layers.is_empty()
    {
        const COLORS: [&str; 16] = [
            "white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray",
            "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black",
        ];
        o.insert(
            "banner".into(),
            Value::Array(
                b.layers
                    .iter()
                    .map(|l| {
                        let p = if l.pattern.contains(':') { l.pattern.clone() } else { format!("minecraft:{}", l.pattern) };
                        json!([p, COLORS[l.color.id() as usize]])
                    })
                    .collect(),
            ),
        );
    }
    if s.has_custom_name() {
        o.insert("name".into(), json!(s.get_hover_name()));
    }
    Value::Object(o)
}

pub fn anvil(corpus: &str, out: &mut impl Write) {
    let inv = Arc::new(PlayerInventory::new(
        Arc::new(Mutex::new(EntityEquipment::new())),
        Arc::new(rustc_hash::FxHashMap::default()),
    ));
    for line in corpus.lines().filter(|l| !l.trim().is_empty()) {
        let c: Value = serde_json::from_str(line).unwrap();
        if c.get("list").is_some() {
            writeln!(out, "{{}}").unwrap();
            continue;
        }
        let anvil_inv = Arc::new(SimpleInventory::new(3));
        let mut handler = AnvilScreenHandler::new(1, &inv, anvil_inv.clone());
        anvil_inv.set_stack(0, stack_from_json(&c["in"]));
        anvil_inv.set_stack(1, stack_from_json(&c["add"]));
        if let Some(n) = c["name"].as_str() {
            handler.item_name = Some(n.to_owned());
        }
        handler.create_result(c["creative"].as_bool().unwrap());
        let r = json!({
            "r": view(&anvil_inv.get_stack(2)),
            "cost": handler.get_cost(),
            "rep": handler.repair_item_count_cost.load(Ordering::Relaxed),
            "ren": handler.only_renaming.load(Ordering::Relaxed),
        });
        writeln!(out, "{r}").unwrap();
    }
}

pub fn grindstone(corpus: &str, out: &mut impl Write) {
    use pumpkin_inventory::grindstone_screen_handler::GrindstoneScreenHandler as G;
    for line in corpus.lines().filter(|l| !l.trim().is_empty()) {
        let c: Value = serde_json::from_str(line).unwrap();
        let a = stack_from_json(&c["a"]);
        let b = stack_from_json(&c["b"]);
        let res = G::compute_result(&a, &b);
        let xp = G::get_experience_from_item(&a) + G::get_experience_from_item(&b);
        // the orb amount is random in [ceil(xp/2), 2*ceil(xp/2)-1]; check many draws stay in range
        let half = (xp + 1) / 2;
        let mut in_range = true;
        for _ in 0..16 {
            let v = G::calculate_experience_amount(&a, &b);
            let ok = if xp > 0 { v >= half && v <= 2 * half - 1 } else { v == 0 };
            in_range &= ok;
        }
        assert!(in_range, "experience out of range for {line}");
        let r = json!({"r": view(&res), "xp": xp});
        writeln!(out, "{r}").unwrap();
    }
}

fn station_player_inventory() -> Arc<PlayerInventory> {
    Arc::new(PlayerInventory::new(
        Arc::new(Mutex::new(EntityEquipment::new())),
        Arc::new(rustc_hash::FxHashMap::default()),
    ))
}

pub fn stonecutter(corpus: &str, out: &mut impl Write) {
    use pumpkin_inventory::stonecutter_screen_handler::StonecutterScreenHandler as S;
    let inv = station_player_inventory();
    let handler = S::new(1, &inv, None);
    for line in corpus.lines().filter(|l| !l.trim().is_empty()) {
        if line == "list" {
            writeln!(out, "[]").unwrap();
            continue;
        }
        let item = pumpkin_data::item::Item::from_registry_key(line.strip_prefix("minecraft:").unwrap_or(line))
            .unwrap_or_else(|| panic!("unknown item {line}"));
        let stack = ItemStack::new(1, item);
        let offered: Vec<String> = handler
            .get_available_recipes(&stack)
            .into_iter()
            .map(|r| format!("{}*{}", r.result_id, r.count))
            .collect();
        writeln!(out, "{}", serde_json::to_string(&offered).unwrap()).unwrap();
    }
}

pub fn smithing(corpus: &str, out: &mut impl Write) {
    use pumpkin_inventory::smithing_table_screen_handler::SmithingTableScreenHandler as S;
    let inv = station_player_inventory();
    for line in corpus.lines().filter(|l| !l.trim().is_empty()) {
        if line == "list" {
            writeln!(out, "{{}}").unwrap();
            continue;
        }
        let c: Value = serde_json::from_str(line).unwrap();
        let handler = S::new(1, &inv, None);
        handler.input_inventory.set_stack(0, stack_from_json(&c["t"]));
        handler.input_inventory.set_stack(1, stack_from_json(&c["b"]));
        handler.input_inventory.set_stack(2, stack_from_json(&c["a"]));
        handler.update_output();
        writeln!(out, "{}", view(&handler.output_inventory.get_stack(0))).unwrap();
    }
}

#[allow(dead_code)]
fn _keep(_: &ItemStack) -> Value {
    stack_to_json(&ItemStack::EMPTY)
}
