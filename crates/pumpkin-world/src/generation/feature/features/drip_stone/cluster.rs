use pumpkin_data::{BlockDirection, BlockId, tag};
use pumpkin_util::{
    math::position::BlockPos,
    random::{RandomGenerator, RandomImpl},
};

use super::Column;
use crate::generation::proto_chunk::GenerationCache;

/// Vanilla `SpeleothemClusterFeature`. Blocks, the height range and the wetness provider come
/// from the configured feature (dripstone and sulfur spike clusters differ in exactly those);
/// the remaining values are identical in both vanilla configurations and kept as constants:
/// floor_to_ceiling_search_range 12, radius uniform[2,8],
/// max_stalagmite_stalactite_height_diff 1, height_deviation 3, layer thickness uniform[2,4],
/// density uniform[0.3,0.7), chance_of_speleothem_at_max_distance_from_center 0.1,
/// max distance from edge 3, from center 8. The code generator asserts those.
pub struct DripstoneClusterFeature {
    pub blocks: super::SpeleothemBlocks,
    /// `height`: uniform int, inclusive.
    pub height_min: i32,
    pub height_max: i32,
    pub wetness: Wetness,
}

/// The `wetness` float provider.
#[derive(Clone, Copy)]
pub enum Wetness {
    /// `ConstantFloat`: no RNG draw.
    Constant(f32),
    /// `ClampedNormalFloat`: one gaussian draw.
    ClampedNormal {
        mean: f32,
        deviation: f32,
        min: f32,
        max: f32,
    },
}

const SEARCH_RANGE: i32 = 12;
const MAX_HEIGHT_DIFF: i32 = 1;
const HEIGHT_DEVIATION: i32 = 3;
const CHANCE_AT_MAX_DISTANCE: f32 = 0.1;
const MAX_DISTANCE_FROM_EDGE: i32 = 3;
const MAX_DISTANCE_FROM_CENTER: i32 = 8;

/// `Mth.randomBetweenInclusive`.
fn random_between_inclusive(random: &mut RandomGenerator, min: i32, max: i32) -> i32 {
    random.next_bounded_i32(max - min + 1) + min
}

/// `Mth.randomBetween(random, min, max)` (float).
fn random_between_f32(random: &mut RandomGenerator, min: f32, max: f32) -> f32 {
    random.next_f32() * (max - min) + min
}

/// `Mth.clamp(float, min, max)`.
fn clamp_f32(v: f32, min: f32, max: f32) -> f32 {
    if v < min { min } else { v.min(max) }
}

/// `Mth.clampedMap(float...)`.
fn clamped_map_f32(v: f32, in_min: f32, in_max: f32, out_min: f32, out_max: f32) -> f32 {
    let t = (v - in_min) / (in_max - in_min);
    if t < 0.0 {
        out_min
    } else if t > 1.0 {
        out_max
    } else {
        out_min + t * (out_max - out_min)
    }
}

/// `Mth.clampedMap(double...)`.
fn clamped_map_f64(v: f64, in_min: f64, in_max: f64, out_min: f64, out_max: f64) -> f64 {
    let t = (v - in_min) / (in_max - in_min);
    if t < 0.0 {
        out_min
    } else if t > 1.0 {
        out_max
    } else {
        out_min + t * (out_max - out_min)
    }
}

impl DripstoneClusterFeature {
    pub fn generate<T: GenerationCache>(
        &self,
        chunk: &mut T,
        random: &mut RandomGenerator,
        pos: BlockPos,
    ) -> bool {
        if !super::is_empty_or_water(chunk, pos) {
            return false;
        }
        let height = random_between_inclusive(random, self.height_min, self.height_max);
        let wetness = match self.wetness {
            Wetness::Constant(value) => value,
            Wetness::ClampedNormal {
                mean,
                deviation,
                min,
                max,
            } => clamp_f32(
                mean + (random.next_gaussian() as f32) * deviation,
                min,
                max,
            ),
        };
        // density: UniformFloat[0.3, 0.7)
        let density = random_between_f32(random, 0.3, 0.7);
        let radius_x = random_between_inclusive(random, 2, 8);
        let radius_z = random_between_inclusive(random, 2, 8);

        for dx in -radius_x..=radius_x {
            for dz in -radius_z..=radius_z {
                let chance = Self::get_chance_of_speleothem(radius_x, radius_z, dx, dz);
                let column_pos = pos.add(dx, 0, dz);
                self.place_column(
                    chunk, random, column_pos, dx, dz, wetness, chance, height, density,
                );
            }
        }
        true
    }

    fn get_chance_of_speleothem(radius_x: i32, radius_z: i32, dx: i32, dz: i32) -> f64 {
        let i = radius_x - dx.abs();
        let j = radius_z - dz.abs();
        let k = i.min(j);
        f64::from(clamped_map_f32(
            k as f32,
            0.0,
            MAX_DISTANCE_FROM_EDGE as f32,
            CHANCE_AT_MAX_DISTANCE,
            1.0,
        ))
    }

    fn get_speleothem_height(
        random: &mut RandomGenerator,
        dx: i32,
        dz: i32,
        density: f32,
        height: i32,
    ) -> i32 {
        if random.next_f32() > density {
            return 0;
        }
        let i = dx.abs() + dz.abs();
        let mean = clamped_map_f64(
            f64::from(i),
            0.0,
            f64::from(MAX_DISTANCE_FROM_CENTER),
            f64::from(height) / 2.0,
            0.0,
        ) as f32;
        // ClampedNormalFloat.sample(random, mean, deviation, 0, height)
        let sample = mean + (random.next_gaussian() as f32) * (HEIGHT_DEVIATION as f32);
        clamp_f32(sample, 0.0, height as f32) as i32
    }

