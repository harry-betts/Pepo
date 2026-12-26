use std::sync::Arc;
use std::sync::atomic::Ordering;

use pepo_data::translation;
use pepo_protocol::bedrock::client::CMovePlayer;
use pepo_protocol::java::client::play::{
    CEntityPositionSync, CPlayerPosition, CSetCamera, CUpdateEntityPos, CUpdateEntityPosRot,
    CUpdateEntityRot,
};
use pepo_protocol::java::server::play::SPlayerInput;
use pepo_util::GameMode;
use pepo_util::math::{vector3::Vector3, wrap_degrees};
use pepo_util::text::TextComponent;

use crate::entity::EntityBase;
use crate::net::{ClientPlatform, DisconnectReason};
use crate::plugin::player::player_input::PlayerInputEvent;
use crate::plugin::player::player_move::PlayerMoveEvent;
use crate::plugin::player::player_toggle_flight_event::PlayerToggleFlightEvent;
use crate::plugin::player::player_toggle_sneak_event::PlayerToggleSneakEvent;
use crate::plugin::player::player_toggle_sprint_event::PlayerToggleSprintEvent;
use crate::server::Server;
use crate::world::chunker;

use super::Player;
use super::statistics::{self, StatisticCategory};

/// One client move this tick, from Java `ServerboundMovePlayerPacket` or Bedrock `PlayerAuthInput`.
#[derive(Clone, Copy)]
pub struct ClientMove {
    pub position: Option<Vector3<f64>>,
    pub yaw: Option<f32>,
    pub pitch: Option<f32>,
    pub head_yaw: Option<f32>,
    pub on_ground: bool,
    pub horizontal_collision: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ClientMoveOutcome {
    Applied,
    Rejected,
    Ignored,
}

impl Player {
    const fn clamp_horizontal(pos: f64) -> f64 {
        pos.clamp(-3.0E7, 3.0E7)
    }

    const fn clamp_vertical(pos: f64) -> f64 {
        pos.clamp(-2.0E7, 2.0E7)
    }

    fn packed_rot(degrees: f32) -> u8 {
        (degrees * 256.0 / 360.0).rem_euclid(256.0) as u8
    }

    /// Vanilla `ServerGamePacketListenerImpl.handlePlayerInput`
    pub fn apply_client_input(&self, server: &Arc<Server>, input: i8) {
        let Some(player) = self.world().get_player_by_uuid(self.gameprofile.id) else {
            return;
        };
        let mut input_event = PlayerInputEvent::new(player.clone(), format!("{input:b}"));
        server
            .plugin_manager
            .fire_blocking(server, &mut input_event);
        if input_event.cancelled {
            return;
        }

        self.last_input.store(input, Ordering::Relaxed);
        // vanilla `handlePlayerInput`: the shift flag is only applied once the client reported loaded
        if !self.has_client_loaded() {
            return;
        }

        let sneak = input & SPlayerInput::SNEAK != 0;
        if sneak
            && self.gamemode.load() == GameMode::Spectator
            && self.camera_target_id.load().is_some()
        {
            self.camera_target_id.store(None);
            self.try_send_client_packet(&CSetCamera::new(self.entity_id().into()));
        }

        let entity = self.get_entity();
        if entity.is_sneaking() != sneak {
            send_cancellable_blocking! {{
                server;
                PlayerToggleSneakEvent::new(player, sneak);
                'after: {
                    entity.set_sneaking(event.is_sneaking);
                    // vanilla applies the pose in the same connection tick as the input, so flag and pose reach trackers together
                    self.update_player_pose();
                    if event.is_sneaking {
                        dismount_if_riding(entity);
                    }
                }
            }}
        } else if sneak {
            dismount_if_riding(entity);
        }
    }

