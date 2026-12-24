use super::chunk_state::{Chunk, StagedChunkEnum};
use crate::ProtoChunk;
use crate::chunk::{ChunkData, ChunkHeightmapType};
use crate::generation::biome_coords;
use crate::generation::decoration::{self, ChunkMark, Decoration};
use crate::generation::generator;
use crate::generation::height_limit::HeightLimitView;
use crate::generation::proto_chunk::GenerationCache;
use crate::world::{BlockAccessor, WorldPortalExt};
use pumpkin_config::lighting::LightingEngineConfig;
use pumpkin_data::biome::Biome;
use pumpkin_data::block_properties::{blocks_movement, is_air};
use pumpkin_data::fluid::{Fluid, FluidState};
use pumpkin_data::{Block, BlockId, BlockState, BlockStateId};
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_util::HeightMap;
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::math::vector3::Vector3;
use std::sync::Arc;
use tracing::debug;

/// `OCEAN_FLOOR` of a full chunk (first free y above the highest movement-blocking block). `ChunkData` keeps no such
/// heightmap, so the column is scanned down from `WORLD_SURFACE`; only old/loaded neighbours of a generating chunk need it.
fn level_ocean_floor_height_exclusive(data: &ChunkData, x: i32, z: i32) -> i32 {
    let min_y = data.section.min_y;
    let top = data
        .heightmap
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get(ChunkHeightmapType::WorldSurface, x, z, min_y);
    (min_y..=top)
        .rev()
        .find(|&y| {
            data.section
                .get_block_absolute_y((x & 15) as usize, y, (z & 15) as usize)
                .is_some_and(|id| blocks_movement(id.to_state(), BlockId::from_state_id(id)))
        })
        .map_or(min_y, |y| y + 1)
}

pub struct Cache {
    pub x: i32,
    pub z: i32,
    pub size: i32,
    pub chunks: Vec<Chunk>,
    surface_biomes: Option<Box<SurfaceBiomeNeighborhood>>,
    /// `Decorate` stage of a one chunk cache: the eight neighbours of the centre (clones, `(dx + 1) * 3 + dz + 1`
    /// order, the centre's slot is empty).
    decorate_neighbours: Option<Box<[Option<Chunk>; 9]>>,
    /// Output of the `Decorate` stage.
    pub decoration: Option<Arc<Decoration>>,
    /// Input of the `Features` stage of a one chunk cache: the decorations of the 3x3 area (any order).
    pub decoration_sources: Vec<Arc<Decoration>>,
    /// Run the second decoration pass in the `Refine` stage (`world.decoration_passes = 2`).
    pub second_pass: bool,
}

struct SurfaceBiomePalette {
    chunk_x: i32,
    chunk_z: i32,
    bottom_quart_y: i32,
    height_quarts: usize,
    biomes: Box<[u8]>,
}

impl SurfaceBiomePalette {
    fn from_chunk(chunk: &Chunk) -> Option<Self> {
        match chunk {
            Chunk::Proto(chunk) => Some(Self {
                chunk_x: chunk.x,
                chunk_z: chunk.z,
                bottom_quart_y: biome_coords::from_block(chunk.bottom_y() as i32),
                height_quarts: chunk.height() as usize >> 2,
                biomes: chunk.flat_biome_map.clone(),
            }),
            Chunk::Level(chunk) => {
                let bottom_y = chunk.section.min_y;
                let height_quarts = chunk.section.count * 4;
                let bottom_quart_y = biome_coords::from_block(bottom_y);
                let mut biomes = vec![0; 4 * height_quarts * 4];

                for local_x in 0..4 {
                    for local_y in 0..height_quarts {
                        for local_z in 0..4 {
                            let index = height_quarts * 4 * local_x + 4 * local_y + local_z;
                            biomes[index] = chunk.section.get_rough_biome_absolute_y(
                                local_x << 2,
                                biome_coords::to_block(bottom_quart_y + local_y as i32),
                                local_z << 2,
                            )?;
                        }
                    }
                }

                Some(Self {
                    chunk_x: chunk.x,
                    chunk_z: chunk.z,
                    bottom_quart_y,
                    height_quarts,
                    biomes: biomes.into_boxed_slice(),
                })
            }
        }
    }

    fn get_biome_id(&self, quart_x: i32, quart_y: i32, quart_z: i32) -> Option<u8> {
        if quart_x >> 2 != self.chunk_x || quart_z >> 2 != self.chunk_z {
            return None;
        }
        let local_y = quart_y - self.bottom_quart_y;
        if !(0..self.height_quarts as i32).contains(&local_y) {
            return None;
        }
        let local_x = (quart_x & 3) as usize;
        let local_z = (quart_z & 3) as usize;
        let index = self.height_quarts * 4 * local_x + 4 * local_y as usize + local_z;
        self.biomes.get(index).copied()
    }
}

pub(crate) struct SurfaceBiomeNeighborhood {
    center_x: i32,
    center_z: i32,
    palettes: [Option<SurfaceBiomePalette>; 9],
    present_biomes: [u64; 4],
    single_biome: Option<u8>,
    has_multiple_biomes: bool,
}

impl SurfaceBiomeNeighborhood {
    #[must_use]
    pub(crate) fn new(center_x: i32, center_z: i32) -> Self {
        Self {
            center_x,
            center_z,
            palettes: std::array::from_fn(|_| None),
            present_biomes: [0; 4],
            single_biome: None,
            has_multiple_biomes: false,
        }
    }

