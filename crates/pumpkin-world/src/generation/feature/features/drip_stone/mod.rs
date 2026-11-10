//! Dripstone (speleothem) features, ported from vanilla's `SpeleothemUtils`,
//! `SpeleothemFeature` (the small pointed dripstone), `SpeleothemClusterFeature` and
//! `LargeDripstoneFeature`.
//!
//! The datapack configuration of these features only differs between vanilla's own dripstone
//! uses by constants, so the cluster / large variants use the vanilla dripstone configuration
//! directly (see docs/parity/DEVIATIONS.md).
use crate::generation::proto_chunk::GenerationCache;
use pumpkin_data::block_properties::{
    PointedDripstoneLikeProperties, SpeleothemThickness, VerticalDirection,
};
use pumpkin_data::tag;
use pumpkin_data::{Block, BlockDirection, BlockId, BlockState, BlockStateId};
use pumpkin_util::math::position::BlockPos;

pub mod cluster;
pub mod large;
pub mod small;

/// `SpeleothemUtils.isBase` for the dripstone configuration (base block `dripstone_block`,
/// replaceable `#dripstone_replaceable_blocks`).
pub(super) fn is_base(id: BlockId) -> bool {
    id == BlockId::DRIPSTONE_BLOCK || id.has_tag(tag::Block::MINECRAFT_DRIPSTONE_REPLACEABLE_BLOCKS)
}

pub(super) fn is_base_at<T: GenerationCache>(chunk: &T, pos: BlockPos) -> bool {
    is_base(GenerationCache::get_block_state(chunk, &pos.0).to_block_id())
}

/// `SpeleothemUtils.isEmptyOrWater(BlockState)`.
pub(super) fn is_empty_or_water_state(state: BlockStateId) -> bool {
    state.to_state().is_air() || state.to_block_id() == BlockId::WATER
}

pub(super) fn is_empty_or_water<T: GenerationCache>(chunk: &T, pos: BlockPos) -> bool {
    is_empty_or_water_state(GenerationCache::get_block_state(chunk, &pos.0))
}

pub(super) fn is_neither_empty_nor_water(state: BlockStateId) -> bool {
    !is_empty_or_water_state(state)
}

pub(super) fn is_empty_or_water_or_lava<T: GenerationCache>(chunk: &T, pos: BlockPos) -> bool {
    let state = GenerationCache::get_block_state(chunk, &pos.0);
    is_empty_or_water_state(state) || state.to_block_id() == BlockId::LAVA
}

/// `FluidState.is(FluidTags.WATER)` for a block state.
pub(super) fn is_water_fluid(state: BlockStateId) -> bool {
    matches!(
        state.to_block_id(),
        BlockId::WATER
            | BlockId::BUBBLE_COLUMN
            | BlockId::KELP
            | BlockId::KELP_PLANT
            | BlockId::SEAGRASS
            | BlockId::TALL_SEAGRASS
    ) || state.is_waterlogged()
}

pub(super) fn is_water_at<T: GenerationCache>(chunk: &T, pos: BlockPos) -> bool {
    is_water_fluid(GenerationCache::get_block_state(chunk, &pos.0))
}

/// `SpeleothemUtils.placeBaseBlockIfPossible`.
pub(super) fn place_base_block_if_possible<T: GenerationCache>(chunk: &mut T, pos: BlockPos) -> bool {
    if GenerationCache::get_block_state(chunk, &pos.0)
        .to_block_id()
        .has_tag(tag::Block::MINECRAFT_DRIPSTONE_REPLACEABLE_BLOCKS)
    {
        chunk.set_block_state(&pos.0, Block::DRIPSTONE_BLOCK.default_state);
        return true;
    }
    false
}

/// `SpeleothemUtils.getSpeleothemHeight(radius, scale, bluntness, minRadius)`.
///
/// Uses `pow`/`ln` (HotSpot intrinsics in vanilla, see KNOWN_ISSUES #1).
///
/// `radius` is the distance from the column axis, `column_radius` the radius at the base,
/// `scale` the height scale and `min_radius` the clamp (vanilla passes the bluntness there).
pub(super) fn get_speleothem_height(
    mut radius: f64,
    column_radius: f64,
    scale: f64,
    min_radius: f64,
) -> f64 {
    if radius < min_radius {
        radius = min_radius;
    }
    let d = radius / column_radius * 0.384;
    let e = 0.75 * d.powf(1.333_333_333_333_333_3);
    let f = d.powf(0.666_666_666_666_666_6);
    let g = 0.333_333_333_333_333_3 * d.ln();
    let h = scale * (e - f - g);
    let h = h.max(0.0);
    h / 0.384 * column_radius
}

