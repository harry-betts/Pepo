pub mod blending_data;

use crate::biome::BiomeSupplier;
use crate::generation::biome_coords;
use crate::generation::noise::perlin::DoublePerlinNoiseSampler;
use crate::generation::noise::router::multi_noise_sampler::MultiNoiseSampler;
use blending_data::{Direction8, NO_VALUE, OldChunkBlendData};
use pumpkin_data::chunk::Biome;
use pumpkin_data::noise_parameter::DoublePerlinNoiseParameters;
use pumpkin_util::math::vector3::Vector3;
use pumpkin_util::random::xoroshiro128::Xoroshiro;
use rustc_hash::FxHashMap;

pub struct BlendingOutput {
    pub alpha: f64,
    pub blending_offset: f64,
}

/// Vanilla `Blender`: blends terrain height / density / biomes of newly generated chunks towards nearby old chunks
/// (chunks that carry `blending_data`).
///
/// Built once per generated chunk from the old chunks within
/// [`HEIGHT_BLENDING_RANGE_CHUNKS`].
pub struct Blender {
    height_and_biome_blending_data: FxHashMap<u64, OldChunkBlendData>,
    density_blending_data: FxHashMap<u64, OldChunkBlendData>,
}

pub const HEIGHT_BLENDING_RANGE_CELLS: i32 = (7 << 2) - 1; // QuartPos.fromSection(7) - 1
pub const HEIGHT_BLENDING_RANGE_CHUNKS: i32 = (HEIGHT_BLENDING_RANGE_CELLS + 3) >> 2; // QuartPos.toSection(...)
const DENSITY_BLENDING_RANGE_CELLS: i32 = 2;
pub const DENSITY_BLENDING_RANGE_CHUNKS: i32 = 5 >> 2; // QuartPos.toSection(5)

const fn pack_chunk(chunk_x: i32, chunk_z: i32) -> u64 {
    (chunk_x as u32 as u64) | ((chunk_z as u32 as u64) << 32)
}

/// The `Blender.SHIFT_NOISE` (`NoiseData.DEFAULT_SHIFT` created from `XoroshiroRandomSource(42)`).
#[must_use]
pub fn new_shift_noise() -> DoublePerlinNoiseSampler {
    let mut random = Xoroshiro::from_seed(42);
    DoublePerlinNoiseSampler::from_params(&mut random, &DoublePerlinNoiseParameters::OFFSET, false)
}

impl Blender {
    #[must_use]
    pub fn empty() -> Self {
        Self {
            height_and_biome_blending_data: FxHashMap::default(),
            density_blending_data: FxHashMap::default(),
        }
    }

    /// `Blender.of(WorldGenRegion)` once the old chunks (and their active column masks) are known.
    /// `old_chunks` holds every old chunk within the height blending range of `(center_x, center_z)`.
    #[must_use]
    pub fn from_old_chunks(
        center_x: i32,
        center_z: i32,
        old_chunks: impl IntoIterator<Item = (i32, i32, OldChunkBlendData)>,
    ) -> Self {
        let mut height_and_biome_data = FxHashMap::default();
        let mut density_data = FxHashMap::default();
        let max_dist_sq = (HEIGHT_BLENDING_RANGE_CHUNKS + 1) * (HEIGHT_BLENDING_RANGE_CHUNKS + 1);

        for (chunk_x, chunk_z, data) in old_chunks {
            let dx = chunk_x - center_x;
            let dz = chunk_z - center_z;
            if dx.abs() > HEIGHT_BLENDING_RANGE_CHUNKS
                || dz.abs() > HEIGHT_BLENDING_RANGE_CHUNKS
                || dx * dx + dz * dz > max_dist_sq
            {
                continue;
            }
            let packed = pack_chunk(chunk_x, chunk_z);
            if dx.abs() <= DENSITY_BLENDING_RANGE_CHUNKS
                && dz.abs() <= DENSITY_BLENDING_RANGE_CHUNKS
            {
                density_data.insert(packed, data.clone());
            }
            height_and_biome_data.insert(packed, data);
        }

        if height_and_biome_data.is_empty() && density_data.is_empty() {
            Self::empty()
        } else {
            Self {
                height_and_biome_blending_data: height_and_biome_data,
                density_blending_data: density_data,
            }
        }
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.height_and_biome_blending_data.is_empty() && self.density_blending_data.is_empty()
    }