    pub(crate) fn push_chunk(&mut self, chunk: &Chunk) -> bool {
        let Some(palette) = SurfaceBiomePalette::from_chunk(chunk) else {
            return false;
        };
        let dx = palette.chunk_x - self.center_x;
        let dz = palette.chunk_z - self.center_z;
        if !(-1..=1).contains(&dx) || !(-1..=1).contains(&dz) {
            return false;
        }
        let slot = &mut self.palettes[((dx + 1) * 3 + dz + 1) as usize];
        if slot.is_some() {
            return false;
        }
        for &b in &palette.biomes {
            let word = (b >> 6) as usize;
            let bit = 1u64 << (b & 63);
            if (self.present_biomes[word] & bit) == 0 {
                self.present_biomes[word] |= bit;
                if !self.has_multiple_biomes {
                    if let Some(existing) = self.single_biome {
                        if existing != b {
                            self.single_biome = None;
                            self.has_multiple_biomes = true;
                        }
                    } else {
                        self.single_biome = Some(b);
                    }
                }
            }
        }
        *slot = Some(palette);
        true
    }

    #[inline]
    #[must_use]
    pub(crate) const fn contains_biome(&self, id: u8) -> bool {
        (self.present_biomes[(id >> 6) as usize] & (1u64 << (id & 63))) != 0
    }

    #[inline]
    #[must_use]
    pub(crate) const fn single_biome(&self) -> Option<u8> {
        self.single_biome
    }

    #[must_use]
    pub(crate) fn is_complete(&self) -> bool {
        self.palettes.iter().all(Option::is_some)
    }

    #[must_use]
    pub(crate) fn get_biome_id(&self, quart_x: i32, quart_y: i32, quart_z: i32) -> Option<u8> {
        let dx = (quart_x >> 2) - self.center_x;
        let dz = (quart_z >> 2) - self.center_z;
        if !(-1..=1).contains(&dx) || !(-1..=1).contains(&dz) {
            return None;
        }
        self.palettes[((dx + 1) * 3 + dz + 1) as usize]
            .as_ref()
            .and_then(|palette| palette.get_biome_id(quart_x, quart_y, quart_z))
    }
}

impl HeightLimitView for Cache {
    fn height(&self) -> u16 {
        let mid = ((self.size * self.size) >> 1) as usize;
        match &self.chunks[mid] {
            Chunk::Proto(chunk) => chunk.height(),
            Chunk::Level(_) => panic!(),
        }
    }

    fn bottom_y(&self) -> i16 {
        let mid = ((self.size * self.size) >> 1) as usize;
        match &self.chunks[mid] {
            Chunk::Proto(chunk) => chunk.bottom_y(),
            Chunk::Level(_) => panic!(),
        }
    }
}

impl BlockAccessor for Cache {
    fn get_block(&self, position: &BlockPos) -> &'static Block {
        GenerationCache::get_block_state(self, &position.0).to_block()
    }

    fn get_block_state(&self, position: &BlockPos) -> &'static BlockState {
        GenerationCache::get_block_state(self, &position.0).to_state()
    }

    fn get_block_state_id(&self, position: &BlockPos) -> BlockStateId {
        GenerationCache::get_block_state(self, &position.0)
    }

    fn get_block_and_state(&self, position: &BlockPos) -> (&'static Block, &'static BlockState) {
        let id = GenerationCache::get_block_state(self, &position.0);
        BlockState::from_id_with_block(id)
    }

    fn worldgen_without_skylight(&self) -> bool {
        let center = GenerationCache::get_center_chunk(self);
        center.bottom_y() == 0 && center.height() == 256
    }
}

impl GenerationCache for Cache {
    fn get_chunk_mut(&mut self, chunk_x: i32, chunk_z: i32) -> Option<&mut ProtoChunk> {
        let dx = chunk_x - self.x;
        let dz = chunk_z - self.z;

        if dx < 0 || dx >= self.size || dz < 0 || dz >= self.size {
            return None;
        }

        match &mut self.chunks[(dx * self.size + dz) as usize] {
            Chunk::Proto(chunk) => Some(chunk),
            Chunk::Level(_) => None,
        }
    }

    fn get_chunk(&self, chunk_x: i32, chunk_z: i32) -> Option<&ProtoChunk> {
        let dx = chunk_x - self.x;
        let dz = chunk_z - self.z;

        if dx < 0 || dx >= self.size || dz < 0 || dz >= self.size {
            return None;
        }

        match &self.chunks[(dx * self.size + dz) as usize] {
            Chunk::Proto(chunk) => Some(chunk),
            Chunk::Level(_) => None,
        }
    }

    fn try_get_proto_chunk(&self, chunk_x: i32, chunk_z: i32) -> Option<&ProtoChunk> {
        let dx = chunk_x - self.x;
        let dz = chunk_z - self.z;

        if dx < 0 || dx >= self.size || dz < 0 || dz >= self.size {
            return None;
        }

        match &self.chunks[(dx * self.size + dz) as usize] {
            Chunk::Proto(chunk) => Some(chunk),
            Chunk::Level(_) => None,
        }
    }

    // vanilla wraps a full neighbour in an `ImposterProtoChunk`, so its biomes take part in feature selection
    fn add_level_chunk_biomes(&self, chunk_x: i32, chunk_z: i32, biomes: &mut Vec<u8>) {
        let dx = chunk_x - self.x;
        let dz = chunk_z - self.z;

        if dx < 0 || dx >= self.size || dz < 0 || dz >= self.size {
            return;
        }

        if let Chunk::Level(data) = &self.chunks[(dx * self.size + dz) as usize] {
            let sections = data
                .section
                .biome_sections
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            for section in sections.iter() {
                // never matches: only visits the stored values
                let _ = section.contains_matching(|biome| {
                    if !biomes.contains(&biome) {
                        biomes.push(biome);
                    }
                    false
                });
            }
        }
    }

