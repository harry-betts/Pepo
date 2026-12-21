//! Noise generator tables built at run time from data pack worldgen documents.
//!
//! Noise generator tables built at run time from data pack worldgen documents (`noise_settings`, `density_function`,
//! `noise`, `material_rule`, `material_condition`), built-in dimensions keep the generated tables unless a pack
//! overrides a `minecraft:` document, so without such a pack nothing here runs.
//!
//! The tables are leaked: they live as long as the server, like the generated ones, and are built once per
//! `noise_settings` document.

pub mod content;
mod content_feature;
mod router;
mod rule;

use std::{
    collections::{BTreeMap, HashMap},
    sync::{
        Arc, Mutex, RwLock,
        atomic::{AtomicBool, Ordering},
    },
};

use pumpkin_data::{
    Block, BlockState, Property,
    biome::Parameter,
    chunk::DoublePerlinNoiseParameters,
    material_rule::MaterialRule,
    noise_parameter::NoiseNormalization,
    noise_router::{BaseNoiseRouters, BaseSurfaceEstimator, BaseVeinRouter},
    noise_settings::{GenerationShapeConfig, NoiseSettings},
};
use pumpkin_util::math::java_string_hash;
use serde_json::Value;

pub type Result<T> = std::result::Result<T, String>;

/// The registries a data pack's noise generator is made of, as folder names under `data/<ns>/worldgen`.
pub const REGISTRIES: [&str; 5] = [
    "density_function",
    "material_condition",
    "material_rule",
    "noise",
    "noise_settings",
];

/// `namespace:path`, `minecraft` by default.
#[must_use]
pub fn full_id(id: &str) -> String {
    if id.contains(':') {
        id.to_owned()
    } else {
        format!("minecraft:{id}")
    }
}

/// Everything one noise generator needs.
pub struct GeneratorTables {
    pub settings: &'static NoiseSettings,
    pub surface_rule: &'static MaterialRule,
    pub routers: &'static BaseNoiseRouters,
    /// `chunk_surface_level` for the surface rule, when it is not the upscale of the aquifer's surface level.
    pub surface_rule_level: Option<&'static BaseSurfaceEstimator>,
    /// The vein routers of the surface rule's `ore_vein` entries ([`MaterialRule::DensityOreVein`]).
    pub vein_routers: &'static [BaseVeinRouter],
    /// The noises the surface builder samples itself, where the pack overrides them (keyed by vanilla noise id).
    pub noise_overrides: Arc<HashMap<usize, &'static DoublePerlinNoiseParameters>>,
    /// Whether any document of the packs went into these tables; a built-in dimension without one keeps the generated
    /// tables.
    pub uses_pack: bool,
    /// A marker the surface rule writes where vanilla's leaves the position empty; cleared after carving.
    pub unmatched_block: Option<pumpkin_data::BlockStateId>,
    /// The world spawn search of the settings' `spawn_target`.
    pub spawn: Option<Arc<SpawnSearch>>,
}

/// Vanilla 26.4 `SpawnTargetPoint`s: ranges of any density functions, sampled at y 0.
pub struct SpawnSearch {
    /// The named functions, one router each.
    pub functions: Vec<BaseVeinRouter>,
    /// Per target point: `(function, quantized range)`.
    pub targets: Vec<Vec<(usize, Parameter)>>,
}

