#[allow(clippy::wildcard_imports)]
use super::*;

impl JavaClient {
    pub fn handle_player_input(
        &self,
        player: &Arc<Player>,
        input: &SPlayerInput,
        server: &Arc<Server>,
    ) {
        if player.has_client_loaded() {
            player.update_last_action_time();
        }
        player.apply_client_input(server, input.input);
    }
}
