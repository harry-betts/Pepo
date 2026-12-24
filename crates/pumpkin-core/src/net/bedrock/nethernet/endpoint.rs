use std::{net::SocketAddr, sync::Arc};

use axum::{
    Router,
    body::Bytes,
    extract::{ConnectInfo, DefaultBodyLimit, Path, State},
    http::{
        HeaderMap, HeaderValue, StatusCode, Uri,
        header::{CONTENT_TYPE, HOST},
    },
    response::{IntoResponse, Response},
    routing::{get, post},
};
use pumpkin_auth::{jwt::Jwks, p384::ecdsa::SigningKey};
use pumpkin_world::{CURRENT_BEDROCK_MC_PROTOCOL, CURRENT_BEDROCK_MC_VERSION};
use serde::Serialize;
use tokio::{
    net::TcpListener,
    sync::{Mutex, OnceCell, mpsc},
};
use tracing::{debug, info, trace, warn};

use crate::server::Server;

use super::ice_socket::IceSocket;
use super::state::NetherNetState;
use super::{
    discovery::NetherNetDiscovery, ice_router::IceRouter, peer::negotiate_direct,
    session::IncomingSession,
};

const MAX_SDP_SIZE: usize = 1 << 20;

/// Accepts Bedrock `NetherNet` connections negotiated through Mojang's HTTP endpoint.
pub struct NetherNetListener {
    incoming: Mutex<mpsc::Receiver<IncomingSession>>,
    local_addr: SocketAddr,
}

impl NetherNetListener {
    pub async fn bind(
        server: &Arc<Server>,
        identity_key: Arc<SigningKey>,
        oidc_verifier: Option<Arc<OnceCell<(String, Jwks)>>>,
        ice_socket: IceSocket,
    ) -> std::io::Result<Self> {
        let config = &server.advanced_config.networking.bedrock.nethernet;
        let address = config.address;
        let listener = TcpListener::bind(address).await?;
        let local_addr = listener.local_addr()?;
        let ice_router = Arc::new(
            IceRouter::bind(
                ice_socket,
                Arc::downgrade(server),
                server.server_guid,
                server.stop_token.clone(),
            )
            .await?,
        );
        let ice_local_addr = ice_router.public_addr();
        let (incoming, receiver) = mpsc::channel(128);
        let state = NetherNetState {
            server: Arc::downgrade(server),
            incoming,
            identity_key,
            require_client_identity: server.advanced_config.networking.bedrock.online_mode,
            oidc_verifier,
            stun_servers: config.stun_servers.clone().into(),
            ice_local_addr,
            external_ip: config.external_ip,
            ice_router,
            handshakes: Arc::default(),
            stop_token: server.stop_token.clone(),
        };
        let router = Router::new()
            .route("/v1/join", get(status))
            .route("/join", get(status))
            .route("/v1/ping", get(status))
            .route("/ping", get(status))
            .route("/status", get(status))
            .route("/v1/join/{network_id}", post(join))
            .fallback(unknown_request)
            .layer(DefaultBodyLimit::max(MAX_SDP_SIZE))
            .with_state(state.clone());

        if server
            .advanced_config
            .networking
            .bedrock
            .nethernet
            .lan_discovery
        {
            match NetherNetDiscovery::bind(local_addr, server.server_guid).await {
                Ok(discovery) => {
                    if let Ok(address) = discovery.local_addr() {
                        info!("Bedrock NetherNet LAN discovery is listening on {address}");
                    }
                    let state = state.clone();
                    tokio::spawn(async move {
                        let mut buffer = vec![0; 65_535];
                        loop {
                            tokio::select! {
                                () = state.stop_token.cancelled() => break,
                                result = discovery.receive(&state, &mut buffer) => {
                                    if let Err(error) = result {
                                        debug!("NetherNet LAN discovery packet failed: {error}");
                                    }
                                }
                            }
                        }
                    });
                }
                Err(error) => warn!("Failed to bind NetherNet LAN discovery: {error}"),
            }
        }

        let stop_token = server.stop_token.clone();
        tokio::spawn(async move {
            let result = axum::serve(
                listener,
                router.into_make_service_with_connect_info::<SocketAddr>(),
            )
            .with_graceful_shutdown(stop_token.cancelled_owned())
            .await;
            if let Err(error) = result {
                warn!("NetherNet signaling server stopped: {error}");
            }
        });

        info!("Bedrock NetherNet signaling is listening on {local_addr}");
        info!("Bedrock NetherNet ICE is listening on {ice_local_addr}");
        Ok(Self {
            incoming: Mutex::new(receiver),
            local_addr,
        })
    }

