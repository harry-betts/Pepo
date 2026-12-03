use pumpkin_data::{Block, BlockState, BlockStateId, FacingExt};
use pumpkin_macros::pumpkin_block;
use pumpkin_world::world::BlockFlags;

use crate::block::{
    BlockBehaviour, BrokenArgs, NormalUseArgs, PathComputationType, registry::BlockActionResult,
};

use super::piston::PistonProps;

pub(crate) type MovingPistonProps = pumpkin_data::block_properties::MovingPistonLikeProperties;

#[pumpkin_block("minecraft:moving_piston")]
pub struct PistonExtensionBlock;

impl BlockBehaviour for PistonExtensionBlock {
    /// Vanilla `MovingPistonBlock.useWithoutItem`: a leftover block without a block entity is
    /// removed by using it.
    fn normal_use(&self, args: NormalUseArgs<'_>) -> BlockActionResult {
        if args.world.get_block_entity(args.position).is_none() {
            args.world
                .set_block_state(args.position, BlockStateId::AIR, BlockFlags::NOTIFY_ALL);
            return BlockActionResult::Consume;
        }
        BlockActionResult::Pass
    }

    /// Vanilla `MovingPistonBlock.destroy`: the extended base behind goes too, removed without
    /// drops or break effects (`removeBlock`).
    fn broken(&self, args: BrokenArgs<'_>) {
        let props = MovingPistonProps::from_state_id(args.state.id);
        let pos = args
            .position
            .offset(props.facing.opposite().to_block_direction().to_offset());
        let (new_block, new_state) = args.world.get_block_and_state_id(&pos);
        if (&Block::PISTON == new_block || &Block::STICKY_PISTON == new_block)
            && PistonProps::from_state_id(new_state).extended
        {
            args.world
                .set_block_state(&pos, BlockStateId::AIR, BlockFlags::NOTIFY_ALL);
        }
    }

    fn is_pathfindable(&self, _state: &BlockState, _computation_type: PathComputationType) -> bool {
        false
    }
}
