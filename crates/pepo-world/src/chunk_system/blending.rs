//! Hooks the vanilla chunk blending (`Blender.of(WorldGenRegion)`) into the chunk system.
//!
//! The generation stages that need a blender (`Biomes`, `Noise`) only see the chunk itself, so the old chunks around
//! the chunk being generated (chunks that carry `blending_data`, see `BlendingData`) are looked up here: among the
//! loaded chunks first, then straight from the region files. Every probed position is remembered in
//! `Level::old_chunk_cache` (negative results too), so each neighbour is read at most once.

use std::sync::Arc;

use super::ChunkPos;
use crate::chunk::{
    ChunkData,
    io::{FileIO, LoadedData, file_manager::LevelFileIO},
};
use crate::generation::blender::{
    Blender, HEIGHT_BLENDING_RANGE_CHUNKS,
    blending_data::{
        BlendingColumns, BlendingData, Direction8, OldChunkAccess, OldChunkBlendData,
        direction_mask,
    },
};
use crate::level::Level;
use pepo_data::BlockStateId;

/// Upper bound of remembered probe results before the cache is reset (each old chunk costs a few KiB).
const OLD_CHUNK_CACHE_LIMIT: usize = 1 << 16;

struct LevelChunkAccess<'a>(&'a ChunkData);

impl OldChunkAccess for LevelChunkAccess<'_> {
    fn block_state(&self, x: usize, y: i32, z: usize) -> Option<BlockStateId> {
        self.0.section.get_block_absolute_y(x, y, z)
    }

    fn biome_id(&self, x: usize, y: i32, z: usize) -> Option<u8> {
        self.0.section.get_rough_biome_absolute_y(x, y, z)
    }
}

fn columns_of(chunk: &ChunkData) -> Option<Arc<BlendingColumns>> {
    let data: &BlendingData = chunk.blending_data.as_ref()?;
    Some(Arc::new(BlendingColumns::compute(
        data,
        &LevelChunkAccess(chunk),
    )))
}

fn insert_cached(level: &Level, pos: ChunkPos, value: Option<Arc<BlendingColumns>>) {
    if level.old_chunk_cache.len() >= OLD_CHUNK_CACHE_LIMIT {
        level.old_chunk_cache.clear();
    }
    level.old_chunk_cache.insert(pos, value);
}

/// Non-blocking lookup: `None` = unknown (never probed), `Some(None)` = not an old chunk, `Some(Some(_))` = old.
/// Map guards are never held across other map operations.
#[expect(
    clippy::option_option,
    reason = "the outer option says whether it is known, the inner is the value"
)]
fn cached(level: &Level, pos: ChunkPos) -> Option<Option<Arc<BlendingColumns>>> {
    let hit = level.old_chunk_cache.get(&pos).map(|entry| entry.clone());
    if hit.is_some() {
        return hit;
    }
    let loaded = level
        .loaded_chunks
        .get(&pos)
        .map(|chunk| Arc::clone(chunk.value()));
    loaded.map(|chunk| {
        let result = columns_of(&chunk);
        insert_cached(level, pos, result.clone());
        result
    })
}

/// Whether old-chunk blending can apply to this level at all.
#[must_use]
pub fn enabled(level: &Level) -> bool {
    // The pump format never stores `blending_data`.
    !matches!(&*level.chunk_saver, LevelFileIO::Pump(_)) && level.rt_handle.get().is_some()
}

/// Reads the given chunks from the region files in one batch and remembers whether each is an old chunk.
async fn fetch_batch(level: &Level, coords: Vec<ChunkPos>) {
    if coords.is_empty() {
        return;
    }
    let (sender, mut receiver) = tokio::sync::mpsc::channel(64);
    let fetch = level
        .chunk_saver
        .fetch_chunks(&level.level_folder, &coords, sender);
    let drain = async {
        let mut results = Vec::new();
        while let Some(item) = receiver.recv().await {
            match item {
                LoadedData::Loaded(chunk) => {
                    results.push((ChunkPos::new(chunk.x, chunk.z), columns_of(&chunk)));
                }
                LoadedData::Missing(pos) | LoadedData::Error((pos, _)) => results.push((pos, None)),
            }
        }
        results
    };
    let ((), results) = tokio::join!(fetch, drain);
    for (pos, result) in results {
        insert_cached(level, pos, result);
    }
}

fn circle_positions(center: ChunkPos) -> Vec<ChunkPos> {
    let range = HEIGHT_BLENDING_RANGE_CHUNKS;
    let max_dist_sq = (range + 1) * (range + 1);
    let mut positions = Vec::new();
    for dx in -range..=range {
        for dz in -range..=range {
            if dx * dx + dz * dz <= max_dist_sq {
                positions.push(ChunkPos::new(center.x + dx, center.y + dz));
            }
        }
    }
    positions
}

/// Fills the old chunk cache ahead of generation.
///
/// Asynchronously fills `Level::old_chunk_cache` for everything [`blender_for`] will look at (the chunks within the
/// blending range plus the neighbours of old ones), must run on the tokio runtime, *before* the generation task is
/// handed to the (rayon) generation pool: the region reader itself uses rayon, so generation workers must never
/// wait for it.
pub async fn prefetch(level: &Level, center: ChunkPos) {
    if !enabled(level) {
        return;
    }
    let positions = circle_positions(center);
    let missing: Vec<ChunkPos> = positions
        .iter()
        .copied()
        .filter(|pos| cached(level, *pos).is_none())
        .collect();
    fetch_batch(level, missing).await;

    let mut neighbours: Vec<ChunkPos> = Vec::new();
    for pos in &positions {
        if let Some(Some(_)) = cached(level, *pos) {
            for direction in Direction8::ALL {
                let neighbour =
                    ChunkPos::new(pos.x + direction.step_x(), pos.y + direction.step_z());
                if cached(level, neighbour).is_none() && !neighbours.contains(&neighbour) {
                    neighbours.push(neighbour);
                }
            }
        }
    }
    fetch_batch(level, neighbours).await;
}

/// Vanilla `Blender.of(region)` for the chunk at `center`: `None` when no old chunk is within the blending range.
#[must_use]
pub fn blender_for(level: &Level, center: ChunkPos) -> Option<Arc<Blender>> {
    if !enabled(level) {
        return None;
    }
    // Never blocks: positions that were not prefetched count as "not old".
    let mut old_chunks = Vec::new();
    for pos in circle_positions(center) {
        {
            let (x, z) = (pos.x, pos.y);
            let Some(Some(columns)) = cached(level, pos) else {
                continue;
            };
            // sideByGenerationAge(.., false): directions whose neighbour is not an old chunk
            let mask = direction_mask(|direction: Direction8| {
                !matches!(
                    cached(
                        level,
                        ChunkPos::new(x + direction.step_x(), z + direction.step_z())
                    ),
                    Some(Some(_))
                )
            });
            // a loaded chunk may be edited and saved: it keeps the heights this blend saw
            if let Some(chunk) = level.loaded_chunks.get(&pos)
                && let Some(data) = &chunk.blending_data
            {
                data.remember_heights(|| columns.known_heights(mask));
            }
            // Vanilla keeps every old chunk (also one without active columns): `getCarvingFilter` needs them.
            old_chunks.push((x, z, OldChunkBlendData { columns, mask }));
        }
    }
    if old_chunks.is_empty() {
        return None;
    }
    let blender = Blender::from_old_chunks(center.x, center.y, old_chunks);
    (!blender.is_empty()).then(|| Arc::new(blender))
}
