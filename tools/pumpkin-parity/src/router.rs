//! Noise router probe: samples Pumpkin's proto/chunk noise routers and multi-noise sampler.
use pumpkin_data::noise_router::BaseNoiseRouters;
use pumpkin_data::noise_settings::NoiseSettings;
use pumpkin_util::math::vector3::Vector3;
use pumpkin_world::GlobalRandomConfig;
use pumpkin_world::generation::noise::router::chunk_density_function::ChunkNoiseFunctionBuilderOptions;
use pumpkin_world::generation::noise::router::chunk_noise_router::ChunkNoiseRouter;
use pumpkin_world::generation::noise::router::multi_noise_sampler::MultiNoiseSampler;
use pumpkin_world::generation::noise::router::proto_noise_router::ProtoNoiseRouters;
use std::collections::HashMap;
use std::io::Write;

struct Entry {
    router: ChunkNoiseRouter<'static>,
    multi: MultiNoiseSampler<'static>,
}

pub fn run(corpus: &str, out: &mut impl Write) {
    let mut cache: HashMap<String, Entry> = HashMap::new();
    for line in corpus.lines().filter(|l| !l.trim().is_empty()) {
        let t: Vec<&str> = line.split(' ').collect();
        let key = format!("{} {}", t[0], t[1]);
        let e = cache.entry(key).or_insert_with(|| {
            let seed: i64 = t[1].parse().unwrap();
            let settings = NoiseSettings::from_name(t[0]).unwrap();
            let base = BaseNoiseRouters::from_name(t[0]).unwrap();
            let cfg = GlobalRandomConfig::new(seed as u64, settings.legacy_random_source);
            let proto: &'static ProtoNoiseRouters =
                Box::leak(Box::new(ProtoNoiseRouters::generate(base, &cfg)));
            let opts = ChunkNoiseFunctionBuilderOptions::new(Vec::new(), Vec::new(), None);
            Entry {
                router: ChunkNoiseRouter::generate(&proto.noise, &opts),
                multi: MultiNoiseSampler::generate(&proto.multi_noise),
            }
        });
        let x: i32 = t[3].parse().unwrap();
        let y: i32 = t[4].parse().unwrap();
        let z: i32 = t[5].parse().unwrap();
        let pos = Vector3::new(x, y, z);
        if matches!(t[2], "barrier" | "floodedness" | "spread" | "lava") && matches!(t[0], "nether" | "end") {
            writeln!(out, "none").unwrap();
            continue;
        }
        let v = match t[2] {
            "climate" => {
                let p = e.multi.sample(x, y, z);
                writeln!(out, "{} {} {} {} {} {}", p.temperature, p.humidity, p.continentalness, p.erosion, p.depth, p.weirdness).unwrap();
                continue;
            }
            "temperature" | "vegetation" | "continents" | "ridges" => {
                // multi-noise router fields via the climate sampler's component stack are not exposed individually
                writeln!(out, "unsupported").unwrap();
                continue;
            }
            "final_density" => e.router.final_density(&pos),
            "erosion" => e.router.erosion(&pos),
            "depth" => e.router.depth(&pos),
            "barrier" => e.router.barrier_noise(&pos),
            "floodedness" => e.router.fluid_level_floodedness_noise(&pos),
            "spread" => e.router.fluid_level_spread_noise(&pos),
            "lava" => e.router.lava_noise(&pos),
            f => panic!("field {f}"),
        };
        writeln!(out, "0x{:08x}", v.to_bits()).unwrap();
    }
}
