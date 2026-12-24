//! Server-wide saved data files that vanilla keeps next to `level.dat`: the scoreboard
//! (`data/minecraft/scoreboard.dat`), custom boss bars (`data/minecraft/custom_boss_events.dat`),
//! command storage (`data/<namespace>/command_storage.dat`), filled maps (`data/minecraft/maps/<id>.dat`, `last_id.dat`) and each dimension's world border
//! (`dimensions/<ns>/<path>/data/minecraft/world_border.dat`).

use std::hash::{Hash, Hasher};
use std::path::Path;

use pumpkin_nbt::{compound::NbtCompound, tag::NbtTag};
use pumpkin_util::text::TextComponent;
use pumpkin_util::version::JavaMinecraftVersion;
use tracing::error;

use super::Server;
use crate::world::World;
use crate::world::bossbar::{Bossbar, BossbarColor, BossbarDivisions, BossbarFlags};
use crate::world::custom_bossbar::CustomBossbar;
use crate::world::map::{MapBannerMarker, MapData, MapFrameMarker, MapManager};
use crate::world::scoreboard::Scoreboard;

const SCOREBOARD_FILE: &str = "scoreboard.dat";
const BOSS_EVENTS_FILE: &str = "custom_boss_events.dat";
const COMMAND_STORAGE_FILE: &str = "command_storage.dat";
const WORLD_BORDER_FILE: &str = "world_border.dat";
const RAIDS_FILE: &str = "raids.dat";
const DRAGON_FIGHT_FILE: &str = "ender_dragon_fight.dat";
const MAPS_DIR: &str = "maps";
const MAP_LAST_ID_FILE: &str = "last_id.dat";
const DEFAULT_NAMESPACE: &str = "minecraft";

/// A level key: the built-in levels and the registered data-pack dimensions (`minecraft:overworld_caves` is a
/// dimension type, not a level).
fn dimension_by_name(name: &str) -> Option<pumpkin_data::dimension::Dimension> {
    use pumpkin_data::dimension::Dimension;
    if name == Dimension::OVERWORLD_CAVES.minecraft_name {
        return None;
    }
    Dimension::from_name(name).cloned()
}

/// The `data` compound of a `SavedData` file (`{DataVersion, data: {...}}`).
fn read_saved_data(path: &Path) -> Option<NbtCompound> {
    let file = std::fs::File::open(path).ok()?;
    match pumpkin_nbt::nbt_compress::read_gzip_compound_tag(file) {
        Ok(mut root) => {
            if let Some(NbtTag::Compound(data)) = root.child_tags.remove("data") {
                Some(data)
            } else {
                error!("Malformed {}", path.display());
                None
            }
        }
        Err(err) => {
            error!("Failed to read {}: {err}", path.display());
            None
        }
    }
}

fn write_saved_data(path: &Path, data_version: i32, data: NbtCompound) -> bool {
    let result = (|| {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut root = NbtCompound::new();
        root.put_int("DataVersion", data_version);
        root.put_compound("data", data);
        let temporary = path.with_extension("dat_new");
        let file = std::fs::File::create(&temporary)?;
        let synced = file.try_clone()?;
        pumpkin_nbt::nbt_compress::write_gzip_compound_tag(root, std::io::BufWriter::new(file))
            .map_err(|e| std::io::Error::other(e.to_string()))?;
        // on disk before it replaces the old file
        synced.sync_all()?;
        std::fs::rename(&temporary, path)
    })();
    if let Err(err) = &result {
        error!("Failed to save {}: {err}", path.display());
    }
    result.is_ok()
}

fn minecraft_data(world_path: &Path) -> std::path::PathBuf {
    world_path.join("data").join(DEFAULT_NAMESPACE)
}

