use crate::block::registry::BlockActionResult;
use crate::block::{BlockBehaviour, GetScreenHandlerFactoryArgs, NormalUseArgs};

use crate::server::Server;
use pumpkin_data::data_component_impl::MapIdImpl;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::translation;
use pumpkin_inventory::cartography_table_screen_handler::{
    CartographyTableScreenHandler, MapStateLookup,
};
use pumpkin_inventory::player::player_inventory::PlayerInventory;
use pumpkin_inventory::screen_handler::{
    InventoryPlayer, ScreenHandlerFactory, SharedScreenHandler,
};
use pumpkin_macros::pumpkin_block;
use pumpkin_util::text::TextComponent;
use std::sync::Mutex;
use std::sync::{Arc, Weak};

#[pumpkin_block("minecraft:cartography_table")]
pub struct CartographyTableBlock;

impl BlockBehaviour for CartographyTableBlock {
    fn normal_use(&self, args: NormalUseArgs<'_>) -> BlockActionResult {
        if let Some(factory) = self.get_screen_handler_factory(GetScreenHandlerFactoryArgs {
            server: args.server,
            world: args.world,
            block: args.block,
            position: args.position,
            player: args.player,
        }) {
            args.player.increment_stat(
                pumpkin_data::statistic::StatisticCategory::Custom,
                pumpkin_data::statistic::CustomStatistic::InteractWithCartographyTable as i32,
                1,
            );
            args.player
                .open_handled_screen(factory.as_ref(), Some(*args.position));
        }

        BlockActionResult::Success
    }

    fn get_screen_handler_factory(
        &self,
        args: GetScreenHandlerFactoryArgs<'_>,
    ) -> Option<Box<dyn ScreenHandlerFactory>> {
        Some(Box::new(CartographyTableScreenFactory {
            server: args.world.server.clone(),
        }))
    }
}

struct CartographyTableScreenFactory {
    server: Weak<Server>,
}

impl ScreenHandlerFactory for CartographyTableScreenFactory {
    fn create_screen_handler(
        &self,
        sync_id: u8,
        player_inventory: &Arc<PlayerInventory>,
        _player: &dyn InventoryPlayer,
    ) -> Option<SharedScreenHandler> {
        // Vanilla `MapItem.getSavedData`: the paper / glass pane results depend on the saved scale and lock of the map.
        let server = self.server.clone();
        let lookup: MapStateLookup = Arc::new(move |stack: &ItemStack| {
            let server = server.upgrade()?;
            let id = stack.get_data_component::<MapIdImpl>()?.id;
            let map = server.map_manager.get_map(id)?;
            let data = map.lock().ok()?;
            Some((data.scale, data.locked))
        });
        let handler: SharedScreenHandler = Arc::new(Mutex::new(
            CartographyTableScreenHandler::new(sync_id, player_inventory).with_map_lookup(lookup),
        ));
        Some(handler)
    }

    fn get_display_name(&self) -> TextComponent {
        TextComponent::translate(translation::java::CONTAINER_CARTOGRAPHY_TABLE, [])
    }
}
