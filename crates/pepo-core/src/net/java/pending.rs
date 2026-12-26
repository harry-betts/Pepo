use std::{
    net::SocketAddr,
    num::NonZero,
    sync::{Arc, Weak},
};

use bytes::Bytes;
use crossbeam::atomic::AtomicCell;
use pepo_config::networking::compression::CompressionInfo;
use pepo_data::{packet::CURRENT_MC_VERSION, translation};
use pepo_protocol::{
    ClientPacket, ConnectionState, PacketDecodeError, RawPacket, ServerPacket,
    codec::var_int::VarInt,
    java::{
        client::config::{CConfigDisconnectText, CConfigKeepAlive},
        client::login::CLoginDisconnect,
        client::play::CPlayDisconnect,
        packet_decoder::TCPNetworkDecoder,
        packet_encoder::TCPNetworkEncoder,
        server::config::{
            SAcceptCodeOfConduct, SAcknowledgeFinishConfig, SClientInformationConfig,
            SConfigCookieResponse, SConfigPong, SConfigResourcePack,
            SCustomClickAction as SConfigCustomClickAction, SKeepAlive, SKnownPacks,
            SPluginMessage,
        },
    },
    packet::MultiVersionJavaPacket,
    ser::{NetworkReadExt, NetworkWriteExt, ReadingError},
};
use pepo_util::{Hand, text::TextComponent, version::JavaMinecraftVersion};
use tokio::{
    io::{BufReader, BufWriter},
    net::TcpStream,
};
use tokio_util::sync::CancellationToken;
use tracing::{debug, error, warn};

use crate::{
    entity::player::ChatMode,
    net::{
        EncryptionError, GameProfile, PacketHandlerResult, PacketRateLimiter, PlayerConfig,
        can_not_join,
    },
    plugin::server::packet::{JavaConnectionPacketReceivedEvent, JavaConnectionPacketSentEvent},
    server::{
        Server,
        session_key_exchange::{SessionKeyExchange, StreamKeys},
    },
};

use super::{JavaClient, JavaReadHalf, JavaWriteHalf};

const BRAND_CHANNEL_PREFIX: &str = "minecraft:brand";

/// Vanilla `ServerCommonPacketListenerImpl.keepConnectionAlive` interval.
const CONFIG_KEEP_ALIVE_INTERVAL: std::time::Duration = std::time::Duration::from_secs(15);

/// How long a connection may stay silent before login finishes.
///
/// Once a player is in game, [`JavaClient::progress_player_packets`] keeps the
/// connection honest with keep-alives. Nothing plays that role beforehand, and
/// accepted sockets have no TCP keep-alive either, so a peer that stops talking
/// without closing would otherwise hold its descriptor for the lifetime of the
/// server. The timer covers silence rather than the whole handshake: it is reset
/// on every packet, so a slow but progressing login is never cut off.
const HANDSHAKE_IDLE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

/// How long a write may take before login finishes, unless the configuration says otherwise.
const DEFAULT_WRITE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

/// Vanilla `ServerLoginPacketListenerImpl.tick`: 600 ticks after the login started the client is disconnected with `multiplayer.disconnect.slow_login`.
const LOGIN_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

/// The longest host name a handshake may carry. `BungeeCord` forwarding puts the player's
/// address, uuid and profile properties (a signed skin is well over 1024 characters) after the
/// host, so with it the limit is the one of the string itself, as on Spigot.
const fn max_handshake_host_length(bungeecord_forwarding: bool) -> usize {
    if bungeecord_forwarding { 32767 } else { 1024 }
}

#[cfg(test)]
mod proxy_tests {
    use std::sync::Weak;

    use tokio::io::AsyncWriteExt;

    use super::{PendingConnection, max_handshake_host_length};
    use crate::net::PacketRateLimiter;

    fn pending(peer: &str, buffer: usize) -> (PendingConnection, tokio::io::DuplexStream) {
        let (ours, theirs) = tokio::io::duplex(buffer);
        let (read, write) = tokio::io::split(ours);
        let pending = PendingConnection::from_transport(
            Box::new(read),
            Box::new(write),
            peer.parse().unwrap(),
            0,
            PacketRateLimiter::new(false, 0.0, 0.0),
            Weak::new(),
        );
        (pending, theirs)
    }

    const HEADER: &[u8] = b"PROXY TCP4 198.51.100.1 198.51.100.2 1111 25565\r\n";

