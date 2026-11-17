//! Pre-1.7 server list ping (`LegacyQueryHandler`): a connection whose first byte is `0xFE` gets a
//! kick packet with the server status and is closed.

use std::time::Duration;

use pumpkin_data::packet::CURRENT_MC_VERSION;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpStream;

use crate::server::Server;

const LEGACY_PING_ID: u8 = 0xFE;
const LEGACY_KICK_ID: u8 = 0xFF;
/// Protocol number vanilla reports to legacy clients (`LegacyQueryHandler`).
const LEGACY_PROTOCOL: i32 = 127;
/// How long to wait for the bytes that follow `0xFE` before treating the ping as the oldest format.
const FOLLOW_UP_WAIT: Duration = Duration::from_millis(50);

/// Answers a legacy ping. Returns `true` when the connection was one (it is then done).
pub async fn handle_legacy_ping(stream: &mut TcpStream, server: &Server) -> bool {
    let mut first = [0u8; 3];
    let Ok(n) = stream.peek(&mut first).await else {
        return false;
    };
    if n == 0 || first[0] != LEGACY_PING_ID {
        return false;
    }
    // Vanilla decides on the bytes that already arrived with the first read.
    let mut peeked = n;
    if peeked == 1 {
        tokio::time::sleep(FOLLOW_UP_WAIT).await;
        peeked = stream.peek(&mut first).await.unwrap_or(1);
    }
    let motd = &server.advanced_config.networking.java.motd;
    let online = server.get_player_count();
    let max = server.advanced_config.networking.java.max_players;
    let response = if peeked == 1 {
        format!("{motd}\u{a7}{online}\u{a7}{max}")
    } else {
        format!("\u{a7}1\0{LEGACY_PROTOCOL}\0{CURRENT_MC_VERSION}\0{motd}\0{online}\0{max}")
    };
    let units: Vec<u16> = response.encode_utf16().collect();
    let mut packet = Vec::with_capacity(3 + units.len() * 2);
    packet.push(LEGACY_KICK_ID);
    packet.extend_from_slice(&(units.len() as u16).to_be_bytes());
    for unit in units {
        packet.extend_from_slice(&unit.to_be_bytes());
    }
    let _ = stream.write_all(&packet).await;
    let _ = stream.shutdown().await;
    true
}
