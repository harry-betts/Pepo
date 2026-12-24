use crate::generation::structure::placement::GlobalStructureCache;
use pumpkin_util::random::RandomDeriver;
use std::collections::HashSet;
use std::sync::{Arc, LazyLock, Mutex};

use pumpkin_data::block_properties::is_air;
use pumpkin_data::chunk::DoublePerlinNoiseParameters;
use pumpkin_data::fluid::{Fluid, FluidState};
use pumpkin_data::structures::{
    Structure, StructureKeys, StructurePlacementType, StructureSet, WeightedEntry,
};
use pumpkin_data::tag::RegistryKey;
use pumpkin_data::{Block, BlockState, block_properties::blocks_movement, chunk::Biome};
use pumpkin_data::{BlockId, BlockStateId, tag};
use pumpkin_util::random::{RandomImpl, get_large_feature_seed, legacy_rand::LegacyRand};
use pumpkin_util::{
    HeightMap,
    math::{block_box::BlockBox, position::BlockPos, vector3::Vector3},
    random::{RandomGenerator, get_decorator_seed, worldgen_random::WorldgenRandom},
};
use rustc_hash::FxHashMap;

use super::{
    GlobalRandomConfig, biome_coords,
    blender::{Blender, BlenderImpl},
    feature::placed_features::placed_feature,
    feature_order::select_features,
    noise::router::{
        multi_noise_sampler::MultiNoiseSampler, proto_noise_router::DoublePerlinNoiseBuilder,
        surface_height_sampler::SurfaceHeightEstimateSampler,
    },
    positions::chunk_pos::{start_block_x, start_block_z},
    section_coords,
    surface::{
        DensityVeins, MaterialRuleContext, VeinContext, estimate_surface_height,
        terrain::SurfaceTerrainBuilder,
    },
};
use crate::biome::BiomeSupplier;
use crate::chunk::format::LightContainer;
use crate::chunk::palette::BlockPalette;
use crate::chunk::{ChunkData, ChunkHeightmapType, ChunkLight};
use crate::chunk_system::{StagedChunkEnum, generation_cache::SurfaceBiomeNeighborhood};
use crate::generation::height_limit::HeightLimitView;
use crate::generation::noise::aquifer_sampler::{FluidLevel, FluidLevelSamplerImpl};
use crate::generation::noise::perlin::DoublePerlinNoiseSampler;
use crate::generation::noise::router::{
    chunk_noise_router::ChunkVeinRouter,
    density_volume::{DensityBuffer, DensityVolume},
    surface_height_sampler::SurfaceHeightSamplerBuilderOptions,
};
use crate::generation::noise::{CHUNK_DIM, ChunkNoiseGenerator, LAVA_BLOCK, WATER_BLOCK};
use crate::generation::section_coords::section_to_block;
use crate::generation::structure::lazily_generate_structure;
use crate::generation::structure::placement::should_generate_structure;
use crate::generation::structure::structures::{
    StructureGeneratorContext, StructureInstance, StructurePiecesCollector, create_chunk_random,
};
use crate::generation::surface::rule::try_apply_material_rule;
use crate::{
    chunk::CHUNK_AREA,
    generation::{biome, positions::chunk_pos},
    world::{BlockAccessor, WorldPortalExt},
};
use pumpkin_data::tag::get_tag_ids;
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_nbt::tag::NbtTag;

use crate::generation::structure::template::BlockPlacer;
use crate::tick::{ScheduledTick, TickPriority};

/// Vanilla `WorldGenLevel.scheduleTick` of the fluid at `pos` (of the fluid block `state`, or water in a waterlogged
/// one); a fluid placed without it never flows.
pub fn schedule_placed_fluid<T: GenerationCache>(
    cache: &mut T,
    pos: &Vector3<i32>,
    state: BlockStateId,
) {
    let fluid = if state.is_waterlogged() {
        &Fluid::WATER
    } else {
        match state.to_block_id() {
            pumpkin_data::BlockId::WATER => &Fluid::WATER,
            pumpkin_data::BlockId::LAVA => &Fluid::LAVA,
            _ => return,
        }
    };
    if let Some(chunk) = cache.get_chunk_mut(pos.x >> 4, pos.z >> 4) {
        chunk.schedule_fluid_tick(pos.x, pos.y, pos.z, fluid);
    }
}

pub trait GenerationCache: HeightLimitView + BlockAccessor {
    fn get_center_chunk_mut(&mut self) -> &mut ProtoChunk;
    fn get_center_chunk(&self) -> &ProtoChunk;

    fn get_chunk_mut(&mut self, chunk_x: i32, chunk_z: i32) -> Option<&mut ProtoChunk>;
    fn get_chunk(&self, chunk_x: i32, chunk_z: i32) -> Option<&ProtoChunk>;

    fn try_get_proto_chunk(&self, chunk_x: i32, chunk_z: i32) -> Option<&ProtoChunk>;
    /// Adds the biomes of an already finished neighbour chunk (old terrain) that are not in `biomes` yet.
    fn add_level_chunk_biomes(&self, _chunk_x: i32, _chunk_z: i32, _biomes: &mut Vec<u8>) {}

    fn get_block_state(&self, pos: &Vector3<i32>) -> BlockStateId;
    fn get_fluid_and_fluid_state(&self, position: &Vector3<i32>) -> (Fluid, FluidState);
    fn set_block_state(&mut self, pos: &Vector3<i32>, block_state: &BlockState);
    /// Vanilla `OreFeature` writes through `BulkSectionAccess`, which takes the section straight from
    /// `ChunkAccess.getSection`: for an already-full neighbour that is `ImposterProtoChunk.getSections()`, i.e. the
    /// wrapped `LevelChunk`'s real sections, so ore blobs DO reach into finished (e.g. old-terrain) chunks even though
    /// `setBlockState` on the imposter is a no-op. Caches without finished neighbours just use `set_block_state`.
    fn set_block_state_bulk_section(&mut self, pos: &Vector3<i32>, block_state: &BlockState) {
        self.set_block_state(pos, block_state);
    }
    fn add_block_entity(&mut self, pos: &Vector3<i32>, nbt: NbtCompound);
    fn top_motion_blocking_block_height_exclusive(&self, x: i32, z: i32) -> i32;
    fn top_motion_blocking_block_no_leaves_height_exclusive(&self, x: i32, z: i32) -> i32;
    fn get_top_y(&self, heightmap: &HeightMap, x: i32, z: i32) -> i32;
    fn top_block_height_exclusive(&self, x: i32, z: i32) -> i32;
    fn ocean_floor_height_exclusive(&self, x: i32, z: i32) -> i32;
    fn top_block_wg_height_exclusive(&self, x: i32, z: i32) -> i32 {
        self.get_top_y(&HeightMap::WorldSurfaceWg, x, z)
    }
    fn ocean_floor_wg_height_exclusive(&self, x: i32, z: i32) -> i32 {
        self.get_top_y(&HeightMap::OceanFloorWg, x, z)
    }
    fn is_air(&self, local_pos: &Vector3<i32>) -> bool;
    fn get_biome_for_terrain_gen(&self, x: i32, y: i32, z: i32) -> &'static Biome;
    fn get_blending_data(
        &self,
        chunk_x: i32,
        chunk_z: i32,
    ) -> Option<&crate::generation::blender::blending_data::BlendingData>;
    fn get_sea_level(&self) -> i32 {
        self.get_center_chunk().get_sea_level()
    }
    /// Vanilla `StructureTemplate.updateShapeAtEdge` runs `BlockState.updateShape` for both blocks of every edge pair of
    /// a tree's shape. Caches that write into a live world record the pair here so the world's real shape updates (leaf
    /// distance ticks and vine cascades) run for it. Returns `true` when the cache takes over the update (the generation
    /// code then skips its own block-state-only vine handling for this pair).
    fn note_shape_edge(
        &mut self,
        _pos: BlockPos,
        _direction: pumpkin_data::BlockDirection,
    ) -> bool {
        false
    }
}

/// Parity-lab debugging aid: when the environment variable `PUMPKIN_PARITY_ONLY_FEATURES` is set to a
/// comma separated list of placed-feature names, only those features are generated (all others are
/// skipped, but feature indices / decoration seeds stay untouched). The vanilla oracle side
/// (`tools/parity/vanilla_world.py`, env `PARITY_ONLY_FEATURES`) turns every other placed feature into a
/// no-op through a datapack, which isolates single features from cross-feature interference.
static DEBUG_ONLY_FEATURES: LazyLock<Option<HashSet<String>>> = LazyLock::new(|| {
    std::env::var("PUMPKIN_PARITY_ONLY_FEATURES").ok().map(|v| {
        v.split(',')
            .map(|n| n.trim().trim_start_matches("minecraft:").to_string())
            .filter(|n| !n.is_empty())
            .collect()
    })
});

const AIR_BLOCK: Block = Block::AIR;

pub struct StandardChunkFluidLevelSampler {
    top_fluid: FluidLevel,
    bottom_fluid: FluidLevel,
    bottom_y: i32,
}

impl StandardChunkFluidLevelSampler {
    #[must_use]
    pub fn new(top_fluid: FluidLevel, bottom_fluid: FluidLevel) -> Self {
        let bottom_y = top_fluid
            .max_y_exclusive()
            .min(bottom_fluid.max_y_exclusive());
        Self {
            top_fluid,
            bottom_fluid,
            bottom_y,
        }
    }
}

impl FluidLevelSamplerImpl for StandardChunkFluidLevelSampler {
    fn get_fluid_level(&self, _x: i32, y: i32, _z: i32) -> &FluidLevel {
        if y < self.bottom_y {
            &self.bottom_fluid
        } else {
            &self.top_fluid
        }
    }
}

const DIMENSION_MIN_Y: i32 = -2032;
const WAY_BELOW_MIN_Y: i32 = DIMENSION_MIN_Y << 4;

pub struct ProtoChunk {
    pub x: i32,
    pub z: i32,
    pub default_block: &'static BlockState,
    biome_mixer_seed: i64,
    /// The level seed (vanilla `WorldGenLevel.getSeed()`), for features that derive state from it.
    pub world_seed: i64,
    pub(crate) flat_block_map: crate::generation::proto_blocks::ProtoBlocks,
    pub flat_biome_map: Box<[u8]>,
    pub flat_surface_height_map: [i16; CHUNK_AREA],
    pub flat_ocean_floor_height_map: [i16; CHUNK_AREA],
    pub flat_surface_wg_height_map: [i16; CHUNK_AREA],
    pub flat_ocean_floor_wg_height_map: [i16; CHUNK_AREA],
    pub flat_motion_blocking_height_map: [i16; CHUNK_AREA],
    pub flat_motion_blocking_no_leaves_height_map: [i16; CHUNK_AREA],
    pub(crate) structure_starts: FxHashMap<StructureKeys, StructureInstance>,
    pub(crate) structure_references: Vec<(StructureKeys, Arc<Mutex<StructurePiecesCollector>>)>,

    height: u16,
    bottom_y: i16,
    generation_height: u16,
    generation_bottom_y: i16,
    sea_level: i32,
    pub stage: StagedChunkEnum,
    pub light: ChunkLight,
    pub blending_data: Option<crate::generation::blender::blending_data::BlendingData>,
    /// Old-terrain blender for the stage about to run (set by the chunk system right before the `Biomes` /
    /// `Noise` stages when old chunks with `blending_data` are nearby; never saved).
    pub blender: Option<Arc<Blender>>,
    /// Set once the `Noise` stage found no old chunk nearby, so `Surface` / `Carvers` skip the blender lookup.
    pub no_old_neighbours: bool,
    pub pending_block_entities: Vec<NbtCompound>,
    pending_structure_entities: Vec<NbtCompound>,
    /// Set by the `Spawn` stage when the level still has to run chunk generation mob spawning for this chunk.
    pub pending_mob_spawn: bool,
    pub fluid_ticks: Vec<ScheduledTick<&'static Fluid>>,
    /// Block ticks scheduled during generation (vanilla `ProtoChunk.getBlockTicks()`), handed to the level chunk.
    pub block_ticks: Vec<ScheduledTick<&'static Block>>,
    /// Positions to post-process when the chunk starts ticking (vanilla `ChunkAccess.postProcessing`, one `ShortList`
    /// per section): `section_index << 16 | ProtoChunk.packOffsetCoordinates` per entry, in marking order.
    pub post_processing: Vec<u32>,
    pub(crate) surface_height_cache: FxHashMap<u64, i32>,
    pub(crate) aquifer_sampler:
        Option<Box<crate::generation::noise::aquifer_sampler::WorldAquiferSampler>>,
    /// Heights of columns outside this chunk for [`Self::get_top_y`] (a scratch chunk of `/place structure` stands
    /// in for the real level, where pieces read the heightmaps of the neighbouring chunks too).
    pub neighbour_heights: Option<NeighbourHeights>,
    /// Vanilla `WorldGenRegion.getRandom()` while this chunk's features and structures are placed: one random per
    /// decoration region, shared by every feature and structure piece that asks the level for its random.
    pub(crate) region_random: Option<RandomGenerator>,
    /// A decoration that other chunks still have to apply (see [`crate::generation::decoration`]): restored from the
    /// chunk file when the chunk is loaded, filled in by the chunk system right before the chunk is saved.
    pub decoration_spill: Option<Arc<super::decoration::Decoration>>,
    /// Heights of the 3x3 area as the carvers left them (set on the centre chunk of a decoration run): structure
    /// pieces whose placement is fixed by the first chunk that places them read these, so the outcome does not
    /// depend on which chunk that is.
    pub pristine_heights: Option<Arc<PristineHeights>>,
    /// Set on the centre chunk of a decoration run: collects the indices of the cells its structure pieces write
    /// (see [`crate::generation::decoration::TargetDelta::structure`]).
    pub(crate) structure_cells: Option<Vec<u32>>,
    /// Set for a finished chunk that only goes through the stages again to be lit (stored light missing): the chunk
    /// itself, which is what comes out again, with the new light. Nothing generation recomputes replaces its data.
    pub relight_of: Option<Arc<crate::chunk::ChunkData>>,
}

