use pumpkin_data::BlockState;
use pumpkin_data::tag::Taggable;
use pumpkin_data::{Block, fluid::Fluid, tag};

/// Check if a specific block can be replaced by fluid (based on block properties)
#[must_use]
pub fn can_be_replaced(block_state: &BlockState, block: &Block, fluid: &Fluid) -> bool {
    // Waterlogged blocks should not be replaced by water
    if block.is_waterlogged(block_state.id) {
        return false;
    }

    // Fluid Logic
    if let Some(other_fluid) = Fluid::from_state_id(block_state.id) {
        if !fluid.matches_type(other_fluid) {
            return true;
        }
        // Replace current fluid if it is a falling source
        if other_fluid.is_source(block_state.id) && other_fluid.is_falling(block_state.id) {
            return true;
        }
    }

    let id = block.id;

    // Blocks that fluid should never replace
    if block.has_tag(&tag::Block::MINECRAFT_DOORS)
        || block.has_tag(&tag::Block::MINECRAFT_BEDS)
        || block.has_tag(&tag::Block::MINECRAFT_LEAVES)
        || block.has_tag(&tag::Block::MINECRAFT_PRESSURE_PLATES)
        || block.has_tag(&tag::Block::C_CLUSTERS)
        || block.has_tag(&tag::Block::MINECRAFT_WALL_CORALS)
        || block.has_tag(&tag::Block::MINECRAFT_SHULKER_BOXES)
        || block.has_tag(&tag::Block::MINECRAFT_PORTALS)
        || id == Block::BELL.id
        || id == Block::BIG_DRIPLEAF.id
        || id == Block::BIG_DRIPLEAF_STEM.id
        || id == Block::SMALL_DRIPLEAF.id
        || id == Block::CAKE.id
        || id == Block::CONDUIT.id
        || id == Block::CAMPFIRE.id
        || id == Block::DRAGON_EGG.id
        || id == Block::KELP.id
        || id == Block::KELP_PLANT.id
        || id == Block::SEAGRASS.id
        || id == Block::TALL_SEAGRASS.id
        || id == Block::LADDER.id
        || id == Block::POINTED_DRIPSTONE.id
        || id == Block::SCAFFOLDING.id
    {
        return false;
    }

    // Vanilla 26.3 `FlowingFluid.canHoldFluid`: a block can only be entered by flowing fluid when it is in
    // `#minecraft:washed_away_by_fluids` (liquid containers such as waterloggable blocks refuse flowing water).
    block.has_tag(&tag::Block::MINECRAFT_WASHED_AWAY_BY_FLUIDS)
}

/// Block ids that are a vanilla `LiquidBlockContainer`: every waterloggable block and the plants that hold water.
fn liquid_container_table() -> &'static [bool] {
    static TABLE: std::sync::OnceLock<Vec<bool>> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        (0..pumpkin_data::BlockId::COUNT)
            .map(|raw| {
                let block = Block::from_id(pumpkin_data::BlockId::new_or_air(raw));
                block.id == Block::KELP.id
                    || block.id == Block::KELP_PLANT.id
                    || block.id == Block::SEAGRASS.id
                    || block.id == Block::TALL_SEAGRASS.id
                    || block.is_waterloggable()
            })
            .collect()
    })
}

#[must_use]
pub fn is_liquid_container(state_id: pumpkin_data::BlockStateId) -> bool {
    liquid_container_table()
        .get(usize::from(state_id.to_block().registry_id()))
        .copied()
        .unwrap_or(false)
}

/// Vanilla `LiquidBlockContainer.canPlaceLiquid` for a container state (water only, not yet waterlogged; kelp and
/// seagrass never; a double slab refuses); `true` for non-container blocks.
#[must_use]
pub fn can_place_liquid(state_id: pumpkin_data::BlockStateId, water: bool) -> bool {
    if !is_liquid_container(state_id) {
        return true;
    }
    if !water {
        return false;
    }
    let block = state_id.to_block();
    if block.id == Block::KELP.id
        || block.id == Block::KELP_PLANT.id
        || block.id == Block::SEAGRASS.id
        || block.id == Block::TALL_SEAGRASS.id
    {
        return false;
    }
    if state_id.is_waterlogged() {
        return false;
    }
    if block.has_tag(&tag::Block::MINECRAFT_SLABS) {
        let props =
            pumpkin_data::block_properties::WhiteWoolSlabLikeProperties::from_state_id(state_id);
        if props.r#type == pumpkin_data::block_properties::SlabType::Double {
            return false;
        }
    }
    true
}

