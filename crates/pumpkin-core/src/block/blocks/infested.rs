use std::sync::Arc;

use pumpkin_data::{
    Block, BlockId, BlockState, BlockStateId, Rotation,
    block_properties::{Axis, PaleOakWoodLikeProperties},
    entity::EntityType,
    entity_status::EntityStatus,
};
use pumpkin_protocol::bedrock::server::ActorEventID;
use pumpkin_util::math::{position::BlockPos, vector3::Vector3};

use crate::{
    block::{BlockBehaviour, BlockMetadata, OnPlaceArgs},
    entity::r#type::from_type,
    world::World,
};

pub struct InfestedBlock;

impl BlockMetadata for InfestedBlock {
    fn ids() -> Box<[BlockId]> {
        [
            BlockId::INFESTED_STONE,
            BlockId::INFESTED_COBBLESTONE,
            BlockId::INFESTED_STONE_BRICKS,
            BlockId::INFESTED_MOSSY_STONE_BRICKS,
            BlockId::INFESTED_CRACKED_STONE_BRICKS,
            BlockId::INFESTED_CHISELED_STONE_BRICKS,
            BlockId::INFESTED_DEEPSLATE,
        ]
        .into()
    }
}

impl BlockBehaviour for InfestedBlock {
    fn on_place(&self, args: OnPlaceArgs<'_>) -> BlockStateId {
        if args.block == &Block::INFESTED_DEEPSLATE {
            let mut props = PaleOakWoodLikeProperties::default(args.block);
            props.axis = args.direction.to_axis();
            props.to_state_id(args.block)
        } else {
            args.block.default_state.id
        }
    }

    fn rotate(
        &self,
        block: &Block,
        state_id: BlockStateId,
        rotation: Rotation,
    ) -> &'static BlockState {
        if block == &Block::INFESTED_DEEPSLATE {
            let mut props = PaleOakWoodLikeProperties::from_state_id(state_id);
            if matches!(
                rotation,
                Rotation::Clockwise90 | Rotation::CounterClockwise90
            ) {
                props.axis = match props.axis {
                    Axis::X => Axis::Z,
                    Axis::Z => Axis::X,
                    Axis::Y => Axis::Y,
                };
            }
            BlockState::from_id(props.to_state_id(block))
        } else {
            BlockState::from_id(state_id)
        }
    }
}

#[must_use]
pub fn is_infested(block: &Block) -> bool {
    [
        &Block::INFESTED_STONE,
        &Block::INFESTED_COBBLESTONE,
        &Block::INFESTED_STONE_BRICKS,
        &Block::INFESTED_MOSSY_STONE_BRICKS,
        &Block::INFESTED_CRACKED_STONE_BRICKS,
        &Block::INFESTED_CHISELED_STONE_BRICKS,
        &Block::INFESTED_DEEPSLATE,
    ]
    .contains(&block)
}

/// Vanilla `InfestedBlock.spawnInfestation`: a silverfish at the block's bottom centre.
pub fn spawn_infestation(world: &Arc<World>, pos: &BlockPos) {
    let at = Vector3::new(
        f64::from(pos.0.x) + 0.5,
        f64::from(pos.0.y),
        f64::from(pos.0.z) + 0.5,
    );
    let silverfish = from_type(&EntityType::SILVERFISH, at, world, uuid::Uuid::new_v4());
    silverfish.get_entity().set_rotation(0.0, 0.0);
    world.spawn_entity(silverfish.clone());
    // `Mob.spawnAnim` on the server: entity event 20 (poof particles).
    world.send_entity_status(
        silverfish.get_entity(),
        EntityStatus::SilverfishMergeAnim,
        ActorEventID::None,
    );
}
