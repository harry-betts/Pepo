use crate::block::registry::BlockActionResult;
use crate::block::{BlockBehaviour, GetScreenHandlerFactoryArgs, NormalUseArgs};

use pepo_data::translation;
use pepo_inventory::crafting::crafting_screen_handler::CraftingTableScreenHandler;
use pepo_inventory::player::player_inventory::PlayerInventory;
use pepo_inventory::screen_handler::{InventoryPlayer, ScreenHandlerFactory, SharedScreenHandler};
use pepo_macros::pepo_block;
use pepo_util::text::TextComponent;
use std::sync::Arc;
use std::sync::Mutex;

#[pepo_block("minecraft:crafting_table")]
pub struct CraftingTableBlock;

impl BlockBehaviour for CraftingTableBlock {
    fn normal_use(&self, args: NormalUseArgs<'_>) -> BlockActionResult {
        if let Some(factory) = self.get_screen_handler_factory(GetScreenHandlerFactoryArgs {
            server: args.server,
            world: args.world,
            block: args.block,
            position: args.position,
            player: args.player,
        }) {
            args.player.increment_stat(
                pepo_data::statistic::StatisticCategory::Custom,
                pepo_data::statistic::CustomStatistic::InteractWithCraftingTable as i32,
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
        let server = args.world.server.upgrade()?;
        let recipe_provider = Arc::new(crate::server::recipe::WorldRecipeProvider::new(
            &server,
            args.world.dimension.clone(),
        ));
        Some(Box::new(CraftingTableScreenFactory(recipe_provider)))
    }
}

struct CraftingTableScreenFactory(Arc<crate::server::recipe::WorldRecipeProvider>);

impl ScreenHandlerFactory for CraftingTableScreenFactory {
    fn create_screen_handler(
        &self,
        sync_id: u8,
        player_inventory: &Arc<PlayerInventory>,
        _player: &dyn InventoryPlayer,
    ) -> Option<SharedScreenHandler> {
        let handler =
            CraftingTableScreenHandler::new(sync_id, player_inventory, Some(self.0.clone()));
        let concrete_arc = Arc::new(Mutex::new(handler));

        Some(concrete_arc as SharedScreenHandler)
    }

    fn get_display_name(&self) -> TextComponent {
        pepo_macros::translate_cross!(
            translation::java::CONTAINER_CRAFTING,
            translation::bedrock::CONTAINER_CRAFTING
        )
    }
}