/// The heightmaps of the nine chunks around a decorating chunk, before the run.
pub struct PristineHeights {
    min_chunk_x: i32,
    min_chunk_z: i32,
    /// `surface, ocean floor, surface wg, ocean floor wg, motion blocking, motion blocking no leaves` per chunk,
    /// `(chunk x - min) * 3 + (chunk z - min)` order.
    chunks: [[[i16; CHUNK_AREA]; 6]; 9],
}

impl PristineHeights {
    #[must_use]
    pub fn new(centre_x: i32, centre_z: i32, chunks: [Option<&ProtoChunk>; 9]) -> Self {
        Self {
            min_chunk_x: centre_x - 1,
            min_chunk_z: centre_z - 1,
            chunks: std::array::from_fn(|i| {
                chunks[i].map_or([[i16::MIN; CHUNK_AREA]; 6], |c| {
                    [
                        c.flat_surface_height_map,
                        c.flat_ocean_floor_height_map,
                        c.flat_surface_wg_height_map,
                        c.flat_ocean_floor_wg_height_map,
                        c.flat_motion_blocking_height_map,
                        c.flat_motion_blocking_no_leaves_height_map,
                    ]
                })
            }),
        }
    }

    /// Exclusive top height of a column (like [`ProtoChunk::get_top_y`]) when it lies in the 3x3 area.
    #[must_use]
    pub fn get(&self, heightmap: &HeightMap, x: i32, z: i32) -> Option<i32> {
        let dx = (x >> 4) - self.min_chunk_x;
        let dz = (z >> 4) - self.min_chunk_z;
        if !(0..3).contains(&dx) || !(0..3).contains(&dz) {
            return None;
        }
        let which = match heightmap {
            HeightMap::WorldSurface => 0,
            HeightMap::OceanFloor => 1,
            HeightMap::WorldSurfaceWg => 2,
            HeightMap::OceanFloorWg => 3,
            HeightMap::MotionBlocking => 4,
            HeightMap::MotionBlockingNoLeaves => 5,
        };
        let value = self.chunks[(dx * 3 + dz) as usize][which]
            [ProtoChunk::local_position_to_height_map_index(x & 15, z & 15)];
        (value != i16::MIN).then_some(i32::from(value) + 1)
    }
}

/// Height lookup for columns that lie outside a [`ProtoChunk`] (exclusive heights, like [`ProtoChunk::get_top_y`]).
pub type NeighbourHeights = Arc<dyn Fn(&HeightMap, i32, i32) -> i32 + Send + Sync>;

pub struct TerrainCache {
    pub terrain_builder: SurfaceTerrainBuilder,
    pub surface_noise: DoublePerlinNoiseSampler,
    pub secondary_noise: DoublePerlinNoiseSampler,
}

impl TerrainCache {
    #[must_use]
    pub fn from_random(random_config: &GlobalRandomConfig) -> Self {
        Self::from_random_with(random_config, &|parameters| parameters)
    }

    /// `noise` replaces a vanilla noise a data pack overrides.
    #[must_use]
    pub fn from_random_with(
        random_config: &GlobalRandomConfig,
        noise: &dyn Fn(
            &'static DoublePerlinNoiseParameters,
        ) -> &'static DoublePerlinNoiseParameters,
    ) -> Self {
        let random = &random_config.base_random_deriver;
        let terrain_builder = SurfaceTerrainBuilder::new_with(random, noise);
        let surface_noise = DoublePerlinNoiseBuilder::get_noise_sampler(
            &random_config.base_random_deriver,
            random_config.legacy_random_source,
            random_config.seed,
            noise(&DoublePerlinNoiseParameters::SURFACE),
        );
        let secondary_noise = DoublePerlinNoiseBuilder::get_noise_sampler(
            &random_config.base_random_deriver,
            random_config.legacy_random_source,
            random_config.seed,
            noise(&DoublePerlinNoiseParameters::SURFACE_SECONDARY),
        );
        Self {
            terrain_builder,
            surface_noise,
            secondary_noise,
        }
    }
}

impl ProtoChunk {
    /// Folds the flat block cubes touched by the last stage into palette form (see `ProtoBlocks`) and
    /// releases spare capacity. Called when a generation task hands its chunks back, so chunks that wait
    /// as neighbours of the generation front cost a fraction of a flat 16-bit map.
    pub fn compact(&mut self) {
        self.flat_block_map.compact();
        self.pending_block_entities.shrink_to_fit();
        self.fluid_ticks.shrink_to_fit();
        self.block_ticks.shrink_to_fit();
        self.post_processing.shrink_to_fit();
        if self.stage >= StagedChunkEnum::Lighting {
            self.light.compact();
        }
        if self.stage >= StagedChunkEnum::Carvers {
            // Only the noise and surface steps and the carvers read these.
            self.surface_height_cache = FxHashMap::default();
            self.aquifer_sampler = None;
        }
    }

    /// A working copy for [`crate::generation::decoration`]: block storage is shared copy-on-write, everything else is
    /// copied. Nothing a decoration run writes into the copy reaches this chunk.
    #[must_use]
    pub fn clone_for_decoration(&self) -> Self {
        Self {
            x: self.x,
            z: self.z,
            default_block: self.default_block,
            biome_mixer_seed: self.biome_mixer_seed,
            world_seed: self.world_seed,
            flat_block_map: self.flat_block_map.clone(),
            flat_biome_map: self.flat_biome_map.clone(),
            flat_surface_height_map: self.flat_surface_height_map,
            flat_ocean_floor_height_map: self.flat_ocean_floor_height_map,
            flat_surface_wg_height_map: self.flat_surface_wg_height_map,
            flat_ocean_floor_wg_height_map: self.flat_ocean_floor_wg_height_map,
            flat_motion_blocking_height_map: self.flat_motion_blocking_height_map,
            flat_motion_blocking_no_leaves_height_map: self
                .flat_motion_blocking_no_leaves_height_map,
            structure_starts: self.structure_starts.clone(),
            structure_references: self.structure_references.clone(),
            height: self.height,
            bottom_y: self.bottom_y,
            generation_height: self.generation_height,
            generation_bottom_y: self.generation_bottom_y,
            sea_level: self.sea_level,
            stage: self.stage,
            light: self.light.clone(),
            blending_data: self.blending_data.clone(),
            blender: None,
            no_old_neighbours: self.no_old_neighbours,
            pending_block_entities: self.pending_block_entities.clone(),
            pending_structure_entities: self.pending_structure_entities.clone(),
            pending_mob_spawn: self.pending_mob_spawn,
            relight_of: self.relight_of.clone(),
            fluid_ticks: self.fluid_ticks.clone(),
            block_ticks: self.block_ticks.clone(),
            post_processing: self.post_processing.clone(),
            surface_height_cache: FxHashMap::default(),
            aquifer_sampler: None,
            neighbour_heights: self.neighbour_heights.clone(),
            region_random: None,
            decoration_spill: None,
            pristine_heights: None,
            structure_cells: None,
        }
    }

    /// Hashes of what a decoration run reads from this chunk, one per part (debugging aid of
    /// `PUMPKIN_TRACE_DECORATION`): blocks, biomes, six heightmaps, structure starts and references.
    #[must_use]
    pub fn debug_hash_parts(&self) -> Vec<u64> {
        use std::hash::{Hash, Hasher};
        let hash = |f: &dyn Fn(&mut std::collections::hash_map::DefaultHasher)| {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            f(&mut h);
            h.finish()
        };
        vec![
            hash(&|h| {
                for i in 0..self.flat_block_map.populated_len() {
                    self.flat_block_map.get(i).as_u16().hash(h);
                }
            }),
            hash(&|h| self.flat_biome_map.hash(h)),
            hash(&|h| self.flat_surface_height_map.hash(h)),
            hash(&|h| self.flat_ocean_floor_height_map.hash(h)),
            hash(&|h| self.flat_surface_wg_height_map.hash(h)),
            hash(&|h| self.flat_ocean_floor_wg_height_map.hash(h)),
            hash(&|h| self.flat_motion_blocking_height_map.hash(h)),
            hash(&|h| self.flat_motion_blocking_no_leaves_height_map.hash(h)),
            self.structure_starts.len() as u64,
            self.structure_references.len() as u64,
        ]
    }

    pub(crate) const fn pending_structure_entities_len(&self) -> usize {
        self.pending_structure_entities.len()
    }

    pub(crate) fn pending_structure_entities_since(&self, from: usize) -> Vec<NbtCompound> {
        self.pending_structure_entities[from.min(self.pending_structure_entities.len())..].to_vec()
    }

    pub(crate) fn extend_pending_structure_entities(&mut self, entities: &[NbtCompound]) {
        self.pending_structure_entities
            .extend(entities.iter().cloned());
    }

    /// Sets a block by its [`ProtoBlocks`](crate::generation::proto_blocks::ProtoBlocks) index (the inverse of
    /// `local_pos_to_block_index`), updating the heightmaps like [`Self::set_block_state`].
    pub(crate) fn set_block_state_by_index(&mut self, index: usize, state: BlockStateId) {
        let section = index / BlockPalette::VOLUME;
        let rest = index % BlockPalette::VOLUME;
        let local_x = (rest / CHUNK_AREA) as i32;
        let local_y = (section * 16 + (rest / CHUNK_DIM as usize) % 16) as i32;
        let local_z = (rest % CHUNK_DIM as usize) as i32;
        let y = local_y + i32::from(self.bottom_y());
        self.set_block_state(
            (self.x << 4) + local_x,
            y,
            (self.z << 4) + local_z,
            state.to_state(),
        );
    }

    /// The block index of a pending block entity, if it lies in the height of the chunk.
    pub(crate) fn block_entity_index(&self, nbt: &NbtCompound) -> Option<u32> {
        let (x, y, z) = (nbt.get_int("x")?, nbt.get_int("y")?, nbt.get_int("z")?);
        let local_y = y - i32::from(self.bottom_y());
        (0..i32::from(self.height()))
            .contains(&local_y)
            .then(|| Self::local_pos_to_block_index(x & 15, local_y, z & 15) as u32)
    }

    #[must_use]
    pub const fn get_sea_level(&self) -> i32 {
        self.sea_level
    }

    #[cfg(test)]
    pub(crate) fn has_structure(&self, key: StructureKeys) -> bool {
        self.structure_starts.contains_key(&key)
            || self.structure_references.iter().any(|(k, _)| *k == key)
    }

    #[must_use]
    pub fn new(x: i32, z: i32, generator: &super::generator::WorldGenerator) -> Self {
        let dimension = generator.dimension();
        let height = dimension.height as u16;
        let bottom_y = dimension.min_y as i16;
        let section_count = (height as usize) / 16;

        let (generation_height, generation_bottom_y, sea_level) = match generator {
            super::generator::WorldGenerator::Noise(noise_gen) => {
                let shape = noise_gen
                    .settings
                    .shape
                    .trim_height(bottom_y, (dimension.min_y + dimension.height) as u16);
                (shape.height, shape.min_y, noise_gen.settings.sea_level)
            }
            super::generator::WorldGenerator::Flat(_)
            | super::generator::WorldGenerator::Custom(_) => (height, bottom_y, 63),
        };

        let default_block = match generator {
            super::generator::WorldGenerator::Noise(noise_gen) => noise_gen.default_block,
            super::generator::WorldGenerator::Flat(_) => Block::AIR.default_state,
            super::generator::WorldGenerator::Custom(custom_gen) => custom_gen.default_block(),
        };
        let biome_mixer_seed = match generator {
            super::generator::WorldGenerator::Noise(noise_gen) => noise_gen.biome_mixer_seed,
            super::generator::WorldGenerator::Flat(flat_gen) => {
                crate::biome::hash_seed(flat_gen.seed)
            }
            super::generator::WorldGenerator::Custom(custom_gen) => custom_gen.biome_mixer_seed(),
        };

        let world_seed = match generator {
            super::generator::WorldGenerator::Noise(noise_gen) => {
                noise_gen.random_config.seed as i64
            }
            super::generator::WorldGenerator::Flat(flat_gen) => flat_gen.seed as i64,
            super::generator::WorldGenerator::Custom(_) => 0,
        };

        let default_heightmap = [bottom_y - 1; CHUNK_AREA];
        let unprimed_wg_heightmap = [i16::MIN; CHUNK_AREA];
        Self {
            x,
            z,
            default_block,
            biome_mixer_seed,
            world_seed,
            flat_block_map: crate::generation::proto_blocks::ProtoBlocks::new(),
            flat_biome_map: vec![
                Biome::PLAINS.id;
                biome_coords::from_block(CHUNK_DIM as i32) as usize
                    * biome_coords::from_block(CHUNK_DIM as i32) as usize
                    * biome_coords::from_block(height as i32) as usize
            ]
            .into_boxed_slice(),
            flat_surface_height_map: default_heightmap,
            flat_ocean_floor_height_map: default_heightmap,
            flat_surface_wg_height_map: unprimed_wg_heightmap,
            flat_ocean_floor_wg_height_map: unprimed_wg_heightmap,
            flat_motion_blocking_height_map: default_heightmap,
            flat_motion_blocking_no_leaves_height_map: default_heightmap,
            structure_starts: FxHashMap::default(),
            structure_references: Vec::new(),
            height,
            bottom_y,
            generation_height,
            generation_bottom_y,
            sea_level,
            stage: StagedChunkEnum::Empty,
            light: ChunkLight {
                sky_light: (0..section_count)
                    .map(|_| LightContainer::new_empty(0))
                    .collect(),
                block_light: (0..section_count)
                    .map(|_| LightContainer::new_empty(0))
                    .collect(),
            },
            blending_data: None,
            blender: None,
            no_old_neighbours: false,
            pending_block_entities: Vec::new(),
            pending_structure_entities: Vec::new(),
            pending_mob_spawn: false,
            relight_of: None,
            fluid_ticks: Vec::new(),
            block_ticks: Vec::new(),
            post_processing: Vec::new(),
            surface_height_cache: FxHashMap::default(),
            aquifer_sampler: None,
            neighbour_heights: None,
            region_random: None,
            decoration_spill: None,
            pristine_heights: None,
            structure_cells: None,
        }
    }

