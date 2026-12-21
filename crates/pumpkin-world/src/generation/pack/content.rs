//! What data packs put into biomes: `worldgen/biome`, `placed_feature`, `feature`, `carver` and
//! `block_state_provider` documents.
//!
//! Vanilla reads these registries once at startup; so does [`install`], which builds
//! the biome table (`Biome::from_id`) and the feature tables. Built-in data is looked up in the compiled-in tables, so
//! without such a document nothing here runs. Everything built here is leaked, like the compiled-in data it extends.

use std::{
    cell::RefCell,
    collections::{BTreeMap, HashMap, HashSet},
    sync::atomic::{AtomicPtr, Ordering},
};

use pumpkin_data::{
    Block,
    biome::{SpawnCosts, SpawnGroups, Spawner},
    block_properties::PropertyKey,
    carver::{
        CanyonCarverConfig, CanyonShapeConfig, CarverAdditionalConfig, CarverConfig,
        CaveCarverConfig, HeightProvider,
    },
    chunk::Biome,
    configured_feature::ConfiguredFeature as FeatureKey,
    placed_feature::PlacedFeature as PlacedKey,
    tag::{RegistryKey, Tag},
};
use pumpkin_util::biome::{TemperatureModifier, Weather};
use serde_json::Value;

use super::content_feature as parse;
use crate::block::BlockStateCodec;
use crate::generation::feature::{
    configured_features::ConfiguredFeature,
    placed_features::{Feature, PlacedFeature},
};

/// The registries read from packs: the folder below `data/<namespace>/worldgen`, and the name documents are kept under.
pub const REGISTRIES: [(&str, &str); 7] = [
    ("block_state_provider", "block_state_provider"),
    ("biome", "biome"),
    ("placed_feature", "placed_feature"),
    ("feature", "feature"),
    ("configured_feature", "feature"),
    ("carver", "carver"),
    ("configured_carver", "carver"),
];

/// The documents of the enabled packs, in pack order (later packs replace earlier ones).
#[derive(Default)]
pub struct Content {
    /// `(registry, namespace:path)`, with the registry names of [`REGISTRIES`].
    pub documents: BTreeMap<(&'static str, String), Value>,
    /// Block tag files, `(namespace:path, document)` in pack order.
    pub block_tags: Vec<(String, Value)>,
}

impl Content {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.documents.is_empty()
    }

    fn get(&self, registry: &str, id: &str) -> Option<&Value> {
        self.documents
            .iter()
            .find(|((r, i), _)| *r == registry && i == id)
            .map(|(_, value)| value)
    }

    fn of<'a>(&'a self, registry: &'a str) -> impl Iterator<Item = (&'a str, &'a Value)> {
        self.documents
            .iter()
            .filter(move |((r, _), _)| *r == registry)
            .map(|((_, id), value)| (id.as_str(), value))
    }
}

#[derive(Default)]
struct Tables {
    /// `PlacedFeature::Custom` in index order.
    custom_placed: Vec<Option<PlacedFeature>>,
    placed: HashMap<PlacedKey, PlacedFeature>,
    configured: HashMap<FeatureKey, ConfiguredFeature>,
}

static TABLES: AtomicPtr<Tables> = AtomicPtr::new(std::ptr::null_mut());

fn tables() -> Option<&'static Tables> {
    // SAFETY: the pointer is null or comes from `Box::leak` in `install`
    unsafe { TABLES.load(Ordering::Acquire).as_ref() }
}

/// The pack's placed feature for `key`: its own, or its replacement of a built-in one.
#[inline]
#[must_use]
pub fn placed_override(key: PlacedKey) -> Option<&'static PlacedFeature> {
    let tables = tables()?;
    match key {
        PlacedKey::Custom(index) => tables.custom_placed.get(usize::from(index))?.as_ref(),
        _ => tables.placed.get(&key),
    }
}

/// The pack's replacement of the built-in configured feature `key`.
#[inline]
#[must_use]
pub fn configured_override(key: FeatureKey) -> Option<&'static ConfiguredFeature> {
    tables()?.configured.get(&key)
}

// ------------------------------------------------------------------------------------------------ parsing context
struct Context {
    content: *const Content,
    errors: Vec<String>,
    /// Feature documents being parsed, to stop reference cycles.
    open: HashSet<String>,
}

thread_local! {
    static CONTEXT: RefCell<Option<Context>> = const { RefCell::new(None) };
}