/// Vanilla `MapItemSavedData` (`maps/<id>.dat`).
fn read_map(path: &Path) -> Option<MapData> {
    let data = read_saved_data(path)?;
    let dimension = data.get_string("dimension").and_then(dimension_by_name)?;
    let (x, z) = (data.get_int("xCenter")?, data.get_int("zCenter")?);
    let mut map = MapData::new(dimension, x, z, data.get_byte("scale").unwrap_or(0));
    map.locked = data.get_bool("locked").unwrap_or(false);
    if let Some(colors) = data.get_byte_array("colors")
        && colors.len() == map.colors.len()
    {
        for (dst, src) in map.colors.iter_mut().zip(colors) {
            *dst = *src as u8;
        }
    }
    for tag in data.get_list("banners").unwrap_or_default() {
        let NbtTag::Compound(banner) = tag else {
            continue;
        };
        let Some(&[bx, by, bz]) = banner.get_int_array("pos") else {
            continue;
        };
        // `DyeColor.CODEC`, default white
        let color = banner
            .get_string("color")
            .and_then(|name| {
                pumpkin_data::dye_color::DyeColor::ALL
                    .iter()
                    .find(|c| c.name() == name)
            })
            .map_or(0, pumpkin_data::dye_color::DyeColor::id);
        // a component: a plain string or a compound with `text`
        let name = banner
            .get_string("name")
            .or_else(|| {
                banner
                    .get_compound("name")
                    .and_then(|c| c.get_string("text"))
            })
            .map(ToString::to_string);
        map.restore_banner_marker(MapBannerMarker {
            pos: pumpkin_util::math::position::BlockPos::new(bx, by, bz),
            color,
            name,
        });
    }
    for tag in data.get_list("frames").unwrap_or_default() {
        let NbtTag::Compound(frame) = tag else {
            continue;
        };
        let (Some(&[fx, fy, fz]), Some(rotation), Some(entity_id)) = (
            frame.get_int_array("pos"),
            frame.get_int("rotation"),
            frame.get_int("entity_id"),
        ) else {
            continue;
        };
        map.restore_frame_marker(MapFrameMarker {
            pos: pumpkin_util::math::position::BlockPos::new(fx, fy, fz),
            rotation,
            entity_id,
        });
    }
    map.saved = Some(map_hash(&map));
    Some(map)
}

/// A hash of what is saved of a map, to tell whether its file is current.
fn map_hash(map: &MapData) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    map.colors.hash(&mut hasher);
    map.dimension.minecraft_name.hash(&mut hasher);
    (map.center_x, map.center_z, map.scale, map.locked).hash(&mut hasher);
    for marker in &map.banner_markers {
        let p = marker.pos.0;
        (p.x, p.y, p.z, marker.color, &marker.name).hash(&mut hasher);
    }
    let mut frames: Vec<_> = map
        .frame_markers
        .values()
        .map(|marker| {
            let p = marker.pos.0;
            (p.x, p.y, p.z, marker.rotation, marker.entity_id)
        })
        .collect();
    frames.sort_unstable();
    for frame in frames {
        frame.hash(&mut hasher);
    }
    hasher.finish()
}

fn map_to_nbt(map: &MapData) -> NbtCompound {
    let mut data = NbtCompound::new();
    data.put(
        "colors",
        NbtTag::ByteArray(map.colors.iter().map(|c| *c as i8).collect()),
    );
    data.put_string("dimension", map.dimension.minecraft_name.to_string());
    data.put_int("xCenter", map.center_x);
    data.put_int("zCenter", map.center_z);
    if map.scale != 0 {
        data.put_byte("scale", map.scale);
    }
    if map.locked {
        data.put_bool("locked", true);
    }
    if !map.banner_markers.is_empty() {
        let banners = map
            .banner_markers
            .iter()
            .map(|marker| {
                let mut banner = NbtCompound::new();
                let p = marker.pos.0;
                banner.put("pos", NbtTag::IntArray(vec![p.x, p.y, p.z]));
                if let Some(color) = pumpkin_data::dye_color::DyeColor::ALL
                    .iter()
                    .find(|c| c.id() == marker.color)
                    && marker.color != 0
                {
                    banner.put_string("color", color.name().to_string());
                }
                if let Some(name) = &marker.name {
                    banner.put_string("name", name.clone());
                }
                NbtTag::Compound(banner)
            })
            .collect();
        data.put_list("banners", banners);
    }
    if !map.frame_markers.is_empty() {
        let frames = map
            .frame_markers
            .values()
            .map(|marker| {
                let mut frame = NbtCompound::new();
                let p = marker.pos.0;
                frame.put("pos", NbtTag::IntArray(vec![p.x, p.y, p.z]));
                frame.put_int("rotation", marker.rotation);
                frame.put_int("entity_id", marker.entity_id);
                NbtTag::Compound(frame)
            })
            .collect();
        data.put_list("frames", frames);
    }
    data
}

/// Writes the maps that differ from their file, then unloads those nobody asked for.
fn save_changed_maps(maps: &MapManager, folder: &Path, data_version: i32) {
    // The shards of the map are not held while writing
    let loaded: Vec<_> = maps
        .maps
        .iter()
        .map(|entry| (*entry.key(), entry.value().clone()))
        .collect();
    for (id, map) in loaded {
        let (data, hash) = {
            let map = map
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let hash = map_hash(&map);
            if map.saved == Some(hash) {
                continue;
            }
            (map_to_nbt(&map), hash)
        };
        if write_saved_data(&folder.join(format!("{id}.dat")), data_version, data) {
            map.lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .saved = Some(hash);
        }
    }
    maps.unload_unused(|map| map.saved == Some(map_hash(map)));
}