    /// `Blender.blendOffsetAndFactor(blockX, blockZ)`
    #[must_use]
    pub fn blend_offset_and_factor(&self, block_x: i32, block_z: i32) -> BlendingOutput {
        if self.is_empty() {
            return BlendingOutput {
                alpha: 1.0,
                blending_offset: 0.0,
            };
        }
        let cell_x = biome_coords::from_block(block_x);
        let cell_z = biome_coords::from_block(block_z);
        let fixed_height =
            self.get_blending_data_value(cell_x, 0, cell_z, |data, x, _, z| data.get_height(x, z));

        if fixed_height != NO_VALUE {
            return BlendingOutput {
                alpha: 0.0,
                blending_offset: f64::from(Self::height_to_offset(f64::from(fixed_height)) as f32),
            };
        }

        let mut total_weight = 0.0;
        let mut weighted_heights = 0.0;
        let mut closest_distance = f64::INFINITY;

        for (&packed_pos, blending_data) in &self.height_and_biome_blending_data {
            let chunk_x = (packed_pos & 0xFFFF_FFFF) as u32 as i32;
            let chunk_z = (packed_pos >> 32) as u32 as i32;

            blending_data.iterate_heights(
                biome_coords::from_chunk(chunk_x),
                biome_coords::from_chunk(chunk_z),
                |test_cell_x, test_cell_z, height| {
                    // `Mth.length(float, float)`: float square sum, double sqrt, rounded to float.
                    let dx = (cell_x - test_cell_x) as f32;
                    let dz = (cell_z - test_cell_z) as f32;
                    let distance = f64::from(f64::from(dx * dx + dz * dz).sqrt() as f32);
                    if distance > f64::from(HEIGHT_BLENDING_RANGE_CELLS) {
                        return;
                    }
                    if distance < closest_distance {
                        closest_distance = distance;
                    }
                    let weight = 1.0 / (distance * distance * distance * distance);
                    weighted_heights += f64::from(height) * weight;
                    total_weight += weight;
                },
            );
        }

        if closest_distance == f64::INFINITY {
            BlendingOutput {
                alpha: 1.0,
                blending_offset: 0.0,
            }
        } else {
            let average_height = weighted_heights / total_weight;
            let mut alpha =
                (closest_distance / f64::from(HEIGHT_BLENDING_RANGE_CELLS + 1)).clamp(0.0, 1.0);
            alpha = 3.0 * alpha * alpha - 2.0 * alpha * alpha * alpha;
            BlendingOutput {
                alpha: f64::from(alpha as f32),
                blending_offset: f64::from(Self::height_to_offset(average_height) as f32),
            }
        }
    }

    fn height_to_offset(height: f64) -> f64 {
        let target_y = height + 0.5;
        let target_y_mod = target_y.rem_euclid(8.0);
        (32.0 * (target_y - 128.0) - 3.0 * (target_y - 120.0) * target_y_mod
            + 3.0 * target_y_mod * target_y_mod)
            / (128.0 * (32.0 - 3.0 * target_y_mod))
    }

    /// `Blender.blendDensity(blockX, blockY, blockZ, density)`
    #[must_use]
    pub fn blend_density(&self, block_x: i32, block_y: i32, block_z: i32, noise_value: f32) -> f32 {
        if self.is_empty() {
            return noise_value;
        }
        let cell_x = biome_coords::from_block(block_x);
        let cell_y = block_y / 8;
        let cell_z = biome_coords::from_block(block_z);

        let fixed_density =
            self.get_blending_data_value(cell_x, cell_y, cell_z, |data, x, y, z| {
                data.get_density(x, y, z)
            });

        if fixed_density != NO_VALUE {
            return fixed_density;
        }

        let mut total_weight = 0.0;
        let mut weighted_densities = 0.0;
        let mut closest_distance = f64::INFINITY;

        for (&packed_pos, blending_data) in &self.density_blending_data {
            let chunk_x = (packed_pos & 0xFFFF_FFFF) as u32 as i32;
            let chunk_z = (packed_pos >> 32) as u32 as i32;

            blending_data.iterate_densities(
                biome_coords::from_chunk(chunk_x),
                biome_coords::from_chunk(chunk_z),
                cell_y - 1,
                cell_y + 1,
                |test_cell_x, test_cell_y, test_cell_z, density| {
                    let dx = (cell_x - test_cell_x) as f32;
                    let dy = ((cell_y - test_cell_y) * 2) as f32;
                    let dz = (cell_z - test_cell_z) as f32;
                    let distance = f64::from((dx * dx + dy * dy + dz * dz).sqrt());
                    if distance > f64::from(DENSITY_BLENDING_RANGE_CELLS) {
                        return;
                    }
                    if distance < closest_distance {
                        closest_distance = distance;
                    }
                    let weight = 1.0 / (distance * distance * distance * distance);
                    weighted_densities += f64::from(density) * weight;
                    total_weight += weight;
                },
            );
        }

        if closest_distance == f64::INFINITY {
            noise_value
        } else {
            let average_density = weighted_densities / total_weight;
            let alpha = (closest_distance / 3.0).clamp(0.0, 1.0);
            // Mth.lerp(alpha, averageDensity, noiseValue)
            (average_density + alpha * (f64::from(noise_value) - average_density)) as f32
        }
    }

