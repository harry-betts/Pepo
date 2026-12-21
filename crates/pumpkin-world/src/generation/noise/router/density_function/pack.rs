//! Density functions no vanilla document uses; only data pack routers contain them.
use pumpkin_data::noise_router::{UpscaleData, UpscaleMode};
use pumpkin_util::math::vector3::Vector3;

use super::NoiseFunctionComponentRange;
use crate::generation::noise::router::{
    chunk_noise_router::{ChunkNoiseFunctionComponent, StaticChunkNoiseFunctionComponentImpl},
    density_volume::{DensityBuffer, DensityVolume},
};

/// Vanilla `Upscaler$Coefficients.compute`: the weights of the samples around the offset `t` of a cell.
fn coefficients(mode: UpscaleMode, t: f32) -> [f32; 4] {
    let square = t * t;
    let cube = t * t * t;
    match mode {
        UpscaleMode::Nearest => [1.0, 0.0, 0.0, 0.0],
        UpscaleMode::Linear => [1.0 - t, t, 0.0, 0.0],
        UpscaleMode::Cosine => {
            let eased = -((f64::from(std::f32::consts::PI * t)).cos() as f32 - 1.0) / 2.0;
            [1.0 - eased, eased, 0.0, 0.0]
        }
        UpscaleMode::Cubic => [
            -0.5 * cube + square - 0.5 * t,
            1.5 * cube - 2.5 * square + 1.0,
            -1.5 * cube + 2.0 * square + 0.5 * t,
            0.5 * cube - 0.5 * square,
        ],
        UpscaleMode::BSpline => {
            let inverse = 1.0 - t;
            [
                inverse * inverse * inverse / 6.0,
                (3.0 * cube - 6.0 * square + 4.0) / 6.0,
                (-3.0 * cube + 3.0 * square + 3.0 * t + 1.0) / 6.0,
                cube / 6.0,
            ]
        }
    }
}

/// One axis: the sample offsets (in cells) a mode reads and the weights per block offset in the cell.
struct Axis {
    cell: i32,
    first: i32,
    taps: usize,
    weights: Box<[[f32; 4]]>,
}

impl Axis {
    fn new(mode: UpscaleMode, cell: i32) -> Self {
        let (first, taps) = match mode {
            UpscaleMode::Nearest => (0, 1),
            UpscaleMode::Linear | UpscaleMode::Cosine => (0, 2),
            UpscaleMode::Cubic | UpscaleMode::BSpline => (-1, 4),
        };
        Self {
            cell,
            first,
            taps,
            weights: (0..cell)
                .map(|i| coefficients(mode, i as f32 / cell as f32))
                .collect(),
        }
    }

    /// The first cell any sample lies in and the number of lattice points for the blocks `min..=max`.
    const fn lattice(&self, min: i32, max: i32) -> (i32, usize) {
        let low = min.div_euclid(self.cell) + self.first;
        let high = max.div_euclid(self.cell) + self.first + self.taps as i32 - 1;
        (low, (high - low + 1) as usize)
    }

    /// `c1 * v1 + c2 * v2 + ..` in vanilla's order.
    #[expect(
        clippy::needless_range_loop,
        reason = "the indices also address other arrays"
    )]
    fn reduce(&self, offset: usize, value: impl Fn(usize) -> f32) -> f32 {
        let mut sum = value(0);
        if self.taps > 1 {
            let weights = &self.weights[offset];
            sum *= weights[0];
            for tap in 1..self.taps {
                sum += weights[tap] * value(tap);
            }
        }
        sum
    }

    /// Vanilla `Upscaler$Coefficients.modifyRange`, encapsulated over the offsets.
    fn range(&self, (min, max): (f32, f32)) -> (f32, f32) {
        if self.taps == 1 {
            return (min, max);
        }
        self.weights
            .iter()
            .fold((f32::INFINITY, f32::NEG_INFINITY), |acc, weights| {
                let (low, high) = weights[..self.taps].iter().fold((0.0, 0.0), |sum, &c| {
                    let (a, b) = (c * min, c * max);
                    (sum.0 + a.min(b), sum.1 + a.max(b))
                });
                (acc.0.min(low), acc.1.max(high))
            })
    }
}

pub struct Upscale {
    input_index: usize,
    axes: [Axis; 3],
    min_value: f32,
    max_value: f32,
}

