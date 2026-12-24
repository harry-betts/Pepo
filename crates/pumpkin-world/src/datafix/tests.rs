//! Compares the port with vanilla's `DataFixers` on the fixtures written by `tools/parity/datafix_fixtures.py`.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use pumpkin_nbt::{compound::NbtCompound, tag::NbtTag};

use super::*;

/// A reader for the canonical SNBT vanilla prints.
struct Snbt<'a> {
    text: &'a [u8],
    at: usize,
}

impl Snbt<'_> {
    fn parse(text: &str) -> NbtTag {
        let mut reader = Snbt {
            text: text.as_bytes(),
            at: 0,
        };
        let tag = reader.value();
        assert_eq!(reader.at, reader.text.len(), "trailing SNBT in {text}");
        tag
    }

    fn peek(&self) -> u8 {
        self.text.get(self.at).copied().unwrap_or(0)
    }

    fn skip(&mut self, byte: u8) -> bool {
        while self.peek() == b' ' {
            self.at += 1;
        }
        let found = self.peek() == byte;
        self.at += usize::from(found);
        found
    }

    fn quoted(&mut self) -> String {
        let quote = self.peek();
        self.at += 1;
        let mut out = Vec::new();
        while self.peek() != quote {
            if self.peek() == b'\\' {
                self.at += 1;
                out.push(match self.peek() {
                    b'n' => b'\n',
                    other => other,
                });
            } else {
                out.push(self.peek());
            }
            self.at += 1;
        }
        self.at += 1;
        String::from_utf8(out).unwrap()
    }

    fn word(&mut self) -> String {
        let start = self.at;
        while !matches!(
            self.peek(),
            b'{' | b'}' | b'[' | b']' | b',' | b':' | b';' | 0
        ) {
            self.at += 1;
        }
        std::str::from_utf8(&self.text[start..self.at])
            .unwrap()
            .trim()
            .to_string()
    }

    fn value(&mut self) -> NbtTag {
        self.skip(b' ');
        match self.peek() {
            b'{' => {
                self.at += 1;
                let mut out = NbtCompound::new();
                while !self.skip(b'}') {
                    let key = if matches!(self.peek(), b'"' | b'\'') {
                        self.quoted()
                    } else {
                        self.word()
                    };
                    assert!(self.skip(b':'));
                    let value = self.value();
                    out.put(&key, value);
                    self.skip(b',');
                }
                NbtTag::Compound(out)
            }
            b'[' => {
                self.at += 1;
                let array = self.text.get(self.at + 1) == Some(&b';');
                let kind = self.peek();
                if array {
                    self.at += 2;
                }
                let mut out = Vec::new();
                while !self.skip(b']') {
                    out.push(self.value());
                    self.skip(b',');
                }
                if !array {
                    return NbtTag::List(out);
                }
                let numbers = out.iter().map(|t| match t {
                    NbtTag::Long(l) => *l,
                    NbtTag::Int(i) => i64::from(*i),
                    NbtTag::Byte(b) => i64::from(*b),
                    other => panic!("array element {other:?}"),
                });
                match kind {
                    b'I' => NbtTag::IntArray(numbers.map(|n| n as i32).collect()),
                    b'L' => NbtTag::LongArray(numbers.collect()),
                    _ => NbtTag::ByteArray(numbers.map(|n| n as i8).collect()),
                }
            }
            b'"' | b'\'' => NbtTag::String(self.quoted().into()),
            _ => {
                let word = self.word();
                let (number, suffix) = word.split_at(word.len() - 1);
                let typed = match suffix {
                    "b" | "B" => number.parse().ok().map(NbtTag::Byte),
                    "s" => number.parse().ok().map(NbtTag::Short),
                    "L" => number.parse().ok().map(NbtTag::Long),
                    "f" => number.parse().ok().map(NbtTag::Float),
                    "d" => number.parse().ok().map(NbtTag::Double),
                    _ => None,
                };
                typed
                    .or_else(|| word.parse().ok().map(NbtTag::Int))
                    .unwrap_or_else(|| NbtTag::String(word.into()))
            }
        }
    }
}