    /// `Blender.getCarvingFilter()` (`createAroundOldChunksCarvingMaskFilter`): `None` when neither the chunk
    /// itself (`own_area` = block min Y and block height of its own old-generation area) nor one of its eight
    /// neighbours is an old chunk.
    #[must_use]
    pub fn carving_filter(
        &self,
        center_x: i32,
        center_z: i32,
        own_area: Option<(i32, i32)>,
    ) -> Option<CarvingFilter> {
        let mut cubes = Vec::new();
        let mut push = |offset_x: i32, offset_z: i32, min_y: i32, height: i32| {
            let half_height = f64::from(height) / 2.0;
            cubes.push(CarvingCube {
                offset_x: f64::from(offset_x),
                offset_z: f64::from(offset_z),
                center_y: f64::from(min_y) + half_height,
                half_height,
            });
        };
        if let Some((min_y, height)) = own_area {
            push(0, 0, min_y, height);
        }
        for direction in Direction8::ALL {
            let key = pack_chunk(center_x + direction.step_x(), center_z + direction.step_z());
            if let Some(data) = self.height_and_biome_blending_data.get(&key) {
                let (min_y, height) = data.area();
                push(
                    direction.step_x() * 16,
                    direction.step_z() * 16,
                    min_y,
                    height,
                );
            }
        }
        if cubes.is_empty() {
            None
        } else {
            Some(CarvingFilter {
                cubes,
                shift_noise: new_shift_noise(),
            })
        }
    }

    fn get_blending_data_value<F>(&self, cell_x: i32, cell_y: i32, cell_z: i32, getter: F) -> f32
    where
        F: Fn(&OldChunkBlendData, i32, i32, i32) -> f32,
    {
        let chunk_x = biome_coords::to_chunk(cell_x);
        let chunk_z = biome_coords::to_chunk(cell_z);
        let min_x = cell_x.trailing_zeros() >= 2;
        let min_z = cell_z.trailing_zeros() >= 2;

        let mut value = self.get_data_value(&getter, chunk_x, chunk_z, cell_x, cell_y, cell_z);
        if value == NO_VALUE {
            if min_x && min_z {
                value =
                    self.get_data_value(&getter, chunk_x - 1, chunk_z - 1, cell_x, cell_y, cell_z);
            }

            if value == NO_VALUE {
                if min_x {
                    value =
                        self.get_data_value(&getter, chunk_x - 1, chunk_z, cell_x, cell_y, cell_z);
                }

                if value == NO_VALUE && min_z {
                    value =
                        self.get_data_value(&getter, chunk_x, chunk_z - 1, cell_x, cell_y, cell_z);
                }
            }
        }

        value
    }

    fn get_data_value<F>(
        &self,
        getter: &F,
        chunk_x: i32,
        chunk_z: i32,
        cell_x: i32,
        cell_y: i32,
        cell_z: i32,
    ) -> f32
    where
        F: Fn(&OldChunkBlendData, i32, i32, i32) -> f32,
    {
        self.height_and_biome_blending_data
            .get(&pack_chunk(chunk_x, chunk_z))
            .map_or(NO_VALUE, |data| {
                getter(
                    data,
                    cell_x - biome_coords::from_chunk(chunk_x),
                    cell_y,
                    cell_z - biome_coords::from_chunk(chunk_z),
                )
            })
    }

    /// `Blender.blendBiome(quartX, quartY, quartZ)`: the blended-in old biome or `None` to keep the generated one.
    #[must_use]
    pub fn blend_biome(
        &self,
        quart_x: i32,
        quart_y: i32,
        quart_z: i32,
        shift_noise: &DoublePerlinNoiseSampler,
    ) -> Option<&'static Biome> {
        if self.height_and_biome_blending_data.is_empty() {
            return None;
        }
        let mut closest_distance = f32::INFINITY;
        let mut closest_biome = None;

