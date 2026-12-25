//! Face occlusion for blocks that use their shape for light occlusion (slabs, stairs, farmland, snow layers, ...), mirroring vanilla `Shapes.mergedFaceOccludes` without a per-state table.
//!
//! The face of the outline shape is rasterised on the fly into a 16x16 bit grid.
//!
//! It only runs when one of the two blocks uses its shape, which is rare.

use pumpkin_data::block_properties::COLLISION_SHAPES;
use pumpkin_data::{BlockDirection, BlockState};

use crate::lighting::LightEngine;

const GRID: usize = 16;
const EPS: f64 = 1.0E-7;

type Face = [u16; GRID];

/// Min/max of a box along `axis` (0 = x, 1 = y, 2 = z) and the extents along the two other axes.
#[inline]
const fn extents(
    b: &pumpkin_util::math::boundingbox::BoundingBox,
    axis: usize,
) -> ([f64; 2], [f64; 2], [f64; 2]) {
    let lo = [b.min.x, b.min.y, b.min.z];
    let hi = [b.max.x, b.max.y, b.max.z];
    let (u, v) = match axis {
        0 => (1, 2),
        1 => (0, 2),
        _ => (0, 1),
    };
    ([lo[axis], hi[axis]], [lo[u], hi[u]], [lo[v], hi[v]])
}

/// Face of `state`'s outline shape on the maximum (`hi`) or minimum side of `axis`; empty unless the whole shape
/// reaches that side of the unit cube.
fn face(state: &BlockState, axis: usize, hi: bool) -> Face {
    let mut out = [0u16; GRID];
    if !LightEngine::uses_shape_for_light_occlusion(state) {
        return out;
    }
    let mut reach_min = f64::INFINITY;
    let mut reach_max = f64::NEG_INFINITY;
    // vanilla `SculkShriekerBlock` and `LecternBlock.getOcclusionShape` are their collision shapes (the lectern's is its
    // base and post), not the outline
    let shapes = if matches!(
        pumpkin_data::Block::from_state_id(state.id).name,
        "sculk_shrieker" | "lectern"
    ) {
        state.collision_shapes
    } else {
        state.outline_shapes
    };
    for &id in shapes {
        let (a, _, _) = extents(&COLLISION_SHAPES[id as usize], axis);
        reach_min = reach_min.min(a[0]);
        reach_max = reach_max.max(a[1]);
    }
    if (hi && (reach_max - 1.0).abs() > EPS) || (!hi && reach_min.abs() > EPS) {
        return out;
    }
    for &id in shapes {
        let (a, u, v) = extents(&COLLISION_SHAPES[id as usize], axis);
        let touches = if hi {
            (a[1] - 1.0).abs() <= EPS
        } else {
            a[0].abs() <= EPS
        };
        if !touches {
            continue;
        }
        let u0 = (u[0] * GRID as f64 - EPS).ceil().max(0.0) as usize;
        let u1 = (u[1] * GRID as f64 + EPS).floor().min(GRID as f64) as usize;
        let v0 = (v[0] * GRID as f64 - EPS).ceil().max(0.0) as usize;
        let v1 = (v[1] * GRID as f64 + EPS).floor().min(GRID as f64) as usize;
        if u0 >= u1 || v0 >= v1 {
            continue;
        }
        let bits = (((1u32 << (v1 - v0)) - 1) << v0) as u16;
        for row in &mut out[u0..u1] {
            *row |= bits;
        }
    }
    out
}

/// Vanilla `Shapes.mergedFaceOccludes(from shape, to shape, dir)` for the occlusion shapes of two block states (`LightEngine.getLightDampeningInto` returns 16 when this is true).
///
/// The faces the two blocks show to each other together cover the whole cell face.
///
/// A block that does not use its shape contributes an empty face.
#[must_use]
pub fn merged_face_occludes(from: &BlockState, to: &BlockState, dir: BlockDirection) -> bool {
    let from_uses = LightEngine::uses_shape_for_light_occlusion(from);
    let to_uses = LightEngine::uses_shape_for_light_occlusion(to);
    if !from_uses && !to_uses {
        return false;
    }
    let (axis, positive) = match dir {
        BlockDirection::East => (0, true),
        BlockDirection::West => (0, false),
        BlockDirection::Up => (1, true),
        BlockDirection::Down => (1, false),
        BlockDirection::South => (2, true),
        BlockDirection::North => (2, false),
    };
    // the lower block shows its maximum face, the upper block its minimum face
    let (lower, upper) = if positive { (from, to) } else { (to, from) };
    let a = face(lower, axis, true);
    let b = face(upper, axis, false);
    a.iter().zip(&b).all(|(x, y)| x | y == u16::MAX)
}

#[cfg(test)]
mod tests {
    use super::merged_face_occludes;
    use pumpkin_data::{Block, BlockDirection, BlockState};

    /// A slab state whose outline box spans `y0..y1` (waterlogged variants excluded).
    fn slab(y0: f64, y1: f64) -> &'static BlockState {
        Block::OAK_SLAB
            .states
            .iter()
            .find(|s| {
                s.outline_shapes.len() == 1 && {
                    let b = pumpkin_data::block_properties::COLLISION_SHAPES
                        [s.outline_shapes[0] as usize];
                    b.min.y == y0 && b.max.y == y1 && b.max.x == 1.0
                }
            })
            .expect("slab state")
    }

    #[test]
    fn lectern_occludes_with_base_and_post() {
        let lectern = Block::LECTERN.default_state;
        let air = Block::AIR.default_state;
        // the base plate is a full bottom face
        assert!(merged_face_occludes(air, lectern, BlockDirection::Up));
        // the desk top does not count: its side faces are only the two pixel high base
        assert!(!merged_face_occludes(
            lectern,
            slab(0.5, 1.0),
            BlockDirection::East
        ));
    }

    #[test]
    fn partial_faces_merge_like_vanilla() {
        let bottom = slab(0.0, 0.5);
        let top = slab(0.5, 1.0);
        // a bottom and a top slab side by side cover the whole shared face, two bottom slabs do not
        assert!(merged_face_occludes(bottom, top, BlockDirection::East));
        assert!(!merged_face_occludes(bottom, bottom, BlockDirection::East));
        // light entering a top slab from above is blocked by its full top face, entering a bottom slab it is not
        let air = Block::AIR.default_state;
        assert!(merged_face_occludes(air, top, BlockDirection::Down));
        assert!(!merged_face_occludes(air, bottom, BlockDirection::Down));
        assert!(!merged_face_occludes(bottom, air, BlockDirection::Up));
        assert!(merged_face_occludes(top, air, BlockDirection::Up));
    }
}
