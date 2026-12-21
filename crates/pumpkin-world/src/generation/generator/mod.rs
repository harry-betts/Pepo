use pumpkin_data::BlockState;
use pumpkin_data::dimension::Dimension;
use pumpkin_data::material_rule::MaterialRule;
use pumpkin_data::noise_router::BaseNoiseRouters;
use pumpkin_data::noise_settings::NoiseSettings;

use super::noise::router::chunk_noise_router::ChunkVeinRouter;
use super::noise::router::density_volume::{DensityBuffer, DensityVolume};
use super::noise::router::proto_noise_router::{
    ProtoNoiseRouters, ProtoSurfaceEstimator, ProtoVeinRouter,
};
use crate::generation::proto_chunk::TerrainCache;
use crate::generation::{GlobalRandomConfig, Seed};

pub mod biome_finder;
pub mod structure_finder;

pub trait GeneratorInit {
    fn new(seed: Seed, dimension: Dimension) -> Self;
}

use pumpkin_data::structures::{StructureKeys, StructurePlacementCalculator, StructureSet};
use rustc_hash::{FxHashMap, FxHashSet};

use std::sync::Arc;

use crate::chunk_system::StagedChunkEnum;
use crate::generation::proto_chunk::ProtoChunk;

pub mod debug;
pub mod flat;

#[derive(Clone, Debug)]
pub struct FlatLayer {
    pub block: String,
    pub height: i32,
}

pub trait CustomChunkGenerator: Send + Sync {
    fn dimension(&self) -> &Dimension;
    fn seed(&self) -> u64;
    fn default_block(&self) -> &'static BlockState {
        pumpkin_data::Block::AIR.default_state
    }
    fn biome_mixer_seed(&self) -> i64 {
        0
    }
    fn global_structure_cache(
        &self,
    ) -> Option<&crate::generation::structure::placement::GlobalStructureCache> {
        None
    }

    fn step_to_biomes(&self, chunk: &mut ProtoChunk) {
        chunk.stage = StagedChunkEnum::Biomes;
    }

    fn step_to_noise(&self, chunk: &mut ProtoChunk) {
        chunk.stage = StagedChunkEnum::Noise;
    }

    fn step_to_surface(&self, chunk: &mut ProtoChunk) {
        chunk.stage = StagedChunkEnum::Surface;
    }

    fn step_to_carvers(&self, chunk: &mut ProtoChunk) {
        chunk.snapshot_wg_heightmaps();
        chunk.stage = StagedChunkEnum::Carvers;
    }

    fn step_to_features(
        &self,
        cache: &mut crate::chunk_system::generation_cache::Cache,
        _block_registry: &dyn crate::world::WorldPortalExt,
    ) {
        let mid = ((cache.size * cache.size) >> 1) as usize;
        cache.chunks[mid].get_proto_chunk_mut().stage = StagedChunkEnum::Features;
    }

    fn set_structure_starts(&self, _chunk: &mut ProtoChunk) {}
    fn set_structure_references(&self, _chunk: &mut ProtoChunk) {}
}

pub enum WorldGenerator {
    Noise(Box<VanillaGenerator>),
    Flat(Box<flat::FlatGenerator>),
    Custom(Arc<dyn CustomChunkGenerator>),
}

impl WorldGenerator {
    #[must_use]
    pub fn dimension(&self) -> &Dimension {
        match self {
            Self::Noise(noise_gen) => &noise_gen.dimension,
            Self::Flat(flat_gen) => &flat_gen.dimension,
            Self::Custom(custom_gen) => custom_gen.dimension(),
        }
    }

    #[must_use]
    pub fn seed(&self) -> u64 {
        match self {
            Self::Noise(noise_gen) => noise_gen.random_config.seed,
            Self::Flat(flat_gen) => flat_gen.seed,
            Self::Custom(custom_gen) => custom_gen.seed(),
        }
    }

    /// See [`VanillaGenerator::can_locate_structure`]. Other generators keep every structure.
    #[must_use]
    pub fn can_locate_structure(&self, set_index: usize, key: StructureKeys) -> bool {
        match self {
            Self::Noise(noise_gen) => noise_gen.can_locate_structure(set_index, key),
            Self::Flat(_) | Self::Custom(_) => true,
        }
    }

    /// Whether a piece of one of the `wanted` structures covers `pos`. Only noise worlds
    /// generate structures.
    #[must_use]
    pub fn has_structure_piece_at(
        &self,
        pos: pumpkin_util::math::position::BlockPos,
        wanted: &[StructureKeys],
    ) -> bool {
        match self {
            Self::Noise(noise_gen) => noise_gen.has_structure_piece_at(pos, wanted),
            Self::Flat(_) | Self::Custom(_) => false,
        }
    }

