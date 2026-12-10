use crate::chunk::io::Dirtiable;
use crate::chunk::palette::BlockPalette;
use crate::level::Level;
use crossbeam::queue::SegQueue;
use pumpkin_config::lighting::LightingEngineConfig;
use pumpkin_data::BlockDirection;
use pumpkin_util::math::position::BlockPos;
use std::sync::Arc;

pub struct DynamicLightEngine {
    min_y: i32,
    max_y: i32,
    block_decrease: SegQueue<(BlockPos, u8)>,
    block_increase: SegQueue<(BlockPos, u8)>,
    sky_decrease: SegQueue<(BlockPos, u8)>,
    sky_increase: SegQueue<(BlockPos, u8)>,
    /// Block changes whose light has not been recomputed yet (position, sky light affected). Drained in one batch
    /// per tick: lamps toggled by redstone overlap heavily, and one combined flood is far cheaper than one per block.
    pending: SegQueue<(BlockPos, bool)>,
    /// Chunks whose light values changed since the last [`take_changed_chunks`](Self::take_changed_chunks): vanilla
    /// `ChunkHolder.sectionLightChanged`, read by `broadcastChanges` to send light updates to the players that see the chunk
    /// on the edge of their view (the client relights the chunks it holds every neighbour of on its own).
    changed_chunks: std::sync::Mutex<Vec<(i32, i32)>>,
}

/// Vanilla `LightEngine.getLightBlockInto`: a block that uses its shape for light occlusion (stairs, slabs, ...: occluding but not
/// a full cube) blocks the step when the faces both blocks show to each other cover the cell face (`mergedFaceOccludes`,
/// see `face_shape`).
#[inline]
fn face_occludes(
    from: &pumpkin_data::BlockState,
    to: &pumpkin_data::BlockState,
    dir: BlockDirection,
) -> bool {
    crate::lighting::face_shape::merged_face_occludes(from, to, dir)
}

impl DynamicLightEngine {
    #[must_use]
    pub const fn new(min_y: i32, max_y: i32) -> Self {
        Self {
            min_y,
            max_y,
            block_decrease: SegQueue::new(),
            block_increase: SegQueue::new(),
            sky_decrease: SegQueue::new(),
            sky_increase: SegQueue::new(),
            pending: SegQueue::new(),
            changed_chunks: std::sync::Mutex::new(Vec::new()),
        }
    }
}

impl DynamicLightEngine {
    /// Checks if there is an open sky above the given position (no opaque blocks blocking sky light).
    fn has_open_sky_above(&self, level: &Arc<Level>, pos: &BlockPos) -> bool {
        let max_y = self.max_y - 1;
        let mut current_pos = *pos;
        let mut below = level.get_block_state(pos).to_state();

        // Scan upward until we hit sky or an opaque block
        while current_pos.0.y < max_y {
            current_pos.0.y += 1;

            let state = level.get_block_state(&current_pos).to_state();
            if state.opacity > 0 || face_occludes(state, below, BlockDirection::Down) {
                return false; // Hit an opaque or occluding block before reaching sky
            }
            below = state;
        }

        true // Reached sky without hitting opaque blocks
    }

    fn note_changed(&self, cx: i32, cz: i32) {
        let mut changed = self
            .changed_chunks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !changed.contains(&(cx, cz)) {
            changed.push((cx, cz));
        }
    }

    /// The chunks whose light changed since the last call, in the order they first changed.
    pub fn take_changed_chunks(&self) -> Vec<(i32, i32)> {
        std::mem::take(
            &mut *self
                .changed_chunks
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        )
    }

    /// Records a block change for the next [`flush_pending`](Self::flush_pending).
    ///
    /// Sky light depends on opacity / occlusion only: a pure luminance change (redstone lamp, torch) cannot change it,
    /// and the open-sky scan walks the whole column.
    pub fn defer_lighting_at(
        &self,
        pos: BlockPos,
        old_state: &pumpkin_data::BlockState,
        new_state: &pumpkin_data::BlockState,
    ) {
        let sky = old_state.opacity != new_state.opacity
            || old_state.can_occlude() != new_state.can_occlude()
            || old_state.is_solid_render() != new_state.is_solid_render()
            || crate::lighting::LightEngine::uses_shape_for_light_occlusion(old_state)
            || crate::lighting::LightEngine::uses_shape_for_light_occlusion(new_state);
        self.pending.push((pos, sky));
        // A block that shows a partial face changes which sky light its neighbours receive without changing its own
        // value (farmland over a lit cell: the cell below keeps the stale vertical 15), so the neighbours are rechecked.
        if sky
            && (crate::lighting::LightEngine::uses_shape_for_light_occlusion(old_state)
                || crate::lighting::LightEngine::uses_shape_for_light_occlusion(new_state))
        {
            for dir in BlockDirection::all() {
                self.pending.push((pos.offset(dir.to_offset()), true));
            }
        }
    }

