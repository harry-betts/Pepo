use crate::block::{BlockBehaviour, OnPlaceArgs};
use pepo_data::BlockStateId;
use pepo_data::block_properties::WallTorchLikeProperties;
use pepo_macros::pepo_block_from_tag;

#[pepo_block_from_tag("minecraft:glazed_terracotta")]
pub struct GlazedTerracottaBlock;

impl BlockBehaviour for GlazedTerracottaBlock {
    fn on_place(&self, args: OnPlaceArgs<'_>) -> BlockStateId {
        let mut prop = WallTorchLikeProperties::default(args.block);
        prop.facing = args
            .player
            .living_entity
            .entity
            .get_horizontal_facing()
            .opposite();
        prop.to_state_id(args.block)
    }
}
