#[allow(clippy::wildcard_imports)]
use super::*;

impl JavaClient {
    pub fn handle_edit_book(&self, player: &Player, packet: &SEditBook<'_>) {
        use pumpkin_inventory::inventory::Inventory as _;
        // vanilla `handleEditBook`: the packet names the slot (hotbar 0..=8 or the off hand, 40); anything else is ignored
        let slot = packet.slot.0;
        let slot_index = if (0..=8).contains(&slot) || slot == 40 {
            slot as usize
        } else {
            return;
        };
        let held_stack = player.inventory().get_stack(slot_index);
        if held_stack.item.id != Item::WRITABLE_BOOK.id {
            return;
        }

        let mut pages: Vec<String> = packet.pages.iter().map(|p| (*p).to_string()).collect();
        let mut title = packet.title.map(std::string::ToString::to_string);
        let signing = title.is_some();
        let slot = slot_index as u32;

        if let Some(player_arc) = player.world().get_player_by_uuid(player.gameprofile.id)
            && let Some(server) = player.world().server.upgrade()
        {
            let mut event =
                crate::plugin::api::events::player::player_edit_book::PlayerEditBookEvent {
                    player: player_arc,
                    slot,
                    pages: pages.clone(),
                    title: title.clone(),
                    signing,
                    cancelled: false,
                };
            server.plugin_manager.fire_blocking(&server, &mut event);
            if event.cancelled {
                return;
            }
            pages = event.pages;
            title = event.title;
        }

        if let Some(title) = title {
            // vanilla `signBook`: `transmuteCopy(WRITTEN_BOOK)` keeps the count and every other component
            let mut written_book = ItemStack::new(held_stack.item_count, &Item::WRITTEN_BOOK);
            written_book.patch = held_stack
                .patch
                .iter()
                .filter(|(component, _)| {
                    *component != DataComponent::WritableBookContent
                        && *component != DataComponent::WrittenBookContent
                })
                .map(|(component, value)| (*component, value.clone()))
                .collect();
            let content = WrittenBookContentImpl {
                title,
                author: player.gameprofile.name.clone(),
                generation: 0,
                pages: pages.into_iter().map(TextComponent::text).collect(),
                // `signBook` creates the content as resolved
                resolved: true,
            };
            written_book
                .patch
                .push((DataComponent::WrittenBookContent, Some(content.to_dyn())));
            player.inventory().set_stack(slot_index, written_book);
        } else {
            let mut writable_book = held_stack;
            let content = WritableBookContentImpl { pages };
            writable_book
                .patch
                .retain(|(component, _)| *component != DataComponent::WritableBookContent);
            writable_book
                .patch
                .push((DataComponent::WritableBookContent, Some(content.to_dyn())));
            player.inventory().set_stack(slot_index, writable_book);
        }
    }
}
