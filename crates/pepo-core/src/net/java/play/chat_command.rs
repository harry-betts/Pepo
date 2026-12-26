#[allow(clippy::wildcard_imports)]
use super::*;

/// The signing data of a `chat_command_signed` packet, owned so it can move into the command task.
pub struct SignedCommandData {
    pub timestamp: i64,
    pub salt: i64,
    pub argument_signatures: Vec<(String, Vec<u8>)>,
    pub message_count: i32,
    pub acknowledged: Vec<u8>,
    pub checksum: u8,
}

/// Vanilla `ServerboundChatCommandPacket`: a command has at most 256 characters (UTF-16 units, as `readUtf` counts).
const MAX_CHAT_COMMAND_LENGTH: usize = 256;

/// Whether `command` is longer than a client may send.
fn chat_command_too_long(command: &str) -> bool {
    command.len() > MAX_CHAT_COMMAND_LENGTH
        && command.encode_utf16().count() > MAX_CHAT_COMMAND_LENGTH
}

impl JavaClient {
    pub async fn handle_chat_command(
        &self,
        player: &Arc<Player>,
        server: &Arc<Server>,
        command: &SChatCommand<'_>,
    ) {
        self.handle_chat_command_signed(player, server, command, None)
            .await;
    }

    /// Vanilla `handleSignedChatCommand`: with signed chat on (`allow_chat_reports`) the `lastSeenMessages` update and the
    /// signature of every signable (`message` type) argument are verified before the command runs, and the verified messages
    /// are handed to `/msg` `/say` `/me` `/teammsg` as signed `player_chat` lines. Without it the command runs unsigned.
    #[allow(clippy::too_many_lines)]
    pub async fn handle_chat_command_signed(
        &self,
        player: &Arc<Player>,
        server: &Arc<Server>,
        command: &SChatCommand<'_>,
        signed: Option<SignedCommandData>,
    ) {
        // vanilla's `ServerboundChatCommandPacket` codec reads the command with `readUtf(256)`: a longer one is a decoder
        // error, which disconnects
        if chat_command_too_long(command.command) {
            self.try_kick(&TextComponent::translate_cross(
                translation::java::DISCONNECT_GENERICREASON,
                translation::java::DISCONNECT_GENERICREASON,
                [TextComponent::text(
                    "Internal Exception: io.netty.handler.codec.DecoderException: Failed to decode packet 'serverbound/minecraft:chat_command'",
                )],
            ));
            return;
        }
        // vanilla `tryHandleChat` (shared by `handleChat` and `handleChatCommand`): a command with a section sign, a
        // control character below space or DEL is an `illegal_characters` kick before anything else happens
        if command
            .command
            .chars()
            .any(|c| c == '§' || c < ' ' || c == '\x7F')
        {
            self.try_kick(&TextComponent::translate_cross(
                translation::java::MULTIPLAYER_DISCONNECT_ILLEGAL_CHARACTERS,
                translation::java::MULTIPLAYER_DISCONNECT_ILLEGAL_CHARACTERS,
                [],
            ));
            return;
        }
        if self.refuses_hidden_chat(player) {
            return;
        }
        player.update_last_action_time();
        let mut signed_arguments = None;
        if let Some(signed) = signed.filter(|_| server.basic_config.allow_chat_reports) {
            match self.verify_signed_command(player, server, command.command, &signed) {
                Ok(arguments) => signed_arguments = Some(arguments),
                Err(err) => {
                    self.report_chat_error(player, &err).await;
                    return;
                }
            }
        }
        if player.check_chat_spam(server, crate::entity::player::SpamType::Command) {
            return;
        }
        // Keep a leading slash: a client typing `//wand` (WorldEdit style) sends `/wand`, and the
        // dispatcher decides itself whether that slash belongs to the command name or is a prefix.
        let command_str = command.command;
        send_cancellable! {{
            server;
            PlayerCommandSendEvent {
                player: player.clone(),
                command: command_str.to_string(),
                cancelled: false
            };

            'after: {
                let command = event.command;
                let dispatcher = server.command_dispatcher.load();
                *player
                    .signed_command_arguments
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = signed_arguments;
                dispatcher.handle_command(
                    &player.get_command_source(server),
                    &command,
                );
                *player
                    .signed_command_arguments
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = None;

                if server.advanced_config.commands.log_console {
                    info!(
                        "Player ({}): executed command /{}",
                        player.gameprofile.name,
                        command
                    );
                }
            }
        }}
    }

    /// Vanilla `collectSignedArguments`: the last seen update, then each signable argument of the parsed command against its
    /// signature (the chain advances once per argument, whether or not the command later succeeds).
    #[expect(clippy::unused_self, reason = "the signature matches its siblings")]
    fn verify_signed_command(
        &self,
        player: &Arc<Player>,
        server: &Arc<Server>,
        command: &str,
        signed: &SignedCommandData,
    ) -> Result<crate::entity::player::SignedCommandArguments, ChatError> {
        let last_seen = Self::apply_last_seen(
            player,
            signed.message_count,
            &signed.acknowledged,
            signed.checksum,
        )?;
        // the dispatcher strips one leading slash like `handle_command` does
        let command = command.strip_prefix('/').unwrap_or(command);
        let dispatcher = server.command_dispatcher.load();
        let source = player.get_command_source(server);
        let parsed = dispatcher.parse_input(command, &source);
        let signable = parsed.context.signable_arguments(command, &|argument| {
            matches!(
                argument.client_side_parser(),
                pepo_protocol::java::client::play::ArgumentType::Message
            )
        });
        let mut arguments = crate::entity::player::SignedCommandArguments::default();
        for (name, text) in signable {
            let signature = signed
                .argument_signatures
                .iter()
                .find(|(n, _)| *n == name)
                .map(|(_, s)| s.as_slice());
            let index = Self::decode_signed_chain(
                player,
                &text,
                signed.timestamp,
                signed.salt,
                signature,
                &last_seen,
                server.basic_config.enforce_secure_profile,
            )?;
            let session_id = player
                .chat_session
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .session_id;
            let message = crate::net::chat::PlayerChatMessage::new(
                crate::net::chat::SignedMessageLink::new(index, player.gameprofile.id, session_id),
                signature.map(Into::into),
                crate::net::chat::SignedMessageBody::new(
                    text.clone(),
                    signed.timestamp,
                    signed.salt,
                    last_seen.clone(),
                ),
                None,
                crate::net::chat::FilterMask::PassThrough,
            );
            arguments.insert(name, (text, message));
        }
        Ok(arguments)
    }
}