/// The worldgen documents of the enabled data packs.
pub struct PackWorldgen {
    /// `(registry, namespace:path)` to document.
    documents: BTreeMap<(&'static str, String), Value>,
    noises: Mutex<HashMap<String, &'static DoublePerlinNoiseParameters>>,
    tables: Mutex<HashMap<String, Arc<GeneratorTables>>>,
    /// Set when a pack document is read, cleared before each build (builds hold the `tables` lock).
    used: AtomicBool,
    /// Inline `generator.settings` of data pack dimensions by dimension id, as written.
    pub inline_dimension_settings: HashMap<String, Value>,
    /// The packs' biomes, features and carvers.
    pub content: content::Content,
}

static ACTIVE: RwLock<Option<Arc<PackWorldgen>>> = RwLock::new(None);

/// The tables of noise settings written inline in a generator (with or without data packs).
pub fn inline_tables(document: &Value) -> Option<Arc<GeneratorTables>> {
    let pack = active().unwrap_or_else(|| Arc::new(PackWorldgen::new(Vec::new())));
    match pack.tables_for_document(document) {
        Ok(tables) => Some(tables),
        Err(error) => {
            tracing::error!("Inline noise settings do not load: {error}");
            None
        }
    }
}

/// Sets (or clears) the documents the generators created from now on see. Called before the worlds are created.
pub fn install(pack: Option<PackWorldgen>) {
    for error in content::install(pack.as_ref().map(|pack| &pack.content)) {
        tracing::error!("Data pack worldgen: {error}");
    }
    *ACTIVE
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = pack.map(Arc::new);
}

#[must_use]
pub fn active() -> Option<Arc<PackWorldgen>> {
    ACTIVE
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
}

impl PackWorldgen {
    /// `documents`: `(registry, namespace:path, document)`, later entries replacing earlier ones (pack priority).
    #[must_use]
    pub fn new(documents: impl IntoIterator<Item = (&'static str, String, Value)>) -> Self {
        Self {
            documents: documents
                .into_iter()
                .map(|(registry, id, value)| ((registry, id), value))
                .collect(),
            noises: Mutex::default(),
            tables: Mutex::default(),
            used: AtomicBool::new(false),
            inline_dimension_settings: HashMap::new(),
            content: content::Content::default(),
        }
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.documents.is_empty()
            && self.inline_dimension_settings.is_empty()
            && self.content.is_empty()
    }

    /// Whether some vanilla document is replaced (or added under `minecraft:`), which can change built-in dimensions.
    #[must_use]
    pub fn overrides_vanilla(&self) -> bool {
        self.documents
            .keys()
            .any(|(_, id)| id.starts_with("minecraft:"))
    }

    /// The document of `registry` with `id`: the packs' or else vanilla's.
    #[must_use]
    pub fn document(&self, registry: &'static str, id: &str) -> Option<Value> {
        let id = full_id(id);
        if let Some(value) = self.documents.get(&(registry, id.clone())) {
            self.used.store(true, Ordering::Relaxed);
            return Some(value.clone());
        }
        let path = id.strip_prefix("minecraft:")?;
        serde_json::from_str(pumpkin_data::worldgen_json::get(registry, path)?).ok()
    }

    /// The tables of the `noise_settings` entry `id`.
    pub fn tables_for_id(&self, id: &str) -> Result<Arc<GeneratorTables>> {
        let id = full_id(id);
        let document = self
            .document("noise_settings", &id)
            .ok_or_else(|| format!("unknown noise settings {id}"))?;
        self.tables_cached(id, &document)
    }

    /// The tables of an inline `noise_settings` document.
    pub fn tables_for_document(&self, document: &Value) -> Result<Arc<GeneratorTables>> {
        self.tables_cached(document.to_string(), document)
    }

    fn tables_cached(&self, key: String, document: &Value) -> Result<Arc<GeneratorTables>> {
        let mut cache = self
            .tables
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(tables) = cache.get(&key) {
            return Ok(tables.clone());
        }
        self.used.store(false, Ordering::Relaxed);
        let mut tables = self.build(document)?;
        tables.uses_pack = self.used.load(Ordering::Relaxed) || !tables.noise_overrides.is_empty();
        let tables = Arc::new(tables);
        cache.insert(key, tables.clone());
        Ok(tables)
    }

    fn build(&self, document: &Value) -> Result<GeneratorTables> {
        let (routers, surface_rule_level) = router::routers(self, document)?;
        let material_rule = document
            .get("material_rule")
            .or_else(|| document.get("surface_rule"))
            .ok_or("noise settings without a material_rule")?;
        let rule::Rule {
            rule,
            vein_routers,
            default_block,
            clears_unmatched,
        } = rule::surface_rule(self, material_rule)?;

        let noise = document
            .get("noise")
            .ok_or("noise settings without `noise`")?;
        let number = |name: &str| {
            noise
                .get(name)
                .and_then(Value::as_i64)
                .ok_or_else(|| format!("noise.{name} is missing"))
        };
        let (min_y, height) = (number("min_y")?, number("height")?);
        if min_y % 16 != 0
            || height % 16 != 0
            || height <= 0
            || min_y < -2032
            || min_y + height > 2032
        {
            return Err(format!(
                "noise shape min_y {min_y} height {height} out of range"
            ));
        }
        // 26.4 expresses interpolation as `upscale` functions; these are only the generator's sampling steps
        let is_end_like = document
            .get("noise_router")
            .and_then(|router| router.get("erosion"))
            .and_then(Value::as_str)
            .is_some_and(|id| id.ends_with("end/islands"));
        let (size_horizontal, size_vertical) = if is_end_like { (2, 1) } else { (1, 2) };

        let sea_level = document
            .get("sea_level")
            .and_then(Value::as_i64)
            .unwrap_or(0) as i32;
        let flag = |name: &str| document.get(name).and_then(json_bool).unwrap_or(false);
        let default_fluid = block_state(
            document
                .get("default_fluid")
                .ok_or("noise settings without default_fluid")?,
        )?;
        let default_block = match document.get("default_block") {
            Some(value) => block_state(value)?,
            None => default_block,
        };
        let spawn = self.spawn_search(document)?;

        let settings = Box::leak(Box::new(NoiseSettings {
            aquifers_enabled: document.get("aquifers").is_some(),
            // the surface rule's own `ore_vein` entries replace the built-in vein generator
            ore_veins_enabled: false,
            legacy_random_source: flag("legacy_random_source"),
            sea_level,
            default_fluid,
            shape: GenerationShapeConfig {
                min_y: min_y as i16,
                height: height as u16,
                size_horizontal,
                size_vertical,
            },
            default_block,
            // the pack's targets name density functions: `spawn`
            spawn_target: &[],
        }));
        Ok(GeneratorTables {
            settings,
            surface_rule: rule,
            routers,
            surface_rule_level,
            vein_routers,
            noise_overrides: Arc::new(self.surface_noise_overrides()?),
            uses_pack: false,
            unmatched_block: clears_unmatched.then_some(rule::UNMATCHED.default_state.id),
            spawn,
        })
    }

    /// The parameters of noise `id`: the generated constant for a vanilla noise no pack replaces.
    fn noise(&self, id: &str) -> Result<&'static DoublePerlinNoiseParameters> {
        let id = full_id(id);
        if !self.documents.contains_key(&("noise", id.clone()))
            && let Some(path) = id.strip_prefix("minecraft:")
            && let Some(parameters) = DoublePerlinNoiseParameters::id_to_parameters(path)
        {
            return Ok(parameters);
        }
        if self.documents.contains_key(&("noise", id.clone())) {
            self.used.store(true, Ordering::Relaxed);
        }
        let mut noises = self
            .noises
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(parameters) = noises.get(&id) {
            return Ok(parameters);
        }
        let document = self
            .document("noise", &id)
            .ok_or_else(|| format!("unknown noise {id}"))?;
        // a replaced vanilla noise keeps its index: the nether biome noises are recognised by it
        let index = id
            .strip_prefix("minecraft:")
            .and_then(DoublePerlinNoiseParameters::id_to_parameters)
            .map_or(DoublePerlinNoiseParameters::COUNT + noises.len(), |p| p.id);
        let parameters = noise_parameters(&id, index, &document)?;
        noises.insert(id, parameters);
        Ok(parameters)
    }

