//! Villager trade state probe (see tools/parity/oracle/VillagerTradeOracle.java and harnesses/villager_trade.py).
use pumpkin_core::entity::passive::villager::GossipContainer;
use pumpkin_core::entity::passive::villager::data::{
    GossipType, RestockState, can_level_up, get_max_xp_per_level, get_min_xp_per_level,
    special_price_diff,
};
use pumpkin_inventory::merchant::merchant_screen_handler::offer_cost_a;
use serde_json::{Value, json};
use std::io::Write;
use uuid::Uuid;

fn ty(i: i64) -> GossipType {
    GossipType::from_legacy_id(i as i32).unwrap()
}

fn one(line: &str) -> Value {
    let c: Value = serde_json::from_str(line).unwrap();
    let mut offers: Vec<_> = c["offers"]
        .as_array()
        .unwrap()
        .iter()
        .map(crate::clicks::offer_from_json)
        .collect();
    let who = [Uuid::from_u64_pair(1, 1), Uuid::from_u64_pair(2, 2)];
    let mut g = GossipContainer::new();
    let rs = &c["restock"];
    let mut st = RestockState {
        last_restock_time: rs["last"].as_i64().unwrap(),
        last_restock_check_day: rs["day"].as_i64().unwrap(),
        restocks_today: rs["n"].as_i64().unwrap() as i32,
    };
    let mut res = Vec::new();
    for o in c["ops"].as_array().unwrap() {
        let mut r = serde_json::Map::new();
        match o[0].as_str().unwrap() {
            "should" => {
                let b = st.should_restock(
                    &mut offers,
                    o[1].as_i64().unwrap(),
                    o[2].as_i64().unwrap() / 24000,
                );
                r.insert("r".into(), json!(b));
            }
            "restock" => st.restock(&mut offers, o[1].as_i64().unwrap()),
            "demand" => RestockState::update_demand(&mut offers),
            "gadd" => g.add(
                who[o[1].as_u64().unwrap() as usize],
                ty(o[2].as_i64().unwrap()),
                o[3].as_i64().unwrap() as i32,
            ),
            "grem" => g.remove(
                who[o[1].as_u64().unwrap() as usize],
                ty(o[2].as_i64().unwrap()),
                o[3].as_i64().unwrap() as i32,
            ),
            "gdecay" => g.decay(),
            "prices" => {
                let hero = o[1].as_i64().unwrap();
                let rep = g.get_reputation(who[0], |_| true);
                for off in offers.iter_mut() {
                    off.special_price = special_price_diff(
                        rep,
                        (hero >= 0).then_some(hero as i32),
                        off.price_multiplier,
                        i32::from(off.base_cost_a.0.item_count),
                    );
                }
            }
            "xp" => {
                let l = o[1].as_i64().unwrap() as i32;
                r.insert("min".into(), json!(get_min_xp_per_level(l)));
                r.insert("max".into(), json!(get_max_xp_per_level(l)));
                r.insert("up".into(), json!(can_level_up(l)));
            }
            other => panic!("op {other}"),
        }
        r.insert("rep".into(), json!(g.get_reputation(who[0], |_| true)));
        res.push(Value::Object(r));
    }
    let of: Vec<Value> = offers
        .iter()
        .map(|m| {
            json!([
                m.uses,
                m.demand,
                m.special_price,
                offer_cost_a(m).item_count,
                m.is_out_of_stock(),
                m.needs_restock()
            ])
        })
        .collect();
    let mut ge = Vec::new();
    for (w, id) in who.iter().enumerate() {
        for e in g.entries().into_iter().filter(|e| e.0 == *id) {
            ge.push((w, e.1 as i32, e.2));
        }
    }
    ge.sort();
    json!({"ops": res, "offers": of, "last": st.last_restock_time, "day": st.last_restock_check_day, "n": st.restocks_today,
           "gossip": ge.iter().map(|(w, t, v)| json!([w, t, v])).collect::<Vec<_>>()})
}

pub fn run(corpus: &str, out: &mut impl Write) {
    for line in corpus.lines().filter(|l| !l.trim().is_empty()) {
        let l = line.to_owned();
        match std::panic::catch_unwind(|| one(&l)) {
            Ok(v) => writeln!(out, "{v}").unwrap(),
            Err(_) => writeln!(out, "{{\"err\":\"panic\"}}").unwrap(),
        }
    }
}
