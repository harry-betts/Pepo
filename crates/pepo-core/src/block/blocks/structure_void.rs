use pepo_macros::pepo_block;

use crate::block::BlockBehaviour;

#[pepo_block("minecraft:structure_void")]
pub struct StructureVoidBlock;

impl BlockBehaviour for StructureVoidBlock {}
