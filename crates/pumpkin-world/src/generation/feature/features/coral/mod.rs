use crate::generation::feature::configured_features::configured_feature;
use crate::generation::feature::placed_features::Feature;
use crate::{generation::proto_chunk::GenerationCache, world::WorldPortalExt};
use pumpkin_data::{
    Block, BlockDirection, BlockId, BlockState,
    block_properties::{LadderLikeProperties, SeaPickleLikeProperties},
    tag,
};
use pumpkin_util::{
    math::position::BlockPos,
    random::{RandomGenerator, RandomImpl},
};

pub mod coral_claw;
pub mod coral_mushroom;
pub mod coral_tree;

pub struct CoralFeature;

impl CoralFeature {
    #[expect(
        clippy::too_many_arguments,
        reason = "the arguments are the ones the vanilla method takes"
    )]
    pub fn generate_coral_feature<T: GenerationCache>(
        chunk: &mut T,
        block_registry: &dyn WorldPortalExt,
        shape: &Feature,
        min_y: i16,
        height: u16,
        feature_name: pumpkin_data::placed_feature::PlacedFeature,
        random: &mut RandomGenerator,
        pos: BlockPos,
    ) -> bool {
        let block = GenerationCache::get_block_state(chunk, &pos.0).to_block_id();
        let above_block = GenerationCache::get_block_state(chunk, &pos.up().0).to_block_id();
        if (block != BlockId::WATER && !block.has_tag(tag::Block::MINECRAFT_CORALS))
            || above_block != BlockId::WATER
        {
            return false;
        }
        let Some(feature) = (match shape {
            Feature::Named(name) => configured_feature(*name),
            Feature::Inlined(feature) => Some(feature.as_ref()),
        }) else {
            return false;
        };
        feature.generate(
            chunk,
            block_registry,
            min_y,
            height,
            feature_name,
            random,
            pos,
        )
    }

    pub fn generate_coral_piece<T: GenerationCache>(
        chunk: &mut T,
        block_registry: &dyn WorldPortalExt,
        random: &mut RandomGenerator,
        state: &BlockState,
        pos: BlockPos,
    ) -> bool {
        let block = GenerationCache::get_block_state(chunk, &pos.0).to_block_id();
        let above_pos = pos.up();
        let above_block = GenerationCache::get_block_state(chunk, &above_pos.0).to_block_id();

        if (block != BlockId::WATER && !block.has_tag(tag::Block::MINECRAFT_CORALS))
            || above_block != BlockId::WATER
        {
            return false;
        }
        if block_registry.can_place_at(Block::from_state_id(state.id), state, chunk, &pos) {
            chunk.set_block_state(&pos.0, state);
        }
        if random.next_f32() < 0.25 {
            let block_to_place_state =
                Self::get_random_tag_entry(tag::Block::MINECRAFT_CORALS, random);
            if block_registry.can_place_at(
                Block::from_state_id(block_to_place_state.id),
                block_to_place_state,
                chunk,
                &above_pos,
            ) {
                chunk.set_block_state(&above_pos.0, block_to_place_state);
            }
        } else if random.next_f32() < 0.05 {
            let mut props = SeaPickleLikeProperties::default(&Block::SEA_PICKLE);
            props.pickles = (random.next_bounded_i32(4) as u8) + 1;
            let state_id = props.to_state_id(&Block::SEA_PICKLE);
            let block_state = BlockState::from_id(state_id);
            if block_registry.can_place_at(
                Block::from_state_id(state_id),
                block_state,
                chunk,
                &above_pos,
            ) {
                chunk.set_block_state(&above_pos.0, block_state);
            }
        }
        for dir in BlockDirection::horizontal_worldgen() {
            let dir_pos = pos.offset(dir.to_offset());
            if random.next_f32() >= 0.2
                || GenerationCache::get_block_state(chunk, &dir_pos.0).to_block_id()
                    != BlockId::WATER
            {
                continue;
            }
            let wall_coral =
                Self::get_random_tag_entry_block(tag::Block::MINECRAFT_WALL_CORALS, random);
            let mut props = LadderLikeProperties::default(wall_coral);
            props.facing = dir;
            let block_state = props.to_state_id(wall_coral).to_state();

            if block_registry.can_place_at(wall_coral, block_state, chunk, &dir_pos) {
                chunk.set_block_state(&dir_pos.0, block_state);
            }
        }

        true
    }

    pub fn get_random_tag_entry(
        tag: tag::Tag,
        random: &mut RandomGenerator,
    ) -> &'static BlockState {
        let block = Self::get_random_tag_entry_block(tag, random);
        block.default_state
    }

    pub fn get_random_tag_entry_block(
        tag: tag::Tag,
        random: &mut RandomGenerator,
    ) -> &'static Block {
        let values = tag.ids();
        let value = values[random.next_bounded_i32(values.len() as i32) as usize];
        let id = BlockId::new(value).unwrap_or(BlockId::AIR);
        id.to_block()
    }
}
