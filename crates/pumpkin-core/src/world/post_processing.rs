//! Vanilla `LevelChunk.postProcessGeneration`, run when a generated chunk starts ticking (`ChunkMap.prepareTickingChunk`).
//!
//! Generation marks positions (`ChunkAccess.markPosForPostprocessing`, see `pumpkin_world::chunk::post_processing`):
//! the water above structure / feature magma and soul sand, placed mushrooms, and the fences, torches, ladders and
//! bars of structure pieces. For each one, in section order:
//! * a cell with a fluid runs that fluid's tick at once,
//! * a liquid block (water, lava) runs its block tick (water above magma or soul sand becomes a bubble column),
//! * any other block takes `Block.updateFromNeighbourShapes` (fence connections, unsupported torches drop, ...),
//!   set without neighbour updates (vanilla flags 276).

use std::sync::Arc;

use pumpkin_data::{Block, BlockId};
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::math::vector2::Vector2;
use pumpkin_world::world::BlockFlags;

use super::World;
use crate::block::OnScheduledTickArgs;

impl World {
    /// Runs the pending post-processing of `chunk_pos` (no-op without marks). Marks on the chunk's border whose
    /// horizontal neighbour chunk is not loaded yet are kept: the pass reads the neighbours, and vanilla only runs it
    /// with every neighbour loaded. They are retried when that neighbour loads (see [`Self::retry_post_processing_near`]).
    /// Queues a chunk that just became active and loaded (vanilla `prepareTickingChunk`) when it has marks.
    pub(super) fn queue_post_processing(&self, chunk_pos: Vector2<i32>) {
        if self
            .level
            .read_chunk_sync(&chunk_pos, |chunk| chunk.has_post_processing())
            .unwrap_or(false)
        {
            self.pending_post_processing.push(chunk_pos);
        }
    }

    pub(super) fn run_pending_post_processing(self: &Arc<Self>) {
        while let Some(chunk_pos) = self.pending_post_processing.pop() {
            self.post_process_generation(chunk_pos);
        }
    }

    pub(super) fn post_process_generation(self: &Arc<Self>, chunk_pos: Vector2<i32>) {
        let Some(marks) = self.level.read_chunk_sync(&chunk_pos, |chunk| {
            chunk
                .has_post_processing()
                .then(|| chunk.take_post_processing())
        }) else {
            return;
        };
        let Some(marks) = marks else {
            return;
        };
        let loaded = |dx: i32, dz: i32| {
            self.level
                .is_chunk_loaded(&Vector2::new(chunk_pos.x + dx, chunk_pos.y + dz))
        };
        let (west, east, north, south) = (loaded(-1, 0), loaded(1, 0), loaded(0, -1), loaded(0, 1));
        let mut kept = Vec::new();
        for pos in marks {
            let (lx, lz) = (pos.0.x & 15, pos.0.z & 15);
            if (lx == 0 && !west)
                || (lx == 15 && !east)
                || (lz == 0 && !north)
                || (lz == 15 && !south)
            {
                kept.push(pos);
                continue;
            }
            self.post_process_pos(&pos);
        }
        if !kept.is_empty() {
            let min_y = self.dimension.min_y;
            let entries: Vec<u32> = kept
                .iter()
                .map(|p| {
                    let local_y = p.0.y - min_y;
                    pumpkin_world::chunk::post_processing::pack(local_y >> 4, p.0.x, p.0.y, p.0.z)
                })
                .collect();
            self.level.read_chunk_sync(&chunk_pos, |chunk| {
                chunk.set_post_processing(&entries);
            });
        }
    }

    fn post_process_pos(self: &Arc<Self>, pos: &BlockPos) {
        let state_id = self.get_block_state_id(pos);
        let fluid = Self::get_fluid_from_state_id(state_id);
        if fluid.id != pumpkin_data::fluid::Fluid::EMPTY.id
            && let Some(behaviour) = self.block_registry.get_pumpkin_fluid(fluid.id)
        {
            behaviour.on_scheduled_tick(self, fluid, pos);
        }
        let block = Block::from_state_id(state_id);
        if matches!(block.id, BlockId::WATER | BlockId::LAVA) {
            // vanilla `state.tick(level, pos, random)` on the state read before the fluid tick
            if let Some(behaviour) = self.block_registry.get_pumpkin_block(block.id) {
                behaviour.on_scheduled_tick(OnScheduledTickArgs {
                    world: self,
                    block,
                    position: pos,
                });
            }
            return;
        }
        let new_state = self.update_from_neighbor_shapes(state_id, pos);
        if new_state != state_id {
            self.set_block_state(
                pos,
                new_state,
                BlockFlags::NOTIFY_LISTENERS
                    | BlockFlags::FORCE_STATE
                    | BlockFlags::SKIP_BLOCK_ENTITY_REPLACED_CALLBACK,
            );
        }
    }

    /// A chunk just loaded: its active, loaded horizontal neighbours with marks left on the shared border get
    /// another pass.
    pub(super) fn retry_post_processing_near(&self, chunk_pos: Vector2<i32>) {
        for (dx, dz) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
            let neighbour = Vector2::new(chunk_pos.x + dx, chunk_pos.y + dz);
            if self
                .level
                .read_chunk_sync(&neighbour, |chunk| chunk.has_post_processing())
                .unwrap_or(false)
            {
                self.pending_block_entity_migrations.push(neighbour);
            }
        }
    }
}
