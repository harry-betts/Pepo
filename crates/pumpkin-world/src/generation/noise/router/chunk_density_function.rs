use std::sync::Arc;

use pumpkin_util::math::{block_box::BlockBox, vector3::Vector3};

use super::{
    chunk_noise_router::{ChunkNoiseFunctionComponent, MutableChunkNoiseFunctionComponentImpl},
    density_function::{
        NoiseFunctionComponentRange,
        beardifier::{Beardifier, BeardifierJunction, BeardifierStructure},
        math::BlendKind,
    },
    density_volume::{DensityBuffer, DensityVolume},
};
use crate::generation::blender::Blender;

pub struct ChunkNoiseFunctionBuilderOptions {
    pub beardifier_structures: Vec<BeardifierStructure>,
    pub beardifier_junctions: Vec<BeardifierJunction>,
    pub affected_box: Option<BlockBox>,
    /// Old-terrain blender of the chunk being generated; `None` (or an empty blender) keeps
    /// `blend_alpha` = 1, `blend_offset` = 0 and `blend_density` = identity.
    pub blender: Option<Arc<Blender>>,
}

impl ChunkNoiseFunctionBuilderOptions {
    #[must_use]
    pub const fn new(
        beardifier_structures: Vec<BeardifierStructure>,
        beardifier_junctions: Vec<BeardifierJunction>,
        affected_box: Option<BlockBox>,
    ) -> Self {
        Self {
            beardifier_structures,
            beardifier_junctions,
            affected_box,
            blender: None,
        }
    }

    #[must_use]
    pub fn with_blender(mut self, blender: Option<Arc<Blender>>) -> Self {
        self.blender = blender.filter(|b| !b.is_empty());
        self
    }
}

/// What a [`BlendComponent`] computes.
#[derive(Clone, Copy)]
pub enum BlendComponentKind {
    Alpha,
    Offset,
    /// `blend_density(input)`; the input lives at this stack index.
    Density(usize),
}

/// `minecraft:blend_alpha` / `blend_offset` / `blend_density` backed by the chunk's [`Blender`].
pub struct BlendComponent {
    kind: BlendComponentKind,
    blender: Arc<Blender>,
    min_value: f32,
    max_value: f32,
    /// Last `blend_alpha` / `blend_offset` result with its quart column: both only depend on the quart column
    /// (vanilla's `OutputBuffer`), while the volumes are filled y-innermost, so this saves the old-chunk scan for
    /// all but the first block of each quart column.
    column_memo: Option<(i32, i32, f32)>,
}

impl BlendComponent {
    #[must_use]
    pub const fn new(
        kind: BlendComponentKind,
        blender: Arc<Blender>,
        min_value: f32,
        max_value: f32,
    ) -> Self {
        Self {
            kind,
            blender,
            min_value,
            max_value,
            column_memo: None,
        }
    }

    fn column_value(&mut self, block_x: i32, block_z: i32, alpha: bool) -> f32 {
        let quart_x = block_x >> 2;
        let quart_z = block_z >> 2;
        if let Some((x, z, value)) = self.column_memo
            && x == quart_x
            && z == quart_z
        {
            return value;
        }
        let output = self.blender.blend_offset_and_factor(block_x, block_z);
        let value = if alpha {
            output.alpha as f32
        } else {
            output.blending_offset as f32
        };
        self.column_memo = Some((quart_x, quart_z, value));
        value
    }

    #[must_use]
    pub const fn from_blend_kind(kind: BlendKind) -> BlendComponentKind {
        match kind {
            BlendKind::Alpha => BlendComponentKind::Alpha,
            BlendKind::Offset => BlendComponentKind::Offset,
        }
    }
}

impl NoiseFunctionComponentRange for BlendComponent {
    #[inline]
    fn min(&self) -> f32 {
        self.min_value
    }

    #[inline]
    fn max(&self) -> f32 {
        self.max_value
    }
}

