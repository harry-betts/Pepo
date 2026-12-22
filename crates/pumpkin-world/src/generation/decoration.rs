//! Reproducible feature decoration.
//!
//! Vanilla decorates a chunk against whatever its neighbours happen to contain when it runs, and features write
//! into the neighbours (trees, ore veins, lush cave patches), so the finished blocks depend on the order in which
//! neighbouring chunks finish. This module makes decoration a pure function of the seed:
//!
//! 1. [`StagedChunkEnum::Decorate`](crate::chunk_system::StagedChunkEnum::Decorate): the features and structure
//!    pieces of chunk `C` run on a private copy of the 3x3 chunks around it, all of them in their pre-decoration
//!    state (what the carvers left). Nothing is written back; the cells that differ from the pre-decoration state
//!    (plus the block entities, ticks and post-processing marks that were added) are recorded as a [`Decoration`],
//!    one [`TargetDelta`] per chunk that was touched.
//! 2. [`StagedChunkEnum::Features`](crate::chunk_system::StagedChunkEnum::Features): once the nine chunks around `N`
//!    have decorated, `N` applies the deltas aimed at it in a fixed order (ascending source chunk, `x` then `z`).
//!
//! Neither step looks at the order in which neighbours completed, at the thread that ran them, or at which chunks
//! were requested, so one seed always gives the same blocks.

use std::sync::Arc;

use pumpkin_data::fluid::Fluid;
use pumpkin_data::{Block, BlockStateId};
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_nbt::tag::NbtTag;

use std::sync::atomic::{AtomicU64, Ordering};

use super::proto_blocks::ProtoBlocks;
use super::proto_chunk::ProtoChunk;
use crate::tick::ScheduledTick;

/// Nanoseconds spent by the decoration stages, for the cost report of `tools/parity` (`PUMPKIN_DECORATION_STATS`).
///
/// The features run, collecting the changes, applying them in `Features`, and how many chunks went through each.
///
pub static STATS_NS: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
pub static STATS_COUNT: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

#[must_use]
pub fn stats_report() -> String {
    let ms = |i: usize| STATS_NS[i].load(Ordering::Relaxed) as f64 / 1e6;
    let (d, m) = (
        STATS_COUNT[0].load(Ordering::Relaxed).max(1) as f64,
        STATS_COUNT[1].load(Ordering::Relaxed).max(1) as f64,
    );
    format!(
        "decoration: {d} chunks: features run {:.2} ms/chunk (clones {:.2}), collect {:.2} ms/chunk; merge {m} chunks: {:.2} ms/chunk",
        ms(0) / d,
        ms(3) / d,
        ms(1) / d,
        ms(2) / m,
    )
}

/// What decorating one chunk changed in one of the nine chunks it can reach (itself included).
#[derive(Clone, Default)]
pub struct TargetDelta {
    /// Chunk offset of the target from the decorating chunk, each in `-1..=1`.
    pub dx: i8,
    pub dz: i8,
    /// `(ProtoBlocks index, new state)` in ascending index order.
    pub blocks: Vec<(u32, BlockStateId)>,
    pub block_entities: Vec<NbtCompound>,
    pub structure_entities: Vec<NbtCompound>,
    pub fluid_ticks: Vec<ScheduledTick<&'static Fluid>>,
    pub block_ticks: Vec<ScheduledTick<&'static Block>>,
    pub post_processing: Vec<u32>,
    /// Cells of the decorating chunk (only set for `dx == dz == 0`) that its structure pieces wrote, ascending. The
    /// features of a chunk that merges later ran without seeing those pieces, so they may not overwrite them.
    pub structure: Vec<u32>,
}

impl TargetDelta {
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.blocks.is_empty()
            && self.block_entities.is_empty()
            && self.structure_entities.is_empty()
            && self.fluid_ticks.is_empty()
            && self.block_ticks.is_empty()
            && self.post_processing.is_empty()
            && self.structure.is_empty()
    }

    const fn heap_bytes(&self) -> usize {
        self.blocks.capacity() * size_of::<(u32, BlockStateId)>()
            + (self.post_processing.capacity() + self.structure.capacity()) * 4
            + (self.fluid_ticks.capacity() + self.block_ticks.capacity()) * 40
            + (self.block_entities.len() + self.structure_entities.len()) * 200
    }
}

