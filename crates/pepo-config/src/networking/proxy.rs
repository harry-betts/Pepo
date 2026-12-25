use std::net::IpAddr;

use serde::{Deserialize, Serialize};

/// Configuration for proxy support.
///
/// Allows integration with proxy servers like `HAProxy`, Velocity, and `BungeeCord`.
#[derive(Deserialize, Serialize, Default)]
#[serde(default)]
pub struct ProxyConfig {
    /// Whether proxy support is enabled.
    pub enabled: bool,
    /// Configuration for `HAProxy` PROXY protocol integration.
    pub haproxy: HAProxyConfig,
    /// Configuration for Velocity proxy integration.
    pub velocity: VelocityConfig,
    /// Configuration for `BungeeCord` proxy integration.
    pub bungeecord: BungeeCordConfig,
    /// Configuration for Vine modern proxy integration with Ed25519 authentication.
    pub vine: VineConfig,
}

/// Configuration for `HAProxy` PROXY protocol integration.
#[derive(Deserialize, Serialize)]
#[serde(default)]
pub struct HAProxyConfig {
    /// Whether `HAProxy` PROXY protocol (v1 and v2) support is enabled.
    pub enabled: bool,
    /// Addresses of the proxies whose PROXY header is accepted: single addresses (`10.0.0.5`) or
    /// ranges (`10.0.0.0/24`, `fd00::/8`). A connection from any other address is closed, since
    /// with the PROXY protocol on every player arrives through the proxy. Defaults to the local
    /// machine only (`127.0.0.1` and `::1`); add the address of a proxy on another host here.
    #[serde(alias = "trusted-proxies")]
    pub trusted_proxies: Vec<String>,
}

impl Default for HAProxyConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            trusted_proxies: vec!["127.0.0.1".to_string(), "::1".to_string()],
        }
    }
}

/// Configuration for `BungeeCord` proxy integration.
#[derive(Deserialize, Serialize, Default)]
#[serde(default)]
pub struct BungeeCordConfig {
    /// Whether `BungeeCord` support is enabled.
    pub enabled: bool,
    /// Shared secret for authenticating connections from the `BungeeCord`
    /// proxy, as provided by the `BungeeGuard` plugin. When set, the forwarded
    /// profile properties must contain a `bungeeguard-token` property holding
    /// this secret, otherwise the connection is rejected. This also blocks
    /// players connecting directly instead of through the proxy.
    pub secret: String,
    /// Addresses of the proxies allowed to forward players: single addresses (`10.0.0.5`) or ranges
    /// (`10.0.0.0/24`). Empty by default. When the list is not empty, a login from any other
    /// address is refused. `BungeeCord` forwarding needs a `secret`, this list, or both: the
    /// server refuses to start with forwarding enabled and neither set, because the forwarded
    /// player identity could then not be told apart from one a player made up.
    #[serde(alias = "trusted-proxies")]
    pub trusted_proxies: Vec<String>,
}

/// Configuration for Velocity proxy integration.
#[derive(Deserialize, Serialize, Default)]
#[serde(default)]
pub struct VelocityConfig {
    /// Whether Velocity support is enabled.
    pub enabled: bool,
    /// Shared secret for authenticating connections from the Velocity proxy.
    pub secret: String,
}

/// Configuration for Vine proxy integration with Ed25519 authentication and replay protection.
#[derive(Deserialize, Serialize, Default, Clone)]
#[serde(default)]
pub struct VineConfig {
    /// Whether Vine support is enabled.
    pub enabled: bool,
    /// Ed25519 public key (64 hex characters) of the Vine proxy.
    /// Backend only needs this public key to verify forwarded player identities.
    pub public_key: String,
    /// Optional shared secret string. If provided and `public_key` is empty,
    /// the public key is automatically derived from this secret.
    pub secret: String,
}

/// One entry of a `trusted_proxies` list: an address with the number of leading bits that count.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AddressRange {
    address: IpAddr,
    prefix: u8,
}

/// An IPv4 address inside an IPv6 one (`::ffff:a.b.c.d`) as plain IPv4.
const fn plain_address(address: IpAddr) -> IpAddr {
    match address {
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => IpAddr::V4(v4),
            None => address,
        },
        IpAddr::V4(_) => address,
    }
}

impl AddressRange {
    /// Parses `address` or `address/prefix`. `None` when it is neither.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let (address, prefix) = match text.split_once('/') {
            Some((address, prefix)) => (address, Some(prefix)),
            None => (text, None),
        };
        let address = plain_address(address.parse().ok()?);
        let bits = if address.is_ipv4() { 32 } else { 128 };
        let prefix = match prefix {
            Some(prefix) => prefix.parse::<u8>().ok().filter(|prefix| *prefix <= bits)?,
            None => bits,
        };
        Some(Self { address, prefix })
    }

    /// Whether `address` lies in this range.
    #[must_use]
    pub fn contains(&self, address: IpAddr) -> bool {
        fn same_prefix(a: &[u8], b: &[u8], prefix: u8) -> bool {
            let whole = usize::from(prefix / 8);
            let rest = prefix % 8;
            a[..whole] == b[..whole] && (rest == 0 || (a[whole] ^ b[whole]) >> (8 - rest) == 0)
        }
        match (self.address, plain_address(address)) {
            (IpAddr::V4(range), IpAddr::V4(address)) => {
                same_prefix(&range.octets(), &address.octets(), self.prefix)
            }
            (IpAddr::V6(range), IpAddr::V6(address)) => {
                same_prefix(&range.octets(), &address.octets(), self.prefix)
            }
            _ => false,
        }
    }
}

