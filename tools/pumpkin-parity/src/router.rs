//! Noise router probe: samples Pumpkin's proto/chunk noise routers and multi-noise sampler.
use pumpkin_data::chunk::TargetPoint;
use pumpkin_data::noise_router::BaseNoiseRouters;
use pumpkin_data::noise_settings::NoiseSettings;
use pumpkin_util::math::vector3::Vector3;
use pumpkin_world::GlobalRandomConfig;
use pumpkin_world::biome::end::TheEndBiomeSupplier;
use pumpkin_world::biome::{BiomeSupplier, MultiNoiseBiomeSupplier};
use pumpkin_world::generation::noise::router::chunk_density_function::ChunkNoiseFunctionBuilderOptions;
use pumpkin_world::generation::noise::router::chunk_noise_router::ChunkNoiseRouter;
use pumpkin_world::generation::noise::router::multi_noise_sampler::MultiNoiseSampler;
use pumpkin_world::generation::noise::router::proto_noise_router::ProtoNoiseRouters;
use std::collections::HashMap;
use std::io::Write;

struct Entry {
    proto: &'static ProtoNoiseRouters,
    surf: Option<pumpkin_world::generation::noise::router::surface_height_sampler::SurfaceHeightEstimateSampler<'static>>,
    router: ChunkNoiseRouter<'static>,
    multi: MultiNoiseSampler<'static>,
}

fn name(b: &pumpkin_data::chunk::Biome) -> String {
    b.registry_id
        .strip_prefix("minecraft:")
        .unwrap_or(b.registry_id)
        .to_string()
}

fn entry<'a>(
    cache: &'a mut HashMap<String, Entry>,
    settings_name: &str,
    seed: i64,
) -> &'a mut Entry {
    cache
        .entry(format!("{settings_name} {seed}"))
        .or_insert_with(|| {
            let settings = NoiseSettings::from_name(settings_name).unwrap();
            let base = BaseNoiseRouters::from_name(settings_name).unwrap();
            let cfg = GlobalRandomConfig::new(seed as u64, settings.legacy_random_source);
            let proto: &'static ProtoNoiseRouters =
                Box::leak(Box::new(ProtoNoiseRouters::generate(base, &cfg)));
            let opts = ChunkNoiseFunctionBuilderOptions::new(Vec::new(), Vec::new(), None);
            Entry {
                proto,
                surf: None,
                router: ChunkNoiseRouter::generate(&proto.noise, &opts),
                multi: MultiNoiseSampler::generate(&proto.multi_noise),
            }
        })
}

