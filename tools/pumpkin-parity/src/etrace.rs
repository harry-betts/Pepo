//! Entity trace: run a command script on an in-process Pumpkin server and print the canonical NBT of every
//! non-player entity (`EntityBase::write_nbt`, the same data vanilla's `data get entity` shows).
//!
//! `pumpkin-parity etrace <world-root> <script>`; script lines as for `redstone` plus
//!   `dump <label>`  print every entity as lines `F\t<label>\t<uuid-hex>\t<path>\t<value>`
//! Values: `b:`/`s:`/`i:`/`l:` decimal, `f:`/`d:` raw IEEE bits in hex, `S:` string. Compounds/lists are flattened to
//! `a.b` / `a[0]` paths; list/array lengths are emitted as `path#len`.
use std::path::PathBuf;

use pumpkin_data::dimension::Dimension;
use pumpkin_nbt::{compound::NbtCompound, tag::NbtTag};
use pumpkin_util::math::vector2::Vector2;

fn flat(path: &str, tag: &NbtTag, out: &mut Vec<(String, String)>) {
    match tag {
        NbtTag::Byte(v) => out.push((path.into(), format!("b:{v}"))),
        NbtTag::Short(v) => out.push((path.into(), format!("s:{v}"))),
        NbtTag::Int(v) => out.push((path.into(), format!("i:{v}"))),
        NbtTag::Long(v) => out.push((path.into(), format!("l:{v}"))),
        NbtTag::Float(v) => out.push((path.into(), format!("f:{:08x}", v.to_bits()))),
        NbtTag::Double(v) => out.push((path.into(), format!("d:{:016x}", v.to_bits()))),
        NbtTag::String(v) => out.push((path.into(), format!("S:{v}"))),
        NbtTag::List(l) => {
            out.push((format!("{path}#len"), format!("i:{}", l.len())));
            for (i, t) in l.iter().enumerate() {
                flat(&format!("{path}[{i}]"), t, out);
            }
        }
        NbtTag::Compound(c) => compound(path, c, out),
        NbtTag::IntArray(a) => {
            out.push((format!("{path}#len"), format!("i:{}", a.len())));
            for (i, v) in a.iter().enumerate() {
                out.push((format!("{path}[{i}]"), format!("i:{v}")));
            }
        }
        NbtTag::LongArray(a) => {
            out.push((format!("{path}#len"), format!("i:{}", a.len())));
            for (i, v) in a.iter().enumerate() {
                out.push((format!("{path}[{i}]"), format!("l:{v}")));
            }
        }
        NbtTag::ByteArray(a) => {
            out.push((format!("{path}#len"), format!("i:{}", a.len())));
            for (i, v) in a.iter().enumerate() {
                out.push((format!("{path}[{i}]"), format!("b:{v}")));
            }
        }
        NbtTag::End => {}
    }
}

pub fn compound(path: &str, c: &NbtCompound, out: &mut Vec<(String, String)>) {
    for (k, v) in &c.child_tags {
        let p = if path.is_empty() {
            k.to_string()
        } else {
            format!("{path}.{k}")
        };
        flat(&p, v, out);
    }
}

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
        let mut out = String::new();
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
                "ids" => {
                    // `ids <n>`: make the next created entity id equal n (vanilla's counter starts at 1 and the
                    // id feeds e.g. the resting-item move phase `(tickCount + id) % 4`).
                    pumpkin_core::entity::Entity::set_next_entity_id(rest.parse().unwrap());
                }
                "dump" => {
                    for e in world.entities.load().iter() {
                        let mut nbt = NbtCompound::new();
                        e.write_nbt(&mut nbt);
                        let mut fields = Vec::new();
                        compound("", &nbt, &mut fields);
                        fields.sort();
                        let id = format!("{:032x}", e.get_entity().entity_uuid.as_u128());
                        fields.push(("__id".into(), format!("i:{}", e.get_entity().entity_id)));
                        for (p, v) in fields {
                            out.push_str(&format!("F\t{rest}\t{id}\t{p}\t{v}\n"));
                        }
                    }
                }
                _ => panic!("script op {line}"),
            }
        }
        print!("{out}");
        server.shutdown().await;
    });
}
