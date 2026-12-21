#![expect(
    clippy::print_stderr,
    clippy::unwrap_used,
    reason = "a command line tool: its arguments and its report"
)]
//! Load-generating protocol bots for the PERF rig (`tools/parity/bench_players.py`). Joins any 26.4 Java server (vanilla or
//! Pumpkin, offline mode), answers keep-alives / chunk batches / teleports, and flies outward in a straight line (spectator
//! mode is set by the driver over the server console) so the server keeps loading and sending new terrain.
//! Usage: `bench_bots` <host:port> <count> <`view_distance`> <seconds> [`blocks_per_tick=0` (0 = the driver moves the bots with /tp; client move packets were rejected by vanilla)]
//! Output (one line): `BOTS joined=N chunk_packets=C chunk_payload_bytes=P wire_bytes=W batches=B teleports=T kicked=K`
use std::{
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    task::{Context, Poll},
    time::{Duration, Instant},
};

use bytes::Bytes;
use pumpkin_data::packet::CURRENT_MC_VERSION;
use pumpkin_protocol::{
    ClientPacket, ServerPacket,
    codec::var_int::VarInt,
    java::{
        client::{
            config::{CFinishConfig, CKnownPacks},
            login::{CLoginSuccess, CSetCompression},
            play::{CChunkData, CKeepAlive, CLogin, CPlayerPosition},
        },
        packet_decoder::TCPNetworkDecoder,
        packet_encoder::TCPNetworkEncoder,
        server::{
            config::{SAcknowledgeFinishConfig, SClientInformationConfig, SKnownPacks},
            handshake::SHandShake,
            login::{SLoginAcknowledged, SLoginStart},
            play::{
                SChunkBatch, SConfirmTeleport, SKeepAlive, SPlayerLoaded, SPlayerPositionRotation,
            },
        },
    },
    packet::MultiVersionJavaPacket,
    ser::NetworkWriteExt,
};
use pumpkin_util::math::vector3::Vector3;
use tokio::{
    io::{AsyncRead, AsyncWrite, BufReader, BufWriter, ReadBuf},
    net::{TcpStream, tcp::OwnedReadHalf},
    time::timeout,
};
use uuid::Uuid;

struct Counting(OwnedReadHalf, Arc<AtomicU64>);
impl AsyncRead for Counting {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        let before = buf.filled().len();
        let r = Pin::new(&mut self.0).poll_read(cx, buf);
        self.1
            .fetch_add((buf.filled().len() - before) as u64, Ordering::Relaxed);
        r
    }
}

#[derive(Default)]
struct Stats {
    joined: AtomicU64,
    chunks: AtomicU64,
    payload: AtomicU64,
    wire: Arc<AtomicU64>,
    batches: AtomicU64,
    teleports: AtomicU64,
    kicked: AtomicU64,
}

async fn send<P: ClientPacket + MultiVersionJavaPacket, W: AsyncWrite + Unpin>(
    w: &mut TCPNetworkEncoder<BufWriter<W>>,
    p: &P,
) -> Result<(), String> {
    let mut buf = Vec::new();
    buf.write_var_int(&VarInt(P::to_id(CURRENT_MC_VERSION)))
        .map_err(|e| format!("{e:?}"))?;
    p.write_packet_data(&mut buf, &CURRENT_MC_VERSION)
        .map_err(|e| format!("{e:?}"))?;
    w.write_packet(Bytes::from(buf))
        .await
        .map_err(|e| e.to_string())?;
    w.flush().await.map_err(|e| e.to_string())
}