impl MutableChunkNoiseFunctionComponentImpl for BlendComponent {
    fn sample(
        &mut self,
        component_stack: &mut [ChunkNoiseFunctionComponent],
        pos: &Vector3<i32>,
    ) -> f32 {
        match self.kind {
            BlendComponentKind::Alpha => self.column_value(pos.x, pos.z, true),
            BlendComponentKind::Offset => self.column_value(pos.x, pos.z, false),
            BlendComponentKind::Density(input_index) => {
                let value = ChunkNoiseFunctionComponent::sample_from_stack(
                    &mut component_stack[..=input_index],
                    pos,
                );
                self.blender.blend_density(pos.x, pos.y, pos.z, value)
            }
        }
    }

    fn sample_volume(
        &mut self,
        component_stack: &mut [ChunkNoiseFunctionComponent],
        buffer: &mut [f32],
        volume: &DensityVolume,
    ) {
        match self.kind {
            BlendComponentKind::Density(input_index) => {
                ChunkNoiseFunctionComponent::sample_volume_from_stack(
                    &mut component_stack[..=input_index],
                    buffer,
                    volume,
                );
                let blender = &self.blender;
                for z in 0..volume.size_z {
                    let block_z = volume.block_z(z);
                    for x in 0..volume.size_x {
                        let block_x = volume.block_x(x);
                        for y in 0..volume.size_y {
                            let slot = volume.index_unchecked(x, y, z);
                            buffer[slot] = blender.blend_density(
                                block_x,
                                volume.block_y(y),
                                block_z,
                                buffer[slot],
                            );
                        }
                    }
                }
            }
            _ => volume.fill_with(buffer, |pos| self.sample(component_stack, pos)),
        }
    }
}

pub struct Cache {
    pub(crate) input_index: usize,
    volume: Option<DensityVolume>,
    buffer: Option<DensityBuffer>,
    value_key: Option<Vector3<i32>>,
    value: f32,
    min_value: f32,
    max_value: f32,
}

impl Cache {
    #[must_use]
    pub const fn new(input_index: usize, min_value: f32, max_value: f32) -> Self {
        Self {
            input_index,
            volume: None,
            buffer: None,
            value_key: None,
            value: 0.0,
            min_value,
            max_value,
        }
    }
}

impl NoiseFunctionComponentRange for Cache {
    #[inline]
    fn min(&self) -> f32 {
        self.min_value
    }

    #[inline]
    fn max(&self) -> f32 {
        self.max_value
    }
}

impl MutableChunkNoiseFunctionComponentImpl for Cache {
    fn sample(
        &mut self,
        component_stack: &mut [ChunkNoiseFunctionComponent],
        pos: &Vector3<i32>,
    ) -> f32 {
        if self.value_key == Some(*pos) {
            return self.value;
        }
        if let (Some(volume), Some(buffer)) = (&self.volume, &self.buffer)
            && let Some(index) = volume.index_of_block(pos.x, pos.y, pos.z)
        {
            return buffer[index];
        }
        let value = ChunkNoiseFunctionComponent::sample_from_stack(
            &mut component_stack[..=self.input_index],
            pos,
        );
        self.value_key = Some(*pos);
        self.value = value;
        value
    }

    fn sample_volume(
        &mut self,
        component_stack: &mut [ChunkNoiseFunctionComponent],
        buffer: &mut [f32],
        volume: &DensityVolume,
    ) {
        if self.volume.as_ref() != Some(volume) || self.buffer.is_none() {
            self.buffer = None;
            let mut cached = DensityBuffer::acquire(volume);
            ChunkNoiseFunctionComponent::sample_volume_from_stack(
                &mut component_stack[..=self.input_index],
                &mut cached,
                volume,
            );
            self.volume = Some(*volume);
            self.buffer = Some(cached);
        }
        if let Some(cached) = &self.buffer {
            buffer.copy_from_slice(cached);
        }
    }
}

pub struct Interpolated {
    pub(crate) input_index: usize,
    cell_size_xz: i32,
    cell_size_y: i32,
    min_value: f32,
    max_value: f32,
}

impl Interpolated {
    #[must_use]
    pub const fn new(
        input_index: usize,
        cell_size_xz: i32,
        cell_size_y: i32,
        min_value: f32,
        max_value: f32,
    ) -> Self {
        Self {
            input_index,
            cell_size_xz,
            cell_size_y,
            min_value,
            max_value,
        }
    }

