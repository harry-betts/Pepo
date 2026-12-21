//! Item durability: `ItemStack::hurt_and_break_with` / `hurt_without_breaking_with` / `set_damage` against the vanilla
//! `ItemStack.hurtAndBreak` family (DurabilityOracle).
use crate::crafting::stack_from_json;
use pumpkin_data::item_stack::{DamageResult, ItemStack};
use pumpkin_util::random::legacy_rand::LegacyRand;
use serde_json::{Value, json};
use std::io::Write;

fn canon(v: Value) -> Value {
    v
}

pub fn run(corpus: &str, out: &mut impl Write) {
    for line in corpus.lines().filter(|l| !l.trim().is_empty()) {
        let c: Value = serde_json::from_str(line).unwrap();
        // hurtAndBreak asks hasInfiniteMaterials only of a ServerPlayer (a mob ignores creative); hurtWithoutBreaking always has the player
        let creative_raw = c["creative"].as_bool().unwrap();
        let creative = creative_raw && c["player"].as_bool().unwrap();
        let mut random = LegacyRand::from_seed(c["seed"].as_i64().unwrap() as u64);
        let mut s: ItemStack = stack_from_json(&c["stack"]);
        let mut res = Vec::new();
        for op in c["ops"].as_array().unwrap() {
            let n = op["n"].as_i64().unwrap() as i32;
            let mut cb = Value::Null;
            match op["o"].as_str().unwrap() {
                "hurt" => {
                    let before = s.clone();
                    // the break consumer receives a copy taken after setDamageValue and before the shrink
                    if s.hurt_and_break_with(n, &mut random, creative) == DamageResult::Broken {
                        let mut copy = before;
                        copy.set_damage(copy.get_max_damage().unwrap_or(0));
                        cb = crate::stations::view(&copy);
                    }
                }
                "nobreak" => {
                    s.hurt_without_breaking_with(n, &mut random, creative_raw);
                }
                "set" => s.set_damage_value(n),
                o => panic!("op {o}"),
            }
            let max = s.get_max_damage().unwrap_or(0);
            let dmgable = s.is_damageable();
            res.push(json!({
                "s": crate::stations::view(&s), "max": max, "dmgable": dmgable,
                "damaged": dmgable && s.get_damage() > 0,
                "next": s.next_damage_will_break(),
                "broken": dmgable && s.get_damage() >= max,
                "n": if s.is_empty() { 0 } else { s.item_count as i32 }, "cb": cb,
            }));
        }
        writeln!(out, "{}", canon(Value::Array(res))).unwrap();
    }
}

/// `EnchantmentHelper::repair_player_items` against `ExperienceOrb.repairPlayerItems` (MendingOracle).
pub fn mending(corpus: &str, out: &mut impl Write) {
    for line in corpus.lines().filter(|l| !l.trim().is_empty()) {
        let c: Value = serde_json::from_str(line).unwrap();
        let mut random = LegacyRand::from_seed(c["seed"].as_i64().unwrap() as u64);
        let mut slots: Vec<ItemStack> = c["slots"]
            .as_array()
            .unwrap()
            .iter()
            .map(stack_from_json)
            .collect();
        let left = pumpkin_core::enchantment::EnchantmentHelper::repair_player_items(
            &mut slots,
            c["amount"].as_i64().unwrap() as i32,
            &mut random,
            |_, _, _| true,
        );
        let views: Vec<Value> = slots.iter().map(crate::stations::view).collect();
        writeln!(out, "{}", json!({"left": left, "slots": views})).unwrap();
    }
}