#[expect(
    clippy::too_many_lines,
    reason = "one flat sequence that follows vanilla's source"
)]
async fn bot(
    addr: String,
    name: String,
    vd: i8,
    secs: u64,
    speed: f64,
    angle: f64,
    st: Arc<Stats>,
) -> Result<(), String> {
    let stream = TcpStream::connect(&addr).await.map_err(|e| e.to_string())?;
    let _ = stream.set_nodelay(true);
    let port: u16 = addr
        .rsplit(':')
        .next()
        .and_then(|p| p.parse().ok())
        .unwrap_or(25565);
    let (rh, wh) = stream.into_split();
    let mut r = TCPNetworkDecoder::new(BufReader::new(Counting(rh, st.wire.clone())));
    let mut w = TCPNetworkEncoder::new(BufWriter::new(wh));
    let t = Duration::from_secs(60);
    send(
        &mut w,
        &SHandShake {
            protocol_version: VarInt(CURRENT_MC_VERSION.protocol_version()),
            server_address: "127.0.0.1".into(),
            server_port: port,
            next_state: pumpkin_protocol::ConnectionState::Login,
        },
    )
    .await?;
    send(
        &mut w,
        &SLoginStart {
            name: name.as_str().into(),
            uuid: Uuid::new_v4(),
        },
    )
    .await?;
    // 26.4 starts compression after `login_acknowledged` when the `login_finished` options ask for it
    let mut pending_threshold: Option<usize> = None;
    let login_options;
    loop {
        let p = timeout(t, r.get_raw_packet())
            .await
            .map_err(|_| "login timeout")?
            .map_err(|e| e.to_string())?;
        if std::env::var("BOT_DEBUG").is_ok() {
            eprintln!(
                "login pkt id {} len {} {:?}",
                p.id,
                p.payload.len(),
                String::from_utf8_lossy(&p.payload[..p.payload.len().min(120)])
            );
        }
        if p.id == CSetCompression::to_id(CURRENT_MC_VERSION) {
            let c = CSetCompression::read(&mut &p.payload[..], &CURRENT_MC_VERSION)
                .map_err(|e| format!("{e:?}"))?;
            if c.threshold.0 >= 0 {
                pending_threshold = Some(c.threshold.0 as usize);
            }
        } else if p.id == CLoginSuccess::to_id(CURRENT_MC_VERSION) {
            login_options = p.payload.last().copied().unwrap_or(0);
            break;
        }
    }
    send(&mut w, &SLoginAcknowledged).await?;
    if login_options & 2 != 0
        && let Some(threshold) = pending_threshold
    {
        r.set_compression(threshold);
        w.set_compression((threshold, 4));
    }
    send(
        &mut w,
        &SClientInformationConfig {
            locale: "en_us",
            view_distance: vd,
            chat_mode: VarInt(0),
            chat_colors: true,
            skin_parts: 0x7F,
            main_hand: VarInt(1),
            text_filtering: false,
            server_listing: true,
            particle_status: VarInt(0),
        },
    )
    .await?;
    loop {
        let p = timeout(t, r.get_raw_packet())
            .await
            .map_err(|_| "config timeout")?
            .map_err(|e| e.to_string())?;
        if p.id == CKnownPacks::to_id(CURRENT_MC_VERSION) {
            send(
                &mut w,
                &SKnownPacks {
                    known_packs: Vec::new(),
                },
            )
            .await?;
        } else if p.id == CFinishConfig::to_id(CURRENT_MC_VERSION) {
            send(&mut w, &SAcknowledgeFinishConfig).await?;
            break;
        }
    }
    let (login_id, pos_id, ka_id) = (
        CLogin::to_id(CURRENT_MC_VERSION),
        CPlayerPosition::to_id(CURRENT_MC_VERSION),
        CKeepAlive::to_id(CURRENT_MC_VERSION),
    );
    let chunk_id = CChunkData::to_id(CURRENT_MC_VERSION);
    let batch_end_id =
        pumpkin_protocol::java::client::play::CChunkBatchEnd::to_id(CURRENT_MC_VERSION);
    let mut pos = Vector3::new(0.0f64, 0.0, 0.0);
    let mut joined = false;
    let start = Instant::now();
    let mut next_move = Instant::now();
    let (dx, dz) = (angle.cos() * speed, angle.sin() * speed);
    let mut deadline = None;
    loop {
        if let Some(d) = deadline
            && Instant::now() > d
        {
            return Ok(());
        }
        let wait = next_move
            .saturating_duration_since(Instant::now())
            .max(Duration::from_millis(1));
        match timeout(wait, r.get_raw_packet()).await {
            Ok(Ok(p)) => {
                if p.id == chunk_id {
                    st.chunks.fetch_add(1, Ordering::Relaxed);
                    st.payload
                        .fetch_add(p.payload.len() as u64, Ordering::Relaxed);
                } else if p.id == batch_end_id {
                    st.batches.fetch_add(1, Ordering::Relaxed);
                    if std::env::var("NO_BATCH").is_err() {
                        send(
                            &mut w,
                            &SChunkBatch {
                                chunks_per_tick: 20.0,
                            },
                        )
                        .await?;
                    }
                } else if p.id == ka_id {
                    let k = CKeepAlive::read(&mut &p.payload[..], &CURRENT_MC_VERSION)
                        .map_err(|e| format!("{e:?}"))?;
                    send(
                        &mut w,
                        &SKeepAlive {
                            keep_alive_id: k.keep_alive_id,
                        },
                    )
                    .await?;
                } else if p.id == pos_id {
                    let t = CPlayerPosition::read(&mut &p.payload[..], &CURRENT_MC_VERSION)
                        .map_err(|e| format!("{e:?}"))?;
                    pos = t.position;
                    if std::env::var("BOT_DEBUG").is_ok() {
                        eprintln!("{name} tp {:?} flags {:?}", t.position, t.relatives);
                    }
                    st.teleports.fetch_add(1, Ordering::Relaxed);
                    send(
                        &mut w,
                        &SConfirmTeleport {
                            teleport_id: t.teleport_id,
                            position: t.position,
                            yaw: t.yaw,
                            pitch: t.pitch,
                        },
                    )
                    .await?;
                    if !joined {
                        if std::env::var("NO_LOADED").is_err() {
                            send(&mut w, &SPlayerLoaded).await?;
                        }
                        joined = true;
                        st.joined.fetch_add(1, Ordering::Relaxed);
                        deadline = Some(Instant::now() + Duration::from_secs(secs));
                    }
                } else if p.id == login_id {
                }
            }
            Ok(Err(e)) => {
                st.kicked.fetch_add(1, Ordering::Relaxed);
                return Err(format!("{name}: {e} after {:?}", start.elapsed()));
            }
            Err(_) => {}
        }
        if Instant::now() >= next_move && !(joined && speed > 0.0) {
            next_move += Duration::from_millis(50);
        }
        if joined && speed > 0.0 && Instant::now() >= next_move {
            pos.x += dx;
            pos.z += dz;
            if std::env::var("BOT_DEBUG").is_ok() {
                eprintln!("{name} move {pos:?}");
            }
            send(
                &mut w,
                &SPlayerPositionRotation {
                    position: pos,
                    yaw: 0.0,
                    pitch: 0.0,
                    collision: 0,
                },
            )
            .await?;
            next_move += Duration::from_millis(50);
        }
    }
}

