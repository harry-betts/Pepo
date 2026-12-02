#[allow(clippy::wildcard_imports)]
use super::*;

impl PendingConnection {
    pub async fn handle_login_cookie_response(&mut self, packet: &SLoginCookieResponse<'_>) {
        debug!(
            "Received cookie_response[login]: key: \"{}\", payload_length: \"{:?}\"",
            packet.key,
            packet.payload.as_ref().map(|p| p.len())
        );
        // vanilla `handleCookieResponse` (login): the server sent no cookie request, so the client is disconnected
        self.kick(TextComponent::translate_cross(
            pumpkin_data::translation::java::MULTIPLAYER_DISCONNECT_UNEXPECTED_QUERY_RESPONSE,
            pumpkin_data::translation::java::MULTIPLAYER_DISCONNECT_UNEXPECTED_QUERY_RESPONSE,
            [],
        ))
        .await;
    }
}