/// The result of decorating chunk `(x, z)`; shared (`Arc`) between the chunk system and the tasks reading it.
#[derive(Clone, Default)]
pub struct Decoration {
    pub x: i32,
    pub z: i32,
    /// What the second pass (`Refine`) of the chunk wrote: the part that the chunks around it apply in `Features`.
    pub targets: Vec<TargetDelta>,
    /// What the first pass (`Decorate`) wrote, against the carved area alone: only the chunks that come after this one
    /// in the fixed order read it, as the context of their second pass; dropped once all of them have run it.
    pub pre: Vec<TargetDelta>,
    /// Chests and spawners the chunk's structure placement put into itself, recorded on the pieces when it merges.
    pub marks: Vec<super::structure::structures::PlacedMark>,
}

impl Decoration {
    #[must_use]
    pub fn target(&self, dx: i32, dz: i32) -> Option<&TargetDelta> {
        self.targets
            .iter()
            .find(|t| i32::from(t.dx) == dx && i32::from(t.dz) == dz)
    }

    /// Approximate heap use, for the memory report.
    #[must_use]
    pub fn heap_bytes(&self) -> usize {
        self.targets
            .iter()
            .chain(self.pre.iter())
            .map(TargetDelta::heap_bytes)
            .sum()
    }

    /// Records the cells of the decorating chunk that its structure pieces wrote.
    pub(crate) fn set_structure_cells(&mut self, mut cells: Vec<u32>) {
        if cells.is_empty() {
            return;
        }
        cells.sort_unstable();
        cells.dedup();
        if let Some(own) = self.targets.iter_mut().find(|t| t.dx == 0 && t.dz == 0) {
            own.structure = cells;
        } else {
            self.targets.push(TargetDelta {
                structure: cells,
                ..TargetDelta::default()
            });
        }
    }

    /// The same decoration without the part aimed at the chunk itself: what is still needed by the neighbours once
    /// the chunk has applied it.
    #[must_use]
    pub fn spill_only(&self) -> Self {
        Self {
            x: self.x,
            z: self.z,
            targets: self
                .targets
                .iter()
                .filter(|t| t.dx != 0 || t.dz != 0)
                .cloned()
                .collect(),
            pre: Vec::new(),
            marks: Vec::new(),
        }
    }

    /// The same decoration limited to the targets for which `keep(dx, dz)` holds.
    #[must_use]
    pub fn retain_targets(&self, keep: impl Fn(i32, i32) -> bool) -> Self {
        Self {
            x: self.x,
            z: self.z,
            targets: self
                .targets
                .iter()
                .filter(|t| keep(i32::from(t.dx), i32::from(t.dz)))
                .cloned()
                .collect(),
            pre: Vec::new(),
            marks: Vec::new(),
        }
    }
}

/// The state of one chunk before the decoration run: block storage (shared, so this costs nothing) and the lengths
/// of the lists the run appends to.
pub struct ChunkMark {
    blocks: ProtoBlocks,
    block_entities: usize,
    structure_entities: usize,
    fluid_ticks: usize,
    block_ticks: usize,
    post_processing: usize,
}

impl ChunkMark {
    #[must_use]
    pub fn of(chunk: &ProtoChunk) -> Self {
        Self {
            blocks: chunk.flat_block_map.clone(),
            block_entities: chunk.pending_block_entities.len(),
            structure_entities: chunk.pending_structure_entities_len(),
            fluid_ticks: chunk.fluid_ticks.len(),
            block_ticks: chunk.block_ticks.len(),
            post_processing: chunk.post_processing.len(),
        }
    }

    /// What `after` (the chunk after the run) added to the state this mark was taken from.
    #[must_use]
    pub fn delta_of(&self, after: &ProtoChunk, dx: i32, dz: i32) -> TargetDelta {
        let mut delta = TargetDelta {
            dx: dx as i8,
            dz: dz as i8,
            ..TargetDelta::default()
        };
        after
            .flat_block_map
            .for_each_diff(&self.blocks, |index, state| {
                delta.blocks.push((index as u32, state));
            });
        delta.block_entities = after.pending_block_entities
            [self.block_entities.min(after.pending_block_entities.len())..]
            .to_vec();
        delta.structure_entities = after.pending_structure_entities_since(self.structure_entities);
        delta.fluid_ticks =
            after.fluid_ticks[self.fluid_ticks.min(after.fluid_ticks.len())..].to_vec();
        delta.block_ticks =
            after.block_ticks[self.block_ticks.min(after.block_ticks.len())..].to_vec();
        delta.post_processing =
            after.post_processing[self.post_processing.min(after.post_processing.len())..].to_vec();
        delta.blocks.shrink_to_fit();
        delta
    }
}