fn with_content<R>(f: impl FnOnce(&Content) -> R) -> Option<R> {
    let content = CONTEXT.with(|c| c.borrow().as_ref().map(|c| c.content))?;
    // SAFETY: set by `parsing` for the duration of the call that borrows the content
    Some(f(unsafe { &*content }))
}

/// Runs `f` with `content` visible to the parser and returns what it reported.
fn parsing<R>(content: &Content, f: impl FnOnce() -> R) -> (R, Vec<String>) {
    CONTEXT.with(|c| {
        *c.borrow_mut() = Some(Context {
            content,
            errors: Vec::new(),
            open: HashSet::new(),
        });
    });
    let result = f();
    let errors = CONTEXT
        .with(|c| c.borrow_mut().take())
        .map(|c| c.errors)
        .unwrap_or_default();
    (result, errors)
}

fn report(message: String) {
    CONTEXT.with(|c| {
        if let Some(c) = c.borrow_mut().as_mut() {
            c.errors.push(message);
        }
    });
}

fn error_count() -> usize {
    CONTEXT.with(|c| c.borrow().as_ref().map_or(0, |c| c.errors.len()))
}

/// What a parser leaves where a document is wrong; the document is then dropped as a whole.
pub(super) trait Fallback {
    fn fallback() -> Self;
}

pub(super) fn fail<T: Fallback>(message: impl Into<String>) -> T {
    report(message.into());
    T::fallback()
}

/// A required field is missing or has the wrong type.
pub(super) fn missing<T: Fallback>() -> T {
    fail("a required field is missing or has the wrong type")
}

macro_rules! fallback {
    ($($t:ty => $v:expr),* $(,)?) => {
        $(impl Fallback for $t {
            fn fallback() -> Self {
                $v
            }
        })*
    };
}

fallback!(
    i64 => 0,
    u64 => 0,
    f64 => 0.0,
    &'static str => "",
    ConfiguredFeature => ConfiguredFeature::NoOp,
    pumpkin_util::math::int_provider::IntProvider => Self::Constant(0),
    pumpkin_util::HeightMap => Self::MotionBlocking,
    pumpkin_data::BlockDirection => Self::Down,
    crate::generation::feature::features::fossil::FossilProcessor => Self::FossilRot,
    crate::generation::block_predicate::BlockPredicate => Self::AlwaysTrue,
    crate::generation::rule::RuleTest => Self::AlwaysTrue,
    crate::generation::height_provider::HeightProvider => Self::Constant(pumpkin_util::y_offset::YOffset::Absolute(
        pumpkin_util::y_offset::Absolute { absolute: 0 },
    )),
);

impl Fallback for crate::generation::feature::features::tree::root::RootPlacer {
    fn fallback() -> Self {
        use crate::generation::feature::features::tree::root::mangrove;
        Self::Mangrove(mangrove::MangroveRootPlacer {
            trunk_offset_y: Fallback::fallback(),
            root_provider: crate::generation::block_state_provider::BlockStateProvider::Simple(
                crate::generation::block_state_provider::SimpleStateProvider {
                    state: Block::AIR.default_state,
                },
            ),
            above_root_placement: None,
            mangrove_root_placement: mangrove::MangroveRootPlacement {
                can_grow_through: &[],
                muddy_roots_in: &[],
                muddy_roots_provider:
                    crate::generation::block_state_provider::BlockStateProvider::Simple(
                        crate::generation::block_state_provider::SimpleStateProvider {
                            state: Block::AIR.default_state,
                        },
                    ),
                max_root_width: 0,
                max_root_length: 0,
                random_skew_chance: 0.0,
            },
        })
    }
}

impl Fallback for crate::generation::feature::features::tree::decorator::TreeDecorator {
    fn fallback() -> Self {
        Self::TrunkVine(crate::generation::feature::features::tree::decorator::trunk_vine::TrunkVineTreeDecorator)
    }
}

impl Fallback for crate::generation::feature::placed_features::PlacementModifier {
    fn fallback() -> Self {
        Self::Biome(crate::generation::feature::placed_features::BiomePlacementModifier)
    }
}

impl Fallback for Tag {
    fn fallback() -> Self {
        Self {
            static_names: &[],
            static_ids: &[],
            slot: u16::MAX,
        }
    }
}

impl<T: Fallback + 'static> Fallback for &'static [T] {
    fn fallback() -> Self {
        &[]
    }
}

