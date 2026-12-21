#![allow(dead_code)]

pub mod biome;
pub mod blender;
pub mod block_predicate;
pub mod block_state_provider;
pub mod carver;
pub mod decoration;
pub mod feature;
pub mod feature_order;
pub mod generator;
pub mod height_limit;
pub mod height_provider;
pub mod noise;
pub mod pack;
pub mod positions;
pub(crate) mod proto_blocks;
pub mod proto_chunk;
pub mod proto_chunk_test;
pub mod rule;
pub mod scratch_region;
pub mod structure;
mod surface;

use generator::VanillaGenerator;
use pumpkin_data::dimension::Dimension;
use pumpkin_util::{
    random::{
        RandomDeriver, RandomDeriverImpl, RandomGenerator, RandomImpl,
        legacy_rand::LegacyRand,
        xoroshiro128::{Xoroshiro, XoroshiroSplitter},
    },
    world_seed::Seed,
};

#[must_use]
pub fn get_world_gen(
    seed: Seed,
    dimension: Dimension,
    is_flat: bool,
    flat_layers: Vec<generator::FlatLayer>,
    flat_biome: String,
) -> Box<generator::WorldGenerator> {
    get_world_gen_with_settings(seed, dimension, is_flat, flat_layers, flat_biome, None)
}

#[must_use]
pub fn get_world_gen_with_settings(
    seed: Seed,
    dimension: Dimension,
    is_flat: bool,
    flat_layers: Vec<generator::FlatLayer>,
    flat_biome: String,
    generator_settings: Option<&str>,
) -> Box<generator::WorldGenerator> {
    get_world_gen_with_all_settings(
        seed,
        dimension,
        is_flat,
        flat_layers,
        flat_biome,
        generator_settings,
        None,
        None,
    )
}

#[expect(clippy::too_many_arguments)]
#[must_use]
pub fn get_world_gen_with_all_settings(
    seed: Seed,
    dimension: Dimension,
    is_flat: bool,
    flat_layers: Vec<generator::FlatLayer>,
    flat_biome: String,
    generator_settings: Option<&str>,
    biome_source: Option<&crate::world_info::BiomeSource>,
    structure_overrides: Option<&[String]>,
) -> Box<generator::WorldGenerator> {
    if is_flat {
        Box::new(generator::WorldGenerator::Flat(Box::new(
            generator::flat::FlatGenerator::new(seed, dimension, flat_layers, flat_biome),
        )))
    } else {
        Box::new(generator::WorldGenerator::Noise(Box::new(
            VanillaGenerator::new_with_all_settings(
                seed,
                dimension,
                generator_settings,
                biome_source,
                structure_overrides,
            ),
        )))
    }
}

pub struct GlobalRandomConfig {
    pub seed: u64,
    pub legacy_random_source: bool,
    pub base_random_deriver: XoroshiroSplitter,
    aquifer_random_deriver: RandomDeriver,
    pub ore_random_deriver: RandomDeriver,
    /// Set by the generator for a biome source with its own feature numbering.
    pub feature_order: Option<std::sync::Arc<feature_order::FeatureOrder>>,
}

impl GlobalRandomConfig {
    #[must_use]
    pub fn new(seed: u64, legacy_random_source: bool) -> Self {
        let random_deriver = Xoroshiro::from_seed(seed).next_splitter();

        // vanilla `RandomState.getOrCreateRandomFactory`: from the world's random, legacy for the settings that ask for it
        let named = |name: &str| {
            if legacy_random_source {
                match LegacyRand::from_seed(seed).next_splitter() {
                    RandomDeriver::Legacy(root) => root.split_string(name).next_splitter(),
                    RandomDeriver::Xoroshiro(root) => {
                        RandomDeriver::Xoroshiro(root.split_string(name).next_splitter())
                    }
                }
            } else {
                RandomDeriver::Xoroshiro(random_deriver.split_string(name).next_splitter())
            }
        };
        let aquifer_deriver = named("minecraft:aquifer");
        let ore_deriver = named("minecraft:ore");
        Self {
            seed,
            legacy_random_source,
            base_random_deriver: random_deriver,
            aquifer_random_deriver: aquifer_deriver,
            ore_random_deriver: ore_deriver,
            feature_order: None,
        }
    }

    #[must_use]
    pub const fn seed(&self) -> u64 {
        self.seed
    }

    /// Vanilla `WorldGenRegion.random`: `randomState.getOrCreateRandomFactory("worldgen_region_random")` at the
    /// centre chunk's world position (y 0).
    #[must_use]
    pub fn worldgen_region_random(&self, chunk_x: i32, chunk_z: i32) -> RandomGenerator {
        const WORLDGEN_REGION_RANDOM: &str = "minecraft:worldgen_region_random";
        let (x, z) = (chunk_x << 4, chunk_z << 4);
        if self.legacy_random_source {
            let root = LegacyRand::from_seed(self.seed).next_splitter();
            let mut named = root.split_string(WORLDGEN_REGION_RANDOM);
            named.next_splitter().split_pos(x, 0, z)
        } else {
            let mut named = self
                .base_random_deriver
                .split_string(WORLDGEN_REGION_RANDOM);
            RandomGenerator::Xoroshiro(named.next_splitter().split_pos(x, 0, z))
        }
    }
}

pub mod section_coords {
    #[inline]
    #[must_use]
    pub const fn block_to_section(coord: i32) -> i32 {
        coord >> 4
    }

    #[must_use]
    pub const fn get_offset_pos(chunk_coord: i32, offset: i32) -> i32 {
        section_to_block(chunk_coord) + offset
    }

    #[inline]
    #[must_use]
    pub const fn section_to_block(coord: i32) -> i32 {
        coord << 4
    }
}

pub mod biome_coords {
    #[inline]
    #[must_use]
    pub const fn from_block(coord: i32) -> i32 {
        coord >> 2
    }

    #[inline]
    #[must_use]
    pub const fn to_block(coord: i32) -> i32 {
        coord << 2
    }

    #[inline]
    #[must_use]
    pub const fn from_chunk(coord: i32) -> i32 {
        coord << 2
    }

    #[inline]
    #[must_use]
    pub const fn to_chunk(coord: i32) -> i32 {
        coord >> 2
    }
}

#[derive(PartialEq, Eq)]
pub enum Direction {
    North,
    NorthEast,
    East,
    SouthEast,
    South,
    SouthWest,
    West,
    NorthWest,
}
