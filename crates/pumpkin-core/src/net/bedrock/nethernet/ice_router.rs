use std::{
    collections::{HashMap, VecDeque},
    io::Error,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    sync::Weak,
};

use hmac::{Hmac, KeyInit, Mac};
use sha1::Sha1;
use tokio::net::UdpSocket;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use tracing::trace;

use super::discovery::{
    Packet as DiscoveryPacket, decode_packet, encode_discovery_response, encode_message,
};
use super::ice_socket::IceSocket;
use crate::server::Server;

enum Command {
    Register {
        ufrag: String,
        password: String,
        internal: SocketAddr,
        candidates: Vec<SocketAddr>,
    },
    Remove {
        ufrag: String,
        internal: SocketAddr,
    },
}

/// Addresses one session may be reached from at a time.
const MAX_SOURCES: usize = 8;
/// Bytes sent to an address before it has answered a check: enough for the handshake to start
/// without waiting for that answer.
const UNCONFIRMED_BYTES: usize = 16 * 1024;
/// Connectivity checks whose answer is still awaited, per session and direction.
const MAX_CHECKS: usize = 32;

type Transaction = [u8; 12];

/// Where one session's peer is.
///
/// A UDP source address proves nothing, so the session's stream only goes to an address that
/// has answered one of the server's own connectivity checks, which nobody can do without
/// receiving it there. Before the first answer only [`UNCONFIRMED_BYTES`] are sent.
struct Route {
    ufrag: String,
    /// The server's ICE password, which signs the peer's connectivity checks.
    password: String,
    candidates: Vec<SocketAddr>,
    /// The source of the last signed check; the server's checks go there.
    checked: Option<SocketAddr>,
    /// The last address that answered a check of the server.
    confirmed: Option<SocketAddr>,
    /// Room left of [`UNCONFIRMED_BYTES`].
    unconfirmed_budget: usize,
    /// The addresses whose packets belong to this session.
    sources: VecDeque<SocketAddr>,
    /// Checks of the server that were sent, and where to.
    sent: VecDeque<(Transaction, SocketAddr)>,
    /// Checks of the peer, and where from.
    received: VecDeque<(Transaction, SocketAddr)>,
}

impl Route {
    const fn new(ufrag: String, password: String, candidates: Vec<SocketAddr>) -> Self {
        Self {
            ufrag,
            password,
            candidates,
            checked: None,
            confirmed: None,
            unconfirmed_budget: UNCONFIRMED_BYTES,
            sources: VecDeque::new(),
            sent: VecDeque::new(),
            received: VecDeque::new(),
        }
    }

    /// A check naming this session's user, to be believed only when it is signed.
    fn signed_check(&mut self, packet: &[u8], source: SocketAddr) -> bool {
        if !has_valid_integrity(packet, self.password.as_bytes()) {
            return false;
        }
        self.checked = Some(source);
        if let Some(transaction) = transaction(packet) {
            remember(&mut self.received, (transaction, source));
        }
        true
    }

    /// Takes a packet as the answer to a check of the server, sent to where it came from.
    fn answer(&mut self, packet: &[u8], source: SocketAddr) -> bool {
        if stun_class(packet) != Some(StunClass::Response)
            || !transaction(packet).is_some_and(|id| self.sent.contains(&(id, source)))
        {
            return false;
        }
        self.confirmed = Some(source);
        true
    }

    /// Remembers `source` as one of this session's and returns the address it replaces.
    fn add_source(&mut self, source: SocketAddr) -> Option<SocketAddr> {
        if self.sources.contains(&source) {
            return None;
        }
        self.sources.push_back(source);
        if self.sources.len() <= MAX_SOURCES {
            return None;
        }
        let oldest = self
            .sources
            .iter()
            .position(|address| Some(*address) != self.confirmed)?;
        self.sources.remove(oldest)
    }

