//! Vanilla `DebugLevelSource` (DIMN-08): a grid of every block state at y=70 over a barrier floor at y=60.
use super::CustomChunkGenerator;
use crate::chunk_system::StagedChunkEnum;
use crate::generation::Seed;
use crate::generation::positions::chunk_pos::{start_block_x, start_block_z};
use crate::generation::proto_chunk::ProtoChunk;
use pumpkin_data::dimension::Dimension;
use pumpkin_data::{Block, BlockState, BlockStateId};

const BLOCK_Y: i32 = 70;
const BARRIER_Y: i32 = 60;

pub struct DebugGenerator {
    seed: u64,
    dimension: Dimension,
    grid_width: i32,
    grid_height: i32,
}

impl DebugGenerator {
    #[must_use]
    pub fn new(seed: Seed, dimension: Dimension) -> Self {
        let count = i32::from(BlockStateId::COUNT);
        let grid_width = f64::from(count).sqrt().ceil() as i32;
        let grid_height = (f64::from(count) / f64::from(grid_width)).ceil() as i32;
        Self {
            seed: seed.0,
            dimension,
            grid_width,
            grid_height,
        }
    }

    /// Vanilla `DebugLevelSource.getBlockStateFor`.
    fn state_for(&self, x: i32, z: i32) -> &'static BlockState {
        if x > 0 && z > 0 && x % 2 != 0 && z % 2 != 0 {
            let gx = x / 2;
            let gz = z / 2;
            if gx <= self.grid_width && gz <= self.grid_height {
                let idx = (gx * self.grid_width + gz).abs();
                if let Ok(idx) = u16::try_from(idx)
                    && let Some(id) = BlockStateId::new(idx)
                {
                    return id.to_state();
                }
            }
        }
        Block::AIR.default_state
    }
}

impl CustomChunkGenerator for DebugGenerator {
    fn dimension(&self) -> &Dimension {
        &self.dimension
    }

    fn seed(&self) -> u64 {
        self.seed
    }

    fn step_to_noise(&self, chunk: &mut ProtoChunk) {
        let start_x = start_block_x(chunk.x);
        let start_z = start_block_z(chunk.z);
        for dx in 0..16 {
            for dz in 0..16 {
                let (x, z) = (start_x + dx, start_z + dz);
                chunk.set_block_state(x, BARRIER_Y, z, Block::BARRIER.default_state);
                let state = self.state_for(x, z);
                if !state.is_air() {
                    chunk.set_block_state(x, BLOCK_Y, z, state);
                }
            }
        }
        chunk.stage = StagedChunkEnum::Noise;
    }
}
