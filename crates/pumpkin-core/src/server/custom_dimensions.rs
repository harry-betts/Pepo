//! Data-pack dimensions (WORLD-01 / DIMN-08): vanilla `MinecraftServer.createLevels` makes a `ServerLevel` for every
//! `LevelStem` of the `minecraft:dimension` registry, the built-in three and every `data/<ns>/dimension/*.json` of the
//! enabled packs, each typed by a `minecraft:dimension_type` entry (built-in or `data/<ns>/dimension_type/*.json`).
//!
//! Like vanilla's worldgen registries they are read once at startup (`/reload` does not add or change them). A level
//! without players or forced chunks loads no chunks (vanilla keeps spawn chunks for the overworld only), so the cost of
//! an extra dimension is its `World`, its `Level` (generation threads) and its generator.
//!
//! Supported generators: `minecraft:flat`, `minecraft:debug` and `minecraft:noise` with built-in, data pack or inline
//! noise settings. A dimension whose documents do not load is skipped with a warning.

use std::path::Path;
use std::sync::Arc;

use pumpkin_data::dimension::{BedRule, BedRuleOption, Dimension};
use pumpkin_data::registry::RegistryEntryData;
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_util::math::int_provider::IntProvider;
use pumpkin_world::world::WorldPortalExt;
use pumpkin_world::world_info::{BiomeSource, Generator, GeneratorSettings};
use serde_json::Value;
use tracing::{info, warn};

use super::Server;
use crate::world::{World, WorldPortal};

const DIMENSION_REGISTRY: &str = "minecraft:dimension";
const DIMENSION_TYPE_REGISTRY: &str = "minecraft:dimension_type";

/// Built-in dimension types by key: their data is generated. Their network id is their index in the merged registry
/// (data-pack types sort in front of them in vanilla's order), looked up again when a packet is sent.
const BUILT_IN_TYPES: [&Dimension; 4] = [
    &Dimension::OVERWORLD,
    &Dimension::OVERWORLD_CAVES,
    &Dimension::THE_END,
    &Dimension::THE_NETHER,
];

/// The level keys the server always creates itself (`level.dat` generators, `allow-nether` / `allow-end`).
const BUILT_IN_LEVELS: [&str; 3] = [
    "minecraft:overworld",
    "minecraft:the_nether",
    "minecraft:the_end",
];

fn full_id(id: &str) -> String {
    if id.contains(':') {
        id.to_owned()
    } else {
        format!("minecraft:{id}")
    }
}

fn leak(s: &str) -> &'static str {
    Box::leak(s.to_owned().into_boxed_str())
}

fn entry_nbt(entry: &RegistryEntryData) -> Option<NbtCompound> {
    let data = entry.data.as_ref()?;
    let mut cursor = std::io::Cursor::new(&data[..]);
    let mut reader = pumpkin_nbt::deserializer::NbtReadHelperJava::new(&mut cursor);
    pumpkin_nbt::Nbt::read_unnamed(&mut reader)
        .ok()
        .map(|nbt| nbt.root_tag)
}

/// Data packs reach the registry as JSON converted to NBT, so booleans arrive as bytes.
fn json_bool(value: &Value) -> Option<bool> {
    value.as_bool().or_else(|| value.as_i64().map(|i| i != 0))
}

/// Environment attribute colours: `"#rrggbb"` / `"#aarrggbb"` strings or packed ints.
fn json_color(value: &Value) -> Option<i32> {
    value.as_i64().map(|i| i as i32).or_else(|| {
        value
            .as_str()
            .and_then(|s| s.strip_prefix('#'))
            .and_then(|hex| u32::from_str_radix(hex, 16).ok())
            .map(|v| v as i32)
    })
}