/// Vanilla `FlowingFluid.canHoldAnyFluid`: liquid containers or `#minecraft:washed_away_by_fluids`.
#[must_use]
pub fn can_hold_any_fluid(state_id: pumpkin_data::BlockStateId) -> bool {
    is_liquid_container(state_id)
        || state_id
            .to_block()
            .has_tag(&tag::Block::MINECRAFT_WASHED_AWAY_BY_FLUIDS)
}

const EPS: f64 = 1.0e-7;

fn is_unit_cube(b: &pumpkin_util::math::boundingbox::BoundingBox) -> bool {
    b.min.x.abs() < EPS
        && b.min.y.abs() < EPS
        && b.min.z.abs() < EPS
        && (b.max.x - 1.0).abs() < EPS
        && (b.max.y - 1.0).abs() < EPS
        && (b.max.z - 1.0).abs() < EPS
}

/// 2D rectangles (the two axes other than `axis`) of the boxes of `state` whose extent reaches the cell boundary
/// (`positive`: max = 1, otherwise min = 0): vanilla `SliceShape` at the last / first voxel layer.
fn face_rects(
    state: &pumpkin_data::BlockState,
    axis: pumpkin_data::BlockDirection,
    positive_side: bool,
) -> Vec<[f64; 4]> {
    use pumpkin_data::BlockDirection as D;
    let mut out = Vec::new();
    let boxes: Vec<_> = state.get_block_collision_shapes().collect();
    // vanilla first requires the whole shape to reach the boundary
    let reaches = |b: &pumpkin_util::math::boundingbox::BoundingBox| -> bool {
        let (lo, hi) = match axis {
            D::East | D::West => (b.min.x, b.max.x),
            D::Up | D::Down => (b.min.y, b.max.y),
            _ => (b.min.z, b.max.z),
        };
        if positive_side {
            (hi - 1.0).abs() < EPS
        } else {
            lo.abs() < EPS
        }
    };
    for b in &boxes {
        if reaches(b) {
            out.push(match axis {
                D::East | D::West => [b.min.y, b.max.y, b.min.z, b.max.z],
                D::Up | D::Down => [b.min.x, b.max.x, b.min.z, b.max.z],
                _ => [b.min.x, b.max.x, b.min.y, b.max.y],
            });
        }
    }
    out
}

/// Whether the union of the rectangles covers the whole unit square.
#[expect(clippy::manual_midpoint, reason = "the rounding must match vanilla's")]
fn covers_unit_square(rects: &[[f64; 4]]) -> bool {
    if rects.is_empty() {
        return false;
    }
    let mut us = vec![0.0, 1.0];
    let mut vs = vec![0.0, 1.0];
    for r in rects {
        us.extend([r[0], r[1]]);
        vs.extend([r[2], r[3]]);
    }
    us.sort_by(f64::total_cmp);
    vs.sort_by(f64::total_cmp);
    for uw in us.windows(2) {
        if uw[1] - uw[0] < EPS {
            continue;
        }
        let um = (uw[0] + uw[1]) / 2.0;
        for vw in vs.windows(2) {
            if vw[1] - vw[0] < EPS {
                continue;
            }
            let vm = (vw[0] + vw[1]) / 2.0;
            if !rects
                .iter()
                .any(|r| um > r[0] && um < r[1] && vm > r[2] && vm < r[3])
            {
                return false;
            }
        }
    }
    true
}

/// Vanilla `FlowingFluid.canPassThroughWall(direction, level, pos, state, relPos, relState)`.
///
/// Fluid cannot cross a face whose two collision shapes together cover it (a full block on either side never passes).
///
#[must_use]
pub fn can_pass_through_wall(
    direction: pumpkin_data::BlockDirection,
    state_id: pumpkin_data::BlockStateId,
    rel_state_id: pumpkin_data::BlockStateId,
) -> bool {
    let state = state_id.to_state();
    let rel = rel_state_id.to_state();
    let cur_empty = state.collision_shapes.is_empty();
    let rel_empty = rel.collision_shapes.is_empty();
    if cur_empty && rel_empty {
        return true;
    }
    let is_block = |s: &pumpkin_data::BlockState| {
        let mut it = s.get_block_collision_shapes();
        matches!((it.next(), it.next()), (Some(b), None) if is_unit_cube(&b))
    };
    if is_block(rel) || is_block(state) {
        return false;
    }
    // `Shapes.mergedFaceOccludes(cur, rel, direction)`: cur's face towards `direction`, rel's face towards us
    let positive = matches!(
        direction,
        pumpkin_data::BlockDirection::East
            | pumpkin_data::BlockDirection::Up
            | pumpkin_data::BlockDirection::South
    );
    let mut rects = face_rects(state, direction, positive);
    rects.extend(face_rects(rel, direction, !positive));
    !covers_unit_square(&rects)
}