/// Collects the [`Decoration`] of chunk `(x, z)` from the working copies it ran on.
///
/// `work` holds the nine chunks in `dx * 3 + dz` order (`None` for a neighbour that cannot be written, a finished chunk of an old world), `marks` their states from before the run.
///
#[must_use]
pub fn collect(
    x: i32,
    z: i32,
    work: &[Option<&ProtoChunk>; 9],
    marks: &[Option<ChunkMark>; 9],
) -> Decoration {
    let mut targets = Vec::new();
    for dx in -1..=1i32 {
        for dz in -1..=1i32 {
            let i = ((dx + 1) * 3 + dz + 1) as usize;
            let (Some(after), Some(mark)) = (work[i], marks[i].as_ref()) else {
                continue;
            };
            let delta = mark.delta_of(after, dx, dz);
            if !delta.is_empty() {
                targets.push(delta);
            }
        }
    }
    Decoration {
        x,
        z,
        targets,
        pre: Vec::new(),
        marks: Vec::new(),
    }
}

/// Applies the deltas aimed at `chunk` by the given decorations. The order is fixed: ascending source chunk (`x`
/// first, then `z`), whatever order the decorations are passed in or finished in.
///
/// Structure pieces are the exception to "the later source wins": a source that comes after the chunk itself does not
/// write into the cells the chunk's own structure pieces placed. Its features ran on the area without those pieces
/// (vanilla features see them and leave blocks such as bookshelves alone, or are overwritten by the piece).
pub fn merge_into(chunk: &mut ProtoChunk, sources: &[Arc<Decoration>]) {
    let mut ordered: Vec<&Arc<Decoration>> = sources.iter().collect();
    ordered.sort_by_key(|d| (d.x, d.z));
    let own = (chunk.x, chunk.z);
    let structure = ordered
        .iter()
        .find(|d| (d.x, d.z) == own)
        .and_then(|d| d.target(0, 0))
        .map_or(&[][..], |t| t.structure.as_slice());
    for decoration in ordered {
        let Some(delta) = decoration.target(chunk.x - decoration.x, chunk.z - decoration.z) else {
            continue;
        };
        let protected = if (decoration.x, decoration.z) > own {
            structure
        } else {
            &[]
        };
        chunk.apply_delta_around(delta, protected);
    }
}

impl ProtoChunk {
    /// Writes a recorded delta into this chunk: blocks through the normal setter (heightmaps follow), then the
    /// lists in recorded order.
    pub fn apply_delta(&mut self, delta: &TargetDelta) {
        self.apply_delta_around(delta, &[]);
    }

    /// [`Self::apply_delta`] without the blocks and block entities at the `protected` indices (ascending).
    fn apply_delta_around(&mut self, delta: &TargetDelta, protected: &[u32]) {
        let is_protected = |index: u32| protected.binary_search(&index).is_ok();
        for &(index, state) in &delta.blocks {
            if !is_protected(index) {
                self.set_block_state_by_index(index as usize, state);
            }
        }
        let entities: Vec<NbtCompound> = delta
            .block_entities
            .iter()
            .filter(|nbt| {
                protected.is_empty() || !self.block_entity_index(nbt).is_some_and(is_protected)
            })
            .cloned()
            .collect();
        self.pending_block_entities.extend(entities);
        self.extend_pending_structure_entities(&delta.structure_entities);
        self.fluid_ticks.extend(delta.fluid_ticks.iter().cloned());
        self.block_ticks.extend(delta.block_ticks.iter().cloned());
        for &packed in &delta.post_processing {
            if !self.post_processing.contains(&packed) {
                self.post_processing.push(packed);
            }
        }
    }
}

// --- persistence: a decoration whose neighbours have not all applied it yet is saved with its chunk ---

/// Namespace and key of the chunk custom data that carries a pending decoration.
pub const SAVE_NAMESPACE: &str = "pumpkin";
pub const SAVE_KEY: &str = "decoration_spill";
/// Chunk custom data key of the stage (`Carvers` or `Decorate`) of a chunk saved with the file status `terrain`.
pub const TERRAIN_STAGE_KEY: &str = "terrain_stage";

impl Decoration {
    #[must_use]
    pub fn to_nbt(&self) -> NbtCompound {
        let mut root = NbtCompound::new();
        root.put_int("x", self.x);
        root.put_int("z", self.z);
        root.put_list("targets", Self::deltas_to_nbt(&self.targets));
        root.put_list("pre", Self::deltas_to_nbt(&self.pre));
        root
    }