impl<T> Fallback for Vec<T> {
    fn fallback() -> Self {
        Self::new()
    }
}

impl<T> Fallback for Option<T> {
    fn fallback() -> Self {
        None
    }
}

impl<T> Fallback for &Vec<T> {
    fn fallback() -> Self {
        Box::leak(Box::default())
    }
}

pub(super) fn leak_slice<T>(values: Vec<T>) -> &'static [T] {
    Box::leak(values.into_boxed_slice())
}

pub(super) fn leak_str(value: &str) -> &'static str {
    Box::leak(value.to_owned().into_boxed_str())
}

pub(super) fn block(name: &str) -> &'static Block {
    Block::from_name(name.strip_prefix("minecraft:").unwrap_or(name)).unwrap_or_else(|| {
        report(format!("unknown block {name}"));
        &Block::AIR
    })
}

/// The members of the block tag `name`, as the packs' tag files leave it.
fn block_tag_ids(content: &Content, name: &str, seen: &mut HashSet<String>) -> Option<Vec<u16>> {
    let id = super::full_id(name);
    if !seen.insert(id.clone()) {
        return Some(Vec::new());
    }
    let files: Vec<&Value> = content
        .block_tags
        .iter()
        .filter(|(i, _)| *i == id)
        .map(|(_, v)| v)
        .collect();
    let replaced = files
        .iter()
        .any(|f| f["replace"].as_bool().unwrap_or(false));
    let built_in = pumpkin_data::tag::get_tag_ids(RegistryKey::Block, &id);
    if files.is_empty() {
        // a built-in tag may include one a pack changed
        let Some((_, _, refs)) = pumpkin_data::tag::TAG_REFS
            .iter()
            .find(|(key, tag, _)| *key == RegistryKey::Block && *tag == id)
        else {
            return built_in.map(<[u16]>::to_vec);
        };
        let mut ids = Vec::new();
        for value in *refs {
            add_tag_value(content, value, seen, &mut ids);
        }
        return Some(ids);
    }
    let mut ids = Vec::new();
    let first = files
        .iter()
        .rposition(|f| f["replace"].as_bool().unwrap_or(false))
        .unwrap_or(0);
    if !replaced && let Some(built_in) = built_in {
        ids.extend_from_slice(built_in);
    }
    for file in &files[first..] {
        for value in file["values"].as_array().into_iter().flatten() {
            if let Some(value) = value.as_str().or_else(|| value["id"].as_str()) {
                add_tag_value(content, value, seen, &mut ids);
            }
        }
    }
    Some(ids)
}

fn add_tag_value(content: &Content, value: &str, seen: &mut HashSet<String>, ids: &mut Vec<u16>) {
    let new = value.strip_prefix('#').map_or_else(
        || {
            Block::from_name(value.strip_prefix("minecraft:").unwrap_or(value))
                .map(|b| vec![b.id.as_u16()])
                .unwrap_or_default()
        },
        |tag| block_tag_ids(content, tag, seen).unwrap_or_default(),
    );
    for id in new {
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
}

pub(super) fn block_tag(name: &str) -> Tag {
    let ids = with_content(|content| block_tag_ids(content, name, &mut HashSet::new())).flatten();
    let Some(ids) = ids else {
        report(format!("unknown block tag #{name}"));
        return Tag {
            static_names: &[],
            static_ids: &[],
            slot: u16::MAX,
        };
    };
    let names = ids
        .iter()
        .map(|&id| Block::from_id(pumpkin_data::BlockId::new_or_air(id)).name)
        .collect();
    Tag {
        static_names: leak_slice(names),
        static_ids: leak_slice(ids),
        slot: u16::MAX,
    }
}

pub(super) fn property_key(name: &str) -> PropertyKey {
    PropertyKey::from_str(name).unwrap_or_else(|| {
        report(format!("unknown block property {name}"));
        PropertyKey::Age
    })
}

pub(super) fn state_codec(v: &Value) -> BlockStateCodec {
    let name = v
        .as_str()
        .or_else(|| v["Name"].as_str())
        .or_else(|| v["id"].as_str())
        .unwrap_or("minecraft:air");
    let properties = v
        .get("Properties")
        .or_else(|| v.get("properties"))
        .and_then(Value::as_object)
        .map(|properties| {
            properties
                .iter()
                .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned())))
                .collect()
        });
    BlockStateCodec {
        name: block(name),
        properties,
    }
}

