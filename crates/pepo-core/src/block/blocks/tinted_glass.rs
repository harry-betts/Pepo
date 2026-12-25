use pepo_macros::pepo_block;

use crate::block::BlockBehaviour;

#[pepo_block("minecraft:tinted_glass")]
pub struct TintedGlassBlock;

impl BlockBehaviour for TintedGlassBlock {}