    const fn is_cell_aligned(&self, volume: &DensityVolume) -> bool {
        (volume.step_block_x == self.cell_size_xz || volume.size_x == 1)
            && (volume.step_block_y == self.cell_size_y || volume.size_y == 1)
            && (volume.step_block_z == self.cell_size_xz || volume.size_z == 1)
            && volume.min_block_x.rem_euclid(self.cell_size_xz) == 0
            && volume.min_block_y.rem_euclid(self.cell_size_y) == 0
            && volume.min_block_z.rem_euclid(self.cell_size_xz) == 0
    }

    fn sample_with_block_step(
        &self,
        component_stack: &mut [ChunkNoiseFunctionComponent],
        buffer: &mut [f32],
        volume: &DensityVolume,
    ) {
        let min_cell_x = volume.min_block_x.div_euclid(self.cell_size_xz);
        let min_cell_y = volume.min_block_y.div_euclid(self.cell_size_y);
        let min_cell_z = volume.min_block_z.div_euclid(self.cell_size_xz);
        let max_block_x = volume.max_block_x();
        let max_block_y = volume.max_block_y();
        let max_block_z = volume.max_block_z();
        let cell_count_x = (max_block_x.div_euclid(self.cell_size_xz) - min_cell_x + 1) as usize;
        let cell_count_y = (max_block_y.div_euclid(self.cell_size_y) - min_cell_y + 1) as usize;
        let cell_count_z = (max_block_z.div_euclid(self.cell_size_xz) - min_cell_z + 1) as usize;
        let corner_count = |count: usize, max_block: i32, cell_size: i32| {
            if max_block.rem_euclid(cell_size) == 0 {
                count
            } else {
                count + 1
            }
        };
        let cell_volume = DensityVolume::new(
            corner_count(cell_count_x, max_block_x, self.cell_size_xz),
            corner_count(cell_count_y, max_block_y, self.cell_size_y),
            corner_count(cell_count_z, max_block_z, self.cell_size_xz),
            min_cell_x * self.cell_size_xz,
            min_cell_y * self.cell_size_y,
            min_cell_z * self.cell_size_xz,
            self.cell_size_xz,
            self.cell_size_y,
            self.cell_size_xz,
        );
        let mut corners = DensityBuffer::acquire(&cell_volume);
        ChunkNoiseFunctionComponent::sample_volume_from_stack(
            &mut component_stack[..=self.input_index],
            &mut corners,
            &cell_volume,
        );

        for cell_z in 0..cell_count_z {
            let next_z = (cell_z + 1).min(cell_volume.size_z - 1);
            for cell_x in 0..cell_count_x {
                let next_x = (cell_x + 1).min(cell_volume.size_x - 1);
                for cell_y in 0..cell_count_y {
                    let next_y = (cell_y + 1).min(cell_volume.size_y - 1);
                    let corner = |x: usize, y: usize, z: usize| {
                        corners[cell_volume.index_unchecked(x, y, z)]
                    };
                    self.fill_cell(
                        buffer,
                        volume,
                        &cell_volume,
                        [cell_x, cell_y, cell_z],
                        [
                            corner(cell_x, cell_y, cell_z),
                            corner(next_x, cell_y, cell_z),
                            corner(cell_x, next_y, cell_z),
                            corner(next_x, next_y, cell_z),
                            corner(cell_x, cell_y, next_z),
                            corner(next_x, cell_y, next_z),
                            corner(cell_x, next_y, next_z),
                            corner(next_x, next_y, next_z),
                        ],
                    );
                }
            }
        }
    }