const BOSSBAR_COLORS: [(&str, BossbarColor); 7] = [
    ("pink", BossbarColor::Pink),
    ("blue", BossbarColor::Blue),
    ("red", BossbarColor::Red),
    ("green", BossbarColor::Green),
    ("yellow", BossbarColor::Yellow),
    ("purple", BossbarColor::Purple),
    ("white", BossbarColor::White),
];

const BOSSBAR_OVERLAYS: [(&str, BossbarDivisions); 5] = [
    ("progress", BossbarDivisions::NoDivision),
    ("notched_6", BossbarDivisions::Notches6),
    ("notched_10", BossbarDivisions::Notches10),
    ("notched_12", BossbarDivisions::Notches12),
    ("notched_20", BossbarDivisions::Notches20),
];

const BOSSBAR_FLAG_KEYS: [(&str, BossbarFlags); 3] = [
    ("DarkenScreen", BossbarFlags::DARKEN_SKY),
    ("PlayBossMusic", BossbarFlags::DRAGON_BAR),
    ("CreateWorldFog", BossbarFlags::CREATE_FOG),
];

/// `CustomBossEvent.Packed`.
fn bossbar_to_nbt(bar: &CustomBossbar) -> NbtCompound {
    let mut c = NbtCompound::new();
    c.put(
        "Name",
        bar.bossbar_data
            .title
            .to_nbt_tag_for_version(&JavaMinecraftVersion::V_26_4),
    );
    c.put_bool("Visible", bar.visible);
    c.put_int("Value", bar.value);
    c.put_int("Max", bar.max);
    if let Some((name, _)) = BOSSBAR_COLORS
        .iter()
        .find(|(_, color)| *color == bar.bossbar_data.color)
    {
        c.put_string("Color", (*name).to_string());
    }
    if let Some((name, _)) = BOSSBAR_OVERLAYS
        .iter()
        .find(|(_, overlay)| *overlay == bar.bossbar_data.division)
    {
        c.put_string("Overlay", (*name).to_string());
    }
    for (key, flag) in BOSSBAR_FLAG_KEYS {
        c.put_bool(key, bar.bossbar_data.flags.contains(flag));
    }
    c.put_list(
        "Players",
        bar.players.iter().map(|uuid| NbtTag::uuid(*uuid)).collect(),
    );
    c
}

fn bossbar_from_nbt(id: &str, c: &NbtCompound) -> CustomBossbar {
    let title = c.get("Name").map_or_else(
        || TextComponent::text(id.to_string()),
        TextComponent::from_nbt,
    );
    let mut data = Bossbar::new(title);
    let lookup = |key: &str| c.get_string(key);
    if let Some(color) =
        lookup("Color").and_then(|name| BOSSBAR_COLORS.iter().find(|(n, _)| *n == name))
    {
        data.color = color.1;
    }
    if let Some(overlay) =
        lookup("Overlay").and_then(|name| BOSSBAR_OVERLAYS.iter().find(|(n, _)| *n == name))
    {
        data.division = overlay.1;
    }
    for (key, flag) in BOSSBAR_FLAG_KEYS {
        if c.get_bool(key).unwrap_or(false) {
            data.flags |= flag;
        }
    }
    let mut bar = CustomBossbar::new(id.to_string(), data);
    bar.visible = c.get_bool("Visible").unwrap_or(false);
    bar.value = c.get_int("Value").unwrap_or(0);
    bar.max = c.get_int("Max").unwrap_or(100);
    bar.bossbar_data.health = if bar.max > 0 {
        bar.value as f32 / bar.max as f32
    } else {
        0.0
    };
    bar.players = c
        .get_list("Players")
        .unwrap_or_default()
        .iter()
        .filter_map(NbtTag::extract_uuid)
        .collect();
    bar
}

/// `WorldBorder.Settings`.
fn border_to_nbt(world: &World) -> NbtCompound {
    let now = world.get_world_age();
    let border = world
        .worldborder
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut c = NbtCompound::new();
    c.put_double("center_x", border.center_x);
    c.put_double("center_z", border.center_z);
    c.put_double("size", border.size);
    c.put_long("lerp_time", border.lerp_remaining(now));
    c.put_double("lerp_target", border.new_diameter);
    c.put_double("safe_zone", f64::from(border.buffer));
    c.put_double("damage_per_block", f64::from(border.damage_per_block));
    c.put_int("warning_blocks", border.warning_blocks);
    c.put_int("warning_time", border.warning_time);
    c
}

