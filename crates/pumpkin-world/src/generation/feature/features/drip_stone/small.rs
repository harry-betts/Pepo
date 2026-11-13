use crate::generation::proto_chunk::GenerationCache;
use pumpkin_data::BlockDirection;
use pumpkin_util::{
    math::position::BlockPos,
    random::{RandomGenerator, RandomImpl},
};

/// Vanilla `SpeleothemFeature` (the single pointed dripstone / sulfur spike).
pub struct SmallDripstoneFeature {
    pub blocks: super::SpeleothemBlocks,
    pub taller_dripstone: f32,
    pub directional_spread: f32,
    pub spread_radius2: f32,
    pub spread_radius3: f32,
}

impl SmallDripstoneFeature {
    pub fn generate<T: GenerationCache>(
        &self,
        chunk: &mut T,
        random: &mut RandomGenerator,
        pos: BlockPos,
    ) -> bool {
        let Some(dir) = Self::get_tip_direction(chunk, pos, random, self.blocks) else {
            return false;
        };
        let root_pos = pos.offset(dir.opposite().to_offset());
        self.create_patch_of_base_blocks(chunk, random, root_pos);
        let height = if random.next_f32() < self.taller_dripstone
            && super::is_empty_or_water(chunk, pos.offset(dir.to_offset()))
        {
            2
        } else {
            1
        };
        super::grow_speleothem(chunk, pos, dir, height, false, self.blocks);
        true
    }

    fn get_tip_direction<T: GenerationCache>(
        chunk: &T,
        pos: BlockPos,
        random: &mut RandomGenerator,
        blocks: super::SpeleothemBlocks,
    ) -> Option<BlockDirection> {
        let above = super::is_base_at(chunk, pos.up(), blocks);
        let below = super::is_base_at(chunk, pos.down(), blocks);
        if above && below {
            return if random.next_bool() {
                Some(BlockDirection::Down)
            } else {
                Some(BlockDirection::Up)
            };
        }
        if above {
            return Some(BlockDirection::Down);
        }
        if below {
            return Some(BlockDirection::Up);
        }
        None
    }

    fn create_patch_of_base_blocks<T: GenerationCache>(
        &self,
        chunk: &mut T,
        random: &mut RandomGenerator,
        pos: BlockPos,
    ) {
        super::place_base_block_if_possible(chunk, pos, self.blocks);
        for dir in BlockDirection::horizontal_worldgen() {
            if random.next_f32() > self.directional_spread {
                continue;
            }
            let pos = pos.offset(dir.to_offset());
            super::place_base_block_if_possible(chunk, pos, self.blocks);
            if random.next_f32() > self.spread_radius2 {
                continue;
            }
            let pos = pos.offset(BlockDirection::random(random).to_offset());
            super::place_base_block_if_possible(chunk, pos, self.blocks);
            if random.next_f32() > self.spread_radius3 {
                continue;
            }
            let pos = pos.offset(BlockDirection::random(random).to_offset());
            super::place_base_block_if_possible(chunk, pos, self.blocks);
        }
    }
}