/// A document of the packs, or vanilla's embedded one (`block_state_provider`).
pub(super) fn document(registry: &str, id: &str) -> Option<Value> {
    let full = super::full_id(id);
    if let Some(found) = with_content(|content| content.get(registry, &full).cloned()).flatten() {
        return Some(found);
    }
    let path = full.strip_prefix("minecraft:")?;
    serde_json::from_str(pumpkin_data::worldgen_json::get(registry, path)?).ok()
}

/// A reference to a configured feature: a built-in one by key, a pack's own inlined.
pub(super) fn feature_by_name(name: &str) -> Feature {
    let id = super::full_id(name);
    let own = with_content(|content| content.get("feature", &id).cloned()).flatten();
    if let Some(key) = FeatureKey::from_name(&id) {
        return Feature::Named(key);
    }
    let Some(value) = own else {
        report(format!("unknown feature {name}"));
        return Feature::Inlined(Box::new(ConfiguredFeature::NoOp));
    };
    let entered = CONTEXT.with(|c| {
        c.borrow_mut()
            .as_mut()
            .is_some_and(|c| c.open.insert(id.clone()))
    });
    if !entered {
        report(format!("feature {name} refers to itself"));
        return Feature::Inlined(Box::new(ConfiguredFeature::NoOp));
    }
    let feature = parse::value_to_configured_feature(&value);
    CONTEXT.with(|c| {
        if let Some(c) = c.borrow_mut().as_mut() {
            c.open.remove(&id);
        }
    });
    Feature::Inlined(Box::new(feature))
}

pub(super) fn placed_key(name: &str) -> PlacedKey {
    PlacedKey::from_name(name).unwrap_or_else(|| {
        report(format!("unknown placed feature {name}"));
        PlacedKey::Acacia
    })
}

fn placed_feature(v: &Value) -> PlacedFeature {
    let mut placed = parse::value_to_inline_placed_feature(v);
    if let Some(name) = v["feature"].as_str() {
        placed.feature = feature_by_name(name);
    }
    placed
}

// ------------------------------------------------------------------------------------------------ carvers and biomes
fn carver(v: &Value) -> CarverConfig {
    let config = if v["config"].is_object() {
        &v["config"]
    } else {
        v
    };
    let float = |value: &Value| parse::value_to_float_provider(value);
    let additional = match v["type"]
        .as_str()
        .unwrap_or("")
        .trim_start_matches("minecraft:")
    {
        "cave" | "nether_cave" => CarverAdditionalConfig::Cave(CaveCarverConfig {
            count: carver_count(&config["count"]),
            horizontal_radius_multiplier: float(&config["horizontal_radius_multiplier"]),
            vertical_radius_multiplier: float(&config["vertical_radius_multiplier"]),
            floor_level: float(&config["floor_level"]),
            room_vertical_radius_multiplier: float(&config["room_vertical_radius_multiplier"]),
            start_vertical_radius_multiplier: config
                .get("start_vertical_radius_multiplier")
                .map_or(
                    pumpkin_util::math::float_provider::FloatProvider::Constant(1.0),
                    float,
                ),
            thickness: float(&config["thickness"]),
            weird_thickness_bias: config["weird_thickness_bias"].as_bool().unwrap_or(false),
        }),
        "canyon" => {
            let shape = &config["shape"];
            CarverAdditionalConfig::Canyon(CanyonCarverConfig {
                vertical_rotation: float(&config["vertical_rotation"]),
                shape: CanyonShapeConfig {
                    distance_factor: float(&shape["distance_factor"]),
                    thickness: float(&shape["thickness"]),
                    width_smoothness: shape["width_smoothness"].as_i64().unwrap_or(0) as i32,
                    horizontal_radius_factor: float(&shape["horizontal_radius_factor"]),
                    vertical_radius_default_factor: shape["vertical_radius_default_factor"]
                        .as_f64()
                        .unwrap_or(0.0) as f32,
                    vertical_radius_center_factor: shape["vertical_radius_center_factor"]
                        .as_f64()
                        .unwrap_or(0.0) as f32,
                    y_scale: float(&shape["y_scale"]),
                },
            })
        }
        other => {
            report(format!("unknown carver type {other}"));
            CarverAdditionalConfig::Cave(CaveCarverConfig::default())
        }
    };
    CarverConfig {
        probability: config["probability"].as_f64().unwrap_or(0.0) as f32,
        y: carver_height(&config["y"]),
        additional,
    }
}

