//! Generate a rectangle of chunks with Pumpkin into a vanilla-layout world folder.
//!
//! `pumpkin-parity worldgen <world-root> <seed> <dimension> <cx0> <cz0> <cx1> <cz1>`
//! The world root should contain a vanilla `level.dat` (copied from the vanilla oracle run) so both
//! engines share generator settings. Region files are written under `dimensions/<ns>/<name>/region`.
use pumpkin_config::world::LevelConfig;
use pumpkin_data::dimension::Dimension;
use pumpkin_util::math::vector2::Vector2;
use pumpkin_world::level::Level;
use std::path::PathBuf;

pub fn run(args: &[String]) {
    let root = PathBuf::from(&args[0]);
    let seed: i64 = args[1].parse().expect("seed");
    let dimension = match args[2].as_str() {
        "overworld" => Dimension::OVERWORLD,
        "the_nether" => Dimension::THE_NETHER,
        "the_end" => Dimension::THE_END,
        d => panic!("dimension {d}"),
    };
    let n: Vec<i32> = args[3..7].iter().map(|v| v.parse().expect("chunk coord")).collect();
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
    rt.block_on(async {
        let level = Level::from_root_folder(&LevelConfig::default(), root, seed, dimension);
        let mut tasks = Vec::new();
        for cx in n[0]..=n[2] {
            for cz in n[1]..=n[3] {
                let level = level.clone();
                tasks.push(tokio::spawn(async move {
                    level.get_or_fetch_chunk(Vector2::new(cx, cz), |_| ()).await;
                }));
            }
        }
        for t in tasks {
            t.await.expect("chunk task");
        }
        level.shutdown().await;
    });
}
