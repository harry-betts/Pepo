#[allow(clippy::wildcard_imports)]
use super::*;

impl JavaClient {
    /// Vanilla `handleTeleportToEntityPacket`: a spectator jumps to the entity with that UUID, in any level.
    pub fn handle_teleport_to_entity(
        &self,
        player: &Arc<Player>,
        packet: &STeleportToEntity,
        server: &Server,
    ) {
        if !player.is_spectator() {
            return;
        }

        let worlds = server.worlds.load();
        let target = worlds.iter().find_map(|world| {
            world
                .get_player_by_uuid(packet.target)
                .map(|p| p as Arc<dyn EntityBase>)
                .or_else(|| world.get_entity_by_uuid(packet.target))
                .map(|entity| (entity, world.clone()))
        });
        let Some((target, world)) = target else {
            return;
        };
        let target_entity = target.get_entity();
        let position = target_entity.pos.load();
        let yaw = target_entity.yaw.load();
        let pitch = target_entity.pitch.load();

        // `teleportTo(..., resetCamera = true)`
        if player.camera_target_id.load().is_some() {
            player.reset_camera();
        }
        EntityBase::teleport(&**player, position, Some(yaw), Some(pitch), world);
    }
}