    fn deltas_to_nbt(deltas: &[TargetDelta]) -> Vec<NbtTag> {
        let mut list = Vec::with_capacity(deltas.len());
        for t in deltas {
            let mut c = NbtCompound::new();
            c.put_byte("dx", t.dx);
            c.put_byte("dz", t.dz);
            c.put(
                "structure",
                NbtTag::IntArray(t.structure.iter().map(|&p| p as i32).collect()),
            );
            let mut blocks = Vec::with_capacity(t.blocks.len() * 2);
            for &(index, state) in &t.blocks {
                blocks.push(index as i32);
                blocks.push(i32::from(state.as_u16()));
            }
            c.put("blocks", NbtTag::IntArray(blocks));
            c.put(
                "post",
                NbtTag::IntArray(t.post_processing.iter().map(|&p| p as i32).collect()),
            );
            c.put_list(
                "block_entities",
                t.block_entities
                    .iter()
                    .cloned()
                    .map(NbtTag::Compound)
                    .collect(),
            );
            c.put_list(
                "structure_entities",
                t.structure_entities
                    .iter()
                    .cloned()
                    .map(NbtTag::Compound)
                    .collect(),
            );
            c.put_list(
                "block_ticks",
                t.block_ticks
                    .iter()
                    .map(|tick| NbtTag::Compound(tick.to_nbt_compound()))
                    .collect(),
            );
            c.put_list(
                "fluid_ticks",
                t.fluid_ticks
                    .iter()
                    .map(|tick| NbtTag::Compound(tick.to_nbt_compound()))
                    .collect(),
            );
            list.push(NbtTag::Compound(c));
        }
        list
    }

    #[must_use]
    pub fn from_nbt(root: &NbtCompound) -> Option<Self> {
        Some(Self {
            x: root.get_int("x")?,
            z: root.get_int("z")?,
            targets: Self::deltas_from_nbt(root.get_list("targets")?)?,
            pre: root
                .get_list("pre")
                .and_then(Self::deltas_from_nbt)
                .unwrap_or_default(),
            marks: Vec::new(),
        })
    }