    pub async fn accept(&self) -> Option<IncomingSession> {
        self.incoming.lock().await.recv().await
    }

    pub const fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }
}

async fn unknown_request(ConnectInfo(address): ConnectInfo<SocketAddr>, uri: Uri) -> Response {
    debug!(%address, %uri, "Unhandled NetherNet signaling request");
    (StatusCode::NOT_FOUND, "Unknown NetherNet endpoint").into_response()
}

/// Server description returned by `GET /v1/join`.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct NetherNetStatus<'a> {
    name: &'a str,
    protocol: u32,
    version: &'static str,
    level: &'a str,
    players: u32,
    max_players: u32,
    game_type: u8,
}

async fn status(
    State(state): State<NetherNetState>,
    ConnectInfo(address): ConnectInfo<SocketAddr>,
) -> Response {
    let Some(server) = state.server.upgrade() else {
        warn!(%address, "Rejected NetherNet status request because the server is stopping");
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let players = u32::try_from(server.get_player_count()).unwrap_or(u32::MAX);
    let game_type = server
        .defaultgamemode
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .gamemode as u8;
    let status = NetherNetStatus {
        name: &server.advanced_config.networking.bedrock.motd,
        protocol: CURRENT_BEDROCK_MC_PROTOCOL,
        version: CURRENT_BEDROCK_MC_VERSION,
        level: &server.basic_config.default_level_name,
        players,
        max_players: server.advanced_config.networking.bedrock.max_players,
        game_type,
    };
    let Ok(body) = serde_json::to_vec(&status) else {
        warn!(%address, "Failed to encode NetherNet server status");
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let mut response = (StatusCode::OK, body).into_response();
    response
        .headers_mut()
        .insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    trace!(
        %address,
        players,
        max_players = status.max_players,
        protocol = status.protocol,
        "Sent NetherNet server status"
    );
    response
}

async fn join(
    State(state): State<NetherNetState>,
    ConnectInfo(address): ConnectInfo<SocketAddr>,
    Path(network_id): Path<String>,
    uri: Uri,
    headers: HeaderMap,
    offer: Bytes,
) -> Response {
    trace!(%address, %network_id, length = offer.len(), "Received NetherNet SDP offer");
    if offer.is_empty() {
        debug!(%address, %network_id, "Rejected empty NetherNet SDP offer");
        return (StatusCode::BAD_REQUEST, "Missing SDP offer").into_response();
    }
    let Ok(offer) = String::from_utf8(offer.to_vec()) else {
        debug!(%address, %network_id, "Rejected non-UTF-8 NetherNet SDP offer");
        return (StatusCode::BAD_REQUEST, "SDP offer must be UTF-8").into_response();
    };

    let host = headers.get(HOST).and_then(|host| host.to_str().ok());
    let uri_authority = uri.authority().map(axum::http::uri::Authority::as_str);
    let advertised_ip = host
        .or(uri_authority)
        .and_then(|host| host.parse::<axum::http::uri::Authority>().ok())
        .and_then(|authority| authority.host().parse().ok());
    trace!(
        ?host,
        ?uri_authority,
        ?advertised_ip,
        "Resolved NetherNet advertised address"
    );
    match Box::pin(negotiate_direct(&state, address, &offer, advertised_ip)).await {
        Ok((answer, _session)) => {
            trace!(%address, %network_id, length = answer.len(), "Returning NetherNet SDP answer");
            let mut response = (StatusCode::OK, answer).into_response();
            response
                .headers_mut()
                .insert(CONTENT_TYPE, HeaderValue::from_static("application/sdp"));
            response
        }
        Err(error) => {
            warn!("NetherNet negotiation with {address} failed: {error}");
            (StatusCode::BAD_REQUEST, error).into_response()
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{net::SocketAddr, sync::Weak, time::Duration};

    use async_trait::async_trait;
    use bytes::Bytes;
    use tokio::sync::Notify;
    use tokio_util::sync::CancellationToken;
    use webrtc::peer_connection::{
        PeerConnection, PeerConnectionBuilder, PeerConnectionEventHandler, RTCIceGatheringState,
    };

    use super::*;

    struct Gathered(Arc<Notify>);

    #[async_trait]
    impl PeerConnectionEventHandler for Gathered {
        async fn on_ice_gathering_state_change(&self, state: RTCIceGatheringState) {
            if state == RTCIceGatheringState::Complete {
                self.0.notify_one();
            }
        }
    }

    /// A whole connection through the shared socket, as a client joining by address makes it.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_peer_connects_through_the_shared_socket() {
        let stop = CancellationToken::new();
        let socket = IceSocket::bind("127.0.0.1:0".parse().unwrap())
            .await
            .unwrap();
        let ice_router = IceRouter::bind(socket, Weak::new(), 1, stop.clone())
            .await
            .unwrap();
        let (incoming, mut sessions) = mpsc::channel(1);
        let state = NetherNetState {
            server: Weak::new(),
            incoming,
            identity_key: Arc::new(SigningKey::from_slice(&[7; 48]).unwrap()),
            require_client_identity: false,
            oidc_verifier: None,
            stun_servers: Vec::new().into(),
            ice_local_addr: ice_router.public_addr(),
            external_ip: None,
            ice_router: Arc::new(ice_router),
            handshakes: Arc::default(),
            stop_token: stop.clone(),
        };

        let gathered = Arc::new(Notify::new());
        let client = Box::pin(
            PeerConnectionBuilder::new()
                .with_handler(Arc::new(Gathered(gathered.clone())))
                .with_udp_addrs(vec!["127.0.0.1:0".parse::<SocketAddr>().unwrap()])
                .build(),
        )
        .await
        .unwrap();
        let reliable = client
            .create_data_channel("ReliableDataChannel", None)
            .await
            .unwrap();
        let unreliable_options = webrtc::data_channel::RTCDataChannelInit {
            ordered: false,
            max_retransmits: Some(0),
            ..Default::default()
        };
        let _unreliable = client
            .create_data_channel("UnreliableDataChannel", Some(unreliable_options))
            .await
            .unwrap();
        let offer = client.create_offer(None).await.unwrap();
        client.set_local_description(offer).await.unwrap();
        let _ = tokio::time::timeout(Duration::from_secs(5), gathered.notified()).await;
        let offer = client.local_description().await.unwrap().sdp;

        let (answer, _) = Box::pin(negotiate_direct(
            &state,
            "127.0.0.1:1".parse().unwrap(),
            &offer,
            None,
        ))
        .await
        .unwrap();
        let answer = webrtc::peer_connection::RTCSessionDescription::answer(answer).unwrap();
        client.set_remote_description(answer).await.unwrap();

        let (session, _) = tokio::time::timeout(Duration::from_secs(20), sessions.recv())
            .await
            .expect("the data channels did not open")
            .unwrap();
        let mut message = bytes::BytesMut::from(&[0u8][..]);
        message.extend_from_slice(b"hello");
        reliable.send(message).await.unwrap();
        let received = tokio::time::timeout(Duration::from_secs(20), session.recv())
            .await
            .unwrap();
        assert_eq!(received, Some(Bytes::from_static(b"hello")));
        session.send(Bytes::from(vec![1; 30_000])).await.unwrap();
        session
            .flush_reliable(Duration::from_secs(20))
            .await
            .unwrap();

        session.close().await;
        let _ = client.close().await;
        stop.cancel();
    }
}
