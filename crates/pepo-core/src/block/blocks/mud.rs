use pepo_macros::pepo_block;

use crate::block::{BlockBehaviour, PathComputationType};

#[pepo_block("minecraft:mud")]
pub struct MudBlock;

impl BlockBehaviour for MudBlock {
    fn is_pathfindable(
        &self,
        _state: &pepo_data::BlockState,
        _computation_type: PathComputationType,
    ) -> bool {
        false
    }
}