    fn surface_noise_overrides(
        &self,
    ) -> Result<HashMap<usize, &'static DoublePerlinNoiseParameters>> {
        let mut overrides = HashMap::new();
        for (registry, id) in self.documents.keys() {
            if *registry == "noise"
                && let Some(path) = id.strip_prefix("minecraft:")
                && let Some(vanilla) = DoublePerlinNoiseParameters::id_to_parameters(path)
            {
                overrides.insert(vanilla.id, self.noise(id)?);
            }
        }
        Ok(overrides)
    }
}

/// Vanilla `NormalNoise.Parameters`.
fn noise_parameters(
    id: &str,
    index: usize,
    document: &Value,
) -> Result<&'static DoublePerlinNoiseParameters> {
    let base_octave = document
        .get("base_octave")
        .and_then(Value::as_i64)
        .filter(|octave| (-32..=32).contains(octave))
        .ok_or_else(|| format!("noise {id}: base_octave"))?;
    let octave_count = document
        .get("octave_count")
        .map_or(Some(1), Value::as_i64)
        .filter(|count| (1..=32).contains(count))
        .ok_or_else(|| format!("noise {id}: octave_count"))? as usize;
    let base_amplitude = document
        .get("base_amplitude")
        .map_or(Some(1.0), Value::as_f64)
        .ok_or_else(|| format!("noise {id}: base_amplitude"))?;
    let normalization = match document.get("normalize") {
        None => NoiseNormalization::Enabled,
        Some(value) => match (value.as_str(), json_bool(value)) {
            (Some("legacy"), _) => NoiseNormalization::Legacy,
            (Some("enabled"), _) | (_, Some(true)) => NoiseNormalization::Enabled,
            (Some("disabled"), _) | (_, Some(false)) => NoiseNormalization::Disabled,
            _ => return Err(format!("noise {id}: normalize")),
        },
    };
    let modifiers: Vec<f64> = match document
        .get("amplitude_modifiers")
        .and_then(Value::as_array)
    {
        Some(list) if !list.is_empty() => {
            if list.len() != octave_count {
                return Err(format!(
                    "noise {id}: amplitude_modifiers must have octave_count entries"
                ));
            }
            list.iter()
                .map(|v| {
                    v.as_f64()
                        .ok_or_else(|| format!("noise {id}: amplitude_modifiers"))
                })
                .collect::<Result<_>>()?
        }
        _ => vec![1.0; octave_count],
    };
    let hash = md5::compute(id.as_bytes());
    let (lo, hi) = hash.0.split_at(8);
    let word = |bytes: &[u8]| u64::from_be_bytes(bytes.try_into().unwrap_or_default());
    let mut parameters = DoublePerlinNoiseParameters::new(
        index,
        base_octave as i32,
        modifiers.leak(),
        word(lo),
        word(hi),
        java_string_hash(id),
    );
    parameters.shape = Some((base_amplitude, normalization));
    Ok(Box::leak(Box::new(parameters)))
}

