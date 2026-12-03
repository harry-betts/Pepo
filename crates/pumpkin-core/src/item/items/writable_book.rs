use std::any::Any;

use crate::command::component_resolver::resolve_component;
use crate::entity::EntityBase;
use crate::entity::player::Player;
use crate::item::{ItemBehaviour, ItemMetadata};
use pumpkin_data::data_component_impl::WrittenBookContentImpl;
use pumpkin_data::item::Item;
use pumpkin_data::statistic::StatisticCategory;
use pumpkin_inventory::Inventory;
use pumpkin_inventory::player::player_inventory::PlayerInventory;
use pumpkin_util::Hand;
use pumpkin_util::text::TextComponent;

pub struct WritableBookItem;

/// Vanilla `WrittenBookContent.MAX_PAGE_LENGTH` of a serialized page.
const MAX_PAGE_LENGTH: usize = 32767;

/// Vanilla `ServerPlayer.openItemGui` / `WrittenBookContent.resolveForItem`: the first open resolves
/// the selector, score and nbt contents of the pages for the reader, and the client gets the
/// resolved book before the open packet.
fn resolve_held_book(player: &Player, hand: Hand) {
    let slot = match hand {
        Hand::Right => usize::from(player.inventory().get_selected_slot()),
        Hand::Left => PlayerInventory::OFF_HAND_SLOT,
    };
    let mut stack = player.inventory().get_stack(slot);
    let Some(content) = stack.get_data_component::<WrittenBookContentImpl>() else {
        return;
    };
    if content.resolved {
        return;
    }
    let mut content = content.clone();
    let world = player.world();
    let Some(server) = world.server.upgrade() else {
        return;
    };
    let Some(reader) = world.get_player_by_uuid(player.gameprofile.id) else {
        return;
    };
    let source = reader.get_command_source(&server);
    let pages: Vec<TextComponent> = content
        .pages
        .iter()
        .map(|page| resolve_component(&source, Some(reader.as_ref() as &dyn EntityBase), page))
        .collect();
    // a page that grows too large leaves the book as written, only marked resolved
    if pages
        .iter()
        .all(|page| serde_json::to_string(page).is_ok_and(|json| json.len() <= MAX_PAGE_LENGTH))
    {
        content.pages = pages;
    }
    content.resolved = true;
    stack.set_data_component(content);
    player.inventory().set_stack(slot, stack);
    let handler = player
        .current_screen_handler
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    handler
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .send_content_updates();
}

impl ItemMetadata for WritableBookItem {
    fn ids() -> Box<[u16]> {
        Box::new([Item::WRITABLE_BOOK.id, Item::WRITTEN_BOOK.id])
    }
}

impl ItemBehaviour for WritableBookItem {
    fn normal_use(&self, item: &Item, player: &Player) {
        self.normal_use_with_hand(item, player, 0.0, 0.0, Hand::Right);
    }

    fn normal_use_with_hand(
        &self,
        item: &Item,
        player: &Player,
        _yaw: f32,
        _pitch: f32,
        hand: Hand,
    ) {
        // The client opens a book and quill by itself when the player uses it.
        // Sending the open-book packet for it makes the client open the book
        // again and it lands in the read-only view, where nothing can be
        // written. A signed book is not opened by the client, so the server has
        // to send the packet for that one.
        if item.id == Item::WRITTEN_BOOK.id {
            resolve_held_book(player, hand);
            player.open_book(hand);
        }
        player.increment_stat(StatisticCategory::Used, i32::from(item.id), 1);
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}
