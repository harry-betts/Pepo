use pumpkin_world::generation::biome::get_biome_blend;
use std::io::Write;

/// Mirrors BiomeZoomOracle: "<obfuscated seed> <qx> <qy> <qz>" (overworld -64..320).
pub fn run(corpus: &str, out: &mut impl Write) {
    for line in corpus.lines().filter(|l| !l.trim().is_empty()) {
        let t: Vec<&str> = line.split(' ').collect();
        let seed: i64 = t[0].parse().unwrap();
        let obf = pumpkin_world::biome::hash_seed(seed as u64);
        let p = get_biome_blend(
            -64,
            384,
            obf,
            t[1].parse().unwrap(),
            t[2].parse().unwrap(),
            t[3].parse().unwrap(),
        );
        writeln!(out, "{obf} {} {} {}", p.x, p.y, p.z).unwrap();
    }
}
