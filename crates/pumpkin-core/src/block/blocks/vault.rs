use std::sync::Arc;

use pumpkin_data::BlockStateId;
use pumpkin_data::block_properties::{LadderLikeProperties, VaultLikeProperties, VaultState};
use pumpkin_macros::pumpkin_block;

use crate::block::entities::vault::VaultBlockEntity;
use crate::block::registry::BlockActionResult;
use crate::block::{BlockBehaviour, OnPlaceArgs, PlacedArgs, UseWithItemArgs};
use crate::entity::EntityBase;
use crate::entity::player::Player;
use crate::world::World;
use crate::world::loot::{LootContextParameters, generate_loot_from_handle};
use pumpkin_data::item_stack::ItemStack;
use pumpkin_util::math::position::BlockPos;

#[pumpkin_block("minecraft:vault")]
pub struct VaultBlock;

impl BlockBehaviour for VaultBlock {
    fn on_place(&self, args: OnPlaceArgs<'_>) -> BlockStateId {
        let mut props = LadderLikeProperties::default(args.block);
        props.facing = args
            .player
            .living_entity
            .entity
            .get_horizontal_facing()
            .opposite();
        props.to_state_id(args.block)
    }

    fn placed(&self, args: PlacedArgs<'_>) {
        let entity = VaultBlockEntity::new(*args.position);
        args.world.add_block_entity(Arc::new(entity));
    }

    fn use_with_item(&self, args: UseWithItemArgs<'_>) -> BlockActionResult {
        // vanilla `VaultBlock.useItemOn`: only a non empty stack on an `active` vault, otherwise the empty hand path
        if args.item_stack.is_empty() {
            return BlockActionResult::PassToDefaultBlockAction;
        }
        let state_id = args.world.get_block_state_id(args.position);
        let props = VaultLikeProperties::from_state_id(state_id);
        if props.vault_state != VaultState::Active {
            return BlockActionResult::PassToDefaultBlockAction;
        }
        let Some(block_entity) = args.world.get_block_entity(args.position) else {
            return BlockActionResult::PassToDefaultBlockAction;
        };
        let Some(vault_entity) = block_entity.as_any().downcast_ref::<VaultBlockEntity>() else {
            return BlockActionResult::PassToDefaultBlockAction;
        };
        vault_entity.try_insert_key(args.world, args.player, args.item_stack);
        BlockActionResult::SuccessServer
    }
}

/// The items of a vault loot table (`LootTable.getRandomItems`).
///
/// With a player the `VAULT` loot context of `resolveItemsToEject` (origin, luck, this entity, tool), without one the display item context (origin only).
///
/// `None` when the table is unknown.
pub fn vault_item_loot(
    world: &Arc<World>,
    pos: &BlockPos,
    table: &str,
    player: Option<(&Player, ItemStack)>,
) -> Option<Vec<ItemStack>> {
    let handle = world.get_loot_table(table)?;
    let mut params = LootContextParameters {
        world: Some(world),
        position: Some(pos.to_centered_f64()),
        ..Default::default()
    };
    if let Some((player, tool)) = player {
        params.this_entity = Some(player as &dyn EntityBase);
        params.tool = Some(tool);
        return Some(generate_loot_from_handle(&handle, rand::random(), &params));
    }
    Some(generate_loot_from_handle(&handle, rand::random(), &params))
}
