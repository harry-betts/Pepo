use pumpkin_data::{
    Block, BlockDirection, BlockState, block_properties::HorizontalFacing,
    block_properties::ShelfMushroomLikeProperties,
};
use pumpkin_util::{
    math::position::BlockPos,
    random::{RandomGenerator, RandomImpl},
};

use crate::generation::proto_chunk::GenerationCache;

const PER_SIDE_PLACEMENT_CHANCE: f32 = 0.25;

/// Vanilla `ShelfMushroomDecorator`: shelf mushrooms on the sides of poplar trunks and fallen logs.
pub struct ShelfMushroomTreeDecorator {
    pub probability: f32,
}

impl ShelfMushroomTreeDecorator {
    pub fn generate<T: GenerationCache>(
        &self,
        chunk: &mut T,
        random: &mut RandomGenerator,
        log_positions: &[BlockPos],
        decorations: &mut Vec<BlockPos>,
    ) {
        if random.next_f32() >= self.probability {
            return;
        }
        let (Some(first), Some(last)) = (log_positions.first(), log_positions.last()) else {
            return;
        };

        if first.0.y == last.0.y {
            // a fallen log: both sides of its axis
            let sides = if first.0.x == last.0.x {
                [HorizontalFacing::East, HorizontalFacing::West]
            } else {
                [HorizontalFacing::North, HorizontalFacing::South]
            };
            for log in log_positions {
                for facing in sides {
                    if random.next_f32() > PER_SIDE_PLACEMENT_CHANCE {
                        continue;
                    }
                    let pos = Self::side_of(*log, facing);
                    if Self::is_replaceable(chunk, pos)
                        && !Self::has_adjacent_mushroom(chunk, pos)
                        && !Self::has_adjacent_mushroom(chunk, *log)
                    {
                        Self::place(chunk, random, pos, facing, decorations);
                    }
                }
            }
        } else {
            // a standing trunk: two perpendicular sides, at most one mushroom per log
            let direction = BlockDirection::random_horizontal(random);
            let clockwise = BlockDirection::from_cardinal_direction(direction)
                .rotate_clockwise()
                .to_cardinal_direction();
            let base_y = first.0.y;
            for log in log_positions
                .iter()
                .filter(|log| (1..=4).contains(&(log.0.y - base_y)))
            {
                for facing in [direction, clockwise] {
                    if random.next_f32() > PER_SIDE_PLACEMENT_CHANCE {
                        continue;
                    }
                    let pos = Self::side_of(*log, facing);
                    if Self::is_replaceable(chunk, pos) && !Self::is_mushroom(chunk, pos.down()) {
                        Self::place(chunk, random, pos, facing, decorations);
                        break;
                    }
                }
            }
        }
    }

    fn side_of(log: BlockPos, facing: HorizontalFacing) -> BlockPos {
        log.offset(BlockDirection::from_cardinal_direction(facing).to_offset())
    }

    /// Replaceable, and no water block at the position or beside it.
    fn is_replaceable<T: GenerationCache>(chunk: &T, pos: BlockPos) -> bool {
        if !GenerationCache::get_block_state(chunk, &pos.0)
            .to_state()
            .replaceable()
        {
            return false;
        }
        let is_water = |at: BlockPos| {
            GenerationCache::get_block_state(chunk, &at.0).to_block() == &Block::WATER
        };
        !(is_water(pos)
            || BlockDirection::horizontal_worldgen()
                .into_iter()
                .any(|facing| is_water(Self::side_of(pos, facing))))
    }

    fn is_mushroom<T: GenerationCache>(chunk: &T, pos: BlockPos) -> bool {
        GenerationCache::get_block_state(chunk, &pos.0).to_block() == &Block::SHELF_MUSHROOM
    }

    fn has_adjacent_mushroom<T: GenerationCache>(chunk: &T, pos: BlockPos) -> bool {
        BlockDirection::horizontal_worldgen()
            .into_iter()
            .any(|facing| Self::is_mushroom(chunk, Self::side_of(pos, facing)))
    }

    fn place<T: GenerationCache>(
        chunk: &mut T,
        random: &mut RandomGenerator,
        pos: BlockPos,
        facing: HorizontalFacing,
        decorations: &mut Vec<BlockPos>,
    ) {
        let props = ShelfMushroomLikeProperties {
            age: random.next_bounded_i32(2) as u8,
            facing,
        };
        let state_id = props.to_state_id(&Block::SHELF_MUSHROOM);
        chunk.set_block_state(&pos.0, BlockState::from_id(state_id));
        decorations.push(pos);
    }
}
