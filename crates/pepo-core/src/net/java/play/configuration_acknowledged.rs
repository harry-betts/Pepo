#[allow(clippy::wildcard_imports)]
use super::*;

impl JavaClient {
    /// The server never starts a reconfiguration, so there is nothing a client could acknowledge (vanilla
    /// `handleConfigurationAcknowledged` disconnects it).
    pub fn handle_configuration_acknowledged(&self, player: &Player) {
        debug!(
            "Player {} acknowledged a configuration switch that was not asked for",
            player.gameprofile.name
        );
        self.try_kick(&TextComponent::translate_cross(
            "disconnect.packetError",
            "disconnect.packetError",
            [],
        ));
    }
}