/// Differences between vanilla's result and ours. Vanilla keeps many old keys it no longer reads: a key that was in
/// the input and is not in our output is collected in `dropped` instead of reported.
fn diff(
    path: &str,
    key: &str,
    input: Option<&NbtTag>,
    vanilla: &NbtTag,
    ours: &NbtTag,
    out: &mut String,
    dropped: &mut BTreeSet<String>,
) {
    match (vanilla, ours) {
        (NbtTag::Compound(v), NbtTag::Compound(o)) => {
            let input = match input {
                Some(NbtTag::Compound(i)) => Some(i),
                _ => None,
            };
            for (key, value) in &v.child_tags {
                let path = format!("{path}.{key}");
                let before = input.and_then(|i| i.get(key));
                match o.get(key) {
                    Some(mine) => diff(&path, key, before, value, mine, out, dropped),
                    None if before.is_some() => {
                        dropped.insert(key.to_string());
                    }
                    None => {
                        let _ = writeln!(out, "  missing {path} = {value}");
                    }
                }
            }
            for (key, value) in &o.child_tags {
                if !v.has(key) {
                    let _ = writeln!(out, "  extra {path}.{key} = {value}");
                }
            }
        }
        (NbtTag::List(v), NbtTag::List(o)) if v.len() == o.len() => {
            // the order of hidden tooltip components comes from a hash set
            if key == "hidden_components" {
                let sorted = |l: &[NbtTag]| {
                    let mut l: Vec<String> = l.iter().map(ToString::to_string).collect();
                    l.sort();
                    l
                };
                if sorted(v) != sorted(o) {
                    let _ = writeln!(out, "  {path}: vanilla {vanilla} ours {ours}");
                }
                return;
            }
            let input = match input {
                Some(NbtTag::List(i)) => Some(i),
                _ => None,
            };
            for (n, (value, mine)) in v.iter().zip(o).enumerate() {
                let before = input.and_then(|i| i.get(n));
                diff(
                    &format!("{path}[{n}]"),
                    key,
                    before,
                    value,
                    mine,
                    out,
                    dropped,
                );
            }
        }
        _ => {
            if vanilla != ours {
                let _ = writeln!(out, "  {path}: vanilla {vanilla} ours {ours}");
            }
        }
    }
}

/// Runs one fixture file; `skip` lists paths that are expected to differ.
fn run(fixtures: &str, skip: &[&str]) {
    let mut failures = String::new();
    let mut dropped = BTreeSet::new();
    for line in fixtures.lines() {
        let mut parts = line.split('\t');
        let (Some(kind), Some(version), Some(input), Some(vanilla)) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            panic!("bad fixture line {line}");
        };
        let version: i32 = version.parse().unwrap();
        let input = Snbt::parse(input);
        let vanilla = Snbt::parse(vanilla);
        let NbtTag::Compound(mut ours) = input.clone() else {
            panic!("not a compound: {line}");
        };
        match kind {
            "ITEM_STACK" => upgrade_item(&mut ours, version),
            "ENTITY" | "ENTITY_TREE" => upgrade_entity(&mut ours, version),
            "BLOCK_ENTITY" => upgrade_block_entity(&mut ours, version),
            "CHUNK" => upgrade_chunk(&mut ours, version),
            "PLAYER" => upgrade_player(&mut ours, version),
            "STRUCTURE" => upgrade_template(&mut ours, version),
            // the level data becomes several files: `level_files_match_vanilla`
            "LEVEL" => continue,
            "SAVED_DATA_SCOREBOARD"
            | "SAVED_DATA_RAIDS"
            | "SAVED_DATA_MAP_DATA"
            | "SAVED_DATA_TICKETS"
            | "SAVED_DATA_RANDOM_SEQUENCES" => {
                let Some(NbtTag::Compound(data)) = ours.child_tags.get_mut("data") else {
                    continue;
                };
                match kind {
                    "SAVED_DATA_SCOREBOARD" => saved::scoreboard(data, version),
                    "SAVED_DATA_RAIDS" => saved::raids(data, version),
                    "SAVED_DATA_TICKETS" => saved::tickets(data, version),
                    "SAVED_DATA_RANDOM_SEQUENCES" => saved::random_sequences(data, version),
                    _ => saved::map(data, version),
                }
            }
            other => panic!("unknown type {other}"),
        }
        let mut report = String::new();
        diff(
            "",
            "",
            Some(&input),
            &vanilla,
            &NbtTag::Compound(ours),
            &mut report,
            &mut dropped,
        );
        // the dimension the oracle's chunk call is told about
        let report: Vec<&str> = report
            .lines()
            .filter(|l| !l.contains("__context") && !skip.iter().any(|s| l.contains(s)))
            .collect();
        if !report.is_empty() {
            let _ = writeln!(
                failures,
                "{kind} {version} {}\n{}",
                input.to_string().chars().take(160).collect::<String>(),
                report.join("\n")
            );
        }
    }
    assert!(failures.is_empty(), "differences to vanilla:\n{failures}");
}

#[test]
fn items_match_vanilla() {
    run(
        include_str!("fixtures/items.txt"),
        // vanilla keeps the old `HandItems` inside entity data next to `equipment`
        &["missing .components.minecraft:entity_data.HandItems"],
    );
}

