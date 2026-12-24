//! Limits on connections that have not finished logging in.

use std::{
    collections::HashMap,
    net::IpAddr,
    sync::{Arc, Mutex, PoisonError},
    time::Instant,
};

use pumpkin_config::networking::connection_limiter::ConnectionLimiterConfig;

/// Above this many tracked addresses, those with nothing left to remember are forgotten.
const PRUNE_ABOVE: usize = 1024;

struct AddressState {
    pending: u32,
    tokens: f64,
    last_update: Instant,
}

#[derive(Default)]
struct State {
    pending: u32,
    addresses: HashMap<IpAddr, AddressState>,
}

/// Counts the connections that are before the end of login.
pub struct ConnectionLimiter {
    config: ConnectionLimiterConfig,
    /// Whether the per address limits are skipped for every address (all players arrive through a proxy).
    shared_addresses: bool,
    state: Mutex<State>,
}

/// One connection before the end of login. Dropping it frees its place.
pub struct PendingPermit {
    limiter: Arc<ConnectionLimiter>,
    address: IpAddr,
}

/// Why a new connection was not let in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// Too many connections are before the end of login.
    TooManyPending,
    /// Too many connections of this address are before the end of login.
    TooManyPendingFromAddress,
    /// This address opens connections too quickly.
    TooFast,
}

/// An IPv4 address inside an IPv6 one as plain IPv4, so both forms count as one address.
const fn plain_address(address: IpAddr) -> IpAddr {
    match address {
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => IpAddr::V4(v4),
            None => address,
        },
        IpAddr::V4(_) => address,
    }
}

impl ConnectionLimiter {
    #[must_use]
    pub fn new(config: ConnectionLimiterConfig, shared_addresses: bool) -> Self {
        Self {
            config,
            shared_addresses,
            state: Mutex::new(State::default()),
        }
    }

    /// Takes a place for a new connection from `address`, or says why there is none.
    pub fn try_acquire(
        self: &Arc<Self>,
        address: IpAddr,
        now: Instant,
    ) -> Result<PendingPermit, Refusal> {
        let address = plain_address(address);
        let config = &self.config;
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if config.enabled {
            if config.max_pending > 0 && state.pending >= config.max_pending {
                return Err(Refusal::TooManyPending);
            }
            let per_address = !self.shared_addresses && !address.is_loopback();
            if per_address {
                if state.addresses.len() > PRUNE_ABOVE {
                    let (rate, burst) = (config.max_rate_per_ip, config.burst_per_ip);
                    state.addresses.retain(|_, entry| {
                        entry.pending > 0
                            || entry.tokens
                                + now.duration_since(entry.last_update).as_secs_f64() * rate
                                < burst
                    });
                }
                let burst = config.burst_per_ip.max(1.0);
                let entry = state.addresses.entry(address).or_insert(AddressState {
                    pending: 0,
                    tokens: burst,
                    last_update: now,
                });
                if config.max_pending_per_ip > 0 && entry.pending >= config.max_pending_per_ip {
                    return Err(Refusal::TooManyPendingFromAddress);
                }
                if config.max_rate_per_ip > 0.0 {
                    let elapsed = now.duration_since(entry.last_update).as_secs_f64();
                    entry.last_update = now;
                    entry.tokens = elapsed
                        .mul_add(config.max_rate_per_ip, entry.tokens)
                        .min(burst);
                    if entry.tokens < 1.0 {
                        return Err(Refusal::TooFast);
                    }
                    entry.tokens -= 1.0;
                }
                entry.pending += 1;
            }
        }
        state.pending += 1;
        drop(state);
        Ok(PendingPermit {
            limiter: self.clone(),
            address,
        })
    }

    /// How many connections are before the end of login.
    #[must_use]
    pub fn pending(&self) -> u32 {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .pending
    }
}

