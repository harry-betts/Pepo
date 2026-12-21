//! Trade set listings probe (see tools/parity/oracle/TradeSetOracle.java and harnesses/trade_sets.py): the candidate trades and the
//! number of trades picked per profession level / wandering trader set, as Pumpkin's generated tables hold them.
use pumpkin_data::villager::{VillagerProfession, VillagerTrade, VillagerTradeModifier};
use serde_json::{Value, json};
use std::io::Write;

fn item_id(i: &pumpkin_data::item::Item) -> String {
    if i.registry_key.starts_with("minecraft:") {
        i.registry_key.to_owned()
    } else {
        format!("minecraft:{}", i.registry_key)
    }
}

fn modifier(m: &VillagerTradeModifier) -> String {
    match m {
        VillagerTradeModifier::None => String::new(),
        VillagerTradeModifier::EnchantRandomly => "enchant_randomly".into(),
        VillagerTradeModifier::EnchantWithLevels { min, max } => format!("levels:{min}:{max}"),
        VillagerTradeModifier::ExplorationMap { destination } => format!("map:{destination}"),
        VillagerTradeModifier::RandomDyes => "random_dyes".into(),
        VillagerTradeModifier::RandomPotion => "random_potion".into(),
        VillagerTradeModifier::SuspiciousStew(effects) => {
            let mut s = String::from("stew");
            for (id, dur) in *effects {
                s.push_str(&format!(":{id}={dur}"));
            }
            s
        }
        VillagerTradeModifier::Potion(p) => format!("potion:{p}"),
    }
}

/// Exact component constraint of the cost stack the villager asks for (vanilla `wants.components`), in the data-pack JSON form.
fn wants_components(t: &VillagerTrade) -> String {
    use pumpkin_data::data_component_impl::PotionContentsImpl;
    let stack =
        pumpkin_core::entity::passive::villager::trade_cost_stack(t.wants.item, t.wants.count);
    match stack.get_data_component::<PotionContentsImpl>() {
        Some(p) => {
            let name = p
                .potion_id
                .and_then(|id| pumpkin_data::potion::Potion::from_id(id as u8))
                .map_or("?", |p| p.name);
            format!("{{\"minecraft:potion_contents\":{{\"potion\":\"minecraft:{name}\"}}}}")
        }
        None => String::new(),
    }
}

fn trade(t: &VillagerTrade) -> Value {
    let (bid, bcount) = t
        .wants_b
        .as_ref()
        .map_or((String::new(), 0), |b| (item_id(b.item), b.count));
    let mut types: Vec<&str> = t.allowed_types.iter().map(|v| v.to_name()).collect();
    types.sort_unstable();
    json!([
        item_id(t.wants.item),
        t.wants.count,
        wants_components(t),
        bid,
        bcount,
        item_id(t.gives.item),
        t.gives.count,
        t.max_uses,
        t.xp,
        format!("0x{:x}", t.price_multiplier.to_bits()),
        modifier(&t.modifier),
        types.join(",")
    ])
}

fn one(id: &str) -> Value {
    let (prof, set) = id.split_once('/').unwrap();
    let (amount, trades): (i32, &[VillagerTrade]) = if prof == "wandering_trader" {
        match set {
            "buying" => (
                pumpkin_core::entity::passive::wandering_trader::BUYING_TRADES as i32,
                pumpkin_data::villager::TRADES_WANDERING_TRADER_BUYING,
            ),
            "common" => (
                pumpkin_core::entity::passive::wandering_trader::COMMON_TRADES as i32,
                pumpkin_data::villager::TRADES_WANDERING_TRADER_COMMON,
            ),
            _ => (
                pumpkin_core::entity::passive::wandering_trader::UNCOMMON_TRADES as i32,
                pumpkin_data::villager::TRADES_WANDERING_TRADER_UNCOMMON,
            ),
        }
    } else {
        let level: i32 = set.strip_prefix("level_").unwrap().parse().unwrap();
        match VillagerProfession::from_name(prof).and_then(|p| p.trade_set(level)) {
            Some(s) => (s.amount, s.trades),
            None => return json!({"missing": true}),
        }
    };
    json!({"amount": amount, "dups": false, "trades": trades.iter().map(trade).collect::<Vec<_>>()})
}

pub fn run(corpus: &str, out: &mut impl Write) {
    for line in corpus.lines().filter(|l| !l.trim().is_empty()) {
        writeln!(out, "{}", one(line.trim())).unwrap();
    }
}