impl Upscale {
    #[must_use]
    pub fn new(input_index: usize, data: &UpscaleData, min: f32, max: f32) -> Self {
        let axes = [0, 1, 2].map(|i| Axis::new(data.mode[i], data.cell_size[i]));
        let (mut min_value, mut max_value) = (min, max);
        for axis in &axes {
            (min_value, max_value) = axis.range((min_value, max_value));
        }
        Self {
            input_index,
            axes,
            min_value,
            max_value,
        }
    }
}

impl NoiseFunctionComponentRange for Upscale {
    fn min(&self) -> f32 {
        self.min_value
    }

    fn max(&self) -> f32 {
        self.max_value
    }
}

impl StaticChunkNoiseFunctionComponentImpl for Upscale {
    fn sample(
        &self,
        component_stack: &mut [ChunkNoiseFunctionComponent],
        pos: &Vector3<i32>,
    ) -> f32 {
        let mut value = [0.0];
        let volume = DensityVolume::with_block_step(1, 1, 1, pos.x, pos.y, pos.z);
        self.sample_volume(component_stack, &mut value, &volume);
        value[0]
    }

    fn sample_volume(
        &self,
        component_stack: &mut [ChunkNoiseFunctionComponent],
        buffer: &mut [f32],
        volume: &DensityVolume,
    ) {
        let [x, y, z] = &self.axes;
        let (low_x, count_x) = x.lattice(volume.min_block_x, volume.max_block_x());
        let (low_y, count_y) = y.lattice(volume.min_block_y, volume.max_block_y());
        let (low_z, count_z) = z.lattice(volume.min_block_z, volume.max_block_z());
        let lattice = DensityVolume::new(
            count_x,
            count_y,
            count_z,
            low_x * x.cell,
            low_y * y.cell,
            low_z * z.cell,
            x.cell,
            y.cell,
            z.cell,
        );
        let mut samples = DensityBuffer::acquire(&lattice);
        ChunkNoiseFunctionComponent::sample_volume_from_stack(
            &mut component_stack[..=self.input_index],
            &mut samples,
            &lattice,
        );
        // the lattice point of a block's first tap and the block's offset in its cell
        let locate = |axis: &Axis, block: i32, low: i32| {
            (
                (block.div_euclid(axis.cell) + axis.first - low) as usize,
                block.rem_euclid(axis.cell) as usize,
            )
        };
        for bz in 0..volume.size_z {
            let (z0, tz) = locate(z, volume.block_z(bz), low_z);
            for bx in 0..volume.size_x {
                let (x0, tx) = locate(x, volume.block_x(bx), low_x);
                for by in 0..volume.size_y {
                    let (y0, ty) = locate(y, volume.block_y(by), low_y);
                    // vanilla's order: along x, then z, then y
                    buffer[volume.index_unchecked(bx, by, bz)] = y.reduce(ty, |j| {
                        z.reduce(tz, |k| {
                            x.reduce(tx, |i| {
                                samples[lattice.index_unchecked(x0 + i, y0 + j, z0 + k)]
                            })
                        })
                    });
                }
            }
        }
    }
}

/// Vanilla `DomainWarpFunction`: the input at the block moved by the (truncated) offsets.
pub struct DomainWarp {
    input_index: usize,
    offset_indices: [usize; 3],
    min_value: f32,
    max_value: f32,
}

impl DomainWarp {
    #[must_use]
    pub const fn new(input_index: usize, offset_indices: [usize; 3], min: f32, max: f32) -> Self {
        Self {
            input_index,
            offset_indices,
            min_value: min,
            max_value: max,
        }
    }
}

impl NoiseFunctionComponentRange for DomainWarp {
    fn min(&self) -> f32 {
        self.min_value
    }

    fn max(&self) -> f32 {
        self.max_value
    }
}

impl StaticChunkNoiseFunctionComponentImpl for DomainWarp {
    fn sample(
        &self,
        component_stack: &mut [ChunkNoiseFunctionComponent],
        pos: &Vector3<i32>,
    ) -> f32 {
        let [x, y, z] = self.offset_indices.map(|index| {
            ChunkNoiseFunctionComponent::sample_from_stack(&mut component_stack[..=index], pos)
                as i32
        });
        let moved = Vector3::new(
            pos.x.saturating_add(x),
            pos.y.saturating_add(y),
            pos.z.saturating_add(z),
        );
        ChunkNoiseFunctionComponent::sample_from_stack(
            &mut component_stack[..=self.input_index],
            &moved,
        )
    }
}
