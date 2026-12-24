use serde::{Deserialize, Serialize};

/// Limits on Java connections that have not finished logging in yet (server list pings, logins in
/// progress, and the configuration phase). Players who are in the game are not counted.
///
/// The defaults are far above what players produce: a player joining, reconnecting at once, or
/// refreshing the server list opens one or two short connections.
#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(default)]
pub struct ConnectionLimiterConfig {
    /// Whether the limits below are applied. The write timeout always applies.
    pub enabled: bool,
    /// How many connections may be before the end of login at the same time, over all addresses.
    /// A new connection over the limit is closed at once. `0` turns this limit off.
    #[serde(alias = "max-pending")]
    pub max_pending: u32,
    /// How many connections from one address may be before the end of login at the same time.
    /// `0` turns this limit off. Not applied to the local machine, nor while `networking.proxy`
    /// is enabled (every player then arrives from the proxy's address).
    #[serde(alias = "max-pending-per-ip")]
    pub max_pending_per_ip: u32,
    /// How many new connections per second one address may open on average. Values <= 0.0 turn
    /// the rate limit off. Same exceptions as `max_pending_per_ip`.
    #[serde(alias = "max-rate-per-ip")]
    pub max_rate_per_ip: f64,
    /// How many connections one address may open in a burst before `max_rate_per_ip` applies.
    #[serde(alias = "burst-per-ip")]
    pub burst_per_ip: f64,
    /// Seconds a connection that has not finished logging in may take to accept data the server
    /// sends it before it is closed. `0` turns the timeout off.
    #[serde(alias = "write-timeout")]
    pub write_timeout: u64,
}

impl Default for ConnectionLimiterConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            max_pending: 1024,
            max_pending_per_ip: 32,
            max_rate_per_ip: 20.0,
            burst_per_ip: 60.0,
            write_timeout: 30,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_kebab_case_keys() {
        let config = ConnectionLimiterConfig::default();
        assert!(config.enabled);
        assert_eq!(config.max_pending, 1024);
        assert_eq!(config.max_pending_per_ip, 32);
        assert_eq!(config.write_timeout, 30);

        let config: ConnectionLimiterConfig = toml::from_str(
            r"
            max-pending = 10
            max-pending-per-ip = 2
            max-rate-per-ip = 1.5
            burst-per-ip = 3.0
            write-timeout = 5
            ",
        )
        .unwrap();
        assert_eq!(config.max_pending, 10);
        assert_eq!(config.max_pending_per_ip, 2);
        assert!((config.max_rate_per_ip - 1.5).abs() < f64::EPSILON);
        assert!((config.burst_per_ip - 3.0).abs() < f64::EPSILON);
        assert_eq!(config.write_timeout, 5);
    }
}
