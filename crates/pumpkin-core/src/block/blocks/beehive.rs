use crate::block::entities::beehive::BeehiveBlockEntity;
use crate::block::registry::BlockActionResult;
use crate::block::{
    BlockBehaviour, BlockMetadata, GetComparatorOutputArgs, OnPlaceArgs, UseWithItemArgs,
};
use crate::entity::EntityBase;
use crate::world::World;
use pumpkin_data::block_properties::{BeeNestLikeProperties, CampfireLikeProperties};
use pumpkin_data::item::Item;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::sound::{Sound, SoundCategory};
use pumpkin_data::tag::Taggable;
use pumpkin_data::{BlockId, BlockStateId};
use pumpkin_util::math::position::BlockPos;
use pumpkin_world::world::BlockFlags;
use std::sync::Arc;

pub struct BeehiveBlock;

impl BlockMetadata for BeehiveBlock {
    fn ids() -> Box<[BlockId]> {
        [BlockId::BEEHIVE, BlockId::BEE_NEST].into()
    }
}

/// Vanilla `CampfireBlock.isSmokeyPos`: a lit campfire up to five blocks below (through at most one solid block).
fn is_smokey_pos(world: &Arc<World>, pos: &BlockPos) -> bool {
    let lit_campfire = |p: &BlockPos| {
        let state = world.get_block_state(p);
        let block = world.get_block(p);
        block.has_tag(&pumpkin_data::tag::Block::MINECRAFT_CAMPFIRES)
            && CampfireLikeProperties::from_state_id(state.id).lit
    };
    for i in 1..=5 {
        let p = pos.offset(pumpkin_util::math::vector3::Vector3::new(0, -i, 0));
        if lit_campfire(&p) {
            return true;
        }
        if !world.get_block_state(&p).collision_shapes.is_empty() {
            return lit_campfire(&p.down());
        }
    }
    false
}

impl BlockBehaviour for BeehiveBlock {
    /// Vanilla `BeehiveBlock.useItemOn` for a glass bottle on a full hive (shears are handled by the item).
    fn use_with_item(&self, args: UseWithItemArgs<'_>) -> BlockActionResult {
        if args.item_stack.item.id != Item::GLASS_BOTTLE.id {
            return BlockActionResult::PassToDefaultBlockAction;
        }
        let state_id = args.world.get_block_state_id(args.position);
        let mut props = BeeNestLikeProperties::from_state_id(state_id);
        if props.honey_level < 5 {
            return BlockActionResult::PassToDefaultBlockAction;
        }
        args.item_stack
            .decrement_unless_creative(args.player.gamemode.load(), 1);
        let mut honey = ItemStack::new(1, &Item::HONEY_BOTTLE);
        if !args.player.inventory.insert_stack_anywhere(&mut honey) && !honey.is_empty() {
            args.world
                .drop_stack(&args.player.position().to_block_pos(), honey);
        }
        // vanilla `playSound(player, ...)`: the acting player does not hear it
        args.world.play_sound_expect(
            args.player,
            Sound::ItemBottleFill,
            SoundCategory::Blocks,
            &args.player.position(),
        );
        let smokey = is_smokey_pos(args.world, args.position);
        let entity = args.world.get_block_entity(args.position);
        let hive = entity
            .as_ref()
            .and_then(|e| e.as_any().downcast_ref::<BeehiveBlockEntity>());
        if !smokey && let Some(hive) = hive {
            hive.release_all_emergency(args.world, Some(args.player.gameprofile.id));
        }
        props.honey_level = 0;
        args.world.set_block_state(
            args.position,
            props.to_state_id(args.block),
            BlockFlags::NOTIFY_ALL,
        );
        BlockActionResult::Success
    }

    fn on_place(&self, args: OnPlaceArgs<'_>) -> BlockStateId {
        let mut props = BeeNestLikeProperties::default(args.block);
        props.facing = args.player.get_entity().get_horizontal_facing().opposite();
        props.to_state_id(args.block)
    }

    fn get_comparator_output(&self, args: GetComparatorOutputArgs<'_>) -> Option<u8> {
        let state_id = args.world.get_block_state_id(args.position);
        let props = BeeNestLikeProperties::from_state_id(state_id);
        Some(props.honey_level)
    }
}