#[test]
fn entities_match_vanilla() {
    run(
        include_str!("fixtures/entities.txt"),
        &[
            // intermediate forms vanilla writes on the way to `equipment` and leaves behind
            "missing .saddle",
            "missing .Passengers[0].saddle",
            "missing .body_armor_item",
            "missing .SpawnPotentials[0].data.entity.saddle",
        ],
    );
}

#[test]
fn chunks_match_vanilla() {
    run(
        include_str!("fixtures/chunks.txt"),
        &[
            // vanilla moves the 4x4x4 biomes aside and marks the chunk to get block resolution biomes (5116);
            // this server reads the old form as it is
            "missing .sections[0].noise_biomes",
            "extra .sections[0].biomes",
            "missing .sections[1].noise_biomes",
            "extra .sections[1].biomes",
            "missing .sections[2].noise_biomes",
            "extra .sections[2].biomes",
            "missing .retrogen",
            "extra .below_zero_retrogen",
            "missing .status",
            "extra .Status",
            "extra .Heightmaps",
            // hand-written stacks in the old form inside chunks of a later version
            "extra .block_entities[0].Items[0].count",
        ],
    );
}

#[test]
fn players_and_saved_data_match_vanilla() {
    // vanilla does not type `SelectedItem`
    run(include_str!("fixtures/level.txt"), &[".SelectedItem"]);
}

#[test]
fn current_names_stay_literal() {
    let mut e = NbtCompound::new();
    e.put_string("id", "minecraft:pig".to_string());
    e.put_string("CustomName", "{\"text\":\"j\"}".to_string());
    upgrade_entity(&mut e, CURRENT_DATA_VERSION);
    assert_eq!(e.get_string("CustomName"), Some("{\"text\":\"j\"}"));
}

/// The saved data files the folder upgrade writes from an old `level.dat`, against what vanilla makes of its `Data`.
#[test]
fn level_files_match_vanilla() {
    let line = include_str!("fixtures/level.txt")
        .lines()
        .find(|l| l.starts_with("LEVEL\t"))
        .unwrap();
    let mut parts = line.split('\t').skip(1);
    let version: i32 = parts.next().unwrap().parse().unwrap();
    let NbtTag::Compound(mut data) = Snbt::parse(parts.next().unwrap()) else {
        panic!("not a compound");
    };
    let NbtTag::Compound(vanilla) = Snbt::parse(parts.next().unwrap()) else {
        panic!("not a compound");
    };
    data.put_int("DataVersion", version);

    let dir = tempfile::tempdir().unwrap();
    let mut level = NbtCompound::new();
    level.put_compound("Data", data);
    let file = std::fs::File::create(dir.path().join("level.dat")).unwrap();
    pumpkin_nbt::nbt_compress::write_gzip_compound_tag(level, file).unwrap();
    upgrade_world_folder(dir.path()).unwrap();

    let read = |path: &str| {
        let file =
            std::fs::File::open(dir.path().join(path)).unwrap_or_else(|e| panic!("{path}: {e}"));
        let mut root = pumpkin_nbt::nbt_compress::read_gzip_compound_tag(file).unwrap();
        NbtTag::Compound(nbt::take_compound(&mut root, "data").unwrap())
    };
    let mut report = String::new();
    let end = "dimensions/minecraft/the_end/data/minecraft/ender_dragon_fight.dat";
    let overworld = "dimensions/minecraft/overworld/data/minecraft/world_border.dat";
    let nether = "dimensions/minecraft/the_nether/data/minecraft/world_border.dat";
    for (key, path) in [
        ("game_rules", "data/minecraft/game_rules.dat"),
        (
            "world_gen_settings",
            "data/minecraft/world_gen_settings.dat",
        ),
        ("weather_data", "data/minecraft/weather.dat"),
        ("world_clocks", "data/minecraft/world_clocks.dat"),
        (
            "wandering_trader_migration_data",
            "data/minecraft/wandering_trader.dat",
        ),
        ("CustomBossEvents", "data/minecraft/custom_boss_events.dat"),
        ("scheduled_events", "data/minecraft/scheduled_events.dat"),
        ("dragon_fight", end),
        ("world_border", overworld),
        ("world_border", nether),
    ] {
        diff(
            key,
            key,
            None,
            vanilla.get(key).unwrap(),
            &read(path),
            &mut report,
            &mut BTreeSet::new(),
        );
    }
    let report: Vec<&str> = report
        .lines()
        // a clock that runs is the default
        .filter(|l| !l.contains(".paused"))
        // vanilla keeps the exit portal a compound here; its codec reads the int array
        .filter(|l| !l.contains("exit_portal_location"))
        .collect();
    assert!(
        report.is_empty(),
        "differences to vanilla:\n{}",
        report.join("\n")
    );
}