    fn fill_cell(
        &self,
        buffer: &mut [f32],
        volume: &DensityVolume,
        cell_volume: &DensityVolume,
        cell: [usize; 3],
        [v000, v100, v010, v110, v001, v101, v011, v111]: [f32; 8],
    ) {
        let cell_out_x = cell_volume.block_x(cell[0]) - volume.min_block_x;
        let cell_out_y = cell_volume.block_y(cell[1]) - volume.min_block_y;
        let cell_out_z = cell_volume.block_z(cell[2]) - volume.min_block_z;
        let x0 = 0.max(-cell_out_x);
        let y0 = 0.max(-cell_out_y);
        let z0 = 0.max(-cell_out_z);
        let x1 = self.cell_size_xz.min(volume.size_x as i32 - cell_out_x) - 1;
        let y1 = self.cell_size_y.min(volume.size_y as i32 - cell_out_y) - 1;
        let z1 = self.cell_size_xz.min(volume.size_z as i32 - cell_out_z) - 1;

        // vanilla `Upscaler` (linear): the weights of offset `i` of a cell are `(1 - t, t)` with `t = i / cellSize` in
        // float, and a value is `c1 * a + c2 * b`, applied along x, then z, then y (no lerp form and no stepping:
        // either rounds differently in the last bit)
        let mut wy = [(0.0f32, 0.0f32); 64];
        let wy_len = (y1 - y0 + 1) as usize;
        let small_y = wy_len <= wy.len();
        if small_y {
            for (k, slot) in wy.iter_mut().take(wy_len).enumerate() {
                *slot = Self::weights(y0 + k as i32, self.cell_size_y);
            }
        }
        for x in x0..=x1 {
            let (x1w, x2w) = Self::weights(x, self.cell_size_xz);
            let out_x = (cell_out_x + x) as usize;
            // the four corners of the cell's x column: (y, z)
            let c00 = x1w * v000 + x2w * v100;
            let c01 = x1w * v001 + x2w * v101;
            let c10 = x1w * v010 + x2w * v110;
            let c11 = x1w * v011 + x2w * v111;
            for z in z0..=z1 {
                let (z1w, z2w) = Self::weights(z, self.cell_size_xz);
                let out_z = (cell_out_z + z) as usize;
                let lo = z1w * c00 + z2w * c01;
                let hi = z1w * c10 + z2w * c11;
                let start = volume.index_unchecked(out_x, (cell_out_y + y0) as usize, out_z);
                for (k, slot) in buffer[start..start + wy_len].iter_mut().enumerate() {
                    let (y1w, y2w) = if small_y {
                        wy[k]
                    } else {
                        Self::weights(y0 + k as i32, self.cell_size_y)
                    };
                    *slot = y1w * lo + y2w * hi;
                }
            }
        }
    }

    /// The weights of the block at offset `i` of a cell of `cell` blocks.
    #[inline]
    fn weights(i: i32, cell: i32) -> (f32, f32) {
        let t = i as f32 / cell as f32;
        (1.0 - t, t)
    }
}

impl NoiseFunctionComponentRange for Interpolated {
    #[inline]
    fn min(&self) -> f32 {
        self.min_value
    }

    #[inline]
    fn max(&self) -> f32 {
        self.max_value
    }
}

impl MutableChunkNoiseFunctionComponentImpl for Interpolated {
    fn sample(
        &mut self,
        component_stack: &mut [ChunkNoiseFunctionComponent],
        pos: &Vector3<i32>,
    ) -> f32 {
        let x_in_cell = pos.x.rem_euclid(self.cell_size_xz);
        let y_in_cell = pos.y.rem_euclid(self.cell_size_y);
        let z_in_cell = pos.z.rem_euclid(self.cell_size_xz);
        if x_in_cell == 0 && y_in_cell == 0 && z_in_cell == 0 {
            return ChunkNoiseFunctionComponent::sample_from_stack(
                &mut component_stack[..=self.input_index],
                pos,
            );
        }
        let cell_volume = DensityVolume::new(
            2,
            2,
            2,
            pos.x - x_in_cell,
            pos.y - y_in_cell,
            pos.z - z_in_cell,
            self.cell_size_xz,
            self.cell_size_y,
            self.cell_size_xz,
        );
        let mut corners = DensityBuffer::acquire(&cell_volume);
        ChunkNoiseFunctionComponent::sample_volume_from_stack(
            &mut component_stack[..=self.input_index],
            &mut corners,
            &cell_volume,
        );
        let corner = |x: usize, y: usize, z: usize| corners[cell_volume.index_unchecked(x, y, z)];
        // see `fill_cell`: vanilla's linear `Upscaler`, x then z then y
        let (x1w, x2w) = Self::weights(x_in_cell, self.cell_size_xz);
        let (z1w, z2w) = Self::weights(z_in_cell, self.cell_size_xz);
        let (y1w, y2w) = Self::weights(y_in_cell, self.cell_size_y);
        let along_x = |y: usize, z: usize| x1w * corner(0, y, z) + x2w * corner(1, y, z);
        let along_z = |y: usize| z1w * along_x(y, 0) + z2w * along_x(y, 1);
        y1w * along_z(0) + y2w * along_z(1)
    }

