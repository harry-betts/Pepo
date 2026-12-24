#[allow(clippy::wildcard_imports)]
use super::*;
use pumpkin_data::entity::EntityType;
use pumpkin_util::math::vector3::Vector3;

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

        let player_target = world.get_player_by_id(entity_id.0);
        let target: Option<Arc<dyn EntityBase>> = player_target
            .as_ref()
            .map(|p| Arc::clone(p) as Arc<dyn EntityBase>)
            .or_else(|| world.get_entity_by_id(entity_id.0));
        // vanilla `handleAttack`: an entity id that is not (or no longer) in the level is ignored (a mob that died or
        // despawned while the client's attack packet was on its way)
        let Some(target) = target else {
            return;
        };
        if !within_world_border(&world, &target.get_entity().block_pos.load()) {
            return;
        }
        let in_reach = player.can_interact_with_entity(target.as_ref(), 3.0);
        if !in_reach && crate::parity_trace() {
            crate::trace_line(format_args!(
                "[PARITY_TRACE attack] {} -> id={entity_id:?} out of reach (player {:?} target {:?})",
                player.gameprofile.name,
                player_entity.pos.load(),
                target.get_entity().pos.load()
            ));
        }
        match check_attack(player, server, target.as_ref(), in_reach) {
            AttackCheck::Allow => {}
            AttackCheck::Ignore => return,
            AttackCheck::Kick => {
                self.kick_invalid_attack();
                return;
            }
            AttackCheck::NoDamage(position) => {
                world.play_sound(
                    Sound::EntityPlayerAttackNodamage,
                    SoundCategory::Players,
                    &position,
                );
                return;
            }
        }
        player.attack(&target);
    }

    pub(super) fn kick_invalid_attack(&self) {
        self.try_kick(&TextComponent::translate_cross(
            translation::java::MULTIPLAYER_DISCONNECT_INVALID_ENTITY_ATTACKED,
            translation::java::MULTIPLAYER_DISCONNECT_INVALID_ENTITY_ATTACKED,
            [],
        ));
    }
}

/// What becomes of a player's attack on an entity.
#[derive(Debug, PartialEq)]
pub(crate) enum AttackCheck {
    Allow,
    Ignore,
    /// The client attacked something no real client attacks.
    Kick,
    /// The hit fails with the no-damage sound at this position.
    NoDamage(Vector3<f64>),
}

struct AttackFacts {
    pvp_enabled: bool,
    is_self: bool,
    target_type: &'static EntityType,
    in_reach: bool,
    piercing_weapon: bool,
    /// Health, game mode and position of a player target.
    victim: Option<(f32, GameMode, Vector3<f64>)>,
    attacker_position: Vector3<f64>,
    pvp_rule: bool,
    protect_creative: bool,
}

/// The checks every attack packet passes, whichever client sent it.
pub(crate) fn check_attack(
    player: &Player,
    server: &Server,
    target: &dyn EntityBase,
    in_reach: bool,
) -> AttackCheck {
    let config = &server.advanced_config.pvp;
    let target_entity = target.get_entity();
    decide_attack(&AttackFacts {
        pvp_enabled: config.enabled,
        is_self: target_entity.entity_id == player.entity_id(),
        target_type: target_entity.entity_type,
        in_reach,
        piercing_weapon: player
            .inventory()
            .held_item()
            .get_data_component::<pumpkin_data::data_component_impl::PiercingWeaponImpl>()
            .is_some(),
        victim: target.get_player().map(|victim| {
            (
                victim.living_entity.health.load(),
                victim.gamemode.load(),
                victim.position(),
            )
        }),
        attacker_position: player.position(),
        pvp_rule: player.world().level_info.load().game_rules.pvp,
        protect_creative: config.protect_creative,
    })
}

fn decide_attack(facts: &AttackFacts) -> AttackCheck {
    if !facts.pvp_enabled {
        return AttackCheck::Ignore;
    }
    // arrows are only attackable when tagged `redirectable_projectile`
    if facts.is_self
        || [
            &EntityType::ITEM,
            &EntityType::EXPERIENCE_ORB,
            &EntityType::ARROW,
            &EntityType::SPECTRAL_ARROW,
            &EntityType::TRIDENT,
        ]
        .contains(&facts.target_type)
    {
        return AttackCheck::Kick;
    }
    // vanilla `handleAttack`: a piercing weapon (spear) is used through the jab action
    if !facts.in_reach || facts.piercing_weapon {
        return AttackCheck::Ignore;
    }
    if let Some((health, gamemode, position)) = facts.victim {
        if health <= 0.0 {
            return AttackCheck::Ignore;
        }
        // Vanilla `ServerPlayer.canHarmPlayer`: with the `pvp` rule off the hit fails
        if !facts.pvp_rule {
            return AttackCheck::NoDamage(facts.attacker_position);
        }
        if facts.protect_creative && gamemode == GameMode::Creative {
            return AttackCheck::NoDamage(position);
        }
    }
    AttackCheck::Allow
}

#[cfg(test)]
mod attack_check_tests {
    use super::*;

    fn facts(target_type: &'static EntityType) -> AttackFacts {
        AttackFacts {
            pvp_enabled: true,
            is_self: false,
            target_type,
            in_reach: true,
            piercing_weapon: false,
            victim: None,
            attacker_position: Vector3::new(0.0, 0.0, 0.0),
            pvp_rule: true,
            protect_creative: true,
        }
    }

    #[test]
    fn attacks_are_gated() {
        assert_eq!(
            decide_attack(&facts(&EntityType::ZOMBIE)),
            AttackCheck::Allow
        );
        assert_eq!(decide_attack(&facts(&EntityType::ITEM)), AttackCheck::Kick);
        let mut own = facts(&EntityType::PLAYER);
        own.is_self = true;
        assert_eq!(decide_attack(&own), AttackCheck::Kick);

        let victim_at = Vector3::new(1.0, 0.0, 0.0);
        let mut player = facts(&EntityType::PLAYER);
        player.victim = Some((20.0, GameMode::Creative, victim_at));
        assert_eq!(decide_attack(&player), AttackCheck::NoDamage(victim_at));
        player.victim = Some((20.0, GameMode::Survival, victim_at));
        player.pvp_rule = false;
        assert_eq!(
            decide_attack(&player),
            AttackCheck::NoDamage(player.attacker_position)
        );
        player.pvp_enabled = false;
        assert_eq!(decide_attack(&player), AttackCheck::Ignore);
    }
}
