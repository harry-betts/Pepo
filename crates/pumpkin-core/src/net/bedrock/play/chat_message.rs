#[allow(clippy::wildcard_imports)]
use super::*;

use pumpkin_protocol::bedrock::server::text::TextPacketType;

/// Longest chat message or command the Bedrock chat box sends, in characters.
pub(super) const MAX_CHAT_LENGTH: usize = 512;

/// Whether `text` may be shown to other players and written to the log as one line.
/// The same characters the Java handlers refuse: the section sign and control characters.
pub(super) fn is_plain_text(text: &str) -> bool {
    !text
        .chars()
        .any(|c| c == '\u{a7}' || c < ' ' || c == '\x7F')
}

/// Whether a text packet is a chat line the player typed.
pub(super) fn is_chat_message(text_type: TextPacketType, message: &str) -> bool {
    text_type == TextPacketType::Chat
        && !message.is_empty()
        && message.chars().count() <= MAX_CHAT_LENGTH
        && is_plain_text(message)
}

impl BedrockClient {
    pub async fn handle_chat_message(
        &self,
        server: &Arc<Server>,
        player: &Arc<Player>,
        packet: SText<'_>,
    ) {
        if !is_chat_message(packet.r#type, &packet.message) {
            debug!(
                "Dropped a text packet from {} that is not a plain chat line",
                player.gameprofile.name
            );
            if packet.r#type == TextPacketType::Chat && !packet.message.is_empty() {
                player.send_system_message(&TextComponent::translate_cross(
                    pumpkin_data::translation::java::MULTIPLAYER_DISCONNECT_ILLEGAL_CHARACTERS,
                    pumpkin_data::translation::java::MULTIPLAYER_DISCONNECT_ILLEGAL_CHARACTERS,
                    [],
                ));
            }
            return;
        }
        player.update_last_action_time();
        if player.check_chat_spam(server, crate::entity::player::SpamType::Chat) {
            return;
        }
        let gameprofile = &player.gameprofile;

        send_cancellable! {{
            server;
            PlayerChatEvent::new(player.clone(), packet.message.into_owned(), vec![], None);

            'after: {
                info!("[Not Secure] <{}> {}", gameprofile.name, event.message);

                let config = &server.advanced_config;

                let message = match seasonal_events::modify_chat_message(&event.message, config) {
                    Some(m) => m,
                    None => event.message.clone(),
                };

                let decorated_message = TextComponent::chat_decorated(
                    &config.chat.format,
                    &gameprofile.name,
                    &message,
                );

                let entity = &player.get_entity();
                if server.basic_config.allow_chat_reports {
                    //TODO Alex help, what is this?
                    //world.broadcast_secure_player_chat(player, &message, decorated_message).await;
                } else {
                    let je_packet = CSystemChatMessage::new(
                        &decorated_message,
                        false,
                    );

                    // The XUID is the one of the login; the client's own filtered copy of
                    // the message is not passed on
                    let be_packet = SText::chat_with_xuid(
                        message,
                        gameprofile.name.clone(),
                        self.xuid.get().cloned().unwrap_or_default(),
                        None,
                    );

                    entity.world.load().broadcast_editioned(&je_packet, &be_packet);
                }
            }
        }}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_chat_lines_are_accepted() {
        assert!(is_chat_message(TextPacketType::Chat, "hello there"));
        assert!(is_chat_message(
            TextPacketType::Chat,
            &"\u{4e16}".repeat(MAX_CHAT_LENGTH)
        ));
        assert!(is_plain_text("gamemode creative @a[distance=..5]"));
    }

    #[test]
    fn other_text_types_are_not_chat() {
        for text_type in [
            TextPacketType::Raw,
            TextPacketType::System,
            TextPacketType::Announcement,
            TextPacketType::Whisper,
            TextPacketType::Json,
            TextPacketType::Translation,
            TextPacketType::Popup,
            TextPacketType::Tip,
        ] {
            assert!(!is_chat_message(text_type, "hello"), "{text_type:?}");
        }
    }

    #[test]
    fn line_breaks_and_formatting_codes_are_refused() {
        for text in [
            "first\n<Admin> second",
            "carriage\rreturn",
            "\u{1b}[2J",
            "\u{a7}4red",
            "del\u{7f}",
            "",
        ] {
            assert!(!is_chat_message(TextPacketType::Chat, text), "{text:?}");
        }
        assert!(!is_plain_text("say hi\nstop"));
        assert!(!is_plain_text("say \u{a7}khi"));
        assert!(!is_chat_message(
            TextPacketType::Chat,
            &"a".repeat(MAX_CHAT_LENGTH + 1)
        ));
    }
}