        for (&packed_pos, blending_data) in &self.height_and_biome_blending_data {
            let chunk_x = (packed_pos & 0xFFFF_FFFF) as u32 as i32;
            let chunk_z = (packed_pos >> 32) as u32 as i32;

            blending_data.iterate_biomes(
                biome_coords::from_chunk(chunk_x),
                quart_y,
                biome_coords::from_chunk(chunk_z),
                |test_cell_x, test_cell_z, biome| {
                    let dx = (quart_x - test_cell_x) as f32;
                    let dz = (quart_z - test_cell_z) as f32;
                    let distance = f64::from(dx * dx + dz * dz).sqrt() as f32;
                    if distance > HEIGHT_BLENDING_RANGE_CELLS as f32 {
                        return;
                    }
                    if distance < closest_distance {
                        closest_biome = Some(biome);
                        closest_distance = distance;
                    }
                },
            );
        }

        if closest_distance == f32::INFINITY {
            return None;
        }
        let shift = shift_noise.sample(f64::from(quart_x), 0.0, f64::from(quart_z)) * 12.0;
        let alpha =
            ((closest_distance + shift) / (HEIGHT_BLENDING_RANGE_CELLS + 1) as f32).clamp(0.0, 1.0);
        if alpha > 0.5 { None } else { closest_biome }
    }
}

/// One old-generation area (a chunk-sized column of the blending data's height) relative to the carved chunk.
struct CarvingCube {
    offset_x: f64,
    offset_z: f64,
    center_y: f64,
    half_height: f64,
}

/// `Blender.createAroundOldChunksCarvingMaskFilter`: vanilla only applies carver output within a jittered distance
/// of 4 blocks of an old chunk (the chunk's own area counts as distance 0).
///
/// Coordinates are chunk local x/z and
/// absolute y.
pub struct CarvingFilter {
    cubes: Vec<CarvingCube>,
    shift_noise: DoublePerlinNoiseSampler,
}

impl CarvingFilter {
    /// `Filter.test(x, y, z)` with `x`/`z` in `0..16`.
    #[must_use]
    pub fn test(&self, x: i32, y: i32, z: i32) -> bool {
        let (xd, yd, zd) = (f64::from(x), f64::from(y), f64::from(z));
        let jitter = |a: f64, b: f64, c: f64| f64::from(self.shift_noise.sample(a, b, c) * 4.0);
        let sx = xd + 0.5 + jitter(xd, yd, zd);
        let sy = yd + 0.5 + jitter(yd, zd, xd);
        let sz = zd + 0.5 + jitter(zd, xd, yd);
        let mut distance = f64::INFINITY;
        for cube in &self.cubes {
            let dx = ((sx - 8.0 - cube.offset_x).abs() - 8.0).max(0.0);
            let dy = ((sy - cube.center_y).abs() - cube.half_height).max(0.0);
            let dz = ((sz - 8.0 - cube.offset_z).abs() - 8.0).max(0.0);
            let d = (dx * dx + dy * dy + dz * dz).sqrt();
            if d < distance {
                distance = d;
            }
        }
        distance < 4.0
    }
}

pub struct BlenderBiomeSupplier<'a> {
    base: &'a dyn BiomeSupplier,
    blender: &'a Blender,
    shift_noise: DoublePerlinNoiseSampler,
}

impl BiomeSupplier for BlenderBiomeSupplier<'_> {
    fn biome(&self, x: i32, y: i32, z: i32, sampler: &mut MultiNoiseSampler<'_>) -> &'static Biome {
        self.blender
            .blend_biome(x, y, z, &self.shift_noise)
            .unwrap_or_else(|| self.base.biome(x, y, z, sampler))
    }
}

pub trait BlenderImpl {
    fn blend_offset_and_factor(&self, block_x: i32, block_z: i32) -> BlendingOutput;

    fn blend_density(&self, pos: &Vector3<i32>, density: f32) -> f32;

    fn get_biome_supplier<'a>(
        &'a self,
        supplier: &'a dyn BiomeSupplier,
    ) -> BlenderBiomeSupplier<'a>;
}

impl BlenderImpl for Blender {
    fn blend_offset_and_factor(&self, block_x: i32, block_z: i32) -> BlendingOutput {
        self.blend_offset_and_factor(block_x, block_z)
    }

    fn blend_density(&self, pos: &Vector3<i32>, density: f32) -> f32 {
        self.blend_density(pos.x, pos.y, pos.z, density)
    }

    fn get_biome_supplier<'a>(
        &'a self,
        supplier: &'a dyn BiomeSupplier,
    ) -> BlenderBiomeSupplier<'a> {
        let mut random = Xoroshiro::from_seed(42);
        let shift_noise = DoublePerlinNoiseSampler::from_params(
            &mut random,
            &DoublePerlinNoiseParameters::OFFSET,
            false,
        );
        BlenderBiomeSupplier {
            base: supplier,
            blender: self,
            shift_noise,
        }
    }
}
