//! Light updates of changed chunks (vanilla `ChunkHolder.broadcastChanges` light branch).

use pumpkin_protocol::java::client::play::CLightUpdate;
use pumpkin_util::math::vector2::Vector2;

use super::World;
use crate::net::ClientPlatform;
use crate::net::java::ChunkLightExt;

impl World {
    /// Sends a light update for every chunk whose light changed since the last call, to the players that hold the chunk
    /// on the border of their view only (vanilla `getPlayers(pos, true)`: `isChunkOnTrackedBorder`). A client relights the
    /// chunks it has every neighbour of by itself; for a border chunk it cannot, so the server sends the values.
    /// Runs before the block changes are flushed, like vanilla (light packet first, then the section updates).
    pub fn broadcast_light_changes(&self) {
        let changed = self.level.light_engine.take_changed_chunks();
        if changed.is_empty() {
            return;
        }
        let players = self.players.load();
        if players.is_empty() {
            return;
        }
        for (cx, cz) in changed {
            // the light data layout depends on the protocol version (pre-1.18 masks)
            let mut packet: Option<(pumpkin_util::version::JavaMinecraftVersion, CLightUpdate)> =
                None;
            for player in players.iter() {
                let ClientPlatform::Java(java) = player.client.as_ref() else {
                    continue;
                };
                let view = player.watched_section.load();
                if !view.is_within_distance(cx, cz) {
                    continue;
                }
                let on_border = (-1..=1).any(|dx| {
                    (-1..=1)
                        .any(|dz| (dx, dz) != (0, 0) && !view.is_within_distance(cx + dx, cz + dz))
                });
                if !on_border {
                    continue;
                }
                let version = java.version.load();
                if packet.as_ref().is_none_or(|(v, _)| *v != version) {
                    let Some(chunk) = self
                        .level
                        .loaded_chunks
                        .get(&Vector2::new(cx, cz))
                        .map(|c| c.value().clone())
                    else {
                        break;
                    };
                    let Ok(p) = CLightUpdate::from_chunk(&chunk, version) else {
                        break;
                    };
                    packet = Some((version, p));
                }
                if let Some((_, p)) = &packet {
                    player.try_send_client_packet(p);
                }
            }
        }
    }
}