/// Whether `address` is in the `trusted` list. Entries that do not parse match nothing.
#[must_use]
pub fn is_trusted_proxy(trusted: &[String], address: IpAddr) -> bool {
    trusted
        .iter()
        .filter_map(|entry| AddressRange::parse(entry))
        .any(|range| range.contains(address))
}

impl ProxyConfig {
    /// What is wrong with the proxy settings, one line each. Empty when they can be used.
    #[must_use]
    pub fn problems(&self) -> Vec<String> {
        let mut problems = Vec::new();
        if !self.enabled {
            return problems;
        }
        let lists = [
            (
                "haproxy",
                self.haproxy.enabled,
                &self.haproxy.trusted_proxies,
            ),
            (
                "bungeecord",
                self.bungeecord.enabled,
                &self.bungeecord.trusted_proxies,
            ),
        ];
        for (name, enabled, list) in lists {
            if !enabled {
                continue;
            }
            for entry in list {
                if AddressRange::parse(entry).is_none() {
                    problems.push(format!(
                        "networking.proxy.{name}.trusted_proxies: `{entry}` is not an address or an address/prefix range"
                    ));
                }
            }
        }
        // Velocity and Vine take precedence over BungeeCord forwarding and check their own keys.
        let bungeecord_in_use =
            self.bungeecord.enabled && !self.velocity.enabled && !self.vine.enabled;
        if bungeecord_in_use
            && self.bungeecord.secret.is_empty()
            && self.bungeecord.trusted_proxies.is_empty()
        {
            problems.push(
                "networking.proxy.bungeecord is enabled without a `secret` (BungeeGuard token) and without `trusted_proxies`: \
                 anyone who can reach this port could then join under any player's identity. Set a secret, or list the \
                 proxy's address in `trusted_proxies`."
                    .to_string(),
            );
        }
        problems
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    #[test]
    fn address_ranges() {
        let single = AddressRange::parse("10.0.0.5").unwrap();
        assert!(single.contains(ip("10.0.0.5")));
        assert!(single.contains(ip("::ffff:10.0.0.5")));
        assert!(!single.contains(ip("10.0.0.6")));

        let range = AddressRange::parse(" 10.1.2.0/23 ").unwrap();
        assert!(range.contains(ip("10.1.2.1")));
        assert!(range.contains(ip("10.1.3.255")));
        assert!(!range.contains(ip("10.1.4.0")));
        assert!(!range.contains(ip("::1")));

        let v6 = AddressRange::parse("fd00::/8").unwrap();
        assert!(v6.contains(ip("fd12:3456::1")));
        assert!(!v6.contains(ip("fe80::1")));
        assert!(!v6.contains(ip("10.0.0.1")));

        assert!(
            AddressRange::parse("0.0.0.0/0")
                .unwrap()
                .contains(ip("203.0.113.9"))
        );
        assert!(
            !AddressRange::parse("0.0.0.0/0")
                .unwrap()
                .contains(ip("2001:db8::1"))
        );

        for bad in ["", "proxy.example", "10.0.0.0/33", "::1/129", "10.0.0.1/x"] {
            assert!(AddressRange::parse(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn haproxy_trusts_only_the_local_machine_by_default() {
        let config = HAProxyConfig::default();
        assert!(is_trusted_proxy(&config.trusted_proxies, ip("127.0.0.1")));
        assert!(is_trusted_proxy(&config.trusted_proxies, ip("::1")));
        assert!(is_trusted_proxy(
            &config.trusted_proxies,
            ip("::ffff:127.0.0.1")
        ));
        assert!(!is_trusted_proxy(
            &config.trusted_proxies,
            ip("192.168.1.10")
        ));
        assert!(!is_trusted_proxy(&[], ip("127.0.0.1")));
    }

    #[test]
    fn bungeecord_forwarding_needs_a_secret_or_trusted_proxies() {
        let mut config = ProxyConfig::default();
        assert!(config.problems().is_empty());

        config.bungeecord.enabled = true;
        // the proxy block as a whole is still off
        assert!(config.problems().is_empty());

        config.enabled = true;
        assert_eq!(config.problems().len(), 1);

        config.bungeecord.secret = "token".to_string();
        assert!(config.problems().is_empty());

        config.bungeecord.secret.clear();
        config.bungeecord.trusted_proxies = vec!["10.0.0.5".to_string()];
        assert!(config.problems().is_empty());

        config.bungeecord.trusted_proxies = vec!["not an address".to_string()];
        assert_eq!(config.problems().len(), 1);
    }

    #[test]
    fn trusted_proxies_are_read_from_toml() {
        let config: ProxyConfig = toml::from_str(
            r#"
            enabled = true
            [haproxy]
            enabled = true
            trusted-proxies = ["10.0.0.0/8"]
            [bungeecord]
            enabled = true
            trusted_proxies = ["10.0.0.5"]
            "#,
        )
        .unwrap();
        assert_eq!(config.haproxy.trusted_proxies, ["10.0.0.0/8"]);
        assert_eq!(config.bungeecord.trusted_proxies, ["10.0.0.5"]);
        assert!(config.problems().is_empty());
    }
}
