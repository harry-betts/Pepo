use pumpkin_data::chunk::Biome;
use std::io::Write;

/// Mirrors BiomeTemperatureOracle: float bits of the height-adjusted temperature.
pub fn run(corpus: &str, out: &mut impl Write) {
    for line in corpus.lines().filter(|l| !l.trim().is_empty()) {
        let t: Vec<&str> = line.split(' ').collect();
        let biome = Biome::from_name(t[0]).expect("biome");
        let x: i32 = t[1].parse().unwrap();
        let y: i32 = t[2].parse().unwrap();
        let z: i32 = t[3].parse().unwrap();
        let sea: i32 = t[4].parse().unwrap();
        let v = biome
            .weather
            .compute_temperature(f64::from(x), y, f64::from(z), sea);
        writeln!(out, "0x{:08x}", v.to_bits()).unwrap();
    }
}