/// `SpeleothemUtils.isCircleMostlyEmbeddedInStone`.
pub(super) fn is_circle_mostly_embedded_in_stone<T: GenerationCache>(
    chunk: &T,
    pos: BlockPos,
    radius: i32,
) -> bool {
    if is_empty_or_water_or_lava(chunk, pos) {
        return false;
    }
    let step = 6.0f32 / radius as f32;
    let mut angle = 0.0f32;
    while angle < 6.283_185_5f32 {
        let dx = (pumpkin_util::math::cos(angle) * radius as f32) as i32;
        let dz = (pumpkin_util::math::sin(angle) * radius as f32) as i32;
        if is_empty_or_water_or_lava(chunk, pos.add(dx, 0, dz)) {
            return false;
        }
        angle += step;
    }
    true
}

/// `SpeleothemUtils.growSpeleothem` (consumer places each block of the column, waterlogging the
/// pointed blocks according to the existing fluid).
pub(super) fn grow_speleothem<T: GenerationCache>(
    chunk: &mut T,
    start_pos: BlockPos,
    tip_direction: BlockDirection,
    height: i32,
    merged_tip: bool,
) {
    if !is_base_at(chunk, start_pos.offset(tip_direction.opposite().to_offset())) {
        return;
    }

    let vert_dir = match tip_direction {
        BlockDirection::Down => VerticalDirection::Down,
        _ => VerticalDirection::Up,
    };

    let mut thicknesses = Vec::with_capacity(height.max(0) as usize);
    if height >= 3 {
        thicknesses.push(SpeleothemThickness::Base);
        for _ in 0..(height - 3) {
            thicknesses.push(SpeleothemThickness::Middle);
        }
    }
    if height >= 2 {
        thicknesses.push(SpeleothemThickness::Frustum);
    }
    if height >= 1 {
        thicknesses.push(if merged_tip {
            SpeleothemThickness::TipMerge
        } else {
            SpeleothemThickness::Tip
        });
    }

    let mut cur = start_pos;
    for thickness in thicknesses {
        let mut props = PointedDripstoneLikeProperties::default(&Block::POINTED_DRIPSTONE);
        props.thickness = thickness;
        props.vertical_direction = vert_dir;
        props.waterlogged = is_water_at(chunk, cur);
        let state_id = props.to_state_id(&Block::POINTED_DRIPSTONE);
        chunk.set_block_state(&cur.0, BlockState::from_id(state_id));
        cur = cur.offset(tip_direction.to_offset());
    }
}

/// `Column.scan` result: the (optional) floor and ceiling y of the column around a position.
pub(super) struct Column {
    pub floor: Option<i32>,
    pub ceiling: Option<i32>,
}

impl Column {
    /// `Column.getHeight`: only defined when both ends exist.
    pub(super) const fn height(&self) -> Option<i32> {
        match (self.floor, self.ceiling) {
            (Some(f), Some(c)) => Some(c - f - 1),
            _ => None,
        }
    }

    /// `Column.scan(level, pos, range, isEmptyOrWater, isNeitherEmptyNorWater)`.
    pub(super) fn scan<T: GenerationCache>(chunk: &T, pos: BlockPos, range: i32) -> Option<Self> {
        if !is_empty_or_water(chunk, pos) {
            return None;
        }
        let up = Self::scan_direction::<T>(chunk, pos, range, 1);
        let down = Self::scan_direction::<T>(chunk, pos, range, -1);
        Some(Self {
            floor: down,
            ceiling: up,
        })
    }

    fn scan_direction<T: GenerationCache>(
        chunk: &T,
        pos: BlockPos,
        range: i32,
        dy: i32,
    ) -> Option<i32> {
        let mut y = pos.0.y;
        let mut i = 1;
        while i < range && is_empty_or_water(chunk, BlockPos::new(pos.0.x, y, pos.0.z)) {
            y += dy;
            i += 1;
        }
        if is_neither_empty_nor_water(GenerationCache::get_block_state(
            chunk,
            &BlockPos::new(pos.0.x, y, pos.0.z).0,
        )) {
            Some(y)
        } else {
            None
        }
    }
}
