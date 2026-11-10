use pumpkin_core::entity::effect::active::{HiddenEffects, add_effect_to, tick_effects_in};
use pumpkin_data::effect::StatusEffect;
use pumpkin_data::potion::Effect;
use rustc_hash::FxHashMap;
use std::io::Write;

fn ty(n: &str) -> &'static StatusEffect {
    match n {
        "speed" => &StatusEffect::SPEED,
        "slowness" => &StatusEffect::SLOWNESS,
        "strength" => &StatusEffect::STRENGTH,
        "jump_boost" => &StatusEffect::JUMP_BOOST,
        _ => panic!("effect {n}"),
    }
}

pub fn run(corpus: &str, out: &mut impl Write) {
    for line in corpus.lines().filter(|l| !l.trim().is_empty()) {
        let mut active: FxHashMap<&'static StatusEffect, Effect> = FxHashMap::default();
        let mut hidden: HiddenEffects = FxHashMap::default();
        let mut states = Vec::new();
        for op in line.split(';') {
            let t: Vec<&str> = op.trim().split(' ').collect();
            match t[0] {
                "add" => {
                    add_effect_to(
                        &mut active,
                        &mut hidden,
                        Effect {
                            effect_type: ty(t[1]),
                            duration: t[2].parse().unwrap(),
                            amplifier: t[3].parse().unwrap(),
                            ambient: t[4] == "1",
                            show_particles: t[5] == "1",
                            show_icon: t[6] == "1",
                            blend: false,
                        },
                    );
                }
                "tick" => {
                    tick_effects_in(&mut active, &mut hidden, 0, |_, _| {});
                }
                _ => panic!("op {op}"),
            }
            let mut names: Vec<&str> = active.keys().map(|k| k.minecraft_name).collect();
            names.sort_unstable();
            let mut s = String::new();
            for n in names {
                if !s.is_empty() {
                    s.push(',');
                }
                let e = &active[&StatusEffect::from_minecraft_name(n).unwrap()];
                let mut h = hidden.get(e.effect_type).map(|b| &**b);
                let mut items = vec![e];
                while let Some(x) = h {
                    items.push(&x.effect);
                    h = x.hidden.as_deref();
                }
                for (i, c) in items.iter().enumerate() {
                    if i > 0 {
                        s.push('>');
                    }
                    s.push_str(&format!(
                        "{}:{}:{}:{}:{}:{}",
                        n.trim_start_matches("minecraft:"),
                        c.duration,
                        c.amplifier,
                        u8::from(c.ambient),
                        u8::from(c.show_particles),
                        u8::from(c.show_icon)
                    ));
                }
            }
            states.push(if s.is_empty() { "-".to_string() } else { s });
        }
        writeln!(out, "{}", states.join("|")).unwrap();
    }
}
