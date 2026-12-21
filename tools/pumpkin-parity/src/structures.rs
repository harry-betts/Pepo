//! Structure starts probe: `pumpkin-parity structures <seed> <dimension> <corpus> <out> [piece-trace]`; corpus lines "dim cx cz".
use crate::worldgen::dimension_of;
use pumpkin_util::world_seed::Seed;
use pumpkin_world::ProtoChunk;
use pumpkin_world::generation::generator::{VanillaGenerator, WorldGenerator};
use std::fmt::Write as _;

fn snake(s: &str) -> String {
    let mut o = String::new();
    for (i, c) in s.chars().enumerate() {
        if c.is_ascii_uppercase() && i > 0 {
            o.push('_');
        }
        o.push(c.to_ascii_lowercase());
    }
    o
}

pub fn run(args: &[String]) {
    let seed: i64 = args[0].parse().unwrap();
    let dim = dimension_of(&args[1]);
    let _ = rayon::ThreadPoolBuilder::new().build_global();
    let g = WorldGenerator::Noise(Box::new(VanillaGenerator::new_with_all_settings(
        Seed(seed as u64),
        dim,
        None,
        None,
        None,
    )));
    let WorldGenerator::Noise(vg) = &g else {
        unreachable!()
    };
    let mut out = String::new();
    let mut piece_trace = String::new();
    for line in std::fs::read_to_string(&args[2])
        .unwrap()
        .lines()
        .filter(|l| !l.trim().is_empty())
    {
        let t: Vec<&str> = line.split_whitespace().collect();
        let (cx, cz): (i32, i32) = (t[1].parse().unwrap(), t[2].parse().unwrap());
        let mut chunk = ProtoChunk::new(cx, cz, &g);
        chunk.step_to_biomes(vg);
        chunk.set_structure_starts(vg);
        if args.len() > 4 {
            for (structure, index, bbox, position, ground_delta, projection, element) in
                chunk.structure_start_piece_summaries()
            {
                writeln!(
                    piece_trace,
                    "piece {cx} {cz} {structure} {index} {} {} {} {} {} {} {ground_delta} {projection} {position} {element}",
                    bbox[0], bbox[1], bbox[2], bbox[3], bbox[4], bbox[5]
                )
                .unwrap();
            }
        }
        let mut lines: Vec<String> = chunk
            .structure_start_summaries()
            .into_iter()
            .map(|(k, b, n)| {
                format!(
                    "{} {} {} {} {} {} {} {}",
                    snake(&k),
                    b[0],
                    b[1],
                    b[2],
                    b[3],
                    b[4],
                    b[5],
                    n
                )
            })
            .collect();
        lines.sort();
        writeln!(out, "chunk {cx} {cz}").unwrap();
        for l in lines {
            writeln!(out, "{l}").unwrap();
        }
        writeln!(out, "end").unwrap();
    }
    std::fs::write(&args[3], out).unwrap();
    if args.len() > 4 {
        std::fs::write(&args[4], piece_trace).unwrap();
    }
}