    /// Recomputes the light of every deferred block change in one combined flood (block light, then sky light).
    pub fn flush_pending(&self, level: &Arc<Level>) {
        if self.pending.is_empty() {
            return;
        }
        let mut seen = rustc_hash::FxHashSet::default();
        let mut sky = Vec::new();
        while let Some((pos, sky_affected)) = self.pending.pop() {
            if seen.insert(pos) {
                self.check_block_light_updates(level, pos);
            }
            if sky_affected {
                sky.push(pos);
            }
        }
        self.perform_block_light_updates(level);
        // Darken first: positions that became opaque propagate their decrease before any open position reads
        // neighbours (a closed room built in one tick would otherwise keep the stale sky light of its air).
        let (opaque, open): (Vec<_>, Vec<_>) = sky
            .into_iter()
            .partition(|pos| level.get_block_state(pos).to_state().opacity == 15);
        for pos in opaque {
            self.check_sky_light_updates(level, pos);
        }
        self.perform_sky_light_updates(level);
        for pos in open {
            self.check_sky_light_updates(level, pos);
        }
        self.perform_sky_light_updates(level);
    }

    pub fn queue_block_light_decrease(&self, pos: BlockPos, level: u8) {
        self.block_decrease.push((pos, level));
    }

    pub fn queue_block_light_increase(&self, pos: BlockPos, level: u8) {
        self.block_increase.push((pos, level));
    }

    pub fn queue_sky_light_decrease(&self, pos: BlockPos, level: u8) {
        self.sky_decrease.push((pos, level));
    }

    pub fn queue_sky_light_increase(&self, pos: BlockPos, level: u8) {
        self.sky_increase.push((pos, level));
    }

    pub fn perform_block_light_updates(&self, level: &Arc<Level>) -> i32 {
        let mut updates = 0;
        let mut ctx = ChunkCache::new(level);

        // Keep processing until both queues are empty
        // Light propagation queues new updates, so we need to process until convergence
        loop {
            let mut decrease_updates = 0;
            while let Some((pos, expected_light)) = self.block_decrease.pop() {
                self.propagate_block_light_decrease(&mut ctx, &pos, expected_light);
                decrease_updates += 1;
            }
            let mut increase_updates = 0;
            while let Some((pos, expected_light)) = self.block_increase.pop() {
                self.propagate_block_light_increase(&mut ctx, &pos, expected_light);
                increase_updates += 1;
            }

            updates += decrease_updates + increase_updates;

            // Stop when no more updates were processed
            if decrease_updates == 0 && increase_updates == 0 {
                break;
            }
        }

        updates
    }

    fn propagate_block_light_increase(
        &self,
        ctx: &mut ChunkCache,
        pos: &BlockPos,
        light_level: u8,
    ) {
        // An entry can be stale: it was queued with the light the cell had at that moment (a neighbour re-check in
        // `check_neighbors_light_updates`), and a decrease that ran before it (all decreases drain first) may have darkened
        // the cell since. Re-lighting from the queued value would resurrect light of a removed source (residual light
        // after several adjacent sources are removed in one flush), so never spread more than the cell holds now.
        let Some(stored) = ctx.block_light(pos) else {
            return;
        };
        let light_level = light_level.min(stored);
        if light_level <= 1 {
            return;
        }
        let mut from_state: Option<&'static pumpkin_data::BlockState> = None;
        for dir in BlockDirection::all() {
            let neighbor_pos = pos.offset(dir.to_offset());

            if neighbor_pos.0.y < self.min_y || neighbor_pos.0.y >= self.max_y {
                continue;
            }

            if let Some(neighbor_light) = ctx.block_light(&neighbor_pos) {
                // Cheap reject before reading the block state: opacity is at least 1.
                if light_level <= neighbor_light + 1 {
                    continue;
                }
                let neighbor_state = ctx.state(&neighbor_pos);
                // vanilla `LightEngine.getLightBlockInto`: slabs / stairs / snow layers stop the step through a full face
                // (read the source cell lazily: most steps are rejected above without touching block states)
                let source_state: &'static pumpkin_data::BlockState =
                    *from_state.get_or_insert_with(|| ctx.state(pos));
                if face_occludes(source_state, neighbor_state, dir) {
                    continue;
                }
                let opacity = neighbor_state.opacity.max(1);
                let new_light = light_level.saturating_sub(opacity);

                // Only propagate if new light is brighter than current light
                if new_light > neighbor_light {
                    ctx.set_block_light(&neighbor_pos, new_light);
                    if new_light > 1 {
                        self.queue_block_light_increase(neighbor_pos, new_light);
                    }
                }
            }
        }
    }

