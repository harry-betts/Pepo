//! Run a command script on an in-process Pumpkin server and save the world.
//!
//! `pumpkin-parity redstone <world-root> <script>`; script lines:
//!   `chunk <cx> <cz>`  load (generate) the chunk and its neighbours
//!   `cmd <command>`    execute a command as the console
//!   `tick <n>`         run n server ticks
use std::path::PathBuf;

use pumpkin_data::dimension::Dimension;
use pumpkin_util::math::vector2::Vector2;

pub fn run(args: &[String]) {
    let root = PathBuf::from(&args[0]);
    let script = std::fs::read_to_string(&args[1]).expect("script");
    let _ = rayon::ThreadPoolBuilder::new()
        .thread_name(|i| format!("Rayon-Parity-{i}"))
        .build_global();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let server = crate::worldgen::boot(&root).await;
        let world = server.get_world_from_dimension(&Dimension::OVERWORLD);
        let source = pumpkin_core::command::CommandSender::Console.into_source(&server);
        for line in script.lines().filter(|l| !l.trim().is_empty()) {
            let (op, rest) = line.split_once(' ').unwrap_or((line, ""));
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
                    if std::env::var("PARITY_CMD_TRACE").is_ok() {
                        eprintln!("> {rest}");
                    }
                    let dispatcher = server.command_dispatcher.load();
                    if std::env::var("PARITY_FEEDBACK").is_ok() {
                        // feedback and error text go to the console sender (stdout), like vanilla's console log
                        dispatcher.handle_command(&source, rest);
                    } else if let Err(e) = dispatcher.execute_input(rest, &source) {
                        eprintln!("command failed: {rest}: {e:?}");
                    }
                }
                "light" => {
                    // debug: `light x y z` prints block/sky light of a position to stderr
                    let v: Vec<i32> = rest.split(' ').map(|x| x.parse().unwrap()).collect();
                    let p = pumpkin_util::math::position::BlockPos::new(v[0], v[1], v[2]);
                    eprintln!(
                        "[light] {} {} {} block={:?} sky={} state={}",
                        v[0],
                        v[1],
                        v[2],
                        world.get_block_light_level(&p),
                        world.get_sky_light_level(&p),
                        world.get_block(&p).name
                    );
                }
                "align" => {
                    // `align <mod> <rem>`: tick until the world age is `rem` modulo `mod` (opt-in game-time phase alignment with
                    // the vanilla run, REDSTONE_PHASE_ALIGN); at most `mod` ticks
                    let v: Vec<i64> = rest.split(' ').map(|x| x.parse().unwrap()).collect();
                    let mut n = 0;
                    while world.get_world_age() % v[0] != v[1] && n < v[0] {
                        let s = server.clone();
                        tokio::task::block_in_place(|| s.tick());
                        tokio::time::sleep(std::time::Duration::from_millis(8)).await;
                        n += 1;
                    }
                }
                "tick" => {
                    for _ in 0..rest.parse::<u32>().unwrap() {
                        let s = server.clone();
                        tokio::task::block_in_place(|| s.tick());
                        // let asynchronous per-tick work (chunk tasks, packet flushes) settle so runs are repeatable
                        tokio::time::sleep(std::time::Duration::from_millis(8)).await;
                    }
                }
                _ => panic!("script op {line}"),
            }
        }
        server.save_all().await.expect("save");
        server.shutdown().await;
    });
}