/// A data-pack `dimension_type` (the fields and environment attribute defaults of `tools/pumpkin-codegen/src/dimension.rs`).
fn dimension_type_from_json(
    json: &Value,
    id: u8,
    level_key: &'static str,
    type_key: &'static str,
) -> Option<Dimension> {
    let attrs = json.get("attributes");
    let attr = |key: &str| attrs.and_then(|a| a.get(key));
    let attr_f32 = |key: &str| attr(key).and_then(Value::as_f64).map(|f| f as f32);
    let attr_bool = |key: &str, default: bool| attr(key).and_then(json_bool).unwrap_or(default);
    let attr_color = |key: &str| attr(key).and_then(json_color);

    let bed_rule = attr("minecraft:gameplay/bed_rule").map_or(
        BedRule {
            can_sleep: BedRuleOption::WhenDark,
            can_set_spawn: BedRuleOption::Always,
            explodes: false,
        },
        |b| BedRule {
            can_sleep: match b.get("can_sleep").and_then(Value::as_str) {
                Some("always") => BedRuleOption::Always,
                Some("never") => BedRuleOption::Never,
                _ => BedRuleOption::WhenDark,
            },
            can_set_spawn: match b.get("can_set_spawn").and_then(Value::as_str) {
                Some("when_dark") => BedRuleOption::WhenDark,
                Some("never") => BedRuleOption::Never,
                _ => BedRuleOption::Always,
            },
            explodes: b.get("destroy_on_use").and_then(json_bool).unwrap_or(false),
        },
    );
    let infiniburn = json.get("infiniburn").and_then(Value::as_str)?;
    let fixed_time = json.get("fixed_time").and_then(Value::as_i64);
    let mut light_level = json.get("monster_spawn_light_level")?.clone();
    // `IntProvider` matches `"minecraft:uniform"`-style type tags; packs may omit the namespace
    if let Some(kind) = light_level.get_mut("type")
        && let Some(id) = kind.as_str().map(full_id)
    {
        *kind = Value::String(id);
    }
    let monster_spawn_light_level: IntProvider = serde_json::from_value(light_level).ok()?;

    Some(Dimension {
        id,
        minecraft_name: level_key,
        dimension_type: type_key,
        // a required field of vanilla's `DimensionType` codec
        has_ender_dragon_fight: json.get("has_ender_dragon_fight").and_then(json_bool)?,
        fixed_time,
        has_fixed_time: json
            .get("has_fixed_time")
            .and_then(json_bool)
            .unwrap_or(fixed_time.is_some()),
        has_skylight: json.get("has_skylight").and_then(json_bool)?,
        has_ceiling: json.get("has_ceiling").and_then(json_bool)?,
        coordinate_scale: json.get("coordinate_scale").and_then(Value::as_f64)?,
        min_y: i32::try_from(json.get("min_y").and_then(Value::as_i64)?).ok()?,
        height: i32::try_from(json.get("height").and_then(Value::as_i64)?).ok()?,
        logical_height: i32::try_from(json.get("logical_height").and_then(Value::as_i64)?).ok()?,
        infiniburn: leak(infiniburn),
        ambient_light: json.get("ambient_light").and_then(Value::as_f64)? as f32,
        monster_spawn_light_level,
        monster_spawn_block_light_limit: u8::try_from(
            json.get("monster_spawn_block_light_limit")
                .and_then(Value::as_i64)?,
        )
        .ok()?,
        sky_color: attr_color("minecraft:visual/sky_color"),
        fog_color: attr_color("minecraft:visual/fog_color"),
        cloud_color: attr_color("minecraft:visual/cloud_color"),
        ambient_light_color: attr_color("minecraft:visual/ambient_light_color"),
        sky_light_color: attr_color("minecraft:visual/sky_light_color"),
        sky_light_factor: attr_f32("minecraft:visual/sky_light_factor"),
        fog_start_distance: attr_f32("minecraft:visual/fog_start_distance"),
        fog_end_distance: attr_f32("minecraft:visual/fog_end_distance"),
        cloud_height: attr_f32("minecraft:visual/cloud_height"),
        sky_light_level: attr_f32("minecraft:gameplay/sky_light_level"),
        water_evaporates: attr_bool("minecraft:gameplay/water_evaporates", false),
        fast_lava: attr_bool("minecraft:gameplay/fast_lava", false),
        respawn_anchor_works: attr_bool("minecraft:gameplay/respawn_anchor_works", false),
        piglins_zombify: attr_bool("minecraft:gameplay/piglins_zombify", true),
        snow_golem_melts: attr_bool("minecraft:gameplay/snow_golem_melts", false),
        can_start_raid: attr_bool("minecraft:gameplay/can_start_raid", true),
        nether_portal_spawns_piglin: attr_bool(
            "minecraft:gameplay/nether_portal_spawns_piglin",
            false,
        ),
        bed_rule,
        timelines: json.get("timelines").and_then(Value::as_str).map(|t| {
            leak(
                &t.strip_prefix('#')
                    .map_or_else(|| full_id(t), |tag| format!("#{}", full_id(tag))),
            )
        }),
    })
}

