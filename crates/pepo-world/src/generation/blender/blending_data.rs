//! Vanilla `BlendingData` (26.3): the "old terrain" marker stored in chunk NBT plus the per-edge-column data that
//! `Blender` blends newly generated neighbours towards.
//!
//! * [`BlendingData`] is `BlendingData.Packed`: `min_section`, `max_section` (exclusive, i.e. `maxSectionY + 1`) and
//!   the optional `heights` (16 floats, `Float.MAX_VALUE` = no value). This is what is read from / written to the
//!   `blending_data` chunk NBT compound.
//! * [`BlendingColumns`] is the data vanilla computes lazily in `BlendingData.calculateData` from the blocks and
//!   biomes of the old chunk: 16 edge columns (7 on the inside north/west edge, 9 on the outside south/east edge) with
//!   a height, a density column and a biome column each. Which columns are active depends on which neighbours of the
//!   old chunk are *not* old (`sideByGenerationAge`), see [`direction_mask`].

use pepo_data::{
    Block, BlockId, BlockStateId,
    chunk::Biome,
    tag::{self},
};
use pepo_nbt::{compound::NbtCompound, tag::NbtTag};

/// `Float.MAX_VALUE`: "no value" marker used by vanilla for heights and cell values.
pub const NO_VALUE: f32 = f32::MAX;

const QUARTS_PER_SECTION: i32 = 4;
/// `CELL_HORIZONTAL_MAX_INDEX_INSIDE`
const MAX_INDEX_INSIDE: i32 = QUARTS_PER_SECTION - 1;
/// `CELL_HORIZONTAL_MAX_INDEX_OUTSIDE`
const MAX_INDEX_OUTSIDE: i32 = QUARTS_PER_SECTION;
/// `CELL_COLUMN_INSIDE_COUNT`
const COLUMN_INSIDE_COUNT: i32 = 2 * MAX_INDEX_INSIDE + 1;
/// `CELL_COLUMN_OUTSIDE_COUNT`
const COLUMN_OUTSIDE_COUNT: i32 = 2 * MAX_INDEX_OUTSIDE + 1;
/// `CELL_COLUMN_COUNT`
pub const COLUMN_COUNT: usize = (COLUMN_INSIDE_COUNT + COLUMN_OUTSIDE_COUNT) as usize;

const BLENDING_DENSITY_FACTOR: f32 = 0.1;

/// The eight horizontal neighbours (vanilla `CompositeDirection.Direction8`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Direction8 {
    North,
    NorthEast,
    East,
    SouthEast,
    South,
    SouthWest,
    West,
    NorthWest,
}

impl Direction8 {
    pub const ALL: [Self; 8] = [
        Self::North,
        Self::NorthEast,
        Self::East,
        Self::SouthEast,
        Self::South,
        Self::SouthWest,
        Self::West,
        Self::NorthWest,
    ];

    #[must_use]
    pub const fn step_x(self) -> i32 {
        match self {
            Self::NorthEast | Self::East | Self::SouthEast => 1,
            Self::SouthWest | Self::West | Self::NorthWest => -1,
            Self::North | Self::South => 0,
        }
    }

    #[must_use]
    pub const fn step_z(self) -> i32 {
        match self {
            Self::North | Self::NorthEast | Self::NorthWest => -1,
            Self::SouthEast | Self::South | Self::SouthWest => 1,
            Self::East | Self::West => 0,
        }
    }
}

/// `BlendingData.Packed`: what is persisted in the `blending_data` chunk NBT compound.
#[derive(Clone, Debug, PartialEq)]
pub struct BlendingData {
    /// `LevelHeightAccessor.getMinSectionY()` of the area with old generation.
    pub min_section: i32,
    /// `getMaxSectionY() + 1` (exclusive).
    pub max_section: i32,
    /// Optional already-known edge heights (`COLUMN_COUNT` entries, [`NO_VALUE`] = unknown).
    pub heights: Option<[f32; COLUMN_COUNT]>,
    /// Heights a blend scanned from this chunk after it was loaded, see [`BlendingData::remember_heights`].
    pub scanned_heights: std::sync::OnceLock<Box<[f32; COLUMN_COUNT]>>,
}