    fn is_lava<T: GenerationCache>(chunk: &T, pos: BlockPos) -> bool {
        GenerationCache::get_block_state(chunk, &pos.0).to_block_id() == BlockId::LAVA
    }

    fn can_be_adjacent_to_water<T: GenerationCache>(chunk: &T, pos: BlockPos) -> bool {
        let state = GenerationCache::get_block_state(chunk, &pos.0);
        state
            .to_block_id()
            .has_tag(tag::Block::MINECRAFT_BASE_STONE_OVERWORLD)
            || super::is_water_fluid(state)
    }

    fn can_place_pool<T: GenerationCache>(&self, chunk: &T, pos: BlockPos) -> bool {
        let state = GenerationCache::get_block_state(chunk, &pos.0).to_block_id();
        if state == BlockId::WATER
            || state == self.blocks.base.id
            || state == self.blocks.pointed.id
        {
            return false;
        }
        if super::is_water_at(chunk, pos.up()) {
            return false;
        }
        for dir in BlockDirection::horizontal_worldgen() {
            if !Self::can_be_adjacent_to_water(chunk, pos.offset(dir.to_offset())) {
                return false;
            }
        }
        Self::can_be_adjacent_to_water(chunk, pos.down())
    }

    fn replace_blocks_with_base_blocks<T: GenerationCache>(
        &self,
        chunk: &mut T,
        pos: BlockPos,
        thickness: i32,
        dir: BlockDirection,
    ) {
        let mut cur = pos;
        for _ in 0..thickness {
            if !super::place_base_block_if_possible(chunk, cur, self.blocks) {
                return;
            }
            cur = cur.offset(dir.to_offset());
        }
    }

    #[allow(clippy::too_many_arguments)]
    #[allow(clippy::too_many_lines)]
    fn place_column<T: GenerationCache>(
        &self,
        chunk: &mut T,
        random: &mut RandomGenerator,
        pos: BlockPos,
        dx: i32,
        dz: i32,
        wetness: f32,
        chance: f64,
        height: i32,
        density: f32,
    ) {
        let Some(column) = Column::scan(chunk, pos, SEARCH_RANGE) else {
            return;
        };
        let ceiling = column.ceiling;
        let floor = column.floor;
        if ceiling.is_none() && floor.is_none() {
            return;
        }

        let make_pool = random.next_f32() < wetness;
        let mut column2 = Column { floor, ceiling };
        if make_pool
            && let Some(f) = floor
            && self.can_place_pool(chunk, BlockPos::new(pos.0.x, f, pos.0.z))
        {
            column2 = Column {
                floor: Some(f - 1),
                ceiling,
            };
            chunk.set_block_state(
                &BlockPos::new(pos.0.x, f, pos.0.z).0,
                pumpkin_data::Block::WATER.default_state,
            );
        }
        let floor2 = column2.floor;

        let place_stalactite = random.next_f64() < chance;
        let stalactite_len = if let Some(c) = ceiling
            && place_stalactite
            && !Self::is_lava(chunk, BlockPos::new(pos.0.x, c, pos.0.z))
        {
            let thickness = random_between_inclusive(random, 2, 4);
            self.replace_blocks_with_base_blocks(
                chunk,
                BlockPos::new(pos.0.x, c, pos.0.z),
                thickness,
                BlockDirection::Up,
            );
            let max_h = match floor2 {
                Some(f) => height.min(c - f),
                None => height,
            };
            Self::get_speleothem_height(random, dx, dz, density, max_h)
        } else {
            0
        };

        let place_stalagmite = random.next_f64() < chance;
        let stalagmite_len = if let Some(f) = floor2
            && place_stalagmite
            && !Self::is_lava(chunk, BlockPos::new(pos.0.x, f, pos.0.z))
        {
            let thickness = random_between_inclusive(random, 2, 4);
            self.replace_blocks_with_base_blocks(
                chunk,
                BlockPos::new(pos.0.x, f, pos.0.z),
                thickness,
                BlockDirection::Down,
            );
            if ceiling.is_some() {
                0.max(
                    stalactite_len
                        + random_between_inclusive(random, -MAX_HEIGHT_DIFF, MAX_HEIGHT_DIFF),
                )
            } else {
                Self::get_speleothem_height(random, dx, dz, density, height)
            }
        } else {
            0
        };

        let (u, v) = if let (Some(c), Some(f)) = (ceiling, floor2)
            && c - stalactite_len <= f + stalagmite_len
        {
            let q = (c - stalactite_len).max(f + 1);
            let r = (f + stalagmite_len).min(c - 1);
            let s = random_between_inclusive(random, q, r + 1);
            let t = s - 1;
            (c - s, t - f)
        } else {
            (stalactite_len, stalagmite_len)
        };

        let merge = random.next_bool()
            && u > 0
            && v > 0
            && column2.height().is_some_and(|h| u + v == h);

        if let Some(c) = ceiling {
            super::grow_speleothem(
                chunk,
                BlockPos::new(pos.0.x, c - 1, pos.0.z),
                BlockDirection::Down,
                u,
                merge,
                self.blocks,
            );
        }
        if let Some(f) = floor2 {
            super::grow_speleothem(
                chunk,
                BlockPos::new(pos.0.x, f + 1, pos.0.z),
                BlockDirection::Up,
                v,
                merge,
                self.blocks,
            );
        }
    }
}