    #[must_use]
    #[expect(clippy::too_many_lines)]
    pub fn from_chunk_data(
        chunk_data: &ChunkData,
        generator: &super::generator::WorldGenerator,
    ) -> Self {
        let mut proto_chunk = Self::new(chunk_data.x, chunk_data.z, generator);

        // Chunks saved before the carvers had finished are not resumed: the stages are not idempotent over blocks they
        // already wrote, so the chunk starts again (generation is a pure function of the seed).
        let terrain_stage = match chunk_data.get_custom_data(
            super::decoration::SAVE_NAMESPACE,
            super::decoration::TERRAIN_STAGE_KEY,
        ) {
            Some(NbtTag::Byte(stage))
                if chunk_data.status == pumpkin_data::chunk::ChunkStatus::Terrain =>
            {
                StagedChunkEnum::saved_terrain_stage(stage)
            }
            _ => None,
        };
        if chunk_data.status == pumpkin_data::chunk::ChunkStatus::Terrain && terrain_stage.is_none()
        {
            return proto_chunk;
        }

        proto_chunk.light = chunk_data
            .light_engine
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        proto_chunk
            .blending_data
            .clone_from(&chunk_data.blending_data);
        proto_chunk.pending_mob_spawn = chunk_data.has_custom_data(
            crate::chunk::PENDING_MOB_SPAWN_NAMESPACE,
            crate::chunk::PENDING_MOB_SPAWN_KEY,
        );

        // Chunks loaded from disk carry their block entities in the chunk data.
        // Keep them so the world can create the block entities when the chunk
        // becomes active, and so saving the chunk again does not drop them.
        proto_chunk.pending_block_entities = chunk_data
            .pending_block_entities
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .values()
            .cloned()
            .collect();

        let section_data = &chunk_data.section;
        let heightmap_data = chunk_data
            .heightmap
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);

