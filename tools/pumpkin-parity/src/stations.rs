//! Crafting-station menu probes: anvil, grindstone, stonecutter, smithing (see tools/parity/harnesses/anvil.py etc.).
use crate::crafting::{stack_from_json, stack_to_json};
use pumpkin_data::data_component_impl::{EnchantmentsImpl, StoredEnchantmentsImpl};
use pumpkin_data::item_stack::ItemStack;
use pumpkin_inventory::anvil::anvil_screen_handler::AnvilScreenHandler;
use pumpkin_inventory::entity_equipment::EntityEquipment;
use pumpkin_inventory::inventory::{Inventory, SimpleInventory};
use pumpkin_inventory::player::player_inventory::PlayerInventory;
use pumpkin_inventory::screen_handler::ScreenHandler;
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
    o.insert(
        "id".into(),
        json!(format!("minecraft:{}", s.item.registry_key)),
    );
    o.insert("n".into(), json!(s.item_count));
    o.insert("dmg".into(), json!(s.get_damage()));
    o.insert("rc".into(), json!(s.get_repair_cost()));
    o.insert(
        "ench".into(),
        levels(
            s.get_data_component::<EnchantmentsImpl>()
                .map(|e| e.enchantment.to_vec()),
        ),
    );
    o.insert(
        "stored".into(),
        levels(
            s.get_data_component::<StoredEnchantmentsImpl>()
                .map(|e| e.enchantment.to_vec()),
        ),
    );
    if let Some(t) = s.get_data_component::<pumpkin_data::data_component_impl::TrimImpl>() {
        let ns = |tag: &pumpkin_nbt::tag::NbtTag| {
            let v = match tag {
                pumpkin_nbt::tag::NbtTag::String(v) => v.to_string(),
                _ => String::new(),
            };
            if v.contains(':') {
                v
            } else {
                format!("minecraft:{v}")
            }
        };
        o.insert(
            "trim".into(),
            json!({"material": ns(&t.material), "pattern": ns(&t.pattern)}),
        );
    }
    if let Some(b) = s.get_data_component::<pumpkin_data::data_component_impl::BannerPatternsImpl>()
        && !b.layers.is_empty()
    {
        const COLORS: [&str; 16] = [
            "white",
            "orange",
            "magenta",
            "light_blue",
            "yellow",
            "lime",
            "pink",
            "gray",
            "light_gray",
            "cyan",
            "purple",
            "blue",
            "brown",
            "green",
            "red",
            "black",
        ];
        o.insert(
            "banner".into(),
            Value::Array(
                b.layers
                    .iter()
                    .map(|l| {
                        let p = if l.pattern.contains(':') {
                            l.pattern.clone()
                        } else {
                            format!("minecraft:{}", l.pattern)
                        };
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

struct AnvilPlayer {
    creative: bool,
    level: std::sync::atomic::AtomicI32,
    inventory: Arc<PlayerInventory>,
    dropped: Mutex<Vec<ItemStack>>,
}

impl pumpkin_inventory::screen_handler::InventoryPlayer for AnvilPlayer {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn drop_item(&self, item: ItemStack, _retain_ownership: bool) {
        if !item.is_empty() {
            self.dropped.lock().unwrap().push(item);
        }
    }
    fn is_creative(&self) -> bool {
        self.creative
    }
    fn has_infinite_materials(&self) -> bool {
        self.creative
    }
    fn experience_level(&self) -> i32 {
        self.level.load(Ordering::Relaxed)
    }
    fn add_experience_levels(&self, levels: i32) {
        // Player.giveExperienceLevels: the level never goes below 0
        let v = (self.level.load(Ordering::Relaxed) + levels).max(0);
        self.level.store(v, Ordering::Relaxed);
    }
    fn enchantment_seed(&self) -> i32 {
        0
    }
    fn set_enchantment_seed(&self, _seed: i32) {}
    fn get_inventory(&self) -> Arc<PlayerInventory> {
        self.inventory.clone()
    }
    fn enqueue_inventory_packet(
        &self,
        _p: &pumpkin_protocol::java::client::play::CSetContainerContent,
        _w: Option<pumpkin_data::screen::WindowType>,
    ) {
    }
    fn enqueue_slot_packet(
        &self,
        _p: &pumpkin_protocol::java::client::play::CSetContainerSlot,
        _w: Option<pumpkin_data::screen::WindowType>,
        _t: usize,
    ) {
    }
    fn enqueue_cursor_packet(&self, _p: &pumpkin_protocol::java::client::play::CSetCursorItem) {}
    fn enqueue_property_packet(
        &self,
        _p: &pumpkin_protocol::java::client::play::CSetContainerProperty,
        _w: Option<pumpkin_data::screen::WindowType>,
    ) {
    }
    fn enqueue_slot_set_packet(
        &self,
        _p: &pumpkin_protocol::java::client::play::CSetPlayerInventory,
    ) {
    }
    fn enqueue_set_held_item_packet(
        &self,
        _p: &pumpkin_protocol::java::client::play::CSetSelectedSlot,
    ) {
    }
    fn enqueue_equipment_change(
        &self,
        _slot: &pumpkin_data::data_component_impl::EquipmentSlot,
        _stack: &ItemStack,
    ) {
    }
    fn award_experience(&self, _amount: i32) {}
    fn increment_stat(&self, _c: pumpkin_data::statistic::StatisticCategory, _id: i32, _a: i32) {}
    fn play_block_sound(&self, _s: pumpkin_data::sound::Sound, _p: f32) {}
}

fn anvil_snap(handler: &AnvilScreenHandler, p: &AnvilPlayer) -> Value {
    let m: serde_json::Map<String, Value> = handler
        .get_behaviour()
        .slots
        .iter()
        .enumerate()
        .filter(|(_, s)| !s.get_cloned_stack().is_empty())
        .map(|(n, s)| (n.to_string(), view(&s.get_cloned_stack())))
        .collect();
    let i: serde_json::Map<String, Value> = (0..=40usize)
        .filter(|n| !p.inventory.get_stack(*n).is_empty())
        .map(|n| (n.to_string(), view(&p.inventory.get_stack(n))))
        .collect();
    let mut r = json!({
        "m": m,
        "i": i,
        "c": view(&handler.get_behaviour().cursor_stack.lock().unwrap()),
        "d": p.dropped.lock().unwrap().iter().map(view).collect::<Vec<_>>(),
        "lvl": p.level.load(Ordering::Relaxed),
        "cost": handler.get_cost(),
        "rep": handler.repair_item_count_cost.load(Ordering::Relaxed),
        "ren": handler.only_renaming.load(Ordering::Relaxed),
    });
    // repair_item_count_cost is only meaningful while a result exists (see AnvilOracle.snap)
    if handler.get_behaviour().slots[2]
        .get_cloned_stack()
        .is_empty()
    {
        r.as_object_mut().unwrap().remove("rep");
    }
    r
}

fn anvil_take(c: &Value) -> Value {
    let inv = Arc::new(PlayerInventory::new(
        Arc::new(Mutex::new(EntityEquipment::new())),
        Arc::new(pumpkin_inventory::build_equipment_slots()),
    ));
    let p = AnvilPlayer {
        creative: c["creative"].as_bool().unwrap(),
        level: std::sync::atomic::AtomicI32::new(c["level"].as_i64().unwrap() as i32),
        inventory: inv.clone(),
        dropped: Mutex::new(Vec::new()),
    };
    let anvil_inv = Arc::new(SimpleInventory::new(3));
    let mut handler = AnvilScreenHandler::new(1, &inv, anvil_inv.clone());
    for (k, v) in c["inv"].as_object().unwrap() {
        inv.set_stack(k.parse().unwrap(), stack_from_json(v));
    }
    anvil_inv.set_stack(0, stack_from_json(&c["in"]));
    anvil_inv.set_stack(1, stack_from_json(&c["add"]));
    handler.create_result(p.creative);
    let mut out = vec![anvil_snap(&handler, &p)];
    for k in c["ops"].as_array().unwrap() {
        let mut step = serde_json::Map::new();
        match k[0].as_str().unwrap() {
            "name" => {
                let r = handler.set_item_name(k[1].as_str().unwrap(), p.creative);
                step.insert("set".into(), json!(r));
            }
            "put" => {
                handler.get_behaviour().slots[k[1].as_u64().unwrap() as usize]
                    .set_stack(stack_from_json(&k[2]));
                handler.create_result(p.creative);
            }
            "carry" => {
                *handler.get_behaviour().cursor_stack.lock().unwrap() = stack_from_json(&k[1]);
            }
            "close" => handler.on_closed(&p),
            _ => {
                let t = match k[3].as_str().unwrap() {
                    "PICKUP" => pumpkin_protocol::java::server::play::SlotActionType::Pickup,
                    "QUICK_MOVE" => pumpkin_protocol::java::server::play::SlotActionType::QuickMove,
                    "SWAP" => pumpkin_protocol::java::server::play::SlotActionType::Swap,
                    "THROW" => pumpkin_protocol::java::server::play::SlotActionType::Throw,
                    "PICKUP_ALL" => pumpkin_protocol::java::server::play::SlotActionType::PickupAll,
                    "CLONE" => pumpkin_protocol::java::server::play::SlotActionType::Clone,
                    other => panic!("click type {other}"),
                };
                handler.on_slot_click(
                    k[1].as_i64().unwrap() as i32,
                    k[2].as_i64().unwrap() as i32,
                    t,
                    &p,
                );
            }
        }
        let mut sn = anvil_snap(&handler, &p);
        if k[0].as_str() == Some("close") {
            // a closed menu is discarded: only the player-visible state is compared
            for key in ["m", "cost", "rep", "ren"] {
                sn.as_object_mut().unwrap().remove(key);
            }
        }
        step.insert("s".into(), sn);
        out.push(Value::Object(step));
    }
    Value::Array(out)
}

pub fn anvil(corpus: &str, out: &mut impl Write) {
    std::panic::set_hook(Box::new(|_| {}));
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
        if c.get("ops").is_some() {
            let cc = c.clone();
            match std::panic::catch_unwind(move || anvil_take(&cc)) {
                Ok(v) => writeln!(out, "{v}").unwrap(),
                Err(_) => writeln!(out, "{{\"panic\":true}}").unwrap(),
            }
            continue;
        }
        if c.get("perm").is_some() {
            // every iteration order of the addition's enchantments (vanilla's Holder-map order is identity-hash
            // dependent): the set of distinct outcomes must equal the oracle's.
            let base = stack_from_json(&c["add"]);
            let n = anvil_enchantments(&base).len();
            let mut outcomes = std::collections::BTreeSet::new();
            let mut idx: Vec<usize> = (0..n).collect();
            anvil_permute(&mut idx, 0, &mut |perm| {
                let mut add = base.clone();
                anvil_reorder(&mut add, perm);
                outcomes.insert(anvil_single(&inv, &c, add).to_string());
            });
            let arr: Vec<Value> = outcomes
                .iter()
                .map(|s| serde_json::from_str(s).unwrap())
                .collect();
            writeln!(out, "{}", Value::Array(arr)).unwrap();
            continue;
        }
        let r = anvil_single(&inv, &c, stack_from_json(&c["add"]));
        writeln!(out, "{r}").unwrap();
    }
}

fn anvil_enchantments(stack: &ItemStack) -> Vec<(&'static pumpkin_data::Enchantment, i32)> {
    pumpkin_inventory::anvil::anvil_screen_handler::get_enchantments_for_crafting(stack)
}

fn anvil_reorder(stack: &mut ItemStack, perm: &[usize]) {
    let cur = anvil_enchantments(stack);
    let ordered: Vec<_> = perm.iter().map(|i| cur[*i]).collect();
    pumpkin_inventory::anvil::anvil_screen_handler::set_enchantments(stack, ordered);
}

fn anvil_permute(a: &mut Vec<usize>, k: usize, f: &mut impl FnMut(&[usize])) {
    if k == a.len() {
        f(a);
        return;
    }
    for i in k..a.len() {
        a.swap(k, i);
        anvil_permute(a, k + 1, f);
        a.swap(k, i);
    }
}

fn anvil_single(inv: &Arc<PlayerInventory>, c: &Value, add: ItemStack) -> Value {
    let anvil_inv = Arc::new(SimpleInventory::new(3));
    let mut handler = AnvilScreenHandler::new(1, inv, anvil_inv.clone());
    anvil_inv.set_stack(0, stack_from_json(&c["in"]));
    anvil_inv.set_stack(1, add);
    if let Some(n) = c["name"].as_str() {
        handler.item_name = Some(n.to_owned());
    }
    handler.create_result(c["creative"].as_bool().unwrap());
    json!({
        "r": view(&anvil_inv.get_stack(2)),
        "cost": handler.get_cost(),
        "rep": handler.repair_item_count_cost.load(Ordering::Relaxed),
        "ren": handler.only_renaming.load(Ordering::Relaxed),
    })
}

pub fn grindstone(corpus: &str, out: &mut impl Write) {
    use pumpkin_inventory::grindstone_screen_handler::GrindstoneScreenHandler as G;
    for line in corpus.lines().filter(|l| !l.trim().is_empty()) {
        let c: Value = serde_json::from_str(line).unwrap();
        let a = stack_from_json(&c["a"]);
        let b = stack_from_json(&c["b"]);
        let res = G::compute_result(&a, &b);
        let xp = G::get_experience_from_item(&a) + G::get_experience_from_item(&b);
        // the orb amount is ceil(xp/2)+nextInt(ceil(xp/2)) on the world stream; compared bit-exactly through the
        // `grindstone_menu` harness (seeded LegacyRandomSource on both sides), here only the range is checked
        let half = (xp + 1) / 2;
        let mut rng = pumpkin_util::random::legacy_rand::LegacyRand::from_seed(7);
        for _ in 0..16 {
            use pumpkin_util::random::RandomImpl;
            let v = G::experience_amount_from_sum(xp, |b| rng.next_bounded_i32(b));
            let ok = if xp > 0 {
                v >= half && v < 2 * half
            } else {
                v == 0
            };
            assert!(ok, "experience out of range for {line}");
        }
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
        let item = pumpkin_data::item::Item::from_registry_key(
            line.strip_prefix("minecraft:").unwrap_or(line),
        )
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
        handler
            .input_inventory
            .set_stack(0, stack_from_json(&c["t"]));
        handler
            .input_inventory
            .set_stack(1, stack_from_json(&c["b"]));
        handler
            .input_inventory
            .set_stack(2, stack_from_json(&c["a"]));
        handler.update_output();
        writeln!(out, "{}", view(&handler.output_inventory.get_stack(0))).unwrap();
    }
}

#[allow(dead_code)]
fn _keep(_: &ItemStack) -> Value {
    stack_to_json(ItemStack::EMPTY)
}