impl Drop for PendingPermit {
    fn drop(&mut self) {
        let mut state = self
            .limiter
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        state.pending = state.pending.saturating_sub(1);
        if let Some(entry) = state.addresses.get_mut(&self.address) {
            entry.pending = entry.pending.saturating_sub(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn limiter(config: ConnectionLimiterConfig, shared: bool) -> Arc<ConnectionLimiter> {
        Arc::new(ConnectionLimiter::new(config, shared))
    }

    fn ip(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    #[test]
    fn default_limits_let_ordinary_use_through() {
        let limiter = limiter(ConnectionLimiterConfig::default(), false);
        let now = Instant::now();
        let player = ip("203.0.113.5");
        // a server list refresh, a join, a failed join and three quick reconnects, each connection
        // finished before the next, all within the same instant
        for _ in 0..6 {
            let permit = limiter.try_acquire(player, now).unwrap();
            drop(permit);
        }
        // a household behind one address joining together
        let together: Vec<_> = (0..8)
            .map(|_| limiter.try_acquire(player, now).unwrap())
            .collect();
        assert_eq!(limiter.pending(), 8);
        drop(together);
        assert_eq!(limiter.pending(), 0);
    }

    #[test]
    fn pending_connections_are_capped_per_address_and_overall() {
        let config = ConnectionLimiterConfig {
            max_pending: 5,
            max_pending_per_ip: 2,
            max_rate_per_ip: 0.0,
            ..Default::default()
        };
        let limiter = limiter(config, false);
        let now = Instant::now();
        let first = limiter.try_acquire(ip("203.0.113.5"), now).unwrap();
        let _second = limiter.try_acquire(ip("::ffff:203.0.113.5"), now).unwrap();
        assert_eq!(
            limiter.try_acquire(ip("203.0.113.5"), now).err(),
            Some(Refusal::TooManyPendingFromAddress)
        );
        // finishing login (or closing) frees the place
        drop(first);
        let _third = limiter.try_acquire(ip("203.0.113.5"), now).unwrap();

        let _others: Vec<_> = (0..3)
            .map(|n| {
                limiter
                    .try_acquire(ip(&format!("198.51.100.{n}")), now)
                    .unwrap()
            })
            .collect();
        assert_eq!(
            limiter.try_acquire(ip("192.0.2.1"), now).err(),
            Some(Refusal::TooManyPending)
        );
        // the overall cap also holds for the local machine
        assert_eq!(
            limiter.try_acquire(ip("127.0.0.1"), now).err(),
            Some(Refusal::TooManyPending)
        );
    }

    #[test]
    fn an_address_opening_connections_too_quickly_is_slowed() {
        let config = ConnectionLimiterConfig {
            max_rate_per_ip: 2.0,
            burst_per_ip: 3.0,
            ..Default::default()
        };
        let limiter = limiter(config, false);
        let start = Instant::now();
        let address = ip("203.0.113.5");
        for _ in 0..3 {
            drop(limiter.try_acquire(address, start).unwrap());
        }
        assert_eq!(
            limiter.try_acquire(address, start).err(),
            Some(Refusal::TooFast)
        );
        // another address is not affected
        drop(limiter.try_acquire(ip("203.0.113.6"), start).unwrap());
        // half a second later one more is allowed
        let later = start + Duration::from_millis(500);
        drop(limiter.try_acquire(address, later).unwrap());
        assert_eq!(
            limiter.try_acquire(address, later).err(),
            Some(Refusal::TooFast)
        );
    }

    #[test]
    fn the_local_machine_and_proxied_servers_have_no_per_address_limits() {
        let config = ConnectionLimiterConfig {
            max_pending: 0,
            max_pending_per_ip: 1,
            max_rate_per_ip: 1.0,
            burst_per_ip: 1.0,
            ..Default::default()
        };
        let now = Instant::now();
        let direct = limiter(config.clone(), false);
        let _local: Vec<_> = (0..10)
            .map(|_| direct.try_acquire(ip("127.0.0.1"), now).unwrap())
            .collect();
        let _local_v6 = direct.try_acquire(ip("::1"), now).unwrap();
        assert!(direct.try_acquire(ip("203.0.113.5"), now).is_ok());

        let proxied = limiter(config, true);
        let _players: Vec<_> = (0..10)
            .map(|_| proxied.try_acquire(ip("10.0.0.5"), now).unwrap())
            .collect();
    }

    #[test]
    fn a_disabled_limiter_refuses_nothing() {
        let config = ConnectionLimiterConfig {
            enabled: false,
            max_pending: 1,
            max_pending_per_ip: 1,
            ..Default::default()
        };
        let limiter = limiter(config, false);
        let now = Instant::now();
        let _all: Vec<_> = (0..5)
            .map(|_| limiter.try_acquire(ip("203.0.113.5"), now).unwrap())
            .collect();
    }

    #[test]
    fn addresses_with_nothing_to_remember_are_forgotten() {
        let limiter = limiter(ConnectionLimiterConfig::default(), false);
        let start = Instant::now();
        for n in 0..=(PRUNE_ABOVE as u32 + 10) {
            let address = IpAddr::V4(std::net::Ipv4Addr::from(0x0b00_0000 + n));
            drop(limiter.try_acquire(address, start).unwrap());
        }
        let later = start + Duration::from_secs(60);
        drop(limiter.try_acquire(ip("203.0.113.5"), later).unwrap());
        let tracked = limiter
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .addresses
            .len();
        assert_eq!(tracked, 1);
    }
}