        let block_sections_guard = section_data
            .block_sections
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let biome_sections_guard = section_data
            .biome_sections
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);

        for (section_idx, block_palette) in block_sections_guard.iter().enumerate() {
            let section_base_y = section_idx as i32 * 16;

            if section_base_y >= proto_chunk.height() as i32 {
                continue;
            }

            for x in 0..16 {
                for y in 0..16 {
                    for z in 0..16 {
                        let block_state_id = block_palette.get(x, y, z);
                        let block_state = BlockState::from_id(block_state_id);
                        let absolute_y = section_base_y + y as i32 + section_data.min_y;

                        proto_chunk.set_block_state(x as i32, absolute_y, z as i32, block_state);
                    }
                }
            }

            if let Some(biome_palette) = biome_sections_guard.get(section_idx) {
                for x in 0..4 {
                    for y in 0..4 {
                        for z in 0..4 {
                            let biome_id = biome_palette.get(x, y, z);
                            let biome_y_idx = (section_idx * 4) + y;
                            let index = proto_chunk.local_biome_pos_to_biome_index(
                                x as i32,
                                biome_y_idx as i32,
                                z as i32,
                            );
                            proto_chunk.flat_biome_map[index] = biome_id;
                        }
                    }
                }
            }
        }
        drop(block_sections_guard);
        drop(biome_sections_guard);

        for z in 0..16 {
            for x in 0..16 {
                let index = Self::local_position_to_height_map_index(x, z);

                proto_chunk.flat_motion_blocking_height_map[index] = heightmap_data.get(
                    ChunkHeightmapType::MotionBlocking,
                    x,
                    z,
                    section_data.min_y,
                ) as i16;

                proto_chunk.flat_motion_blocking_no_leaves_height_map[index] = heightmap_data.get(
                    ChunkHeightmapType::MotionBlockingNoLeaves,
                    x,
                    z,
                    section_data.min_y,
                )
                    as i16;

                let surface_height =
                    heightmap_data.get(ChunkHeightmapType::WorldSurface, x, z, section_data.min_y)
                        as i16;
                proto_chunk.flat_surface_height_map[index] = surface_height;
                proto_chunk.flat_surface_wg_height_map[index] = surface_height;
                proto_chunk.flat_ocean_floor_wg_height_map[index] =
                    proto_chunk.flat_ocean_floor_height_map[index];
            }
        }

        let mut saved_stage =
            terrain_stage.unwrap_or_else(|| StagedChunkEnum::from(chunk_data.status));
        if let Some(NbtTag::Compound(saved)) = chunk_data.get_custom_data(
            super::decoration::SAVE_NAMESPACE,
            super::decoration::SAVE_KEY,
        ) && let Some(decoration) = super::decoration::Decoration::from_nbt(&saved)
        {
            proto_chunk.decoration_spill = Some(Arc::new(decoration));
        }
        if matches!(
            saved_stage,
            StagedChunkEnum::Decorate | StagedChunkEnum::Refine
        ) && proto_chunk.decoration_spill.is_none()
        {
            // the decoration of a chunk between `Decorate` and `Features` is lost: decorate again
            saved_stage = StagedChunkEnum::Carvers;
        }
        proto_chunk.stage = saved_stage;
        if (StagedChunkEnum::Carvers..=StagedChunkEnum::Refine).contains(&saved_stage) {
            // the ocean floor maps are not part of the chunk file, and a chunk saved between the carvers and the
            // merge of its decoration is read as it is by the decorations of its neighbours: rebuild all of them
            // from the blocks
            proto_chunk.prime_heightmaps();
            proto_chunk.snapshot_wg_heightmaps();
        }
        if let super::generator::WorldGenerator::Noise(generator) = generator
            && (StagedChunkEnum::StructureStart..StagedChunkEnum::Features).contains(&saved_stage)
        {
            // Structure starts and references are currently transient proto-chunk data.
            // Rebuild them when resuming a partially generated chunk so structures that
            // cross chunk boundaries are not truncated at the unload boundary.
            proto_chunk.stage = StagedChunkEnum::Biomes;
            proto_chunk.set_structure_starts(generator);
            if saved_stage >= StagedChunkEnum::StructureReferences {
                proto_chunk.set_structure_references(generator);
            }
            proto_chunk.stage = saved_stage;
        }
        proto_chunk
    }

    #[inline]
    #[must_use]
    pub const fn stage_id(&self) -> u8 {
        self.stage as u8
    }

    #[must_use]
    pub const fn height(&self) -> u16 {
        self.height
    }

    #[must_use]
    pub const fn bottom_y(&self) -> i16 {
        self.bottom_y
    }

    #[must_use]
    pub const fn generation_height(&self) -> u16 {
        self.generation_height
    }

    #[must_use]
    pub const fn generation_bottom_y(&self) -> i16 {
        self.generation_bottom_y
    }

    pub fn add_block_entity(&mut self, mut nbt: NbtCompound) {
        // vanilla `RandomizableContainer.trySaveLootTable`: the loot seed is only saved together with a loot table
        // (structure placement draws it for every container, also those that hold plain items)
        if nbt.get_string("LootTable").is_none() {
            nbt.child_tags.remove("LootTableSeed");
        }
        self.pending_block_entities.push(nbt);
    }

    pub fn take_pending_block_entities(&mut self) -> Vec<NbtCompound> {
        std::mem::take(&mut self.pending_block_entities)
    }

    pub fn add_structure_entity(&mut self, nbt: NbtCompound) {
        self.pending_structure_entities.push(nbt);
    }

    pub fn take_pending_structure_entities(&mut self) -> Vec<NbtCompound> {
        std::mem::take(&mut self.pending_structure_entities)
    }

    pub fn schedule_fluid_tick(&mut self, x: i32, y: i32, z: i32, fluid: &'static Fluid) {
        self.fluid_ticks.push(ScheduledTick {
            delay: 0,
            priority: TickPriority::Normal,
            position: BlockPos::new(x, y, z),
            value: fluid,
        });
    }

    pub fn schedule_block_tick(
        &mut self,
        x: i32,
        y: i32,
        z: i32,
        block: &'static Block,
        delay: u8,
    ) {
        self.block_ticks.push(ScheduledTick {
            delay: u32::from(delay),
            priority: TickPriority::Normal,
            position: BlockPos::new(x, y, z),
            value: block,
        });
    }

    /// Vanilla `ChunkAccess.markPosForPostprocessing`: the position is revisited by `postProcessGeneration` when the
    /// chunk starts ticking. Positions outside the chunk's height are ignored.
    pub fn mark_pos_for_post_processing(&mut self, x: i32, y: i32, z: i32) {
        let local_y = y - i32::from(self.bottom_y());
        if local_y < 0 || local_y >= i32::from(self.height()) {
            return;
        }
        let packed = crate::chunk::post_processing::pack(local_y >> 4, x, y, z);
        // vanilla keeps duplicates; one entry per position is enough (the pass is idempotent)
        if !self.post_processing.contains(&packed) {
            self.post_processing.push(packed);
        }
    }

    /// Vanilla `WorldGenRegion.setBlock` without `UPDATE_KNOWN_SHAPE`: sets the state and marks the position that
    /// `BlockState.getPostProcessPos` names (magma blocks and soul sand: the block above, for the bubble column;
    /// brown and red mushrooms: themselves, for the survival check).
    pub fn set_block_state_marked(&mut self, x: i32, y: i32, z: i32, block_state: &BlockState) {
        self.set_block_state(x, y, z, block_state);
        self.mark_post_process_of(x, y, z, block_state.id);
    }

    /// The marking half of [`Self::set_block_state_marked`].
    pub fn mark_post_process_of(&mut self, x: i32, y: i32, z: i32, state: BlockStateId) {
        match state.to_block_id() {
            BlockId::MAGMA_BLOCK | BlockId::SOUL_SAND => {
                self.mark_pos_for_post_processing(x, y + 1, z);
            }
            BlockId::BROWN_MUSHROOM | BlockId::RED_MUSHROOM => {
                self.mark_pos_for_post_processing(x, y, z);
            }
            _ => {}
        }
    }

    fn update_height_map_column(
        &mut self,
        hm_index: usize,
        local_x: i32,
        local_y: i32,
        local_z: i32,
        y: i16,
        block_state: &BlockState,
    ) {
        if y < self.flat_ocean_floor_height_map[hm_index]
            .min(self.flat_motion_blocking_no_leaves_height_map[hm_index])
        {
            return;
        }
        let is_not_air = !block_state.is_air();
        let (is_ocean_floor, is_liquid, is_leaves) = if is_not_air {
            let block = BlockId::from_state_id(block_state.id);
            (
                blocks_movement(block_state, block),
                block_state.is_liquid(),
                block.has_tag(tag::Block::MINECRAFT_LEAVES),
            )
        } else {
            (false, false, false)
        };
        let motion_blocking = is_ocean_floor || is_liquid;
        let motion_blocking_no_leaves = motion_blocking && !is_leaves;

        if is_not_air && y > self.flat_surface_height_map[hm_index] {
            self.flat_surface_height_map[hm_index] = y;
        }
        if is_ocean_floor && y > self.flat_ocean_floor_height_map[hm_index] {
            self.flat_ocean_floor_height_map[hm_index] = y;
        }
        if motion_blocking && y > self.flat_motion_blocking_height_map[hm_index] {
            self.flat_motion_blocking_height_map[hm_index] = y;
        }
        if motion_blocking_no_leaves && y > self.flat_motion_blocking_no_leaves_height_map[hm_index]
        {
            self.flat_motion_blocking_no_leaves_height_map[hm_index] = y;
        }

        let mut lower_surface = !is_not_air && y == self.flat_surface_height_map[hm_index];
        let mut lower_ocean = !is_ocean_floor && y == self.flat_ocean_floor_height_map[hm_index];
        let mut lower_mb = !motion_blocking && y == self.flat_motion_blocking_height_map[hm_index];
        let mut lower_mb_no_leaves = !motion_blocking_no_leaves
            && y == self.flat_motion_blocking_no_leaves_height_map[hm_index];

        if lower_surface || lower_ocean || lower_mb || lower_mb_no_leaves {
            let bottom_y = self.bottom_y() as i32;
            let default_y = (bottom_y - 1) as i16;
            if lower_surface {
                self.flat_surface_height_map[hm_index] = default_y;
            }
            if lower_ocean {
                self.flat_ocean_floor_height_map[hm_index] = default_y;
            }
            if lower_mb {
                self.flat_motion_blocking_height_map[hm_index] = default_y;
            }
            if lower_mb_no_leaves {
                self.flat_motion_blocking_no_leaves_height_map[hm_index] = default_y;
            }

            for scan_local_y in (0..local_y).rev() {
                let idx = Self::local_pos_to_block_index(local_x, scan_local_y, local_z);
                let state_id = self.flat_block_map.get(idx);
                if state_id == BlockStateId::AIR {
                    continue;
                }
                let state = state_id.to_state();
                if state.is_air() {
                    continue;
                }
                let scan_y = (bottom_y + scan_local_y) as i16;
                if lower_surface {
                    self.flat_surface_height_map[hm_index] = scan_y;
                    lower_surface = false;
                }
                let block = BlockId::from_state_id(state_id);
                let bm = blocks_movement(state, block);
                if lower_ocean && bm {
                    self.flat_ocean_floor_height_map[hm_index] = scan_y;
                    lower_ocean = false;
                }
                let mb = bm || state.is_liquid();
                if lower_mb && mb {
                    self.flat_motion_blocking_height_map[hm_index] = scan_y;
                    lower_mb = false;
                }
                if lower_mb_no_leaves && mb && !block.has_tag(tag::Block::MINECRAFT_LEAVES) {
                    self.flat_motion_blocking_no_leaves_height_map[hm_index] = scan_y;
                    lower_mb_no_leaves = false;
                }
                if !(lower_surface || lower_ocean || lower_mb || lower_mb_no_leaves) {
                    break;
                }
            }
        }
    }

    #[must_use]
    pub fn get_top_y(&self, heightmap: &HeightMap, x: i32, z: i32) -> i32 {
        if let Some(heights) = &self.neighbour_heights
            && ((x >> 4) != self.x || (z >> 4) != self.z)
        {
            return heights(heightmap, x, z);
        }
        match heightmap {
            HeightMap::WorldSurfaceWg => self.top_block_wg_height_exclusive(x, z),
            HeightMap::WorldSurface => self.top_block_height_exclusive(x, z),
            HeightMap::OceanFloorWg => self.ocean_floor_wg_height_exclusive(x, z),
            HeightMap::OceanFloor => self.ocean_floor_height_exclusive(x, z),
            HeightMap::MotionBlocking => self.top_motion_blocking_block_height_exclusive(x, z),
            HeightMap::MotionBlockingNoLeaves => {
                self.top_motion_blocking_block_no_leaves_height_exclusive(x, z)
            }
        }
    }

    /// [`Self::get_top_y`] as the carvers left the column (see [`PristineHeights`]); outside a decoration run, or
    /// outside its 3x3 area, the live heightmap.
    #[must_use]
    pub fn pristine_top_y(&self, heightmap: &HeightMap, x: i32, z: i32) -> i32 {
        self.pristine_heights
            .as_ref()
            .and_then(|p| p.get(heightmap, x, z))
            .unwrap_or_else(|| self.get_top_y(heightmap, x, z))
    }

    pub fn prime_heightmaps(&mut self) {
        let bottom_y = self.generation_bottom_y() as i32;
        let max_populated_y =
            bottom_y + (self.flat_block_map.populated_len() / CHUNK_AREA) as i32 - 1;
        let top_y = (bottom_y + self.generation_height() as i32 - 1).min(max_populated_y);
        let default_y = (self.bottom_y() as i32 - 1) as i16;

        for lx in 0..16 {
            for lz in 0..16 {
                let index = Self::local_position_to_height_map_index(lx, lz);
                let prev_surface = self.flat_surface_height_map[index];
                let col_top_y = if prev_surface == i16::MIN {
                    top_y
                } else {
                    (prev_surface as i32).min(top_y)
                };
                let mut surface_found = false;
                let mut ocean_floor_found = false;
                let mut motion_blocking_found = false;
                let mut motion_blocking_no_leaves_found = false;

                self.flat_surface_height_map[index] = default_y;
                self.flat_ocean_floor_height_map[index] = default_y;
                self.flat_motion_blocking_height_map[index] = default_y;
                self.flat_motion_blocking_no_leaves_height_map[index] = default_y;

                for y in (bottom_y..=col_top_y).rev() {
                    let block_index = Self::local_pos_to_block_index(lx, y - bottom_y, lz);
                    let state_id = self.flat_block_map.get(block_index);
                    if state_id == BlockStateId::AIR {
                        continue;
                    }
                    let state = state_id.to_state();
                    if !state.is_air() {
                        if !surface_found {
                            self.flat_surface_height_map[index] = y as i16;
                            surface_found = true;
                        }
                        let block = BlockId::from_state_id(state_id);
                        let blocks_movement = blocks_movement(state, block);
                        if blocks_movement && !ocean_floor_found {
                            self.flat_ocean_floor_height_map[index] = y as i16;
                            ocean_floor_found = true;
                        }
                        let is_liquid = state.is_liquid();
                        if (blocks_movement || is_liquid) && !motion_blocking_found {
                            self.flat_motion_blocking_height_map[index] = y as i16;
                            motion_blocking_found = true;
                        }
                        if (blocks_movement || is_liquid)
                            && !block.has_tag(tag::Block::MINECRAFT_LEAVES)
                            && !motion_blocking_no_leaves_found
                        {
                            self.flat_motion_blocking_no_leaves_height_map[index] = y as i16;
                            motion_blocking_no_leaves_found = true;
                        }
                    }
                    if surface_found
                        && ocean_floor_found
                        && motion_blocking_found
                        && motion_blocking_no_leaves_found
                    {
                        break;
                    }
                }
            }
        }
    }

    #[inline]
    pub const fn snapshot_wg_heightmaps(&mut self) {
        self.flat_surface_wg_height_map = self.flat_surface_height_map;
        self.flat_ocean_floor_wg_height_map = self.flat_ocean_floor_height_map;
    }

    #[must_use]
    pub const fn top_block_height_exclusive(&self, x: i32, z: i32) -> i32 {
        let index = Self::local_position_to_height_map_index(x & 15, z & 15);
        self.flat_surface_height_map[index] as i32 + 1
    }

    #[must_use]
    pub const fn top_block_wg_height_exclusive(&self, x: i32, z: i32) -> i32 {
        let index = Self::local_position_to_height_map_index(x & 15, z & 15);
        self.flat_surface_wg_height_map[index] as i32 + 1
    }

    #[must_use]
    pub const fn ocean_floor_height_exclusive(&self, x: i32, z: i32) -> i32 {
        let index = Self::local_position_to_height_map_index(x & 15, z & 15);
        self.flat_ocean_floor_height_map[index] as i32 + 1
    }

    #[must_use]
    pub const fn ocean_floor_wg_height_exclusive(&self, x: i32, z: i32) -> i32 {
        let index = Self::local_position_to_height_map_index(x & 15, z & 15);
        self.flat_ocean_floor_wg_height_map[index] as i32 + 1
    }

    #[must_use]
    pub const fn top_motion_blocking_block_height_exclusive(&self, x: i32, z: i32) -> i32 {
        let index = Self::local_position_to_height_map_index(x & 15, z & 15);
        self.flat_motion_blocking_height_map[index] as i32 + 1
    }

    #[must_use]
    pub const fn top_motion_blocking_block_no_leaves_height_exclusive(
        &self,
        x: i32,
        z: i32,
    ) -> i32 {
        let index = Self::local_position_to_height_map_index(x & 15, z & 15);
        self.flat_motion_blocking_no_leaves_height_map[index] as i32 + 1
    }

    #[inline]
    pub(crate) const fn local_position_to_height_map_index(x: i32, z: i32) -> usize {
        x as usize * CHUNK_DIM as usize + z as usize
    }

    #[inline]
    const fn local_pos_to_block_index(x: i32, y: i32, z: i32) -> usize {
        ((y as usize) >> 4) * BlockPalette::VOLUME
            + (x as usize) * CHUNK_AREA
            + ((y as usize) & 15) * CHUNK_DIM as usize
            + z as usize
    }

    #[inline]
    #[must_use]
    pub const fn local_biome_pos_to_biome_index(&self, x: i32, y: i32, z: i32) -> usize {
        let biome_height = self.height() as usize >> 2;
        biome_height * biome_coords::from_block(CHUNK_DIM as i32) as usize * x as usize
            + biome_coords::from_block(CHUNK_DIM as i32) as usize * y as usize
            + z as usize
    }

    #[inline]
    #[must_use]
    pub fn is_air(&self, local_pos: &Vector3<i32>) -> bool {
        is_air(self.get_block_state(local_pos))
    }

    #[inline]
    #[must_use]
    pub fn get_block_state_raw(&self, x: i32, y: i32, z: i32) -> BlockStateId {
        debug_assert!((0..i32::from(self.height())).contains(&y));
        self.flat_block_map
            .get(Self::local_pos_to_block_index(x, y, z))
    }

    #[inline]
    #[must_use]
    pub fn get_block_state(&self, local_pos: &Vector3<i32>) -> BlockStateId {
        let local_y = local_pos.y - self.bottom_y() as i32;
        if local_y < 0 || local_y >= self.height() as i32 {
            return Block::VOID_AIR.default_state.id;
        }
        self.get_block_state_raw(local_pos.x & 15, local_y, local_pos.z & 15)
    }

    pub fn set_block_state(&mut self, x: i32, y: i32, z: i32, block_state: &BlockState) {
        let local_x = x & 15;
        let local_y = y - self.bottom_y() as i32;
        let local_z = z & 15;

        if local_y < 0 || local_y >= self.height() as i32 {
            return;
        }

        let index = Self::local_pos_to_block_index(local_x, local_y, local_z);
        if !self.flat_block_map.set(index, block_state.id) {
            return;
        }

        let hm_index = Self::local_position_to_height_map_index(local_x, local_z);
        self.update_height_map_column(hm_index, local_x, local_y, local_z, y as i16, block_state);
    }

    #[inline]
    #[must_use]
    pub fn get_biome(&self, x: i32, y: i32, z: i32) -> &'static Biome {
        Biome::from_id(self.get_biome_id(x, y, z)).unwrap_or(&Biome::PLAINS)
    }

    #[inline]
    #[must_use]
    pub fn get_biome_id(&self, x: i32, y: i32, z: i32) -> u8 {
        let index = self.local_biome_pos_to_biome_index(
            x & 3,
            y - biome_coords::from_block(self.bottom_y() as i32),
            z & 3,
        );
        self.flat_biome_map[index]
    }

    pub fn step_to_biomes(&mut self, generator: &super::generator::VanillaGenerator) {
        debug_assert_eq!(self.stage, StagedChunkEnum::Empty);
        let mut multi_noise_sampler =
            MultiNoiseSampler::generate(&generator.base_router.multi_noise);
        self.populate_biomes(generator, &mut multi_noise_sampler);
        self.stage = StagedChunkEnum::Biomes;
    }

    #[expect(clippy::too_many_lines)]
    pub fn step_to_noise(&mut self, generator: &super::generator::VanillaGenerator) {
        debug_assert_eq!(self.stage, StagedChunkEnum::StructureReferences);
        let settings = generator.settings;
        let generation_shape = &settings.shape;
        let start_x = start_block_x(self.x);
        let start_z = start_block_z(self.z);

        let sampler = StandardChunkFluidLevelSampler::new(
            FluidLevel::new(
                settings.sea_level,
                Block::from_state_id(settings.default_fluid.id),
            ),
            FluidLevel::new(-54, &Block::LAVA),
        );

        let mut beardifier_structures = Vec::new();
        let mut beardifier_junctions = Vec::new();
        let mut any_piece_bounding_box: Option<BlockBox> = None;

        let chunk_start_x = self.start_block_x();
        let chunk_start_z = self.start_block_z();
        let mut seen_collectors: Vec<&Arc<Mutex<StructurePiecesCollector>>> = Vec::new();

        for (key, collector) in self
            .structure_starts
            .iter()
            .map(|(k, inst)| {
                let col = match inst {
                    StructureInstance::Start(pos) => &pos.collector,
                    StructureInstance::Reference(collector) => collector,
                };
                (k, col)
            })
            .chain(self.structure_references.iter().map(|(k, col)| (k, col)))
        {
            if seen_collectors
                .iter()
                .any(|seen| Arc::ptr_eq(seen, collector))
            {
                continue;
            }
            seen_collectors.push(collector);
            let structure = pumpkin_data::structures::Structure::get(key);
            let terrain_adaptation = structure.terrain_adaptation;

            // Vanilla strictly skips filtering Beardifier parts if adaptation is None early-on
            if terrain_adaptation == pumpkin_data::structures::TerrainAdaptation::None {
                continue;
            }

            let collector = collector
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            for piece in &collector.pieces {
                let bounding_box = piece.get_structure_piece().bounding_box;

                // Match `piece.isCloseToChunk(chunkPos, 12)`
                // Validates if an expansion 12 blocks out covers the chunk borders
                if !bounding_box.intersects_raw_xz(
                    chunk_start_x - 12,
                    chunk_start_z - 12,
                    chunk_start_x + 15 + 12,
                    chunk_start_z + 15 + 12,
                ) {
                    continue;
                }

                let mut ground_level_delta = 0;

                if let Some(jigsaw_piece) = piece.as_any().downcast_ref::<crate::generation::structure::structures::jigsaw::PoolElementStructurePiece>() {
                    // Java only adds to rigids if projection is RIGID
                    if jigsaw_piece.projection == crate::generation::structure::structures::jigsaw::JigsawProjection::Rigid {
                        ground_level_delta = jigsaw_piece.ground_level_delta;
                        any_piece_bounding_box = any_piece_bounding_box.map_or(Some(bounding_box), |mut b| {
                            b.encompass(&bounding_box);
                            Some(b)
                        });

                        beardifier_structures.push(
                            crate::generation::noise::router::density_function::beardifier::BeardifierStructure {
                                bounding_box,
                                terrain_adaptation,
                                ground_level_delta,
                            },
                        );
                    }

                    for j in &jigsaw_piece.junctions {
                        let j_x = j.source_x;
                        let j_z = j.source_z;
                        // Junction bounds filter (match vanilla proximity checks)
                        if j_x > chunk_start_x - 12
                            && j_z > chunk_start_z - 12
                            && j_x < chunk_start_x + 15 + 12
                            && j_z < chunk_start_z + 15 + 12
                        {
                            beardifier_junctions.push(
                                crate::generation::noise::router::density_function::beardifier::BeardifierJunction {
                                    x: j_x,
                                    ground_y: j.source_ground_y,
                                    z: j_z,
                                },
                            );
                            let junction_box = BlockBox::from_pos(BlockPos::new(j_x, j.source_ground_y, j_z));
                            any_piece_bounding_box = any_piece_bounding_box.map_or(Some(junction_box), |mut b| {
                                b.encompass(&junction_box);
                                Some(b)
                            });
                        }
                    }
                } else {
                    any_piece_bounding_box = any_piece_bounding_box.map_or(Some(bounding_box), |mut b| {
                        b.encompass(&bounding_box);
                        Some(b)
                    });

                    beardifier_structures.push(
                        crate::generation::noise::router::density_function::beardifier::BeardifierStructure {
                            bounding_box,
                            terrain_adaptation,
                            ground_level_delta,
                        },
                    );
                }
            }
        }

        let affected_box = any_piece_bounding_box.map(|b| b.expand(24, 24, 24));

        // Passed the newly mapped beardifier structures & junctions arrays independently!
        let mut noise_sampler = ChunkNoiseGenerator::new_with_blender(
            &generator.base_router.noise,
            &generator.random_config,
            DensityVolume::with_block_step(
                CHUNK_DIM as usize,
                generation_shape.height as usize,
                CHUNK_DIM as usize,
                start_x,
                i32::from(generation_shape.min_y),
                start_z,
            ),
            generation_shape,
            sampler,
            settings.aquifers_enabled,
            false,
            beardifier_structures,
            beardifier_junctions,
            affected_box,
            self.blender.clone(),
        );

        let surface_config = SurfaceHeightSamplerBuilderOptions::new(
            generation_shape.min_y as i32,
            generation_shape.max_y() as i32,
            generation_shape.vertical_cell_block_count() as usize,
        );
        let mut surface_height_estimate_sampler =
            SurfaceHeightEstimateSampler::generate_with_cache(
                &generator.base_router.surface_estimator,
                &surface_config,
                std::mem::take(&mut self.surface_height_cache),
            )
            .with_blender(self.blender.clone());
        self.populate_noise(
            generator,
            &mut noise_sampler,
            &generator.random_config.ore_random_deriver,
            &mut surface_height_estimate_sampler,
        );
        self.surface_height_cache = surface_height_estimate_sampler.into_cache();
        self.aquifer_sampler = noise_sampler.into_aquifer();

        self.stage = StagedChunkEnum::Noise;
    }

    pub(crate) fn step_to_surface(
        &mut self,
        generator: &super::generator::VanillaGenerator,
        surface_biomes: &SurfaceBiomeNeighborhood,
    ) {
        debug_assert_eq!(self.stage, StagedChunkEnum::Noise);
        let generation_shape = &generator.settings.shape;
        let surface_config = SurfaceHeightSamplerBuilderOptions::new(
            generation_shape.min_y as i32,
            generation_shape.max_y() as i32,
            generation_shape.vertical_cell_block_count() as usize,
        );
        let mut surface_height_estimate_sampler =
            SurfaceHeightEstimateSampler::generate_with_cache(
                &generator.base_router.surface_estimator,
                &surface_config,
                std::mem::take(&mut self.surface_height_cache),
            )
            .with_blender(self.blender.clone());

        self.build_surface(
            generator,
            surface_biomes,
            &mut surface_height_estimate_sampler,
        );
        self.surface_height_cache = surface_height_estimate_sampler.into_cache();
        self.stage = StagedChunkEnum::Surface;
    }

    /// Turns every `marker` block into air.
    fn clear_blocks(&mut self, marker: BlockStateId) {
        let bottom = i32::from(self.bottom_y());
        for x in 0..16 {
            for z in 0..16 {
                let (x, z) = (start_block_x(self.x) + x, start_block_z(self.z) + z);
                for y in bottom..bottom + i32::from(self.height()) {
                    if self.get_block_state(&Vector3::new(x, y, z)) == marker {
                        self.set_block_state(x, y, z, Block::AIR.default_state);
                    }
                }
            }
        }
    }

    pub fn step_to_carvers(&mut self, generator: &super::generator::VanillaGenerator) {
        debug_assert_eq!(self.stage, StagedChunkEnum::Surface);
        super::carver::carve(self, generator);
        if let Some(marker) = generator.unmatched_block {
            self.clear_blocks(marker);
        }

        self.prime_heightmaps();
        self.snapshot_wg_heightmaps();
        self.stage = StagedChunkEnum::Carvers;
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one flat sequence that follows vanilla's source"
    )]
    pub fn populate_biomes(
        &mut self,
        generator: &super::generator::VanillaGenerator,
        multi_noise_sampler: &mut MultiNoiseSampler,
    ) {
        crate::biome::reset_last_biome_leaf();
        let start_block_x = start_block_x(self.x);
        let start_block_z = start_block_z(self.z);

        let start_biome_x = biome_coords::from_block(start_block_x);
        let start_biome_z = biome_coords::from_block(start_block_z);

        match generator.biome_supplier {
            crate::biome::ActiveBiomeSupplier::Fixed(fixed) => {
                self.flat_biome_map.fill(fixed.biome.id);
            }
            crate::biome::ActiveBiomeSupplier::Checkerboard(board) => {
                let min_y = self.bottom_y();
                let bottom_section = section_coords::block_to_section(min_y as i32);
                let top_section =
                    section_coords::block_to_section(min_y as i32 + self.height() as i32 - 1);
                let min_biome_y = biome_coords::from_block(min_y as i32);
                let biomes_per_section = biome_coords::from_block(CHUNK_DIM as i32);
                for i in bottom_section..=top_section {
                    let start_biome_y =
                        biome_coords::from_block(section_coords::section_to_block(i));
                    for x in 0..biomes_per_section {
                        for z in 0..biomes_per_section {
                            let biome = board.biome(
                                start_biome_x + x,
                                start_biome_y,
                                start_biome_z + z,
                                multi_noise_sampler,
                            );
                            for y in 0..biomes_per_section {
                                let index = self.local_biome_pos_to_biome_index(
                                    x,
                                    start_biome_y + y - min_biome_y,
                                    z,
                                );
                                self.flat_biome_map[index] = biome.id;
                            }
                        }
                    }
                }
            }
            crate::biome::ActiveBiomeSupplier::End(end) => {
                let biome = end.biome(start_biome_x, 0, start_biome_z, multi_noise_sampler);
                self.flat_biome_map.fill(biome.id);
            }
            crate::biome::ActiveBiomeSupplier::MultiNoise(multi) => {
                let min_y = self.bottom_y();
                let bottom_section = section_coords::block_to_section(min_y as i32);
                let top_section =
                    section_coords::block_to_section(min_y as i32 + self.height() as i32 - 1);
                let min_biome_y = biome_coords::from_block(min_y as i32);

                let biome_step = biome_coords::to_block(1);
                multi_noise_sampler.fill_volume(DensityVolume::new(
                    biome_coords::from_block(CHUNK_DIM as i32) as usize,
                    biome_coords::from_block(self.height() as i32) as usize,
                    biome_coords::from_block(CHUNK_DIM as i32) as usize,
                    start_block_x,
                    min_y as i32,
                    start_block_z,
                    biome_step,
                    biome_step,
                    biome_step,
                ));

                let biomes_per_section = biome_coords::from_block(CHUNK_DIM as i32);
                for i in bottom_section..=top_section {
                    let start_block_y = section_coords::section_to_block(i);
                    let start_biome_y = biome_coords::from_block(start_block_y);
                    for x in 0..biomes_per_section {
                        for y in 0..biomes_per_section {
                            for z in 0..biomes_per_section {
                                let biome = multi.biome(
                                    start_biome_x + x,
                                    start_biome_y + y,
                                    start_biome_z + z,
                                    multi_noise_sampler,
                                );
                                let index = self.local_biome_pos_to_biome_index(
                                    x,
                                    start_biome_y + y - min_biome_y,
                                    z,
                                );
                                self.flat_biome_map[index] = biome.id;
                            }
                        }
                    }
                }
            }
        }

        // Vanilla `Blender.getBiomeResolver`: quarts close to an old chunk take over that chunk's biome.
        if let Some(blender) = self.blender.clone().filter(|b| !b.is_empty()) {
            let shift_noise = crate::generation::blender::new_shift_noise();
            let min_y = self.bottom_y();
            let min_biome_y = biome_coords::from_block(min_y as i32);
            let biome_rows = biome_coords::from_block(self.height() as i32);
            for x in 0..biome_coords::from_block(CHUNK_DIM as i32) {
                for z in 0..biome_coords::from_block(CHUNK_DIM as i32) {
                    for y in 0..biome_rows {
                        if let Some(biome) = blender.blend_biome(
                            start_biome_x + x,
                            min_biome_y + y,
                            start_biome_z + z,
                            &shift_noise,
                        ) {
                            let index = self.local_biome_pos_to_biome_index(x, y, z);
                            self.flat_biome_map[index] = biome.id;
                        }
                    }
                }
            }
        }
    }

    pub fn populate_noise(
        &mut self,
        generator: &super::generator::VanillaGenerator,
        noise_sampler: &mut ChunkNoiseGenerator,
        ore_random_deriver: &RandomDeriver,
        surface_height_estimate_sampler: &mut SurfaceHeightEstimateSampler,
    ) {
        let volume = *noise_sampler.volume();
        let densities = noise_sampler.sample_density();

        for z in 0..volume.size_z {
            let block_z = volume.block_z(z);
            for x in 0..volume.size_x {
                let block_x = volume.block_x(x);
                for y in (0..volume.size_y).rev() {
                    let block_y = volume.block_y(y);
                    let index = volume.index_unchecked(x, y, z);
                    let block_state = noise_sampler
                        .sample_block_state(
                            ore_random_deriver,
                            &Vector3::new(block_x, block_y, block_z),
                            densities.density[index],
                            densities.vein_sample(index).as_ref(),
                            surface_height_estimate_sampler,
                        )
                        .unwrap_or(generator.default_block);
                    self.set_block_state(block_x, block_y, block_z, block_state);
                    // Vanilla marks aquifer-placed fluids for post-processing: a fluid tick at promotion.
                    if noise_sampler.last_fluid_needs_tick() {
                        if block_state.id == Block::WATER.default_state.id {
                            self.schedule_fluid_tick(block_x, block_y, block_z, &Fluid::WATER);
                        } else if block_state.id == Block::LAVA.default_state.id {
                            self.schedule_fluid_tick(block_x, block_y, block_z, &Fluid::LAVA);
                        }
                    }
                }
            }
        }
    }

    pub fn spawn_mobs<T: GenerationCache>(cache: &mut T, block_registry: &dyn WorldPortalExt) {
        let chunk = cache.get_center_chunk();
        if chunk.stage >= StagedChunkEnum::Spawn {
            return;
        }
        debug_assert_eq!(chunk.stage, StagedChunkEnum::Lighting);

        let biome = chunk.get_terrain_gen_biome(
            section_to_block(chunk.x),
            chunk.bottom_y() as i32 + chunk.height() as i32 - 1,
            section_to_block(chunk.z),
        );
        let x = chunk.x;
        let z = chunk.z;

        block_registry.spawn_mobs_for_chunk_generation(cache, biome, x, z);

        let center = cache.get_center_chunk_mut();
        let entities = center
            .take_pending_structure_entities()
            .into_iter()
            .map(|nbt| {
                let entity_biome = structure_entity_position(&nbt)
                    .map_or(biome, |(x, y, z)| center.get_terrain_gen_biome(x, y, z));
                (nbt, entity_biome)
            })
            .collect();
        block_registry.spawn_structure_entities(entities);

        cache.get_center_chunk_mut().stage = StagedChunkEnum::Spawn;
    }

    #[must_use]
    pub fn get_terrain_gen_biome_id(&self, x: i32, y: i32, z: i32) -> u8 {
        let biome_pos = self.get_terrain_gen_biome_pos(x, y, z);

        self.get_biome_id(biome_pos.x, biome_pos.y, biome_pos.z)
    }

    #[must_use]
    pub(crate) fn get_terrain_gen_biome_pos(&self, x: i32, y: i32, z: i32) -> Vector3<i32> {
        biome::get_biome_blend(
            self.bottom_y(),
            self.height(),
            self.biome_mixer_seed,
            x,
            y,
            z,
        )
    }

    pub(crate) fn get_terrain_gen_biome_id_from_neighborhood(
        &self,
        surface_biomes: &SurfaceBiomeNeighborhood,
        x: i32,
        y: i32,
        z: i32,
    ) -> Option<u8> {
        let biome_pos = self.get_terrain_gen_biome_pos(x, y, z);

        if biome_pos.x >> 2 == self.x && biome_pos.z >> 2 == self.z {
            return Some(self.get_biome_id(biome_pos.x, biome_pos.y, biome_pos.z));
        }

        surface_biomes.get_biome_id(biome_pos.x, biome_pos.y, biome_pos.z)
    }

    #[must_use]
    pub fn get_terrain_gen_biome(&self, x: i32, y: i32, z: i32) -> &'static Biome {
        Biome::from_id(self.get_terrain_gen_biome_id(x, y, z)).unwrap_or(&Biome::PLAINS)
    }

    #[expect(clippy::too_many_lines)]
    #[expect(
        clippy::panic,
        reason = "surface scheduling guarantees a complete 3x3 biome neighborhood"
    )]
    pub(crate) fn build_surface(
        &mut self,
        generator: &super::generator::VanillaGenerator,
        surface_biomes: &SurfaceBiomeNeighborhood,
        surface_height_estimate_sampler: &mut SurfaceHeightEstimateSampler,
    ) {
        let start_x = chunk_pos::start_block_x(self.x);
        let start_z = chunk_pos::start_block_z(self.z);
        let min_y = self.bottom_y();

        let settings = generator.settings;
        let random_config = &generator.random_config;
        let terrain_cache = &generator.terrain_cache;

        let random = &random_config.base_random_deriver;
        let mut context = MaterialRuleContext::new(
            self.generation_bottom_y(),
            self.generation_height(),
            random,
            random_config.legacy_random_source,
            random_config.seed,
            &terrain_cache.terrain_builder,
            &terrain_cache.surface_noise,
            &terrain_cache.secondary_noise,
            settings.sea_level,
        );
        context.surface_biomes = Some(surface_biomes);
        context.surface_level = generator.surface_rule_level.as_ref().map(|level| {
            SurfaceHeightEstimateSampler::generate(
                level,
                &SurfaceHeightSamplerBuilderOptions::new(
                    i32::from(settings.shape.min_y),
                    i32::from(settings.shape.max_y()),
                    settings.shape.vertical_cell_block_count() as usize,
                ),
            )
        });
        let mut vein_context = settings.ore_veins_enabled.then(|| {
            let chunk_min_y = i32::from(min_y);
            let chunk_max_y = chunk_min_y + i32::from(self.height());
            let vein_min_y = (-60).max(chunk_min_y);
            let vein_max_y = 52.min(chunk_max_y);
            let vein_height = (vein_max_y - vein_min_y).max(0) as usize;
            let volume =
                DensityVolume::with_block_step(16, vein_height, 16, start_x, vein_min_y, start_z);
            let mut router = ChunkVeinRouter::generate(&generator.base_router.vein);
            let mut vein_toggle = DensityBuffer::acquire(&volume);
            router.vein_toggle_volume(&mut vein_toggle, &volume);
            VeinContext {
                volume,
                vein_toggle,
                vein_ridged: None,
                router,
                ore_random_deriver: &random_config.ore_random_deriver,
            }
        });
        context.vein_context = vein_context.as_mut();
        if !generator.ore_vein_routers.is_empty() {
            context.density_veins = Some(DensityVeins {
                volume: DensityVolume::with_block_step(
                    16,
                    usize::from(self.height()),
                    16,
                    start_x,
                    i32::from(min_y),
                    start_z,
                ),
                routers: &generator.ore_vein_routers,
                cache: generator.ore_vein_routers.iter().map(|_| None).collect(),
                ore_random_deriver: &random_config.ore_random_deriver,
            });
        }
        let has_eroded_badlands = surface_biomes.contains_biome(Biome::ERODED_BADLANDS.id);
        let has_frozen_ocean = surface_biomes.contains_biome(Biome::FROZEN_OCEAN.id)
            || surface_biomes.contains_biome(Biome::DEEP_FROZEN_OCEAN.id);
        let check_column_biome = has_eroded_badlands || has_frozen_ocean;

        for local_x in 0..16 {
            for local_z in 0..16 {
                let x = start_x + local_x;
                let z = start_z + local_z;

                let top_block = self.top_block_height_exclusive(local_x, local_z);

                let biome_y = if settings.legacy_random_source {
                    0
                } else {
                    top_block
                };

                let this_biome = check_column_biome.then(|| {
                    let Some(id) = self.get_terrain_gen_biome_id_from_neighborhood(
                        surface_biomes,
                        x,
                        biome_y,
                        z,
                    ) else {
                        panic!("surface biome neighborhood must cover fuzzy biome lookup");
                    };
                    if id == Biome::ERODED_BADLANDS {
                        terrain_cache
                            .terrain_builder
                            .place_badlands_pillar(self, x, z, top_block);
                    }
                    id
                });

                let top_block = self.top_block_height_exclusive(local_x, local_z);

                context.init_horizontal(x, z);

                let mut stone_depth_above = 0;
                let mut min = i32::MAX;
                let mut fluid_height = i32::MIN;
                for y in (min_y as i32..=top_block).rev() {
                    let pos = Vector3::new(x, y, z);
                    let state_id = self.get_block_state(&pos);
                    if state_id == BlockStateId::AIR {
                        stone_depth_above = 0;
                        fluid_height = i32::MIN;
                        continue;
                    }
                    let state = state_id.to_state();
                    if state.is_air() {
                        stone_depth_above = 0;
                        fluid_height = i32::MIN;
                        continue;
                    }
                    if state.is_liquid() {
                        if fluid_height == i32::MIN {
                            fluid_height = y + 1;
                        }
                        continue;
                    }
                    if min >= y {
                        min = WAY_BELOW_MIN_Y;

                        for search_y in (min_y as i32..y).rev() {
                            let block_id = self
                                .get_block_state(&Vector3::new(local_x, search_y, local_z))
                                .to_block_id();

                            if !(block_id != AIR_BLOCK
                                && block_id != WATER_BLOCK
                                && block_id != LAVA_BLOCK)
                            {
                                min = search_y + 1;
                                break;
                            }
                        }
                    }

                    stone_depth_above += 1;
                    let stone_depth_below = y - min + 1;
                    context.init_vertical(stone_depth_above, stone_depth_below, y, fluid_height);

                    let new_state = try_apply_material_rule(
                        generator.surface_rule,
                        self,
                        &mut context,
                        surface_height_estimate_sampler,
                    );

                    if let Some(state) = new_state {
                        self.set_block_state(x, y, z, state);
                    }
                }
                if let Some(this_biome) = this_biome
                    && (this_biome == Biome::FROZEN_OCEAN || this_biome == Biome::DEEP_FROZEN_OCEAN)
                {
                    let surface_estimate =
                        estimate_surface_height(&mut context, surface_height_estimate_sampler);

                    terrain_cache.terrain_builder.place_iceberg(
                        self,
                        Biome::from_id(this_biome).unwrap_or(&Biome::PLAINS),
                        x,
                        z,
                        surface_estimate,
                        top_block,
                        settings.sea_level,
                        &random_config.base_random_deriver,
                    );
                }
            }
        }
    }

    pub fn generate_features_and_structure<T: GenerationCache>(
        cache: &mut T,
        block_registry: &dyn WorldPortalExt,
        random_config: &GlobalRandomConfig,
    ) {
        let (center_x, center_z, min_y, generation_min_y, generation_height) = {
            let chunk = cache.get_center_chunk();
            (
                chunk.x,
                chunk.z,
                chunk.bottom_y() as i32,
                chunk.generation_bottom_y(),
                chunk.generation_height(),
            )
        };

        // Vanilla gathers every biome stored in the 3x3 chunk neighborhood before selecting the
        // globally ordered feature set.
        let mut possible_biomes = Vec::new();
        for chunk_x in center_x - 1..=center_x + 1 {
            for chunk_z in center_z - 1..=center_z + 1 {
                if let Some(chunk) = cache.get_chunk(chunk_x, chunk_z) {
                    for &biome_id in &chunk.flat_biome_map {
                        if !possible_biomes.contains(&biome_id) {
                            possible_biomes.push(biome_id);
                        }
                    }
                } else {
                    cache.add_level_chunk_biomes(chunk_x, chunk_z, &mut possible_biomes);
                }
            }
        }

        let start_block_x = chunk_pos::start_block_x(center_x);
        let start_block_z = chunk_pos::start_block_z(center_z);
        let origin_pos = BlockPos::new(start_block_x, min_y, start_block_z);

        let population_seed =
            WorldgenRandom::get_population_seed(random_config.seed, start_block_x, start_block_z);

        for chunk_x in center_x - 1..=center_x + 1 {
            for chunk_z in center_z - 1..=center_z + 1 {
                if let Some(chunk) = cache.get_chunk_mut(chunk_x, chunk_z)
                    && chunk.flat_surface_wg_height_map[0] == i16::MIN
                {
                    chunk.prime_heightmaps();
                    chunk.snapshot_wg_heightmaps();
                }
            }
        }

        cache.get_center_chunk_mut().region_random =
            Some(random_config.worldgen_region_random(center_x, center_z));

        // vanilla reuses one `WorldgenRandom` per chunk decoration: a cached gaussian leaks into the next feature
        let mut pending_gaussian = None;
        for step in 0..11 {
            Self::generate_structure_step(
                cache,
                block_registry,
                step,
                population_seed,
                random_config.seed as i64,
            );

            let selected = random_config.feature_order.as_deref().map_or_else(
                || select_features(&possible_biomes, step),
                |order| order.select(&possible_biomes, step),
            );

            for (global_index, feature_enum) in selected {
                if let Some(only) = DEBUG_ONLY_FEATURES.as_ref()
                    && !only.contains(feature_enum.to_name())
                {
                    continue;
                }
                if let Some(feature) = placed_feature(feature_enum) {
                    let decorator_seed =
                        get_decorator_seed(population_seed, global_index as u64, step as u64);
                    let mut seeded = WorldgenRandom::from_seed(decorator_seed);
                    seeded.set_pending_gaussian(pending_gaussian);
                    let mut random = RandomGenerator::Worldgen(seeded);

                    feature.generate(
                        cache,
                        block_registry,
                        generation_min_y,
                        generation_height,
                        feature_enum,
                        &mut random,
                        origin_pos,
                    );
                    if let RandomGenerator::Worldgen(used) = &random {
                        pending_gaussian = used.pending_gaussian();
                    }
                }
            }
        }

        let center = cache.get_center_chunk_mut();
        center.region_random = None;
        center.stage = StagedChunkEnum::Features;
    }

    fn generate_structure_step<T: GenerationCache>(
        cache: &mut T,
        block_registry: &dyn WorldPortalExt,
        step: usize,
        population_seed: u64,
        world_seed: i64,
    ) {
        static STRUCTURES_PER_STEP: LazyLock<[Vec<StructureKeys>; 11]> = LazyLock::new(|| {
            let mut steps: [Vec<StructureKeys>; 11] = Default::default();
            for name in StructureKeys::all_names() {
                if let Some(key) = StructureKeys::from_name(name) {
                    let s = Structure::get(&key);
                    steps[s.step.ordinal()].push(key);
                }
            }
            steps
        });

        let (center_x, center_z) = {
            let center_chunk = cache.get_center_chunk();
            (center_chunk.x, center_chunk.z)
        };

        let structures = &STRUCTURES_PER_STEP[step];
        for (index, &structure_key) in structures.iter().enumerate() {
            let mut tasks = Vec::new();
            {
                let center_chunk = cache.get_center_chunk();

                // references first: they are in vanilla set order and include an own start
                for (id, collector_arc) in &center_chunk.structure_references {
                    if *id == structure_key
                        && !tasks
                            .iter()
                            .any(|t| Self::same_structure_start(t, collector_arc))
                    {
                        tasks.push(collector_arc.clone());
                    }
                }

                for (id, instance) in &center_chunk.structure_starts {
                    if *id == structure_key {
                        let collector_arc = match instance {
                            StructureInstance::Start(pos) => &pos.collector,
                            StructureInstance::Reference(collector) => collector,
                        };
                        if !tasks
                            .iter()
                            .any(|t| Self::same_structure_start(t, collector_arc))
                        {
                            tasks.push(collector_arc.clone());
                        }
                    }
                }

                let start_x = chunk_pos::start_block_x(center_x);
                let start_z = chunk_pos::start_block_z(center_z);
                let end_x = start_x + 15;
                let end_z = start_z + 15;

                let radius = 8;
                for dx in -radius..=radius {
                    for dz in -radius..=radius {
                        if dx == 0 && dz == 0 {
                            continue;
                        }

                        let neighbor_x = center_x + dx;
                        let neighbor_z = center_z + dz;

                        if let Some(neighbor) = cache.try_get_proto_chunk(neighbor_x, neighbor_z) {
                            for (id, instance) in &neighbor.structure_starts {
                                if *id == structure_key
                                    && let StructureInstance::Start(pos) = instance
                                    && pos
                                        .get_bounding_box()
                                        .intersects_raw_xz(start_x, start_z, end_x, end_z)
                                {
                                    let collector_arc = pos.collector.clone();
                                    if !tasks
                                        .iter()
                                        .any(|t| Self::same_structure_start(t, &collector_arc))
                                    {
                                        tasks.push(collector_arc);
                                    }
                                }
                            }
                        }
                    }
                }
            }

            if tasks.is_empty() {
                continue;
            }

            Self::place_structure_pieces(
                cache,
                block_registry,
                &tasks,
                (index as u64, step as u64),
                population_seed,
                world_seed,
            );
        }
    }

    /// Places the pieces of one structure type that reach the centre chunk; `stream` is the type's index and step.
    fn place_structure_pieces<T: GenerationCache>(
        cache: &mut T,
        block_registry: &dyn WorldPortalExt,
        tasks: &[Arc<Mutex<StructurePiecesCollector>>],
        stream: (u64, u64),
        population_seed: u64,
        world_seed: i64,
    ) {
        let decorator_seed = get_decorator_seed(population_seed, stream.0, stream.1);
        let mut random = RandomGenerator::Worldgen(WorldgenRandom::from_seed(decorator_seed));

        let center = cache.get_center_chunk();
        let before = center
            .structure_cells
            .is_some()
            .then(|| center.flat_block_map.clone());
        crate::generation::structure::structures::set_placement_stream(Some(stream));
        for collector_arc in tasks {
            let mut collector = collector_arc
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            collector.generate_in_region(cache, block_registry, &mut random, world_seed);
            crate::generation::structure::structures::collect_placed_marks(
                collector_arc,
                &mut collector,
            );
        }
        crate::generation::structure::structures::set_placement_stream(None);
        if let Some(before) = before {
            let center = cache.get_center_chunk_mut();
            if let Some(cells) = center.structure_cells.as_mut() {
                center
                    .flat_block_map
                    .for_each_diff(&before, |index, _| cells.push(index as u32));
            }
        }
    }

    /// Returns every biome allowed by at least one structure in the set.
    #[must_use]
    pub fn get_allowed_biomes(set: &StructureSet) -> Vec<u16> {
        let mut allowed_biomes = Vec::new();
        for entry in set.structures {
            allowed_biomes.extend_from_slice(Self::structure_biomes(entry.structure));
        }
        allowed_biomes
    }

    /// The biomes a structure may start in (vanilla `Structure.biomes()`).
    #[must_use]
    pub fn structure_biomes(key: StructureKeys) -> &'static [u16] {
        let structure = Structure::get(&key);
        get_tag_ids(
            RegistryKey::WorldgenBiome,
            structure
                .biomes
                .strip_prefix('#')
                .unwrap_or(structure.biomes),
        )
        .unwrap_or_default()
    }

    /// Returns the deterministic weighted fallback order for structures in a set.
    pub(crate) fn weighted_structure_order(
        entries: &[WeightedEntry],
        seed: u64,
        chunk_x: i32,
        chunk_z: i32,
    ) -> Vec<WeightedEntry> {
        let mut candidates = entries.to_vec();
        let large_feature_seed = get_large_feature_seed(seed, chunk_x, chunk_z);
        let mut random = LegacyRand::from_seed(large_feature_seed);
        let mut total_weight: u32 = candidates.iter().map(|entry| entry.weight).sum();
        let mut ordered = Vec::with_capacity(candidates.len());

        while !candidates.is_empty() {
            let mut roll = random.next_bounded_i32(total_weight as i32);
            let mut selected_idx = 0;

            for (index, entry) in candidates.iter().enumerate() {
                roll -= entry.weight as i32;
                if roll < 0 {
                    selected_idx = index;
                    break;
                }
            }

            let selected = candidates.remove(selected_idx);
            total_weight -= selected.weight;
            ordered.push(selected);
        }

        ordered
    }

    /// Creates the structure starts owned by this chunk.
    pub fn set_structure_starts(&mut self, generator: &super::generator::VanillaGenerator) {
        debug_assert_eq!(self.stage, StagedChunkEnum::Biomes);
        let random_config = &generator.random_config;
        let settings = generator.settings;
        let global_cache = &generator.global_structure_cache;
        let calculator = &generator.structure_calculator;

        let seed = random_config.seed;

        let mut height_sampler: Option<
            crate::generation::structure::height_sampler::NoiseHeightSampler,
        > = None;
        let mut multi_noise_sampler: Option<MultiNoiseSampler<'_>> = None;

        for (i, set) in StructureSet::ALL.iter().enumerate() {
            if !generator.enabled_structure_sets.contains(&i) {
                continue;
            }

            if !should_generate_structure(&set.placement, calculator, self.x, self.z, global_cache)
            {
                continue;
            }

            if set.structures.len() == 1 {
                if let Some(entry) = set.structures.first() {
                    self.try_set_structure_start(
                        global_cache,
                        settings.sea_level,
                        entry,
                        generator,
                        &mut height_sampler,
                        &mut multi_noise_sampler,
                    );
                }
                continue;
            }

            for entry in Self::weighted_structure_order(set.structures, seed, self.x, self.z) {
                if self.try_set_structure_start(
                    global_cache,
                    settings.sea_level,
                    &entry,
                    generator,
                    &mut height_sampler,
                    &mut multi_noise_sampler,
                ) {
                    break;
                }
            }
        }
        self.stage = StagedChunkEnum::StructureStart;
    }

    /// Structure starts owned by this chunk as `(debug key name, bounding box, piece count)` (parity probes).
    #[must_use]
    pub fn structure_start_summaries(&self) -> Vec<(String, [i32; 6], usize)> {
        self.structure_starts
            .iter()
            .filter_map(|(key, inst)| match inst {
                StructureInstance::Start(pos) => {
                    let b = pos.get_adjusted_bounding_box(key);
                    let n = pos
                        .collector
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .pieces
                        .len();
                    Some((
                        format!("{key:?}"),
                        [b.min.x, b.min.y, b.min.z, b.max.x, b.max.y, b.max.z],
                        n,
                    ))
                }
                StructureInstance::Reference(_) => None,
            })
            .collect()
    }

    /// Per-piece diagnostics for focused structure parity traces.
    #[must_use]
    #[expect(clippy::type_complexity, reason = "a one-off tuple of this algorithm")]
    pub fn structure_start_piece_summaries(
        &self,
    ) -> Vec<(String, usize, [i32; 6], String, i32, String, String)> {
        fn element_name(
            kind: &crate::generation::structure::structures::jigsaw::PoolElementKind,
        ) -> String {
            use crate::generation::structure::structures::jigsaw::PoolElementKind;
            match kind {
                PoolElementKind::Empty => "empty".to_string(),
                PoolElementKind::Single { template, .. } => template.clone(),
                PoolElementKind::List(elements) => elements
                    .iter()
                    .map(element_name)
                    .collect::<Vec<_>>()
                    .join(","),
                PoolElementKind::Feature(feature) => format!("feature:{feature:?}"),
            }
        }

        let mut output = Vec::new();
        for (key, instance) in &self.structure_starts {
            let StructureInstance::Start(start) = instance else {
                continue;
            };
            let collector = start
                .collector
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            for (index, piece) in collector.pieces.iter().enumerate() {
                let bbox = piece.bounding_box();
                let mut position = String::new();
                let mut ground_level_delta = 0;
                let mut projection = String::new();
                #[expect(
                    clippy::useless_let_if_seq,
                    reason = "the branches follow vanilla's statements"
                )]
                let mut element = String::new();
                if let Some(jigsaw_piece) = piece
                    .as_any()
                    .downcast_ref::<crate::generation::structure::structures::jigsaw::PoolElementStructurePiece>()
                {
                    position = format!(
                        "{} {} {} {:?} {:?}",
                        jigsaw_piece.pos.0.x,
                        jigsaw_piece.pos.0.y,
                        jigsaw_piece.pos.0.z,
                        jigsaw_piece.rotation,
                        jigsaw_piece.mirror
                    );
                    ground_level_delta = jigsaw_piece.ground_level_delta;
                    projection = format!("{:?}", jigsaw_piece.projection);
                    element = element_name(&jigsaw_piece.element.kind);
                }
                output.push((
                    format!("{key:?}"),
                    index,
                    [
                        bbox.min.x, bbox.min.y, bbox.min.z, bbox.max.x, bbox.max.y, bbox.max.z,
                    ],
                    position,
                    ground_level_delta,
                    projection,
                    element,
                ));
            }
        }
        output
    }

    /// Attempts to create and store the selected structure start in this chunk.
    fn try_set_structure_start<'a>(
        &mut self,
        global_cache: &GlobalStructureCache,
        sea_level: i32,
        entry: &WeightedEntry,
        generator: &'a super::generator::VanillaGenerator,
        height_sampler: &mut Option<
            crate::generation::structure::height_sampler::NoiseHeightSampler<'a>,
        >,
        multi_noise_sampler: &mut Option<MultiNoiseSampler<'a>>,
    ) -> bool {
        let chunk_x = self.x;
        let chunk_z = self.z;
        let min_y = (self.generation_bottom_y() as i32).max(self.bottom_y() as i32);
        let height = self.generation_height().min(self.height());
        let position =
            global_cache.get_or_compute_structure_start(entry.structure, chunk_x, chunk_z, || {
                let hs = height_sampler.get_or_insert_with(|| {
                    crate::generation::structure::height_sampler::NoiseHeightSampler::new(generator)
                });
                let mns = multi_noise_sampler.get_or_insert_with(|| {
                    MultiNoiseSampler::generate(&generator.base_router.multi_noise)
                });
                let structure = Structure::get(&entry.structure);
                let context = StructureGeneratorContext {
                    seed: generator.random_config.seed as i64,
                    chunk_x,
                    chunk_z,
                    random: create_chunk_random(
                        generator.random_config.seed as i64,
                        chunk_x,
                        chunk_z,
                    ),
                    sea_level,
                    min_y,
                    height,
                    height_sampler: Some(hs),
                    structure_key: Some(entry.structure),
                };
                lazily_generate_structure(
                    &entry.structure,
                    structure,
                    context,
                    &generator.biome_supplier,
                    mns,
                )
            });

        if let Some(pos) = position {
            self.structure_starts
                .insert(entry.structure, StructureInstance::Start(pos));
            return true;
        }
        false
    }

    /// Every `wanted` structure start, from this chunk or up to 8 chunks away, that reaches
    /// into the chunk at `chunk_x`, `chunk_z`.
    pub(crate) fn structure_references_in_chunk(
        generator: &super::generator::VanillaGenerator,
        chunk_x: i32,
        chunk_z: i32,
        chunk_min_y: i32,
        chunk_height: u16,
        wanted: impl Fn(StructureKeys) -> bool,
    ) -> Vec<(StructureKeys, Arc<Mutex<StructurePiecesCollector>>)> {
        Self::structure_references_with_positions(
            generator,
            chunk_x,
            chunk_z,
            chunk_min_y,
            chunk_height,
            wanted,
        )
        .into_iter()
        .map(|(key, (_, collector))| (key, collector))
        .collect()
    }

    /// Like [`Self::structure_references_in_chunk`], with the chunk each start belongs to.
    #[expect(clippy::too_many_lines)]
    #[expect(clippy::type_complexity, reason = "a one-off tuple of this algorithm")]
    pub(crate) fn structure_references_with_positions(
        generator: &super::generator::VanillaGenerator,
        chunk_x: i32,
        chunk_z: i32,
        chunk_min_y: i32,
        chunk_height: u16,
        wanted: impl Fn(StructureKeys) -> bool,
    ) -> Vec<(
        StructureKeys,
        ((i32, i32), Arc<Mutex<StructurePiecesCollector>>),
    )> {
        let random_config = &generator.random_config;
        let settings = generator.settings;
        let noise_router = &generator.base_router;
        let global_cache = &generator.global_structure_cache;
        let calculator = &generator.structure_calculator;

        let start_x = chunk_pos::start_block_x(chunk_x);
        let start_z = chunk_pos::start_block_z(chunk_z);
        let end_x = start_x + 15;
        let end_z = start_z + 15;

        let seed = random_config.seed as i64;

        let base_supplier: &dyn BiomeSupplier = &generator.biome_supplier;
        let blender = Blender::empty();
        let biome_supplier = blender.get_biome_supplier(base_supplier);
        let mut multi_noise_sampler = None;
        let mut height_sampler = None;

        let mut references = Vec::new();
        let mut candidate_chunks = Vec::with_capacity(4);

        for (set_index, set) in StructureSet::ALL.iter().enumerate() {
            if !generator.enabled_structure_sets.contains(&set_index)
                || !set.structures.iter().any(|entry| wanted(entry.structure))
            {
                continue;
            }

            candidate_chunks.clear();

            match &set.placement.placement_type {
                StructurePlacementType::RandomSpread(spread) => {
                    let min_rx = pumpkin_util::math::floor_div(chunk_x - 8, spread.spacing);
                    let max_rx = pumpkin_util::math::floor_div(chunk_x + 8, spread.spacing);
                    let min_rz = pumpkin_util::math::floor_div(chunk_z - 8, spread.spacing);
                    let max_rz = pumpkin_util::math::floor_div(chunk_z + 8, spread.spacing);

                    for rx in min_rx..=max_rx {
                        for rz in min_rz..=max_rz {
                            let (cx, cz) =
                                crate::generation::structure::placement::get_structure_chunk_in_region(
                                    spread,
                                    seed,
                                    rx,
                                    rz,
                                    set.placement.salt,
                                );
                            if (cx - chunk_x).abs() <= 8 && (cz - chunk_z).abs() <= 8 {
                                candidate_chunks.push((cx, cz));
                            }
                        }
                    }
                }
                StructurePlacementType::ConcentricRings(placement) => {
                    global_cache.collect_strongholds_in_range(
                        seed,
                        placement,
                        chunk_x,
                        chunk_z,
                        8,
                        &mut candidate_chunks,
                    );
                }
            }

            for &(candidate_chunk_x, candidate_chunk_z) in &candidate_chunks {
                if !should_generate_structure(
                    &set.placement,
                    calculator,
                    candidate_chunk_x,
                    candidate_chunk_z,
                    global_cache,
                ) {
                    continue;
                }

                let entries = if set.structures.len() == 1 {
                    set.structures.to_vec()
                } else {
                    Self::weighted_structure_order(
                        set.structures,
                        random_config.seed,
                        candidate_chunk_x,
                        candidate_chunk_z,
                    )
                };

                for entry in entries {
                    let structure = Structure::get(&entry.structure);

                    // A structure's placement depends only on its start chunk and the
                    // world seed, so cache it: otherwise every surrounding chunk whose
                    // references overlap it would re-run the (expensive) jigsaw
                    // expansion. `context` is only built on a cache miss.
                    let start_data = global_cache.get_or_compute_structure_start(
                        entry.structure,
                        candidate_chunk_x,
                        candidate_chunk_z,
                        || {
                            let hs = height_sampler.get_or_insert_with(|| {
                                crate::generation::structure::height_sampler::NoiseHeightSampler::new(
                                    generator,
                                )
                            });
                            let mns = multi_noise_sampler.get_or_insert_with(|| {
                                MultiNoiseSampler::generate(&noise_router.multi_noise)
                            });
                            let context = StructureGeneratorContext {
                                seed,
                                chunk_x: candidate_chunk_x,
                                chunk_z: candidate_chunk_z,
                                random: create_chunk_random(
                                    seed,
                                    candidate_chunk_x,
                                    candidate_chunk_z,
                                ),
                                sea_level: settings.sea_level,
                                min_y: chunk_min_y,
                                height: chunk_height,
                                height_sampler: Some(hs),
                                structure_key: Some(entry.structure),
                            };
                            lazily_generate_structure(
                                &entry.structure,
                                structure,
                                context,
                                &biome_supplier,
                                mns,
                            )
                        },
                    );

                    if let Some(start_data) = start_data {
                        if wanted(entry.structure)
                            && start_data
                                .get_adjusted_bounding_box(&entry.structure)
                                .intersects_raw_xz(start_x, start_z, end_x, end_z)
                        {
                            references.push((
                                entry.structure,
                                (candidate_chunk_x, candidate_chunk_z),
                                ((candidate_chunk_x, candidate_chunk_z), start_data.collector),
                            ));
                        }
                        break;
                    }
                }
            }
        }

        Self::in_reference_set_order(references)
    }

    /// Orders the starts of each structure the way vanilla places them: `createReferences` adds the packed start chunk
    /// positions (x, then z) to a `LongOpenHashSet` per structure and `startsForStructure` iterates that set. The starts
    /// share one placement random, so the order is observable.
    fn in_reference_set_order<K: Copy + PartialEq, V>(
        mut references: Vec<(K, (i32, i32), V)>,
    ) -> Vec<(K, V)> {
        references.sort_by_key(|&(_, pos, _)| pos);
        let mut ordered = Vec::with_capacity(references.len());
        while let Some(&(key, ..)) = references.first() {
            let (group, rest): (Vec<_>, Vec<_>) =
                references.into_iter().partition(|(k, ..)| *k == key);
            references = rest;

            // fastutil `LongOpenHashSet`: default table of 32, load factor 0.75, linear probing, iterated from the
            // last slot to the first (the zero key, chunk (0, 0), comes first)
            let slots = (group.len() * 4).div_ceil(3).next_power_of_two().max(32);
            let mut table: Vec<Option<(K, V)>> =
                std::iter::repeat_with(|| None).take(slots).collect();
            for (k, (x, z), value) in group {
                let packed = u64::from(x as u32) | (u64::from(z as u32) << 32);
                if packed == 0 {
                    ordered.push((k, value));
                    continue;
                }
                let mut hash = packed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
                hash ^= hash >> 32;
                hash ^= hash >> 16;
                let mut slot = hash as usize & (slots - 1);
                while table[slot].is_some() {
                    slot = (slot + 1) & (slots - 1);
                }
                table[slot] = Some((k, value));
            }
            ordered.extend(table.into_iter().rev().flatten());
        }
        ordered
    }

    /// Whether two collectors hold the same structure start: the same `Arc`, or a recomputed copy whose pieces have
    /// identical bounding boxes.
    fn same_structure_start(
        a: &Arc<Mutex<StructurePiecesCollector>>,
        b: &Arc<Mutex<StructurePiecesCollector>>,
    ) -> bool {
        if Arc::ptr_eq(a, b) {
            return true;
        }
        // Lock in address order so two threads comparing the same pair cannot deadlock.
        let (a, b) = if Arc::as_ptr(a) < Arc::as_ptr(b) {
            (a, b)
        } else {
            (b, a)
        };
        let a = a.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let b = b.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        a.pieces.len() == b.pieces.len()
            && a.pieces.iter().zip(b.pieces.iter()).all(|(x, y)| {
                x.get_structure_piece().bounding_box == y.get_structure_piece().bounding_box
            })
    }

    /// Vanilla `structures` compound (`starts`, `References`) of chunk `(chunk_x, chunk_z)` saved at `status`, derived
    /// from the seed through the start memo instead of being kept with the chunk (D45). `referenced` says which starts an
    /// explorer map already used (vanilla `StructureStart.references`).
    ///
    /// `Children` (the piece list) stays empty: vanilla then logs `Structure ... had no pieces` and drops the start, but
    /// `StructureCheck` (`/locate`, explorer maps, `skip_existing_chunks`) only reads `references`.
    #[must_use]
    #[expect(
        clippy::too_many_lines,
        reason = "one flat sequence that follows vanilla's source"
    )]
    pub fn derive_structures_nbt(
        generator: &super::generator::VanillaGenerator,
        chunk_x: i32,
        chunk_z: i32,
        status: pumpkin_data::chunk::ChunkStatus,
        referenced: &dyn Fn(StructureKeys, i32, i32) -> bool,
    ) -> NbtCompound {
        use pumpkin_data::chunk::ChunkStatus;
        use pumpkin_nbt::tag::NbtTag;

        let mut structures = NbtCompound::new();
        let mut starts_nbt = NbtCompound::new();
        let mut references_nbt = NbtCompound::new();

        let dimension = &generator.dimension;
        let dim_height = dimension.height as u16;
        let dim_bottom = dimension.min_y as i16;
        let shape = generator
            .settings
            .shape
            .trim_height(dim_bottom, (dimension.min_y + dimension.height) as u16);
        let min_y = i32::from(shape.min_y).max(i32::from(dim_bottom));
        let height = shape.height.min(dim_height);

        if status as u8 >= ChunkStatus::StructureStarts as u8 {
            let seed = generator.random_config.seed;
            let global_cache = &generator.global_structure_cache;
            let mut height_sampler = None;
            let mut multi_noise_sampler = None;
            for (index, set) in StructureSet::ALL.iter().enumerate() {
                if !generator.enabled_structure_sets.contains(&index)
                    || !should_generate_structure(
                        &set.placement,
                        &generator.structure_calculator,
                        chunk_x,
                        chunk_z,
                        global_cache,
                    )
                {
                    continue;
                }
                let entries = if set.structures.len() == 1 {
                    set.structures.to_vec()
                } else {
                    Self::weighted_structure_order(set.structures, seed, chunk_x, chunk_z)
                };
                for entry in entries {
                    let start = global_cache.get_or_compute_structure_start(
                        entry.structure,
                        chunk_x,
                        chunk_z,
                        || {
                            let hs = height_sampler.get_or_insert_with(|| {
                                crate::generation::structure::height_sampler::NoiseHeightSampler::new(generator)
                            });
                            let mns = multi_noise_sampler.get_or_insert_with(|| {
                                MultiNoiseSampler::generate(&generator.base_router.multi_noise)
                            });
                            let context = StructureGeneratorContext {
                                seed: seed as i64,
                                chunk_x,
                                chunk_z,
                                random: create_chunk_random(seed as i64, chunk_x, chunk_z),
                                sea_level: generator.settings.sea_level,
                                min_y,
                                height,
                                height_sampler: Some(hs),
                                structure_key: Some(entry.structure),
                            };
                            lazily_generate_structure(
                                &entry.structure,
                                Structure::get(&entry.structure),
                                context,
                                &generator.biome_supplier,
                                mns,
                            )
                        },
                    );
                    let Some(start) = start else {
                        continue;
                    };
                    let mut start_nbt = NbtCompound::new();
                    start_nbt.put_int("ChunkX", chunk_x);
                    start_nbt.put_int("ChunkZ", chunk_z);
                    start_nbt.put_int(
                        "references",
                        i32::from(referenced(entry.structure, chunk_x, chunk_z)),
                    );
                    start_nbt.put_list(
                        "Children",
                        crate::generation::structure::piece_nbt::start_children(
                            &start
                                .collector
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner),
                        ),
                    );
                    starts_nbt.put_compound(
                        &format!("minecraft:{}", entry.structure.to_name()),
                        start_nbt,
                    );
                    break;
                }
            }
        }

        if status as u8 >= ChunkStatus::StructureReferences as u8 {
            let mut grouped: Vec<(StructureKeys, Vec<i64>)> = Vec::new();
            for (key, ((x, z), _)) in Self::structure_references_with_positions(
                generator,
                chunk_x,
                chunk_z,
                min_y,
                height,
                |_| true,
            ) {
                let packed = (i64::from(z) << 32) | i64::from(x as u32);
                if let Some((_, longs)) = grouped.iter_mut().find(|(k, _)| *k == key) {
                    longs.push(packed);
                } else {
                    grouped.push((key, vec![packed]));
                }
            }
            for (key, longs) in grouped {
                references_nbt.put(
                    &format!("minecraft:{}", key.to_name()),
                    NbtTag::LongArray(longs),
                );
            }
        }

        structures.put_compound("References", references_nbt);
        structures.put_compound("starts", starts_nbt);
        structures
    }

    /// Adds references to nearby structure starts that intersect this chunk.
    pub fn set_structure_references(&mut self, generator: &super::generator::VanillaGenerator) {
        debug_assert_eq!(self.stage, StagedChunkEnum::StructureStart);
        // Matches vanilla WorldGenerationContext:
        // minY = Math.max(heightAccessor.getMinY(), generator.getMinY())
        // height = Math.min(heightAccessor.getHeight(), generator.getGenDepth())
        let chunk_min_y = (self.generation_bottom_y() as i32).max(self.bottom_y() as i32);
        let chunk_height = self.generation_height().min(self.height());
        let references = Self::structure_references_in_chunk(
            generator,
            self.x,
            self.z,
            chunk_min_y,
            chunk_height,
            |_| true,
        );

        for (key, pos) in references {
            // B108: the memo (`GlobalStructureCache`) drops placed starts past `STRUCTURE_START_MEMO_LIMIT`, so the
            // reference to this chunk's own start can be a recomputed copy with a different `Arc`. Beardifier dedup
            // is by `Arc::ptr_eq`, so the copy counted the same fossil twice. Vanilla holds each start once.
            // The own start still goes into the references (vanilla `createReferences` adds it too), with the own `Arc`,
            // so the placement order of `generate_structure_step` stays the vanilla set order.
            if let Some(StructureInstance::Start(own)) = self.structure_starts.get(&key)
                && Self::same_structure_start(&own.collector, &pos)
            {
                let own = own.collector.clone();
                self.structure_references.push((key, own));
                continue;
            }
            self.structure_starts
                .entry(key)
                .or_insert_with(|| StructureInstance::Reference(pos.clone()));
            self.structure_references.push((key, pos));
        }

        self.stage = StagedChunkEnum::StructureReferences;
    }

    const fn start_cell_x(&self, horizontal_cell_block_count: i32) -> i32 {
        self.start_block_x() / horizontal_cell_block_count
    }

    const fn start_cell_z(&self, horizontal_cell_block_count: i32) -> i32 {
        self.start_block_z() / horizontal_cell_block_count
    }

    const fn start_block_x(&self) -> i32 {
        start_block_x(self.x)
    }

    const fn start_block_z(&self) -> i32 {
        start_block_z(self.z)
    }
}

