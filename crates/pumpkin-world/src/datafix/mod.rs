//! Load-time upgrade of data written by older versions.
//!
//! The parts of vanilla's `DataFixer` chain that change data this server reads, from [`MINIMUM_DATA_VERSION`] (1.18)
//! on. The list of fixes and their status is in
//! `docs/parity/DEVIATIONS.md` D171; the expected outputs in `fixtures/` come from vanilla itself
//! (`tools/parity/datafix_oracle.sh`).
//!
//! Current data is never touched: every entry point is called only for an older `DataVersion`, and every step is
//! gated on the version that introduced it. Data older than the minimum is refused before anything is written.

// each function follows one vanilla fixer chain, which is long and flat
#![allow(clippy::too_many_lines)]

mod attributes;
mod block;
mod effects;
mod entity;
mod gamerules;
mod item;
mod json;
mod legacy;
mod nbt;
mod saved;
mod structure;
mod tables;
mod text;
mod world;

pub use json::{upgrade_advancements_json, upgrade_stats_json};
pub use world::upgrade_world_folder;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use pumpkin_nbt::{compound::NbtCompound, tag::NbtTag};
use tracing::{error, warn};

/// The `DataVersion` this build writes.
pub const CURRENT_DATA_VERSION: i32 = pumpkin_data::game_version::WORLD_VERSION;

/// Oldest data that is upgraded: 1.18, the first version with the current chunk layout.
pub const MINIMUM_DATA_VERSION: i32 = 2860;

static OLD_DATA_WARNED: AtomicBool = AtomicBool::new(false);

static STOP_HANDLER: OnceLock<fn()> = OnceLock::new();
static ANY_REFUSED: AtomicBool = AtomicBool::new(false);
static REFUSED_CHUNKS: Mutex<Vec<(i32, i32)>> = Mutex::new(Vec::new());

/// The server's clean shutdown, called when a chunk is refused.
pub fn set_stop_handler(stop: fn()) {
    let _ = STOP_HANDLER.set(stop);
}

/// `true` for a chunk that was refused while loading: whatever stands in for it in memory must not be written.
#[must_use]
pub fn is_refused(x: i32, z: i32) -> bool {
    ANY_REFUSED.load(Ordering::Acquire)
        && REFUSED_CHUNKS
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .contains(&(x, z))
}

/// [`check_data_version`] for a chunk that is loaded while the server runs.
///
/// Data of an unsupported version must stay
/// untouched, but the rest of the session has to be saved: the chunk is marked as not writable, the server is asked to
/// stop cleanly and the load fails. Without a stop handler the process exits.
pub fn check_chunk_version(
    version: i32,
    x: i32,
    z: i32,
    what: &str,
) -> Result<VersionCheck, String> {
    if (MINIMUM_DATA_VERSION..=CURRENT_DATA_VERSION).contains(&version) {
        return Ok(check_data_version(version, what));
    }
    let reason = if version > CURRENT_DATA_VERSION {
        format!(
            "saved by a NEWER version of the game (this server supports up to {CURRENT_DATA_VERSION})"
        )
    } else {
        format!(
            "older than 1.18 (the oldest supported is {MINIMUM_DATA_VERSION}); upgrade the whole world with the vanilla server first (java -jar server.jar --forceUpgrade)"
        )
    };
    let message = format!("{what} at chunk {x} {z} has DataVersion {version}: {reason}");
    REFUSED_CHUNKS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .push((x, z));
    ANY_REFUSED.store(true, Ordering::Release);
    error!("Refusing to load {message}. That chunk is left as it is on disk; stopping the server.");
    let Some(stop) = STOP_HANDLER.get() else {
        exit();
    };
    stop();
    Err(message)
}

/// Logs one notice about old data (once per run).
pub fn warn_old_data(version: i32, what: &str) {
    if !OLD_DATA_WARNED.swap(true, Ordering::Relaxed) {
        warn!(
            "This world contains {what} saved by an older version (DataVersion {version}, this server is {CURRENT_DATA_VERSION}). It is upgraded while loading; keep a backup of the world."
        );
    }
}

