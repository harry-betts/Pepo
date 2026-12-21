//! A rectangle of scratch [`ProtoChunk`]s acting as a [`GenerationCache`] with a movable centre chunk.
//!
//! `/place structure` copies the touched part of the live level into scratch chunks, lets the pieces write into them the
//! way vanilla's `StructureStart.placeInChunk` writes into the level (pieces read and write the neighbouring chunks
//! too) and applies the difference back.

use pumpkin_data::biome::Biome;
use pumpkin_data::fluid::{Fluid, FluidState};
use pumpkin_data::{Block, BlockState, BlockStateId};
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_util::HeightMap;
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::math::vector3::Vector3;

use crate::ProtoChunk;
use crate::generation::blender::blending_data::BlendingData;
use crate::generation::height_limit::HeightLimitView;
use crate::generation::proto_chunk::GenerationCache;
use crate::world::BlockAccessor;

pub struct ScratchRegion {
    min_x: i32,
    min_z: i32,
    width: i32,
    depth: i32,
    chunks: Vec<ProtoChunk>,
    center: usize,
}

impl ScratchRegion {
    /// `chunks` must cover the rectangle `min_x..min_x + width`, `min_z..min_z + depth` in `x`-major order.
    #[must_use]
    pub fn new(min_x: i32, min_z: i32, width: i32, depth: i32, chunks: Vec<ProtoChunk>) -> Self {
        assert_eq!(chunks.len(), (width * depth) as usize);
        Self {
            min_x,
            min_z,
            width,
            depth,
            chunks,
            center: 0,
        }
    }

    fn index(&self, chunk_x: i32, chunk_z: i32) -> Option<usize> {
        let dx = chunk_x - self.min_x;
        let dz = chunk_z - self.min_z;
        (dx >= 0 && dz >= 0 && dx < self.width && dz < self.depth)
            .then(|| (dx * self.depth + dz) as usize)
    }

    /// Makes the chunk at (`chunk_x`, `chunk_z`) the centre chunk (returns false when outside the region).
    pub fn set_center(&mut self, chunk_x: i32, chunk_z: i32) -> bool {
        self.index(chunk_x, chunk_z).is_some_and(|index| {
            self.center = index;
            true
        })
    }

    #[must_use]
    pub fn into_chunks(self) -> Vec<ProtoChunk> {
        self.chunks
    }

    #[must_use]
    pub fn chunks(&self) -> &[ProtoChunk] {
        &self.chunks
    }

    fn at(&self, x: i32, z: i32) -> Option<&ProtoChunk> {
        self.index(x >> 4, z >> 4).map(|i| &self.chunks[i])
    }
}

impl HeightLimitView for ScratchRegion {
    fn height(&self) -> u16 {
        self.chunks[0].height()
    }

    fn bottom_y(&self) -> i16 {
        self.chunks[0].bottom_y()
    }
}

impl BlockAccessor for ScratchRegion {
    fn get_block(&self, position: &BlockPos) -> &'static Block {
        Block::from_state_id(GenerationCache::get_block_state(self, &position.0))
    }

    fn get_block_state(&self, position: &BlockPos) -> &'static BlockState {
        BlockState::from_id(GenerationCache::get_block_state(self, &position.0))
    }

    fn get_block_state_id(&self, position: &BlockPos) -> BlockStateId {
        GenerationCache::get_block_state(self, &position.0)
    }

    fn get_block_and_state(&self, position: &BlockPos) -> (&'static Block, &'static BlockState) {
        BlockState::from_id_with_block(GenerationCache::get_block_state(self, &position.0))
    }
}

impl GenerationCache for ScratchRegion {
    fn get_center_chunk_mut(&mut self) -> &mut ProtoChunk {
        &mut self.chunks[self.center]
    }

    fn get_center_chunk(&self) -> &ProtoChunk {
        &self.chunks[self.center]
    }

    fn get_chunk_mut(&mut self, chunk_x: i32, chunk_z: i32) -> Option<&mut ProtoChunk> {
        let index = self.index(chunk_x, chunk_z)?;
        Some(&mut self.chunks[index])
    }

    fn get_chunk(&self, chunk_x: i32, chunk_z: i32) -> Option<&ProtoChunk> {
        let index = self.index(chunk_x, chunk_z)?;
        Some(&self.chunks[index])
    }

    fn try_get_proto_chunk(&self, chunk_x: i32, chunk_z: i32) -> Option<&ProtoChunk> {
        self.get_chunk(chunk_x, chunk_z)
    }

    fn get_block_state(&self, pos: &Vector3<i32>) -> BlockStateId {
        self.at(pos.x, pos.z)
            .map_or(BlockStateId::AIR, |chunk| chunk.get_block_state(pos))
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
        if let Some(index) = self.index(pos.x >> 4, pos.z >> 4) {
            self.chunks[index].set_block_state(pos.x, pos.y, pos.z, block_state);
        }
    }

    fn add_block_entity(&mut self, pos: &Vector3<i32>, nbt: NbtCompound) {
        if let Some(index) = self.index(pos.x >> 4, pos.z >> 4) {
            self.chunks[index].add_block_entity(nbt);
        }
    }

    fn top_motion_blocking_block_height_exclusive(&self, x: i32, z: i32) -> i32 {
        self.at(x, z)
            .map_or(0, |c| c.top_motion_blocking_block_height_exclusive(x, z))
    }

    fn top_motion_blocking_block_no_leaves_height_exclusive(&self, x: i32, z: i32) -> i32 {
        self.at(x, z).map_or(0, |c| {
            c.top_motion_blocking_block_no_leaves_height_exclusive(x, z)
        })
    }

    fn get_top_y(&self, heightmap: &HeightMap, x: i32, z: i32) -> i32 {
        self.at(x, z).map_or(0, |c| c.get_top_y(heightmap, x, z))
    }

    fn top_block_height_exclusive(&self, x: i32, z: i32) -> i32 {
        self.at(x, z)
            .map_or(0, |c| c.top_block_height_exclusive(x, z))
    }

    fn ocean_floor_height_exclusive(&self, x: i32, z: i32) -> i32 {
        self.at(x, z)
            .map_or(0, |c| c.ocean_floor_height_exclusive(x, z))
    }

    fn is_air(&self, local_pos: &Vector3<i32>) -> bool {
        GenerationCache::get_block_state(self, local_pos) == BlockStateId::AIR
            || BlockState::from_id(GenerationCache::get_block_state(self, local_pos)).is_air()
    }

    fn get_biome_for_terrain_gen(&self, x: i32, y: i32, z: i32) -> &'static Biome {
        self.get_center_chunk().get_terrain_gen_biome(x, y, z)
    }

    fn get_blending_data(&self, _chunk_x: i32, _chunk_z: i32) -> Option<&BlendingData> {
        None
    }

    fn get_sea_level(&self) -> i32 {
        self.get_center_chunk().get_sea_level()
    }
}