#[cfg(test)]
mod tests {
    use pepo_protocol::{ClientPacket, ServerPacket, java::server::play::SChatCommand};
    use pepo_util::version::JavaMinecraftVersion;

    use super::chat_command_too_long;

    #[test]
    fn a_command_has_at_most_256_characters() {
        assert!(!chat_command_too_long(""));
        assert!(!chat_command_too_long(&"a".repeat(256)));
        assert!(chat_command_too_long(&"a".repeat(257)));
        // counted in UTF-16 units, as vanilla does: 256 two-byte characters are fine
        assert!(!chat_command_too_long(&"\u{e9}".repeat(256)));
        assert!(chat_command_too_long(&"\u{e9}".repeat(257)));
        // a character outside the basic plane is two units
        assert!(!chat_command_too_long(&"\u{1f600}".repeat(128)));
        assert!(chat_command_too_long(&"\u{1f600}".repeat(129)));
    }

    /// The packet reader itself lets a longer command through, so the handler has to refuse it.
    #[test]
    fn the_packet_reader_does_not_limit_the_command() {
        let version = JavaMinecraftVersion::V_26_4;
        let long = "a".repeat(300);
        let mut bytes = Vec::new();
        SChatCommand { command: &long }
            .write_packet_data(&mut bytes, &version)
            .unwrap();
        let read = SChatCommand::read(&mut &bytes[..], &version).unwrap();
        assert_eq!(read.command.len(), 300);
        assert!(chat_command_too_long(read.command));
    }
}
