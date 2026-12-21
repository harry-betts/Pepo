use pumpkin_util::random::{
    RandomImpl, get_carver_seed, get_decorator_seed, get_large_feature_seed,
    get_large_feature_with_salt, legacy_rand::LegacyRand, seed_slime_chunk,
    worldgen_random::WorldgenRandom,
};
use std::io::Write;

/// Value of `nextLong()` right after `setSeed(seed)` on vanilla's WorldgenRandom wrapping `kind`.
fn first_long(kind: &str, seed: u64) -> i64 {
    match kind {
        "legacy" => LegacyRand::from_seed(seed).next_i64(),
        // WorldgenRandom(Xoroshiro): nextLong = (next(32) << 32) + next(32)
        "xoro" => WorldgenRandom::from_seed(seed).next_i64(),
        k => panic!("kind {k}"),
    }
}

pub fn run(corpus: &str, out: &mut impl Write) {
    for line in corpus.lines().filter(|l| !l.trim().is_empty()) {
        let t: Vec<&str> = line.split(' ').collect();
        let kind = t[1];
        let n = |i: usize| -> i64 { t[i].parse().unwrap() };
        match t[0] {
            "pop" => {
                let pop = match kind {
                    "legacy" => {
                        LegacyRand::get_population_seed(n(2) as u64, n(3) as i32, n(4) as i32)
                    }
                    _ => WorldgenRandom::get_population_seed(n(2) as u64, n(3) as i32, n(4) as i32),
                };
                writeln!(out, "{} {}", pop as i64, first_long(kind, pop)).unwrap();
            }
            "feat" => {
                let s = get_decorator_seed(n(2) as u64, n(3) as u64, n(4) as u64);
                writeln!(out, "0 {}", first_long(kind, s)).unwrap();
            }
            "lf" => {
                let s = get_large_feature_seed(n(2) as u64, n(3) as i32, n(4) as i32);
                writeln!(out, "0 {}", first_long(kind, s)).unwrap();
            }
            "lfs" => {
                let s = get_large_feature_with_salt(n(2), n(3) as i32, n(4) as i32, n(5) as i32);
                writeln!(out, "0 {}", first_long(kind, s)).unwrap();
            }
            "carver" => {
                let s = get_carver_seed(n(2) as u64, n(3) as i32, n(4) as i32);
                writeln!(out, "0 {}", first_long(kind, s)).unwrap();
            }
            "slime" => {
                let s = seed_slime_chunk(n(2) as i32, n(3) as i32, n(4) as u64, n(5) as u64);
                writeln!(out, "{}", LegacyRand::from_seed(s).next_i64()).unwrap();
            }
            o => panic!("op {o}"),
        }
    }
}
