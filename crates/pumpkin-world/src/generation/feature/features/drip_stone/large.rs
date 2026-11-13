use pumpkin_data::{BlockDirection, BlockId, tag};
use pumpkin_util::{
    math::position::BlockPos,
    random::{RandomGenerator, RandomImpl},
};

use super::Column;
use crate::generation::proto_chunk::GenerationCache;

/// Vanilla `LargeDripstoneFeature` with the vanilla `large_dripstone` configuration:
/// floor_to_ceiling_search_range 30 (default), column_radius clamped(uniform[3,19], 3, 16),
/// height_scale uniform[0.4, 2.0), max_column_radius_to_cave_height_ratio 0.33,
/// stalactite_bluntness uniform[0.3, 0.9), stalagmite_bluntness uniform[0.4, 1.0),
/// wind_speed uniform[0.0, 0.3), min_radius_for_wind 4, min_bluntness_for_wind 0.6.
pub struct LargeDripstoneFeature;

const SEARCH_RANGE: i32 = 30;
const MIN_COLUMN_RADIUS: i32 = 3;
const MAX_COLUMN_RADIUS: i32 = 16;
const MAX_COLUMN_RADIUS_TO_CAVE_HEIGHT_RATIO: f32 = 0.33;
const MIN_RADIUS_FOR_WIND: i32 = 4;
const MIN_BLUNTNESS_FOR_WIND: f32 = 0.6;

fn random_between_f32(random: &mut RandomGenerator, min: f32, max: f32) -> f32 {
    random.next_f32() * (max - min) + min
}

fn random_between_inclusive(random: &mut RandomGenerator, min: i32, max: i32) -> i32 {
    random.next_bounded_i32(max - min + 1) + min
}

/// `LargeDripstoneFeature.WindOffsetter`.
struct WindOffsetter {
    origin_y: i32,
    /// (x, z) wind velocity per block of vertical distance, absent for "no wind".
    wind_speed: Option<(f64, f64)>,
    max_offset: i32,
}

impl WindOffsetter {
    const fn no_wind() -> Self {
        Self {
            origin_y: 0,
            wind_speed: None,
            max_offset: 0,
        }
    }

    fn new(origin_y: i32, random: &mut RandomGenerator, max_offset: i32) -> Self {
        let speed = random_between_f32(random, 0.0, 0.3);
        let angle = random_between_f32(random, 0.0, std::f32::consts::PI);
        let x = f64::from(pumpkin_util::math::cos(angle) * speed);
        let z = f64::from(pumpkin_util::math::sin(angle) * speed);
        Self {
            origin_y,
            wind_speed: Some((x, z)),
            max_offset,
        }
    }

    fn offset(&self, pos: BlockPos) -> BlockPos {
        let Some((wx, wz)) = self.wind_speed else {
            return pos;
        };
        let i = f64::from(self.origin_y - pos.0.y);
        let x = (wx * i).floor() as i32;
        let z = (wz * i).floor() as i32;
        let dx = x.clamp(-self.max_offset, self.max_offset);
        let dz = z.clamp(-self.max_offset, self.max_offset);
        pos.add(dx, 0, dz)
    }
}

/// `LargeDripstoneFeature.LargeDripstone`.
struct LargeDripstone {
    root: BlockPos,
    pointing_up: bool,
    radius: i32,
    bluntness: f64,
    scale: f64,
}

impl LargeDripstone {
    fn height_at_radius(&self, radius: f32) -> i32 {
        super::get_speleothem_height(
            f64::from(radius),
            f64::from(self.radius),
            self.scale,
            self.bluntness,
        ) as i32
    }

    fn height(&self) -> i32 {
        self.height_at_radius(0.0)
    }

    fn move_back_until_base_is_inside_stone_and_shrink_radius_if_necessary<T: GenerationCache>(
        &mut self,
        chunk: &T,
        wind: &WindOffsetter,
    ) -> bool {
        while self.radius > 1 {
            let mut pos = self.root;
            let max_steps = 10.min(self.height());
            for _ in 0..max_steps {
                if GenerationCache::get_block_state(chunk, &pos.0).to_block_id() == BlockId::LAVA {
                    return false;
                }
                if super::is_circle_mostly_embedded_in_stone(chunk, wind.offset(pos), self.radius) {
                    self.root = pos;
                    return true;
                }
                pos = pos.offset(if self.pointing_up {
                    BlockDirection::Down.to_offset()
                } else {
                    BlockDirection::Up.to_offset()
                });
            }
            self.radius /= 2;
        }
        false
    }