impl BlendingData {
    /// Parses a `blending_data` compound. Returns `None` when the mandatory ints are missing. A `heights` list of
    /// the wrong size (or of non-float entries) is ignored like vanilla's lenient optional field would.
    #[must_use]
    pub fn from_nbt(tag: &NbtCompound) -> Option<Self> {
        let min_section = tag.get_int("min_section")?;
        let max_section = tag.get_int("max_section")?;
        let heights = tag.get_list("heights").and_then(|list| {
            if list.len() != COLUMN_COUNT {
                return None;
            }
            let mut heights = [NO_VALUE; COLUMN_COUNT];
            for (slot, value) in heights.iter_mut().zip(list) {
                *slot = match value {
                    NbtTag::Float(f) => *f,
                    NbtTag::Double(d) => *d as f32,
                    NbtTag::Int(i) => *i as f32,
                    NbtTag::Short(i) => f32::from(*i),
                    NbtTag::Byte(i) => f32::from(*i),
                    _ => return None,
                };
            }
            Some(heights)
        });
        if max_section <= min_section {
            return None;
        }
        Some(Self {
            min_section,
            max_section,
            heights,
            scanned_heights: std::sync::OnceLock::new(),
        })
    }

    /// Vanilla `BlendingData.calculateData` stores what it computed in `heights`, so a later save of the chunk keeps
    /// the terrain as it was first blended, whatever is edited afterwards. Only the first call counts, like vanilla's.
    pub fn remember_heights(&self, heights: impl FnOnce() -> [f32; COLUMN_COUNT]) {
        self.scanned_heights.get_or_init(|| Box::new(heights()));
    }

    /// `BlendingData.pack()` -> compound. `heights` is only written when at least one is known.
    #[must_use]
    pub fn to_nbt(&self) -> NbtCompound {
        let mut compound = NbtCompound::new();
        compound.put_int("min_section", self.min_section);
        compound.put_int("max_section", self.max_section);
        if let Some(heights) = self
            .scanned_heights
            .get()
            .map(Box::as_ref)
            .or(self.heights.as_ref())
            && heights.iter().any(|h| *h != NO_VALUE)
        {
            compound.put_list(
                "heights",
                heights.iter().map(|h| NbtTag::Float(*h)).collect(),
            );
        }
        compound
    }

    /// Number of 16 block sections of the old-generation area.
    #[must_use]
    pub const fn section_count(&self) -> i32 {
        self.max_section - self.min_section
    }

    /// Block min Y of the old-generation area.
    #[must_use]
    pub const fn min_y(&self) -> i32 {
        self.min_section * 16
    }
}

const fn inside_index(quart_x: i32, quart_z: i32) -> usize {
    (MAX_INDEX_INSIDE - quart_x + quart_z) as usize
}

const fn outside_index(quart_x: i32, quart_z: i32) -> usize {
    (COLUMN_INSIDE_COUNT + quart_x + MAX_INDEX_OUTSIDE - quart_z) as usize
}

const fn zero_if_negative(value: i32) -> i32 {
    value & !(value >> 31)
}

/// Quart X offset (relative to the chunk's min quart) of column `index`.
const fn column_x(index: usize) -> i32 {
    let index = index as i32;
    if index < COLUMN_INSIDE_COUNT {
        zero_if_negative(MAX_INDEX_INSIDE - index)
    } else {
        let i = index - COLUMN_INSIDE_COUNT;
        MAX_INDEX_OUTSIDE - zero_if_negative(MAX_INDEX_OUTSIDE - i)
    }
}

/// Quart Z offset (relative to the chunk's min quart) of column `index`.
const fn column_z(index: usize) -> i32 {
    let index = index as i32;
    if index < COLUMN_INSIDE_COUNT {
        zero_if_negative(index - MAX_INDEX_INSIDE)
    } else {
        let i = index - COLUMN_INSIDE_COUNT;
        MAX_INDEX_OUTSIDE - zero_if_negative(i - MAX_INDEX_OUTSIDE)
    }
}