    fn propagate_block_light_decrease(
        &self,
        ctx: &mut ChunkCache,
        pos: &BlockPos,
        removed_light_level: u8,
    ) {
        // Check what the current light level actually is at this position
        let current_level = ctx.block_light(pos).unwrap_or(0);

        // Only propagate decrease if this position hasn't already been reset to 0
        // This prevents positions that were intentionally set to 0 from propagating light
        // (a source replaced by a dimmer source keeps a non-zero level, so test against the removed level)
        if current_level < removed_light_level {
            // This position was already darkened, so we propagate the darkness to neighbors
            for dir in BlockDirection::all() {
                let neighbor_pos = pos.offset(dir.to_offset());

                if neighbor_pos.0.y < self.min_y || neighbor_pos.0.y >= self.max_y {
                    continue;
                }

                if let Some(neighbor_light) = ctx.block_light(&neighbor_pos) {
                    if neighbor_light == 0 {
                        continue; // Skip if already 0
                    }

                    let (opacity, neighbor_luminance) = ctx.opacity_luminance(&neighbor_pos);
                    let opacity = opacity.max(1);

                    let expected_from_removed_source = removed_light_level.saturating_sub(opacity);

                    if neighbor_light <= expected_from_removed_source {
                        if neighbor_luminance == 0 {
                            // No self-emission, darken it completely and continue propagation
                            ctx.set_block_light(&neighbor_pos, 0);
                            self.queue_block_light_decrease(neighbor_pos, neighbor_light);
                        } else {
                            // Has self-emission, set to its own light and re-propagate from it
                            ctx.set_block_light(&neighbor_pos, neighbor_luminance);
                            self.queue_block_light_increase(neighbor_pos, neighbor_luminance);
                        }
                    } else {
                        // This neighbor has brighter light from another source, re-propagate from it
                        self.queue_block_light_increase(neighbor_pos, neighbor_light);
                    }
                }
            }
        }
    }

    pub fn check_block_light_updates(&self, level: &Arc<Level>, pos: BlockPos) {
        match level.lighting_config {
            LightingEngineConfig::Full => {
                self.set_block_light_level(level, &pos, 15).ok();
                return;
            }
            LightingEngineConfig::Dark => {
                self.set_block_light_level(level, &pos, 0).ok();
                return;
            }
            LightingEngineConfig::Default => {}
        }

        let current_light = self.get_block_light_level(level, &pos).unwrap_or(0);
        let block_state = level.get_block_state(&pos).to_state();
        let expected_light = block_state.luminance;

        // Handle light decrease (removing light source or placing opaque block)
        if expected_light < current_light {
            // Set to expected value immediately, then queue decrease to darken neighbors
            self.set_block_light_level(level, &pos, expected_light).ok();
            self.queue_block_light_decrease(pos, current_light);
            if expected_light > 0 {
                // a dimmer light source: darken what the old source lit, then spread the new level
                self.queue_block_light_increase(pos, expected_light);
            }
        } else if expected_light > current_light {
            // Handle light increase (placing light source)
            self.set_block_light_level(level, &pos, expected_light).ok();
            self.queue_block_light_increase(pos, expected_light);
        }

        // Only check neighbors if we didn't trigger a decrease
        // Decrease propagation handles re-validating neighbors
        if expected_light >= current_light {
            self.check_neighbors_light_updates(level, pos, expected_light);
        }
    }

