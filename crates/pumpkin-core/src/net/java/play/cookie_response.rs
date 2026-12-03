#[allow(clippy::wildcard_imports)]
use super::*;

impl JavaClient {
    pub fn handle_cookie_response(&self, packet: &SPCookieResponse<'_>) {
        debug!(
            "Received cookie_response[play]: key: \"{}\", payload_length: \"{:?}\"",
            packet.key,
            packet.payload.as_ref().map(|p| p.len())
        );
        // Vanilla `handleCookieResponse`: the server asked for no cookie. A plugin that did can consume the
        // response with a cancelled `PacketReceivedEvent`.
        self.try_kick(&TextComponent::translate_cross(
            translation::java::MULTIPLAYER_DISCONNECT_UNEXPECTED_QUERY_RESPONSE,
            translation::java::MULTIPLAYER_DISCONNECT_UNEXPECTED_QUERY_RESPONSE,
            [],
        ));
    }
}