    fn get_center_chunk(&self) -> &ProtoChunk {
        let mid = ((self.size * self.size) >> 1) as usize;
        self.chunks[mid].get_proto_chunk()
    }

    fn get_center_chunk_mut(&mut self) -> &mut ProtoChunk {
        let mid = ((self.size * self.size) >> 1) as usize;
        self.chunks[mid].get_proto_chunk_mut()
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

    fn get_block_state(&self, pos: &Vector3<i32>) -> BlockStateId {
        let dx = (pos.x >> 4) - self.x;
        let dz = (pos.z >> 4) - self.z;
        // debug_assert!(dx < self.size && dz < self.size);
        // debug_assert!(dx >= 0 && dz >= 0);
        if !(dx < self.size && dz < self.size && dx >= 0 && dz >= 0) {
            // breakpoint here
            debug!(
                "illegal get_block_state {pos:?} cache pos ({}, {}) size {}",
                self.x, self.z, self.size
            );
            return BlockStateId::AIR;
        }
        match &self.chunks[(dx * self.size + dz) as usize] {
            Chunk::Level(data) => data
                .section
                .get_block_absolute_y((pos.x & 15) as usize, pos.y, (pos.z & 15) as usize)
                .unwrap_or(BlockStateId::AIR),

            Chunk::Proto(data) => data.get_block_state(pos),
        }
    }
    fn set_block_state(&mut self, pos: &Vector3<i32>, block_state: &BlockState) {
        let dx = (pos.x >> 4) - self.x;
        let dz = (pos.z >> 4) - self.z;
        // debug_assert!(dx < self.size && dz < self.size);
        // debug_assert!(dx >= 0 && dz >= 0);
        if !(dx < self.size && dz < self.size && dx >= 0 && dz >= 0) {
            // breakpoint here
            debug!(
                "illegal set_block_state {pos:?} cache pos ({}, {}) size {}",
                self.x, self.z, self.size
            );
            return;
        }
        match &mut self.chunks[(dx * self.size + dz) as usize] {
            // Vanilla wraps an already-full neighbour in `ImposterProtoChunk(levelChunk, allowWrites = false)`
            // (`ChunkStatusTasks`), whose `setBlockState` returns null without writing: features that reach into
            // a finished (e.g. old-terrain) chunk are cut off at its border and never change it.
            Chunk::Level(_) => {}
            // vanilla `WorldGenRegion.setBlock`: also marks the post-processing position of the state
            Chunk::Proto(data) => {
                data.set_block_state_marked(pos.x, pos.y, pos.z, block_state);
            }
        }
    }

    fn set_block_state_bulk_section(&mut self, pos: &Vector3<i32>, block_state: &BlockState) {
        let dx = (pos.x >> 4) - self.x;
        let dz = (pos.z >> 4) - self.z;
        if !(dx < self.size && dz < self.size && dx >= 0 && dz >= 0) {
            return;
        }
        match &mut self.chunks[(dx * self.size + dz) as usize] {
            // `BulkSectionAccess` writes the full neighbour's real section (no heightmap update, like vanilla's
            // `LevelChunkSection.setBlockState`); mark the chunk dirty so the spill is saved.
            Chunk::Level(data) => {
                let y_rel = pos.y - data.section.min_y;
                if y_rel < 0 {
                    return;
                }
                let written = data.section.set_block_if_no_heightmap_update(
                    (pos.x & 15) as usize,
                    y_rel as usize,
                    (pos.z & 15) as usize,
                    block_state.id,
                    |_| true,
                );
                if written.is_some_and(|old| old != block_state.id) {
                    data.dirty.store(true, std::sync::atomic::Ordering::Relaxed);
                }
            }
            Chunk::Proto(data) => {
                data.set_block_state(pos.x, pos.y, pos.z, block_state);
            }
        }
    }

    fn add_block_entity(&mut self, pos: &Vector3<i32>, nbt: NbtCompound) {
        let dx = (pos.x >> 4) - self.x;
        let dz = (pos.z >> 4) - self.z;
        if !(dx < self.size && dz < self.size && dx >= 0 && dz >= 0) {
            debug!(
                "illegal add_block_entity {pos:?} cache pos ({}, {}) size {}",
                self.x, self.z, self.size
            );
            return;
        }

        match &mut self.chunks[(dx * self.size + dz) as usize] {
            Chunk::Level(_) => {
                debug!("add_block_entity on non-proto chunk at {pos:?}");
            }
            Chunk::Proto(data) => {
                data.add_block_entity(nbt);
            }
        }
    }

    fn get_top_y(&self, heightmap: &HeightMap, x: i32, z: i32) -> i32 {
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

    fn top_motion_blocking_block_height_exclusive(&self, x: i32, z: i32) -> i32 {
        let dx = (x >> 4) - self.x;
        let dy = (z >> 4) - self.z;
        debug_assert!(dx < self.size && dy < self.size);
        debug_assert!(dx >= 0 && dy >= 0);
        match &self.chunks[(dx * self.size + dy) as usize] {
            Chunk::Level(data) => {
                let heightmap = data
                    .heightmap
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                let min_y = data.section.min_y;

                heightmap.get(ChunkHeightmapType::MotionBlocking, x, z, min_y) + 1
            }
            Chunk::Proto(data) => data.top_motion_blocking_block_height_exclusive(x, z),
        }
    }

    fn top_motion_blocking_block_no_leaves_height_exclusive(&self, x: i32, z: i32) -> i32 {
        let dx = (x >> 4) - self.x;
        let dy = (z >> 4) - self.z;
        debug_assert!(dx < self.size && dy < self.size);
        debug_assert!(dx >= 0 && dy >= 0);
        match &self.chunks[(dx * self.size + dy) as usize] {
            Chunk::Level(data) => {
                let heightmap = data
                    .heightmap
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                let min_y = data.section.min_y;
                heightmap.get(ChunkHeightmapType::MotionBlockingNoLeaves, x, z, min_y) + 1
            }
            Chunk::Proto(data) => data.top_motion_blocking_block_no_leaves_height_exclusive(x, z),
        }
    }

    fn top_block_height_exclusive(&self, x: i32, z: i32) -> i32 {
        let dx = (x >> 4) - self.x;
        let dy = (z >> 4) - self.z;
        debug_assert!(dx < self.size && dy < self.size);
        debug_assert!(dx >= 0 && dy >= 0);
        match &self.chunks[(dx * self.size + dy) as usize] {
            Chunk::Level(data) => {
                let heightmap = data
                    .heightmap
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                let min_y = data.section.min_y;
                heightmap.get(ChunkHeightmapType::WorldSurface, x, z, min_y) + 1
            }
            Chunk::Proto(data) => data.top_block_height_exclusive(x, z),
        }
    }

    fn top_block_wg_height_exclusive(&self, x: i32, z: i32) -> i32 {
        let dx = (x >> 4) - self.x;
        let dy = (z >> 4) - self.z;
        debug_assert!(dx < self.size && dy < self.size);
        debug_assert!(dx >= 0 && dy >= 0);
        match &self.chunks[(dx * self.size + dy) as usize] {
            Chunk::Level(data) => {
                let heightmap = data
                    .heightmap
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                let min_y = data.section.min_y;
                heightmap.get(ChunkHeightmapType::WorldSurface, x, z, min_y) + 1
            }
            Chunk::Proto(data) => data.top_block_wg_height_exclusive(x, z),
        }
    }

    fn ocean_floor_height_exclusive(&self, x: i32, z: i32) -> i32 {
        let dx = (x >> 4) - self.x;
        let dy = (z >> 4) - self.z;
        if dx < 0 || dy < 0 || dx >= self.size || dy >= self.size {
            return 0;
        }
        match &self.chunks[(dx * self.size + dy) as usize] {
            Chunk::Level(data) => level_ocean_floor_height_exclusive(data, x, z),
            Chunk::Proto(data) => data.ocean_floor_height_exclusive(x, z),
        }
    }

    fn ocean_floor_wg_height_exclusive(&self, x: i32, z: i32) -> i32 {
        let dx = (x >> 4) - self.x;
        let dy = (z >> 4) - self.z;
        if dx < 0 || dy < 0 || dx >= self.size || dy >= self.size {
            return 0;
        }
        match &self.chunks[(dx * self.size + dy) as usize] {
            // vanilla `ImposterProtoChunk.fixType`: a full chunk answers `OCEAN_FLOOR_WG` with `OCEAN_FLOOR`
            Chunk::Level(data) => level_ocean_floor_height_exclusive(data, x, z),
            Chunk::Proto(data) => data.ocean_floor_wg_height_exclusive(x, z),
        }
    }

    fn get_biome_for_terrain_gen(&self, x: i32, y: i32, z: i32) -> &'static Biome {
        let biome_pos = self.get_center_chunk().get_terrain_gen_biome_pos(x, y, z);
        let dx = (biome_pos.x >> 2) - self.x;
        let dz = (biome_pos.z >> 2) - self.z;
        let (dx, dz) = if dx < 0 || dz < 0 || dx >= self.size || dz >= self.size {
            // Position is outside the cache — fall back to the centre chunk's biome
            let mid = self.size / 2;
            (mid, mid)
        } else {
            (dx, dz)
        };
        match &self.chunks[(dx * self.size + dz) as usize] {
            Chunk::Level(data) => {
                // Could this happen?
                Biome::from_id(
                    data.section
                        .get_rough_biome_absolute_y(
                            (biome_coords::to_block(biome_pos.x) & 15) as usize,
                            biome_coords::to_block(biome_pos.y),
                            (biome_coords::to_block(biome_pos.z) & 15) as usize,
                        )
                        .unwrap_or(0),
                )
                .unwrap_or(&Biome::PLAINS)
            }
            Chunk::Proto(data) => data.get_biome(biome_pos.x, biome_pos.y, biome_pos.z),
        }
    }

    fn get_blending_data(
        &self,
        chunk_x: i32,
        chunk_z: i32,
    ) -> Option<&crate::generation::blender::blending_data::BlendingData> {
        let dx = chunk_x - self.x;
        let dz = chunk_z - self.z;

        if dx < 0 || dx >= self.size || dz < 0 || dz >= self.size {
            return None;
        }

        match &self.chunks[(dx * self.size + dz) as usize] {
            Chunk::Proto(chunk) => chunk.blending_data.as_ref(),
            Chunk::Level(data) => data.blending_data.as_ref(),
        }
    }

    fn is_air(&self, local_pos: &Vector3<i32>) -> bool {
        is_air(GenerationCache::get_block_state(self, local_pos))
    }

    fn get_sea_level(&self) -> i32 {
        self.get_center_chunk().get_sea_level()
    }
}

impl Cache {
    pub fn advance_all(
        &mut self,
        stage: StagedChunkEnum,
        generator: &generator::WorldGenerator,
        block_registry: &dyn WorldPortalExt,
        lighting_config: &LightingEngineConfig,
    ) {
        for index in 0..self.chunks.len() {
            self.advance_index(index, stage, generator, block_registry, lighting_config);
        }
    }