/// Which of the 16 columns `BlendingData.calculateData` fills for the given set of directions in which the
/// neighbour chunk is **not** old (`sideByGenerationAge(.., false)`).
///
/// `is_new(d)` is true when the neighbour in
/// direction `d` is not old.
#[must_use]
pub fn direction_mask(is_new: impl Fn(Direction8) -> bool) -> u16 {
    use Direction8::{East, North, NorthEast, NorthWest, South, SouthEast, West};
    let mut mask = 0u16;
    let mut set = |index: usize| mask |= 1 << index;
    let north = is_new(North);
    let west = is_new(West);
    let east = is_new(East);
    let south = is_new(South);
    if north || west || is_new(NorthWest) {
        set(inside_index(0, 0));
    }
    if north {
        for i in 1..QUARTS_PER_SECTION {
            set(inside_index(i, 0));
        }
    }
    if west {
        for i in 1..QUARTS_PER_SECTION {
            set(inside_index(0, i));
        }
    }
    if east {
        for i in 1..QUARTS_PER_SECTION {
            set(outside_index(MAX_INDEX_OUTSIDE, i));
        }
    }
    if south {
        for i in 0..QUARTS_PER_SECTION {
            set(outside_index(i, MAX_INDEX_OUTSIDE));
        }
    }
    if east && is_new(NorthEast) {
        set(outside_index(MAX_INDEX_OUTSIDE, 0));
    }
    if east && south && is_new(SouthEast) {
        set(outside_index(MAX_INDEX_OUTSIDE, MAX_INDEX_OUTSIDE));
    }
    mask
}

/// Read access to the old chunk's blocks and biomes used to compute [`BlendingColumns`].
pub trait OldChunkAccess {
    /// Block state at chunk-local `x`/`z` (0..16) and absolute `y`; `None` outside the stored sections.
    fn block_state(&self, x: usize, y: i32, z: usize) -> Option<BlockStateId>;
    /// Biome id at chunk-local block `x`/`z` and absolute block `y`.
    fn biome_id(&self, x: usize, y: i32, z: usize) -> Option<u8>;
}

/// Block ids `BlendingData.SURFACE_BLOCKS` (used for the surface height scan).
fn is_surface_block(block: BlockId) -> bool {
    [
        Block::PODZOL.id,
        Block::GRAVEL.id,
        Block::GRASS_BLOCK.id,
        Block::STONE.id,
        Block::COARSE_DIRT.id,
        Block::SAND.id,
        Block::RED_SAND.id,
        Block::MYCELIUM.id,
        Block::SNOW_BLOCK.id,
        Block::TERRACOTTA.id,
        Block::DIRT.id,
    ]
    .contains(&block)
}

/// `BlendingData.isGround`
fn is_ground(state: BlockStateId) -> bool {
    let block_state = state.to_state();
    if block_state.is_air() {
        return false;
    }
    let block = BlockId::from_state_id(state);
    if block.has_tag(tag::Block::MINECRAFT_LEAVES) || block.has_tag(tag::Block::MINECRAFT_LOGS) {
        return false;
    }
    if block == Block::BROWN_MUSHROOM_BLOCK.id || block == Block::RED_MUSHROOM_BLOCK.id {
        return false;
    }
    block_state.get_block_collision_shapes().next().is_some()
}

/// Data computed from an old chunk's blocks/biomes for all 16 edge columns. Only the columns selected by the mask
/// stored next to it in the `Blender` are visible to the blending.
pub struct BlendingColumns {
    min_section: i32,
    section_count: i32,
    /// Heights stored in the NBT (`NO_VALUE` = absent). Always visible, like vanilla's `heights` array.
    saved_heights: [f32; COLUMN_COUNT],
    /// Heights scanned from the chunk's blocks; visible when the column is masked in and no saved height exists.
    computed_heights: [f32; COLUMN_COUNT],
    densities: Vec<Box<[f32]>>,
    biomes: Vec<Box<[u8]>>,
}

impl BlendingColumns {
    /// The heights a blend with this column mask sees: the saved ones, and the scanned ones of the columns in `mask`.
    #[must_use]
    pub fn known_heights(&self, mask: u16) -> [f32; COLUMN_COUNT] {
        std::array::from_fn(|index| {
            if self.saved_heights[index] != NO_VALUE || mask & (1 << index) == 0 {
                self.saved_heights[index]
            } else {
                self.computed_heights[index]
            }
        })
    }