#[test]
fn data_before_1_18_is_refused_without_a_write() {
    let dir = tempfile::tempdir().unwrap();
    let mut data = NbtCompound::new();
    data.put_int("DataVersion", 2730);
    data.put_int("version", 19133);
    let mut level = NbtCompound::new();
    level.put_compound("Data", data);
    let path = dir.path().join("level.dat");
    let file = std::fs::File::create(&path).unwrap();
    pumpkin_nbt::nbt_compress::write_gzip_compound_tag(level, file).unwrap();
    let before = std::fs::read(&path).unwrap();

    upgrade_world_folder(dir.path()).unwrap();
    let error = crate::world_info::WorldInfoReader::read_world_info(
        &crate::world_info::anvil::AnvilLevelInfo,
        dir.path(),
    )
    .unwrap_err()
    .to_string();
    assert!(error.contains("vanilla"), "{error}");
    assert_eq!(std::fs::read(&path).unwrap(), before);
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
}

/// A palette entry that lacks properties added later keeps its block.
#[test]
fn old_palette_entries_without_newer_properties_resolve() {
    use crate::generation::structure::template::{BlockStateResolver, PaletteEntry};
    let NbtTag::Compound(mut state) = Snbt::parse(
        "{Name:\"minecraft:oak_leaves\",Properties:{distance:\"3\",persistent:\"false\"}}",
    ) else {
        panic!("not a compound");
    };
    block::fix_state(&mut state, MINIMUM_DATA_VERSION);
    let entry = PaletteEntry::from_nbt_compound(&state).unwrap();
    let resolved = BlockStateResolver::resolve_simple(&entry).unwrap();
    assert_eq!(
        pumpkin_data::Block::from_state_id(resolved.id),
        &pumpkin_data::Block::OAK_LEAVES
    );
}

#[test]
fn templates_match_vanilla() {
    // an empty sign line is `{text:""}` or `""`, the same component
    run(include_str!("fixtures/templates.txt"), &[".back_text"]);
}

#[test]
fn trial_chamber_configs_match_vanilla() {
    run(include_str!("fixtures/trial_chambers.txt"), &[]);
}

/// A world folder saved before the current layout, with one player file.
#[cfg(unix)]
fn old_world() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let world = dir.path().join("world");
    std::fs::create_dir_all(world.join("playerdata")).unwrap();
    let mut data = NbtCompound::new();
    data.put_int("DataVersion", 3955);
    data.put_int("version", 19133);
    let mut level = NbtCompound::new();
    level.put_compound("Data", data);
    let file = std::fs::File::create(world.join("level.dat")).unwrap();
    pumpkin_nbt::nbt_compress::write_gzip_compound_tag(level, file).unwrap();
    std::fs::write(world.join("playerdata/player.dat"), b"player").unwrap();
    std::fs::create_dir(dir.path().join("outside")).unwrap();
    dir
}

#[cfg(unix)]
fn outside_files(dir: &tempfile::TempDir) -> Vec<std::ffi::OsString> {
    std::fs::read_dir(dir.path().join("outside"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect()
}

#[cfg(unix)]
#[test]
fn upgrade_of_a_world_with_a_linked_folder_writes_nothing_outside_it() {
    let dir = old_world();
    let world = dir.path().join("world");
    std::fs::create_dir(world.join("players")).unwrap();
    std::os::unix::fs::symlink("../../outside", world.join("players/data")).unwrap();

    assert!(upgrade_world_folder(&world).is_err());
    assert!(outside_files(&dir).is_empty(), "{:?}", outside_files(&dir));
}

#[cfg(unix)]
#[test]
fn upgrade_of_a_world_with_a_linked_backup_name_writes_nothing_outside_it() {
    let dir = old_world();
    let world = dir.path().join("world");
    std::os::unix::fs::symlink("../outside/made", world.join("level.dat_pre_upgrade")).unwrap();

    assert!(upgrade_world_folder(&world).is_err());
    assert!(outside_files(&dir).is_empty(), "{:?}", outside_files(&dir));
}

#[cfg(unix)]
#[test]
fn upgrade_of_a_world_with_a_linked_player_file_copies_nothing_from_outside_it() {
    let dir = old_world();
    let world = dir.path().join("world");
    std::fs::write(dir.path().join("outside/host"), b"host file").unwrap();
    std::os::unix::fs::symlink("../../outside/host", world.join("playerdata/linked.dat")).unwrap();

    assert!(upgrade_world_folder(&world).is_err());
    assert!(!world.join("players/data/linked.dat").exists());
}

#[cfg(unix)]
#[test]
fn upgrade_of_a_world_reached_through_a_link_works() {
    let dir = old_world();
    std::os::unix::fs::symlink("world", dir.path().join("link")).unwrap();
    upgrade_world_folder(&dir.path().join("link")).unwrap();
    assert_eq!(
        std::fs::read(dir.path().join("world/players/data/player.dat")).unwrap(),
        b"player"
    );
}