    /// Vanilla `ServerboundPlayerCommandPacket` start/stop sprinting
    pub fn apply_sprint_input(&self, server: &Arc<Server>, sprinting: bool) {
        if self.get_entity().is_sprinting() == sprinting {
            return;
        }
        let Some(player) = self.world().get_player_by_uuid(self.gameprofile.id) else {
            return;
        };
        send_cancellable_blocking! {{
            server;
            PlayerToggleSprintEvent::new(player, sprinting);
            'after: {
                self.set_sprinting(event.is_sprinting);
                self.update_player_pose();
            }
        }}
    }

    /// Vanilla `ServerboundPlayerAbilitiesPacket` flying bit
    pub fn apply_flight_input(&self, server: &Arc<Server>, flying: bool) {
        let (is_flying, allow_flying) = {
            let abilities = self
                .abilities
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            (abilities.flying, abilities.allow_flying)
        };
        let new_flying = flying && allow_flying;
        if is_flying == new_flying {
            return;
        }
        let Some(player) = self.world().get_player_by_uuid(self.gameprofile.id) else {
            return;
        };
        send_cancellable_blocking! {{
            server;
            PlayerToggleFlightEvent::new(player, new_flying);
            'after: {
                if event.is_flying {
                    self.living_entity.fall_distance.store(0.0);
                }
                self.abilities.lock().unwrap_or_else(std::sync::PoisonError::into_inner).flying = event.is_flying;
                self.send_abilities_update();
            }
            'cancelled: {
                self.send_abilities_update();
            }
        }}
    }

    /// Snap the client back. Vanilla `ServerGamePacketListenerImpl.teleport` used when a move is refused.
    pub fn reject_client_move(&self) {
        let entity = self.get_entity();
        let position = entity.pos.load();
        let teleport_id = self.teleport_id_count.fetch_add(1, Ordering::Relaxed) + 1;
        if !matches!(
            self.client.as_ref(),
            ClientPlatform::Java(c)
                if c.version.load() < pepo_util::version::JavaMinecraftVersion::V_1_9
        ) {
            *self
                .awaiting_teleport
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) =
                Some((teleport_id.into(), position));
        }
        match self.client.as_ref() {
            ClientPlatform::Java(_) => {
                self.try_send_client_packet(&CPlayerPosition::new(
                    teleport_id.into(),
                    position,
                    Vector3::new(0.0, 0.0, 0.0),
                    entity.yaw.load(),
                    entity.pitch.load(),
                    Vec::new(),
                ));
            }
            ClientPlatform::Bedrock(client) => {
                self.send_bedrock_teleport(client);
            }
        }
    }

    /// Vanilla `handlePlayerPositionChange`. Does not write `Entity.velocity`; that stays server
    /// owned (`deltaMovement`). Client motion this tick is `Entity.movement`.
    #[allow(clippy::too_many_lines)]
    pub fn apply_client_move(
        &self,
        server: &Arc<Server>,
        requested: ClientMove,
    ) -> ClientMoveOutcome {
        if !self.has_client_loaded() {
            return ClientMoveOutcome::Ignored;
        }

        // Vanilla 26.4 `containsInvalidValues`: only NaN makes a position invalid (an infinite coordinate is clamped to
        // the world limit below and then refused as "moved too quickly"); the rotation must be finite.
        if requested
            .position
            .is_some_and(|p| p.x.is_nan() || p.y.is_nan() || p.z.is_nan())
            || requested.yaw.is_some_and(|yaw| !yaw.is_finite())
            || requested.pitch.is_some_and(|pitch| !pitch.is_finite())
            || requested.head_yaw.is_some_and(|yaw| !yaw.is_finite())
        {
            self.kick_invalid_movement();
            return ClientMoveOutcome::Rejected;
        }

        // Vanilla `absSnapRotationTo` while awaiting a teleport: look only.
        let pending = self
            .awaiting_teleport
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
            .map(|(_, position)| *position);
        let now = self.tick_counter.load(Ordering::Relaxed);
        if let Some(position) = pending {
            // vanilla `updateAwaitingTeleport`: a move packet that comes more than 20 ticks after the last teleport /
            // accepted move repeats the teleport (new id) instead of being applied
            if now - self.awaiting_teleport_time.load(Ordering::Relaxed) > 20 {
                self.awaiting_teleport_time.store(now, Ordering::Relaxed);
                let entity = self.get_entity();
                self.request_teleport(position, entity.yaw.load(), entity.pitch.load());
            }
            // vanilla `absSnapRotationTo`: the tracker reports the new rotation with the next sendChanges
            self.apply_look(requested);
            return ClientMoveOutcome::Ignored;
        }
        self.awaiting_teleport_time.store(now, Ordering::Relaxed);

        let entity = self.get_entity();
        let last_pos = entity.pos.load();
        let mut target = requested.position.map(|pos| {
            Vector3::new(
                Self::clamp_horizontal(pos.x),
                Self::clamp_vertical(pos.y),
                Self::clamp_horizontal(pos.z),
            )
        });

        if self.is_movement_locked.load(Ordering::Relaxed) {
            self.apply_and_broadcast_look(requested);
            self.reject_client_move();
            return ClientMoveOutcome::Rejected;
        }

        if entity.has_vehicle() {
            // Vanilla passenger: rotation only, keep the vehicle's position.
            entity.on_ground.store(false, Ordering::Relaxed);
            entity.horizontal_collision.store(false, Ordering::Relaxed);
            self.apply_and_broadcast_look(requested);
            entity.movement.store(Vector3::default());
            return ClientMoveOutcome::Applied;
        }

        if self.is_sleeping()
            && let Some(pos) = target
            // vanilla `handlePlayerPositionChange`: measured from `firstGood` (position at the start of the tick), so a
            // reply sent from the pre-sleep position in the tick the player went to bed is teleported back again
            && (pos - self.first_good_pos.load()).length_squared() > 1.0
        {
            self.reject_client_move();
            return ClientMoveOutcome::Rejected;
        }

        // vanilla `receivedMovePacketCount - knownMovePacketCount`
        let packets = if server.tick_rate_manager.is_frozen_or_stepped() {
            0
        } else {
            self.move_packets_this_tick.fetch_add(1, Ordering::Relaxed) + 1
        };

        // Vanilla `handleMovePlayer`: "moved too quickly" and a move into a block it was not in before are
        // refused with a teleport back to the last accepted position.
        // Vanilla `shouldCheckPlayerMovement` gates only the "moved too quickly" test: the `player_movement_check` rule,
        // and for a gliding player also the `elytra_movement_check` rule. The new-collision test always runs.
        let check_movement = {
            let level_info = server.level_info.load();
            level_info.game_rules.player_movement_check
                && (!entity.is_fall_flying() || level_info.game_rules.elytra_movement_check)
        };
        if let Some(pos) = target
            && pos != last_pos
            && !self.is_spectator()
        {
            // from the start of the tick, not from the last packet, against the server's own
            // velocity, never the client's previous move
            let moved_sq = (pos - self.first_good_pos.load()).length_squared();
            // Vanilla only runs the speed check while the tick rate manager runs normally (not while frozen). Packets
            // are handled when they arrive here, not in the tick, so `runs_normally` is stale right after a step:
            // a frozen server never checks.
            let too_quick = check_movement
                && !server.tick_rate_manager.is_frozen_or_stepped()
                && moved_too_quickly(
                    moved_sq,
                    entity.velocity.load().length_squared(),
                    entity.is_fall_flying(),
                    packets,
                );
            if too_quick
                || self.moves_into_new_collision(last_pos, pos)
                || (!self.is_creative() && self.moves_past_world_border(last_pos, pos))
            {
                self.reject_client_move();
                return ClientMoveOutcome::Rejected;
            }
        }

        if let Some(pos) = target
            && pos != last_pos
        {
            let Some(player) = self.world().get_player_by_uuid(self.gameprofile.id) else {
                return ClientMoveOutcome::Ignored;
            };
            let mut cancelled = false;
            send_cancellable_blocking! {{
                server;
                PlayerMoveEvent::new(player, last_pos, pos);
                'after: {
                    target = Some(event.to);
                }
                'cancelled: {
                    cancelled = true;
                }
            }}
            if cancelled {
                self.reject_client_move();
                return ClientMoveOutcome::Rejected;
            }
        }

        let pos = target.unwrap_or(last_pos);
        // Vanilla `Entity.move`: a long fall (move of at least a block) through a fall-damage-resetting block or water
        // resets the fall distance even when the move ends past it (landing in water in one packet).
        {
            let travel = pos - last_pos;
            if self.living_entity.fall_distance.load() != 0.0 && travel.length_squared() >= 1.0 {
                let reach = travel.length().min(8.0);
                let end = last_pos + travel.normalize() * reach;
                let hit = self.world().clip(&pepo_world::clip::ClipContext::new(
                    last_pos,
                    end,
                    pepo_world::clip::ClipBlock::FallDamageResetting,
                    pepo_world::clip::ClipFluid::Water,
                ));
                if hit.is_hit() {
                    self.living_entity.fall_distance.store(0.0);
                }
            }
        }
        let was_on_ground = entity.on_ground.load(Ordering::Relaxed);
        entity.set_pos(pos);
        // vanilla `handleMovePlayer` applies the packet's `onGround` before `checkMovementStatistics`: the move that leaves
        // the ground is an airborne (`fly_one_cm`) move
        entity
            .on_ground
            .store(requested.on_ground, Ordering::Relaxed);

        // vanilla `doCheckFallDamage` -> `LivingEntity.checkFallDamage` refreshes the fluid state (`updateFluidInteraction`)
        // at the new position before `checkMovementStatistics` reads `isInWater`
        if !entity.touching_water.load(Ordering::Relaxed)
            && !self.is_flying()
            && self.living_entity.health.load() > 0.0
        {
            let _ = entity.update_fluid_interaction(self);
        }

        let delta = Vector3::new(pos.x - last_pos.x, pos.y - last_pos.y, pos.z - last_pos.z);
        // Vanilla `checkMovementStatistics`: `Math.round(distance * 100)`; walking, sneaking, sprinting and wading use the
        // horizontal distance, climbing only the upward one, swimming / diving / gliding the full 3D distance.
        // (under half a centimetre in total nothing rounds up)
        if last_pos.squared_distance_to_vec(&pos) >= 0.000_025 {
            let stat = self.get_movement_statistic();
            let distance = match stat {
                statistics::CustomStatistic::WalkOneCm
                | statistics::CustomStatistic::CrouchOneCm
                | statistics::CustomStatistic::SprintOneCm
                | statistics::CustomStatistic::WalkOnWaterOneCm
                | statistics::CustomStatistic::FlyOneCm => delta.x.hypot(delta.z),
                statistics::CustomStatistic::ClimbOneCm => delta.y.max(0.0),
                _ => last_pos.squared_distance_to_vec(&pos).sqrt(),
            };
            let cm = (distance * 100.0).round() as i32;
            // vanilla: an airborne move counts as `fly_one_cm` only above 25 cm
            let min_cm = if matches!(stat, statistics::CustomStatistic::FlyOneCm) {
                25
            } else {
                0
            };
            if cm > min_cm {
                self.increment_stat(StatisticCategory::Custom, stat as i32, cm);
            }
        }

        // Vanilla `onGround && !isOnGround && movedUpwards` -> `jumpFromGround`
        if was_on_ground && !requested.on_ground && delta.y > 0.0 {
            self.jump();
        }

        entity
            .on_ground
            .store(requested.on_ground, Ordering::Relaxed);
        entity
            .horizontal_collision
            .store(requested.horizontal_collision, Ordering::Relaxed);
        if requested.on_ground && entity.is_fall_flying() && self.glide_stop_allowed() {
            entity.set_fall_flying(false);
        }

        let pos_changed = delta.length_squared() > 0.0;
        let rot_changed = self.look_changed(requested);
        self.apply_look(requested);

        if pos_changed || rot_changed {
            self.broadcast_client_move(
                last_pos,
                pos,
                requested.on_ground,
                pos_changed,
                rot_changed,
            );
        }

        self.do_check_fall_damage(delta, requested.on_ground, requested.horizontal_collision);
        if delta.y > 0.0 {
            self.living_entity.fall_distance.store(0.0);
        }
        if requested.on_ground
            || self.living_entity.has_landed_in_liquid()
            || self.on_climbable()
            || self.is_spectator()
            || entity.is_fall_flying()
            || self.living_entity.is_auto_spin_attack()
        {
            self.living_entity.try_reset_current_impulse_context();
        }

        // vanilla pairs on every move packet; only a player that raised its view distance has entities waiting for one
        if (pos_changed || self.view_raised_from.load(Ordering::Relaxed) != 0)
            && let Some(player) = self.world().get_player_by_uuid(self.gameprofile.id)
        {
            chunker::update_position(&player);
        }
        if delta.length_squared() > 1.0E-5 {
            self.update_last_action_time();
        }
        entity.emit_client_movement(self, delta);
        self.progress_motion(delta);

        ClientMoveOutcome::Applied
    }

    /// Vanilla `isPlayerCollidingWithAnythingNew`: the box at `to` hits a block while the box at `from` did not.
    fn moves_into_new_collision(&self, from: Vector3<f64>, to: Vector3<f64>) -> bool {
        let entity = self.get_entity();
        let dimensions = entity.entity_dimension.load();
        let world = self.world();
        let box_at = |pos: Vector3<f64>| {
            pepo_util::math::boundingbox::BoundingBox::new_from_pos(
                pos.x,
                pos.y,
                pos.z,
                &dimensions,
            )
            .contract_all(1.0E-5)
        };
        !world.is_space_empty(box_at(to)) && world.is_space_empty(box_at(from))
    }

    /// Vanilla `handlePlayerPositionChange` "moved wrongly", world border part only: `Entity.move` stops at the border,
    /// so a move from inside it that ends more than 0.25 blocks past it is teleported back.
    fn moves_past_world_border(&self, from: Vector3<f64>, to: Vector3<f64>) -> bool {
        let half_width = f64::from(self.get_entity().entity_dimension.load().width) / 2.0;
        let world = self.world();
        let now = world
            .level_time
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .world_age;
        let border = world
            .worldborder
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (min_x, max_x, min_z, max_z) = border.edges_of(border.current_diameter(now));
        let (min_x, max_x, min_z, max_z) =
            (min_x.floor(), max_x.ceil(), min_z.floor(), max_z.ceil());
        let past = |pos: Vector3<f64>| {
            (min_x - (pos.x - half_width))
                .max(pos.x + half_width - max_x)
                .max(min_z - (pos.z - half_width))
                .max(pos.z + half_width - max_z)
        };
        past(to) > 0.25 && past(from) <= 0.0
    }

    fn look_changed(&self, requested: ClientMove) -> bool {
        let entity = self.get_entity();
        requested
            .yaw
            .is_some_and(|yaw| (wrap_degrees(yaw) % 360.0 - entity.yaw.load()).abs() > f32::EPSILON)
            || requested.pitch.is_some_and(|pitch| {
                (wrap_degrees(pitch).clamp(-90.0, 90.0) - entity.pitch.load()).abs() > f32::EPSILON
            })
            || requested.head_yaw.is_some_and(|head_yaw| {
                (wrap_degrees(head_yaw) % 360.0 - entity.head_yaw.load()).abs() > f32::EPSILON
            })
    }

    /// Look without position: teleport pending, movement locked or riding.
    fn apply_and_broadcast_look(&self, requested: ClientMove) {
        let rot_changed = self.look_changed(requested);
        self.apply_look(requested);
        if rot_changed {
            let entity = self.get_entity();
            let pos = entity.pos.load();
            let on_ground = entity.on_ground.load(Ordering::Relaxed);
            self.broadcast_client_move(pos, pos, on_ground, false, true);
        }
    }

    fn apply_look(&self, requested: ClientMove) {
        let entity = self.get_entity();
        match (requested.yaw, requested.pitch) {
            (Some(yaw), Some(pitch)) => {
                entity.set_rotation(wrap_degrees(yaw) % 360.0, wrap_degrees(pitch));
            }
            (Some(yaw), None) => {
                entity.set_rotation(wrap_degrees(yaw) % 360.0, entity.pitch.load());
            }
            (None, Some(pitch)) => {
                entity.set_rotation(entity.yaw.load(), wrap_degrees(pitch));
            }
            (None, None) => {}
        }
    }

    pub(crate) fn kick_invalid_movement(&self) {
        self.client.try_kick(
            DisconnectReason::Kicked,
            &TextComponent::translate_cross(
                translation::java::MULTIPLAYER_DISCONNECT_INVALID_PLAYER_MOVEMENT,
                translation::java::MULTIPLAYER_DISCONNECT_INVALID_PLAYER_MOVEMENT,
                [],
            ),
        );
    }

    fn broadcast_client_move(
        &self,
        last_pos: Vector3<f64>,
        pos: Vector3<f64>,
        on_ground: bool,
        pos_changed: bool,
        rot_changed: bool,
    ) {
        let entity = self.get_entity();
        let world = entity.world.load_full();
        let entity_id = entity.entity_id;
        let yaw = Self::packed_rot(entity.yaw.load());
        let pitch = Self::packed_rot(entity.pitch.load());
        let delta = pos - last_pos;

        // vanilla `ServerEntity.createMovePacket` sends an absolute sync when `onGround` differs from `wasOnGround`, which
        // only an absolute sync updates (a teleport already announced by a relative packet does not force one)
        let ground_changed = entity.sent_on_ground.load(Ordering::Relaxed) != on_ground;
        if (pos_changed || rot_changed) && (delta.length_squared() >= 64.0 || ground_changed) {
            entity.sent_on_ground.store(on_ground, Ordering::Relaxed);
            world.send_to_tracking_players_editioned(
                entity,
                &CEntityPositionSync::new(
                    entity_id.into(),
                    pos,
                    Vector3::new(0.0, 0.0, 0.0),
                    entity.yaw.load(),
                    entity.pitch.load(),
                    entity.head_yaw.load(),
                    on_ground,
                ),
                &self.bedrock_move_packet(CMovePlayer::MODE_TELEPORT, on_ground, 0),
            );
            // Bedrock ignores head yaw on teleport -> a normal move re-asserts it
            world.send_to_tracking_players_bedrock(
                entity,
                &self.bedrock_move_packet(CMovePlayer::MODE_NORMAL, on_ground, 0),
            );
        } else if pos_changed && rot_changed {
            world.send_to_tracking_players_editioned(
                entity,
                &CUpdateEntityPosRot::new(
                    entity_id.into(),
                    packed_delta(last_pos, pos),
                    yaw,
                    pitch,
                    on_ground,
                ),
                &self.bedrock_move_packet(CMovePlayer::MODE_NORMAL, on_ground, 0),
            );
        } else if pos_changed {
            world.send_to_tracking_players_editioned(
                entity,
                &CUpdateEntityPos::new(entity_id.into(), packed_delta(last_pos, pos), on_ground),
                &self.bedrock_move_packet(CMovePlayer::MODE_NORMAL, on_ground, 0),
            );
        } else if rot_changed {
            world.send_to_tracking_players_editioned(
                entity,
                &CUpdateEntityRot::new(entity_id.into(), yaw, pitch, on_ground),
                &self.bedrock_move_packet(CMovePlayer::MODE_NORMAL, on_ground, 0),
            );
        }

        if pos_changed {
            // the viewers' position base (vanilla `VecDeltaCodec`): a later teleport sync is relative to it
            entity.last_sent_pos.store(pos);
        }

        // The head packet follows one tick later from the entity tracker (`head_yaw` is set in `do_tick`).
    }
}

