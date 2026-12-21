use pumpkin_data::{Block, BlockState, block_properties::PaleHangingMossLikeProperties};
use pumpkin_util::{
    math::position::BlockPos,
    random::{RandomGenerator, RandomImpl},
};

use crate::generation::feature::configured_features::configured_feature;
use crate::generation::proto_chunk::GenerationCache;
use crate::world::WorldPortalExt;

pub struct PaleMossTreeDecorator {
    pub leaves_probability: f32,
    pub trunk_probability: f32,
    pub ground_probability: f32,
}

impl PaleMossTreeDecorator {
    pub fn generate<T: GenerationCache>(
        &self,
        chunk: &mut T,
        block_registry: &dyn WorldPortalExt,
        random: &mut RandomGenerator,
        log_positions: &[BlockPos],
        foliage_positions: &[BlockPos],
        decorations: &mut Vec<BlockPos>,
    ) {
        // vanilla `Util.shuffledCopy(logs, random)`: the shuffle draws even when the result is only used for its lowest log
        let mut shuffled = log_positions.to_vec();
        for i in (1..shuffled.len()).rev() {
            let j = random.next_bounded_i32((i + 1) as i32) as usize;
            shuffled.swap(i, j);
        }
        // `Collections.min` by Y: the first of the lowest logs in the shuffled order
        let Some(origin) = shuffled
            .iter()
            .copied()
            .reduce(|best, pos| if pos.0.y < best.0.y { pos } else { best })
        else {
            return;
        };
        if random.next_f32() < self.ground_probability
            && let Some(patch) = configured_feature(
                pumpkin_data::configured_feature::ConfiguredFeature::PaleMossPatch,
            )
        {
            let (min_y, height) = {
                let center = chunk.get_center_chunk();
                (center.bottom_y(), center.height())
            };
            patch.generate(
                chunk,
                block_registry,
                min_y,
                height,
                pumpkin_data::placed_feature::PlacedFeature::PaleMossPatch,
                random,
                origin.up(),
            );
        }

        for &pos in log_positions {
            if random.next_f32() < self.trunk_probability {
                let down = pos.down();
                if chunk.is_air(&down.0) {
                    Self::add_moss_hanger(chunk, random, down, decorations);
                }
            }
        }

        for &pos in foliage_positions {
            if random.next_f32() < self.leaves_probability {
                let down = pos.down();
                if chunk.is_air(&down.0) {
                    Self::add_moss_hanger(chunk, random, down, decorations);
                }
            }
        }
    }

    fn add_moss_hanger<T: GenerationCache>(
        chunk: &mut T,
        random: &mut RandomGenerator,
        mut pos: BlockPos,
        decorations: &mut Vec<BlockPos>,
    ) {
        while chunk.is_air(&pos.down().0) && random.next_f32() >= 0.5 {
            let props = PaleHangingMossLikeProperties { tip: false };
            let state_id = props.to_state_id(&Block::PALE_HANGING_MOSS);
            chunk.set_block_state(&pos.0, BlockState::from_id(state_id));
            decorations.push(pos);
            pos = pos.down();
        }

        let props = PaleHangingMossLikeProperties { tip: true };
        let state_id = props.to_state_id(&Block::PALE_HANGING_MOSS);
        chunk.set_block_state(&pos.0, BlockState::from_id(state_id));
        decorations.push(pos);
    }
}