/// The dimension type `type_key` for the level `level_key`: built-in data or the data-pack entry, `id` = its index in
/// the synced `dimension_type` registry (the holder id of the login / respawn packets).
fn resolve_dimension_type(
    type_key: &str,
    level_key: &'static str,
    types: &[RegistryEntryData],
) -> Option<Dimension> {
    let type_key = full_id(type_key);
    let index = types
        .iter()
        .position(|entry| full_id(&entry.entry_id) == type_key)?;
    let id = u8::try_from(index).ok()?;
    if let Some(built_in) = BUILT_IN_TYPES.iter().find(|d| d.dimension_type == type_key) {
        // a data pack may override a built-in type; the built-in data is used then (the generated table)
        let mut dimension = (*built_in).clone();
        dimension.id = id;
        dimension.minecraft_name = level_key;
        return Some(dimension);
    }
    let nbt = entry_nbt(&types[index])?;
    let json = pumpkin_world::world_info::data_files::nbt_tag_to_json(
        &pumpkin_nbt::tag::NbtTag::Compound(nbt),
    );
    dimension_type_from_json(&json, id, level_key, leak(&type_key))
}

/// Whether Pumpkin has a generator for this `LevelStem` generator (see the module docs).
fn generator_supported(generator: &Generator) -> bool {
    match generator.generator_type.as_str() {
        "minecraft:flat" | "minecraft:debug" => true,
        "minecraft:noise" => {
            let pack = pumpkin_world::generation::pack::active();
            // noise settings that are built in or load from the data packs
            let settings_ok = match &generator.settings {
                Some(GeneratorSettings::Reference(name)) => {
                    let id = full_id(name);
                    pack.as_ref()
                        .map_or_else(
                            || {
                                id.strip_prefix("minecraft:")
                                    .and_then(
                                        pumpkin_data::noise_settings::NoiseSettings::from_name,
                                    )
                                    .map(|_| ())
                                    .ok_or_else(|| format!("unknown noise settings {id}"))
                            },
                            |pack| pack.tables_for_id(&id).map(|_| ()),
                        )
                        .map_err(|error| warn!("{error}"))
                        .is_ok()
                }
                Some(GeneratorSettings::Compound(document)) => {
                    pumpkin_world::generation::pack::inline_tables(document).is_some()
                }
                None => false,
            };
            let biomes_ok = match &generator.biome_source {
                Some(
                    BiomeSource::WithPreset { .. }
                    | BiomeSource::Fixed { .. }
                    | BiomeSource::Inline { .. },
                ) => true,
                Some(BiomeSource::Simple { biome_type }) => {
                    full_id(biome_type) == "minecraft:the_end"
                }
                None => false,
            };
            settings_ok && biomes_ok
        }
        _ => false,
    }
}

