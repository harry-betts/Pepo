#[allow(clippy::wildcard_imports)]
use super::*;

impl JavaClient {
    pub fn handle_sign_update(&self, player: &Player, sign_data: &SUpdateSign<'_>) {
        // `ServerGamePacketListenerImpl#updateSignText` resets the action time before validating.
        player.update_last_action_time();

        let world = player.get_entity().world.load_full();
        // Vanilla checks the chunk before looking up the block entity. The reusable
        // `may_update_text` gate repeats this for the Bedrock path, which has no pre-check.
        if !world
            .level
            .is_chunk_loaded(&sign_data.location.chunk_position())
        {
            return;
        }

        let Some(block_entity) = world.get_block_entity(&sign_data.location) else {
            return;
        };
        let Some(sign_entity) =
            crate::block::entities::sign::SignEntityRef::from_block_entity(&*block_entity)
        else {
            return;
        };
        if !sign_entity.may_update_text(&world, player) {
            warn!(
                "Player {} just tried to change non-editable sign",
                player.gameprofile.name
            );
            return;
        }

        // vanilla `handleSignUpdate` strips formatting codes from every line
        let stripped = [
            sign_data.line_1,
            sign_data.line_2,
            sign_data.line_3,
            sign_data.line_4,
        ]
        .map(strip_formatting);
        let lines: Vec<String> = stripped.to_vec();

        if let Some(player_arc) = world.get_player_by_uuid(player.gameprofile.id) {
            let mut event = crate::plugin::api::events::block::sign_change::SignChangeEvent::new(
                player_arc,
                sign_data.location,
                lines,
            );
            if let Some(server) = world.server.upgrade() {
                server.plugin_manager.fire_blocking(&server, &mut event);
            }
            if event.cancelled {
                return;
            }
        }

        let text = sign_entity.get_text(sign_data.is_front_text);

        let new_messages = stripped.map(String::into_boxed_str);

        text.set_client_messages(&new_messages);
        sign_entity.currently_editing_player().set(None);
        world.update_block_entity(&block_entity);
    }
}

/// `ChatFormatting.stripFormatting`: removes `§` followed by a colour or style code.
fn strip_formatting(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{a7}'
            && chars
                .peek()
                .is_some_and(|code| matches!(code.to_ascii_lowercase(), '0'..='9' | 'a'..='f' | 'k'..='o' | 'r'))
        {
            chars.next();
        } else {
            out.push(c);
        }
    }
    out
}
