//! The one-time upgrade of a world folder saved by an older version: vanilla's file fixes (4772, 4773) and the parts
//! of `level.dat` that became saved data files. It runs before the world is opened. Nothing is deleted: chunk
//! folders are renamed the way vanilla does, everything else is copied, and files that already exist are kept.

use std::fs::{self, File};
use std::io;
use std::path::Path;

use pumpkin_nbt::{
    compound::NbtCompound,
    nbt_compress::{read_gzip_compound_tag, write_gzip_compound_tag},
    tag::NbtTag,
};
use tracing::{info, warn};

use super::nbt::{compound, compound_mut, take, take_compound, take_list, take_number};
use super::{CURRENT_DATA_VERSION, MINIMUM_DATA_VERSION, gamerules, saved};

/// `FileFixerUpper`: from this version on the folder has the current layout.
const LAYOUT_VERSION: i32 = 4772;

const DIMENSIONS: [(&str, &str); 3] = [
    ("", "overworld"),
    ("DIM-1", "the_nether"),
    ("DIM1", "the_end"),
];

/// Upgrades the folder of a world whose `level.dat` predates the current layout. A missing or unreadable
/// `level.dat`, or an unsupported version, is left to the world loader, which refuses it.
pub fn upgrade_world_folder(root: &Path) -> io::Result<()> {
    let level_dat = root.join("level.dat");
    let Some(mut level) = read(&level_dat) else {
        return Ok(());
    };
    let Some(data) = take_compound(&mut level, "Data") else {
        return Ok(());
    };
    let Some(version) = data.get_int("DataVersion") else {
        return Ok(());
    };
    if !(MINIMUM_DATA_VERSION..LAYOUT_VERSION).contains(&version) {
        return Ok(());
    }
    info!(
        "Upgrading the folder of a world saved with DataVersion {version} (nothing is deleted; level.dat is kept as level.dat_pre_upgrade)"
    );
    // Everything below copies, renames and rewrites files by the names the world gives them. A link among them
    // would take that outside the world, so a world with links is not upgraded.
    crate::symlinks::refuse_links(
        root,
        &crate::symlinks::AllowedLinks::current(),
        Path::new(crate::symlinks::ALLOWED_SYMLINKS_FILE),
    )?;
    let backup = root.join("level.dat_pre_upgrade");
    if !backup.exists() {
        crate::symlinks::copy_file(root, &level_dat, &backup)?;
    }
    remove_feature_flags(&level_dat, &data)?;
    player_files(root, &data)?;
    saved_files(root, version)?;
    level_files(root, data, version)?;
    dimension_folders(root)?;
    structure_templates(root, version)?;
    // `ResourcePackLocationFileFix`
    let pack = root.join("resources.zip");
    let target = root.join("resourcepacks/resources.zip");
    if pack.is_file() && !target.exists() {
        crate::symlinks::check_inside(root, &target)?;
        fs::create_dir_all(root.join("resourcepacks"))?;
        crate::symlinks::copy_file(root, &pack, &target)?;
    }
    Ok(())
}

/// `FeatureFlagRemoveFix`: experiments that are part of the game now leave `enabled_features`. Vanilla will not run
/// this fix any more once this server has stamped the current version.
fn remove_feature_flags(level_dat: &Path, data: &NbtCompound) -> io::Result<()> {
    const REMOVED: [&str; 5] = [
        "update_1_20",
        "update_1_21",
        "bundle",
        "winter_drop",
        "locator_bar",
    ];
    let removed = |tag: &NbtTag| {
        tag.extract_string()
            .is_some_and(|s| REMOVED.contains(&s.strip_prefix("minecraft:").unwrap_or(s)))
    };
    if !data
        .get_list("enabled_features")
        .is_some_and(|l| l.iter().any(removed))
    {
        return Ok(());
    }
    let Some(mut level) = read(level_dat) else {
        return Ok(());
    };
    if let Some(data) = compound_mut(&mut level, "Data")
        && let Some(features) = take_list(data, "enabled_features")
    {
        data.put_list(
            "enabled_features",
            features.into_iter().filter(|t| !removed(t)).collect(),
        );
    }
    write(level_dat, level)
}

