use crate::generation::proto_chunk::GenerationCache;
use pumpkin_data::{Block, BlockDirection, BlockState, HorizontalFacingExt};
use pumpkin_util::{
    math::position::BlockPos,
    random::{RandomGenerator, RandomImpl},
};

pub struct UnderwaterMagmaFeature {
    /// vertical search limit from origin for a water column floor
    pub floor_search_range: i32,
    /// horizontal radius from the floor spot to sample
    pub placement_radius: i32,
    /// chance each inspected block turns into magma
    pub placement_probability: f32,
}

impl UnderwaterMagmaFeature {
    /// Find the Y coordinate of a solid floor beneath a water column at the origin's XZ.
    fn get_floor_y<T: GenerationCache>(&self, chunk: &T, origin: BlockPos) -> Option<i32> {
        let x = origin.0.x;
        let z = origin.0.z;
        let mut y = origin.0.y;

        if GenerationCache::get_block_state(chunk, &BlockPos::new(x, y, z).0).to_block_id()
            != Block::WATER
        {
            return None;
        }

        for _ in 1..self.floor_search_range {
            if GenerationCache::get_block_state(chunk, &BlockPos::new(x, y, z).0).to_block_id()
                != Block::WATER
            {
                break;
            }
            y -= 1;
        }

        let floor_id =
            GenerationCache::get_block_state(chunk, &BlockPos::new(x, y, z).0).to_block_id();
        (floor_id != Block::WATER).then_some(y)
    }

    /// Vanilla `UnderwaterMagmaFeature.isValidPlacement`: the target is neither water nor air, and neither the block
    /// below nor any horizontal neighbour shows an open face towards it (`isVisibleFromOutside`).
    fn is_valid_placement<T: GenerationCache>(chunk: &T, target: &BlockPos) -> bool {
        let target_state = GenerationCache::get_block_state(chunk, &target.0);
        if target_state.to_block_id() == Block::WATER || target_state.to_state().is_air() {
            return false;
        }

        let below = target.offset(BlockDirection::Down.to_offset());
        if Self::is_visible_from_outside(chunk, &below, BlockDirection::Up) {
            return false;
        }

        for dir in &BlockDirection::horizontal() {
            let neighbour = target.offset(dir.to_offset());
            if Self::is_visible_from_outside(chunk, &neighbour, dir.opposite().to_block_direction())
            {
                return false;
            }
        }

        true
    }

    /// Vanilla `isVisibleFromOutside`: the face occlusion shape of the block at `pos` on side `face` is empty or not a
    /// full square. Blocks that cannot occlude (air, fluids, plants, lichen, ...) have an empty occlusion shape; full
    /// opaque cubes cover every face. For the remaining occluding partial blocks (slabs, stairs, ...) the full
    /// support face stands in for the occlusion face.
    fn is_visible_from_outside<T: GenerationCache>(
        chunk: &T,
        pos: &BlockPos,
        face: BlockDirection,
    ) -> bool {
        let state = GenerationCache::get_block_state(chunk, &pos.0).to_state();
        if !state.can_occlude() {
            return true;
        }
        !(state.is_solid_render() || state.is_side_solid(face))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn generate<T: GenerationCache>(
        &self,
        chunk: &mut T,
        _min_y: i16,
        _height: u16,
        _feature_name: pumpkin_data::placed_feature::PlacedFeature,
        random: &mut RandomGenerator,
        pos: BlockPos,
    ) -> bool {
        // Locate floor; abort if none
        let Some(floor_y) = self.get_floor_y(chunk, pos) else {
            return false;
        };

        let floor_pos = BlockPos::new(pos.0.x, floor_y, pos.0.z);

        // Sample a cube around the floor, placing magma with probability and validity checks
        let mut placed = 0i32;
        let r = self.placement_radius;

        for dz in -r..=r {
            for dy in -r..=r {
                for dx in -r..=r {
                    if random.next_f32() >= self.placement_probability {
                        continue;
                    }

                    let target_pos =
                        BlockPos::new(floor_pos.0.x + dx, floor_pos.0.y + dy, floor_pos.0.z + dz);

                    if !Self::is_valid_placement(chunk, &target_pos) {
                        continue;
                    }

                    let magma_state = BlockState::from_id(Block::MAGMA_BLOCK.default_state.id);
                    chunk.set_block_state(&target_pos.0, magma_state);
                    placed += 1;
                }
            }
        }

        placed > 0
    }
}
