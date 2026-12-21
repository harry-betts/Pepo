use pumpkin_core::entity::combat::CombatRules;
use std::io::Write;

fn f(s: &str) -> f32 {
    f32::from_bits(u32::from_str_radix(&s[2..], 16).unwrap())
}
fn of(v: f32) -> String {
    format!(
        "0x{:08x}",
        if v.is_nan() { 0x7fc0_0000 } else { v.to_bits() }
    )
}

pub fn run(corpus: &str, out: &mut impl Write) {
    for line in corpus.lines().filter(|l| !l.trim().is_empty()) {
        let t: Vec<&str> = line.split(' ').collect();
        let r = match t[0] {
            "abs" => of(CombatRules::get_damage_after_absorb(
                f(t[1]),
                f(t[2]),
                f(t[3]),
                |fraction| fraction,
            )),
            "magic" => of(CombatRules::get_damage_after_magic_absorb(f(t[1]), f(t[2]))),
            other => panic!("unknown op {other}"),
        };
        writeln!(out, "{r}").unwrap();
    }
}