/// Templates a structure block saved in the world (`generated/<namespace>/structure/*.nbt`): they carry their own
/// `DataVersion`, and the loader reads names and tags as they are. The original stays as `<name>.nbt.pre_upgrade`.
fn structure_templates(root: &Path, level_version: i32) -> io::Result<()> {
    let Ok(namespaces) = fs::read_dir(root.join("generated")) else {
        return Ok(());
    };
    for namespace in namespaces.flatten() {
        let mut folders = vec![namespace.path().join("structure")];
        while let Some(folder) = folders.pop() {
            let Ok(entries) = fs::read_dir(folder) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                // the kind of the entry itself: a link is neither walked into nor rewritten
                let Ok(kind) = entry.file_type() else {
                    continue;
                };
                if kind.is_symlink() {
                    continue;
                }
                if kind.is_dir() {
                    folders.push(path);
                } else if path.extension().is_some_and(|e| e == "nbt") {
                    upgrade_template(&path, level_version)?;
                }
            }
        }
    }
    Ok(())
}

fn upgrade_template(path: &Path, level_version: i32) -> io::Result<()> {
    let Some(mut template) = read(path) else {
        return Ok(());
    };
    let version = template.get_int("DataVersion").unwrap_or(level_version);
    if version >= CURRENT_DATA_VERSION {
        return Ok(());
    }
    super::upgrade_template(&mut template, version);
    template.put_int("DataVersion", CURRENT_DATA_VERSION);
    let mut backup = path.as_os_str().to_owned();
    backup.push(".pre_upgrade");
    crate::symlinks::check_not_a_link(Path::new(&backup))?;
    fs::copy(path, backup)?;
    write(path, template)
}

fn read(path: &Path) -> Option<NbtCompound> {
    crate::symlinks::check_not_a_link(path).ok()?;
    let file = File::open(path).ok()?;
    match read_gzip_compound_tag(file) {
        Ok(root) => Some(root),
        Err(e) => {
            warn!("Failed to read {}: {e}", path.display());
            None
        }
    }
}

fn write(path: &Path, root: NbtCompound) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    crate::symlinks::check_not_a_link(path)?;
    let file = File::create(path)?;
    write_gzip_compound_tag(root, file).map_err(|e| io::Error::other(e.to_string()))
}

/// Writes `{DataVersion, data}` unless the file is there already.
fn write_saved(path: &Path, data: NbtCompound) -> io::Result<()> {
    if path.exists() {
        return Ok(());
    }
    let mut root = NbtCompound::new();
    root.put_int("DataVersion", CURRENT_DATA_VERSION);
    root.put_compound("data", data);
    write(path, root)
}

/// Region, entity and POI folders move to `dimensions/minecraft/<name>` (`DimensionStorageFileFix`).
fn dimension_folders(root: &Path) -> io::Result<()> {
    for (old, name) in DIMENSIONS {
        for folder in ["region", "entities", "poi"] {
            let from = root.join(old).join(folder);
            let to = root.join("dimensions/minecraft").join(name).join(folder);
            if from.is_dir() && !to.exists() {
                crate::symlinks::check_not_a_link(&from)?;
                crate::symlinks::check_inside(root, &to)?;
                if let Some(parent) = to.parent() {
                    fs::create_dir_all(parent)?;
                }
                fs::rename(from, to)?;
            }
        }
    }
    // `GeneratedStructuresRenameFileFix`: saved structure templates
    if let Ok(namespaces) = fs::read_dir(root.join("generated")) {
        for namespace in namespaces.flatten() {
            let from = namespace.path().join("structures");
            let to = namespace.path().join("structure");
            if from.is_dir() && !to.exists() {
                fs::rename(from, to)?;
            }
        }
    }
    Ok(())
}