/// Vanilla `VecDeltaCodec.delta`: `Math.round(pos * 4096) - Math.round(base * 4096)`, so the rounding errors of
/// successive moves cancel and observers never drift from the real position.
fn packed_delta(last_pos: Vector3<f64>, pos: Vector3<f64>) -> Vector3<i16> {
    fn enc(v: f64) -> i64 {
        (v * 4096.0 + 0.5).floor() as i64
    }
    Vector3::new(
        (enc(pos.x) - enc(last_pos.x)) as i16,
        (enc(pos.y) - enc(last_pos.y)) as i16,
        (enc(pos.z) - enc(last_pos.z)) as i16,
    )
}

fn dismount_if_riding(entity: &crate::entity::Entity) {
    if let Some(vehicle) = entity.get_vehicle() {
        vehicle.get_entity().remove_passenger(entity.entity_id);
    }
}

/// Vanilla `handleMovePlayer`'s "moved too quickly" test. The allowance grows with the move
/// packets of this tick, and falls back to that of one packet above five.
fn moved_too_quickly(
    moved_sq: f64,
    expected_sq: f64,
    fall_flying: bool,
    packets_this_tick: i32,
) -> bool {
    let limit = if fall_flying { 300.0 } else { 100.0 };
    let packets = if packets_this_tick > 5 {
        1
    } else {
        packets_this_tick
    };
    moved_sq - expected_sq > limit * f64::from(packets)
}

