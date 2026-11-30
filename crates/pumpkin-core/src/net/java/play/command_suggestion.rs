#[allow(clippy::wildcard_imports)]
use super::*;

impl JavaClient {
    pub fn handle_command_suggestion(
        &self,
        player: &Arc<Player>,
        packet: &SCommandSuggestion<'_>,
        server: &Arc<Server>,
    ) {
        // Vanilla accepts the command with or without the leading slash.
        let offset = usize::from(packet.command.starts_with('/'));
        let Some(cmd) = &packet.command.get(offset..) else {
            return;
        };

        // No whitespace yet: the first word is being typed (vanilla completes the root commands, also for an empty line).
        let last_word_start = cmd
            .char_indices()
            .rfind(|(_, c)| c.is_whitespace())
            .map_or(-1_isize, |(i, _)| i as isize);

        let mut suggestions = server
            .command_dispatcher
            .load()
            .suggest(cmd, &player.get_command_source(server));
        // vanilla `ServerCommandSuggestionsProvider.limitSuggestionCount`: the first 1000 (sorted) suggestions only
        suggestions.truncate(1000);

        let response = CCommandSuggestions::new(
            packet.id,
            ((last_word_start + 1 + offset as isize) as i32).into(),
            ((cmd.len() as isize - last_word_start - 1) as i32).into(),
            suggestions.into(),
        );

        player.try_send_client_packet(&response);
    }
}
