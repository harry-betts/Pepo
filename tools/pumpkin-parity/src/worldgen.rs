//! Generate a rectangle of chunks with a real in-process Pumpkin `Server` (so the production
//! `WorldPortal`, block placement rules etc.
//!
//! Are used) on top of a vanilla-layout world folder, `pumpkin-parity worldgen <world-root> <seed> <dimension> <cx0> <cz0> <cx1> <cz1>`
//! The world root must contain the vanilla `level.dat` copied from the oracle run, so both engines
//! share the seed and generator settings. Region files are written under `dimensions/<ns>/<name>/region`.
use pumpkin_config::chunk::{AnvilChunkConfig, ChunkCompression, ChunkConfig, Compression};
use pumpkin_config::{AdvancedConfiguration, BasicConfiguration, TelemetryConfig};
use pumpkin_core::{data::VanillaData, server::Server};
use pumpkin_data::dimension::Dimension;
use pumpkin_util::{PermissionLvl, math::vector2::Vector2};
use std::path::PathBuf;

pub fn dimension_of(name: &str) -> Dimension {
    match name {
        "overworld" => Dimension::OVERWORLD,
        "the_nether" => Dimension::THE_NETHER,
        "the_end" => Dimension::THE_END,
        d => panic!("dimension {d}"),
    }
}

/// The level `name`: a built-in one or (with a namespace) a data pack dimension.
pub fn world_of(server: &Server, name: &str) -> std::sync::Arc<pumpkin_core::world::World> {
    if !name.contains(':') {
        return server.get_world_from_dimension(&dimension_of(name));
    }
    server
        .worlds
        .load()
        .iter()
        .find(|world| world.dimension.minecraft_name == name)
        .unwrap_or_else(|| panic!("no level {name}"))
        .clone()
}

/// Boot a real in-process Pumpkin server on the world folder `root` (anvil + zlib storage).
pub async fn boot(root: &std::path::Path) -> std::sync::Arc<Server> {
    {
        let basic = BasicConfiguration {
            default_level_name: root.to_string_lossy().into_owned(),
            allow_nether: true,
            allow_end: true,
            allow_chat_reports: false,
            // the vanilla oracle runs with `allow-flight=true` (live_lib.VanillaDriver)
            allow_flight: true,
            op_permission_level: PermissionLvl::Four,
            hardcore: std::env::var("PARITY_HARDCORE").is_ok_and(|v| v == "true"),
            // live harness knob (`PUMPKIN_ENV`): the vanilla oracle has no `server-icon.png`, so no icon in `server_data`
            use_favicon: std::env::var_os("PARITY_NO_FAVICON").is_none(),
            ..Default::default()
        };
        let mut adv = AdvancedConfiguration::default();
        adv.networking.java.online_mode = false;
        adv.networking.java.encryption = false;
        // The vanilla oracle runs with view-distance/simulation-distance 4 (live_lib.VanillaDriver); match it.
        let vd: u8 = std::env::var("PARITY_VD")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(4);
        adv.networking.java.view_distance =
            std::num::NonZero::new(vd).unwrap_or(std::num::NonZero::<u8>::MIN);
        adv.networking.java.simulation_distance =
            std::num::NonZero::new(vd).unwrap_or(std::num::NonZero::<u8>::MIN);
        // live harness knobs (live_lib `PUMPKIN_ENV`): status and resource pack configuration of the vanilla `server.properties` counterparts
        if let Ok(v) = std::env::var("PARITY_MOTD") {
            adv.networking.java.motd = v;
        }
        // a harness group holds up to 48 bots (live_lib `full`): Pumpkin's own default of 20 players would refuse them with `server_full`
        adv.networking.java.max_players = 200;
        if let Some(v) = std::env::var("PARITY_MAX_PLAYERS")
            .ok()
            .and_then(|v| v.parse().ok())
        {
            adv.networking.java.max_players = v;
        }
        if let Ok(v) = std::env::var("PARITY_RESOURCE_PACK") {
            // url|sha1|prompt|force
            let mut it = v.split('|');
            adv.resource_pack.java.enabled = true;
            adv.resource_pack.java.url = it.next().unwrap_or_default().to_string();
            adv.resource_pack.java.sha1 = it.next().unwrap_or_default().to_string();
            adv.resource_pack.java.prompt_message = it.next().unwrap_or_default().to_string();
            adv.resource_pack.java.force = it.next() == Some("true");
        }
        adv.networking.bedrock.enabled = false;
        adv.networking.bedrock.online_mode = false;
        adv.networking.bedrock.authentication.enabled = false;
        adv.player_data.save_player_data = true;
        adv.advancement.save_advancements = true; // vanilla saves them on leave: rejoin scenarios (m3_player_files) read them back
        adv.update_checker.enabled = false;
        // harness switch for the optional second decoration pass (`world.decoration_passes`)
        adv.world.decoration_passes = std::env::var("PARITY_DECORATION_PASSES")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(1);
        adv.world.chunk = ChunkConfig::Anvil(AnvilChunkConfig {
            compression: ChunkCompression {
                algorithm: Compression::ZLib,
                level: 6,
            },
        });
        Server::new(
            basic,
            adv,
            TelemetryConfig::default(),
            VanillaData::default(),
            Vec::new(),
        )
        .await
        .expect("server")
    }
}

pub fn run(args: &[String]) {
    let root = PathBuf::from(&args[0]);
    let name = args[2].clone();
    let n: Vec<i32> = args[3..7]
        .iter()
        .map(|v| v.parse().expect("chunk coord"))
        .collect();
    let _ = rayon::ThreadPoolBuilder::new()
        .thread_name(|i| format!("Rayon-Parity-{i}"))
        .build_global();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let server = boot(&root).await;
        let world = world_of(&server, &name);
        // PARITY_GEN_ORDER selects how the rectangle is requested (vanilla feature generation across chunk
        // borders is scheduling dependent, so the harness probes order sensitivity on the Pumpkin side too):
        //   par: all chunks at once; fwd (default, closest to what the vanilla server produces)/rev: one chunk at a
        //   time in row-major / reversed order;
        //   shuf: one at a time in a fixed pseudo-random order.
        let mut order: Vec<(i32, i32)> = Vec::new();
        for cx in n[0]..=n[2] {
            for cz in n[1]..=n[3] {
                order.push((cx, cz));
            }
        }
        let mode = std::env::var("PARITY_GEN_ORDER").unwrap_or_else(|_| "fwd".to_string());
        match mode.as_str() {
            "rev" => order.reverse(),
            "shuf" => {
                let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
                for i in (1..order.len()).rev() {
                    state ^= state << 13;
                    state ^= state >> 7;
                    state ^= state << 17;
                    order.swap(i, (state % (i as u64 + 1)) as usize);
                }
            }
            _ => {}
        }
        if mode == "par" {
            let mut tasks = Vec::new();
            for (cx, cz) in order {
                let level = world.level.clone();
                tasks.push(tokio::spawn(async move {
                    level.get_or_fetch_chunk(Vector2::new(cx, cz), |_| ()).await;
                }));
            }
            for t in tasks {
                t.await.expect("chunk task");
            }
        } else {
            for (cx, cz) in order {
                world
                    .level
                    .get_or_fetch_chunk(Vector2::new(cx, cz), |_| ())
                    .await;
            }
        }
        server.save_all().await.expect("save");
        server.shutdown().await;
        if std::env::var_os("PUMPKIN_DECORATION_STATS").is_some() {
            eprintln!("{}", pumpkin_world::generation::decoration::stats_report());
        }
    });
}