    /// Where a packet of the server's ICE agent goes.
    fn target(&mut self, packet: &[u8]) -> Option<SocketAddr> {
        let checked = self.checked.or_else(|| self.candidates.first().copied());
        match stun_class(packet) {
            Some(StunClass::Request) => {
                if let (Some(id), Some(target)) = (transaction(packet), checked) {
                    remember(&mut self.sent, (id, target));
                }
                checked
            }
            // An answer goes back to whoever asked
            Some(StunClass::Response) => transaction(packet)
                .and_then(|id| {
                    self.received
                        .iter()
                        .rev()
                        .find(|(transaction, _)| *transaction == id)
                })
                .map(|(_, source)| *source)
                .or(checked),
            Some(StunClass::Indication) => checked,
            None => self.confirmed.or_else(|| {
                self.unconfirmed_budget = self.unconfirmed_budget.checked_sub(packet.len())?;
                checked
            }),
        }
    }
}

fn remember(list: &mut VecDeque<(Transaction, SocketAddr)>, check: (Transaction, SocketAddr)) {
    if list.len() >= MAX_CHECKS {
        list.pop_front();
    }
    list.push_back(check);
}

#[derive(Debug, PartialEq, Eq)]
enum StunClass {
    Request,
    Indication,
    Response,
}

fn is_stun(packet: &[u8]) -> bool {
    packet.len() >= 20 && packet[0] < 4 && packet[4..8] == [0x21, 0x12, 0xa4, 0x42]
}

fn stun_class(packet: &[u8]) -> Option<StunClass> {
    if !is_stun(packet) {
        return None;
    }
    Some(match u16::from_be_bytes([packet[0], packet[1]]) & 0x0110 {
        0x0000 => StunClass::Request,
        0x0010 => StunClass::Indication,
        _ => StunClass::Response,
    })
}

fn transaction(packet: &[u8]) -> Option<Transaction> {
    packet.get(8..20)?.try_into().ok()
}

/// Whether the `MESSAGE-INTEGRITY` of a STUN message was made with `password` (RFC 5389).
fn has_valid_integrity(packet: &[u8], password: &[u8]) -> bool {
    const MESSAGE_INTEGRITY: u16 = 0x0008;
    let Some((offset, value)) = stun_attribute(packet, MESSAGE_INTEGRITY) else {
        return false;
    };
    if value.len() != 20 {
        return false;
    }
    // The signature covers the message before it, with the length the message had then
    let mut signed = packet[..offset].to_vec();
    let Ok(length) = u16::try_from(offset + 24 - 20) else {
        return false;
    };
    signed[2..4].copy_from_slice(&length.to_be_bytes());
    let Ok(mut mac) = <Hmac<Sha1> as KeyInit>::new_from_slice(password) else {
        return false;
    };
    mac.update(&signed);
    mac.verify_slice(value).is_ok()
}

/// Routes every direct-IP peer through Pumpkin's one public Bedrock UDP socket.
pub(super) struct IceRouter {
    internal_addr: SocketAddr,
    public_addr: SocketAddr,
    commands: mpsc::UnboundedSender<Command>,
}

pub(super) struct Registration {
    ufrag: String,
    internal: SocketAddr,
    commands: mpsc::UnboundedSender<Command>,
}

impl Drop for Registration {
    fn drop(&mut self) {
        let _ = self.commands.send(Command::Remove {
            ufrag: self.ufrag.clone(),
            internal: self.internal,
        });
    }
}

impl IceRouter {
    pub(super) async fn bind(
        public: IceSocket,
        server: Weak<Server>,
        server_guid: u64,
        stop: CancellationToken,
    ) -> Result<Self, Error> {
        let public_addr = public.local_addr()?;
        let internal = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let internal_addr = internal.local_addr()?;
        let (commands, receiver) = mpsc::unbounded_channel();
        tokio::spawn(run(public, internal, receiver, server, server_guid, stop));
        Ok(Self {
            internal_addr,
            public_addr,
            commands,
        })
    }

    pub(super) const fn internal_addr(&self) -> SocketAddr {
        self.internal_addr
    }

    pub(super) const fn public_addr(&self) -> SocketAddr {
        self.public_addr
    }

