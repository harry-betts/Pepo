use std::{
    collections::HashMap,
    net::{IpAddr, SocketAddr},
    sync::{Arc, Mutex, Weak},
};

use pumpkin_auth::{jwt::Jwks, p384::ecdsa::SigningKey};
use tokio::sync::{OnceCell, mpsc};
use tokio_util::sync::CancellationToken;

use crate::server::Server;

use super::{ice_router::IceRouter, session::IncomingSession};

#[derive(Clone)]
pub(super) struct NetherNetState {
    pub(super) server: Weak<Server>,
    pub(super) incoming: mpsc::Sender<IncomingSession>,
    pub(super) identity_key: Arc<SigningKey>,
    pub(super) require_client_identity: bool,
    pub(super) oidc_verifier: Option<Arc<OnceCell<(String, Jwks)>>>,
    pub(super) stun_servers: Arc<[String]>,
    pub(super) ice_local_addr: SocketAddr,
    pub(super) external_ip: Option<IpAddr>,
    pub(super) ice_router: Arc<IceRouter>,
    pub(super) handshakes: Arc<HandshakeSlots>,
    /// The server's own stop token, so `NetherNet` ends with an embedded server too.
    pub(super) stop_token: CancellationToken,
}

/// Connections being set up at once, each of which costs a peer and a UDP socket.
const MAX_HANDSHAKES: usize = 64;
/// How many of those one address may hold, enough for a household behind one router.
const MAX_HANDSHAKES_PER_ADDRESS: usize = 8;

#[derive(Default)]
pub(super) struct HandshakeSlots {
    held: Mutex<HashMap<IpAddr, usize>>,
}

pub(super) struct HandshakeSlot {
    slots: Arc<HandshakeSlots>,
    address: IpAddr,
}

impl HandshakeSlots {
    pub(super) fn try_take(self: &Arc<Self>, address: IpAddr) -> Option<HandshakeSlot> {
        let mut held = self
            .held
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if held.values().sum::<usize>() >= MAX_HANDSHAKES
            || held.get(&address).copied().unwrap_or(0) >= MAX_HANDSHAKES_PER_ADDRESS
        {
            return None;
        }
        *held.entry(address).or_insert(0) += 1;
        Some(HandshakeSlot {
            slots: self.clone(),
            address,
        })
    }
}

impl Drop for HandshakeSlot {
    fn drop(&mut self) {
        let mut held = self
            .slots
            .held
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(count) = held.get_mut(&self.address) {
            *count -= 1;
            if *count == 0 {
                held.remove(&self.address);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handshakes_are_limited_per_address_and_in_total() {
        let slots = Arc::new(HandshakeSlots::default());
        let address = |last| IpAddr::from([192, 0, 2, last]);
        let mut held: Vec<_> = (0..MAX_HANDSHAKES_PER_ADDRESS)
            .filter_map(|_| slots.try_take(address(1)))
            .collect();
        assert_eq!(held.len(), MAX_HANDSHAKES_PER_ADDRESS);
        assert!(slots.try_take(address(1)).is_none());
        held.extend((0..200).filter_map(|i| slots.try_take(address(2 + (i % 100) as u8))));
        assert_eq!(held.len(), MAX_HANDSHAKES);
        assert!(slots.try_take(address(200)).is_none());
        held.clear();
        assert!(slots.try_take(address(1)).is_some());
    }
}