    pub fn check_neighbors_light_updates(
        &self,
        level: &Arc<Level>,
        pos: BlockPos,
        current_light: u8,
    ) {
        for dir in BlockDirection::all() {
            let neighbor_pos = pos.offset(dir.to_offset());

            if neighbor_pos.0.y < self.min_y || neighbor_pos.0.y >= self.max_y {
                continue;
            }
            if let Some(neighbor_light) = self.get_block_light_level(level, &neighbor_pos)
                && neighbor_light > current_light + 1
            {
                self.queue_block_light_increase(neighbor_pos, neighbor_light);
            }
        }
    }

    pub fn perform_sky_light_updates(&self, level: &Arc<Level>) -> i32 {
        let mut updates = 0;
        loop {
            let decrease_updates = self.perform_sky_light_decrease_updates(level);
            let increase_updates = self.perform_sky_light_increase_updates(level);

            updates += decrease_updates + increase_updates;

            if decrease_updates == 0 && increase_updates == 0 {
                break;
            }
        }
        updates
    }

    fn perform_sky_light_decrease_updates(&self, level: &Arc<Level>) -> i32 {
        let mut updates = 0;
        while let Some((pos, expected_light)) = self.sky_decrease.pop() {
            self.propagate_sky_light_decrease(level, &pos, expected_light);
            updates += 1;
        }
        updates
    }

    fn perform_sky_light_increase_updates(&self, level: &Arc<Level>) -> i32 {
        let mut updates = 0;
        while let Some((pos, expected_light)) = self.sky_increase.pop() {
            self.propagate_sky_light_increase(level, &pos, expected_light);
            updates += 1;
        }
        updates
    }

    fn propagate_sky_light_increase(&self, level: &Arc<Level>, pos: &BlockPos, light_level: u8) {
        // Same stale-entry guard as the block light increase: spread at most what the cell holds now.
        let light_level = light_level.min(self.get_sky_light_level(level, pos));
        if light_level <= 1 {
            return;
        }
        let from_state = level.get_block_state(pos).to_state();
        for dir in BlockDirection::all() {
            let neighbor_pos = pos.offset(dir.to_offset());

            if neighbor_pos.0.y < self.min_y || neighbor_pos.0.y >= self.max_y {
                continue;
            }

            // Never propagate into an unloaded chunk. Writes to an unloaded
            // chunk are dropped silently, so the "brighter than neighbor" check
            // below would stay true forever and keep re-queuing the same
            // position, spinning this loop indefinitely at the border between
            // loaded and unloaded chunks.
            let (neighbor_chunk, _) = neighbor_pos.chunk_and_chunk_relative_position();
            if !level.is_chunk_loaded(&neighbor_chunk) {
                continue;
            }

            let neighbor_light = self.get_sky_light_level(level, &neighbor_pos);
            let neighbor_state = level.get_block_state(&neighbor_pos).to_state();
            let opacity = neighbor_state.opacity;
            if face_occludes(from_state, neighbor_state, dir) {
                continue;
            }

            // Calculate new light level for neighbor
            let new_light = if light_level == 15 && dir == BlockDirection::Down && opacity == 0 {
                // Special case: Sky light at 15 propagates down as 15 through transparent blocks
                15
            } else {
                // vanilla `LightEngine.getOpacity`: a step costs max(1, lightBlock) (water / lava / leaves cost 1, not 2)
                light_level.saturating_sub(opacity.max(1))
            };

            // Only propagate if new light is brighter than current light
            if new_light > neighbor_light {
                self.set_sky_light_level(level, &neighbor_pos, new_light)
                    .ok();

                if new_light > 0 {
                    self.queue_sky_light_increase(neighbor_pos, new_light);
                }
            }
        }
    }