    #[must_use]
    pub fn global_structure_cache(
        &self,
    ) -> Option<&crate::generation::structure::placement::GlobalStructureCache> {
        match self {
            Self::Noise(noise_gen) => Some(&noise_gen.global_structure_cache),
            Self::Flat(_) => None,
            Self::Custom(custom_gen) => custom_gen.global_structure_cache(),
        }
    }

    #[must_use]
    pub fn find_spawn_position(&self) -> pumpkin_util::math::position::BlockPos {
        match self {
            Self::Noise(noise_gen) => noise_gen.find_spawn_position(),
            _ => pumpkin_util::math::position::BlockPos::ZERO,
        }
    }
}

pub struct VanillaGenerator {
    pub random_config: GlobalRandomConfig,
    pub base_router: ProtoNoiseRouters,
    pub dimension: Dimension,
    pub settings: &'static NoiseSettings,
    pub surface_rule: &'static MaterialRule,
    /// Vein routers of a data pack surface rule's `ore_vein` entries (empty for the built-in rules).
    pub ore_vein_routers: Box<[ProtoVeinRouter]>,
    /// The spawn search of data pack noise settings: the compiled density functions and their target ranges.
    spawn_search: Option<(
        Box<[ProtoVeinRouter]>,
        std::sync::Arc<crate::generation::pack::SpawnSearch>,
    )>,
    /// [`crate::generation::pack::GeneratorTables::unmatched_block`].
    pub unmatched_block: Option<pumpkin_data::BlockStateId>,
    /// [`crate::generation::pack::GeneratorTables::surface_rule_level`].
    pub surface_rule_level: Option<ProtoSurfaceEstimator>,
    pub biome_supplier: crate::biome::ActiveBiomeSupplier,
    pub biome_mixer_seed: i64,

    pub terrain_cache: TerrainCache,

    pub default_block: &'static BlockState,

    pub global_structure_cache: crate::generation::structure::placement::GlobalStructureCache,
    pub structure_calculator: StructurePlacementCalculator,
    pub structure_allowed_biomes: FxHashMap<usize, Vec<u16>>,
    pub enabled_structure_sets: FxHashSet<usize>,
    pub uniform_carvers: Option<&'static [&'static pumpkin_data::carver::CarverConfig]>,
    pub possible_biomes: FxHashSet<u16>,
}

impl VanillaGenerator {
    /// Whether `/locate` may look for `key` through the set at `set_index`, like vanilla
    /// `ChunkGeneratorStructureState.getPlacementsForStructure`: the set has to generate in
    /// this dimension and one of the structure's own biomes has to be possible here.
    #[must_use]
    pub fn can_locate_structure(&self, set_index: usize, key: StructureKeys) -> bool {
        self.enabled_structure_sets.contains(&set_index)
            && ProtoChunk::structure_biomes(key)
                .iter()
                .any(|biome| self.possible_biomes.contains(biome))
    }

    /// Whether a piece of one of the `wanted` structures covers `pos`.
    #[must_use]
    pub fn has_structure_piece_at(
        &self,
        pos: pumpkin_util::math::position::BlockPos,
        wanted: &[StructureKeys],
    ) -> bool {
        let dimension = &self.dimension;
        let bottom_y = dimension.min_y as i16;
        let shape = self
            .settings
            .shape
            .trim_height(bottom_y, (dimension.min_y + dimension.height) as u16);
        let min_y = i32::from(shape.min_y.max(bottom_y));
        let height = shape.height.min(dimension.height as u16);
        ProtoChunk::structure_references_in_chunk(
            self,
            pos.0.x >> 4,
            pos.0.z >> 4,
            min_y,
            height,
            |key| wanted.contains(&key),
        )
        .iter()
        .any(|(_, collector)| {
            collector
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .pieces
                .iter()
                .any(|piece| piece.bounding_box().contains_pos(&pos.0))
        })
    }

