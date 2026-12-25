use pepo_macros::pepo_block;

use crate::block::{BlockBehaviour, PathComputationType};

#[pepo_block("minecraft:soul_sand")]
pub struct SoulSandBlock;

impl BlockBehaviour for SoulSandBlock {
    fn is_pathfindable(
        &self,
        _state: &pepo_data::BlockState,
        _computation_type: PathComputationType,
    ) -> bool {
        false
    }
}
