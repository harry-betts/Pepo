#[allow(clippy::wildcard_imports)]
use super::*;

impl JavaClient {
    /// Vanilla 26.3+ `receivedPositionThisTick`: the server kicks a second position packet before the next
    /// `ClientTickEnd`. Clients of 1.21.11, 26.1 and 26.2 (whose vanilla servers have no such rule and whose
    /// clients may send a position packet next to the teleport confirmation) are not checked, nor a client that never
    /// sends `ClientTickEnd` (the flag would never reset).
    pub fn enforces_one_position_per_tick(&self) -> bool {
        self.version.load() >= pumpkin_util::version::JavaMinecraftVersion::V_26_3
            && self.sends_client_tick_end.load(Ordering::Relaxed)
    }

    pub fn handle_client_tick_end(&self, player: &Player) {
        // If no movement packet arrived this tick the player is standing still —
        // zero out the known movement so consumers (e.g. riptide speed) see 0.
        // Matches vanilla ServerGamePacketListenerImpl#handleClientTickEnd.
        self.sends_client_tick_end.store(true, Ordering::Relaxed);
        self.received_position_this_tick
            .store(false, Ordering::Relaxed);
        if !self
            .received_movement_this_tick
            .swap(false, Ordering::Relaxed)
        {
            player
                .get_entity()
                .movement
                .store(Vector3::new(0.0, 0.0, 0.0));
        }
    }
}