    fn place_blocks<T: GenerationCache>(
        &self,
        chunk: &mut T,
        random: &mut RandomGenerator,
        wind: &WindOffsetter,
    ) {
        for dx in -self.radius..=self.radius {
            for dz in -self.radius..=self.radius {
                let dist = ((dx * dx + dz * dz) as f32 as f64).sqrt() as f32;
                if dist > self.radius as f32 {
                    continue;
                }
                let mut height = self.height_at_radius(dist);
                if height <= 0 {
                    continue;
                }
                if f64::from(random.next_f32()) < 0.2 {
                    height = (height as f32 * random_between_f32(random, 0.8, 1.0)) as i32;
                }
                let mut pos = self.root.add(dx, 0, dz);
                let mut was_empty = false;
                let max_y = if self.pointing_up {
                    chunk.top_block_wg_height_exclusive(pos.0.x, pos.0.z)
                } else {
                    i32::MAX
                };
                for _ in 0..height {
                    if pos.0.y >= max_y {
                        break;
                    }
                    let offset_pos = wind.offset(pos);
                    if super::is_empty_or_water_or_lava(chunk, offset_pos) {
                        was_empty = true;
                        chunk.set_block_state(
                            &offset_pos.0,
                            pumpkin_data::Block::DRIPSTONE_BLOCK.default_state,
                        );
                    } else if was_empty
                        && GenerationCache::get_block_state(chunk, &offset_pos.0)
                            .to_block_id()
                            .has_tag(tag::Block::MINECRAFT_BASE_STONE_OVERWORLD)
                    {
                        break;
                    }
                    pos = pos.offset(if self.pointing_up {
                        BlockDirection::Up.to_offset()
                    } else {
                        BlockDirection::Down.to_offset()
                    });
                }
            }
        }
    }

    fn is_suitable_for_wind(&self) -> bool {
        self.radius >= MIN_RADIUS_FOR_WIND && self.bluntness >= f64::from(MIN_BLUNTNESS_FOR_WIND)
    }
}

impl LargeDripstoneFeature {
    #[allow(clippy::unused_self)]
    pub fn generate<T: GenerationCache>(
        &self,
        chunk: &mut T,
        random: &mut RandomGenerator,
        pos: BlockPos,
    ) -> bool {
        if !super::is_empty_or_water(chunk, pos) {
            return false;
        }
        // The column scan treats lava like the base block: `isBaseOrLava` is the edge test.
        let Some(column) = Self::scan(chunk, pos) else {
            return false;
        };
        let (Some(floor), Some(ceiling)) = (column.floor, column.ceiling) else {
            return false;
        };
        let cave_height = ceiling - floor - 1;
        if cave_height < 4 {
            return false;
        }
        let i = (cave_height as f32 * MAX_COLUMN_RADIUS_TO_CAVE_HEIGHT_RATIO) as i32;
        let j = i.max(MIN_COLUMN_RADIUS).min(MAX_COLUMN_RADIUS);
        let k = random_between_inclusive(random, MIN_COLUMN_RADIUS, j);

        // ClampedInt(uniform[3,19], 3, 16) is the vanilla `column_radius`; it is only consulted
        // through its bounds above (the radius itself is drawn uniformly in [min, clamped]).
        let stalactite = Self::make_dripstone(
            pos.0.x,
            ceiling - 1,
            pos.0.z,
            false,
            random,
            k,
            (0.3, 0.9),
        );
        let stalagmite = Self::make_dripstone(
            pos.0.x,
            floor + 1,
            pos.0.z,
            true,
            random,
            k,
            (0.4, 1.0),
        );
        let (mut stalactite, mut stalagmite) = (stalactite, stalagmite);
        let wind = if stalactite.is_suitable_for_wind() && stalagmite.is_suitable_for_wind() {
            WindOffsetter::new(pos.0.y, random, 16 - k)
        } else {
            WindOffsetter::no_wind()
        };
        let bl = stalactite
            .move_back_until_base_is_inside_stone_and_shrink_radius_if_necessary(chunk, &wind);
        let bl2 = stalagmite
            .move_back_until_base_is_inside_stone_and_shrink_radius_if_necessary(chunk, &wind);
        if bl {
            stalactite.place_blocks(chunk, random, &wind);
        }
        if bl2 {
            stalagmite.place_blocks(chunk, random, &wind);
        }
        true
    }

    fn make_dripstone(
        x: i32,
        y: i32,
        z: i32,
        pointing_up: bool,
        random: &mut RandomGenerator,
        radius: i32,
        bluntness_range: (f32, f32),
    ) -> LargeDripstone {
        // Argument evaluation order in vanilla: bluntness sample first, then height scale.
        let bluntness = random_between_f32(random, bluntness_range.0, bluntness_range.1);
        let scale = random_between_f32(random, 0.4, 2.0);
        LargeDripstone {
            root: BlockPos::new(x, y, z),
            pointing_up,
            radius,
            bluntness: f64::from(bluntness),
            scale: f64::from(scale),
        }
    }

    /// `Column.scan(level, pos, 30, isEmptyOrWater, isBaseOrLava)`.
    fn scan<T: GenerationCache>(chunk: &T, pos: BlockPos) -> Option<Column> {
        if !super::is_empty_or_water(chunk, pos) {
            return None;
        }
        let up = Self::scan_direction(chunk, pos, 1);
        let down = Self::scan_direction(chunk, pos, -1);
        Some(Column {
            floor: down,
            ceiling: up,
        })
    }

    fn scan_direction<T: GenerationCache>(chunk: &T, pos: BlockPos, dy: i32) -> Option<i32> {
        let mut y = pos.0.y;
        let mut i = 1;
        while i < SEARCH_RANGE && super::is_empty_or_water(chunk, BlockPos::new(pos.0.x, y, pos.0.z))
        {
            y += dy;
            i += 1;
        }
        let id = GenerationCache::get_block_state(chunk, &BlockPos::new(pos.0.x, y, pos.0.z).0)
            .to_block_id();
        if super::is_base(id, super::SpeleothemBlocks::DRIPSTONE) || id == BlockId::LAVA {
            Some(y)
        } else {
            None
        }
    }
}
