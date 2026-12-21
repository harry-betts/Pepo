#[allow(clippy::wildcard_imports)]
use super::*;

impl JavaClient {
    pub fn handle_attack(&self, player: &Arc<Player>, attack: &SAttack, server: &Arc<Server>) {
        // spectators act through `ServerboundSpectatorActionPacket`
        if !player.has_client_loaded() || player.is_spectator() {
            return;
        }
        player.update_last_action_time();
        let entity_id = attack.entity_id;
        let player_entity = &player.get_entity();
        let world = player_entity.world.load_full();

        let config = &server.advanced_config.pvp;
        if !config.enabled {
            return;
        }

        if entity_id.0 == player.entity_id() {
            self.try_kick(&TextComponent::translate_cross(
                translation::java::MULTIPLAYER_DISCONNECT_INVALID_ENTITY_ATTACKED,
                translation::java::MULTIPLAYER_DISCONNECT_INVALID_ENTITY_ATTACKED,
                [],
            ));
            return;
        }

        let player_target = world.get_player_by_id(entity_id.0);
        let target: Option<Arc<dyn EntityBase>> = player_target
            .as_ref()
            .map(|p| Arc::clone(p) as Arc<dyn EntityBase>)
            .or_else(|| world.get_entity_by_id(entity_id.0));
        // vanilla `handleAttack`: an entity id that is not (or no longer) in the level is ignored (a mob that died or
        // despawned while the client's attack packet was on its way); only attacking an item, an experience orb or an
        // arrow kicks (`invalid_entity_attacked`)
        let Some(target) = target else {
            return;
        };
        if !within_world_border(&world, &target.get_entity().block_pos.load()) {
            return;
        }
        let target_type = target.get_entity().entity_type;
        // arrows are only attackable when tagged `redirectable_projectile`
        if target_type == &pumpkin_data::entity::EntityType::ITEM
            || target_type == &pumpkin_data::entity::EntityType::EXPERIENCE_ORB
            || target_type == &pumpkin_data::entity::EntityType::ARROW
            || target_type == &pumpkin_data::entity::EntityType::SPECTRAL_ARROW
            || target_type == &pumpkin_data::entity::EntityType::TRIDENT
        {
            self.try_kick(&TextComponent::translate_cross(
                translation::java::MULTIPLAYER_DISCONNECT_INVALID_ENTITY_ATTACKED,
                translation::java::MULTIPLAYER_DISCONNECT_INVALID_ENTITY_ATTACKED,
                [],
            ));
            return;
        }
        if !player.can_interact_with_entity(target.as_ref(), 3.0) {
            if crate::parity_trace() {
                crate::trace_line(format_args!(
                    "[PARITY_TRACE attack] {} -> id={entity_id:?} out of reach (player {:?} target {:?})",
                    player.gameprofile.name,
                    player_entity.pos.load(),
                    target.get_entity().pos.load()
                ));
            }
            return;
        }
        // vanilla `handleAttack`: a piercing weapon (spear) is used through the jab action, the attack packet does nothing
        if player
            .inventory()
            .held_item()
            .get_data_component::<pumpkin_data::data_component_impl::PiercingWeaponImpl>()
            .is_some()
        {
            return;
        }
        if let Some(player_victim) = &player_target {
            if player_victim.living_entity.health.load() <= 0.0 {
                return;
            }
            // Vanilla `ServerPlayer.canHarmPlayer`: with the `pvp` rule off the hit fails and plays the no-damage sound.
            if !world.level_info.load().game_rules.pvp {
                world.play_sound(
                    Sound::EntityPlayerAttackNodamage,
                    SoundCategory::Players,
                    &player.position(),
                );
                return;
            }
            if config.protect_creative && player_victim.gamemode.load() == GameMode::Creative {
                world.play_sound(
                    Sound::EntityPlayerAttackNodamage,
                    SoundCategory::Players,
                    &player_victim.position(),
                );
                return;
            }
        }
        player.attack(&target);
    }
}