impl Server {
    /// Creates a `World` for every data-pack dimension of the enabled packs (call after the data packs are loaded).
    /// Returns the new worlds; they are already in `self.worlds` with their saved data and forced chunks loaded. The
    /// caller fires `WorldInitEvent` / `WorldLoadEvent` (async, like the built-in worlds).
    pub(crate) fn load_datapack_dimensions(self: &Arc<Self>, world_path: &Path) -> Vec<Arc<World>> {
        let registries = &self.datapack_manager.dynamic_registry_manager;
        let stems = registries.get_registry_entries(DIMENSION_REGISTRY);
        if stems.is_empty() {
            return Vec::new();
        }
        let types = registries.get_registry_entries(DIMENSION_TYPE_REGISTRY);
        let seed = self.level_info.load().world_gen_settings.seed;
        let scoreboard = self
            .worlds
            .load()
            .first()
            .map(|world| world.scoreboard.clone())
            .unwrap_or_default();

        let mut created = Vec::new();
        for stem in &stems {
            let key = full_id(&stem.entry_id);
            if BUILT_IN_LEVELS.contains(&key.as_str()) {
                // vanilla lets a pack replace a built-in level's generator; Pumpkin keeps `level.dat`'s
                continue;
            }
            if self
                .worlds
                .load()
                .iter()
                .any(|w| w.dimension.minecraft_name == key)
            {
                continue;
            }
            let Some(mut level_stem) = entry_nbt(stem).and_then(|nbt| {
                pumpkin_world::world_info::data_files::dimension_from_nbt(&key, &nbt)
            }) else {
                warn!("Data pack dimension {key} has no generator, skipped");
                continue;
            };
            // inline noise settings as the file has them
            if level_stem.generator.generator_type == "minecraft:noise"
                && let Some(document) = pumpkin_world::generation::pack::active()
                    .and_then(|pack| pack.inline_dimension_settings.get(&key).cloned())
            {
                level_stem.generator.settings = Some(GeneratorSettings::Compound(document));
            }
            if !generator_supported(&level_stem.generator) {
                warn!(
                    "Data pack dimension {key}: generator {} with these settings is not supported, skipped",
                    level_stem.generator.generator_type
                );
                continue;
            }
            let level_key = leak(&key);
            let Some(dimension) =
                resolve_dimension_type(&level_stem.dimension_type, level_key, &types)
            else {
                warn!(
                    "Data pack dimension {key}: unknown or invalid dimension type {}, skipped",
                    level_stem.dimension_type
                );
                continue;
            };
            let dimension = pumpkin_data::dimension_registry::register_custom_dimension(dimension);

            let level = pumpkin_world::level::Level::from_root_folder_with_generator(
                &self.advanced_config.world,
                world_path.to_path_buf(),
                seed,
                dimension.clone(),
                Some(&level_stem.generator),
            );
            let world = Arc::new(World::load_with_scoreboard(
                level.clone(),
                self.level_info.clone(),
                dimension.clone(),
                self.block_registry.clone(),
                Arc::downgrade(self),
                scoreboard.clone(),
            ));
            let portal: Arc<dyn WorldPortalExt> = Arc::new(WorldPortal(world.clone()));
            level.world_portal.store(Arc::new(Some(portal)));
            self.worlds.rcu(|worlds| {
                let mut new_worlds = (**worlds).clone();
                new_worlds.push(world.clone());
                new_worlds
            });

            super::saved_data::load_world_saved_data(&world);

            // force-loaded chunks of this level (its `chunk_tickets.dat`) keep their entities live, as for the built-ins
            let forced: Vec<_> = world
                .forced_chunks
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .iter()
                .copied()
                .collect();
            world.spawn_forced_entity_chunks(forced);

            info!(
                "Loaded data pack dimension {key} (type id {})",
                dimension.id
            );
            created.push(world);
        }
        if !created.is_empty() {
            // the maps of these levels were skipped by `load_saved_data` (their keys were not registered yet)
            self.load_maps(world_path);
        }
        created
    }
}