fn carver_count(v: &Value) -> pumpkin_util::math::int_provider::IntProvider {
    use pumpkin_util::math::int_provider::{
        IntProvider, NormalIntProvider, VeryBiasedToBottomIntProvider,
    };
    if v["type"].as_str() == Some("minecraft:very_biased_to_bottom") {
        let get = |key: &str, or| v[key].as_i64().map_or(or, |n| n as i32);
        return IntProvider::Object(NormalIntProvider::VeryBiasedToBottom(
            VeryBiasedToBottomIntProvider::new(
                get("min_inclusive", 0),
                get("max_inclusive", 0),
                get("inner", 1),
            ),
        ));
    }
    parse::value_to_int_provider(v)
}

fn carver_height(v: &Value) -> HeightProvider {
    use crate::generation::height_provider::HeightProvider as Feature;
    use pumpkin_data::carver::{
        TrapezoidHeightProvider, UniformHeightProvider, VeryBiasedToBottomHeightProvider,
    };
    match parse::value_to_height_provider(v) {
        Feature::Constant(y) => HeightProvider::Constant(y),
        Feature::Uniform(p) => HeightProvider::Uniform(UniformHeightProvider {
            min_inclusive: p.min_inclusive,
            max_inclusive: p.max_inclusive,
        }),
        Feature::Trapezoid(p) => HeightProvider::Trapezoid(TrapezoidHeightProvider {
            min_inclusive: p.min_inclusive,
            max_inclusive: p.max_inclusive,
            plateau: p.plateau,
        }),
        Feature::VeryBiasedToBottom(p) => {
            HeightProvider::VeryBiasedToBottom(VeryBiasedToBottomHeightProvider {
                min_inclusive: p.min_inclusive,
                max_inclusive: p.max_inclusive,
                inner: p.inner,
            })
        }
    }
}

/// An attribute of a biome: written as a value or as `{argument, modifier}`.
fn attribute<'a>(biome: &'a Value, name: &str) -> &'a Value {
    let value = &biome["attributes"][name];
    value.get("argument").map_or(value, |argument| argument)
}

fn spawners(list: &Value) -> &'static [Spawner] {
    let spawners = list
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let count = &entry["count"];
            let (min_count, max_count) = count.as_i64().map_or_else(
                || {
                    if count.is_object() {
                        let min = count["min_inclusive"].as_i64().unwrap_or(1);
                        (min, count["max_inclusive"].as_i64().unwrap_or(min))
                    } else {
                        (
                            entry["minCount"].as_i64().unwrap_or(1),
                            entry["maxCount"].as_i64().unwrap_or(1),
                        )
                    }
                },
                |n| (n, n),
            );
            Some(Spawner {
                r#type: leak_str(&super::full_id(entry["type"].as_str()?)),
                min_count: min_count as i32,
                max_count: max_count as i32,
                weight: entry["weight"].as_i64().unwrap_or(1) as i32,
            })
        })
        .collect();
    leak_slice(spawners)
}

fn carver_list(
    v: &Value,
    carvers: &HashMap<String, &'static CarverConfig>,
) -> &'static [&'static CarverConfig] {
    let names: Vec<&str> = match v {
        Value::String(name) => vec![name.as_str()],
        Value::Array(list) => list.iter().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    };
    let list = names
        .into_iter()
        .filter_map(|name| {
            let id = super::full_id(name);
            carvers.get(&id).copied().or_else(|| {
                let found = built_in_carver(&id);
                if found.is_none() {
                    report(format!("unknown carver {name}"));
                }
                found
            })
        })
        .collect();
    leak_slice(list)
}

fn built_in_carver(id: &str) -> Option<&'static CarverConfig> {
    use pumpkin_data::carver::{CANYON, CAVE, CAVE_EXTRA_UNDERGROUND, NETHER_CAVE};
    match id {
        "minecraft:canyon" => Some(&CANYON),
        "minecraft:cave" => Some(&CAVE),
        "minecraft:cave_extra_underground" => Some(&CAVE_EXTRA_UNDERGROUND),
        "minecraft:nether_cave" => Some(&NETHER_CAVE),
        _ => None,
    }
}

