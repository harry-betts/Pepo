#[allow(clippy::wildcard_imports)]
use super::*;

impl JavaClient {
    pub fn handle_change_game_mode(
        &self,
        player: &Arc<Player>,
        change_game_mode: &SChangeGameMode,
    ) {
        if player.permission_lvl.load() < PermissionLvl::Two {
            warn!(
                "Player {} tried to change game mode to {} without required permissions",
                player.gameprofile.name,
                change_game_mode.game_mode.name()
            );
        } else if player.set_gamemode(change_game_mode.game_mode) {
            // vanilla `logGamemodeChange`: only for an actual change
            let gamemode_string = format!("gameMode.{}", change_game_mode.game_mode.name());
            player.send_system_message(&TextComponent::translate_cross(
                translation::java::COMMANDS_GAMEMODE_SUCCESS_SELF,
                translation::bedrock::COMMANDS_GAMEMODE_SUCCESS_SELF,
                [TextComponent::translate_cross(
                    gamemode_string.clone(),
                    gamemode_string,
                    [],
                )],
            ));
        }
    }
}