/// What to do with data of a given `DataVersion`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VersionCheck {
    /// Same version: nothing to do.
    Current,
    /// Older: upgrade while loading.
    Older(i32),
}

/// Checks the `DataVersion` of a loaded root compound.
///
/// Data of a newer version, or older than the minimum, stops the
/// server: reading it as a default would regenerate or overwrite data that this version cannot interpret.
#[must_use]
pub fn check_version(root: &NbtCompound, what: &str) -> VersionCheck {
    check_data_version(root.get_int("DataVersion").unwrap_or(0), what)
}

/// [`check_version`] for a version that is already read.
#[must_use]
pub fn check_data_version(version: i32, what: &str) -> VersionCheck {
    if version > CURRENT_DATA_VERSION {
        refuse_newer(version, what);
    }
    if version < MINIMUM_DATA_VERSION {
        refuse_older(version, what);
    }
    if version < CURRENT_DATA_VERSION {
        VersionCheck::Older(version)
    } else {
        VersionCheck::Current
    }
}

fn exit() -> ! {
    // flush the log lines of the worker threads before the process goes away
    std::thread::sleep(std::time::Duration::from_millis(200));
    std::process::exit(1);
}

/// Logs the error and exits without touching any file.
pub fn refuse_newer(version: i32, what: &str) -> ! {
    error!(
        "Refusing to load {what}: it was saved by a NEWER version of the game (DataVersion {version}, this server supports up to {CURRENT_DATA_VERSION}). Nothing was written. Use the newer server, or restore a backup made by this version."
    );
    exit()
}

/// Logs the error and exits without touching any file.
pub fn refuse_older(version: i32, what: &str) -> ! {
    error!(
        "Refusing to load {what}: it was saved by a version older than 1.18 (DataVersion {version}, the oldest supported is {MINIMUM_DATA_VERSION}). Nothing was written. Upgrade the whole world with the vanilla server first (java -jar server.jar --forceUpgrade), then start this server again."
    );
    exit()
}

/// Upgrades one entity compound (and its passengers) saved with `version`.
pub fn upgrade_entity(entity: &mut NbtCompound, version: i32) {
    entity::fix(entity, version);
}

/// Upgrades one block entity saved with `version`.
pub fn upgrade_block_entity(block_entity: &mut NbtCompound, version: i32) {
    block::fix_block_entity(block_entity, version);
}

/// Upgrades one item stack saved with `version`.
pub fn upgrade_item(item: &mut NbtCompound, version: i32) {
    item::fix(item, version);
}

/// Upgrades a structure template saved with `version`: a data pack's or one a structure block saved.
///
/// Templates are the one thing that reaches the server from before [`MINIMUM_DATA_VERSION`] (old data packs).
pub fn upgrade_template(template: &mut NbtCompound, version: i32) {
    if version >= CURRENT_DATA_VERSION {
        return;
    }
    if version < MINIMUM_DATA_VERSION {
        legacy::template(template, version);
    }
    upgrade_template_data(template, version);
}

fn upgrade_template_data(template: &mut NbtCompound, version: i32) {
    nbt::for_each_compound(template, "palette", |state| {
        block::fix_state(state, version);
    });
    if let Some(palettes) = nbt::list_mut(template, "palettes") {
        for palette in palettes {
            if let NbtTag::List(palette) = palette {
                for state in palette {
                    if let NbtTag::Compound(state) = state {
                        block::fix_state(state, version);
                    }
                }
            }
        }
    }
    nbt::for_each_compound(template, "blocks", |placed| {
        if let Some(data) = nbt::compound_mut(placed, "nbt") {
            block::fix_block_entity(data, version);
        }
    });
    nbt::for_each_compound(template, "entities", |placed| {
        if let Some(data) = nbt::compound_mut(placed, "nbt") {
            entity::fix(data, version);
        }
    });
}