    /// True when the NBT carried at least one height (such heights are always used by the blender).
    #[must_use]
    pub fn has_saved_heights(&self) -> bool {
        self.saved_heights.iter().any(|h| *h != NO_VALUE)
    }

    /// Computes all 16 columns (vanilla only computes the masked ones; the mask is applied when reading).
    #[must_use]
    pub fn compute(data: &BlendingData, chunk: &dyn OldChunkAccess) -> Self {
        let section_count = data.section_count();
        let min_y = data.min_y();
        let max_y = min_y + section_count * 16 - 1;
        let saved_heights = data.heights.unwrap_or([NO_VALUE; COLUMN_COUNT]);
        let mut computed_heights = [NO_VALUE; COLUMN_COUNT];
        let mut densities = Vec::with_capacity(COLUMN_COUNT);
        let mut biomes = Vec::with_capacity(COLUMN_COUNT);

        for index in 0..COLUMN_COUNT {
            // local block coordinates of the sampled column
            let qx = column_x(index);
            let qz = column_z(index);
            let block_x: usize = if qx >= MAX_INDEX_OUTSIDE {
                15
            } else {
                4 * qx as usize
            };
            let block_z: usize = if qz >= MAX_INDEX_OUTSIDE {
                15
            } else {
                4 * qz as usize
            };
            let height = if saved_heights[index] == NO_VALUE {
                let h = Self::height_at(chunk, block_x, block_z, min_y, max_y);
                computed_heights[index] = h as f32;
                h as f32
            } else {
                saved_heights[index]
            };
            densities.push(Self::density_column(
                chunk,
                block_x,
                block_z,
                height.floor() as i32,
                min_y,
                max_y,
                section_count,
                data.min_section,
            ));
            biomes.push(Self::biome_column(
                chunk,
                block_x,
                block_z,
                min_y,
                section_count,
            ));
        }

        Self {
            min_section: data.min_section,
            section_count,
            saved_heights,
            computed_heights,
            densities,
            biomes,
        }
    }

    /// `getHeightAtXZ` for a chunk without primed `WORLD_SURFACE_WG` heightmap (full chunks): scan from the top.
    fn height_at(chunk: &dyn OldChunkAccess, x: usize, z: usize, min_y: i32, max_y: i32) -> i32 {
        let mut y = max_y;
        while y > min_y {
            if let Some(state) = chunk.block_state(x, y, z)
                && is_surface_block(BlockId::from_state_id(state))
            {
                return y;
            }
            y -= 1;
        }
        min_y
    }

    fn is_ground_at(chunk: &dyn OldChunkAccess, x: usize, y: i32, z: usize) -> bool {
        chunk.block_state(x, y, z).is_some_and(is_ground)
    }

    /// `read1`/`read7`: `pos` is moved down by one per read.
    fn read(chunk: &dyn OldChunkAccess, x: usize, z: usize, y: &mut i32, count: i32) -> f32 {
        let mut sum = 0.0;
        for _ in 0..count {
            *y -= 1;
            sum += if Self::is_ground_at(chunk, x, *y, z) {
                1.0
            } else {
                -1.0
            };
        }
        sum
    }

    #[allow(clippy::too_many_arguments)]
    fn density_column(
        chunk: &dyn OldChunkAccess,
        x: usize,
        z: usize,
        height: i32,
        _min_y: i32,
        max_y: i32,
        section_count: i32,
        min_section: i32,
    ) -> Box<[f32]> {
        let cells = (section_count * 2) as usize;
        let mut column = vec![-1.0f32; cells];
        let mut y = max_y + 1;
        let mut last_read7 = Self::read(chunk, x, z, &mut y, 7);
        for i in (0..cells.saturating_sub(1)).rev() {
            let read1 = Self::read(chunk, x, z, &mut y, 1);
            let read7 = Self::read(chunk, x, z, &mut y, 7);
            column[i] = (last_read7 + read1 + read7) / 15.0;
            last_read7 = read7;
        }

        // getColumnMinY() = getMinY() + 1 with getMinY() = minSection * 2
        let column_min_y = min_section * 2 + 1;
        let cell_y = height.div_euclid(8);
        let index = cell_y - column_min_y;
        if index >= 0 && (index as usize) < cells - 1 {
            let index = index as usize;
            let h = (height as f32 + 0.5) % 8.0 / 8.0;
            let d = (1.0 - h) / h;
            let g = d.max(1.0) * 0.25;
            column[index + 1] = -d / g;
            column[index] = 1.0 / g;
        }
        column.into_boxed_slice()
    }