    pub fn advance_index(
        &mut self,
        index: usize,
        stage: StagedChunkEnum,
        generator: &generator::WorldGenerator,
        _block_registry: &dyn WorldPortalExt,
        _lighting_config: &LightingEngineConfig,
    ) {
        match &self.chunks[index] {
            Chunk::Level(_) => return,
            Chunk::Proto(chunk) if chunk.stage >= stage => return,
            Chunk::Proto(_) => {}
        }
        match stage {
            StagedChunkEnum::Empty => panic!("empty stage"),
            StagedChunkEnum::StructureStart => match generator {
                generator::WorldGenerator::Noise(noise_gen) => {
                    self.chunks[index]
                        .get_proto_chunk_mut()
                        .set_structure_starts(noise_gen);
                }
                generator::WorldGenerator::Flat(_) => {}
                generator::WorldGenerator::Custom(custom_gen) => {
                    custom_gen.set_structure_starts(self.chunks[index].get_proto_chunk_mut());
                }
            },
            StagedChunkEnum::StructureReferences => match generator {
                generator::WorldGenerator::Noise(noise_gen) => {
                    self.chunks[index]
                        .get_proto_chunk_mut()
                        .set_structure_references(noise_gen);
                }
                generator::WorldGenerator::Flat(_) => {}
                generator::WorldGenerator::Custom(custom_gen) => {
                    custom_gen.set_structure_references(self.chunks[index].get_proto_chunk_mut());
                }
            },
            StagedChunkEnum::Biomes => match generator {
                generator::WorldGenerator::Noise(noise_gen) => {
                    self.chunks[index]
                        .get_proto_chunk_mut()
                        .step_to_biomes(noise_gen);
                }
                generator::WorldGenerator::Flat(flat_gen) => {
                    flat_gen.step_to_biomes(self.chunks[index].get_proto_chunk_mut());
                }
                generator::WorldGenerator::Custom(custom_gen) => {
                    custom_gen.step_to_biomes(self.chunks[index].get_proto_chunk_mut());
                }
            },
            _ => {}
        }
    }

