use pumpkin_data::{
    packet::{CURRENT_MC_VERSION, LOWEST_SUPPORTED_MC_VERSION},
    translation,
};
use pumpkin_protocol::{ConnectionState, java::server::handshake::SHandShake};
use pumpkin_util::{text::TextComponent, version::JavaMinecraftVersion};
use tracing::debug;

use crate::{net::java::pending::PendingConnection, server::Server};
use std::sync::Arc;

impl PendingConnection {
    pub async fn handle_handshake(&mut self, server: &Arc<Server>, handshake: SHandShake) {
        let version = handshake.protocol_version.0 as u32;
        self.server_address = handshake.server_address.to_string();
        self.version
            .store(JavaMinecraftVersion::from_protocol(version));

        debug!("Handshake: next state is {:?}", &handshake.next_state);
        self.connection_state.store(handshake.next_state);
        if handshake.next_state == ConnectionState::Transfer
            && !server.basic_config.accepts_transfers
        {
            self.kick(TextComponent::translate_cross(
                translation::java::MULTIPLAYER_DISCONNECT_TRANSFERS_DISABLED,
                translation::java::MULTIPLAYER_DISCONNECT_TRANSFERS_DISABLED,
                [],
            ))
            .await;
            return;
        }
        if self.connection_state.load() == ConnectionState::Status
            && !server.advanced_config.networking.java.enable_status
        {
            // Vanilla `repliesToStatus() == false`: the connection is closed with
            // `multiplayer.status.request_handled` (nothing is sent in the handshake/status state).
            self.kick(TextComponent::translate_cross(
                translation::java::MULTIPLAYER_STATUS_REQUEST_HANDLED,
                translation::java::MULTIPLAYER_STATUS_REQUEST_HANDLED,
                [],
            ))
            .await;
            return;
        }
        if self.connection_state.load() != ConnectionState::Status {
            let protocol = version;
            // A plugin translating this version (see `register_java_versions`) admits it.
            if server
                .plugin_manager
                .java_versions
                .admits_protocol(protocol)
            {
                return;
            }
            // Vanilla `ServerHandshakePacketListenerImpl.beginLogin`: a protocol below 754 (the first
            // snapshot protocol of the post-1.16.5 numbering) gets `outdated_client`, every other
            // mismatching protocol gets `incompatible` (the English texts are identical).
            if protocol < LOWEST_SUPPORTED_MC_VERSION.protocol_version() as u32
                || protocol > CURRENT_MC_VERSION.protocol_version() as u32
            {
                let key = if protocol < 754 {
                    translation::java::MULTIPLAYER_DISCONNECT_OUTDATED_CLIENT
                } else {
                    translation::java::MULTIPLAYER_DISCONNECT_INCOMPATIBLE
                };
                let bedrock = if protocol > CURRENT_MC_VERSION.protocol_version() as u32 {
                    translation::bedrock::DISCONNECTIONSCREEN_OUTDATEDSERVER
                } else {
                    translation::bedrock::DISCONNECTIONSCREEN_OUTDATEDCLIENT
                };
                self.kick(TextComponent::translate_cross(
                    key,
                    bedrock,
                    [TextComponent::text(CURRENT_MC_VERSION.to_string())],
                ))
                .await;
            }
        }
    }
}