impl BlockAccessor for ProtoChunk {
    fn get_block(&self, position: &BlockPos) -> &'static Block {
        self.get_block_state(&position.0).to_block()
    }

    fn get_block_state(&self, position: &BlockPos) -> &'static BlockState {
        self.get_block_state(&position.0).to_state()
    }

    fn get_block_state_id(&self, position: &BlockPos) -> BlockStateId {
        self.get_block_state(&position.0)
    }

    fn get_block_and_state(&self, position: &BlockPos) -> (&'static Block, &'static BlockState) {
        let id = self.get_block_state(&position.0);
        BlockState::from_id_with_block(id)
    }

    fn worldgen_without_skylight(&self) -> bool {
        // Nether and End (no sky light) are the 256-high dimensions starting at y 0.
        self.bottom_y() == 0 && self.height() == 256
    }
}

impl BlockPlacer for ProtoChunk {
    fn get_block_state(&self, pos: &Vector3<i32>) -> BlockStateId {
        self.get_block_state(pos)
    }

    fn set_block_state(&mut self, pos: &Vector3<i32>, state: &BlockState) {
        // structure templates place through `WorldGenRegion.setBlock` (marks the post-processing position)
        Self::set_block_state_marked(self, pos.x, pos.y, pos.z, state);
    }

