#[allow(clippy::wildcard_imports)]
use super::*;

impl JavaClient {
    pub async fn handle_chat_command(
        &self,
        player: &Arc<Player>,
        server: &Arc<Server>,
        command: &SChatCommand<'_>,
    ) {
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
                dispatcher.handle_command(
                    &player.get_command_source(server),
                    &command,
                );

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
}
