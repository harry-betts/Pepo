//! Isolated feature probe: `pumpkin-parity features <world-root> <seed> <dimension> <centres-file> <out-file>`.
//!
//! For every `cx cz` line of the centres file, generate the 3x3 chunk area to the Carvers stage and run the
//! Features stage for the centre chunk only (`pumpkin_world::chunk_system::generate_isolated_features`), then
//! dump the 3x3 block areas in the same run-length format as `tools/parity/oracle/FeaturesOracle.java`.
use crate::worldgen::{boot, world_of};
use pumpkin_core::world::WorldPortal;
use pumpkin_data::{Block, BlockStateId};
use pumpkin_util::math::vector3::Vector3;
use pumpkin_world::chunk_system::{Chunk, generate_isolated_features};
use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::Arc;

fn state_key(id: BlockStateId) -> String {
    let block = Block::from_state_id(id);
    let name = if block.name.starts_with("minecraft:") {
        block.name.to_string()
    } else {
        format!("minecraft:{}", block.name)
    };
    let mut props: Vec<String> = block
        .properties(id)
        .map(|p| {
            p.to_props()
                .iter()
                .map(|p| format!("{}={}", p.key_str(), p.value_str()))
                .collect()
        })
        .unwrap_or_default();
    if props.is_empty() {
        return name;
    }
    props.sort();
    format!("{name}[{}]", props.join(","))
}

fn loot(t: &pumpkin_nbt::compound::NbtCompound) -> String {
    format!(
        "table={} seed={}",
        t.get_string("LootTable").unwrap_or("-"),
        t.get_long("LootTableSeed").unwrap_or(0)
    )
}