    fn sample_volume(
        &mut self,
        component_stack: &mut [ChunkNoiseFunctionComponent],
        buffer: &mut [f32],
        volume: &DensityVolume,
    ) {
        if self.is_cell_aligned(volume) {
            ChunkNoiseFunctionComponent::sample_volume_from_stack(
                &mut component_stack[..=self.input_index],
                buffer,
                volume,
            );
        } else if volume.is_block_step() {
            self.sample_with_block_step(component_stack, buffer, volume);
        } else {
            let block_volume = DensityVolume::with_block_step(
                volume.size_x * volume.step_block_x as usize,
                volume.size_y * volume.step_block_y as usize,
                volume.size_z * volume.step_block_z as usize,
                volume.min_block_x,
                volume.min_block_y,
                volume.min_block_z,
            );
            let mut blocks = DensityBuffer::acquire(&block_volume);
            self.sample_with_block_step(component_stack, &mut blocks, &block_volume);
            for z in 0..volume.size_z {
                for x in 0..volume.size_x {
                    for y in 0..volume.size_y {
                        buffer[volume.index_unchecked(x, y, z)] = blocks[block_volume
                            .index_unchecked(
                                x * volume.step_block_x as usize,
                                y * volume.step_block_y as usize,
                                z * volume.step_block_z as usize,
                            )];
                    }
                }
            }
        }
    }
}

pub enum ChunkSpecificNoiseFunctionComponent {
    Cache(Cache),
    Interpolated(Interpolated),
    Beardifier(Beardifier),
    Blend(BlendComponent),
}

impl NoiseFunctionComponentRange for ChunkSpecificNoiseFunctionComponent {
    #[inline]
    fn min(&self) -> f32 {
        match self {
            Self::Cache(c) => c.min(),
            Self::Interpolated(i) => i.min(),
            Self::Beardifier(b) => b.min(),
            Self::Blend(b) => b.min(),
        }
    }

    #[inline]
    fn max(&self) -> f32 {
        match self {
            Self::Cache(c) => c.max(),
            Self::Interpolated(i) => i.max(),
            Self::Beardifier(b) => b.max(),
            Self::Blend(b) => b.max(),
        }
    }
}

impl MutableChunkNoiseFunctionComponentImpl for ChunkSpecificNoiseFunctionComponent {
    #[inline]
    fn sample(
        &mut self,
        component_stack: &mut [ChunkNoiseFunctionComponent],
        pos: &Vector3<i32>,
    ) -> f32 {
        match self {
            Self::Cache(c) => c.sample(component_stack, pos),
            Self::Interpolated(i) => i.sample(component_stack, pos),
            Self::Beardifier(b) => b.sample(component_stack, pos),
            Self::Blend(b) => b.sample(component_stack, pos),
        }
    }

    #[inline]
    fn sample_volume(
        &mut self,
        component_stack: &mut [ChunkNoiseFunctionComponent],
        buffer: &mut [f32],
        volume: &DensityVolume,
    ) {
        match self {
            Self::Cache(c) => c.sample_volume(component_stack, buffer, volume),
            Self::Interpolated(i) => i.sample_volume(component_stack, buffer, volume),
            Self::Beardifier(b) => b.sample_volume(component_stack, buffer, volume),
            Self::Blend(b) => b.sample_volume(component_stack, buffer, volume),
        }
    }
}