    /// The block resolution biomes of the centre chunk from the noise cells of it and its eight neighbours; `None` while
    /// a neighbour is missing.
    fn bake_block_biomes(&mut self, mid: usize, biome_zoom_seed: i64) -> Option<Box<[u8]>> {
        let taken = self.surface_biomes.take();
        let center = self.chunks[mid].get_proto_chunk();
        let neighborhood = if let Some(neighborhood) = taken {
            *neighborhood
        } else {
            let mut neighborhood = SurfaceBiomeNeighborhood::new(center.x, center.z);
            for chunk in &self.chunks {
                neighborhood.push_chunk(chunk);
            }
            neighborhood
        };
        if !neighborhood.is_complete() {
            return None;
        }
        let min_y = i32::from(center.bottom_y());
        let section_count = usize::from(center.height()) / 16;
        let min_quart_y = biome_coords::from_block(min_y);
        let max_quart_y = min_quart_y + (section_count * 4) as i32 - 1;
        let _ = biome_zoom_seed;
        Some(
            crate::biome::cached_chunk_resolver::CachedChunkBiomeResolver::halo_from_fn(
                center.x,
                center.z,
                min_y,
                section_count,
                |quart_x, quart_y, quart_z| {
                    neighborhood
                        .get_biome_id(quart_x, quart_y.clamp(min_quart_y, max_quart_y), quart_z)
                        .unwrap_or(0)
                },
            ),
        )
    }

    /// Hands the `Decorate` stage of a one chunk cache the eight neighbours it reads (clones of the chunks as the
    /// carvers left them), in `(dx + 1) * 3 + dz + 1` order with `None` in the centre's slot.
    pub(crate) fn set_decorate_neighbours(&mut self, neighbours: Box<[Option<Chunk>; 9]>) {
        self.decorate_neighbours = Some(neighbours);
    }