    /// Vanilla `SpawnTargetPoint.sampleFitness` of the best target at the column `x`, `z`.
    fn spawn_fitness(
        routers: &[ProtoVeinRouter],
        search: &crate::generation::pack::SpawnSearch,
        x: i32,
        z: i32,
    ) -> i64 {
        // sampled at the biome cell's corner
        let volume = DensityVolume::with_block_step(1, 1, 1, x & !3, 0, z & !3);
        let values: Vec<i64> = routers
            .iter()
            .map(|router| {
                let mut buffer = DensityBuffer::acquire(&volume);
                ChunkVeinRouter::generate(router).vein_toggle_volume(&mut buffer, &volume);
                (buffer[0] * 10000.0) as i64
            })
            .collect();
        search
            .targets
            .iter()
            .map(|ranges| {
                ranges
                    .iter()
                    .map(|(function, range)| {
                        let value = values.get(*function).copied().unwrap_or(0);
                        let distance = (range.min - value).max(value - range.max).max(0);
                        distance * distance
                    })
                    .sum()
            })
            .min()
            .unwrap_or(i64::MAX)
    }

    #[must_use]
    pub fn find_spawn_position(&self) -> pumpkin_util::math::position::BlockPos {
        if let Some((routers, search)) = &self.spawn_search {
            return crate::biome::position_finder::SpawnFinder::search(|x, z| {
                Self::spawn_fitness(routers, search, x, z)
            });
        }
        if self.settings.spawn_target.is_empty() {
            return pumpkin_util::math::position::BlockPos::ZERO;
        }
        let mut sampler =
            crate::generation::noise::router::multi_noise_sampler::MultiNoiseSampler::generate(
                &self.base_router.multi_noise,
            );
        crate::biome::position_finder::SpawnFinder::find_spawn_position(
            self.settings.spawn_target,
            &mut sampler,
        )
    }

    #[must_use]
    pub fn new_with_settings(
        seed: Seed,
        dimension: Dimension,
        settings_name: Option<&str>,
    ) -> Self {
        Self::new_with_all_settings(seed, dimension, settings_name, None, None)
    }

    #[must_use]
    pub fn new_with_all_settings(
        seed: Seed,
        dimension: Dimension,
        settings_name: Option<&str>,
        biome_source: Option<&crate::world_info::BiomeSource>,
        structure_overrides: Option<&[String]>,
    ) -> Self {
        let tables = pack_tables(&dimension, settings_name);
        Self::new_from(
            seed,
            dimension,
            settings_name,
            tables,
            biome_source,
            structure_overrides,
        )
    }