fn biome(
    id: u8,
    registry_id: &'static str,
    base: Option<&'static Biome>,
    v: &Value,
    carvers: &HashMap<String, &'static CarverConfig>,
) -> Biome {
    let temperature_modifier = if v["temperature_modifier"].as_str() == Some("frozen") {
        TemperatureModifier::Frozen
    } else {
        TemperatureModifier::None
    };
    let features = v["features"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|step| {
            let names: Vec<&str> = match step {
                Value::String(name) => vec![name.as_str()],
                _ => step
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .collect(),
            };
            leak_slice(names.into_iter().map(placed_key).collect())
        })
        .collect();
    let mob_spawns = attribute(v, "minecraft:gameplay/natural_mob_spawns");
    let categories = if mob_spawns["spawns_by_category"].is_object() {
        &mob_spawns["spawns_by_category"]
    } else {
        &v["spawners"]
    };
    let costs = if mob_spawns["spawn_costs"].is_object() {
        &mob_spawns["spawn_costs"]
    } else {
        &v["spawn_costs"]
    };
    let spawn_costs = costs
        .as_object()
        .into_iter()
        .flatten()
        .map(|(entity, cost)| {
            (
                leak_str(entity.strip_prefix("minecraft:").unwrap_or(entity)),
                SpawnCosts {
                    energy_budget: cost["energy_budget"].as_f64().unwrap_or(0.0),
                    charge: cost["charge"].as_f64().unwrap_or(0.0),
                },
            )
        })
        .collect();
    let flag = |name: &str, or| attribute(v, name).as_bool().unwrap_or(or);
    Biome {
        id,
        registry_id,
        be_network_id: base.map_or(1, |b| b.be_network_id),
        weather: Weather::new(
            v["has_precipitation"].as_bool().unwrap_or(false),
            v["temperature"].as_f64().unwrap_or(0.5) as f32,
            temperature_modifier,
            v["downfall"].as_f64().unwrap_or(0.5) as f32,
        ),
        carvers: carver_list(&v["carvers"], carvers),
        features: leak_slice(features),
        creature_spawn_probability: v["creature_spawn_probability"]
            .as_f64()
            .or_else(|| {
                attribute(v, "minecraft:gameplay/creature_world_gen_spawn_probability").as_f64()
            })
            .unwrap_or(0.1) as f32,
        increased_fire_burnout: flag("minecraft:gameplay/increased_fire_burnout", false),
        snow_golem_melts: flag("minecraft:gameplay/snow_golem_melts", false),
        can_pillager_patrol_spawn: flag("minecraft:gameplay/can_pillager_patrol_spawn", true),
        spawners: SpawnGroups {
            monster: spawners(&categories["monster"]),
            ambient: spawners(&categories["ambient"]),
            axolotls: spawners(&categories["axolotls"]),
            creature: spawners(&categories["creature"]),
            misc: spawners(&categories["misc"]),
            underground_water_creature: spawners(&categories["underground_water_creature"]),
            water_ambient: spawners(&categories["water_ambient"]),
            water_creature: spawners(&categories["water_creature"]),
        },
        spawn_costs: leak_slice(spawn_costs),
    }
}

