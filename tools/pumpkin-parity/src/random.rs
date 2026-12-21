use pumpkin_util::random::{
    RandomDeriver, RandomDeriverImpl, RandomGenerator, RandomImpl, legacy_rand::LegacyRand,
    worldgen_random::WorldgenRandom, xoroshiro128::Xoroshiro,
};
use std::io::Write;

fn bits(d: f64) -> String {
    format!("{:x}", d.to_bits())
}

fn make(kind: &str, seed: i64) -> RandomGenerator {
    match kind {
        "legacy" => RandomGenerator::Legacy(LegacyRand::from_seed(seed as u64)),
        "xoro" => RandomGenerator::Xoroshiro(Xoroshiro::from_seed(seed as u64)),
        "worldgen" => RandomGenerator::Worldgen(WorldgenRandom::from_seed(seed as u64)),
        k => panic!("kind {k}"),
    }
}

pub fn run(corpus: &str, out: &mut impl Write) {
    for line in corpus.lines().filter(|l| !l.trim().is_empty()) {
        let t: Vec<&str> = line.split(' ').collect();
        let seed: i64 = t[1].parse().unwrap();
        let mut r = make(t[0], seed);
        let mut f: Option<RandomDeriver> = None;
        let mut res: Vec<String> = Vec::new();
        for op in &t[2..] {
            let o: Vec<&str> = op.split(':').collect();
            let s = match o[0] {
                "i" => r.next_i32().to_string(),
                "b" => r.next_bounded_i32(o[1].parse().unwrap()).to_string(),
                "r" => r
                    .next_inbetween_i32(o[1].parse().unwrap(), o[2].parse().unwrap())
                    .to_string(),
                "l" => r.next_i64().to_string(),
                "z" => u8::from(r.next_bool()).to_string(),
                "f" => format!("{:x}", r.next_f32().to_bits()),
                "d" => bits(r.next_f64()),
                "g" => bits(r.next_gaussian()),
                "tri" => bits(r.next_triangular(
                    f64::from_bits(u64::from_str_radix(o[1], 16).unwrap()),
                    f64::from_bits(u64::from_str_radix(o[2], 16).unwrap()),
                )),
                "s" => {
                    r.skip(o[1].parse().unwrap());
                    "-".into()
                }
                "fk" => r.split().next_i64().to_string(),
                "pf" => {
                    f = Some(r.next_splitter());
                    "-".into()
                }
                "pat" => {
                    let mut p = f.as_ref().unwrap().split_pos(
                        o[1].parse().unwrap(),
                        o[2].parse().unwrap(),
                        o[3].parse().unwrap(),
                    );
                    format!("{}/{}", p.next_i64(), bits(p.next_f64()))
                }
                "phs" => {
                    let mut p = f.as_ref().unwrap().split_string(o[1]);
                    format!("{}/{}", p.next_i64(), bits(p.next_f64()))
                }
                "pfs" => {
                    let mut p = f
                        .as_ref()
                        .unwrap()
                        .split_u64(o[1].parse::<i64>().unwrap() as u64);
                    format!("{}/{}", p.next_i64(), bits(p.next_f64()))
                }
                "set" => {
                    r = make(t[0], o[1].parse().unwrap());
                    "-".into()
                }
                x => panic!("op {x}"),
            };
            res.push(s);
        }
        writeln!(out, "{}", res.join(" ")).unwrap();
    }
}