    pub(super) fn register(
        &self,
        ufrag: String,
        password: String,
        internal: SocketAddr,
        candidates: Vec<SocketAddr>,
    ) -> Registration {
        let _ = self.commands.send(Command::Register {
            ufrag: ufrag.clone(),
            password,
            internal,
            candidates,
        });
        Registration {
            ufrag,
            internal,
            commands: self.commands.clone(),
        }
    }
}

async fn run(
    public: IceSocket,
    internal_socket: UdpSocket,
    mut commands: mpsc::UnboundedReceiver<Command>,
    server: Weak<Server>,
    server_guid: u64,
    stop: CancellationToken,
) {
    let advertisement_id: u64 = rand::random();
    let mut routes = HashMap::<SocketAddr, Route>::new();
    let mut by_ufrag = HashMap::<String, SocketAddr>::new();
    let mut by_remote = HashMap::<SocketAddr, SocketAddr>::new();
    let mut public_buffer = vec![0; u16::MAX as usize];
    let mut internal_buffer = vec![0; u16::MAX as usize];

    loop {
        tokio::select! {
            () = stop.cancelled() => break,
            Some(command) = commands.recv() => match command {
                Command::Register { ufrag, password, internal, candidates } => {
                    let route = Route::new(ufrag.clone(), password, candidates);
                    if let Some(old) = routes.insert(internal, route) {
                        by_ufrag.remove(&old.ufrag);
                        by_remote.retain(|_, route| *route != internal);
                    }
                    by_ufrag.insert(ufrag, internal);
                }
                Command::Remove { ufrag, internal } => {
                    if routes.get(&internal).is_some_and(|route| route.ufrag == ufrag) {
                        routes.remove(&internal);
                        by_ufrag.remove(&ufrag);
                        by_remote.retain(|_, route| *route != internal);
                    }
                }
            },
            result = public.recv_from(&mut public_buffer) => match result {
                Ok((length, remote)) => {
                    let packet = &public_buffer[..length];
                    let internal = route_inbound(
                        &mut routes,
                        &by_ufrag,
                        &mut by_remote,
                        packet,
                        remote,
                    );
                    match internal {
                        Inbound::Session(internal) => {
                            if let Err(error) = internal_socket.send_to(packet, internal).await {
                                trace!(%remote, %internal, %error, "Failed to route inbound NetherNet ICE packet");
                            }
                        }
                        Inbound::Refused => {
                            trace!(%remote, "Dropped a NetherNet connectivity check with a wrong signature");
                        }
                        Inbound::Unknown => {
                            handle_unroutable(
                                packet,
                                remote,
                                &public,
                                &server,
                                server_guid,
                                advertisement_id,
                            )
                            .await;
                        }
                    }
                }
                Err(error) => trace!(%error, "Failed to receive NetherNet ICE packet"),
            },
            result = internal_socket.recv_from(&mut internal_buffer) => match result {
                Ok((length, internal)) => {
                    let target = routes
                        .get_mut(&internal)
                        .and_then(|route| route.target(&internal_buffer[..length]));
                    if let Some(target) = target {
                        if let Err(error) = public.send_to(&internal_buffer[..length], target).await {
                            trace!(%target, %internal, %error, "Failed to route outbound NetherNet ICE packet");
                        }
                    } else {
                        trace!(%internal, length, "Dropped NetherNet ICE packet without a remote route");
                    }
                }
                Err(error) => trace!(%error, "Failed to receive internal NetherNet ICE packet"),
            },
        }
    }
}

enum Inbound {
    Session(SocketAddr),
    Refused,
    Unknown,
}