/// Upgrades a chunk root (`region/`) saved with `version`.
pub fn upgrade_chunk(chunk: &mut NbtCompound, version: i32) {
    // `RemapChunkStatusFix` (3450) and the namespace the status gained
    for key in ["Status", "status"] {
        if let Some(status) = chunk.get_string(key) {
            let mut status = nbt::namespaced(status);
            if version < 3450 {
                status = match status.as_str() {
                    "minecraft:liquid_carvers" => "minecraft:carvers".to_string(),
                    "minecraft:heightmaps" => "minecraft:spawn".to_string(),
                    _ => status,
                };
            }
            chunk.put_string(key, status);
        }
    }
    if version < 2970 {
        structure::fix(chunk);
    }
    blending_data(chunk, version);
    // `ClearLevelChunkHeightmapsFix` (5138): these are rebuilt from the blocks when the chunk loads
    if version < 5138
        && let Some(heightmaps) = nbt::compound_mut(chunk, "Heightmaps")
    {
        for key in ["WORLD_SURFACE", "OCEAN_FLOOR", "MOTION_BLOCKING"] {
            nbt::take(heightmaps, key);
        }
    }
    // `ChunkDeleteIgnoredLightDataFix` (3077), `ChunkDeleteLightFix` (3451, 4537): the chunk is lit again
    let relight = version < 4537;
    if relight {
        nbt::take(chunk, "isLightOn");
    }
    nbt::for_each_compound(chunk, "sections", |section| {
        if relight {
            nbt::take(section, "BlockLight");
            nbt::take(section, "SkyLight");
        }
        if let Some(states) = nbt::compound_mut(section, "block_states") {
            nbt::for_each_compound(states, "palette", |state| block::fix_state(state, version));
        }
    });
    for (key, fluid) in [("block_ticks", false), ("fluid_ticks", true)] {
        nbt::for_each_compound(chunk, key, |tick| {
            let Some(id) = tick.get_string("i") else {
                return;
            };
            let mut id = nbt::namespaced(id);
            if !fluid {
                tables::rename_id(tables::BLOCK_RENAMES, &mut id, version);
            } else if version < 5123 {
                // `FluidRenameFix`: flowing fluids are ticked as the fluid itself
                id = id.replace("minecraft:flowing_", "minecraft:");
            }
            tick.put_string("i", id);
        });
    }
    // `RemoveBlockEntityTagFix` (4885): beds are no block entities any more
    if version < 4885
        && let Some(list) = nbt::list_mut(chunk, "block_entities")
    {
        list.retain(|tag| {
            !matches!(tag, NbtTag::Compound(e)
                if e.get_string("id").map(nbt::namespaced).as_deref() == Some("minecraft:bed"))
        });
    }
    nbt::for_each_compound(chunk, "block_entities", |block_entity| {
        block::fix_block_entity(block_entity, version);
    });
    nbt::for_each_compound(chunk, "entities", |entity| entity::fix(entity, version));
}

/// `BlendingDataNoValueHeightFix` (5009) and `BlendingDataFix` (5122): generated overworld chunks of older versions
/// are marked so that new terrain blends into them.
fn blending_data(chunk: &mut NbtCompound, version: i32) {
    if version >= 5122 {
        return;
    }
    nbt::take(chunk, "blending_data");
    let status = chunk
        .get_string("Status")
        .or_else(|| chunk.get_string("status"))
        .map(nbt::namespaced)
        .unwrap_or_default();
    // a chunk being upgraded below zero (from before 1.18) only had the old height, and has its target status
    let retrogen = chunk
        .get_compound("below_zero_retrogen")
        .and_then(|r| r.get_string("target_status"))
        .map(nbt::namespaced);
    let below_zero = retrogen.is_some();
    let status = retrogen.unwrap_or(status);
    let generated = !matches!(
        status.as_str(),
        "" | "minecraft:empty"
            | "minecraft:structure_starts"
            | "minecraft:structure_references"
            | "minecraft:biomes"
            | "minecraft:noise_biomes"
    );
    // the overworld is the dimension whose chunks start at section -4
    if generated && chunk.get_int("yPos") == Some(-4) {
        let mut data = NbtCompound::new();
        data.put_int("min_section", if below_zero { 0 } else { -4 });
        data.put_int("max_section", if below_zero { 16 } else { 20 });
        chunk.put_compound("blending_data", data);
    }
}

