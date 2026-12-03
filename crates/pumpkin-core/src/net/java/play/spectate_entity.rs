#[allow(clippy::wildcard_imports)]
use super::*;
use pumpkin_protocol::java::server::play::SSpectateEntity;
use pumpkin_util::GameMode;

impl JavaClient {
    pub fn handle_spectate_entity(&self, player: &Arc<Player>, packet: &SSpectateEntity) {
        if !player.has_client_loaded() {
            return;
        }
        player.update_last_action_time();

        if player.gamemode.load() != GameMode::Spectator {
            return;
        }

        let Some(target_id) = packet.target_entity_id() else {
            return;
        };

        let world = player.world();
        let target = world
            .get_player_by_id(target_id)
            .filter(|p| !p.is_spectator())
            .map(|p| p as Arc<dyn EntityBase>)
            .or_else(|| world.get_entity_by_id(target_id));
        // vanilla: inside the border, within reach and pickable (items and orbs are not)
        if let Some(target) = target
            && within_world_border(&world, &target.get_entity().block_pos.load())
            && player.can_interact_with_entity(target.as_ref(), 3.0)
            && target.get_entity().entity_type != &pumpkin_data::entity::EntityType::ITEM
            && target.get_entity().entity_type != &pumpkin_data::entity::EntityType::EXPERIENCE_ORB
        {
            let target_pos = target.get_entity().pos.load();
            let target_yaw = target.get_entity().yaw.load();
            let target_pitch = target.get_entity().pitch.load();
            let target_id = target.get_entity().entity_id;

            player.set_camera_entity_id(target_id);
            player.request_teleport(target_pos, target_yaw, target_pitch);
        }
    }
}