    fn biome_column(
        chunk: &dyn OldChunkAccess,
        x: usize,
        z: usize,
        min_y: i32,
        section_count: i32,
    ) -> Box<[u8]> {
        let quarts = (section_count * QUARTS_PER_SECTION) as usize;
        let min_quart_y = min_y >> 2;
        (0..quarts)
            .map(|i| {
                chunk
                    .biome_id(x, (min_quart_y + i as i32) * 4, z)
                    .unwrap_or(Biome::PLAINS.id)
            })
            .collect()
    }
}

/// One old chunk as seen by a [`Blender`](super::Blender): the shared computed columns plus the mask of the
/// columns active for this generation (neighbour dependent).
#[derive(Clone)]
pub struct OldChunkBlendData {
    pub columns: std::sync::Arc<BlendingColumns>,
    pub mask: u16,
}

impl OldChunkBlendData {
    /// Whether this old chunk can influence blending at all (no active column and no saved height = vanilla's
    /// empty `BlendingData`).
    #[must_use]
    pub fn has_data(&self) -> bool {
        self.mask != 0 || self.columns.has_saved_heights()
    }

    /// `getAreaWithOldGeneration()`: block min Y and block height of the old-generation area.
    #[must_use]
    pub fn area(&self) -> (i32, i32) {
        (
            self.columns.min_section * 16,
            self.columns.section_count * 16,
        )
    }

    const fn active(&self, index: usize) -> bool {
        self.mask & (1 << index) != 0
    }

    fn height_of(&self, index: usize) -> f32 {
        let saved = self.columns.saved_heights[index];
        if saved != NO_VALUE {
            saved
        } else if self.active(index) {
            self.columns.computed_heights[index]
        } else {
            NO_VALUE
        }
    }

    /// `getHeight(quartX, quartY, quartZ)`
    #[must_use]
    pub fn get_height(&self, quart_x: i32, quart_z: i32) -> f32 {
        if quart_x == MAX_INDEX_OUTSIDE || quart_z == MAX_INDEX_OUTSIDE {
            self.height_of(outside_index(quart_x, quart_z))
        } else if quart_x != 0 && quart_z != 0 {
            NO_VALUE
        } else {
            self.height_of(inside_index(quart_x, quart_z))
        }
    }

    fn column_density(&self, index: usize, cell_y: i32) -> f32 {
        if !self.active(index) {
            return NO_VALUE;
        }
        let column = &self.columns.densities[index];
        let i = cell_y - (self.columns.min_section * 2 + 1);
        if i < 0 || i as usize >= column.len() {
            return NO_VALUE;
        }
        column[i as usize] * BLENDING_DENSITY_FACTOR
    }

    /// `getDensity(cellX, cellY, cellZ)` (x/z in quarts relative to the chunk)
    #[must_use]
    pub fn get_density(&self, quart_x: i32, cell_y: i32, quart_z: i32) -> f32 {
        if cell_y == self.columns.min_section * 2 {
            return BLENDING_DENSITY_FACTOR;
        }
        if quart_x == MAX_INDEX_OUTSIDE || quart_z == MAX_INDEX_OUTSIDE {
            self.column_density(outside_index(quart_x, quart_z), cell_y)
        } else if quart_x != 0 && quart_z != 0 {
            NO_VALUE
        } else {
            self.column_density(inside_index(quart_x, quart_z), cell_y)
        }
    }

    /// `iterateHeights(chunkQuartX, chunkQuartZ, consumer)`
    pub fn iterate_heights(
        &self,
        chunk_quart_x: i32,
        chunk_quart_z: i32,
        mut consumer: impl FnMut(i32, i32, f32),
    ) {
        for index in 0..COLUMN_COUNT {
            let height = self.height_of(index);
            if height != NO_VALUE {
                consumer(
                    chunk_quart_x + column_x(index),
                    chunk_quart_z + column_z(index),
                    height,
                );
            }
        }
    }

