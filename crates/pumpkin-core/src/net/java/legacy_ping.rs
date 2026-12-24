//! Pre-1.7 server list ping (`LegacyQueryHandler`): a connection whose first byte is `0xFE` gets a
//! kick packet with the server status and is closed.

use std::time::Duration;

use pumpkin_data::packet::CURRENT_MC_VERSION;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_util::sync::CancellationToken;

use crate::server::Server;

const LEGACY_PING_ID: u8 = 0xFE;
const LEGACY_KICK_ID: u8 = 0xFF;
/// Protocol number vanilla reports to legacy clients (`LegacyQueryHandler`).
const LEGACY_PROTOCOL: i32 = 127;
/// How long to wait for the bytes that follow `0xFE` before treating the ping as the oldest format.
const FOLLOW_UP_WAIT: Duration = Duration::from_millis(50);

/// How long a new connection may stay silent before its first byte. The same 30 s the handshake
/// allows afterwards (vanilla's read timeout).
const FIRST_BYTE_WAIT: Duration = Duration::from_secs(30);

/// The first bytes the peer sent, without consuming them. `None` when it sent nothing within
/// `wait`, when `stop` was cancelled first, or when the connection failed.
async fn first_bytes(
    stream: &TcpStream,
    wait: Duration,
    stop: &CancellationToken,
) -> Option<(usize, [u8; 3])> {
    let mut first = [0u8; 3];
    let n = tokio::select! {
        peeked = stream.peek(&mut first) => peeked.ok()?,
        () = tokio::time::sleep(wait) => return None,
        () = stop.cancelled() => return None,
    };
    Some((n, first))
}

/// Answers a legacy ping. Returns `true` when the connection is done: it was a legacy ping, or it
/// never sent anything.
pub async fn handle_legacy_ping(stream: &mut TcpStream, server: &Server) -> bool {
    let Some((n, mut first)) = first_bytes(stream, FIRST_BYTE_WAIT, &server.stop_token).await
    else {
        // nothing arrived: the connection is done
        return true;
    };
    if n == 0 || first[0] != LEGACY_PING_ID {
        return false;
    }
    if !server.advanced_config.networking.java.enable_status {
        // Vanilla gates the legacy ping with `enable-status=false` too: no reply, the connection just idles (the client times out).
        // Hold it open until the peer closes or a bounded wait passes; the connection is done either way.
        let mut sink = [0u8; 256];
        tokio::select! {
            _ = tokio::time::timeout(Duration::from_secs(30), async {
                while matches!(stream.read(&mut sink).await, Ok(n) if n > 0) {}
            }) => {}
            () = server.stop_token.cancelled() => {}
        }
        return true;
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

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    async fn connection() -> (TcpStream, TcpStream) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let client = TcpStream::connect(listener.local_addr().unwrap())
            .await
            .unwrap();
        let (stream, _) = listener.accept().await.unwrap();
        (stream, client)
    }

    #[tokio::test(start_paused = true)]
    async fn a_silent_connection_is_given_up_on() {
        let (stream, _client) = connection().await;
        let stop = CancellationToken::new();
        let waited = tokio::time::timeout(
            Duration::from_secs(120),
            first_bytes(&stream, FIRST_BYTE_WAIT, &stop),
        )
        .await;
        assert!(matches!(waited, Ok(None)));
    }

    #[tokio::test]
    async fn a_silent_connection_does_not_outlast_a_stop() {
        let (stream, _client) = connection().await;
        let stop = CancellationToken::new();
        let waiting = first_bytes(&stream, Duration::from_secs(3600), &stop);
        tokio::pin!(waiting);
        assert!(
            tokio::time::timeout(Duration::from_millis(50), &mut waiting)
                .await
                .is_err()
        );
        stop.cancel();
        let stopped = tokio::time::timeout(Duration::from_secs(5), &mut waiting).await;
        assert!(matches!(stopped, Ok(None)));
    }

    #[tokio::test]
    async fn the_first_bytes_are_seen_without_being_taken() {
        let (mut stream, mut client) = connection().await;
        client.write_all(&[LEGACY_PING_ID, 1]).await.unwrap();
        client.flush().await.unwrap();
        let stop = CancellationToken::new();
        let (n, first) = first_bytes(&stream, Duration::from_secs(5), &stop)
            .await
            .unwrap();
        assert!(n >= 1);
        assert_eq!(first[0], LEGACY_PING_ID);
        let mut byte = [0u8; 1];
        stream.read_exact(&mut byte).await.unwrap();
        assert_eq!(byte[0], LEGACY_PING_ID);
    }
}