    /// Runs the features and structure pieces of the centre chunk on private copies of the 3x3 area and returns what
    /// they changed. The chunks of this cache are not modified.
    #[expect(
        clippy::too_many_lines,
        reason = "one flat sequence that follows vanilla's source"
    )]
    #[expect(
        clippy::items_after_statements,
        reason = "the helper sits next to its only use"
    )]
    fn decorate(
        &mut self,
        block_registry: &dyn WorldPortalExt,
        random_config: &crate::generation::GlobalRandomConfig,
        second_pass: bool,
    ) -> Decoration {
        let mid = ((self.size * self.size) >> 1) as usize;
        let (cx, cz) = {
            let c = self.chunks[mid].get_proto_chunk();
            (c.x, c.z)
        };
        let started = std::time::Instant::now();
        let mut work = Self::new(cx - 1, cz - 1, 3);
        let mut neighbours = self.decorate_neighbours.take();
        for dx in -1..=1i32 {
            for dz in -1..=1i32 {
                let chunk = if dx == 0 && dz == 0 {
                    Some(Chunk::Proto(Box::new(
                        self.chunks[mid].get_proto_chunk().clone_for_decoration(),
                    )))
                } else if let Some(n) = neighbours.as_mut() {
                    n[((dx + 1) * 3 + dz + 1) as usize].take()
                } else {
                    // a bigger cache (single chunk generation, harness): the neighbours are part of it
                    let ddx = cx + dx - self.x;
                    let ddz = cz + dz - self.z;
                    if ddx < 0 || ddz < 0 || ddx >= self.size || ddz >= self.size {
                        None
                    } else {
                        Some(match &self.chunks[(ddx * self.size + ddz) as usize] {
                            Chunk::Proto(p) => Chunk::Proto(Box::new(p.clone_for_decoration())),
                            Chunk::Level(l) => Chunk::Level(l.clone()),
                        })
                    }
                };
                work.chunks
                    .push(chunk.expect("decoration needs the 3x3 area around the chunk"));
            }
        }
        let trace = std::env::var_os("PUMPKIN_TRACE_DECORATION").is_some();
        let input_hashes: Vec<Vec<u64>> = if trace {
            work.chunks
                .iter()
                .map(|c| match c {
                    Chunk::Proto(p) => p.debug_hash_parts(),
                    Chunk::Level(_) => vec![1],
                })
                .collect()
        } else {
            Vec::new()
        };
        let pristine = Arc::new(crate::generation::proto_chunk::PristineHeights::new(
            cx,
            cz,
            std::array::from_fn(|i| match &work.chunks[i] {
                Chunk::Proto(p) => Some(&**p),
                Chunk::Level(_) => None,
            }),
        ));
        let mut own_pre = Vec::new();
        if second_pass {
            // the first-pass writes of the chunks that come before this one in the fixed order are already in the area
            // the features run on (what a sequential order would have given them)
            let sources = std::mem::take(&mut self.decoration_sources);
            let mut ordered: Vec<&Arc<Decoration>> = sources.iter().collect();
            ordered.sort_by_key(|d| (d.x, d.z));
            for source in ordered {
                if (source.x, source.z) == (cx, cz) {
                    own_pre.clone_from(&source.pre);
                    continue;
                }
                if (source.x, source.z) > (cx, cz) {
                    continue;
                }
                for target in &source.pre {
                    // the source comes from saved chunk data, so the sum may be anything
                    let (ox, oz) = (
                        source.x.wrapping_add(i32::from(target.dx)).wrapping_sub(cx),
                        source.z.wrapping_add(i32::from(target.dz)).wrapping_sub(cz),
                    );
                    if !(-1..=1).contains(&ox) || !(-1..=1).contains(&oz) {
                        continue;
                    }
                    if let Chunk::Proto(chunk) =
                        &mut work.chunks[((ox + 1) * 3 + (oz + 1)) as usize]
                    {
                        chunk.apply_delta(target);
                    }
                }
            }
        }
        let marks: [Option<ChunkMark>; 9] = std::array::from_fn(|i| match &work.chunks[i] {
            Chunk::Proto(p) => Some(ChunkMark::of(p)),
            Chunk::Level(_) => None,
        });
        work.chunks[4].get_proto_chunk_mut().pristine_heights = Some(pristine);
        work.chunks[4].get_proto_chunk_mut().structure_cells = Some(Vec::new());
        let run_started = std::time::Instant::now();
        decoration::STATS_NS[3].fetch_add(
            (run_started - started).as_nanos() as u64,
            std::sync::atomic::Ordering::Relaxed,
        );
        drop(crate::generation::structure::structures::take_placed_marks());
        ProtoChunk::generate_features_and_structure(&mut work, block_registry, random_config);
        let marks_placed = crate::generation::structure::structures::take_placed_marks();
        decoration::STATS_NS[0].fetch_add(
            run_started.elapsed().as_nanos() as u64,
            std::sync::atomic::Ordering::Relaxed,
        );
        let collect_started = std::time::Instant::now();
        let structure_cells = work.chunks[4].get_proto_chunk_mut().structure_cells.take();
        let after: [Option<&ProtoChunk>; 9] = std::array::from_fn(|i| match &work.chunks[i] {
            Chunk::Proto(p) => Some(&**p),
            Chunk::Level(_) => None,
        });
        let mut result = decoration::collect(cx, cz, &after, &marks);
        result.set_structure_cells(structure_cells.unwrap_or_default());
        result.marks = marks_placed;
        if second_pass {
            result.pre = own_pre;
        } else {
            result.pre = std::mem::take(&mut result.targets);
        }
        decoration::STATS_NS[1].fetch_add(
            collect_started.elapsed().as_nanos() as u64,
            std::sync::atomic::Ordering::Relaxed,
        );
        decoration::STATS_COUNT[0].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if trace {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            use std::hash::{Hash, Hasher};
            for t in result.targets.iter().chain(result.pre.iter()) {
                (t.dx, t.dz, t.blocks.len()).hash(&mut h);
                for (i, s) in &t.blocks {
                    (i, s.as_u16()).hash(&mut h);
                }
            }
            crate::trace_line(format_args!(
                "decoration trace: decorate ({cx},{cz}) in {input_hashes:x?} out {:x}",
                h.finish()
            ));
        }
        result
    }

    /// The `Features` stage of the noise generator: applies the decorations aimed at the centre chunk, in a fixed
    /// order. A one chunk cache gets them in `decoration_sources`; a bigger cache (single chunk generation, the
    /// isolated parity harness) only holds the centre's own decoration and applies it to every chunk it reaches.
    fn merge_decorations(&mut self) {
        let mid = ((self.size * self.size) >> 1) as usize;
        let started = std::time::Instant::now();
        let _stats = defer_stats(started);
        if self.size == 1 || !self.decoration_sources.is_empty() {
            let sources = std::mem::take(&mut self.decoration_sources);
            let center = self.chunks[mid].get_proto_chunk_mut();
            sources
                .iter()
                .filter(|source| (source.x, source.z) == (center.x, center.z))
                .flat_map(|source| &source.marks)
                .for_each(crate::generation::structure::structures::PlacedMark::commit);
            decoration::merge_into(center, &sources);
        } else if let Some(own) = self.decoration.clone() {
            let (cx, cz) = {
                let c = self.chunks[mid].get_proto_chunk();
                (c.x, c.z)
            };
            own.marks
                .iter()
                .for_each(crate::generation::structure::structures::PlacedMark::commit);
            for target in &own.targets {
                let ddx = cx + i32::from(target.dx) - self.x;
                let ddz = cz + i32::from(target.dz) - self.z;
                if ddx < 0 || ddz < 0 || ddx >= self.size || ddz >= self.size {
                    continue;
                }
                if let Chunk::Proto(chunk) = &mut self.chunks[(ddx * self.size + ddz) as usize] {
                    chunk.apply_delta(target);
                }
            }
        }
        self.chunks[mid].get_proto_chunk_mut().stage = StagedChunkEnum::Features;
    }

    #[must_use]
    pub fn new(x: i32, z: i32, size: i32) -> Self {
        Self {
            x,
            z,
            size,
            chunks: Vec::with_capacity((size * size) as usize),
            surface_biomes: None,
            decorate_neighbours: None,
            decoration: None,
            decoration_sources: Vec::new(),
            second_pass: false,
        }
    }

    pub(crate) fn set_surface_biomes(&mut self, biomes: SurfaceBiomeNeighborhood) {
        debug_assert!(biomes.is_complete());
        self.surface_biomes = Some(Box::new(biomes));
    }

    fn prepare_surface_biomes(&mut self) {
        if self.surface_biomes.is_some() || self.size < 3 {
            return;
        }
        let center_x = self.x + self.size / 2;
        let center_z = self.z + self.size / 2;
        let mut neighborhood = SurfaceBiomeNeighborhood::new(center_x, center_z);
        for chunk_x in center_x - 1..=center_x + 1 {
            for chunk_z in center_z - 1..=center_z + 1 {
                let dx = chunk_x - self.x;
                let dz = chunk_z - self.z;
                let index = (dx * self.size + dz) as usize;
                if !neighborhood.push_chunk(&self.chunks[index]) {
                    return;
                }
            }
        }
        self.surface_biomes = Some(Box::new(neighborhood));
    }
    #[allow(clippy::too_many_lines)]
    pub fn advance(
        &mut self,
        stage: StagedChunkEnum,
        generator: &generator::WorldGenerator,
        block_registry: &dyn WorldPortalExt,
        lighting_config: &LightingEngineConfig,
    ) {
        if stage == StagedChunkEnum::Surface {
            self.prepare_surface_biomes();
        }
        let mid = ((self.size * self.size) >> 1) as usize;
        match &self.chunks[mid] {
            Chunk::Level(_) => return,
            Chunk::Proto(chunk) if chunk.stage >= stage => return,
            Chunk::Proto(_) => {}
        }
        match stage {
            StagedChunkEnum::Empty => panic!("empty stage"),
            StagedChunkEnum::StructureStart => match generator {
                generator::WorldGenerator::Noise(noise_gen) => {
                    self.chunks[mid]
                        .get_proto_chunk_mut()
                        .set_structure_starts(noise_gen);
                }
                generator::WorldGenerator::Flat(_) => {
                    self.chunks[mid].get_proto_chunk_mut().stage = StagedChunkEnum::StructureStart;
                }
                generator::WorldGenerator::Custom(custom_gen) => {
                    custom_gen.set_structure_starts(self.chunks[mid].get_proto_chunk_mut());
                    self.chunks[mid].get_proto_chunk_mut().stage = StagedChunkEnum::StructureStart;
                }
            },
            StagedChunkEnum::StructureReferences => match generator {
                generator::WorldGenerator::Noise(noise_gen) => {
                    self.chunks[mid]
                        .get_proto_chunk_mut()
                        .set_structure_references(noise_gen);
                }
                generator::WorldGenerator::Flat(_) => {
                    self.chunks[mid].get_proto_chunk_mut().stage =
                        StagedChunkEnum::StructureReferences;
                }
                generator::WorldGenerator::Custom(custom_gen) => {
                    custom_gen.set_structure_references(self.chunks[mid].get_proto_chunk_mut());
                    self.chunks[mid].get_proto_chunk_mut().stage =
                        StagedChunkEnum::StructureReferences;
                }
            },
            StagedChunkEnum::Biomes => match generator {
                generator::WorldGenerator::Noise(noise_gen) => {
                    self.chunks[mid]
                        .get_proto_chunk_mut()
                        .step_to_biomes(noise_gen);
                }
                generator::WorldGenerator::Flat(flat_gen) => {
                    flat_gen.step_to_biomes(self.chunks[mid].get_proto_chunk_mut());
                }
                generator::WorldGenerator::Custom(custom_gen) => {
                    custom_gen.step_to_biomes(self.chunks[mid].get_proto_chunk_mut());
                }
            },
            StagedChunkEnum::Noise => match generator {
                generator::WorldGenerator::Noise(noise_gen) => {
                    self.chunks[mid]
                        .get_proto_chunk_mut()
                        .step_to_noise(noise_gen);
                }
                generator::WorldGenerator::Flat(flat_gen) => {
                    flat_gen.step_to_noise(self.chunks[mid].get_proto_chunk_mut());
                }
                generator::WorldGenerator::Custom(custom_gen) => {
                    custom_gen.step_to_noise(self.chunks[mid].get_proto_chunk_mut());
                }
            },
            StagedChunkEnum::Surface => match generator {
                generator::WorldGenerator::Noise(noise_gen) => {
                    let surface_biomes = self
                        .surface_biomes
                        .take()
                        .expect("surface stage requires a complete biome neighborhood");
                    self.chunks[mid]
                        .get_proto_chunk_mut()
                        .step_to_surface(noise_gen, &surface_biomes);
                }
                generator::WorldGenerator::Flat(flat_gen) => {
                    flat_gen.step_to_surface(self.chunks[mid].get_proto_chunk_mut());
                }
                generator::WorldGenerator::Custom(custom_gen) => {
                    custom_gen.step_to_surface(self.chunks[mid].get_proto_chunk_mut());
                }
            },
            StagedChunkEnum::Carvers => match generator {
                generator::WorldGenerator::Noise(noise_gen) => {
                    self.chunks[mid]
                        .get_proto_chunk_mut()
                        .step_to_carvers(noise_gen);
                }
                generator::WorldGenerator::Flat(flat_gen) => {
                    flat_gen.step_to_carvers(self.chunks[mid].get_proto_chunk_mut());
                }
                generator::WorldGenerator::Custom(custom_gen) => {
                    custom_gen.step_to_carvers(self.chunks[mid].get_proto_chunk_mut());
                }
            },
            StagedChunkEnum::Decorate => match generator {
                generator::WorldGenerator::Noise(noise_gen) => {
                    let decoration = self.decorate(block_registry, &noise_gen.random_config, false);
                    self.decoration = Some(Arc::new(decoration));
                    self.chunks[mid].get_proto_chunk_mut().stage = StagedChunkEnum::Decorate;
                }
                generator::WorldGenerator::Flat(_) | generator::WorldGenerator::Custom(_) => {
                    self.chunks[mid].get_proto_chunk_mut().stage = StagedChunkEnum::Decorate;
                }
            },
            StagedChunkEnum::Refine => match generator {
                generator::WorldGenerator::Noise(noise_gen) => {
                    if (self.size == 1 || !self.decoration_sources.is_empty()) && self.second_pass {
                        let decoration =
                            self.decorate(block_registry, &noise_gen.random_config, true);
                        self.decoration = Some(Arc::new(decoration));
                    } else {
                        // one pass (the default), or a cache that holds no decorated neighbours (the isolated harness):
                        // the first pass is the result
                        let (cx, cz) = {
                            let c = self.chunks[mid].get_proto_chunk();
                            (c.x, c.z)
                        };
                        let first = self
                            .decoration_sources
                            .iter()
                            .find(|d| (d.x, d.z) == (cx, cz))
                            .cloned()
                            .or_else(|| self.decoration.take());
                        self.decoration_sources.clear();
                        if let Some(first) = first {
                            self.decoration = Some(Arc::new(Decoration {
                                x: first.x,
                                z: first.z,
                                targets: first.pre.clone(),
                                pre: Vec::new(),
                                marks: first.marks.clone(),
                            }));
                        }
                    }
                    self.chunks[mid].get_proto_chunk_mut().stage = StagedChunkEnum::Refine;
                }
                generator::WorldGenerator::Flat(_) | generator::WorldGenerator::Custom(_) => {
                    self.chunks[mid].get_proto_chunk_mut().stage = StagedChunkEnum::Refine;
                }
            },
            StagedChunkEnum::Features => match generator {
                generator::WorldGenerator::Noise(_) => self.merge_decorations(),
                generator::WorldGenerator::Flat(_) => {
                    self.chunks[mid].get_proto_chunk_mut().stage = StagedChunkEnum::Features;
                }
                generator::WorldGenerator::Custom(custom_gen) => {
                    custom_gen.step_to_features(self, block_registry);
                }
            },
            StagedChunkEnum::Lighting => {
                thread_local! {
                    static LIGHT_ENGINE: std::cell::RefCell<crate::lighting::LightEngine> =
                        std::cell::RefCell::new(crate::lighting::LightEngine::new());
                }
                LIGHT_ENGINE.with(|engine| {
                    engine.borrow_mut().initialize_light(
                        self,
                        lighting_config,
                        generator.dimension().has_skylight,
                    );
                });
                // Only set stage to Lighting if it wasn't already at Lighting or higher
                // (initialize_light may short-circuit for already-lit chunks)
                let chunk = self.chunks[mid].get_proto_chunk_mut();
                if chunk.stage < StagedChunkEnum::Lighting {
                    chunk.stage = StagedChunkEnum::Lighting;
                }
            }
            StagedChunkEnum::Spawn => {
                ProtoChunk::spawn_mobs(self, block_registry);
            }
            StagedChunkEnum::Full => {
                let chunk = self.chunks[mid].get_proto_chunk_mut();
                debug_assert_eq!(chunk.stage, StagedChunkEnum::Spawn);
                chunk.stage = StagedChunkEnum::Full;
                // vanilla's `biomes` status: the zoom of the noise cells, read with the neighbours' cells around it
                let halo = self.bake_block_biomes(mid, crate::biome::hash_seed(generator.seed()));
                self.chunks[mid].upgrade_to_level_chunk(generator.dimension(), lighting_config);
                if let (Some(halo), Chunk::Level(data)) = (halo, &self.chunks[mid]) {
                    data.section.set_biome_halo(halo);
                }
            }
            StagedChunkEnum::None => {}
        }
    }
}

