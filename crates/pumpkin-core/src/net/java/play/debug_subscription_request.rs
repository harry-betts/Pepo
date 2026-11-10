#[allow(clippy::wildcard_imports)]
use super::*;

impl JavaClient {
    pub fn handle_debug_subscription_request(
        &self,
        player: &Arc<Player>,
        packet: &pumpkin_protocol::java::server::play::SDebugSubscriptionRequest,
    ) {
        if player.permission_lvl.load() >= PermissionLvl::Two
            && packet.subscriptions
                & (1 << pumpkin_protocol::java::server::play::SDebugSubscriptionRequest::TICK_TIME)
                != 0
        {
            player
                .subscribed_debug_sample
                .store(true, Ordering::Relaxed);
        }
    }
}