/// The session a packet from `remote` belongs to.
fn route_inbound(
    routes: &mut HashMap<SocketAddr, Route>,
    by_ufrag: &HashMap<String, SocketAddr>,
    by_remote: &mut HashMap<SocketAddr, SocketAddr>,
    packet: &[u8],
    remote: SocketAddr,
) -> Inbound {
    let named = stun_username(packet).and_then(|username| {
        username
            .split(':')
            .find_map(|ufrag| by_ufrag.get(ufrag).copied())
    });
    let internal = if let Some(internal) = named {
        if !routes
            .get_mut(&internal)
            .is_some_and(|route| route.signed_check(packet, remote))
        {
            return Inbound::Refused;
        }
        internal
    } else if let Some(internal) = by_remote.get(&remote).copied() {
        if let Some(route) = routes.get_mut(&internal) {
            route.answer(packet, remote);
        }
        internal
    } else {
        // The first answer of a peer may come from an address no check of its own came from
        let answered = routes
            .iter_mut()
            .find_map(|(internal, route)| route.answer(packet, remote).then_some(*internal));
        match answered {
            Some(internal) => internal,
            None => return Inbound::Unknown,
        }
    };
    if let Some(replaced) = routes
        .get_mut(&internal)
        .and_then(|route| route.add_source(remote))
    {
        by_remote.remove(&replaced);
    }
    by_remote.insert(remote, internal);
    Inbound::Session(internal)
}

async fn handle_unroutable(
    packet: &[u8],
    remote: SocketAddr,
    public: &IceSocket,
    server: &Weak<Server>,
    server_guid: u64,
    advertisement_id: u64,
) {
    let Some(discovery_packet) = decode_packet(packet) else {
        trace!(%remote, length = packet.len(), "Dropped unroutable NetherNet ICE packet");
        return;
    };
    match discovery_packet {
        DiscoveryPacket::Request => {
            if let Some(server) = server.upgrade()
                && let Ok(response) =
                    encode_discovery_response(&server, server_guid, advertisement_id)
            {
                trace!(%remote, "Received NetherNet discovery request on ICE UDP socket");
                let _ = public.send_to(&response, remote).await;
            }
        }
        DiscoveryPacket::Message {
            sender_id,
            recipient_id,
            data,
        } if recipient_id == server_guid && data.eq_ignore_ascii_case("ping") => {
            trace!(%remote, sender_id, "Received NetherNet Ping signal on ICE UDP socket");
            if let Ok(response) = encode_message(server_guid, sender_id, "Pong") {
                let _ = public.send_to(&response, remote).await;
            }
        }
        DiscoveryPacket::Message { .. } => {}
    }
}

fn stun_username(packet: &[u8]) -> Option<&str> {
    std::str::from_utf8(stun_attribute(packet, 0x0006)?.1).ok()
}

/// Where the first attribute of the given type of a STUN message starts, and its value.
fn stun_attribute(packet: &[u8], wanted: u16) -> Option<(usize, &[u8])> {
    if !is_stun(packet) {
        return None;
    }
    let attributes_length = usize::from(u16::from_be_bytes(packet.get(2..4)?.try_into().ok()?));
    let end = 20usize.checked_add(attributes_length)?;
    if end > packet.len() {
        return None;
    }

    let mut offset = 20usize;
    while offset.checked_add(4)? <= end {
        let attribute = u16::from_be_bytes(packet.get(offset..offset + 2)?.try_into().ok()?);
        let length = usize::from(u16::from_be_bytes(
            packet.get(offset + 2..offset + 4)?.try_into().ok()?,
        ));
        let value_start = offset + 4;
        let value_end = value_start.checked_add(length)?;
        if value_end > end {
            return None;
        }
        if attribute == wanted {
            return Some((offset, packet.get(value_start..value_end)?));
        }
        offset = value_start.checked_add(length.next_multiple_of(4))?;
    }
    None
}

pub(super) fn proxy_offer(sdp: &str, proxy: SocketAddr) -> (String, Vec<SocketAddr>) {
    let mut candidates = Vec::new();
    let sdp = rewrite_sdp_candidates(sdp, |fields| {
        if is_component_one_udp(fields) {
            if let Some(candidate) = candidate_address(fields) {
                candidates.push(candidate);
            }
            fields[4] = proxy.ip().to_string();
            fields[5] = proxy.port().to_string();
        }
    });
    (sdp, candidates)
}

