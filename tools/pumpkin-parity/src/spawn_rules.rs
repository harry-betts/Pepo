//! Spawn-rule probe (ENTITY-06 deterministic gates): `pumpkin-parity spawn_rules <world-root> <script> <out>`.
//! Mirrors tools/parity/oracle/SpawnRulesOracle.java op for op:
//!   `cmd <command>` | `tick <n>` | `light` | `types <file>` | `env x y z name` | `qa x y z reason mode` | `tinfo` | `echo ..`
//! Each query runs `check_spawn_rules` / the placement-type check with a scripted random source (every draw returns
//! the lowest, mode `z`, or highest, mode `m`, value) and prints the draw log next to the results.
use std::fmt::Write as _;
use std::path::PathBuf;

use pumpkin_data::dimension::Dimension;
use pumpkin_data::entity::EntityType;
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::math::vector2::Vector2;

use pumpkin_core::entity::mob::spawn::EntitySpawnReason;

fn reason_of(s: &str) -> EntitySpawnReason {
    match s {
        "natural" => EntitySpawnReason::Natural,
        "chunk_generation" => EntitySpawnReason::ChunkGeneration,
        "spawner" => EntitySpawnReason::Spawner,
        "structure" => EntitySpawnReason::Structure,
        "breeding" => EntitySpawnReason::Breeding,
        "mob_summoned" => EntitySpawnReason::MobSummoned,
        "jockey" => EntitySpawnReason::Jockey,
        "event" => EntitySpawnReason::Event,
        "conversion" => EntitySpawnReason::Conversion,
        "reinforcement" => EntitySpawnReason::Reinforcement,
        "triggered" => EntitySpawnReason::Triggered,
        "bucket" => EntitySpawnReason::Bucket,
        "spawn_item_use" => EntitySpawnReason::SpawnItemUse,
        "command" => EntitySpawnReason::Command,
        "dispenser" => EntitySpawnReason::Dispenser,
        "patrol" => EntitySpawnReason::Patrol,
        "trial_spawner" => EntitySpawnReason::TrialSpawner,
        "load" => EntitySpawnReason::Load,
        "dimension_travel" => EntitySpawnReason::DimensionTravel,
        other => panic!("reason {other}"),
    }
}

fn category_of(s: &str) -> &'static pumpkin_data::entity::MobCategory {
    use pumpkin_data::entity::MobCategory;
    match s {
        "monster" => &MobCategory::MONSTER,
        "creature" => &MobCategory::CREATURE,
        "ambient" => &MobCategory::AMBIENT,
        "axolotls" => &MobCategory::AXOLOTLS,
        "underground_water_creature" => &MobCategory::UNDERGROUND_WATER_CREATURE,
        "water_creature" => &MobCategory::WATER_CREATURE,
        "water_ambient" => &MobCategory::WATER_AMBIENT,
        "misc" => &MobCategory::MISC,
        other => panic!("category {other}"),
    }
}