    /// A generator for the noise settings written inline in a data pack dimension.
    #[must_use]
    pub fn new_with_tables(
        seed: Seed,
        dimension: Dimension,
        tables: &std::sync::Arc<crate::generation::pack::GeneratorTables>,
        biome_source: Option<&crate::world_info::BiomeSource>,
        structure_overrides: Option<&[String]>,
    ) -> Self {
        Self::new_from(
            seed,
            dimension,
            None,
            Some(tables.clone()),
            biome_source,
            structure_overrides,
        )
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one flat sequence that follows vanilla's source"
    )]
    #[expect(
        clippy::needless_pass_by_value,
        reason = "the signature matches its siblings"
    )]
    fn new_from(
        seed: Seed,
        dimension: Dimension,
        settings_name: Option<&str>,
        tables: Option<std::sync::Arc<crate::generation::pack::GeneratorTables>>,
        biome_source: Option<&crate::world_info::BiomeSource>,
        structure_overrides: Option<&[String]>,
    ) -> Self {
        let (settings, surface_rule, base, vein_routers, noise_overrides) =
            tables.as_ref().map_or_else(
                || {
                    (
                        settings_name
                            .and_then(NoiseSettings::from_name)
                            .unwrap_or_else(|| NoiseSettings::from_dimension(&dimension)),
                        settings_name
                            .and_then(MaterialRule::from_name)
                            .unwrap_or_else(|| MaterialRule::from_dimension(&dimension)),
                        settings_name
                            .and_then(BaseNoiseRouters::from_name)
                            .unwrap_or_else(|| BaseNoiseRouters::from_dimension(&dimension)),
                        &[][..],
                        None,
                    )
                },
                |tables| {
                    (
                        tables.settings,
                        tables.surface_rule,
                        tables.routers,
                        tables.vein_routers,
                        Some(tables.noise_overrides.clone()),
                    )
                },
            );
        let biome_supplier =
            crate::biome::ActiveBiomeSupplier::from_biome_source(biome_source, &dimension);
        let mut random_config = GlobalRandomConfig::new(seed.0, settings.legacy_random_source);
        random_config.feature_order =
            crate::generation::feature_order::FeatureOrder::of_source(biome_source)
                .map(std::sync::Arc::new);
        let terrain_cache = TerrainCache::from_random_with(&random_config, &|parameters| {
            noise_overrides
                .as_ref()
                .and_then(|overrides| overrides.get(&parameters.id).copied())
                .unwrap_or(parameters)
        });

        let default_block = settings.default_block;
        let base_router = ProtoNoiseRouters::generate(base, &random_config);
        let ore_vein_routers = vein_routers
            .iter()
            .map(|router| ProtoNoiseRouters::generate_vein(router, &random_config))
            .collect();
        let biome_mixer_seed = crate::biome::hash_seed(seed.0);
        let spawn_search = tables
            .as_ref()
            .and_then(|tables| tables.spawn.clone())
            .map(|search| {
                let routers = search
                    .functions
                    .iter()
                    .map(|router| ProtoNoiseRouters::generate_vein(router, &random_config))
                    .collect();
                (routers, search)
            });

        let mut structure_allowed_biomes = FxHashMap::default();
        for (i, set) in StructureSet::ALL.iter().enumerate() {
            structure_allowed_biomes.insert(
                i,
                crate::generation::proto_chunk::ProtoChunk::get_allowed_biomes(set),
            );
        }

        let possible_biomes = biome_supplier.possible_biomes();
        let uniform_carvers = {
            let mut iter = possible_biomes
                .iter()
                .filter_map(|&id| pumpkin_data::chunk::Biome::from_id(id as u8).map(|b| b.carvers));
            iter.next().map_or(Some(&[][..]), |first| {
                iter.all(|carvers| {
                    std::ptr::eq(first, carvers)
                        || (first.len() == carvers.len()
                            && first
                                .iter()
                                .zip(carvers.iter())
                                .all(|(&a, &b)| std::ptr::eq(a, b)))
                })
                .then_some(first)
            })
        };
        let enabled_structure_sets = StructureSet::NAMES
            .iter()
            .enumerate()
            .filter_map(|(index, &name)| {
                let has_biomes = structure_allowed_biomes[&index]
                    .iter()
                    .any(|biome| possible_biomes.contains(biome));
                let selected = structure_overrides.is_none_or(|overrides| {
                    overrides
                        .iter()
                        .any(|value| value.strip_prefix("minecraft:").unwrap_or(value) == name)
                });
                (has_biomes && selected).then_some(index)
            })
            .collect();

        let global_structure_cache = if dimension.same_type_as(&Dimension::OVERWORLD) {
            let pumpkin_data::structures::StructurePlacementType::ConcentricRings(rings) =
                &StructureSet::STRONGHOLDS.placement.placement_type
            else {
                unreachable!()
            };
            crate::generation::structure::placement::GlobalStructureCache::with_background_strongholds(
                seed.0 as i64,
                rings,
                &base_router.multi_noise,
            )
        } else {
            crate::generation::structure::placement::GlobalStructureCache::new()
        };

        let surface_rule_level = tables
            .as_ref()
            .and_then(|tables| tables.surface_rule_level)
            .map(|level| ProtoNoiseRouters::generate_surface(level, &random_config));

        Self {
            surface_rule_level,
            random_config,
            base_router,
            dimension,
            settings,
            surface_rule,
            ore_vein_routers,
            spawn_search,
            unmatched_block: tables.as_ref().and_then(|tables| tables.unmatched_block),
            biome_supplier,
            biome_mixer_seed,
            terrain_cache,
            default_block,
            global_structure_cache,
            structure_calculator: StructurePlacementCalculator::new(seed.0 as i64),
            structure_allowed_biomes,
            enabled_structure_sets,
            uniform_carvers,
            possible_biomes,
        }
    }
}

impl GeneratorInit for VanillaGenerator {
    fn new(seed: Seed, dimension: Dimension) -> Self {
        Self::new_with_settings(seed, dimension, None)
    }
}