/// A built-in biome with other carvers.
fn with_carvers(base: &'static Biome, carvers: &'static [&'static CarverConfig]) -> Biome {
    Biome {
        id: base.id,
        registry_id: base.registry_id,
        be_network_id: base.be_network_id,
        weather: base.weather.clone(),
        carvers,
        features: base.features,
        creature_spawn_probability: base.creature_spawn_probability,
        increased_fire_burnout: base.increased_fire_burnout,
        snow_golem_melts: base.snow_golem_melts,
        can_pillager_patrol_spawn: base.can_pillager_patrol_spawn,
        spawners: SpawnGroups {
            monster: base.spawners.monster,
            ambient: base.spawners.ambient,
            axolotls: base.spawners.axolotls,
            creature: base.spawners.creature,
            misc: base.spawners.misc,
            underground_water_creature: base.spawners.underground_water_creature,
            water_ambient: base.spawners.water_ambient,
            water_creature: base.spawners.water_creature,
        },
        spawn_costs: base.spawn_costs,
    }
}

/// Builds the feature tables and the biome registry for `content` (or restores the built-in ones), and returns what
/// did not load. Called before the worlds are created.
///
/// Biome ids are the registry order the client gets: the built-in biomes, then the packs' own sorted by id.
pub fn install(content: Option<&Content>) -> Vec<String> {
    pumpkin_data::placed_feature::set_custom_names(Vec::new());
    pumpkin_data::biome::install_biomes(Vec::new());
    TABLES.store(std::ptr::null_mut(), Ordering::Release);
    let Some(content) = content.filter(|c| !c.is_empty()) else {
        return Vec::new();
    };

    let custom_placed: Vec<(&str, &Value)> = content
        .of("placed_feature")
        .filter(|(id, _)| PlacedKey::from_name(id).is_none())
        .collect();
    pumpkin_data::placed_feature::set_custom_names(
        custom_placed.iter().map(|(id, _)| leak_str(id)).collect(),
    );

    let ((tables, carvers), mut errors) = parsing(content, || {
        let mut tables = Tables::default();
        // a document that does not load is left out as a whole
        let checked = |id: &str, parse: &dyn Fn() -> PlacedFeature| {
            let before = error_count();
            let parsed = parse();
            if error_count() == before {
                return Some(parsed);
            }
            report(format!("placed feature {id} is left out"));
            None
        };
        for (id, value) in &custom_placed {
            tables
                .custom_placed
                .push(checked(id, &|| placed_feature(value)));
        }
        for (id, value) in content.of("placed_feature") {
            if let Some(key) = PlacedKey::from_name(id)
                && !matches!(key, PlacedKey::Custom(_))
                && let Some(parsed) = checked(id, &|| placed_feature(value))
            {
                tables.placed.insert(key, parsed);
            }
        }
        for (id, value) in content.of("feature") {
            if let Some(key) = FeatureKey::from_name(id) {
                let before = error_count();
                let parsed = parse::value_to_configured_feature(value);
                if error_count() == before {
                    tables.configured.insert(key, parsed);
                } else {
                    report(format!("feature {id} is left out"));
                }
            }
        }
        let carvers: HashMap<String, &'static CarverConfig> = content
            .of("carver")
            .map(|(id, value)| (id.to_owned(), &*Box::leak(Box::new(carver(value)))))
            .collect();
        (tables, carvers)
    });
    TABLES.store(Box::leak(Box::new(tables)), Ordering::Release);

    let (table, biome_errors) = parsing(content, || biome_table(content, &carvers));
    pumpkin_data::biome::install_biomes(table);
    errors.extend(biome_errors);
    errors
}

fn biome_table(
    content: &Content,
    carvers: &HashMap<String, &'static CarverConfig>,
) -> Vec<&'static Biome> {
    let added: Vec<&str> = content
        .of("biome")
        .map(|(id, _)| id)
        .filter(|id| Biome::from_name(id.strip_prefix("minecraft:").unwrap_or(id)).is_none())
        .collect();
    let replaced = content.of("biome").any(|(id, _)| !added.contains(&id));
    let carvers_replaced = carvers.keys().any(|id| built_in_carver(id).is_some());
    if added.is_empty() && !replaced && !carvers_replaced {
        return Vec::new();
    }
    let leak = |biome: Biome| &*Box::leak(Box::new(biome));
    let mut table = Vec::new();
    for id in 0..=u8::MAX {
        let Some(base) = Biome::built_in(id) else {
            break;
        };
        let full = super::full_id(base.registry_id);
        table.push(content.get("biome", &full).map_or_else(
            || {
                if carvers_replaced {
                    let list = base
                        .carvers
                        .iter()
                        .map(|&carver| {
                            carvers
                                .iter()
                                .find(|(name, _)| {
                                    built_in_carver(name).is_some_and(|b| std::ptr::eq(b, carver))
                                })
                                .map_or(carver, |(_, &own)| own)
                        })
                        .collect();
                    leak(with_carvers(base, leak_slice(list)))
                } else {
                    base
                }
            },
            |value| leak(biome(id, base.registry_id, Some(base), value, carvers)),
        ));
    }
    // ids are bytes, in the chunk data and everywhere else
    let room = usize::from(u8::MAX) + 1 - table.len();
    if added.len() > room {
        report(format!(
            "only {room} data pack biomes fit beside the built-in ones; {} are left out",
            added.len() - room
        ));
    }
    for name in added.into_iter().take(room) {
        let Some(value) = content.get("biome", name) else {
            continue;
        };
        let id = table.len() as u8;
        table.push(leak(biome(id, leak_str(name), None, value, carvers)));
    }
    table
}
