use pumpkin_util::math::experience::ExperienceState;
use std::io::Write;

pub fn run(corpus: &str, out: &mut impl Write) {
    for line in corpus.lines().filter(|l| !l.trim().is_empty()) {
        let mut s = ExperienceState::default();
        let mut states = Vec::new();
        for op in line.split(';') {
            let t: Vec<&str> = op.trim().split(' ').collect();
            let n: i32 = t[1].parse().unwrap();
            match t[0] {
                "pts" => {
                    s.give_points(n);
                }
                "lvl" => {
                    s.give_levels(n);
                }
                "setpts" => {
                    if n < s.xp_needed_for_next_level() {
                        s.set_points(n);
                    }
                }
                "setlvl" => s.set_level(n),
                "ench" => s.pay_levels(n),
                _ => panic!("op {op}"),
            }
            states.push(format!(
                "{}:0x{:08x}:{}:{}",
                s.level,
                if s.progress.is_nan() {
                    0x7fc0_0000
                } else {
                    s.progress.to_bits()
                },
                s.total,
                s.xp_needed_for_next_level()
            ));
        }
        writeln!(out, "{}", states.join("|")).unwrap();
    }
}