#[tokio::main]
#[expect(clippy::print_stdout, reason = "a timing report of a test")]
async fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (addr, n, vd, secs) = (
        a[1].clone(),
        a[2].parse::<usize>().unwrap(),
        a[3].parse::<i8>().unwrap(),
        a[4].parse::<u64>().unwrap(),
    );
    let speed = a.get(5).and_then(|s| s.parse().ok()).unwrap_or(0.0);
    let st = Arc::new(Stats::default());
    let mut hs = Vec::new();
    for i in 0..n {
        let (addr, st) = (addr.clone(), st.clone());
        let ang = std::f64::consts::TAU * i as f64 / n as f64;
        hs.push(tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(150 * i as u64)).await;
            if let Err(e) = bot(addr, format!("Bot{i}"), vd, secs, speed, ang, st).await {
                eprintln!("bot {i} ended: {e}");
            }
        }));
    }
    for h in hs {
        let _ = h.await;
    }
    println!(
        "BOTS joined={} chunk_packets={} chunk_payload_bytes={} wire_bytes={} batches={} teleports={} kicked={}",
        st.joined.load(Ordering::Relaxed),
        st.chunks.load(Ordering::Relaxed),
        st.payload.load(Ordering::Relaxed),
        st.wire.load(Ordering::Relaxed),
        st.batches.load(Ordering::Relaxed),
        st.teleports.load(Ordering::Relaxed),
        st.kicked.load(Ordering::Relaxed)
    );
}
