use std::io::Write;

use pumpkin_data::game_rules::{GameRule, GameRuleRegistry, GameRuleValue};

pub fn run(out: &mut impl Write) {
    let defaults = GameRuleRegistry::default();
    for rule in GameRule::all() {
        let (kind, value) = match defaults.get(rule) {
            GameRuleValue::Int(value) => ("int", value.to_string()),
            GameRuleValue::Bool(value) => ("bool", value.to_string()),
        };
        writeln!(out, "{rule}|{kind}|{value}").unwrap();
    }
}