    fn propagate_sky_light_decrease(&self, level: &Arc<Level>, pos: &BlockPos, removed_light: u8) {
        for dir in BlockDirection::all() {
            let neighbor_pos = pos.offset(dir.to_offset());

            if neighbor_pos.0.y < self.min_y || neighbor_pos.0.y >= self.max_y {
                continue;
            }

            // See `propagate_sky_light_increase`: skip unloaded chunks so sky
            // light updates never spin at loaded/unloaded chunk borders.
            let (neighbor_chunk, _) = neighbor_pos.chunk_and_chunk_relative_position();
            if !level.is_chunk_loaded(&neighbor_chunk) {
                continue;
            }

            let neighbor_light = self.get_sky_light_level(level, &neighbor_pos);
            if neighbor_light == 0 {
                continue; // Already dark
            }

            let neighbor_state = level.get_block_state(&neighbor_pos).to_state();
            let opacity = neighbor_state.opacity;
            // no face-occlusion skip here: the removed light may have reached this neighbour before the occluding block was
            // placed, so it must be darkened and re-lit from its other neighbours

            // Calculate what we would have given this neighbor
            let expected = if removed_light == 15 && dir == BlockDirection::Down && opacity == 0 {
                15
            } else {
                removed_light.saturating_sub(opacity.max(1))
            };

            if neighbor_light == expected || neighbor_light < removed_light {
                // This neighbor was lit by us, darken it
                self.set_sky_light_level(level, &neighbor_pos, 0).ok();
                self.queue_sky_light_decrease(neighbor_pos, neighbor_light);
            } else if neighbor_light == 15 && !self.has_open_sky_above(level, &neighbor_pos) {
                // a full-strength cell without open sky is stale light of the removed column, not a source
                self.set_sky_light_level(level, &neighbor_pos, 0).ok();
                self.queue_sky_light_decrease(neighbor_pos, neighbor_light);
            } else if neighbor_light >= removed_light {
                // Neighbor has brighter light from another source
                // Re-propagate from it to fill in the gap we left
                self.queue_sky_light_increase(neighbor_pos, neighbor_light);
            }
        }
    }

    pub fn check_sky_light_updates(&self, level: &Arc<Level>, pos: BlockPos) {
        match level.lighting_config {
            LightingEngineConfig::Full => {
                self.set_sky_light_level(level, &pos, 15).ok();
                return;
            }
            LightingEngineConfig::Dark => {
                self.set_sky_light_level(level, &pos, 0).ok();
                return;
            }
            LightingEngineConfig::Default => {}
        }

        if !level.world_gen.load().dimension().has_skylight {
            return;
        }

        let current_light = self.get_sky_light_level(level, &pos);
        let block_state = level.get_block_state(&pos).to_state();
        let opacity = block_state.opacity;

        // Calculate expected sky light
        let expected_light = if opacity == 15 || block_state.is_solid_render() {
            // Fully opaque block = no light
            0
        } else {
            // Check if there's open sky above
            // a shape-occluding block with a full top face (top-half stair, top slab) does not take the sky straight down
            let top_blocked = face_occludes(
                pumpkin_data::Block::AIR.default_state,
                block_state,
                BlockDirection::Down,
            );
            let has_sky = !top_blocked && self.has_open_sky_above(level, &pos);

            if has_sky {
                // Direct sunlight, reduced by opacity
                15u8.saturating_sub(opacity)
            } else {
                // No direct sky, check neighbors for best light
                let mut best_light = 0;

                for dir in BlockDirection::all() {
                    let neighbor_pos = pos.offset(dir.to_offset());

                    if neighbor_pos.0.y < self.min_y || neighbor_pos.0.y >= self.max_y {
                        continue;
                    }

                    let neighbor_light = self.get_sky_light_level(level, &neighbor_pos);
                    if face_occludes(
                        level.get_block_state(&neighbor_pos).to_state(),
                        block_state,
                        dir.opposite(),
                    ) {
                        continue;
                    }
                    // Calculate potential light from this neighbor
                    let potential =
                        if neighbor_light == 15 && dir == BlockDirection::Up && opacity == 0 {
                            // Sky light at 15 from above stays 15 through transparent non-occluding blocks
                            15
                        } else {
                            // a step costs max(1, lightBlock) (vanilla `LightEngine.getOpacity`)
                            neighbor_light.saturating_sub(opacity.max(1))
                        };

                    best_light = best_light.max(potential);
                }

                best_light
            }
        };

        // Update if needed
        if expected_light < current_light {
            // Light decreased
            self.set_sky_light_level(level, &pos, expected_light).ok();
            self.queue_sky_light_decrease(pos, current_light);
        } else if expected_light > current_light {
            // Light increased
            self.set_sky_light_level(level, &pos, expected_light).ok();
            self.queue_sky_light_increase(pos, expected_light);
        }

        // Notify neighbors if light increased or stayed same
        if expected_light >= current_light {
            self.check_neighbors_sky_light_updates(pos, expected_light);
        }
    }

    pub fn check_neighbors_sky_light_updates(&self, pos: BlockPos, current_light: u8) {
        // When we update a position, propagate to neighbors
        if current_light > 0 {
            self.queue_sky_light_increase(pos, current_light);
        }
    }

