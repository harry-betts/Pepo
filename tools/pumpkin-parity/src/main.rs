//! Parity probes: `pumpkin-parity <probe> <corpus-file> [args]`.
//!
//! Each probe reads a corpus (one case per line), runs the Pumpkin implementation and prints one
//! result line per case. The matching vanilla oracle (tools/parity/oracle/*.java) prints the same
//! format from real Minecraft code; tools/parity/parity.py diffs the two byte for byte.
mod block_flags;
mod combat;
mod damage_data;
mod effect_data;
mod effects;
mod enchant_data;
mod enchanting;
mod feature_order;
mod item_data;
mod mining;
mod mth;
mod features;
mod noise;
mod random;
mod seeds;
mod xp;
mod worldgen;

use std::io::{BufWriter, Write};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("worldgen") {
        // worldgen <root> <seed> <dimension> <cx0> <cz0> <cx1> <cz1>
        worldgen::run(&args[2..]);
        return;
    }
    if args.get(1).map(String::as_str) == Some("features") {
        // features <root> <seed> <dimension> <centres-file> <out-file>
        features::run(&args[2..]);
        return;
    }
    if args.len() < 3 {
        eprintln!("usage: pumpkin-parity <probe> <corpus> [args]");
        std::process::exit(2);
    }
    let corpus = std::fs::read_to_string(&args[2]).expect("read corpus");
    let stdout = std::io::stdout();
    let mut out = BufWriter::new(stdout.lock());
    match args[1].as_str() {
        "random" => random::run(&corpus, &mut out),
        "seeds" => seeds::run(&corpus, &mut out),
        "noise" => noise::run(&corpus, &mut out),
        "mth" => mth::run(&corpus, &mut out),
        "feature_order" => feature_order::run(&corpus, &mut out),
        "block_flags" => block_flags::run(&corpus, &mut out),
        "combat" => combat::run(&corpus, &mut out),
        "effects" => effects::run(&corpus, &mut out),
        "xp" => xp::run(&corpus, &mut out),
        "enchant_data" => enchant_data::run(&corpus, &mut out),
        "enchanting" => enchanting::run(&corpus, &mut out),
        "mining" => mining::run(&corpus, &mut out),
        "item_data" => item_data::run(&corpus, &mut out),
        "damage_data" => damage_data::run(&corpus, &mut out),
        "effect_data" => effect_data::run(&corpus, &mut out),
        other => {
            eprintln!("unknown probe {other}");
            std::process::exit(2);
        }
    }
    out.flush().expect("flush");
}
