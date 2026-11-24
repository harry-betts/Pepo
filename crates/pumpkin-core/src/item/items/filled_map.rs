use crate::block::registry::BlockActionResult;
use crate::entity::player::Player;
use crate::item::ItemBehaviour;
use crate::item::ItemMetadata;
use crate::server::Server;
use pumpkin_data::Block;
use pumpkin_data::BlockDirection;
use pumpkin_data::data_component_impl::MapIdImpl;
use pumpkin_data::item::Item;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::tag::{self, Taggable};
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::math::vector3::Vector3;
use std::any::Any;

pub struct FilledMapItem;

impl ItemMetadata for FilledMapItem {
    fn ids() -> Box<[u16]> {
        [Item::FILLED_MAP.id].into()
    }
}

impl ItemBehaviour for FilledMapItem {
    /// Vanilla `MapItem.useOn`: using a map on a banner toggles the banner marker of that map.
    fn use_on_block(
        &self,
        item: &mut ItemStack,
        player: &Player,
        location: BlockPos,
        _face: BlockDirection,
        _cursor_pos: Vector3<f32>,
        block: &Block,
        server: &Server,
    ) -> BlockActionResult {
        if !block.has_tag(&tag::Block::MINECRAFT_BANNERS) {
            return BlockActionResult::Pass;
        }
        let Some(map_id) = item.get_data_component::<MapIdImpl>().map(|c| c.id) else {
            return BlockActionResult::Success;
        };
        let Some(map) = server.map_manager.get_map(map_id) else {
            return BlockActionResult::Success;
        };
        let world = player.world();
        let toggled = map
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .toggle_banner(&world, &location);
        if toggled {
            BlockActionResult::Success
        } else {
            BlockActionResult::Fail
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}
