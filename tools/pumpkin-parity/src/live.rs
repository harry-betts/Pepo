//! Live server for bot traces (ENB-04 / M4 and the bot-aware M3 harness `tools/parity/live_lib.py`).
//!
//! `pumpkin-parity live <world-root> <port>` boots an in-process server, accepts Java connections on 127.0.0.1:<port>
//! and is driven line by line on stdin; the world only ticks on `tick` (like vanilla `tick freeze` + `tick step`, with
//! players stepping too). Every op ends with a line `\u{1}DONE`. Ops:
//!   `chunk <cx> <cz>` load the chunk and its neighbours    `cmd <command>` run as the console (feedback on stdout)
//!   `tick <n>` run n ticks                                  `ids <n>` next entity id = n
//!   `dump <label> <uuid-hex>...` `F\t<label>\t<uuid>\t<path>\t<value>` lines of each entity's or player's NBT
//!   `players` `P\t<name>\t<uuid-hex>\t<entity id>` per player   `stop`
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::Arc;

use pumpkin_core::net::{PacketRateLimiter, java::pending::PendingConnection};
use pumpkin_data::dimension::Dimension;
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_util::math::vector2::Vector2;

pub fn run(args: &[String]) {
    let root = PathBuf::from(&args[0]);
    let port: u16 = args[1].parse().expect("port");
    let _ = rayon::ThreadPoolBuilder::new()
        .thread_name(|i| format!("Rayon-Parity-{i}"))
        .build_global();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let server = crate::worldgen::boot(&root).await;
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", port))
            .await
            .expect("bind");
        let srv = server.clone();
        tokio::spawn(async move {
            let mut next_client_id: u64 = 1;
            loop {
                let Ok((connection, addr)) = listener.accept().await else {
                    continue;
                };
                let _ = connection.set_nodelay(true);
                let id = next_client_id;
                next_client_id += 1;
                let s = srv.clone();
                tokio::spawn(async move {
                    let limiter = PacketRateLimiter::from_config(
                        &s.advanced_config.networking.java.packet_limiter,
                    );
                    let pending =
                        PendingConnection::new(connection, addr, id, limiter, Arc::downgrade(&s));
                    pumpkin_core::serve_java_connection(s, pending).await;
                });
            }
        });
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();
        std::thread::spawn(move || {
            for line in std::io::stdin().lock().lines() {
                let Ok(line) = line else { break };
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        let world = server.get_world_from_dimension(&Dimension::OVERWORLD);
        // The harness copies the finished vanilla world's `level.dat`/`weather.dat` (end-of-run game time and weather):
        // start from a fresh world like the vanilla run did (`World::load` now restores saved time and weather).
        world
            .level_time
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .load_from(0, 0);
        *world
            .weather
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) =
            pumpkin_core::world::weather::Weather::new();
        world
            .with_weather_data(|data| *data = pumpkin_core::world::weather::WeatherData::default());
        server.tick_rate_manager.set_externally_stepped(true);
        let source = pumpkin_core::command::CommandSender::Console.into_source(&server);
        println!("\u{1}READY");
        while let Some(line) = rx.recv().await {
            let (op, rest) = line.split_once(' ').unwrap_or((line.as_str(), ""));
            match op {
                "chunk" => {
                    let v: Vec<i32> = rest.split(' ').map(|x| x.parse().unwrap()).collect();
                    for dx in -1..=1 {
                        for dz in -1..=1 {
                            world
                                .level
                                .get_or_fetch_chunk(Vector2::new(v[0] + dx, v[1] + dz), |_| ())
                                .await;
                        }
                    }
                }
                "cmd" => {
                    let dispatcher = server.command_dispatcher.load();
                    dispatcher.handle_command(&source, rest);
                    for w in server.worlds.load().iter() {
                        w.entity_tracker.flush_pending_data();
                    }
                    idle_passes(
                        &server,
                        std::env::var("PARITY_IDLE_CMD")
                            .ok()
                            .and_then(|v| v.parse().ok())
                            .unwrap_or(1),
                    );
                }
                "tick" => {
                    for _ in 0..rest.parse::<u32>().unwrap() {
                        let s = server.clone();
                        tokio::task::block_in_place(|| s.tick());
                        // the stepped tick sends its own entity changes; vanilla's frozen server keeps ticking between steps
                        // and runs `ServerEntity.sendChanges` again (idle pass), which advances the update intervals
                        idle_passes(
                            &server,
                            std::env::var("PARITY_IDLE_AFTER")
                                .ok()
                                .and_then(|v| v.parse().ok())
                                .unwrap_or(1),
                        );
                        tokio::time::sleep(std::time::Duration::from_millis(4)).await;
                    }
                }
                "flush" => {
                    // one frozen server-loop pass without a level tick: vanilla's `ServerChunkCache.tick` keeps broadcasting
                    // changed blocks (and light) while frozen, so commands run between steps reach the clients before the
                    // next step (the scenario setup before tick 0)
                    for w in server.worlds.load().iter() {
                        w.level.light_engine.flush_pending(&w.level);
                        w.flush_block_updates();
                        w.flush_synced_block_events();
                    }
                    idle_passes(&server, 1);
                }
                "ids" => {
                    // Alignment must not hand out an id a live entity already holds (e.g. a generated
                    // mineshaft minecart): `get_entity_by_id` would then find the wrong entity.
                    let mut next: i32 = rest.parse().unwrap();
                    while world.get_entity_by_id(next).is_some() {
                        next += 1;
                    }
                    pumpkin_core::entity::Entity::set_next_entity_id(next);
                }
                "ping" => {
                    // delivery marker of the harness: queued behind everything already sent to each player
                    let id: i32 = rest.parse().unwrap();
                    for w in server.worlds.load().iter() {
                        for p in w.players.load().iter() {
                            p.try_send_client_packet(
                                &pumpkin_protocol::java::client::play::CPlayPing::new(id),
                            );
                            println!("G\t{}", p.gameprofile.name);
                        }
                    }
                }
                "players" => {
                    for w in server.worlds.load().iter() {
                        for p in w.players.load().iter() {
                            println!(
                                "P\t{}\t{:032x}\t{}",
                                p.gameprofile.name,
                                p.gameprofile.id.as_u128(),
                                p.entity_id()
                            );
                        }
                    }
                }
                "dump" => {
                    let mut parts = rest.split(' ');
                    let label = parts.next().unwrap_or("");
                    let mut out = String::new();
                    for u in parts.filter(|u| !u.is_empty()) {
                        let Ok(id) = uuid::Uuid::parse_str(u) else {
                            continue;
                        };
                        let mut nbt = NbtCompound::new();
                        // every dimension: a player or entity that left the overworld is still queried (`data get entity`)
                        let worlds = server.worlds.load();
                        // vanilla `level.getEntity(uuid)`: a dead player removed from its level (D80) is not found
                        let eid = if let Some(p) =
                            worlds.iter().find_map(|w| w.get_player_by_uuid(id))
                        {
                            if p.removed_from_level
                                .load(std::sync::atomic::Ordering::Relaxed)
                            {
                                continue;
                            }
                            use pumpkin_core::entity::EntityBase;
                            p.write_nbt(&mut nbt);
                            p.entity_id()
                        } else if let Some(e) = worlds.iter().find_map(|w| w.get_entity_by_uuid(id))
                        {
                            e.write_nbt(&mut nbt);
                            e.get_entity().entity_id
                        } else {
                            continue;
                        };
                        let mut fields = Vec::new();
                        crate::etrace::compound("", &nbt, &mut fields);
                        fields.sort();
                        fields.push(("__id".into(), format!("i:{eid}")));
                        for (p, v) in fields {
                            out.push_str(&format!("F\t{label}\t{u}\t{p}\t{v}\n"));
                        }
                    }
                    print!("{out}");
                }
                "stop" => {
                    println!("\u{1}DONE");
                    break;
                }
                _ => eprintln!("live: unknown op {line}"),
            }
            println!("\u{1}DONE");
            let _ = std::io::stdout().flush();
        }
        server.shutdown().await;
    });
}

/// Vanilla's frozen server loop keeps running `ServerEntity.sendChanges` between steps (idle passes).
fn idle_passes(server: &std::sync::Arc<pumpkin_core::server::Server>, n: u32) {
    for _ in 0..n {
        for w in server.worlds.load().iter() {
            for p in w.players.load().iter() {
                p.send_velocity_changes();
            }
            w.entity_tracker.update_all(w);
        }
    }
}
