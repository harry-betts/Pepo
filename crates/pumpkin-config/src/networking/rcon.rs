use std::net::{Ipv4Addr, SocketAddr};

use serde::{Deserialize, Serialize};

/// Configuration for RCON, the remote console protocol of the vanilla server.
///
/// Off by default. Anyone who knows the password can run any command with owner permission,
/// and RCON traffic is not encrypted, so only expose the port to networks you trust.
#[derive(Deserialize, Serialize, Clone)]
#[serde(default)]
pub struct RconConfig {
    /// Whether the RCON listener is started (vanilla `enable-rcon`).
    pub enabled: bool,
    /// The address and port the RCON listener binds to (port is vanilla `rcon.port`).
    pub address: SocketAddr,
    /// The password clients log in with (vanilla `rcon.password`). RCON refuses to start while this is empty.
    pub password: String,
    /// Whether online operators see the feedback of commands run through RCON
    /// (vanilla `broadcast-rcon-to-ops`).
    pub broadcast_to_ops: bool,
}

impl Default for RconConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            address: SocketAddr::new(Ipv4Addr::UNSPECIFIED.into(), 25575),
            password: String::new(),
            broadcast_to_ops: true,
        }
    }
}