pub fn run(args: &[String]) {
    let root = PathBuf::from(&args[0]);
    // optional 6th argument: "terrain" dumps the chunks before the Features stage
    let run_features = args.get(5).map(String::as_str) != Some("terrain");
    let name = args[2].clone();
    let centres: Vec<(i32, i32)> = std::fs::read_to_string(&args[3])
        .expect("centres")
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            let mut it = l.split_whitespace();
            (
                it.next().unwrap().parse().unwrap(),
                it.next().unwrap().parse().unwrap(),
            )
        })
        .collect();
    let _ = rayon::ThreadPoolBuilder::new()
        .thread_name(|i| format!("Rayon-Parity-{i}"))
        .build_global();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let out = rt.block_on(async {
        let server = boot(&root).await;
        let world = world_of(&server, &name);
        let portal = Arc::new(WorldPortal(world.clone()));
        let generator = world.level.world_gen();
        let mut out = String::new();
        for (cx, cz) in centres {
            let gen_ = generator.clone();
            let portal = portal.clone();
            let chunks = tokio::task::spawn_blocking(move || {
                generate_isolated_features(&gen_, portal.as_ref(), cx, cz, run_features)
            })
            .await
            .expect("generate");
            writeln!(out, "center {} {cx} {cz} -", args[2]).unwrap();
            // PARITY_CONTENTS=1: also dump the centre chunk's generated block entities (`BE`) and structure entities (`E`),
            // same line format as `oracle/StructureContentsOracle.java`
            let mut chunks = chunks;
            let mut contents = String::new();
            if std::env::var_os("PARITY_CONTENTS").is_some()
                && let Some(Chunk::Proto(p)) = chunks.get_mut(4)
            {
                // the last block entity written at a position wins
                let mut by_pos = std::collections::BTreeMap::new();
                for t in &p.pending_block_entities {
                    let pos = (
                        t.get_int("x").unwrap_or(0),
                        t.get_int("y").unwrap_or(0),
                        t.get_int("z").unwrap_or(0),
                    );
                    by_pos.insert(pos, t);
                }
                for ((x, y, z), t) in by_pos {
                    let mob = t
                        .get_compound("SpawnData")
                        .and_then(|d| d.get_compound("entity"))
                        .and_then(|e| e.get_string("id"))
                        .unwrap_or("-");
                    write!(
                        contents,
                        "BE {cx} {cz} {x} {y} {z} {} mob={mob} {}",
                        t.get_string("id").unwrap_or("-"),
                        loot(t)
                    )
                    .unwrap();
                    if let Some(bees) = t.get_list("bees") {
                        let bees: Vec<String> = bees
                            .iter()
                            .filter_map(pumpkin_nbt::tag::NbtTag::extract_compound)
                            .map(|b| {
                                let id = b
                                    .get_compound("entity_data")
                                    .and_then(|e| e.get_string("id"))
                                    .unwrap_or("-");
                                let ticks = b.get_int("ticks_in_hive").unwrap_or(-1);
                                format!(
                                    "{id}:{ticks}:{}",
                                    b.get_int("min_ticks_in_hive").unwrap_or(-1)
                                )
                            })
                            .collect();
                        write!(contents, " bees={}", bees.join(",")).unwrap();
                    }
                    contents.push('\n');
                }
                for t in p.take_pending_structure_entities() {
                    let at: Vec<f64> = t
                        .get_list("Pos")
                        .map(|l| {
                            l.iter()
                                .filter_map(pumpkin_nbt::tag::NbtTag::extract_double)
                                .collect()
                        })
                        .unwrap_or_default();
                    let [x, y, z] = [0, 1, 2].map(|i| at.get(i).copied().unwrap_or(0.0));
                    writeln!(
                        contents,
                        "E {cx} {cz} {x:?} {y:?} {z:?} {} {}",
                        t.get_string("id").unwrap_or("-"),
                        loot(&t)
                    )
                    .unwrap();
                }
            }
            for (idx, chunk) in chunks.iter().enumerate() {
                let (dx, dz) = (idx as i32 / 3 - 1, idx as i32 % 3 - 1);
                let Chunk::Proto(p) = chunk else {
                    panic!("level chunk")
                };
                let min_y = i32::from(p.bottom_y());
                let height = i32::from(p.height());
                writeln!(out, "chunk {} {} {min_y} {height}", cx + dx, cz + dz).unwrap();
                let mut prev: Option<String> = None;
                let mut run = 0u32;
                for y in min_y..min_y + height {
                    for z in 0..16 {
                        for x in 0..16 {
                            let id = p.get_block_state(&Vector3::new(x, y, z));
                            let k = state_key(id);
                            if prev.as_deref() == Some(k.as_str()) {
                                run += 1;
                            } else {
                                if let Some(pk) = prev.take() {
                                    writeln!(out, "{run} {pk}").unwrap();
                                }
                                prev = Some(k);
                                run = 1;
                            }
                        }
                    }
                }
                writeln!(out, "{run} {}", prev.unwrap()).unwrap();
                writeln!(out, "end").unwrap();
                // debug: PARITY_BIOME_FILE=<path> also dumps the stored quart biomes (qy 18..=24) of every chunk, same
                // line format as `FeaturesOracle` (`B cx cz qx qy qz name`), to compare biome storage with vanilla
                if let Some(bpath) = std::env::var_os("PARITY_BIOME_FILE") {
                    use std::io::Write as _;
                    let mut f = std::fs::OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open(bpath)
                        .unwrap();
                    // PARITY_BIOME_QY="from,to" changes the quart y range
                    let (lo, hi) = std::env::var("PARITY_BIOME_QY")
                        .ok()
                        .and_then(|v| {
                            v.split_once(',')
                                .map(|(a, b)| (a.parse().unwrap(), b.parse().unwrap()))
                        })
                        .unwrap_or((18, 24));
                    for qy in lo..=hi {
                        for qz in 0..4 {
                            for qx in 0..4 {
                                let b = p.get_biome(qx, qy, qz);
                                writeln!(
                                    f,
                                    "B {} {} {qx} {qy} {qz} {}",
                                    cx + dx,
                                    cz + dz,
                                    b.registry_id
                                )
                                .unwrap();
                            }
                        }
                    }
                }
            }
            out.push_str(&contents);
        }
        server.shutdown().await;
        out
    });
    std::fs::write(&args[4], out).expect("write dump");
}
