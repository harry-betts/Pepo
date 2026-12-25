#[allow(clippy::wildcard_imports)]
use super::*;

impl JavaClient {
    pub fn handle_recipe_book_change_settings(
        &self,
        server: &Arc<Server>,
        player: &Arc<Player>,
        packet: &SRecipeBookChangeSettings,
    ) {
        player
            .recipe_book
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .set_setting(packet.book_type.0, packet.is_open, packet.is_filtering);
        let mut event = crate::plugin::api::events::player::player_recipe_book_settings_change::PlayerRecipeBookSettingsChangeEvent::new(
            player.clone(),
            format!("{:?}", packet.book_type),
            packet.is_open,
            packet.is_filtering,
        );
        server.plugin_manager.fire_blocking(server, &mut event);
    }
}