pub(super) fn proxy_answer(
    sdp: &str,
    public_ip: Option<IpAddr>,
    public_port: u16,
) -> Result<(String, String, String, SocketAddr), String> {
    let password = sdp
        .lines()
        .find_map(|line| line.strip_prefix("a=ice-pwd:"))
        .map(str::to_owned)
        .ok_or_else(|| "WebRTC answer has no ICE password".to_string())?;
    let ufrag = sdp
        .lines()
        .find_map(|line| line.strip_prefix("a=ice-ufrag:"))
        .map(str::to_owned)
        .ok_or_else(|| "WebRTC answer has no ICE username fragment".to_string())?;
    let candidate = sdp
        .lines()
        .filter_map(|line| line.strip_prefix("a=candidate:"))
        .map(|candidate| {
            candidate
                .split_whitespace()
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .find(|fields| is_component_one_udp(fields))
        .and_then(|fields| candidate_address(&fields))
        .ok_or_else(|| "WebRTC answer has no UDP host candidate".to_string())?;
    let internal = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), candidate.port());
    let answer = rewrite_sdp_candidates(sdp, |fields| {
        if is_component_one_udp(fields) {
            if let Some(public_ip) = public_ip {
                fields[4] = public_ip.to_string();
            }
            fields[5] = public_port.to_string();
        }
    });
    Ok((answer, ufrag, password, internal))
}

fn rewrite_sdp_candidates(sdp: &str, mut rewrite: impl FnMut(&mut Vec<String>)) -> String {
    let mut rewritten = String::with_capacity(sdp.len());
    for line in sdp.lines() {
        if let Some(candidate) = line.strip_prefix("a=candidate:") {
            let mut fields = candidate
                .split_whitespace()
                .map(str::to_owned)
                .collect::<Vec<_>>();
            rewrite(&mut fields);
            rewritten.push_str("a=candidate:");
            rewritten.push_str(&fields.join(" "));
        } else {
            rewritten.push_str(line);
        }
        rewritten.push_str("\r\n");
    }
    rewritten
}

fn is_component_one_udp(fields: &[String]) -> bool {
    fields.len() >= 8 && fields[1] == "1" && fields[2].eq_ignore_ascii_case("udp")
}