    pub fn get_block_light_level_sync(&self, level: &Level, position: &BlockPos) -> Option<u8> {
        let (chunk_pos, relative) = position.chunk_and_chunk_relative_position();

        level.read_chunk_sync(&chunk_pos, |chunk| {
            let section_idx = (relative.y - chunk.section.min_y) as usize / 16;
            let light_engine = chunk.light_engine.lock().ok()?;

            light_engine
                .block_light
                .get(section_idx)?
                .get(
                    relative.x as usize,
                    (relative.y - chunk.section.min_y) as usize % 16,
                    relative.z as usize,
                )
                .into()
        })?
    }

    pub fn get_sky_light_level_sync(&self, level: &Level, position: &BlockPos) -> u8 {
        let (chunk_coordinate, relative) = position.chunk_and_chunk_relative_position();
        level
            .read_chunk_sync(&chunk_coordinate, |chunk| {
                let section_index =
                    (relative.y - chunk.section.min_y) as usize / BlockPalette::SIZE;

                let light_engine = chunk
                    .light_engine
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                // Bounds check for section index (lock the light engine)
                if section_index >= light_engine.sky_light.len() {
                    return 15;
                }

                light_engine.sky_light[section_index].get(
                    relative.x as usize,
                    (relative.y - chunk.section.min_y) as usize % BlockPalette::SIZE,
                    relative.z as usize,
                )
            })
            .unwrap_or(0)
    }

    pub fn get_block_light_level(&self, level: &Arc<Level>, position: &BlockPos) -> Option<u8> {
        let (chunk_pos, relative) = position.chunk_and_chunk_relative_position();

        level
            .read_chunk_sync(&chunk_pos, |chunk| {
                let section_idx = (relative.y - chunk.section.min_y) as usize / 16;
                chunk
                    .light_engine
                    .lock()
                    .ok()?
                    .block_light
                    .get(section_idx)
                    .map(|section| {
                        section.get(
                            relative.x as usize,
                            (relative.y - chunk.section.min_y) as usize % 16,
                            relative.z as usize,
                        )
                    })
            })
            .flatten()
    }

    pub fn set_block_light_level(
        &self,
        level: &Arc<Level>,
        position: &BlockPos,
        light_level: u8,
    ) -> Result<(), String> {
        let (chunk_coordinate, relative) = position.chunk_and_chunk_relative_position();
        level.read_chunk_sync(&chunk_coordinate, |chunk| {
            let section_index = (relative.y - chunk.section.min_y) as usize / BlockPalette::SIZE;
            {
                let mut light_engine = chunk
                    .light_engine
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                if section_index >= light_engine.block_light.len() {
                    return Err("Invalid section index".to_string());
                }
                let relative_y = (relative.y - chunk.section.min_y) as usize % BlockPalette::SIZE;
                if light_engine.block_light[section_index].get(
                    relative.x as usize,
                    relative_y,
                    relative.z as usize,
                ) == light_level
                {
                    return Ok(());
                }
                light_engine.block_light[section_index].set(
                    relative.x as usize,
                    relative_y,
                    relative.z as usize,
                    light_level,
                );
            };
            self.note_changed(chunk_coordinate.x, chunk_coordinate.y);
            // Mark chunk as dirty so lighting changes are saved to disk
            if !chunk.is_dirty() {
                chunk.mark_dirty(true);
            }
            Ok(())
        });
        Ok(())
    }

    pub fn get_sky_light_level(&self, level: &Arc<Level>, position: &BlockPos) -> u8 {
        let (chunk_coordinate, relative) = position.chunk_and_chunk_relative_position();
        level
            .read_chunk_sync(&chunk_coordinate, |chunk| {
                let section_index =
                    (relative.y - chunk.section.min_y) as usize / BlockPalette::SIZE;

                let light_engine = chunk
                    .light_engine
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                // Bounds check for section index (lock the light engine)
                if section_index >= light_engine.sky_light.len() {
                    return 15;
                }

                light_engine.sky_light[section_index].get(
                    relative.x as usize,
                    (relative.y - chunk.section.min_y) as usize % BlockPalette::SIZE,
                    relative.z as usize,
                )
            })
            .unwrap_or(0)
    }