fn border_from_nbt(world: &World, c: &NbtCompound) {
    let now = world.get_world_age();
    let mut border = world
        .worldborder
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let target = c
        .get_double("lerp_target")
        .or_else(|| c.get_double("size"))
        .unwrap_or(border.new_diameter);
    // a running lerp resumes from the saved size (`WorldBorder.applyInitialSettings`)
    let lerp_ticks = c.get_long("lerp_time").unwrap_or(0).max(0);
    let size = if lerp_ticks > 0 {
        c.get_double("size").unwrap_or(target)
    } else {
        target
    };
    border.center_x = c.get_double("center_x").unwrap_or(border.center_x);
    border.center_z = c.get_double("center_z").unwrap_or(border.center_z);
    border.old_diameter = size;
    border.new_diameter = target;
    border.size = size;
    border.speed = lerp_ticks;
    border.lerp_start = now;
    border.lerp_ticks = lerp_ticks;
    border.buffer = c
        .get_double("safe_zone")
        .map_or(border.buffer, |v| v as f32);
    border.damage_per_block = c
        .get_double("damage_per_block")
        .map_or(border.damage_per_block, |v| v as f32);
    border.warning_blocks = c.get_int("warning_blocks").unwrap_or(border.warning_blocks);
    border.warning_time = c.get_int("warning_time").unwrap_or(border.warning_time);
}

impl Server {
    /// Loads the saved data files of a world folder into the freshly loaded worlds.
    pub(crate) fn load_saved_data(&self, world_path: &Path) {
        let worlds = self.worlds.load();
        if let Some(overworld) = worlds.first()
            && let Some(data) = read_saved_data(&minecraft_data(world_path).join(SCOREBOARD_FILE))
        {
            *overworld
                .scoreboard
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = Scoreboard::from_nbt(&data);
        }
        if let Some(data) = read_saved_data(&minecraft_data(world_path).join(BOSS_EVENTS_FILE)) {
            let mut bars = self
                .bossbars
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            for (id, tag) in &data.child_tags {
                if let NbtTag::Compound(c) = tag {
                    bars.replace_bossbar(id.to_string(), bossbar_from_nbt(id, c));
                }
            }
        }
        if let Ok(namespaces) = std::fs::read_dir(world_path.join("data")) {
            let mut storage = self
                .command_storage
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            for entry in namespaces.flatten() {
                let namespace = entry.file_name().to_string_lossy().into_owned();
                let Some(mut data) = read_saved_data(&entry.path().join(COMMAND_STORAGE_FILE))
                else {
                    continue;
                };
                let Some(NbtTag::Compound(contents)) = data.child_tags.remove("contents") else {
                    continue;
                };
                for (path, tag) in contents.child_tags {
                    if let NbtTag::Compound(value) = tag {
                        storage.insert(format!("{namespace}:{path}"), value);
                    }
                }
            }
        }
        for world in worlds.iter() {
            load_world_saved_data(world);
        }
        self.load_maps(world_path);
    }

    /// Vanilla `MapIndex` (`last_id.dat`). The maps themselves are read when first asked for; their file names
    /// keep new ids clear of them.
    pub(super) fn load_maps(&self, world_path: &Path) {
        use std::sync::atomic::Ordering;
        let root = minecraft_data(world_path);
        self.map_manager.set_source(root.join(MAPS_DIR), read_map);
        // Called again once the data-pack dimensions exist, so that their maps can be read
        self.map_manager.forget_missing();
        if let Some(data) = read_saved_data(&root.join(MAPS_DIR).join(MAP_LAST_ID_FILE))
            && let Some(last) = data.get_int("map")
        {
            self.map_id
                .fetch_max(last.saturating_add(1), Ordering::SeqCst);
        }
        let Ok(entries) = std::fs::read_dir(root.join(MAPS_DIR)) else {
            return;
        };
        for entry in entries.flatten() {
            if let Some(id) = entry
                .path()
                .file_stem()
                .and_then(|s| s.to_str())
                .and_then(|s| s.parse::<i32>().ok())
            {
                self.map_id
                    .fetch_max(id.saturating_add(1), Ordering::SeqCst);
            }
        }
    }

    fn save_maps(&self, world_path: &Path, data_version: i32) {
        use std::sync::atomic::Ordering;
        let root = minecraft_data(world_path);
        let next = self.map_id.load(Ordering::SeqCst);
        if next > 0 {
            let mut data = NbtCompound::new();
            data.put_int("map", next - 1);
            write_saved_data(
                &root.join(MAPS_DIR).join(MAP_LAST_ID_FILE),
                data_version,
                data,
            );
        }
        save_changed_maps(&self.map_manager, &root.join(MAPS_DIR), data_version);
    }

