//! Headless client for one older Java protocol version, for the multi-version proof
//! (docs/parity/MULTIVERSION.md). Driven by `tools/multiversion/bot.py`.
//!
//! Usage: mv_bot <host:port> <protocol> <packets.json> <dump file> <name>
//!
//! `packets.json` is the `packets` table of that version's `assets/multiversion/<version>.json.gz`
//! (direction -> phase -> names in id order), so packet ids come from the vanilla data of that
//! version and not from Pumpkin's remap tables. Every packet sent and received is written to the dump
//! as `<direction> <phase> <name> <hex payload>` for `tools/multiversion/wire.py <version> check`.
//!
//! The scenario: log in offline, wait for chunks, walk, switch to creative, place a stone block,
//! chat, break the block, leave. The bot needs operator rights (the driver ops it over the console).
//! Prints `MV ok ...` and exits 0 when every step was confirmed by the server.
use std::{
    collections::HashMap,
    fs::File,
    io::{BufWriter as StdBufWriter, Write as _},
    time::{Duration, Instant},
};

use bytes::Bytes;
use pumpkin_protocol::{
    codec::var_int::VarInt,
    java::{packet_decoder::TCPNetworkDecoder, packet_encoder::TCPNetworkEncoder},
    ser::{NetworkReadExt, NetworkWriteExt},
};
use tokio::{
    io::{BufReader, BufWriter},
    net::{
        TcpStream,
        tcp::{OwnedReadHalf, OwnedWriteHalf},
    },
    time::timeout,
};

type Ids = HashMap<String, HashMap<String, Vec<String>>>;

struct Bot {
    reader: TCPNetworkDecoder<BufReader<OwnedReadHalf>>,
    writer: TCPNetworkEncoder<BufWriter<OwnedWriteHalf>>,
    ids: Ids,
    phase: &'static str,
    protocol: i32,
    dump: StdBufWriter<File>,
    pos: (f64, f64, f64),
    chunks: usize,
    block_updates: Vec<(i64, i32)>,
    chat_seen: Vec<String>,
    sequence: i32,
}