pub fn run(args: &[String]) {
    let root = PathBuf::from(&args[0]);
    let script = std::fs::read_to_string(&args[1]).expect("script");
    let out_path = PathBuf::from(&args[2]);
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
        let mut out = String::new();
        let mut types: Vec<String> = Vec::new();
        let mut env_name = String::new();
        for line in script.lines().filter(|l| !l.trim().is_empty()) {
            let (op, rest) = line.split_once(' ').unwrap_or((line, ""));
            match op {
                "echo" => {
                    let _ = writeln!(out, "# {rest}");
                }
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
                    if let Err(e) = dispatcher.execute_input(rest, &source) {
                        eprintln!("command failed: {rest}: {e:?}");
                    }
                }
                "tick" => {
                    for _ in 0..rest.parse::<u32>().unwrap() {
                        let s = server.clone();
                        tokio::task::block_in_place(|| s.tick());
                        tokio::time::sleep(std::time::Duration::from_millis(8)).await;
                    }
                }
                "light" => {
                    world.flush_block_updates();
                    world.level.light_engine.flush_pending(&world.level);
                }
                "types" => {
                    types = std::fs::read_to_string(rest)
                        .expect("types file")
                        .lines()
                        .filter(|l| !l.is_empty())
                        .map(str::to_string)
                        .collect();
                }
                "env" => {
                    let v: Vec<&str> = rest.split(' ').collect();
                    world.level.light_engine.flush_pending(&world.level);
                    env_name = v[3].to_string();
                    let pos = BlockPos::new(
                        v[0].parse().unwrap(),
                        v[1].parse().unwrap(),
                        v[2].parse().unwrap(),
                    );
                    let sky = world.get_sky_light_level(&pos);
                    let block = world.get_block_light_level(&pos).unwrap_or(0);
                    let _ = writeln!(
                        out,
                        "E\t{env_name}\t{sky} {block} {} {} {} {}",
                        world.get_max_local_raw_brightness(&pos),
                        world.get_sky_darken(),
                        world.is_thundering(),
                        world.level_info.load().difficulty as i32
                    );
                }
                "qa" => {
                    let v: Vec<&str> = rest.split(' ').collect();
                    let pos = BlockPos::new(
                        v[0].parse().unwrap(),
                        v[1].parse().unwrap(),
                        v[2].parse().unwrap(),
                    );
                    let reason = reason_of(v[3]);
                    let max = v[4] == "m";
                    let thundering = world.is_thundering();
                    for id in &types {
                        let name = id.strip_prefix("minecraft:").unwrap_or(id);
                        let Some(entity_type) = EntityType::from_name(name) else {
                            let _ =
                                writeln!(out, "Q\t{env_name}\t{id}\t{}\t{}\tMISSING", v[3], v[4]);
                            continue;
                        };
                        let ok = pumpkin_core::world::natural_spawner::spawn_placement_ok(
                            &world,
                            &pos,
                            entity_type,
                        );
                        let (rules, log) =
                            pumpkin_core::entity::spawn_rand::with_script(max, || {
                                pumpkin_core::entity::r#type::check_spawn_rules(
                                    entity_type,
                                    &world,
                                    &pos,
                                    thundering,
                                    reason,
                                )
                            });
                        let _ = writeln!(
                            out,
                            "Q\t{env_name}\t{id}\t{}\t{}\t{ok}\t{rules}\t{log}",
                            v[3], v[4]
                        );
                    }
                }
                "qn" => {
                    // qn x y z category dist mode
                    let v: Vec<&str> = rest.split(' ').collect();
                    let pos = BlockPos::new(
                        v[0].parse().unwrap(),
                        v[1].parse().unwrap(),
                        v[2].parse().unwrap(),
                    );
                    let cat = category_of(v[3]);
                    let dist: f64 = v[4].parse().unwrap();
                    let max = v[5] == "m";
                    let thundering = world.is_thundering();
                    for sp in pumpkin_core::world::natural_spawner::mobs_at(&world, cat, &pos) {
                        let name = sp.r#type.strip_prefix("minecraft:").unwrap_or(sp.r#type);
                        let Some(entity_type) = EntityType::from_name(name) else {
                            let _ = writeln!(
                                out,
                                "N\t{env_name}\t{}\t{}\t{}\t{}\tMISSING",
                                v[3], v[4], v[5], sp.r#type
                            );
                            continue;
                        };
                        let (ok, log) = pumpkin_core::entity::spawn_rand::with_script(max, || {
                            pumpkin_core::world::natural_spawner::is_valid_spawn_position_for_type(
                                &world,
                                &pos,
                                cat,
                                entity_type,
                                sp.r#type,
                                dist,
                                thundering,
                            )
                        });
                        let _ = writeln!(
                            out,
                            "N\t{env_name}\t{}\t{}\t{}\tminecraft:{name}\t{}\t{}\t{}\t{ok}\t{log}",
                            v[3], v[4], v[5], sp.weight, sp.min_count, sp.max_count
                        );
                    }
                }
                "qr" => {
                    // qr x y z category mode
                    let v: Vec<&str> = rest.split(' ').collect();
                    let pos = BlockPos::new(
                        v[0].parse().unwrap(),
                        v[1].parse().unwrap(),
                        v[2].parse().unwrap(),
                    );
                    let cat = category_of(v[3]);
                    let max = v[4] == "m";
                    let (res, log) = pumpkin_core::entity::spawn_rand::with_script(max, || {
                        pumpkin_core::world::natural_spawner::get_random_spawn_mob_at(
                            &world, cat, &pos,
                        )
                    });
                    let name = res.map_or("-".to_string(), |s| {
                        format!(
                            "minecraft:{}",
                            s.r#type.strip_prefix("minecraft:").unwrap_or(s.r#type)
                        )
                    });
                    let _ = writeln!(out, "R\t{env_name}\t{}\t{}\t{name}\t{log}", v[3], v[4]);
                }
                "minfo" => {
                    for id in &types {
                        let name = id.strip_prefix("minecraft:").unwrap_or(id);
                        let Some(entity_type) = EntityType::from_name(name) else {
                            let _ = writeln!(out, "M\t{id}\tMISSING");
                            continue;
                        };
                        let pos = pumpkin_util::math::vector3::Vector3::new(8.5, 100.0, 8.5);
                        let entity = pumpkin_core::entity::r#type::from_type(
                            entity_type,
                            pos,
                            &world,
                            uuid::Uuid::new_v4(),
                        );
                        let Some(mob) = entity.get_mob() else {
                            let _ = writeln!(out, "M\t{id}\t-");
                            continue;
                        };
                        let group_max = (0..=64)
                            .find(|n| mob.is_max_group_size_reached(*n))
                            .unwrap_or(-1);
                        let _ = writeln!(
                            out,
                            "M\t{id}\t{}\t{}\t{}\t{}\t{group_max}\t{}",
                            mob.remove_when_far_away(1.0e9),
                            mob.remove_when_far_away(0.0),
                            mob.requires_custom_persistence(),
                            entity_type.limit_per_chunk,
                            mob.get_mob_entity()
                                .persistence_required
                                .load(std::sync::atomic::Ordering::Relaxed),
                        );
                    }
                }
                "qm" => {
                    let v: Vec<&str> = rest.split(' ').collect();
                    let (x, y, z): (i32, i32, i32) = (
                        v[0].parse().unwrap(),
                        v[1].parse().unwrap(),
                        v[2].parse().unwrap(),
                    );
                    for id in &types {
                        let name = id.strip_prefix("minecraft:").unwrap_or(id);
                        let Some(entity_type) = EntityType::from_name(name) else {
                            continue;
                        };
                        let pos = pumpkin_util::math::vector3::Vector3::new(
                            f64::from(x) + 0.5,
                            f64::from(y),
                            f64::from(z) + 0.5,
                        );
                        let entity = pumpkin_core::entity::r#type::from_type(
                            entity_type,
                            pos,
                            &world,
                            uuid::Uuid::new_v4(),
                        );
                        if entity.get_mob().is_none() {
                            continue;
                        }
                        let rules =
                            pumpkin_core::world::natural_spawner::mob_check_spawn_rules(&entity);
                        let obstruction =
                            pumpkin_core::world::natural_spawner::mob_check_spawn_obstruction(
                                &entity, &world,
                            );
                        let _ = writeln!(out, "W\t{env_name}\t{id}\t{rules}\t{obstruction}");
                    }
                }
                "cats" => {
                    use pumpkin_data::entity::MobCategory;
                    for (name, c) in [
                        ("monster", &MobCategory::MONSTER),
                        ("creature", &MobCategory::CREATURE),
                        ("ambient", &MobCategory::AMBIENT),
                        ("axolotls", &MobCategory::AXOLOTLS),
                        (
                            "underground_water_creature",
                            &MobCategory::UNDERGROUND_WATER_CREATURE,
                        ),
                        ("water_creature", &MobCategory::WATER_CREATURE),
                        ("water_ambient", &MobCategory::WATER_AMBIENT),
                        ("misc", &MobCategory::MISC),
                    ] {
                        let _ = writeln!(
                            out,
                            "C\t{name}\t{}\t{}\t{}\t{}\t{}",
                            c.max,
                            c.is_friendly,
                            c.is_persistent,
                            MobCategory::NO_DESPAWN_DISTANCE,
                            c.despawn_distance
                        );
                    }
                }
                "tinfo" => {
                    for id in &types {
                        let name = id.strip_prefix("minecraft:").unwrap_or(id);
                        if let Some(t) = EntityType::from_name(name) {
                            let _ = writeln!(
                                out,
                                "T\t{id}\t{}\t{}\t{}\t{}\t{}",
                                pumpkin_core::world::natural_spawner::heightmap_name(t),
                                pumpkin_core::world::natural_spawner::placement_name(t),
                                pumpkin_core::world::natural_spawner::category_name(t),
                                t.can_spawn_far_from_player,
                                pumpkin_core::entity::r#type::is_allowed_in_peaceful(t)
                            );
                        }
                    }
                }
                _ => panic!("script op {line}"),
            }
        }
        std::fs::write(&out_path, out).expect("write out");
        server.shutdown().await;
    });
}
