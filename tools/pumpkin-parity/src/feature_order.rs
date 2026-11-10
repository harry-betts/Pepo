use pumpkin_world::generation::feature_order::dump_order;
use std::io::Write;

/// Mirrors FeatureOrderOracle: "<dim> biomes ..." then "<dim> step <n> <features...>".
pub fn run(corpus: &str, out: &mut impl Write) {
    for dim in corpus.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let (biomes, steps) = dump_order(dim);
        let ids: Vec<&str> = biomes
            .iter()
            .map(|b| b.strip_prefix("minecraft:").unwrap_or(b))
            .collect();
        writeln!(out, "{dim} biomes {}", ids.join(" ")).unwrap();
        for (i, step) in steps.iter().enumerate() {
            let names: Vec<&str> = step.iter().map(|f| f.to_name()).collect();
            let sep = if names.is_empty() { "" } else { " " };
            writeln!(out, "{dim} step {i}{sep}{}", names.join(" ")).unwrap();
        }
    }
}
