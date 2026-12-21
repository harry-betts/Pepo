//! Probe for `container_blocks.py`: comparator signal of a container and LockCode semantics (see ContainerBlocksOracle).
use crate::crafting::stack_from_json;
use pumpkin_core::block::calculate_comparator_output;
use pumpkin_core::block::container_meta::LockCode;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_inventory::inventory::{Inventory, SimpleInventory};
use serde_json::Value;
use std::io::Write;

pub fn run(corpus: &str, out: &mut impl Write) {
    for line in corpus.lines().filter(|l| !l.trim().is_empty()) {
        let c: Value = serde_json::from_str(line).expect("case json");
        let r = match c["k"].as_str().unwrap() {
            "signal" => {
                let inv = SimpleInventory::new(c["size"].as_u64().unwrap() as usize);
                for e in c["slots"].as_array().unwrap() {
                    inv.set_stack(e[0].as_u64().unwrap() as usize, stack_from_json(&e[1]));
                }
                calculate_comparator_output(&inv).to_string()
            }
            "lock" => {
                let lock = LockCode::from_predicate(&c["lock"]);
                if lock.is_locked() && !lock.is_empty_predicate() {
                    let stack = if c["stack"].is_null() {
                        ItemStack::EMPTY.clone()
                    } else {
                        stack_from_json(&c["stack"])
                    };
                    format!("locked:{}", lock.unlocks_with(&stack))
                } else {
                    "none".to_string()
                }
            }
            _ => "ERR kind".to_string(),
        };
        writeln!(out, "{r}").unwrap();
    }
}