fn candidate_address(fields: &[String]) -> Option<SocketAddr> {
    Some(SocketAddr::new(
        fields.get(4)?.parse().ok()?,
        fields.get(5)?.parse().ok()?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_stun_username() {
        let username = b"server:client";
        let mut packet = vec![0, 1, 0, 20, 0x21, 0x12, 0xa4, 0x42];
        packet.extend_from_slice(&[0; 12]);
        packet.extend_from_slice(&0x0006u16.to_be_bytes());
        packet.extend_from_slice(&(username.len() as u16).to_be_bytes());
        packet.extend_from_slice(username);
        packet.resize(packet.len().next_multiple_of(4), 0);
        assert_eq!(stun_username(&packet), Some("server:client"));
    }

    #[test]
    fn proxies_offer_and_answer_candidates() {
        let offer =
            "v=0\r\na=ice-ufrag:client\r\na=candidate:1 1 udp 123 192.168.1.7 50000 typ host\r\n";
        let proxy = "127.0.0.1:40000".parse().unwrap();
        let (offer, candidates) = proxy_offer(offer, proxy);
        assert!(offer.contains("127.0.0.1 40000 typ host"));
        assert_eq!(
            candidates,
            ["192.168.1.7:50000".parse::<SocketAddr>().unwrap()]
        );

        let answer = "v=0\r\na=ice-ufrag:server\r\na=ice-pwd:secret\r\na=candidate:2 1 udp 456 192.168.1.8 51000 typ host\r\n";
        let (answer, ufrag, password, internal) =
            proxy_answer(answer, Some("203.0.113.7".parse().unwrap()), 19132).unwrap();
        assert!(answer.contains("203.0.113.7 19132 typ host"));
        assert_eq!(ufrag, "server");
        assert_eq!(password, "secret");
        assert_eq!(internal, "127.0.0.1:51000".parse::<SocketAddr>().unwrap());
    }

    fn stun(kind: u16, id: u8, username: &str, password: Option<&str>) -> Vec<u8> {
        let mut packet = kind.to_be_bytes().to_vec();
        packet.extend_from_slice(&[0, 0, 0x21, 0x12, 0xa4, 0x42]);
        packet.extend_from_slice(&[id; 12]);
        if !username.is_empty() {
            packet.extend_from_slice(&0x0006u16.to_be_bytes());
            packet.extend_from_slice(&(username.len() as u16).to_be_bytes());
            packet.extend_from_slice(username.as_bytes());
            packet.resize(packet.len().next_multiple_of(4), 0);
        }
        let length = (packet.len() - 20 + if password.is_some() { 24 } else { 0 }) as u16;
        packet[2..4].copy_from_slice(&length.to_be_bytes());
        if let Some(password) = password {
            let mut mac = <Hmac<Sha1> as KeyInit>::new_from_slice(password.as_bytes()).unwrap();
            mac.update(&packet);
            let signature = mac.finalize().into_bytes();
            packet.extend_from_slice(&[0, 8, 0, 20]);
            packet.extend_from_slice(&signature);
        }
        packet
    }

    #[test]
    fn a_session_only_streams_to_an_address_that_answered() {
        const REQUEST: u16 = 0x0001;
        const SUCCESS: u16 = 0x0101;
        let internal: SocketAddr = "127.0.0.1:5000".parse().unwrap();
        let peer: SocketAddr = "192.0.2.1:1000".parse().unwrap();
        let other: SocketAddr = "198.51.100.9:2000".parse().unwrap();
        let mut routes = HashMap::from([(
            internal,
            Route::new("server".to_owned(), "secret".to_owned(), Vec::new()),
        )]);
        let by_ufrag = HashMap::from([("server".to_owned(), internal)]);
        let mut by_remote = HashMap::new();
        let mut inbound = |routes: &mut HashMap<SocketAddr, Route>, packet: &[u8], from| {
            matches!(
                route_inbound(routes, &by_ufrag, &mut by_remote, packet, from),
                Inbound::Session(_)
            )
        };
        let data = b"\x17data";

        // Knowing the user name is not enough
        for packet in [
            stun(REQUEST, 1, "server:client", None),
            stun(REQUEST, 1, "server:client", Some("guess")),
        ] {
            assert!(!inbound(&mut routes, &packet, other));
        }
        assert_eq!(routes[&internal].checked, None);

        let check = stun(REQUEST, 2, "server:client", Some("secret"));
        assert!(inbound(&mut routes, &check, peer));
        let route = routes.get_mut(&internal).unwrap();
        // The handshake may start before the first answer, a stream may not
        assert_eq!(route.target(data), Some(peer));
        assert_eq!(route.target(&vec![0x17; UNCONFIRMED_BYTES]), None);
        assert_eq!(route.target(&stun(SUCCESS, 2, "", None)), Some(peer));
        assert_eq!(route.target(&stun(REQUEST, 3, "", None)), Some(peer));
        assert!(inbound(&mut routes, &stun(SUCCESS, 3, "", None), peer));
        assert_eq!(routes.get_mut(&internal).unwrap().target(data), Some(peer));

        // A signed check from an address that does not receive the server's checks
        let spoofed = stun(REQUEST, 4, "server:client", Some("secret"));
        assert!(inbound(&mut routes, &spoofed, other));
        let route = routes.get_mut(&internal).unwrap();
        assert_eq!(route.target(&stun(REQUEST, 5, "", None)), Some(other));
        assert_eq!(route.target(data), Some(peer));
        // Its answer cannot be made up without the check's transaction id
        assert!(inbound(&mut routes, &stun(SUCCESS, 99, "", None), other));
        assert_eq!(routes.get_mut(&internal).unwrap().target(data), Some(peer));
        // A peer that moved does receive it
        assert!(inbound(&mut routes, &stun(SUCCESS, 5, "", None), other));
        assert_eq!(routes.get_mut(&internal).unwrap().target(data), Some(other));
    }

    #[test]
    fn a_session_has_a_limited_number_of_sources() {
        let mut route = Route::new(String::new(), String::new(), Vec::new());
        let replaced = (0..100)
            .filter_map(|port| route.add_source(SocketAddr::from(([192, 0, 2, 1], port))))
            .count();
        assert_eq!(replaced, 100 - MAX_SOURCES);
        assert_eq!(route.sources.len(), MAX_SOURCES);
    }
}
