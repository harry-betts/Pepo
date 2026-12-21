use pumpkin_core::entity::effect::get_mob_effect;
use pumpkin_data::data_component_impl::Operation;
use pumpkin_data::effect::{MobEffectCategory, StatusEffect};
use std::io::Write;

pub fn run(corpus: &str, out: &mut impl Write) {
    for line in corpus.lines().filter(|l| !l.trim().is_empty()) {
        let t: Vec<&str> = line.split(' ').collect();
        let Some(e) = StatusEffect::from_name(t[1]) else {
            writeln!(out, "<unknown effect>").unwrap();
            continue;
        };
        match t[0] {
            "tick" => {
                let r = get_mob_effect(e).is_some_and(|m| {
                    m.should_apply_effect_tick(t[2].parse().unwrap(), t[3].parse().unwrap())
                });
                writeln!(out, "{}", u8::from(r)).unwrap();
            }
            "data" => {
                let cat = match e.category {
                    MobEffectCategory::Beneficial => "BENEFICIAL",
                    MobEffectCategory::Harmful => "HARMFUL",
                    MobEffectCategory::Neutral => "NEUTRAL",
                };
                // vanilla `isBeneficial` is category == BENEFICIAL
                let mut s = format!(
                    "{}|{}|{}|{}|{}",
                    e.id,
                    cat,
                    e.color,
                    u8::from(e.instantaneous),
                    u8::from(matches!(e.category, MobEffectCategory::Beneficial))
                );
                for amp in [0u32, 1, 4] {
                    s.push('|');
                    let mods: Vec<String> = e
                        .attribute_modifiers
                        .iter()
                        .map(|m| {
                            let op = match m.operation {
                                Operation::AddValue => "ADD_VALUE",
                                Operation::AddMultipliedBase => "ADD_MULTIPLIED_BASE",
                                Operation::AddMultipliedTotal => "ADD_MULTIPLIED_TOTAL",
                            };
                            format!(
                                "{},{},0x{:016x},{}",
                                m.attribute.name,
                                m.id,
                                (m.base_value * f64::from(amp + 1)).to_bits(),
                                op
                            )
                        })
                        .collect();
                    s.push_str(&mods.join(";"));
                }
                writeln!(out, "{s}").unwrap();
            }
            _ => panic!("op"),
        }
    }
}
