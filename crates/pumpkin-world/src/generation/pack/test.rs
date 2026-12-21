//! The run time tables of vanilla's own documents generate what the generated tables do.
use pumpkin_data::{Block, chunk::DoublePerlinNoiseParameters, dimension::Dimension};
use pumpkin_util::{
    math::vector3::Vector3,
    random::{RandomImpl, xoroshiro128::Xoroshiro},
    world_seed::Seed,
};

use super::PackWorldgen;
use crate::{
    chunk_system::{Chunk, StagedChunkEnum, generation_cache::SurfaceBiomeNeighborhood},
    generation::{
        generator::{VanillaGenerator, WorldGenerator},
        noise::perlin::DoublePerlinNoiseSampler,
        proto_chunk::ProtoChunk,
    },
};

/// Every vanilla noise read from its document samples like the generated constant.
#[test]
fn vanilla_noise_documents() {
    let pack = PackWorldgen::new(Vec::new());
    let mut count = 0;
    for (key, _) in pumpkin_data::worldgen_json::DOCUMENTS {
        let Some(path) = key.strip_prefix("noise/") else {
            continue;
        };
        let id = format!("minecraft:{path}");
        let constant = DoublePerlinNoiseParameters::id_to_parameters(path).unwrap();
        let document = pack.document("noise", &id).unwrap();
        let read = super::noise_parameters(&id, constant.id, &document).unwrap();
        assert_eq!((read.lo, read.hi), (constant.lo, constant.hi), "{id}");
        assert_eq!(read.string_hash, constant.string_hash, "{id}");
        let legacy = path.starts_with("nether/");
        let sampler = |parameters| {
            let mut random = Xoroshiro::from_seed(7);
            DoublePerlinNoiseSampler::from_params(&mut random, parameters, legacy)
        };
        let (a, b) = (sampler(constant), sampler(read));
        let mut random = Xoroshiro::from_seed(11);
        for _ in 0..200 {
            let (x, y, z) = (
                random.next_f64() * 2000.0 - 1000.0,
                random.next_f64() * 300.0,
                random.next_f64() * 2000.0 - 1000.0,
            );
            assert_eq!(a.sample(x, y, z), b.sample(x, y, z), "{id} at {x} {y} {z}");
        }
        assert_eq!(a.max_value(), b.max_value(), "{id} range");
        count += 1;
    }
    assert!(count >= 60, "{count} noises");
}

/// The blocks of chunk `(cx, cz)` after the noise, surface and carver stages.
fn terrain(world_gen: &WorldGenerator, cx: i32, cz: i32) -> Vec<u16> {
    let WorldGenerator::Noise(generator) = world_gen else {
        unreachable!()
    };
    let mut surface_biomes = SurfaceBiomeNeighborhood::new(cx, cz);
    for x in cx - 1..=cx + 1 {
        for z in cz - 1..=cz + 1 {
            if (x, z) == (cx, cz) {
                continue;
            }
            let mut neighbor = ProtoChunk::new(x, z, world_gen);
            neighbor.step_to_biomes(generator);
            assert!(surface_biomes.push_chunk(&Chunk::Proto(Box::new(neighbor))));
        }
    }
    let mut chunk = ProtoChunk::new(cx, cz, world_gen);
    chunk.step_to_biomes(generator);
    let center = Chunk::Proto(Box::new(chunk));
    assert!(surface_biomes.push_chunk(&center));
    let Chunk::Proto(mut chunk) = center else {
        unreachable!()
    };
    chunk.stage = StagedChunkEnum::StructureReferences;
    chunk.step_to_noise(generator);
    chunk.step_to_surface(generator, &surface_biomes);
    chunk.step_to_carvers(generator);
    let shape = &generator.settings.shape;
    let bottom = i32::from(shape.min_y);
    let mut blocks = Vec::new();
    for x in 0..16 {
        for z in 0..16 {
            for y in bottom..bottom + i32::from(shape.height) {
                blocks.push(
                    chunk
                        .get_block_state(&Vector3::new(cx * 16 + x, y, cz * 16 + z))
                        .as_u16(),
                );
            }
        }
    }
    assert!(
        blocks
            .iter()
            .any(|&b| b != Block::AIR.default_state.id.as_u16())
            || shape.min_y >= 0
    );
    blocks
}

#[test]
fn vanilla_documents_generate_like_the_generated_tables() {
    let pack = PackWorldgen::new(Vec::new());
    let mut failures = Vec::new();
    for (name, dimension) in [
        ("overworld", Dimension::OVERWORLD),
        ("large_biomes", Dimension::OVERWORLD),
        ("amplified", Dimension::OVERWORLD),
        ("nether", Dimension::THE_NETHER),
        ("end", Dimension::THE_END),
        ("caves", Dimension::OVERWORLD_CAVES),
        ("floating_islands", Dimension::OVERWORLD),
    ] {
        let tables = pack.tables_for_id(name).unwrap();
        for seed in [12345, 987_654_321] {
            let built_in = WorldGenerator::Noise(Box::new(VanillaGenerator::new_with_settings(
                Seed(seed),
                dimension.clone(),
                Some(name),
            )));
            let parsed = WorldGenerator::Noise(Box::new(VanillaGenerator::new_with_tables(
                Seed(seed),
                dimension.clone(),
                &tables,
                None,
                None,
            )));
            for (cx, cz) in [(0, 0), (5, -3), (-70, 41), (100, 100)] {
                let (a, b) = (terrain(&built_in, cx, cz), terrain(&parsed, cx, cz));
                let different = a.iter().zip(&b).filter(|(a, b)| a != b).count();
                if a.len() != b.len() || different != 0 {
                    failures.push(format!("{name} seed {seed} chunk {cx} {cz}: {different}"));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}
