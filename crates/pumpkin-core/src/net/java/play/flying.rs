#[allow(clippy::wildcard_imports)]
use super::*;
use crate::entity::Entity;
use crossbeam::atomic::AtomicCell;
use pumpkin_data::attributes::Attributes;
use pumpkin_data::effect::StatusEffect;
use pumpkin_util::math::boundingbox::BoundingBox;
use std::sync::atomic::{AtomicBool, AtomicI32};

/// Per connection state of vanilla `ServerGamePacketListenerImpl`: the "floating too long" kick and
/// the start-of-tick position of a client-controlled vehicle.
#[derive(Default)]
pub struct ConnectionMovement {
    floating: AtomicBool,
    above_ground_ticks: AtomicU32,
    vehicle_floating: AtomicBool,
    above_ground_vehicle_ticks: AtomicU32,
    /// Entity id of the vehicle the client controls (`lastVehicle`), 0 for none.
    vehicle_id: AtomicI32,
    vehicle_first_good: AtomicCell<Vector3<f64>>,
    /// `dropSpamThrottler`: +20 per creative drop, -1 per tick, refused from 1480.
    drop_spam: AtomicU32,
}

impl ConnectionMovement {
    /// `TickThrottler.isUnderThreshold` followed by `increment`.
    pub(super) fn allow_creative_drop(&self) -> bool {
        let allowed = self.drop_spam.load(Ordering::Relaxed) < 1480;
        if allowed {
            self.drop_spam.fetch_add(20, Ordering::Relaxed);
        }
        allowed
    }

    /// `vehicleFirstGood` of the vehicle, recording its current position when it is a new vehicle.
    pub(super) fn vehicle_start(&self, vehicle: &Entity) -> Vector3<f64> {
        if self.vehicle_id.swap(vehicle.entity_id, Ordering::Relaxed) != vehicle.entity_id {
            self.vehicle_first_good.store(vehicle.pos.load());
            self.vehicle_floating.store(false, Ordering::Relaxed);
            self.above_ground_vehicle_ticks.store(0, Ordering::Relaxed);
        }
        self.vehicle_first_good.load()
    }

    pub(super) fn set_vehicle_floating(&self, floating: bool) {
        self.vehicle_floating.store(floating, Ordering::Relaxed);
    }
}

/// Vanilla `noBlocksAround`: every block in the box, grown by 1/16 and 0.55 downwards, is air.
pub(super) fn no_blocks_around(world: &World, bounding_box: BoundingBox) -> bool {
    let (min, max) = (bounding_box.min, bounding_box.max);
    // bottom up: a player standing on the ground leaves the loop on the first block
    for y in ((min.y - 0.6125).floor() as i32)..=((max.y + 0.0625).floor() as i32) {
        for x in ((min.x - 0.0625).floor() as i32)..=((max.x + 0.0625).floor() as i32) {
            for z in ((min.z - 0.0625).floor() as i32)..=((max.z + 0.0625).floor() as i32) {
                if !world.get_block_state(&BlockPos::new(x, y, z)).is_air() {
                    return false;
                }
            }
        }
    }
    true
}

/// Vanilla `getMaximumFlyingTicks`.
fn maximum_flying_ticks(gravity: f64) -> u32 {
    if gravity < 1.0E-5 {
        return u32::MAX;
    }
    (80.0 * (0.08 / gravity).max(1.0)).ceil() as u32
}

impl JavaClient {
    /// The `clientIsFloating` part of vanilla `handlePlayerPositionChange`, after an accepted move
    /// of `delta_y`.
    pub(super) fn update_floating(&self, player: &Player, server: &Server, delta_y: f64) {
        let entity = player.get_entity();
        if entity.has_vehicle() {
            return;
        }
        let floating = delta_y >= -0.03125
            && !player.is_spectator()
            && !server
                .management_hub
                .settings
                .allow_flight
                .load(Ordering::Relaxed)
            && !player
                .abilities
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .allow_flying
            && !player.living_entity.has_effect(&StatusEffect::LEVITATION)
            && !entity.is_fall_flying()
            && !player.living_entity.is_auto_spin_attack()
            && no_blocks_around(&player.world(), entity.bounding_box.load())
            && !Self::stands_on_entity(player);
        self.movement.floating.store(floating, Ordering::Relaxed);
    }

    /// A boat or shulker under the feet holds the player up (vanilla's simulated move reports it
    /// as vertical collision).
    fn stands_on_entity(player: &Player) -> bool {
        let mut below = player.get_entity().bounding_box.load();
        below.max.y = below.min.y;
        below.min.y -= 0.55;
        player
            .world()
            .get_all_at_box(&below)
            .iter()
            .any(|other| other.is_collidable(None))
    }

    /// The floating checks of vanilla `ServerGamePacketListenerImpl.tickPlayer`.
    pub fn tick_floating(&self, player: &Player) {
        let state = &self.movement;
        let entity = player.get_entity();
        let _ = state
            .drop_spam
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |count| {
                count.checked_sub(1)
            });

        if state.floating.load(Ordering::Relaxed)
            && !player.is_sleeping()
            && !entity.has_vehicle()
            && !player.living_entity.is_dead_or_dying()
        {
            let ticks = state.above_ground_ticks.fetch_add(1, Ordering::Relaxed) + 1;
            let gravity = player
                .living_entity
                .get_attribute_value(&Attributes::GRAVITY);
            if ticks > maximum_flying_ticks(gravity) {
                warn!(
                    "{} was kicked for floating too long!",
                    player.gameprofile.name
                );
                self.kick_flying();
                return;
            }
        } else {
            state.floating.store(false, Ordering::Relaxed);
            state.above_ground_ticks.store(0, Ordering::Relaxed);
        }

        let controlled = entity.get_root_vehicle().filter(|vehicle| {
            vehicle
                .get_controlling_passenger()
                .is_some_and(|rider| rider.get_entity().entity_id == entity.entity_id)
        });
        let Some(vehicle) = controlled else {
            state.vehicle_id.store(0, Ordering::Relaxed);
            state.vehicle_floating.store(false, Ordering::Relaxed);
            state.above_ground_vehicle_ticks.store(0, Ordering::Relaxed);
            return;
        };
        let vehicle_entity = vehicle.get_entity();
        state
            .vehicle_id
            .store(vehicle_entity.entity_id, Ordering::Relaxed);
        state.vehicle_first_good.store(vehicle_entity.pos.load());
        if !state.vehicle_floating.load(Ordering::Relaxed) {
            state.above_ground_vehicle_ticks.store(0, Ordering::Relaxed);
            return;
        }
        let ticks = state
            .above_ground_vehicle_ticks
            .fetch_add(1, Ordering::Relaxed)
            + 1;
        let gravity = vehicle.get_living_entity().map_or(0.04, |living| {
            living.get_attribute_value(&Attributes::GRAVITY)
        });
        if ticks > maximum_flying_ticks(gravity) {
            warn!(
                "{} was kicked for floating a vehicle too long!",
                player.gameprofile.name
            );
            self.kick_flying();
        }
    }

    fn kick_flying(&self) {
        self.try_kick(&TextComponent::translate_cross(
            translation::java::MULTIPLAYER_DISCONNECT_FLYING,
            translation::java::MULTIPLAYER_DISCONNECT_FLYING,
            [],
        ));
    }
}