    /// `iterateDensities(chunkQuartX, chunkQuartZ, minCellY, maxCellY, consumer)` (`maxCellY` exclusive)
    pub fn iterate_densities(
        &self,
        chunk_quart_x: i32,
        chunk_quart_z: i32,
        min_cell_y: i32,
        max_cell_y: i32,
        mut consumer: impl FnMut(i32, i32, i32, f32),
    ) {
        let column_min_y = self.columns.min_section * 2 + 1;
        let cell_count = self.columns.section_count * 2;
        let start = (min_cell_y - column_min_y).max(0);
        let end = cell_count.min(max_cell_y - column_min_y);
        for index in 0..COLUMN_COUNT {
            if !self.active(index) {
                continue;
            }
            let column = &self.columns.densities[index];
            let x = chunk_quart_x + column_x(index);
            let z = chunk_quart_z + column_z(index);
            for n in start..end {
                consumer(
                    x,
                    n + column_min_y,
                    z,
                    column[n as usize] * BLENDING_DENSITY_FACTOR,
                );
            }
        }
    }

    /// `iterateBiomes(chunkQuartX, quartY, chunkQuartZ, consumer)`
    pub fn iterate_biomes(
        &self,
        chunk_quart_x: i32,
        quart_y: i32,
        chunk_quart_z: i32,
        mut consumer: impl FnMut(i32, i32, &'static Biome),
    ) {
        let min_quart_y = self.columns.min_section * 4;
        let max_quart_y = min_quart_y + self.columns.section_count * 4 - 1;
        if quart_y < min_quart_y || quart_y > max_quart_y {
            return;
        }
        let i = (quart_y - min_quart_y) as usize;
        for index in 0..COLUMN_COUNT {
            if !self.active(index) {
                continue;
            }
            let Some(&id) = self.columns.biomes[index].get(i) else {
                continue;
            };
            if let Some(biome) = Biome::from_id(id) {
                consumer(
                    chunk_quart_x + column_x(index),
                    chunk_quart_z + column_z(index),
                    biome,
                );
            }
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn column_index_round_trip() {
        for qz in 0..=MAX_INDEX_INSIDE {
            let index = inside_index(0, qz);
            assert_eq!((column_x(index), column_z(index)), (0, qz));
        }
        for qx in 1..=MAX_INDEX_INSIDE {
            let index = inside_index(qx, 0);
            assert_eq!((column_x(index), column_z(index)), (qx, 0));
        }
        for q in 0..=MAX_INDEX_OUTSIDE {
            let index = outside_index(q, MAX_INDEX_OUTSIDE);
            assert_eq!((column_x(index), column_z(index)), (q, MAX_INDEX_OUTSIDE));
            let index = outside_index(MAX_INDEX_OUTSIDE, q);
            assert_eq!((column_x(index), column_z(index)), (MAX_INDEX_OUTSIDE, q));
        }
        assert_eq!(COLUMN_COUNT, 16);
    }

    #[test]
    fn nbt_round_trip() {
        let mut heights = [NO_VALUE; COLUMN_COUNT];
        heights[3] = 64.0;
        let data = BlendingData {
            scanned_heights: std::sync::OnceLock::new(),
            min_section: -4,
            max_section: 20,
            heights: Some(heights),
        };
        assert_eq!(BlendingData::from_nbt(&data.to_nbt()), Some(data));
        let no_heights = BlendingData {
            scanned_heights: std::sync::OnceLock::new(),
            min_section: -4,
            max_section: 20,
            heights: None,
        };
        assert_eq!(
            BlendingData::from_nbt(&no_heights.to_nbt()),
            Some(no_heights)
        );
    }

    #[test]
    fn heights_scanned_by_the_first_blend_are_saved() {
        let data = BlendingData {
            min_section: -4,
            max_section: 20,
            heights: None,
            scanned_heights: std::sync::OnceLock::new(),
        };
        let mut first = [NO_VALUE; COLUMN_COUNT];
        first[3] = 70.0;
        data.remember_heights(|| first);
        data.remember_heights(|| [1.0; COLUMN_COUNT]);
        let read = BlendingData::from_nbt(&data.to_nbt()).unwrap();
        assert_eq!(read.heights, Some(first));
    }
}
