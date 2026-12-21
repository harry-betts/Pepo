use pumpkin_util::math::clock_marker::ClockTimeMarker;
use std::io::Write;

pub fn run(corpus: &str, out: &mut impl Write) {
    for line in corpus.lines().filter(|l| !l.trim().is_empty()) {
        let t: Vec<&str> = line.split(' ').collect();
        let m = ClockTimeMarker {
            ticks: t[1].parse().unwrap(),
            period: if t[2] == "-" {
                None
            } else {
                Some(t[2].parse().unwrap())
            },
        };
        let total: i64 = t[3].parse().unwrap();
        match t[0] {
            "repetitions" => writeln!(out, "{}", m.repetition_count(total)).unwrap(),
            "resolve" => writeln!(out, "{}", m.resolve_time_to_move_to(total)).unwrap(),
            "occurs" => writeln!(out, "{}", m.occurs_at(total)).unwrap(),
            _ => panic!("op"),
        }
    }
}