/// Upgrades a player file: the equipment slots of the old `Inventory`, the respawn and position fields, then the
/// entity fields and the items, and the entities the player carries.
pub fn upgrade_player(player: &mut NbtCompound, version: i32) {
    if version < 4312 {
        player_equipment(player);
    }
    if version < 4314 {
        inline_player_positions(player);
    }
    if version < 4548
        && let Some(respawn) = nbt::compound_mut(player, "respawn")
    {
        // `PlayerRespawnDataFix`
        nbt::rename(respawn, "angle", "yaw");
        if !respawn.has("pitch") {
            respawn.put_float("pitch", 0.0);
        }
    }
    if let Some(vehicle) = nbt::compound_mut(player, "RootVehicle")
        && let Some(entity) = nbt::compound_mut(vehicle, "Entity")
    {
        entity::fix(entity, version);
    }
    for key in ["ShoulderEntityLeft", "ShoulderEntityRight"] {
        if let Some(entity) = nbt::compound_mut(player, key)
            && !entity.is_empty()
        {
            entity::fix(entity, version);
        }
    }
    nbt::for_each_compound(player, "ender_pearls", |pearl| entity::fix(pearl, version));
    if let Some(book) = nbt::compound_mut(player, "recipeBook") {
        for key in ["recipes", "toBeDisplayed"] {
            if let Some(list) = nbt::list_mut(book, key) {
                for tag in list {
                    if let NbtTag::String(id) = tag
                        && let Some(new) = json::recipe_id(id, version)
                    {
                        *tag = nbt::string(new);
                    }
                }
            }
        }
    }
    entity::fix(player, version);
}

/// `PlayerEquipmentFix` (4312): the armor and offhand slots of `Inventory` -> `equipment`.
fn player_equipment(player: &mut NbtCompound) {
    let Some(inventory) = nbt::list_mut(player, "Inventory") else {
        return;
    };
    let mut equipment = NbtCompound::new();
    inventory.retain_mut(|slot| {
        let NbtTag::Compound(stack) = slot else {
            return true;
        };
        let name = match stack.get_byte("Slot") {
            Some(100) => "feet",
            Some(101) => "legs",
            Some(102) => "chest",
            Some(103) => "head",
            Some(-106) => "offhand",
            _ => return true,
        };
        let mut stack = std::mem::take(stack);
        stack.child_tags.remove("Slot");
        equipment.put(name, NbtTag::Compound(stack));
        false
    });
    if !equipment.is_empty() && !player.has("equipment") {
        player.put("equipment", NbtTag::Compound(equipment));
    }
}

/// `InlineBlockPosFormatFix` (4314) for players.
fn inline_player_positions(player: &mut NbtCompound) {
    if let Some(pos) = nbt::xyz(player, "SpawnX", "SpawnY", "SpawnZ") {
        let mut respawn = NbtCompound::new();
        respawn.put("pos", pos);
        for (from, to) in [
            ("SpawnDimension", "dimension"),
            ("SpawnAngle", "angle"),
            ("SpawnForced", "forced"),
        ] {
            if let Some(tag) = nbt::take(player, from) {
                respawn.put(to, tag);
            }
        }
        if !respawn.has("dimension") {
            respawn.put_string("dimension", "minecraft:overworld".to_string());
        }
        for key in ["SpawnX", "SpawnY", "SpawnZ"] {
            nbt::take(player, key);
        }
        player.put_compound("respawn", respawn);
    }
    if let Some(mut entered) = nbt::take_compound(player, "enteredNetherPosition") {
        let pos = ["x", "y", "z"]
            .iter()
            .map(|k| NbtTag::Double(nbt::take_number(&mut entered, k).unwrap_or(0.0)))
            .collect();
        player.put_list("entered_nether_pos", pos);
    }
    if let Some(pos) = nbt::xyz(player, "SleepingX", "SleepingY", "SleepingZ") {
        for key in ["SleepingX", "SleepingY", "SleepingZ"] {
            nbt::take(player, key);
        }
        player.put("sleeping_pos", pos);
    }
}

#[cfg(test)]
mod tests;