/// The run time tables for `settings_name` (or the dimension's own noise settings) when a data pack defines them, or
/// overrides something vanilla's are made of. A pack that does not load keeps the built-in tables.
fn pack_tables(
    dimension: &Dimension,
    settings_name: Option<&str>,
) -> Option<std::sync::Arc<crate::generation::pack::GeneratorTables>> {
    let pack = crate::generation::pack::active()?;
    let id = settings_name.map_or_else(
        || {
            if dimension.same_type_as(&Dimension::OVERWORLD) {
                "minecraft:overworld".to_owned()
            } else if dimension.same_type_as(&Dimension::THE_NETHER) {
                "minecraft:nether".to_owned()
            } else {
                "minecraft:end".to_owned()
            }
        },
        crate::generation::pack::full_id,
    );
    let built_in = NoiseSettings::from_name(&id).is_some() && id.starts_with("minecraft:");
    if built_in && !pack.overrides_vanilla() {
        return None;
    }
    match pack.tables_for_id(&id) {
        Ok(tables) => (!built_in || tables.uses_pack).then(|| {
            tracing::info!("Noise settings {id} come from the data packs");
            tables
        }),
        Err(error) => {
            tracing::error!("Noise settings {id} from the data packs do not load: {error}");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vanilla_generator_settings() {
        let seed = Seed(42);

        // Default overworld
        let default_gen = VanillaGenerator::new_with_settings(seed, Dimension::OVERWORLD, None);
        assert_eq!(*default_gen.settings, NoiseSettings::OVERWORLD);

        // Amplified preset
        let amplified_gen = VanillaGenerator::new_with_settings(
            seed,
            Dimension::OVERWORLD,
            Some("minecraft:amplified"),
        );
        assert_eq!(*amplified_gen.settings, NoiseSettings::AMPLIFIED);

        // Large biomes preset
        let large_biomes_gen = VanillaGenerator::new_with_settings(
            seed,
            Dimension::OVERWORLD,
            Some("minecraft:large_biomes"),
        );
        assert_eq!(*large_biomes_gen.settings, NoiseSettings::LARGE_BIOMES);

        // Nether
        let nether_gen = VanillaGenerator::new_with_settings(
            seed,
            Dimension::THE_NETHER,
            Some("minecraft:nether"),
        );
        assert_eq!(*nether_gen.settings, NoiseSettings::NETHER);

        // End
        let end_gen =
            VanillaGenerator::new_with_settings(seed, Dimension::THE_END, Some("minecraft:end"));
        assert_eq!(*end_gen.settings, NoiseSettings::END);
    }

    #[test]
    fn vanilla_generator_structure_overrides() {
        let seed = Seed(42);

        // Default biome source keeps only compatible structure sets.
        let all_gen =
            VanillaGenerator::new_with_all_settings(seed, Dimension::OVERWORLD, None, None, None);
        assert!(!all_gen.enabled_structure_sets.is_empty());

        // Overrides with villages only
        let village_overrides = vec!["minecraft:villages".to_string()];
        let filtered_gen = VanillaGenerator::new_with_all_settings(
            seed,
            Dimension::OVERWORLD,
            None,
            None,
            Some(&village_overrides),
        );
        let enabled = filtered_gen.enabled_structure_sets;
        let village_idx = StructureSet::NAMES
            .iter()
            .position(|&n| n == "villages")
            .unwrap();
        let mineshaft_idx = StructureSet::NAMES
            .iter()
            .position(|&n| n == "mineshafts")
            .unwrap();
        assert!(enabled.contains(&village_idx));
        assert!(!enabled.contains(&mineshaft_idx));

        let void_source = crate::world_info::BiomeSource::Fixed {
            biome: "minecraft:the_void".to_string(),
            biome_type: "minecraft:fixed".to_string(),
        };
        let void_gen = VanillaGenerator::new_with_all_settings(
            seed,
            Dimension::OVERWORLD,
            None,
            Some(&void_source),
            Some(&village_overrides),
        );
        assert!(void_gen.enabled_structure_sets.is_empty());
    }

    #[test]
    fn other_dimensions_do_not_calculate_overworld_strongholds() {
        for dimension in [Dimension::THE_NETHER, Dimension::THE_END] {
            let generator = VanillaGenerator::new(Seed(42), dimension);
            let world_gen = WorldGenerator::Noise(Box::new(generator));
            let mut chunk = ProtoChunk::new(0, 0, &world_gen);
            let WorldGenerator::Noise(generator) = &world_gen else {
                unreachable!()
            };
            chunk.step_to_biomes(generator);
            chunk.set_structure_starts(generator);
            chunk.set_structure_references(generator);
            assert!(
                generator
                    .global_structure_cache
                    .get_stronghold_chunks()
                    .is_empty()
            );
        }
    }

    #[test]
    fn vanilla_generator_fixed_biome_source() {
        use crate::biome::BiomeSupplier;

        let seed = Seed(42);
        let biome_source = crate::world_info::BiomeSource::Fixed {
            biome: "minecraft:desert".to_string(),
            biome_type: "minecraft:fixed".to_string(),
        };

        let desert_gen = VanillaGenerator::new_with_all_settings(
            seed,
            Dimension::OVERWORLD,
            None,
            Some(&biome_source),
            None,
        );

        let mut sampler =
            crate::generation::noise::router::multi_noise_sampler::MultiNoiseSampler::generate(
                &desert_gen.base_router.multi_noise,
            );
        let sampled_biome = desert_gen.biome_supplier.biome(0, 64, 0, &mut sampler);
        assert_eq!(sampled_biome.registry_id, "desert");
    }
}
