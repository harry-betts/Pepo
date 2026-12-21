//! Isolated noise-fill stage of one chunk (no structures, no surface, no carvers) vs vanilla NoiseChunk + doFill.
use pumpkin_data::Block;
use pumpkin_data::dimension::Dimension;
use pumpkin_util::math::vector3::Vector3;
use pumpkin_util::world_seed::Seed;
use pumpkin_world::ProtoChunk;
use pumpkin_world::generation::generator::{VanillaGenerator, WorldGenerator};
use std::collections::HashMap;
use std::io::Write;

fn dim_of(settings: &str) -> Dimension {
    match settings {
        "nether" => Dimension::THE_NETHER,
        "end" => Dimension::THE_END,
        _ => Dimension::OVERWORLD,
    }
}

pub fn run(corpus: &str, out: &mut impl Write) {
    let mut gens: HashMap<String, WorldGenerator> = HashMap::new();
    let mut last_key = String::new();
    let mut cols: Vec<String> = Vec::new();
    for line in corpus.lines().filter(|l| !l.trim().is_empty()) {
        let t: Vec<&str> = line.split(' ').collect();
        let key = format!("{} {} {} {}", t[0], t[1], t[2], t[3]);
        if key != last_key {
            last_key = key;
            let gk = format!("{} {}", t[0], t[1]);
            let generator = gens.entry(gk).or_insert_with(|| {
                let seed: i64 = t[1].parse().unwrap();
                WorldGenerator::Noise(Box::new(VanillaGenerator::new_with_all_settings(
                    Seed(seed as u64),
                    dim_of(t[0]),
                    Some(t[0]),
                    None,
                    None,
                )))
            });
            let (cx, cz): (i32, i32) = (t[2].parse().unwrap(), t[3].parse().unwrap());
            let mut chunk = ProtoChunk::new(cx, cz, generator);
            let WorldGenerator::Noise(g) = &*generator else {
                unreachable!()
            };
            chunk.step_to_noise(g);
            let min_y = i32::from(chunk.generation_bottom_y());
            let h = i32::from(chunk.generation_height());
            cols.clear();
            for lz in 0..16 {
                for lx in 0..16 {
                    let mut s = String::new();
                    let mut prev: Option<&'static str> = None;
                    let mut run = 0;
                    for y in (min_y..min_y + h).rev() {
                        let id = chunk.get_block_state(&Vector3::new(lx, y, lz));
                        let name = Block::from_state_id(id).name;
                        if Some(name) == prev {
                            run += 1;
                        } else {
                            if let Some(p) = prev {
                                s.push_str(&format!("{run}:{p} "));
                            }
                            prev = Some(name);
                            run = 1;
                        }
                    }
                    s.push_str(&format!("{run}:{}", prev.unwrap()));
                    cols.push(s);
                }
            }
        }
        let (lx, lz): (usize, usize) = (t[4].parse().unwrap(), t[5].parse().unwrap());
        writeln!(out, "{}", cols[lz * 16 + lx]).unwrap();
    }
}

/// `column <settings> <seed> x z`: NoiseHeightSampler (structure placement) column + heights.
pub fn run_columns(corpus: &str, out: &mut impl Write) {
    use pumpkin_world::generation::structure::height_sampler::NoiseHeightSampler;
    use pumpkin_world::generation::structure::structures::HeightSampler;
    let mut gens: HashMap<String, VanillaGenerator> = HashMap::new();
    for line in corpus.lines().filter(|l| !l.trim().is_empty()) {
        let t: Vec<&str> = line.split(' ').collect();
        let g = gens.entry(format!("{} {}", t[0], t[1])).or_insert_with(|| {
            VanillaGenerator::new_with_all_settings(
                Seed(t[1].parse::<i64>().unwrap() as u64),
                dim_of(t[0]),
                Some(t[0]),
                None,
                None,
            )
        });
        let (x, z): (i32, i32) = (t[2].parse().unwrap(), t[3].parse().unwrap());
        let mut hs = NoiseHeightSampler::new(g);
        let h1 = hs.estimate_height(x, z);
        let h2 = hs.estimate_ocean_floor_height(x, z) + 1;
        let shape = &g.settings.shape;
        let _ = h2;
        let mut s = format!("{h1}");
        let mut prev: Option<&'static str> = None;
        let mut run = 0;
        for y in (i32::from(shape.min_y)..i32::from(shape.min_y) + i32::from(shape.height)).rev() {
            let name = hs
                .sample_column_block(x, z, y)
                .map_or("air", |b| Block::from_state_id(b.id).name);
            if Some(name) == prev {
                run += 1;
            } else {
                if let Some(p) = prev {
                    s.push_str(&format!(" {run}:{p}"));
                }
                prev = Some(name);
                run = 1;
            }
        }
        s.push_str(&format!(" {run}:{}", prev.unwrap()));
        writeln!(out, "{s}").unwrap();
    }
}