#[cfg(test)]
mod speed_check_tests {
    use super::moved_too_quickly;

    #[test]
    fn earlier_moves_do_not_raise_the_allowance() {
        // moves that each stay a little further from the start of the tick: the total counts
        let mut accepted = 0;
        for packet in 1..=64 {
            let from_tick_start = f64::from(packet) * 9.0;
            if moved_too_quickly(from_tick_start * from_tick_start, 0.0, false, packet) {
                break;
            }
            accepted = packet;
        }
        assert_eq!(accepted, 1);
        assert!(moved_too_quickly(23.0 * 23.0, 0.0, false, 5));
    }

    #[test]
    fn honest_moves_pass() {
        // one tick each of sprint jumping, riptide and boosted gliding
        assert!(!moved_too_quickly(0.6 * 0.6, 0.0, false, 1));
        assert!(!moved_too_quickly(4.0 * 4.0, 0.0, false, 1));
        assert!(!moved_too_quickly(1.7 * 1.7, 0.0, true, 1));
        // a burst after a stall, and a launch the server itself gave
        assert!(!moved_too_quickly((20.0f64 * 0.36).powi(2), 0.0, false, 20));
        assert!(!moved_too_quickly(15.0 * 15.0, 15.0 * 15.0, false, 1));
    }
}