/// Adds the time since `started` to the merge counter when dropped.
fn defer_stats(started: std::time::Instant) -> impl Drop {
    struct Guard(std::time::Instant);
    impl Drop for Guard {
        fn drop(&mut self) {
            decoration::STATS_NS[2].fetch_add(
                self.0.elapsed().as_nanos() as u64,
                std::sync::atomic::Ordering::Relaxed,
            );
            decoration::STATS_COUNT[1].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
    }
    Guard(started)
}

#[cfg(test)]
mod tests {
    use super::{Chunk, SurfaceBiomeNeighborhood};
    use crate::chunk::ChunkData;
    use pumpkin_data::biome::Biome;

    #[test]
    fn surface_biome_snapshot_copies_level_chunk_palettes() {
        let chunk = ChunkData::empty_sync(12, -4);
        chunk.section.set_relative_biome(3, 0, 2, Biome::DESERT.id);

        let mut neighborhood = SurfaceBiomeNeighborhood::new(12, -4);
        assert!(neighborhood.push_chunk(&Chunk::Level(chunk)));
        assert_eq!(
            neighborhood.get_biome_id(12 * 4 + 3, -16, -4 * 4 + 2),
            Some(Biome::DESERT.id)
        );
        assert_eq!(neighborhood.get_biome_id(13 * 4, -16, -4 * 4), None);
    }
}
