use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::Ordering;

use crate::block::{
    GetComparatorOutputArgs, GetScreenHandlerFactoryArgs, OnPlaceArgs, OnSyncedBlockEventArgs,
    PlacedArgs,
};
use crate::block::{
    registry::BlockActionResult,
    {BlockBehaviour, NormalUseArgs},
};

use crate::block::entities::shulker_box::ShulkerBoxBlockEntity;
use crate::world::World;
use pumpkin_data::{BlockStateId, FacingExt as _, translation};
use pumpkin_inventory::Inventory;
use pumpkin_inventory::generic_container_screen_handler::create_shulker_box;
use pumpkin_inventory::player::player_inventory::PlayerInventory;
use pumpkin_inventory::screen_handler::{
    InventoryPlayer, ScreenHandlerFactory, SharedScreenHandler,
};
use pumpkin_macros::pumpkin_block_from_tag;
use pumpkin_util::math::boundingbox::BoundingBox;
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::math::vector3::Vector3;
use pumpkin_util::text::TextComponent;

struct ShulkerBoxScreenFactory(Arc<dyn Inventory>);

impl ScreenHandlerFactory for ShulkerBoxScreenFactory {
    fn create_screen_handler(
        &self,
        sync_id: u8,
        player_inventory: &Arc<PlayerInventory>,
        player: &dyn InventoryPlayer,
    ) -> Option<SharedScreenHandler> {
        let handler = create_shulker_box(sync_id, player_inventory, self.0.clone(), player);
        let screen_handler_arc = Arc::new(Mutex::new(handler));

        Some(screen_handler_arc as SharedScreenHandler)
    }

    fn get_display_name(&self) -> TextComponent {
        pumpkin_macros::translate_cross!(
            translation::java::CONTAINER_SHULKERBOX,
            translation::bedrock::CONTAINER_SHULKERBOX
        )
    }
}

#[pumpkin_block_from_tag("minecraft:shulker_boxes")]
pub struct ShulkerBoxBlock;

type EndRodLikeProperties = pumpkin_data::block_properties::EndRodLikeProperties;

/// Vanilla `ShulkerBoxBlock.canOpen`: a closed box needs half a block of room for its lid
/// (`Shulker.getProgressDeltaAabb`); an already open one can always be joined.
fn can_open(world: &World, position: &BlockPos) -> bool {
    let already_open = world.get_block_entity(position).is_some_and(|entity| {
        entity
            .as_any()
            .downcast_ref::<ShulkerBoxBlockEntity>()
            .is_some_and(|shulker| shulker.viewers.current.load(Ordering::Relaxed) > 0)
    });
    if already_open {
        return true;
    }
    let facing = EndRodLikeProperties::from_state_id(world.get_block_state_id(position))
        .facing
        .to_block_direction();
    let step = facing.to_offset().to_f64();
    let corner = position.0.to_f64();
    // the unit box moved out of the block along the facing, then cut to the 0.5 the lid travels
    let mut min = corner;
    let mut max = corner.add(&Vector3::new(1.0, 1.0, 1.0));
    for (low, high, d) in [
        (&mut min.x, &mut max.x, step.x),
        (&mut min.y, &mut max.y, step.y),
        (&mut min.z, &mut max.z, step.z),
    ] {
        if d > 0.0 {
            *low = *high;
            *high += 0.5;
        } else if d < 0.0 {
            *high = *low;
            *low -= 0.5;
        }
    }
    let margin = Vector3::new(1.0e-6, 1.0e-6, 1.0e-6);
    world.is_space_empty(BoundingBox::new(min.add(&margin), max.sub(&margin)))
}

impl BlockBehaviour for ShulkerBoxBlock {
    fn on_place(&self, args: OnPlaceArgs<'_>) -> BlockStateId {
        let mut props = EndRodLikeProperties::default(args.block);
        props.facing = args.direction.to_facing().opposite();
        props.to_state_id(args.block)
    }

    fn on_synced_block_event(&self, args: OnSyncedBlockEventArgs<'_>) -> bool {
        // On the server, we don't need the Animation steps for now, because the client is responsible for that.
        args.r#type == Self::OPEN_ANIMATION_EVENT_TYPE
    }

    fn placed(&self, args: PlacedArgs<'_>) {
        {
            let barrel_block_entity = ShulkerBoxBlockEntity::new(*args.position);
            args.world.add_block_entity(Arc::new(barrel_block_entity));
        }
    }

    fn normal_use(&self, args: NormalUseArgs<'_>) -> BlockActionResult {
        if !can_open(args.world, args.position) {
            return BlockActionResult::Success;
        }
        if let Some(factory) = self.get_screen_handler_factory(GetScreenHandlerFactoryArgs {
            server: args.server,
            world: args.world,
            block: args.block,
            position: args.position,
            player: args.player,
        }) {
            args.player.increment_stat(
                pumpkin_data::statistic::StatisticCategory::Custom,
                pumpkin_data::statistic::CustomStatistic::OpenShulkerBox as i32,
                1,
            );
            args.player
                .open_handled_screen(factory.as_ref(), Some(*args.position));
            crate::entity::mob::piglin_ai::anger_nearby_piglins(args.player, true);
        }

        BlockActionResult::Success
    }

    fn get_screen_handler_factory(
        &self,
        args: GetScreenHandlerFactoryArgs<'_>,
    ) -> Option<Box<dyn ScreenHandlerFactory>> {
        let block_entity = args.world.get_block_entity(args.position)?;
        let inventory = block_entity.get_inventory()?;
        Some(Box::new(ShulkerBoxScreenFactory(inventory)))
    }

    fn get_comparator_output(&self, args: GetComparatorOutputArgs<'_>) -> Option<u8> {
        crate::block::container_comparator_output(&args)
    }
}

impl ShulkerBoxBlock {
    pub const OPEN_ANIMATION_EVENT_TYPE: u8 = 1;
}