/// Data pack documents that went through NBT carry booleans as numbers.
fn json_bool(value: &Value) -> Option<bool> {
    value.as_bool().or_else(|| value.as_i64().map(|i| i != 0))
}

/// Vanilla `BlockState.CODEC`: `"ns:block"` or `{id | Name, properties | Properties}`.
fn block_state(value: &Value) -> Result<&'static BlockState> {
    let name = value
        .as_str()
        .or_else(|| value.get("id").and_then(Value::as_str))
        .or_else(|| value.get("Name").and_then(Value::as_str))
        .ok_or_else(|| format!("not a block state: {value}"))?;
    let key = name.strip_prefix("minecraft:").unwrap_or(name);
    let block = Block::from_name(key)
        .or_else(|| Block::from_registry_key(key))
        .ok_or_else(|| format!("unknown block {name}"))?;
    let properties: Vec<Property> = value
        .get("properties")
        .or_else(|| value.get("Properties"))
        .and_then(Value::as_object)
        .map(|map| {
            map.iter()
                .filter_map(|(key, value)| Property::from_str_pair(key, value.as_str()?))
                .collect()
        })
        .unwrap_or_default();
    if properties.is_empty() {
        Ok(block.default_state)
    } else {
        Ok(BlockState::from_id(
            block.from_properties(&properties).to_state_id(block),
        ))
    }
}

impl PackWorldgen {
    fn spawn_search(&self, document: &Value) -> Result<Option<Arc<SpawnSearch>>> {
        let Some(points) = document.get("spawn_target").and_then(Value::as_array) else {
            return Ok(None);
        };
        // vanilla `Climate.quantizeCoord`
        let number = |v: &Value| (v.as_f64().unwrap_or(0.0) as f32 * 10000.0) as i64;
        let span = |value: &Value| match value {
            Value::Array(list) => Parameter::new(
                list.first().map_or(0, number),
                list.get(1).map_or(0, number),
            ),
            Value::Object(object) => Parameter::new(
                object.get("min").map_or(0, number),
                object.get("max").map_or(0, number),
            ),
            other => Parameter::new(number(other), number(other)),
        };
        let mut names = Vec::new();
        let mut functions = Vec::new();
        let mut targets = Vec::new();
        for point in points {
            let mut ranges = Vec::new();
            for (name, range) in point.as_object().into_iter().flatten() {
                let index = if let Some(index) = names.iter().position(|n| n == name) {
                    index
                } else {
                    functions.push(router::single_router(self, &Value::String(name.clone()))?);
                    names.push(name.clone());
                    names.len() - 1
                };
                ranges.push((index, span(range)));
            }
            targets.push(ranges);
        }
        Ok((!targets.is_empty()).then(|| Arc::new(SpawnSearch { functions, targets })))
    }
}

#[cfg(test)]
mod test;