    fn deltas_from_nbt(list: &[NbtTag]) -> Option<Vec<TargetDelta>> {
        let mut targets = Vec::new();
        for tag in list {
            let NbtTag::Compound(c) = tag else { continue };
            let mut t = TargetDelta {
                dx: c.get_byte("dx")?,
                dz: c.get_byte("dz")?,
                ..TargetDelta::default()
            };
            for pair in c.get_int_array("blocks")?.as_chunks::<2>().0 {
                t.blocks
                    .push((pair[0] as u32, BlockStateId::new_or_air(pair[1] as u16)));
            }
            t.post_processing = c.get_int_array("post")?.iter().map(|&p| p as u32).collect();
            t.structure = c
                .get_int_array("structure")
                .map(|a| a.iter().map(|&p| p as u32).collect())
                .unwrap_or_default();
            let compounds = |name: &str| -> Vec<NbtCompound> {
                c.get_list(name)
                    .map(|l| {
                        l.iter()
                            .filter_map(|tag| match tag {
                                NbtTag::Compound(c) => Some(c.clone()),
                                _ => None,
                            })
                            .collect()
                    })
                    .unwrap_or_default()
            };
            t.block_entities = compounds("block_entities");
            t.structure_entities = compounds("structure_entities");
            t.block_ticks = compounds("block_ticks")
                .iter()
                .filter_map(ScheduledTick::from_nbt_compound)
                .collect();
            t.fluid_ticks = compounds("fluid_ticks")
                .iter()
                .filter_map(ScheduledTick::from_nbt_compound)
                .collect();
            targets.push(t);
        }
        Some(targets)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::generation::get_world_gen;
    use pumpkin_data::dimension::Dimension;
    use pumpkin_util::world_seed::Seed;

    fn chunk(x: i32, z: i32) -> ProtoChunk {
        let generator = get_world_gen(
            Seed(7),
            Dimension::OVERWORLD,
            false,
            Vec::new(),
            String::new(),
        );
        ProtoChunk::new(x, z, &generator)
    }

    fn state(block: &Block) -> u16 {
        block.default_state.id.as_u16()
    }

    fn delta(dx: i8, dz: i8, index: u32, id: u16) -> TargetDelta {
        TargetDelta {
            dx,
            dz,
            blocks: vec![(index, BlockStateId::new_or_air(id))],
            ..TargetDelta::default()
        }
    }

    #[test]
    fn merge_does_not_depend_on_the_order_sources_arrive_in() {
        // two decorations write the same cell of chunk (0, 0): the one of the lower chunk is applied first
        let from_west = Arc::new(Decoration {
            x: -1,
            z: 0,
            targets: vec![delta(1, 0, 5, state(&Block::DIRT))],
            pre: Vec::new(),
            marks: Vec::new(),
        });
        let from_east = Arc::new(Decoration {
            x: 1,
            z: 0,
            targets: vec![delta(-1, 0, 5, state(&Block::SAND))],
            pre: Vec::new(),
            marks: Vec::new(),
        });
        let own = Arc::new(Decoration {
            pre: Vec::new(),
            x: 0,
            z: 0,
            targets: vec![TargetDelta {
                blocks: vec![
                    (5, BlockStateId::new_or_air(state(&Block::GRAVEL))),
                    (6, BlockStateId::new_or_air(state(&Block::GRAVEL))),
                ],
                ..TargetDelta::default()
            }],
            marks: Vec::new(),
        });
        let mut results = Vec::new();
        for order in [
            [&from_west, &from_east, &own],
            [&own, &from_east, &from_west],
            [&from_east, &own, &from_west],
        ] {
            let mut target = chunk(0, 0);
            let sources: Vec<Arc<Decoration>> = order.iter().map(|d| (*d).clone()).collect();
            merge_into(&mut target, &sources);
            results.push((target.flat_block_map.get(5), target.flat_block_map.get(6)));
        }
        assert!(results.windows(2).all(|w| w[0] == w[1]), "{results:?}");
        // ascending source chunk, so the eastern chunk's write is the last one for cell 5 and own wins cell 6
        assert_eq!(results[0].0, BlockStateId::new_or_air(state(&Block::SAND)));
        assert_eq!(
            results[0].1,
            BlockStateId::new_or_air(state(&Block::GRAVEL))
        );
    }

    #[test]
    fn a_later_chunks_features_do_not_overwrite_structure_pieces() {
        let decoration = |x: i32, target: TargetDelta| {
            Arc::new(Decoration {
                x,
                targets: vec![target],
                ..Decoration::default()
            })
        };
        let mut own = delta(0, 0, 5, state(&Block::BOOKSHELF));
        own.structure = vec![5];
        let mut east = delta(-1, 0, 5, state(&Block::CLAY));
        east.blocks
            .push((6, BlockStateId::new_or_air(state(&Block::CLAY))));
        let mut target = chunk(0, 0);
        merge_into(&mut target, &[decoration(1, east), decoration(0, own)]);
        assert_eq!(
            target.flat_block_map.get(5),
            BlockStateId::new_or_air(state(&Block::BOOKSHELF))
        );
        // outside the pieces the later source still wins
        assert_eq!(
            target.flat_block_map.get(6),
            BlockStateId::new_or_air(state(&Block::CLAY))
        );
    }

    #[test]
    fn a_decoration_survives_the_chunk_file() {
        let mut d = Decoration {
            pre: Vec::new(),
            x: 3,
            z: -4,
            targets: vec![
                delta(-1, 1, 77, state(&Block::DIRT)),
                delta(0, 0, 4095, state(&Block::STONE)),
            ],
            marks: Vec::new(),
        };
        d.targets[0].post_processing = vec![1, 65537];
        d.targets[1].structure = vec![9, 4095];
        let back = Decoration::from_nbt(&d.to_nbt()).expect("readable");
        assert_eq!((back.x, back.z), (3, -4));
        assert_eq!(back.targets.len(), 2);
        assert_eq!(back.targets[0].blocks, d.targets[0].blocks);
        assert_eq!(back.targets[0].post_processing, vec![1, 65537]);
        assert_eq!((back.targets[1].dx, back.targets[1].dz), (0, 0));
        assert_eq!(back.targets[1].structure, vec![9, 4095]);
        assert_eq!(back.spill_only().targets.len(), 1);
    }

    #[test]
    fn delta_of_reports_only_what_the_run_changed() {
        let mut before = chunk(0, 0);
        before.set_block_state(1, 64, 2, Block::STONE.default_state);
        before.flat_block_map.compact();
        let mark = ChunkMark::of(&before);
        let mut after = before.clone_for_decoration();
        after.set_block_state(3, 70, 4, Block::DIRT.default_state);
        // writing the value that is already there changes nothing
        after.set_block_state(1, 64, 2, Block::STONE.default_state);
        let delta = mark.delta_of(&after, 0, 0);
        assert_eq!(delta.blocks.len(), 1);
        // the writer's copy and the chunk it was cloned from stay independent
        assert_eq!(
            before.get_block_state_raw(3, 70 - i32::from(before.bottom_y()), 4),
            BlockStateId::AIR
        );
        let mut applied = before.clone_for_decoration();
        applied.apply_delta(&delta);
        assert_eq!(
            applied.get_block_state_raw(3, 70 - i32::from(applied.bottom_y()), 4),
            Block::DIRT.default_state.id
        );
    }
}