    /// Writes the scoreboard, custom boss bars, command storage and world borders.
    pub(crate) fn save_saved_data(&self, world_path: &Path, data_version: i32) {
        let worlds = self.worlds.load();
        if let Some(overworld) = worlds.first() {
            let data = overworld
                .scoreboard
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .to_nbt();
            write_saved_data(
                &minecraft_data(world_path).join(SCOREBOARD_FILE),
                data_version,
                data,
            );
        }
        let mut bars = NbtCompound::new();
        for bar in &self
            .bossbars
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .custom_bossbars
        {
            bars.put_compound(bar.0, bossbar_to_nbt(bar.1));
        }
        write_saved_data(
            &minecraft_data(world_path).join(BOSS_EVENTS_FILE),
            data_version,
            bars,
        );

        let mut by_namespace: std::collections::BTreeMap<String, NbtCompound> =
            std::collections::BTreeMap::new();
        for (id, value) in self
            .command_storage
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
        {
            let (namespace, path) = id.split_once(':').unwrap_or((DEFAULT_NAMESPACE, id));
            by_namespace
                .entry(namespace.to_string())
                .or_default()
                .put_compound(path, value.clone());
        }
        for (namespace, contents) in by_namespace {
            let mut data = NbtCompound::new();
            data.put_compound("contents", contents);
            write_saved_data(
                &world_path
                    .join("data")
                    .join(namespace)
                    .join(COMMAND_STORAGE_FILE),
                data_version,
                data,
            );
        }

        for world in worlds.iter() {
            let path = world
                .level
                .level_folder
                .dim_folder
                .join("data")
                .join(DEFAULT_NAMESPACE)
                .join(WORLD_BORDER_FILE);
            write_saved_data(&path, data_version, border_to_nbt(world));
            let raids = world
                .raids
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .to_nbt();
            write_saved_data(&path.with_file_name(RAIDS_FILE), data_version, raids);
            if let Some(fight) = &world.dragon_fight {
                let data = fight
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .to_nbt();
                write_saved_data(&path.with_file_name(DRAGON_FIGHT_FILE), data_version, data);
            }
        }
        self.save_maps(world_path, data_version);
    }
}

/// The per-level saved data of `dimensions/<ns>/<path>/data/minecraft/` (world border, raids, dragon fight); also used
/// for data-pack dimensions, which are created after `load_saved_data`.
pub fn load_world_saved_data(world: &World) {
    let path = world
        .level
        .level_folder
        .dim_folder
        .join("data")
        .join(DEFAULT_NAMESPACE)
        .join(WORLD_BORDER_FILE);
    if let Some(data) = read_saved_data(&path) {
        border_from_nbt(world, &data);
    }
    if let Some(data) = read_saved_data(&path.with_file_name(RAIDS_FILE)) {
        *world
            .raids
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) =
            crate::world::raid::Raids::from_nbt(&data);
    }
    if let Some(fight) = &world.dragon_fight
        && let Some(data) = read_saved_data(&path.with_file_name(DRAGON_FIGHT_FILE))
    {
        fight
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .read_nbt(&data);
    }
}

#[cfg(test)]
mod map_storage_tests {
    use super::*;

    #[test]
    fn maps_are_written_when_changed_and_unloaded_when_unused() {
        let folder = tempfile::tempdir().unwrap();
        let maps = MapManager::new();
        maps.set_source(folder.path().to_path_buf(), read_map);
        let dimension = pumpkin_data::dimension::Dimension::OVERWORLD;
        drop(maps.create_map(0, dimension, 0, 0, 0));
        let file = folder.path().join("0.dat");

        save_changed_maps(&maps, folder.path(), 1);
        assert!(file.is_file());
        // Asked for since the last save: it stays. Unchanged: the file is left alone.
        std::fs::remove_file(&file).unwrap();
        save_changed_maps(&maps, folder.path(), 1);
        assert!(!file.exists());
        // Not asked for since: unloaded
        assert!(maps.maps.is_empty());

        drop(maps.create_map(1, pumpkin_data::dimension::Dimension::OVERWORLD, 64, 0, 2));
        maps.get_map(1).unwrap().lock().unwrap().set_color(3, 4, 9);
        save_changed_maps(&maps, folder.path(), 1);
        save_changed_maps(&maps, folder.path(), 1);
        assert!(maps.maps.is_empty());
        let loaded = maps.get_map(1).unwrap();
        assert_eq!(loaded.lock().unwrap().colors[4 * 128 + 3], 9);
        assert!(maps.get_map(5).is_none());
    }
}