fn copy_tree(from: &Path, to: &Path) -> io::Result<()> {
    if !from.is_dir() {
        return Ok(());
    }
    crate::symlinks::check_not_a_link(from)?;
    crate::symlinks::check_not_a_link(to)?;
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        let kind = entry.file_type()?;
        if kind.is_symlink() {
            continue;
        }
        if kind.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else if !target.exists() {
            crate::symlinks::check_not_a_link(&target)?;
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

/// `PlayerStorageFileFix`; the files themselves are upgraded when the player joins. A singleplayer world keeps its
/// player in `level.dat`.
fn player_files(root: &Path, data: &NbtCompound) -> io::Result<()> {
    for (old, new) in [
        ("playerdata", "players/data"),
        ("advancements", "players/advancements"),
        ("stats", "players/stats"),
    ] {
        copy_tree(&root.join(old), &root.join(new))?;
    }
    if let Some(player) = data.get_compound("Player")
        && let Some(NbtTag::IntArray(id)) = player.get("UUID")
        && let [a, b, c, d] = id[..]
    {
        let uuid = uuid::Uuid::from_u128(
            (u128::from(a as u32) << 96)
                | (u128::from(b as u32) << 64)
                | (u128::from(c as u32) << 32)
                | u128::from(d as u32),
        );
        let path = root.join("players/data").join(format!("{uuid}.dat"));
        if !path.exists() {
            let mut player = player.clone();
            if !player.has("DataVersion")
                && let Some(version) = data.get_int("DataVersion")
            {
                player.put_int("DataVersion", version);
            }
            write(&path, player)?;
        }
    }
    Ok(())
}

/// One old saved data file: read, upgrade, write at the new place with the current version.
fn convert(
    from: &Path,
    to: &Path,
    version: i32,
    fix: impl FnOnce(&mut NbtCompound, i32),
) -> io::Result<()> {
    if to.exists() {
        return Ok(());
    }
    let Some(mut root) = read(from) else {
        return Ok(());
    };
    let version = root.get_int("DataVersion").unwrap_or(version);
    let mut data = take_compound(&mut root, "data").unwrap_or_default();
    fix(&mut data, version);
    write_saved(to, data)
}

/// `DimensionStorageFileFix` for `data/`.
fn saved_files(root: &Path, version: i32) -> io::Result<()> {
    let old = root.join("data");
    let new = old.join("minecraft");
    let per_dimension = |name: &str| {
        root.join("dimensions/minecraft")
            .join(name)
            .join("data/minecraft")
    };
    let overworld = per_dimension("overworld");

    convert(
        &old.join("scoreboard.dat"),
        &new.join("scoreboard.dat"),
        version,
        saved::scoreboard,
    )?;
    convert(
        &old.join("random_sequences.dat"),
        &new.join("random_sequences.dat"),
        version,
        saved::random_sequences,
    )?;
    convert(
        &old.join("stopwatches.dat"),
        &new.join("stopwatches.dat"),
        version,
        |_, _| {},
    )?;
    convert(
        &old.join("idcounts.dat"),
        &new.join("maps/last_id.dat"),
        version,
        |_, _| {},
    )?;
    convert(
        &old.join("chunks.dat"),
        &overworld.join("chunk_tickets.dat"),
        version,
        saved::tickets,
    )?;
    convert(
        &old.join("raids.dat"),
        &overworld.join("raids.dat"),
        version,
        saved::raids,
    )?;
    for (folder, name) in [("DIM-1", "the_nether"), ("DIM1", "the_end")] {
        let dim = root.join(folder).join("data");
        let target = per_dimension(name);
        convert(
            &dim.join("chunks.dat"),
            &target.join("chunk_tickets.dat"),
            version,
            saved::tickets,
        )?;
        for file in ["raids.dat", "raids_end.dat"] {
            convert(
                &dim.join(file),
                &target.join("raids.dat"),
                version,
                saved::raids,
            )?;
        }
    }
    let Ok(entries) = fs::read_dir(&old) else {
        return Ok(());
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(stem) = name.strip_suffix(".dat") else {
            continue;
        };
        if let Some(id) = stem.strip_prefix("map_")
            && id.parse::<i32>().is_ok()
        {
            convert(
                &entry.path(),
                &new.join("maps").join(format!("{id}.dat")),
                version,
                saved::map,
            )?;
        } else if let Some(namespace) = stem.strip_prefix("command_storage_") {
            convert(
                &entry.path(),
                &old.join(namespace).join("command_storage.dat"),
                version,
                |_, _| {},
            )?;
        }
    }
    Ok(())
}

/// `LevelDatToSavedDataFileFix`.
fn level_files(root: &Path, mut data: NbtCompound, version: i32) -> io::Result<()> {
    let minecraft = root.join("data/minecraft");
    let dimension = |name: &str| {
        root.join("dimensions/minecraft")
            .join(name)
            .join("data/minecraft")
    };

    if let Some(rules) = data.get_compound("GameRules") {
        write_saved(&minecraft.join("game_rules.dat"), gamerules::upgrade(rules))?;
    }
    if let Some(mut settings) = take_compound(&mut data, "WorldGenSettings") {
        if let Some(features) = take(&mut settings, "generate_features") {
            settings.put("generate_structures", features);
        }
        write_saved(&minecraft.join("world_gen_settings.dat"), settings)?;
    }

    let number = |data: &NbtCompound, key: &str| data.get(key).and_then(NbtTag::as_numeric_double);
    let mut weather = NbtCompound::new();
    for (from, to) in [
        ("clearWeatherTime", "clear_weather_time"),
        ("rainTime", "rain_time"),
        ("thunderTime", "thunder_time"),
    ] {
        weather.put_int(to, number(&data, from).map_or(0, |v| v as i32));
    }
    for key in ["raining", "thundering"] {
        weather.put_bool(key, number(&data, key).is_some_and(|v| v != 0.0));
    }
    write_saved(&minecraft.join("weather.dat"), weather)?;

    if let Some(time) = number(&data, "DayTime") {
        let clock = compound([("total_ticks", NbtTag::Long(time as i64))]);
        let clocks = compound([("minecraft:overworld", NbtTag::Compound(clock))]);
        write_saved(&minecraft.join("world_clocks.dat"), clocks)?;
    }

    let mut trader = NbtCompound::new();
    if let Some(delay) = number(&data, "WanderingTraderSpawnDelay") {
        trader.put_int("spawn_delay", delay as i32);
    }
    if let Some(chance) = number(&data, "WanderingTraderSpawnChance") {
        trader.put_int("spawn_chance", chance as i32);
    }
    if !trader.is_empty() {
        write_saved(&minecraft.join("wandering_trader.dat"), trader)?;
    }

    if let Some(mut bars) = take_compound(&mut data, "CustomBossEvents") {
        saved::boss_events(&mut bars, version);
        write_saved(&minecraft.join("custom_boss_events.dat"), bars)?;
    }
    if let Some(events) = take_list(&mut data, "ScheduledEvents")
        && !events.is_empty()
    {
        write_saved(
            &minecraft.join("scheduled_events.dat"),
            saved::scheduled_events(events),
        )?;
    }
    // before 1.19.3 the fight lived in `DimensionData.1`
    let fight = take_compound(&mut data, "DragonFight").or_else(|| {
        compound_mut(&mut data, "DimensionData")
            .and_then(|d| compound_mut(d, "1"))
            .and_then(|end| take_compound(end, "DragonFight"))
    });
    if let Some(fight) = fight {
        write_saved(
            &dimension("the_end").join("ender_dragon_fight.dat"),
            saved::dragon_fight(fight),
        )?;
    }

    if let Some(size) = take_number(&mut data, "BorderSize") {
        let mut border = NbtCompound::new();
        let mut get = |key: &str, default: f64| take_number(&mut data, key).unwrap_or(default);
        border.put_double("center_x", get("BorderCenterX", 0.0));
        border.put_double("center_z", get("BorderCenterZ", 0.0));
        border.put_double("damage_per_block", get("BorderDamagePerBlock", 0.2));
        border.put_double("safe_zone", get("BorderSafeZone", 5.0));
        border.put_int("warning_blocks", get("BorderWarningBlocks", 5.0) as i32);
        // `WorldBorderWarningTimeFix`: seconds stay seconds
        border.put_int("warning_time", get("BorderWarningTime", 15.0) as i32);
        border.put_double("size", size);
        border.put_long("lerp_time", get("BorderSizeLerpTime", 0.0) as i64);
        border.put_double("lerp_target", get("BorderSizeLerpTarget", size));
        for (_, name) in DIMENSIONS {
            write_saved(&dimension(name).join("world_border.dat"), border.clone())?;
        }
    }
    Ok(())
}
