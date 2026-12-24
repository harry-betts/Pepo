use super::super::log_excerpt;
#[allow(clippy::wildcard_imports)]
use super::*;

/// Longest emote id (a UUID) and platform id passed on, in bytes.
const MAX_EMOTE_FIELD_LENGTH: usize = 64;

const fn emote_fields_fit(emote_id: &str, platform_id: &str) -> bool {
    emote_id.len() <= MAX_EMOTE_FIELD_LENGTH && platform_id.len() <= MAX_EMOTE_FIELD_LENGTH
}

impl BedrockClient {
    pub fn handle_emote(&self, player: &Arc<Player>, packet: SEmote<'_>) {
        if !player.has_client_loaded()
            || !emote_fields_fit(&packet.emote_id, &packet.platform_id)
            || !self.emote_limiter.check_packet()
        {
            return;
        }

        tracing::debug!(
            "handle_emote: player={} emote={}",
            player.gameprofile.name,
            log_excerpt(&packet.emote_id)
        );

        let entity = &player.living_entity.entity;
        let world = entity.world.load();

        let mut broadcast_packet = packet;
        broadcast_packet.actor_runtime_id = VarULong(entity.entity_id as u64);
        // The XUID of the login, whatever the client claims
        broadcast_packet.xuid = self.xuid.get().cloned().unwrap_or_default().into();
        broadcast_packet.flags |= pumpkin_protocol::bedrock::server::emote::EMOTE_FLAG_SERVER_SIDE;

        world.broadcast_packet_except_editioned(
            &[player.gameprofile.id],
            // Fallback for Java? Or just ignore
            &CSwingArm::new(VarInt(entity.entity_id), false),
            &broadcast_packet,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_short_emote_fields_are_passed_on() {
        assert!(emote_fields_fit("4c8ae710-df2e-47cd-814d-cc7bf21a3d67", ""));
        assert!(!emote_fields_fit(&"a".repeat(32_000), ""));
        assert!(!emote_fields_fit("", &"a".repeat(32_000)));
    }
}