    pub fn set_sky_light_level(
        &self,
        level: &Arc<Level>,
        position: &BlockPos,
        light_level: u8,
    ) -> Result<(), String> {
        let (chunk_coordinate, relative) = position.chunk_and_chunk_relative_position();
        level.read_chunk_sync(&chunk_coordinate, |chunk| {
            let section_index = (relative.y - chunk.section.min_y) as usize / BlockPalette::SIZE;
            {
                let mut light_engine = chunk
                    .light_engine
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                if section_index >= light_engine.sky_light.len() {
                    return Err("Invalid section index".to_string());
                }
                let relative_y = (relative.y - chunk.section.min_y) as usize % BlockPalette::SIZE;
                if light_engine.sky_light[section_index].get(
                    relative.x as usize,
                    relative_y,
                    relative.z as usize,
                ) == light_level
                {
                    return Ok(());
                }
                light_engine.sky_light[section_index].set(
                    relative.x as usize,
                    relative_y,
                    relative.z as usize,
                    light_level,
                );
            };
            self.note_changed(chunk_coordinate.x, chunk_coordinate.y);
            // Mark chunk as dirty so lighting changes are saved to disk
            if !chunk.is_dirty() {
                chunk.mark_dirty(true);
            }
            Ok(())
        });
        Ok(())
    }
}

/// Per-propagation cache of the chunks a light flood touches (a flood stays inside a few chunks), so each
/// neighbour read is a short linear scan instead of a concurrent-map lookup.
struct ChunkCache<'a> {
    level: &'a Arc<Level>,
    chunks: Vec<(i32, i32, Option<crate::level::SyncChunk>)>,
}

impl<'a> ChunkCache<'a> {
    const fn new(level: &'a Arc<Level>) -> Self {
        Self {
            level,
            chunks: Vec::new(),
        }
    }

    fn chunk(&mut self, cx: i32, cz: i32) -> Option<&crate::level::SyncChunk> {
        let idx = match self
            .chunks
            .iter()
            .position(|(x, z, _)| *x == cx && *z == cz)
        {
            Some(i) => i,
            None => {
                let c = self
                    .level
                    .loaded_chunks
                    .get(&pumpkin_util::math::vector2::Vector2::new(cx, cz))
                    .map(|c| c.value().clone());
                self.chunks.push((cx, cz, c));
                self.chunks.len() - 1
            }
        };
        self.chunks[idx].2.as_ref()
    }

    fn block_light(&mut self, pos: &BlockPos) -> Option<u8> {
        let (cx, cz) = (pos.0.x >> 4, pos.0.z >> 4);
        let chunk = self.chunk(cx, cz)?;
        let rel_y = (pos.0.y - chunk.section.min_y) as usize;
        let engine = chunk.light_engine.lock().ok()?;
        engine.block_light.get(rel_y / 16).map(|section| {
            section.get((pos.0.x & 15) as usize, rel_y % 16, (pos.0.z & 15) as usize)
        })
    }

    fn set_block_light(&mut self, pos: &BlockPos, light: u8) {
        let (cx, cz) = (pos.0.x >> 4, pos.0.z >> 4);
        let Some(chunk) = self.chunk(cx, cz) else {
            return;
        };
        let rel_y = (pos.0.y - chunk.section.min_y) as usize;
        {
            let mut engine = chunk
                .light_engine
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let Some(section) = engine.block_light.get_mut(rel_y / 16) else {
                return;
            };
            if section.get((pos.0.x & 15) as usize, rel_y % 16, (pos.0.z & 15) as usize) == light {
                return;
            }
            section.set(
                (pos.0.x & 15) as usize,
                rel_y % 16,
                (pos.0.z & 15) as usize,
                light,
            );
        }
        if !chunk.is_dirty() {
            chunk.mark_dirty(true);
        }
        self.level.light_engine.note_changed(cx, cz);
    }

    fn state(&mut self, pos: &BlockPos) -> &'static pumpkin_data::BlockState {
        let (cx, cz) = (pos.0.x >> 4, pos.0.z >> 4);
        let id = self.chunk(cx, cz).and_then(|chunk| {
            chunk.section.get_block_absolute_y(
                (pos.0.x & 15) as usize,
                pos.0.y,
                (pos.0.z & 15) as usize,
            )
        });
        id.unwrap_or(pumpkin_data::Block::VOID_AIR.default_state.id)
            .to_state()
    }

    fn opacity_luminance(&mut self, pos: &BlockPos) -> (u8, u8) {
        let st = self.state(pos);
        (st.opacity, st.luminance)
    }
}