pub fn run(corpus: &str, out: &mut impl Write) {
    let mut cache: HashMap<String, Entry> = HashMap::new();
    for line in corpus.lines().filter(|l| !l.trim().is_empty()) {
        let t: Vec<&str> = line.split(' ').collect();
        if t[0] == "lookup" {
            let sup = if t[1] == "nether" {
                MultiNoiseBiomeSupplier::NETHER
            } else {
                MultiNoiseBiomeSupplier::OVERWORLD
            };
            let v: Vec<i64> = t[2..8].iter().map(|s| s.parse().unwrap()).collect();
            let p = TargetPoint {
                temperature: v[0],
                humidity: v[1],
                continentalness: v[2],
                erosion: v[3],
                depth: v[4],
                weirdness: v[5],
            };
            writeln!(out, "{}", name(sup.biome_for_point(&p))).unwrap();
            continue;
        }
        if t[0] == "floats" {
            let seed: i64 = t[2].parse().unwrap();
            let e = entry(&mut cache, t[1], seed);
            let v = e.multi.sample_floats(
                t[3].parse().unwrap(),
                t[4].parse().unwrap(),
                t[5].parse().unwrap(),
            );
            writeln!(
                out,
                "{}",
                v.map(|f| format!("0x{:08x}", f.to_bits())).join(" ")
            )
            .unwrap();
            continue;
        }
        if t[0] == "surf" {
            use pumpkin_world::generation::noise::router::surface_height_sampler::{
                SurfaceHeightEstimateSampler, SurfaceHeightSamplerBuilderOptions,
            };
            let seed: i64 = t[2].parse().unwrap();
            let settings = NoiseSettings::from_name(t[1]).unwrap();
            let shape = &settings.shape;
            let e = entry(&mut cache, t[1], seed);
            let est = e.surf.get_or_insert_with(|| {
                SurfaceHeightEstimateSampler::generate(
                    &e.proto.surface_estimator,
                    &SurfaceHeightSamplerBuilderOptions::new(
                        i32::from(shape.min_y),
                        i32::from(shape.max_y()),
                        shape.vertical_cell_block_count() as usize,
                    ),
                )
            });
            writeln!(
                out,
                "{}",
                est.estimate_height(t[3].parse().unwrap(), t[4].parse().unwrap())
            )
            .unwrap();
            continue;
        }
        if t[0] == "spawn" {
            use pumpkin_data::dimension::Dimension;
            use pumpkin_util::world_seed::Seed;
            let dim = match t[1] {
                "nether" => Dimension::THE_NETHER,
                "end" => Dimension::THE_END,
                _ => Dimension::OVERWORLD,
            };
            let g = pumpkin_world::generation::generator::VanillaGenerator::new_with_all_settings(
                Seed(t[2].parse::<i64>().unwrap() as u64),
                dim,
                Some(t[1]),
                None,
                None,
            );
            let p = g.find_spawn_position();
            writeln!(out, "{} {} {}", p.0.x, p.0.y, p.0.z).unwrap();
            continue;
        }
        if t[0] == "zbiome" {
            let seed: i64 = t[2].parse().unwrap();
            let e = entry(&mut cache, t[1], seed);
            let (x, y, z): (i32, i32, i32) = (
                t[3].parse().unwrap(),
                t[4].parse().unwrap(),
                t[5].parse().unwrap(),
            );
            let p = pumpkin_world::generation::biome::get_biome_blend(
                -64,
                384,
                pumpkin_world::biome::hash_seed(seed as u64),
                x,
                y,
                z,
            );
            let b = match t[1] {
                "end" => TheEndBiomeSupplier.biome(p.x, p.y, p.z, &mut e.multi),
                "nether" => MultiNoiseBiomeSupplier::NETHER.biome(p.x, p.y, p.z, &mut e.multi),
                _ => MultiNoiseBiomeSupplier::OVERWORLD.biome(p.x, p.y, p.z, &mut e.multi),
            };
            writeln!(out, "{}", name(b)).unwrap();
            continue;
        }
        if t[0] == "biome" {
            let seed: i64 = t[2].parse().unwrap();
            let e = entry(&mut cache, t[1], seed);
            let (x, y, z): (i32, i32, i32) = (
                t[3].parse().unwrap(),
                t[4].parse().unwrap(),
                t[5].parse().unwrap(),
            );
            let b = match t[1] {
                "end" => TheEndBiomeSupplier.biome(x, y, z, &mut e.multi),
                "nether" => MultiNoiseBiomeSupplier::NETHER.biome(x, y, z, &mut e.multi),
                _ => MultiNoiseBiomeSupplier::OVERWORLD.biome(x, y, z, &mut e.multi),
            };
            writeln!(out, "{}", name(b)).unwrap();
            continue;
        }
        let e = entry(&mut cache, t[0], t[1].parse().unwrap());
        let x: i32 = t[3].parse().unwrap();
        let y: i32 = t[4].parse().unwrap();
        let z: i32 = t[5].parse().unwrap();
        let pos = Vector3::new(x, y, z);
        if matches!(t[2], "barrier" | "floodedness" | "spread" | "lava")
            && matches!(t[0], "nether" | "end")
        {
            writeln!(out, "none").unwrap();
            continue;
        }
        let v = match t[2] {
            "climate" => {
                let p = e.multi.sample(x, y, z);
                writeln!(
                    out,
                    "{} {} {} {} {} {}",
                    p.temperature, p.humidity, p.continentalness, p.erosion, p.depth, p.weirdness
                )
                .unwrap();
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