    fn add_block_entity(&mut self, nbt: NbtCompound) {
        self.add_block_entity(nbt);
    }

    fn surface_height(
        &self,
        heightmap: crate::generation::structure::template::processor::HeightmapType,
        x: i32,
        z: i32,
    ) -> Option<i32> {
        use crate::generation::structure::template::processor::HeightmapType as H;
        Some(match heightmap {
            H::WorldSurfaceWg => self.top_block_wg_height_exclusive(x, z),
            H::OceanFloorWg => self.ocean_floor_wg_height_exclusive(x, z),
            H::WorldSurface => self.top_block_height_exclusive(x, z),
            H::OceanFloor => self.ocean_floor_height_exclusive(x, z),
            H::MotionBlocking => self.top_motion_blocking_block_height_exclusive(x, z),
            H::MotionBlockingNoLeaves => {
                self.top_motion_blocking_block_no_leaves_height_exclusive(x, z)
            }
        })
    }
}

impl GenerationCache for ProtoChunk {
    fn get_center_chunk_mut(&mut self) -> &mut ProtoChunk {
        self
    }
    fn get_center_chunk(&self) -> &ProtoChunk {
        self
    }
    fn get_chunk_mut(&mut self, cx: i32, cz: i32) -> Option<&mut ProtoChunk> {
        (cx == self.x && cz == self.z).then_some(self)
    }
    fn get_chunk(&self, cx: i32, cz: i32) -> Option<&ProtoChunk> {
        (cx == self.x && cz == self.z).then_some(self)
    }
    fn try_get_proto_chunk(&self, cx: i32, cz: i32) -> Option<&ProtoChunk> {
        self.get_chunk(cx, cz)
    }
    fn get_block_state(&self, pos: &Vector3<i32>) -> BlockStateId {
        Self::get_block_state(self, pos)
    }
    fn get_fluid_and_fluid_state(&self, pos: &Vector3<i32>) -> (Fluid, FluidState) {
        let id = GenerationCache::get_block_state(self, pos);
        let Some(fluid) = Fluid::from_state_id(id) else {
            let fluid = if id.is_waterlogged()
                || matches!(
                    id.to_block_id(),
                    pumpkin_data::BlockId::KELP
                        | pumpkin_data::BlockId::KELP_PLANT
                        | pumpkin_data::BlockId::SEAGRASS
                        | pumpkin_data::BlockId::TALL_SEAGRASS
                        | pumpkin_data::BlockId::BUBBLE_COLUMN
                ) {
                Fluid::WATER
            } else {
                Fluid::EMPTY
            };
            let state = fluid.states[0].clone();
            return (fluid, state);
        };
        let state = fluid.states[0].clone();
        (fluid.clone(), state)
    }
    fn set_block_state(&mut self, pos: &Vector3<i32>, block_state: &BlockState) {
        Self::set_block_state_marked(self, pos.x, pos.y, pos.z, block_state);
    }
    fn add_block_entity(&mut self, _pos: &Vector3<i32>, nbt: NbtCompound) {
        self.add_block_entity(nbt);
    }
    fn top_motion_blocking_block_height_exclusive(&self, x: i32, z: i32) -> i32 {
        Self::top_motion_blocking_block_height_exclusive(self, x, z)
    }
    fn top_motion_blocking_block_no_leaves_height_exclusive(&self, x: i32, z: i32) -> i32 {
        Self::top_motion_blocking_block_no_leaves_height_exclusive(self, x, z)
    }
    fn get_top_y(&self, heightmap: &HeightMap, x: i32, z: i32) -> i32 {
        Self::get_top_y(self, heightmap, x, z)
    }
    fn top_block_height_exclusive(&self, x: i32, z: i32) -> i32 {
        Self::top_block_height_exclusive(self, x, z)
    }
    fn top_block_wg_height_exclusive(&self, x: i32, z: i32) -> i32 {
        Self::top_block_wg_height_exclusive(self, x, z)
    }
    fn ocean_floor_height_exclusive(&self, x: i32, z: i32) -> i32 {
        Self::ocean_floor_height_exclusive(self, x, z)
    }
    fn ocean_floor_wg_height_exclusive(&self, x: i32, z: i32) -> i32 {
        Self::ocean_floor_wg_height_exclusive(self, x, z)
    }
    fn is_air(&self, local_pos: &Vector3<i32>) -> bool {
        self.is_air(local_pos)
    }
    fn get_biome_for_terrain_gen(&self, x: i32, y: i32, z: i32) -> &'static Biome {
        let biome_pos = self.get_terrain_gen_biome_pos(x, y, z);
        Self::get_biome(self, biome_pos.x, biome_pos.y, biome_pos.z)
    }
    fn get_blending_data(
        &self,
        _cx: i32,
        _cz: i32,
    ) -> Option<&crate::generation::blender::blending_data::BlendingData> {
        None
    }
    fn get_sea_level(&self) -> i32 {
        Self::get_sea_level(self)
    }
}

fn structure_entity_position(nbt: &NbtCompound) -> Option<(i32, i32, i32)> {
    let pos = nbt.get_list("Pos")?;
    let coordinate = |index: usize| {
        pos.get(index)?
            .extract_double()
            .map(|value| value.floor() as i32)
    };
    Some((coordinate(0)?, coordinate(1)?, coordinate(2)?))
}