    #[tokio::test(start_paused = true)]
    async fn a_proxy_header_from_an_unlisted_address_is_not_used() {
        let trusted = pepo_config::networking::proxy::HAProxyConfig::default().trusted_proxies;
        let (mut pending, mut theirs) = pending("203.0.113.7:50000", 1024);
        theirs.write_all(HEADER).await.unwrap();
        let accepted = pending.read_haproxy_header(&trusted).await;
        assert!(!accepted);
        assert_eq!(
            pending.address,
            "203.0.113.7:50000".parse::<std::net::SocketAddr>().unwrap()
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_proxy_header_from_a_trusted_proxy_gives_the_client_address() {
        let trusted = pepo_config::networking::proxy::HAProxyConfig::default().trusted_proxies;
        for (peer, list) in [
            ("127.0.0.1:50000", trusted.clone()),
            ("[::ffff:127.0.0.1]:50000", trusted),
            ("10.0.0.5:50000", vec!["10.0.0.0/24".to_string()]),
        ] {
            let (mut pending, mut theirs) = pending(peer, 1024);
            theirs.write_all(HEADER).await.unwrap();
            assert!(pending.read_haproxy_header(&list).await, "{peer}");
            assert_eq!(
                pending.address,
                "198.51.100.1:1111".parse::<std::net::SocketAddr>().unwrap()
            );
            // the socket's own peer is still known
            assert_eq!(
                pending.peer_address,
                peer.parse::<std::net::SocketAddr>().unwrap()
            );
        }
    }

    #[test]
    fn a_forwarded_handshake_may_be_longer_than_a_host_name() {
        assert_eq!(max_handshake_host_length(false), 1024);
        assert_eq!(max_handshake_host_length(true), 32767);
    }
}

pub struct PendingConnection {
    pub id: u64,
    /// The client's address: the peer of the socket, or the address a trusted proxy reported.
    pub address: SocketAddr,
    /// The peer of the socket itself, whatever a proxy reported.
    pub peer_address: SocketAddr,
    pub server_address: String,
    pub version: AtomicCell<JavaMinecraftVersion>,
    pub connection_state: AtomicCell<ConnectionState>,
    pub close_token: CancellationToken,
    pub network_writer: TCPNetworkEncoder<BufWriter<JavaWriteHalf>>,
    pub network_reader: TCPNetworkDecoder<BufReader<JavaReadHalf>>,
    pub gameprofile: Option<GameProfile>,
    pub config: Option<PlayerConfig>,
    pub brand: Option<String>,
    pub packet_limiter: PacketRateLimiter,
    pub verify_token: Option<[u8; 4]>,
    pub session_key_exchange: Option<SessionKeyExchange>,
    pub vine_challenge: Option<[u8; 16]>,
    pub velocity_message_id: Option<i32>,
    /// Whether a login was started. Used to reject a second `SLoginStart`, which
    /// would otherwise replace an already authenticated profile.
    pub login_started: bool,
    /// When the connection entered the login state (the `LOGIN_TIMEOUT` clock).
    login_since: Option<std::time::Instant>,
    /// Whether `CLoginSuccess` has been sent, mirroring vanilla's
    /// `State::PROTOCOL_SWITCHING`. Login acknowledgement is only valid after it.
    pub login_success_sent: bool,
    /// Whether the client was asked for its known packs and has not answered yet, and whether it was told that
    /// the configuration is finished. Vanilla accepts each answer only while its task is the current one.
    pub known_packs_requested: bool,
    pub finish_config_sent: bool,
    /// The verified stream keys, switched on once the client answers `CApplyOptions`.
    pub pending_stream_keys: Option<StreamKeys>,
    /// Compression announced to the client, switched on at login acknowledgement.
    pub requested_compression: Option<CompressionInfo>,
    /// Whether the resource pack configuration task already finished (vanilla `finishCurrentTask`): later responses are ignored.
    pub resource_pack_task_finished: bool,
    /// Whether the status was already sent (vanilla `hasRequestedStatus`).
    status_requested: bool,
    /// How long one write may take; `None` waits as long as the peer takes.
    write_timeout: Option<std::time::Duration>,
    /// For the connection packet events.
    server: Weak<Server>,
}

impl PendingConnection {
    #[must_use]
    pub fn new(
        tcp_stream: TcpStream,
        address: SocketAddr,
        id: u64,
        packet_limiter: PacketRateLimiter,
        server: Weak<Server>,
    ) -> Self {
        let (read, write) = tcp_stream.into_split();
        Self::from_transport(
            Box::new(read),
            Box::new(write),
            address,
            id,
            packet_limiter,
            server,
        )
    }

    /// A connection over any byte stream, such as the in-memory pipe of an integrated server.
    #[must_use]
    pub fn from_transport(
        read: JavaReadHalf,
        write: JavaWriteHalf,
        address: SocketAddr,
        id: u64,
        packet_limiter: PacketRateLimiter,
        server: Weak<Server>,
    ) -> Self {
        Self {
            id,
            address,
            peer_address: address,
            server_address: String::new(),
            version: AtomicCell::new(CURRENT_MC_VERSION),
            connection_state: AtomicCell::new(ConnectionState::HandShake),
            close_token: CancellationToken::new(),
            network_writer: TCPNetworkEncoder::new(BufWriter::new(write)),
            network_reader: TCPNetworkDecoder::new(BufReader::new(read)),
            gameprofile: None,
            config: None,
            brand: None,
            packet_limiter,
            login_started: false,
            login_since: None,
            login_success_sent: false,
            known_packs_requested: false,
            finish_config_sent: false,
            pending_stream_keys: None,
            requested_compression: None,
            resource_pack_task_finished: false,
            verify_token: None,
            session_key_exchange: None,
            vine_challenge: None,
            velocity_message_id: None,
            status_requested: false,
            write_timeout: Some(DEFAULT_WRITE_TIMEOUT),
            server,
        }
    }

    /// Sets how many seconds one write may take before the connection is closed (`0`: no limit).
    pub const fn set_write_timeout(&mut self, seconds: u64) {
        self.write_timeout = if seconds == 0 {
            None
        } else {
            Some(std::time::Duration::from_secs(seconds))
        };
    }

    /// Runs `write`, giving up after the write timeout. `None` when it took too long.
    async fn within_write_timeout<T>(
        limit: Option<std::time::Duration>,
        write: impl Future<Output = T>,
    ) -> Option<T> {
        match limit {
            Some(limit) => tokio::time::timeout(limit, write).await.ok(),
            None => Some(write.await),
        }
    }

    pub fn close(&self) {
        self.close_token.cancel();
    }

    pub fn is_closed(&self) -> bool {
        self.close_token.is_cancelled()
    }

    pub async fn await_close_interrupt(&self) {
        self.close_token.cancelled().await;
    }

    pub async fn set_encryption(&mut self, keys: &StreamKeys) -> Result<(), EncryptionError> {
        // Drain all unencrypted outgoing bytes before switching the wire cipher.
        // A failed flush is fatal; the client must not see mixed wire modes.
        Self::within_write_timeout(self.write_timeout, self.network_writer.flush())
            .await
            .ok_or_else(|| EncryptionError::UnencryptedFlushFailed("timed out".to_string()))?
            .map_err(|err| EncryptionError::UnencryptedFlushFailed(err.to_string()))?;
        self.network_writer
            .set_encryption(&keys.outbound_key, &keys.outbound_iv)
            .map_err(|_| EncryptionError::AlreadyEncrypted)?;
        self.network_reader
            .set_encryption(&keys.inbound_key, &keys.inbound_iv)
            .map_err(|_| EncryptionError::AlreadyEncrypted)?;
        Ok(())
    }

    pub fn set_compression(&mut self, compression: &CompressionInfo) {
        if compression.level > 9 {
            error!("Invalid compression level! Clients will not be able to read this!");
        }

        self.network_reader
            .set_compression(compression.threshold as usize);

        self.network_writer
            .set_compression((compression.threshold as usize, compression.level));
    }

    pub async fn get_packet(&mut self) -> Option<RawPacket> {
        // translated clients (a plugin rewrites the ids) keep the plain idle timeout
        if self.connection_state.load() == ConnectionState::Config
            && self.wire_version() == self.version.load()
        {
            return self.get_config_packet().await;
        }
        let close_token = self.close_token.clone();
        let in_login = matches!(
            self.connection_state.load(),
            ConnectionState::Login | ConnectionState::Transfer
        );
        let mut wait = HANDSHAKE_IDLE_TIMEOUT;
        let mut slow_login = false;
        if in_login {
            let since = *self.login_since.get_or_insert_with(std::time::Instant::now);
            let left = LOGIN_TIMEOUT.saturating_sub(since.elapsed());
            // a client that goes silent right after its login start hits the 30 s read timeout first in vanilla (600 server ticks take a
            // little longer than 30 s)
            if left + std::time::Duration::from_millis(500) < wait {
                wait = left;
                slow_login = true;
            }
        }
        let packet_result = tokio::select! {
            () = close_token.cancelled() => {
                debug!("Canceling pending connection packet processing");
                return None;
            },
            () = tokio::time::sleep(wait) => None,
            res = self.network_reader.get_raw_packet() => Some(res),
        };
        let Some(packet_result) = packet_result else {
            debug!(
                "Client {} sent nothing for {}s before finishing login, dropping it",
                self.id,
                wait.as_secs()
            );
            if slow_login {
                // vanilla `ServerLoginPacketListenerImpl.tick`: 600 ticks in the login state; the 30 s read timeout closes the connection without a packet
                self.kick(TextComponent::translate_cross(
                    translation::java::MULTIPLAYER_DISCONNECT_SLOW_LOGIN,
                    translation::java::MULTIPLAYER_DISCONNECT_SLOW_LOGIN,
                    [],
                ))
                .await;
            }
            return None;
        };

        match packet_result {
            Ok(packet) => Some(packet),
            Err(err) => {
                if !matches!(err, PacketDecodeError::ConnectionClosed) {
                    debug!("Failed to decode packet from client {}: {}", self.id, err);
                    let text = format!("Error while reading incoming packet {err}");
                    self.kick(TextComponent::text(text)).await;
                }
                None
            }
        }
    }

    /// Vanilla `ServerConfigurationPacketListenerImpl.tick` -> `keepConnectionAlive`: while the client is quiet
    /// (a resource pack prompt, the code of conduct) it gets a keep alive every 15 s and answering keeps it connected.
    async fn get_config_packet(&mut self) -> Option<RawPacket> {
        let close_token = self.close_token.clone();
        let version = self.wire_version();
        let write_timeout = self.write_timeout;
        let mut keep_alive_sent = false;
        // pinned across the timer wake ups: dropping a half done read would lose bytes
        let packet_result = {
            let read = self.network_reader.get_raw_packet();
            tokio::pin!(read);
            loop {
                tokio::select! {
                    () = close_token.cancelled() => return None,
                    result = &mut read => break Some(result),
                    () = tokio::time::sleep(CONFIG_KEEP_ALIVE_INTERVAL) => {
                        if keep_alive_sent {
                            break None;
                        }
                        keep_alive_sent = true;
                        let id = std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map_or(0, |since| since.as_millis() as i64);
                        if let Ok(data) = JavaClient::serialize_packet_for_version(
                            &CConfigKeepAlive::new(id),
                            version,
                        ) {
                            let writer = &mut self.network_writer;
                            let sent = Self::within_write_timeout(write_timeout, async {
                                if writer.write_packet(data).await.is_ok() {
                                    let _ = writer.flush().await;
                                }
                            })
                            .await;
                            if sent.is_none() {
                                break None;
                            }
                        }
                    }
                }
            }
        };
        match packet_result {
            Some(Ok(packet)) => Some(packet),
            Some(Err(err)) => {
                if !matches!(err, PacketDecodeError::ConnectionClosed) {
                    debug!("Failed to decode packet from client {}: {}", self.id, err);
                    let text = format!("Error while reading incoming packet {err}");
                    self.kick(TextComponent::text(text)).await;
                }
                None
            }
            // nothing for 30 s: vanilla's read timeout closes without a packet
            None => {
                debug!("Client {} timed out during configuration", self.id);
                self.close();
                None
            }
        }
    }

    /// The version this connection's packets are encoded in (see [`super::wire_version`]).
    #[must_use]
    pub fn wire_version(&self) -> JavaMinecraftVersion {
        super::wire_version(self.version.load())
    }

    /// Server for the connection packet events, only for clients below 26.3 after handshake.
    fn translating_server(&self) -> Option<Arc<Server>> {
        if super::wire_version(self.version.load()) == self.version.load()
            || self.connection_state.load() == ConnectionState::HandShake
        {
            return None;
        }
        self.server.upgrade()
    }

    /// Encoded in the client's version when supported natively, else as 26.3 for
    /// `JavaConnectionPacketSentEvent` to rewrite.
    pub async fn send_packet_now<P: ClientPacket>(&mut self, packet: &P) {
        let mut packet_buf = Vec::new();
        if let Err(err) =
            JavaClient::write_packet_for_version(packet, self.wire_version(), &mut packet_buf)
        {
            error!("Failed to write packet: {err:?}");
            return;
        }
        let (payload, extras) = self.translate_outgoing(Bytes::from(packet_buf)).await;
        let id = self.id;
        let writer = &mut self.network_writer;
        let sent = Self::within_write_timeout(self.write_timeout, async {
            if let Some(payload) = payload
                && let Err(err) = writer.write_packet(payload).await
            {
                warn!("Failed to send packet to client {id}: {err}");
            }
            for extra in extras {
                if let Err(err) = writer.write_packet(extra).await {
                    warn!("Failed to send extra packet to client {id}: {err}");
                }
            }
            let _ = writer.flush().await;
        })
        .await;
        if sent.is_none() {
            debug!("Client {id} did not take a packet in time, dropping it");
            self.close();
        }
    }

    fn frame_raw_packet(packet_id: i32, payload: &[u8]) -> Option<Bytes> {
        let mut framed = Vec::with_capacity(5 + payload.len());
        framed.write_var_int(&VarInt(packet_id)).ok()?;
        framed.extend_from_slice(payload);
        Some(framed.into())
    }

    /// `JavaConnectionPacketSentEvent` with the 26.3 packet. `(None, extras)` when cancelled.
    async fn translate_outgoing(&self, packet_data: Bytes) -> (Option<Bytes>, Vec<Bytes>) {
        let Some(server) = self.translating_server() else {
            return (Some(packet_data), Vec::new());
        };
        if !server
            .plugin_manager
            .has_handlers::<JavaConnectionPacketSentEvent>()
        {
            return (Some(packet_data), Vec::new());
        }

        let mut reader = &packet_data[..];
        let Ok(packet_id) = reader.get_var_int() else {
            return (Some(packet_data), Vec::new());
        };
        let payload = packet_data.slice(packet_data.len() - reader.len()..);
        let mut event = JavaConnectionPacketSentEvent::new(
            self.id,
            self.version.load(),
            self.connection_state.load(),
            packet_id.0,
            payload,
        );
        server.plugin_manager.fire(&server, &mut event).await;
        let extras = event
            .extra_packets
            .iter()
            .filter_map(|(id, payload)| Self::frame_raw_packet(*id, payload))
            .collect();
        if event.cancelled {
            return (None, extras);
        }

        (
            Self::frame_raw_packet(event.packet_id, &event.payload),
            extras,
        )
    }

    /// `JavaConnectionPacketReceivedEvent` with the client's packet; handlers rewrite it to 26.3.
    /// `None` when cancelled.
    async fn translate_incoming(&self, packet: &RawPacket) -> Option<RawPacket> {
        let unchanged = || RawPacket {
            id: packet.id,
            payload: packet.payload.clone(),
        };
        let Some(server) = self.translating_server() else {
            return Some(unchanged());
        };
        if !server
            .plugin_manager
            .has_handlers::<JavaConnectionPacketReceivedEvent>()
        {
            return Some(unchanged());
        }

        let mut event = JavaConnectionPacketReceivedEvent::new(
            self.id,
            self.version.load(),
            self.connection_state.load(),
            packet.id,
            packet.payload.clone(),
        );
        server.plugin_manager.fire(&server, &mut event).await;
        (!event.cancelled).then(|| RawPacket {
            id: event.packet_id,
            payload: event.payload,
        })
    }

    pub async fn kick(&mut self, reason: TextComponent) {
        match self.connection_state.load() {
            // After `login_finished` vanilla's outbound protocol has moved on: `login_disconnect` cannot be encoded and the connection just closes.
            // A transfer login (handshake intent 3) uses the login protocol too.
            ConnectionState::Login | ConnectionState::Transfer if !self.login_success_sent => {
                self.send_packet_now(&CLoginDisconnect::new(
                    serde_json::to_string(&reason.0).unwrap_or_else(|_| String::new()),
                ))
                .await;
            }
            ConnectionState::Config => {
                self.send_packet_now(&CConfigDisconnectText::new(&reason))
                    .await;
            }
            ConnectionState::Play => {
                self.send_packet_now(&CPlayDisconnect::new(&reason)).await;
            }
            _ => {}
        }
        // Vanilla `ServerLoginPacketListenerImpl.disconnect`.
        if matches!(
            self.connection_state.load(),
            ConnectionState::Login | ConnectionState::Transfer | ConnectionState::Config
        ) {
            let who = self.gameprofile.as_ref().map_or_else(
                || format!("connection {}", self.id),
                |profile| profile.name.clone(),
            );
            tracing::info!("Disconnecting {who}: {}", reason.get_text());
        }
        self.close();
    }

    /// Reads the PROXY protocol header a proxy in `trusted` puts first. `false` closes the
    /// connection: the peer is not such a proxy, or it sent no valid header.
    async fn read_haproxy_header(&mut self, trusted: &[String]) -> bool {
        if !pepo_config::networking::proxy::is_trusted_proxy(trusted, self.peer_address.ip()) {
            debug!(
                "Client {} is not a trusted proxy, dropping it (see networking.proxy.haproxy.trusted_proxies)",
                self.id
            );
            return false;
        }
        let Some(reader) = self.network_reader.reader_mut() else {
            return false;
        };
        let close_token = self.close_token.clone();
        let result = tokio::select! {
            () = close_token.cancelled() => {
                debug!("Canceling pending connection HAProxy header read");
                return false;
            },
            () = tokio::time::sleep(HANDSHAKE_IDLE_TIMEOUT) => {
                debug!(
                    "Client {} sent no HAProxy header for {}s, dropping it",
                    self.id,
                    HANDSHAKE_IDLE_TIMEOUT.as_secs()
                );
                return false;
            },
            res = crate::net::proxy::haproxy::read_header(reader) => res,
        };

        match result {
            Ok(Some(address)) => {
                debug!("Updated address from HAProxy header for client {}", self.id);
                self.address = address;
                true
            }
            Ok(None) => true,
            Err(err) => {
                debug!(
                    "Failed to read HAProxy header from client {}: {}",
                    self.id, err
                );
                false
            }
        }
    }

    pub async fn handle_login_sequence(&mut self, server: &Arc<Server>) -> PacketHandlerResult {
        let proxy = &server.advanced_config.networking.proxy;
        if proxy.enabled
            && proxy.haproxy.enabled
            && !self
                .read_haproxy_header(&proxy.haproxy.trusted_proxies)
                .await
        {
            return PacketHandlerResult::Stop;
        }

        // A kick closes the connection: packets the client had already sent are not handled any more.
        while !self.is_closed()
            && let Some(packet) = self.get_packet().await
        {
            if !self.packet_limiter.check_packet() {
                warn!(
                    "Pending client {} exceeded packet rate limit (rate: {}/s)",
                    self.id,
                    self.packet_limiter.max_rate()
                );
                self.kick(TextComponent::text(
                    server
                        .advanced_config
                        .networking
                        .java
                        .packet_limiter
                        .kick_message
                        .clone(),
                ))
                .await;
                return PacketHandlerResult::Stop;
            }

            match self.handle_packet(server, &packet).await {
                Ok(result) => {
                    if let Some(result) = result {
                        return result;
                    }
                }
                Err(error) => {
                    let text = format!("Error while reading incoming packet {error}");
                    debug!(
                        "Failed to read incoming packet with id {}: {}",
                        packet.id, error
                    );
                    self.kick(TextComponent::text(text)).await;
                }
            }
        }
        PacketHandlerResult::Stop
    }

    pub async fn handle_packet(
        &mut self,
        server: &Arc<Server>,
        packet: &RawPacket,
    ) -> Result<Option<PacketHandlerResult>, ReadingError> {
        let Some(packet) = self.translate_incoming(packet).await else {
            return Ok(None);
        };
        let packet = &packet;
        match self.connection_state.load() {
            ConnectionState::HandShake => self.handle_handshake_packet(server, packet).await,
            ConnectionState::Status => self.handle_status_packet(server, packet).await,
            ConnectionState::Login | ConnectionState::Transfer => {
                self.handle_login_packet(server, packet).await
            }
            ConnectionState::Config => self.handle_config_packet(server, packet).await,
            ConnectionState::Play => Ok(None),
        }
    }

    async fn handle_handshake_packet(
        &mut self,
        server: &Arc<Server>,
        packet: &RawPacket,
    ) -> Result<Option<PacketHandlerResult>, ReadingError> {
        debug!("Handling handshake group");
        let mut payload = &packet.payload[..];
        match packet.id {
            0 => {
                let handshake = pepo_protocol::java::server::handshake::SHandShake::read(
                    &mut payload,
                    &CURRENT_MC_VERSION,
                )?;
                // Vanilla 26.4's `ClientIntentionPacket` codec rejects a host name over `MAX_HOST_LENGTH` (1024)
                // characters and any packet with bytes left over.
                let proxy = &server.advanced_config.networking.proxy;
                let max_host = max_handshake_host_length(proxy.enabled && proxy.bungeecord.enabled);
                if !payload.is_empty() || handshake.server_address.chars().count() > max_host {
                    return Err(ReadingError::Message(
                        "Handshake packet is malformed".to_string(),
                    ));
                }
                self.handle_handshake(server, handshake).await;
                Ok(None)
            }
            _ => Err(ReadingError::Message(format!(
                "Failed to handle packet id {} in Handshake State",
                packet.id
            ))),
        }
    }

    async fn handle_status_packet(
        &mut self,
        server: &Arc<Server>,
        packet: &RawPacket,
    ) -> Result<Option<PacketHandlerResult>, ReadingError> {
        debug!("Handling status group");
        let mut payload = &packet.payload[..];
        let version = self.wire_version();

        match packet.id {
            id if id == pepo_protocol::java::server::status::SStatusRequest::to_id(version) => {
                if !payload.is_empty() {
                    return Err(ReadingError::Message(
                        "Status request has trailing bytes".to_string(),
                    ));
                }
                // Vanilla `ServerStatusPacketListenerImpl`: the status is sent once per connection.
                if self.status_requested {
                    self.close();
                    return Ok(Some(PacketHandlerResult::Stop));
                }
                self.status_requested = true;
                self.handle_status_request(server).await;
                Ok(None)
            }
            id if id == pepo_protocol::java::server::status::SStatusPingRequest::to_id(version) => {
                self.handle_ping_request(
                    pepo_protocol::java::server::status::SStatusPingRequest::read(
                        &mut payload,
                        &version,
                    )?,
                )
                .await;
                Ok(None)
            }
            _ => Err(ReadingError::Message(format!(
                "Failed to handle java client packet id {} in Status State",
                packet.id
            ))),
        }
    }

    async fn handle_login_packet(
        &mut self,
        server: &Arc<Server>,
        packet: &RawPacket,
    ) -> Result<Option<PacketHandlerResult>, ReadingError> {
        debug!("Handling login group");
        let mut payload = &packet.payload[..];
        let version = self.wire_version();

        match packet.id {
            id if id == pepo_protocol::java::server::login::SLoginStart::to_id(version) => {
                let Ok(start) =
                    pepo_protocol::java::server::login::SLoginStart::read(&mut payload, &version)
                else {
                    // Vanilla `Connection.exceptionCaught` on a decoder error (e.g. a name over 16 characters).
                    self.kick(TextComponent::translate_cross(
                        translation::java::DISCONNECT_GENERICREASON,
                        translation::java::DISCONNECT_GENERICREASON,
                        [TextComponent::text(
                            "Internal Exception: io.netty.handler.codec.DecoderException: Failed to decode packet 'serverbound/minecraft:hello'",
                        )],
                    ))
                    .await;
                    return Ok(Some(PacketHandlerResult::Stop));
                };
                // Vanilla's codec rejects a login hello with bytes left over.
                if !payload.is_empty() {
                    return Err(ReadingError::Message(
                        "Login start has trailing bytes".to_string(),
                    ));
                }
                Ok(self.handle_login_start(server, start).await)
            }
            id if id == pepo_protocol::java::server::login::SEncryptionResponse::to_id(version) => {
                Ok(self
                    .handle_encryption_response(
                        server,
                        pepo_protocol::java::server::login::SEncryptionResponse::read(
                            &mut payload,
                            &version,
                        )?,
                    )
                    .await)
            }
            id if id
                == pepo_protocol::java::server::login::SLoginPluginResponse::to_id(version) =>
            {
                Ok(self
                    .handle_plugin_response(
                        server,
                        pepo_protocol::java::server::login::SLoginPluginResponse::read(
                            &mut payload,
                            &version,
                        )?,
                    )
                    .await)
            }
            id if id
                == pepo_protocol::java::server::login::SLoginCookieResponse::to_id(version) =>
            {
                self.handle_login_cookie_response(
                    &pepo_protocol::java::server::login::SLoginCookieResponse::read(
                        &mut payload,
                        &version,
                    )?,
                )
                .await;
                Ok(Some(PacketHandlerResult::Stop))
            }
            id if id == pepo_protocol::java::server::login::SOptionsApplied::to_id(version) => {
                Ok(self.handle_options_applied(server).await)
            }
            id if id == pepo_protocol::java::server::login::SLoginAcknowledged::to_id(version) => {
                Ok(self.handle_login_acknowledged(server).await)
            }
            _ => Err(ReadingError::Message(format!(
                "Failed to handle packet id {} in Login State",
                packet.id
            ))),
        }
    }

    async fn handle_config_packet(
        &mut self,
        server: &Arc<Server>,
        packet: &RawPacket,
    ) -> Result<Option<PacketHandlerResult>, ReadingError> {
        debug!("Handling config group");
        let mut payload = &packet.payload[..];
        let version = self.wire_version();

        match packet.id {
            id if id == SClientInformationConfig::to_id(version) => {
                self.handle_client_information_config(SClientInformationConfig::read(
                    &mut payload,
                    &version,
                )?)
                .await;
                Ok(None)
            }
            id if id == SPluginMessage::to_id(version) => {
                self.handle_plugin_message(SPluginMessage::read(&mut payload, &version)?)
                    .await;
                Ok(None)
            }
            id if id == SAcknowledgeFinishConfig::to_id(version) => {
                // else a required resource pack could be skipped by answering early
                if !self.finish_config_sent {
                    self.kick(TextComponent::translate("disconnect.packetError", []))
                        .await;
                    return Ok(Some(PacketHandlerResult::Stop));
                }
                let Some(profile) = self.gameprofile.clone() else {
                    return Ok(Some(PacketHandlerResult::Stop));
                };
                let config = self.config.clone().unwrap_or_default();
                self.connection_state.store(ConnectionState::Play);
                // Vanilla `handleConfigurationFinished` runs the whole `canPlayerLogin` again.
                if let Some(reason) = can_not_join(&profile, &self.address, server)
                    .await
                    .or_else(|| crate::net::server_full_for(&profile, server))
                {
                    self.kick(reason).await;
                    Ok(Some(PacketHandlerResult::Stop))
                } else {
                    Ok(Some(PacketHandlerResult::ReadyToPlay(profile, config)))
                }
            }
            id if id == SKnownPacks::to_id(version) => {
                let packs = SKnownPacks::read(&mut payload, &version)?;
                if !std::mem::take(&mut self.known_packs_requested) {
                    self.kick(TextComponent::translate("disconnect.packetError", []))
                        .await;
                    return Ok(Some(PacketHandlerResult::Stop));
                }
                self.handle_known_packs(server, &packs.known_packs).await;
                Ok(None)
            }
            id if id == SKeepAlive::to_id(version) => {
                let _keep_alive = SKeepAlive::read(&mut payload, &version)?;
                Ok(None)
            }
            id if id == SConfigResourcePack::to_id(version) => {
                self.handle_resource_pack_response(
                    server,
                    SConfigResourcePack::read(&mut payload, &version)?,
                )
                .await;
                Ok(None)
            }
            id if id == SConfigCookieResponse::to_id(version) => {
                self.handle_config_cookie_response(&SConfigCookieResponse::read(
                    &mut payload,
                    &version,
                )?)
                .await;
                Ok(None)
            }
            // vanilla hands it to `MinecraftServer.handleCustomClickAction`, which ignores unknown ids
            id if id == SConfigCustomClickAction::to_id(version) => {
                let click = SConfigCustomClickAction::read(&mut payload, &version)?;
                debug!(
                    "Custom click action during configuration: {}",
                    click.action_id
                );
                Ok(None)
            }
            id if id == SConfigPong::to_id(version) => {
                let _pong = SConfigPong::read(&mut payload, &version)?;
                Ok(None)
            }
            id if id == SAcceptCodeOfConduct::to_id(version) => {
                let _accept = SAcceptCodeOfConduct::read(&mut payload, &version)?;
                Ok(None)
            }
            _ => Err(ReadingError::Message(format!(
                "Failed to handle packet id {} in Config State",
                packet.id
            ))),
        }
    }

    pub async fn handle_client_information_config(
        &mut self,
        client_information: SClientInformationConfig<'_>,
    ) {
        debug!("Handling client settings");
        if let (Ok(main_hand), Ok(chat_mode)) = (
            Hand::try_from(client_information.main_hand.0),
            ChatMode::try_from(client_information.chat_mode.0),
        ) {
            self.config = Some(PlayerConfig {
                locale: client_information.locale.to_string(),
                view_distance: NonZero::new(client_information.view_distance as u8)
                    .unwrap_or(NonZero::<u8>::MIN),
                chat_mode,
                chat_colors: client_information.chat_colors,
                skin_parts: client_information.skin_parts,
                main_hand,
                text_filtering: client_information.text_filtering,
                server_listing: client_information.server_listing,
            });
        } else {
            self.kick(TextComponent::text("Invalid hand or chat type"))
                .await;
        }
    }

    pub async fn handle_plugin_message(&mut self, plugin_message: SPluginMessage<'_>) {
        debug!("Handling plugin message");
        if plugin_message.channel.starts_with(BRAND_CHANNEL_PREFIX) {
            debug!("Got a client brand");
            match core::str::from_utf8(plugin_message.data) {
                Ok(brand) => self.brand = Some(brand.to_string()),
                Err(e) => self.kick(TextComponent::text(e.to_string())).await,
            }
        }
    }

    pub async fn handle_resource_pack_response(
        &mut self,
        server: &Server,
        packet: SConfigResourcePack,
    ) {
        let resource_config = &server.advanced_config.resource_pack.java;
        if resource_config.enabled {
            use pepo_protocol::java::server::config::ResourcePackResponseResult;
            let result = packet.response_result();
            // vanilla `ServerCommonPacketListenerImpl.handleResourcePackResponse`: only a refusal of a required pack disconnects
            if matches!(result, ResourcePackResponseResult::Declined) && resource_config.force {
                self.kick(TextComponent::translate(
                    "multiplayer.requiredTexturePrompt.disconnect",
                    [],
                ))
                .await;
                return;
            }
            // `Action.isTerminal`: everything but accepted and downloaded finishes the configuration task; a second one kicks
            let terminal = !matches!(
                result,
                ResourcePackResponseResult::Accepted | ResourcePackResponseResult::Downloaded
            );
            if terminal && !self.resource_pack_task_finished {
                self.resource_pack_task_finished = true;
                self.start_known_packs(server).await;
            } else if terminal {
                // 26.4: finishing a task that is no longer the current one is a protocol error
                self.kick(TextComponent::translate("disconnect.packetError", []))
                    .await;
            }
        }
    }

    pub async fn handle_config_cookie_response(&mut self, packet: &SConfigCookieResponse<'_>) {
        debug!(
            "Received cookie_response[config]: key: \"{}\", payload_length: \"{:?}\"",
            packet.key,
            packet.payload.as_ref().map(|p| p.len())
        );
        // vanilla `ServerCommonPacketListenerImpl.handleCookieResponse`: no cookie was requested
        self.kick(TextComponent::translate_cross(
            translation::java::MULTIPLAYER_DISCONNECT_UNEXPECTED_QUERY_RESPONSE,
            translation::java::MULTIPLAYER_DISCONNECT_UNEXPECTED_QUERY_RESPONSE,
            [],
        ))
        .await;
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Weak;
    use std::time::Duration;

    use super::PendingConnection;
    use crate::net::PacketRateLimiter;
    use pepo_protocol::java::client::login::CLoginDisconnect;

    fn pending(peer: &str, buffer: usize) -> (PendingConnection, tokio::io::DuplexStream) {
        let (ours, theirs) = tokio::io::duplex(buffer);
        let (read, write) = tokio::io::split(ours);
        let pending = PendingConnection::from_transport(
            Box::new(read),
            Box::new(write),
            peer.parse().unwrap(),
            0,
            PacketRateLimiter::new(false, 0.0, 0.0),
            Weak::new(),
        );
        (pending, theirs)
    }

    /// A packet far larger than the pipe, which nobody reads from.
    fn large_packet() -> CLoginDisconnect {
        CLoginDisconnect::new("x".repeat(30_000))
    }

    #[tokio::test(start_paused = true)]
    async fn without_a_write_timeout_a_write_nobody_reads_never_ends() {
        let (mut pending, _unread) = pending("203.0.113.7:50000", 64);
        pending
            .connection_state
            .store(pepo_protocol::ConnectionState::Login);
        pending.set_write_timeout(0);
        let packet = large_packet();
        let sent = tokio::time::timeout(
            Duration::from_secs(100_000),
            pending.send_packet_now(&packet),
        );
        assert!(sent.await.is_err());
    }

    #[tokio::test(start_paused = true)]
    async fn a_write_nobody_reads_ends_and_closes_the_connection() {
        let (mut pending, _unread) = pending("203.0.113.7:50000", 64);
        pending
            .connection_state
            .store(pepo_protocol::ConnectionState::Login);
        let packet = large_packet();
        let started = tokio::time::Instant::now();
        let sent = tokio::time::timeout(Duration::from_secs(600), pending.send_packet_now(&packet));
        assert!(sent.await.is_ok());
        assert_eq!(started.elapsed(), super::DEFAULT_WRITE_TIMEOUT);
        assert!(pending.is_closed());

        // a kick goes through the same write
        let (mut pending, _unread) = pending_with_state("203.0.113.7:50000", 64);
        pending.set_write_timeout(5);
        let kicked = tokio::time::timeout(
            Duration::from_secs(600),
            pending.kick(pepo_util::text::TextComponent::text("x".repeat(30_000))),
        );
        assert!(kicked.await.is_ok());
        assert!(pending.is_closed());
    }

    fn pending_with_state(
        peer: &str,
        buffer: usize,
    ) -> (PendingConnection, tokio::io::DuplexStream) {
        let (pending, theirs) = pending(peer, buffer);
        pending
            .connection_state
            .store(pepo_protocol::ConnectionState::Login);
        (pending, theirs)
    }

    #[tokio::test(start_paused = true)]
    async fn a_write_that_is_read_is_not_cut_short() {
        let (mut pending, mut theirs) = pending_with_state("203.0.113.7:50000", 64);
        let reader = tokio::spawn(async move {
            let mut received = Vec::new();
            let _ = tokio::io::AsyncReadExt::read_to_end(&mut theirs, &mut received).await;
            received.len()
        });
        pending.send_packet_now(&large_packet()).await;
        assert!(!pending.is_closed());
        drop(pending);
        assert!(reader.await.unwrap() > 30_000);
    }
}