fn encode_pos(x: i32, y: i32, z: i32) -> i64 {
    ((i64::from(x) & 0x3FF_FFFF) << 38)
        | ((i64::from(z) & 0x3FF_FFFF) << 12)
        | (i64::from(y) & 0xFFF)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

impl Bot {
    fn name_of(&self, dir: &str, id: i32) -> Option<String> {
        self.ids
            .get(dir)?
            .get(self.phase)?
            .get(usize::try_from(id).ok()?)
            .cloned()
    }

    fn id_of(&self, name: &str) -> Result<i32, String> {
        self.ids
            .get("serverbound")
            .and_then(|p| p.get(self.phase))
            .and_then(|l| l.iter().position(|n| n == name))
            .map(|i| i as i32)
            .ok_or_else(|| format!("no serverbound {} packet {name}", self.phase))
    }

    async fn send(&mut self, name: &str, payload: Vec<u8>) -> Result<(), String> {
        let id = self.id_of(name)?;
        writeln!(
            self.dump,
            "serverbound {} {name} {}",
            self.phase,
            hex(&payload)
        )
        .map_err(|e| e.to_string())?;
        let mut buf = Vec::with_capacity(payload.len() + 5);
        buf.write_var_int(&VarInt(id))
            .map_err(|e| format!("{e:?}"))?;
        buf.extend_from_slice(&payload);
        self.writer
            .write_packet(Bytes::from(buf))
            .await
            .map_err(|e| e.to_string())?;
        self.writer.flush().await.map_err(|e| e.to_string())
    }

    /// Next packet as (name, payload); answers keep-alives, pings and chunk batches itself.
    async fn next(&mut self) -> Result<(String, Bytes), String> {
        let packet = match timeout(Duration::from_secs(30), self.reader.get_raw_packet()).await {
            Ok(Ok(p)) => p,
            Ok(Err(e)) => return Err(format!("decode error: {e}")),
            Err(_) => return Err("timed out waiting for a packet".into()),
        };
        let name = self
            .name_of("clientbound", packet.id)
            .ok_or_else(|| format!("unknown clientbound {} id {}", self.phase, packet.id))?;
        writeln!(
            self.dump,
            "clientbound {} {name} {}",
            self.phase,
            hex(&packet.payload)
        )
        .map_err(|e| e.to_string())?;
        let mut r = &packet.payload[..];
        match name.as_str() {
            "keep_alive" => {
                let v = r.get_i64_be().map_err(|e| e.to_string())?;
                self.send("keep_alive", v.to_be_bytes().to_vec()).await?;
            }
            "ping" => {
                let v = r.get_i32_be().map_err(|e| e.to_string())?;
                self.send("pong", v.to_be_bytes().to_vec()).await?;
            }
            "disconnect" | "login_disconnect" => {
                return Err(format!("disconnected: {}", hex(&packet.payload)));
            }
            "chunk_batch_finished" => {
                self.send("chunk_batch_received", 20.0f32.to_be_bytes().to_vec())
                    .await?;
            }
            "level_chunk_with_light" => self.chunks += 1,
            "block_update" => {
                let pos = r.get_i64_be().map_err(|e| e.to_string())?;
                let state = r.get_var_int().map_err(|e| e.to_string())?.0;
                self.block_updates.push((pos, state));
            }
            "system_chat" | "player_chat" | "disguised_chat" => {
                self.chat_seen.push(hex(&packet.payload))
            }
            "player_position" => {
                let teleport = r.get_var_int().map_err(|e| e.to_string())?.0;
                let x = r.get_f64_be().map_err(|e| e.to_string())?;
                let y = r.get_f64_be().map_err(|e| e.to_string())?;
                let z = r.get_f64_be().map_err(|e| e.to_string())?;
                self.pos = (x, y, z);
                let mut p = Vec::new();
                p.write_var_int(&VarInt(teleport))
                    .map_err(|e| format!("{e:?}"))?;
                if self.protocol >= 777 {
                    // 26.3 echoes the position and rotation it accepted.
                    for v in [x, y, z] {
                        p.extend_from_slice(&v.to_be_bytes());
                    }
                    p.extend_from_slice(&0f32.to_be_bytes());
                    p.extend_from_slice(&0f32.to_be_bytes());
                }
                self.send("accept_teleportation", p).await?;
            }
            _ => {}
        }
        Ok((name, packet.payload))
    }

    async fn pump_for(&mut self, d: Duration) -> Result<(), String> {
        let end = Instant::now() + d;
        while Instant::now() < end {
            match timeout(end - Instant::now(), self.next()).await {
                Ok(r) => {
                    r?;
                }
                Err(_) => break,
            }
        }
        Ok(())
    }

    async fn command(&mut self, cmd: &str) -> Result<(), String> {
        let mut p = Vec::new();
        p.write_string(cmd).map_err(|e| format!("{e:?}"))?;
        self.send("chat_command", p).await
    }
}

fn string(s: &str) -> Vec<u8> {
    let mut p = Vec::new();
    let _ = p.write_string(s);
    p
}

async fn run(
    addr: &str,
    protocol: i32,
    ids: Ids,
    dump: &str,
    name: &str,
) -> Result<String, String> {
    let stream = TcpStream::connect(addr).await.map_err(|e| e.to_string())?;
    let _ = stream.set_nodelay(true);
    let (r, w) = stream.into_split();
    let mut bot = Bot {
        reader: TCPNetworkDecoder::new(BufReader::new(r)),
        writer: TCPNetworkEncoder::new(BufWriter::new(w)),
        ids,
        phase: "handshake",
        protocol,
        dump: StdBufWriter::new(File::create(dump).map_err(|e| e.to_string())?),
        pos: (0.0, 0.0, 0.0),
        chunks: 0,
        block_updates: Vec::new(),
        chat_seen: Vec::new(),
        sequence: 0,
    };

    let mut p = Vec::new();
    p.write_var_int(&VarInt(protocol))
        .map_err(|e| format!("{e:?}"))?;
    p.extend(string("127.0.0.1"));
    p.extend_from_slice(&25565u16.to_be_bytes());
    p.write_var_int(&VarInt(2)).map_err(|e| format!("{e:?}"))?;
    bot.send("intention", p).await?;
    bot.phase = "login";

    let mut p = string(name);
    p.extend_from_slice(&[0x11; 16]);
    bot.send("hello", p).await?;
    loop {
        let (n, payload) = bot.next().await?;
        match n.as_str() {
            "login_compression" => {
                let threshold = (&payload[..]).get_var_int().map_err(|e| e.to_string())?.0;
                bot.reader.set_compression(threshold as usize);
                bot.writer.set_compression((threshold as usize, 6));
            }
            "login_finished" => break,
            "hello" => return Err("server asks for encryption (online mode)".into()),
            _ => {}
        }
    }
    bot.send("login_acknowledged", Vec::new()).await?;
    bot.phase = "configuration";

    let mut p = string("en_us");
    p.push(4); // view distance
    p.write_var_int(&VarInt(0)).map_err(|e| format!("{e:?}"))?;
    p.push(1); // chat colours
    p.push(0x7f); // skin parts
    p.write_var_int(&VarInt(1)).map_err(|e| format!("{e:?}"))?; // main hand right
    p.push(0); // text filtering
    p.push(1); // server listing
    p.write_var_int(&VarInt(0)).map_err(|e| format!("{e:?}"))?; // particles all
    bot.send("client_information", p).await?;
    loop {
        let (n, payload) = bot.next().await?;
        match n.as_str() {
            // Accept every offered pack: a vanilla client of this version has its own core pack.
            "select_known_packs" => bot.send("select_known_packs", payload.to_vec()).await?,
            "code_of_conduct" => bot.send("accept_code_of_conduct", Vec::new()).await?,
            "finish_configuration" => break,
            _ => {}
        }
    }
    bot.send("finish_configuration", Vec::new()).await?;
    bot.phase = "play";

    // Wait for the join position and some chunks.
    let start = Instant::now();
    let mut saw_login = false;
    while !(saw_login && bot.pos.1 != 0.0 && bot.chunks >= 9) {
        if start.elapsed() > Duration::from_secs(60) {
            return Err(format!(
                "join incomplete: login={saw_login} chunks={}",
                bot.chunks
            ));
        }
        let (n, _) = bot.next().await?;
        if n == "login" {
            saw_login = true;
        }
    }
    bot.send("player_loaded", Vec::new()).await?;
    // Time for the driver to op us. The bot never falls or moves on its own, so a server that finds it above the ground kicks it for
    // floating after 80 ticks (4 s) unless it may fly: ask for creative mode twice, as soon as the op can have arrived and once more
    // (the first one is lost when the op is late), long before that limit.
    bot.pump_for(Duration::from_millis(1200)).await?;
    bot.command("gamemode creative").await?;
    bot.pump_for(Duration::from_millis(1200)).await?;
    bot.command("gamemode creative").await?;
    bot.pump_for(Duration::from_millis(600)).await?;

    // Walk two blocks east, a quarter block per step.
    let (x0, y0, z0) = bot.pos;
    for i in 1..=8 {
        let mut p = Vec::new();
        for v in [x0 + f64::from(i) * 0.25, y0, z0] {
            p.extend_from_slice(&v.to_be_bytes());
        }
        p.push(1); // on ground
        bot.send("move_player_pos", p).await?;
        if bot.protocol >= 777 {
            // 26.3 kicks a second position packet until the client reports the end of its tick
            bot.send("client_tick_end", Vec::new()).await?;
        }
        bot.pump_for(Duration::from_millis(100)).await?;
    }
    let (bx, by, bz) = (
        (x0 + 2.0).floor() as i32,
        y0.floor() as i32,
        z0.floor() as i32,
    );
    let (px, py, pz) = (bx + 2, by, bz);

    bot.command("gamemode creative").await?;
    bot.command(&format!("setblock {px} {} {pz} stone", py - 1))
        .await?;
    bot.command(&format!("setblock {px} {py} {pz} air")).await?;
    bot.command("give @s stone 1").await?;
    bot.pump_for(Duration::from_secs(2)).await?;
    let mut p = Vec::new();
    p.extend_from_slice(&0i16.to_be_bytes());
    bot.send("set_carried_item", p).await?;

    // Place stone on top of the support block.
    bot.block_updates.clear();
    bot.sequence += 1;
    let mut p = Vec::new();
    p.write_var_int(&VarInt(0)).map_err(|e| format!("{e:?}"))?; // main hand
    p.extend_from_slice(&encode_pos(px, py - 1, pz).to_be_bytes());
    p.write_var_int(&VarInt(1)).map_err(|e| format!("{e:?}"))?; // face up
    for v in [0.5f32, 1.0, 0.5] {
        p.extend_from_slice(&v.to_be_bytes());
    }
    p.push(0); // inside block
    p.push(0); // world border hit
    p.write_var_int(&VarInt(bot.sequence))
        .map_err(|e| format!("{e:?}"))?;
    bot.send("use_item_on", p).await?;
    bot.pump_for(Duration::from_secs(2)).await?;
    let target = encode_pos(px, py, pz);
    let placed = bot
        .block_updates
        .iter()
        .any(|&(pos, state)| pos == target && state != 0);

    // Chat.
    let message = format!("hello from protocol {protocol}");
    let mut p = string(&message);
    p.extend_from_slice(&0i64.to_be_bytes()); // timestamp
    p.extend_from_slice(&0i64.to_be_bytes()); // salt
    p.push(0); // no signature
    p.write_var_int(&VarInt(0)).map_err(|e| format!("{e:?}"))?; // message count
    p.extend_from_slice(&[0, 0, 0]); // acknowledged (fixed 20-bit set)
    p.push(0); // checksum
    bot.chat_seen.clear();
    bot.send("chat", p).await?;
    bot.pump_for(Duration::from_secs(2)).await?;
    let needle = hex(message.as_bytes());
    let chatted = bot.chat_seen.iter().any(|h| h.contains(&needle));

    // Break it (creative: instant).
    bot.block_updates.clear();
    bot.sequence += 1;
    let mut p = Vec::new();
    p.write_var_int(&VarInt(0)).map_err(|e| format!("{e:?}"))?; // start destroy
    p.extend_from_slice(&target.to_be_bytes());
    p.push(1);
    p.write_var_int(&VarInt(bot.sequence))
        .map_err(|e| format!("{e:?}"))?;
    bot.send("player_action", p).await?;
    bot.pump_for(Duration::from_secs(2)).await?;
    let broken = bot
        .block_updates
        .iter()
        .any(|&(pos, state)| pos == target && state == 0);

    bot.dump.flush().map_err(|e| e.to_string())?;
    let summary = format!(
        "chunks={} placed={placed} chatted={chatted} broken={broken} at {px},{py},{pz}",
        bot.chunks
    );
    if placed && chatted && broken {
        Ok(summary)
    } else {
        Err(summary)
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 6 {
        eprintln!("usage: mv_bot <host:port> <protocol> <packets.json> <dump> <name>");
        std::process::exit(2);
    }
    let protocol: i32 = args[2].parse().unwrap_or(0);
    let ids: Ids = match std::fs::read_to_string(&args[3])
        .map_err(|e| e.to_string())
        .and_then(|s| serde_json::from_str(&s).map_err(|e| e.to_string()))
    {
        Ok(ids) => ids,
        Err(e) => {
            eprintln!("MV fail: cannot read {}: {e}", args[3]);
            std::process::exit(2);
        }
    };
    match run(&args[1], protocol, ids, &args[4], &args[5]).await {
        Ok(summary) => println!("MV ok {summary}"),
        Err(e) => {
            println!("MV fail {e}");
            std::process::exit(1);
        }
    }
}
