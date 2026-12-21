//! Parity probes: `pumpkin-parity <probe> <corpus-file> [args]`.
//!
//! Each probe reads a corpus (one case per line), runs the Pumpkin implementation and prints one
//! result line per case. The matching vanilla oracle (tools/parity/oracle/*.java) prints the same
//! format from real Minecraft code; tools/parity/parity.py diffs the two byte for byte.
mod biome_temperature;
mod biome_zoom;
mod block_flags;
mod clicks;
mod clientbound;
mod clock_marker;
mod combat;
mod command_parse;
mod command_suggest;
mod command_tree;
mod container_blocks;
mod container_component;
mod crafting;
mod damage_data;
mod durability;
mod effect_data;
mod effects;
mod enchant_data;
mod enchanting;
mod etrace;
mod feature_order;
mod features;
mod function_macro;
mod game_rules;
mod geometry;
mod item_data;
mod live;
mod loot;
mod mem_chunks;
mod mining;
mod mth;
mod noise;
mod noise_fill;
mod packet_readers;
mod packets;
mod providers;
mod random;
mod random_sequences;
mod recipe_parse;
mod recipes;
mod redstone;
mod registry_sync;
mod router;
mod scoreboard_names;
mod seeds;
mod spawn_rules;
mod stations;
mod structures;
mod tags;
mod trade_sets;
mod villager;
mod wire_connections;
mod worldgen;
mod xp;

use std::io::{BufWriter, Write};

fn main() {
    // the server installs the enchantment engine (Unbreaking's item damage hook) when it loads the data packs
    pumpkin_core::enchantment::engine::install(std::iter::empty());
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("worldgen") {
        // worldgen <root> <seed> <dimension> <cx0> <cz0> <cx1> <cz1>
        worldgen::run(&args[2..]);
        return;
    }
    if args.get(1).map(String::as_str) == Some("structures") {
        // structures <seed> <dimension> <corpus> <out> [piece-trace]
        structures::run(&args[2..]);
        return;
    }
    if args.get(1).map(String::as_str) == Some("wire_connections") {
        wire_connections::run(&args[2..]);
        return;
    }
    if args.get(1).map(String::as_str) == Some("spawn_rules") {
        spawn_rules::run(&args[2..]);
        return;
    }
    if args.get(1).map(String::as_str) == Some("etrace") {
        etrace::run(&args[2..]);
        return;
    }
    if args.get(1).map(String::as_str) == Some("live") {
        live::run(&args[2..]);
        return;
    }
    if args.get(1).map(String::as_str) == Some("redstone") {
        redstone::run(&args[2..]);
        return;
    }
    if args.get(1).map(String::as_str) == Some("features") {
        // features <root> <seed> <dimension> <centres-file> <out-file>
        features::run(&args[2..]);
        return;
    }
    if args.get(1).map(String::as_str) == Some("recipes") {
        let stdout = std::io::stdout();
        let mut out = BufWriter::new(stdout.lock());
        recipes::run(&mut out);
        out.flush().expect("flush");
        return;
    }
    if args.get(1).map(String::as_str) == Some("tags") {
        let stdout = std::io::stdout();
        let mut out = BufWriter::new(stdout.lock());
        tags::run(&mut out);
        out.flush().expect("flush");
        return;
    }
    if args.get(1).map(String::as_str) == Some("registry_sync") {
        let stdout = std::io::stdout();
        let mut out = BufWriter::new(stdout.lock());
        registry_sync::run(&mut out);
        out.flush().expect("flush");
        return;
    }
    if args.get(1).map(String::as_str) == Some("mv_content") {
        let states: u16 = args
            .get(2)
            .and_then(|s| s.parse().ok())
            .expect("usage: mv_content <block state count>");
        let stdout = std::io::stdout();
        let mut out = BufWriter::new(stdout.lock());
        clientbound::content(&mut out, states);
        out.flush().expect("flush");
        return;
    }
    if args.get(1).map(String::as_str) == Some("clientbound") {
        let stdout = std::io::stdout();
        let mut out = BufWriter::new(stdout.lock());
        clientbound::run(&mut out);
        out.flush().expect("flush");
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
        "game_rules" => game_rules::run(&mut out),
        "seeds" => seeds::run(&corpus, &mut out),
        "biome_zoom" => biome_zoom::run(&corpus, &mut out),
        "biome_temperature" => biome_temperature::run(&corpus, &mut out),
        "scoreboard_names" => scoreboard_names::run(&corpus, &mut out),
        "router" => router::run(&corpus, &mut out),
        "providers" => providers::run(&corpus, &mut out),
        "noise_fill" => noise_fill::run(&corpus, &mut out),
        "columns" => noise_fill::run_columns(&corpus, &mut out),
        "geometry" => geometry::run(&corpus, &mut out),
        "noise" => noise::run(&corpus, &mut out),
        "mth" => mth::run(&corpus, &mut out),
        "feature_order" => feature_order::run(&corpus, &mut out),
        "packets" => packets::run(&corpus, &mut out),
        "loot" => loot::run(&corpus, &mut out),
        "random_sequences" => random_sequences::run(&corpus, &mut out),
        "block_flags" => block_flags::run(&corpus, &mut out),
        "combat" => combat::run(&corpus, &mut out),
        "crafting" => crafting::run(&corpus, &mut out),
        "recipe_parse" => recipe_parse::run(&corpus, &mut out),
        "clock_marker" => clock_marker::run(&corpus, &mut out),
        "container_blocks" => container_blocks::run(&corpus, &mut out),
        "container_component" => container_component::run(&corpus, &mut out),
        "command_tree" => command_tree::run(&corpus, &mut out),
        "command_parse" => command_parse::run(&corpus, &mut out),
        "command_suggest" => command_suggest::run(&corpus, &mut out),
        "mem_chunks" => mem_chunks::run(&corpus, &mut out),
        "function_macro" => function_macro::run(&corpus, &mut out),
        "effects" => effects::run(&corpus, &mut out),
        "mending" => durability::mending(&corpus, &mut out),
        "durability" => durability::run(&corpus, &mut out),
        "xp" => xp::run(&corpus, &mut out),
        "clicks" => clicks::run(&corpus, &mut out),
        "villager" => villager::run(&corpus, &mut out),
        "trade_sets" => trade_sets::run(&corpus, &mut out),
        "bundle" => clicks::bundle(&corpus, &mut out),
        "grindstone" => stations::grindstone(&corpus, &mut out),
        "stonecutter" => stations::stonecutter(&corpus, &mut out),
        "smithing" => stations::smithing(&corpus, &mut out),
        "anvil" => stations::anvil(&corpus, &mut out),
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
