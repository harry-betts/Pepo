pub mod advancement_loader;
pub mod context_number;
pub mod context_provider_loader;
pub mod damage_type_loader;
pub mod dynamic_registry_loader;
pub mod dynamic_registry_manager;
pub mod enchantment_overlay;
pub mod function_loader;
pub mod item_modifier_loader;
pub mod loot_table_loader;
mod network_data;
pub mod pack_view;
pub mod predicate_loader;
pub mod recipe_loader;
pub mod registry_check;
pub mod slot_source_loader;
pub mod structure_loader;
pub mod tag_loader;
pub mod test_loader;
pub mod trade_loader;

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use tracing::info;

use pepo_data::damage::DamageType;
use pepo_data::registry::RegistryEntryData;
use pepo_nbt::tag::NbtTag;
use pepo_nbt::{NbtCompound, nbt_compress::read_gzip_compound_tag};
use pepo_protocol::codec::recipe::DynamicRecipe;
use pepo_util::loot_table::DynamicLootTable;
use pepo_util::text::TextComponent;

use crate::command::context::command_source::{CommandSource, ReturnValue};
use crate::server::Server;
use crate::server::recipe::RecipeManager;
use crate::world::loot::LootTableHandle;

use self::context_provider_loader::ContextProviderRegistry;
use self::damage_type_loader::{DamageTypeDefinition, DamageTypeEntry, DamageTypeRegistry};
use self::test_loader::{
    TestInstance, TestInstanceRegistry, load_test_instances_from_dir, to_registry_entry,
};
use self::trade_loader::{DynamicVillagerTradeSet, TradeRegistry};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KnownPackData {
    pub namespace: String,
    pub id: String,
    pub version: String,
}

#[derive(Clone, Debug)]
pub struct FunctionExecutionOutcome {
    pub executed_count: usize,
    /// Result reported to the command's result consumers: the value of the `return` of a single function, the
    /// sum over the functions that returned for a tag with several members, `None` if none returned.
    pub return_value: Option<ReturnValue>,
    /// Every function that ran, with the value it returned (`None` if it fell off the end).
    pub functions: Vec<(String, Option<ReturnValue>)>,
}

thread_local! {
    /// Commands run so far by the outermost function call on this thread (`max_command_sequence_length`).
    static FUNCTION_COMMAND_COUNT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Nested function frames that run on one thread before the next ones continue on a new big-stack thread.
const FUNCTION_STACK_HOP: usize = 16;
const FUNCTION_STACK_BYTES: usize = 64 * 1024 * 1024;
const DEFAULT_MAX_COMMAND_SEQUENCE_LENGTH: usize = 65_536;

/// `CommandSyntaxException.getMessage()`: the message plus ` at position N: ...context<--[HERE]` when it has a context.
fn brigadier_exception_message(
    error: &crate::command::errors::command_syntax_error::CommandSyntaxError,
) -> String {
    let message = error.message.clone().get_text();
    let Some(context) = &error.context else {
        return message;
    };
    let chars: Vec<char> = context.input.chars().collect();
    let cursor = context.cursor.min(chars.len());
    let start = cursor.saturating_sub(10);
    let mut shown = String::new();
    if cursor > 10 {
        shown.push_str("...");
    }
    shown.extend(&chars[start..cursor]);
    shown.push_str("<--[HERE]");
    format!("{message} at position {cursor}: {shown}")
}

fn function_command_limit(source: &CommandSource) -> usize {
    use pepo_data::game_rules::{GameRule, GameRuleValue};
    source
        .world
        .as_ref()
        .and_then(
            |world| match world.get_game_rule(&GameRule::MaxCommandSequenceLength) {
                GameRuleValue::Int(v) => Some(usize::try_from(v.max(1)).unwrap_or(usize::MAX)),
                GameRuleValue::Bool(_) => None,
            },
        )
        .unwrap_or(DEFAULT_MAX_COMMAND_SEQUENCE_LENGTH)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FunctionExecutionError {
    UnknownFunction(String),
    MissingMacroArguments {
        function: String,
    },
    MissingMacroArgument {
        function: String,
        argument: String,
    },
    /// A macro line that does not parse once its arguments are filled in.
    InvalidMacroCommand {
        function: String,
        command: String,
        message: String,
    },
}

impl std::fmt::Display for FunctionExecutionError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidMacroCommand {
                function,
                command,
                message,
            } => write!(
                formatter,
                "While instantiating macro {function}: Command '{command}' caused error: {message}"
            ),
            Self::UnknownFunction(name) => write!(formatter, "Unknown function: {name}"),
            Self::MissingMacroArguments { function } => {
                write!(formatter, "Missing arguments to function {function}")
            }
            Self::MissingMacroArgument { function, argument } => {
                write!(
                    formatter,
                    "Missing argument {argument} to function {function}"
                )
            }
        }
    }
}

impl FunctionExecutionError {
    #[must_use]
    pub fn function_name(&self) -> &str {
        match self {
            Self::UnknownFunction(name) => name,
            Self::MissingMacroArguments { function }
            | Self::MissingMacroArgument { function, .. }
            | Self::InvalidMacroCommand { function, .. } => function,
        }
    }

    #[must_use]
    pub fn message_component(&self) -> TextComponent {
        if let Self::UnknownFunction(name) = self {
            return TextComponent::text(name.clone());
        }
        let (key, arguments) = self.translation();
        TextComponent::translate_cross(
            key,
            key,
            arguments
                .into_iter()
                .map(TextComponent::text)
                .collect::<Vec<_>>(),
        )
    }

    #[must_use]
    pub fn translation(&self) -> (&'static str, Vec<String>) {
        match self {
            Self::UnknownFunction(name) => ("", vec![name.clone()]),
            Self::MissingMacroArguments { function } => (
                pepo_data::translation::java::COMMANDS_FUNCTION_ERROR_MISSING_ARGUMENTS,
                vec![function.clone()],
            ),
            Self::MissingMacroArgument { function, argument } => (
                pepo_data::translation::java::COMMANDS_FUNCTION_ERROR_MISSING_ARGUMENT,
                vec![function.clone(), argument.clone()],
            ),
            Self::InvalidMacroCommand {
                function,
                command,
                message,
            } => (
                pepo_data::translation::java::COMMANDS_FUNCTION_ERROR_PARSE,
                vec![function.clone(), command.clone(), message.clone()],
            ),
        }
    }
}

pub fn instantiate_function_macro_lines(
    function: &str,
    lines: &[String],
    arguments: Option<&NbtCompound>,
) -> Result<Vec<String>, FunctionExecutionError> {
    if lines.iter().any(|line| line.starts_with('$')) && arguments.is_none() {
        return Err(FunctionExecutionError::MissingMacroArguments {
            function: function.to_owned(),
        });
    }
    lines
        .iter()
        .map(|line| {
            if let Some(template) = line.strip_prefix('$') {
                let Some(arguments) = arguments else {
                    return Err(FunctionExecutionError::MissingMacroArguments {
                        function: function.to_owned(),
                    });
                };
                expand_function_macro_line(template, arguments).map_err(|argument| {
                    FunctionExecutionError::MissingMacroArgument {
                        function: function.to_owned(),
                        argument,
                    }
                })
            } else {
                Ok(line.clone())
            }
        })
        .collect()
}

#[derive(Clone, Debug)]
pub struct LoadedDatapack {
    pub id: String,
    pub name: String,
    pub description: String,
    pub pack_format: u32,
    pub root_path: PathBuf,
    /// `root_path` plus the applicable overlay directories, lowest priority first.
    pub data_roots: Vec<PathBuf>,
    /// Files shadowed by an overlay or blocked by a higher pack's filter.
    pub hidden_files: Arc<HashSet<PathBuf>>,
    pub recipe_count: usize,
    pub function_count: usize,
    pub known_packs: Vec<KnownPackData>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DatapackInfo {
    pub id: String,
    pub name: String,
    pub description: String,
    pub pack_format: u32,
    pub is_enabled: bool,
    pub recipe_count: usize,
    pub function_count: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DatapackEnablePosition {
    First,
    Last,
    Before(String),
    After(String),
}

pub struct DatapackManager {
    loaded_packs: RwLock<Vec<LoadedDatapack>>,
    functions: RwLock<HashMap<String, Arc<[String]>>>,
    function_tags: RwLock<HashMap<String, Vec<String>>>,
    test_instances: RwLock<TestInstanceRegistry>,
    context_int_providers: RwLock<ContextProviderRegistry>,
    context_float_providers: RwLock<ContextProviderRegistry>,
    damage_types: RwLock<DamageTypeRegistry>,
    loot_tables: RwLock<HashMap<String, Arc<DynamicLootTable>>>,
    dynamic_registries: RwLock<HashMap<String, HashMap<String, RegistryEntryData>>>,
    pub dynamic_registry_manager: Arc<dynamic_registry_manager::DynamicRegistryManager>,
    trade_registry: RwLock<TradeRegistry>,
    advancements: RwLock<HashMap<String, advancement_loader::DynamicAdvancementDefinition>>,
    predicates: RwLock<HashMap<String, serde_json::Value>>,
    item_modifiers: RwLock<HashMap<String, serde_json::Value>>,
    slot_sources: RwLock<HashMap<String, serde_json::Value>>,
    tags: RwLock<HashMap<String, HashMap<String, tag_loader::DynamicTagEntry>>>,
}

fn share_function_bodies(
    functions: HashMap<String, Vec<String>>,
) -> HashMap<String, Arc<[String]>> {
    functions
        .into_iter()
        .map(|(name, lines)| (name, lines.into()))
        .collect()
}

impl Default for DatapackManager {
    fn default() -> Self {
        Self::new()
    }
}

impl DatapackManager {
    #[must_use]
    pub fn new() -> Self {
        Self {
            loaded_packs: RwLock::new(Vec::new()),
            functions: RwLock::new(HashMap::new()),
            function_tags: RwLock::new(HashMap::new()),
            test_instances: RwLock::new(HashMap::new()),
            context_int_providers: RwLock::new(HashMap::new()),
            context_float_providers: RwLock::new(HashMap::new()),
            damage_types: RwLock::new(HashMap::new()),
            loot_tables: RwLock::new(HashMap::new()),
            dynamic_registries: RwLock::new(HashMap::new()),
            dynamic_registry_manager: Arc::new(
                dynamic_registry_manager::DynamicRegistryManager::new(
                    pepo_data::packet::CURRENT_MC_VERSION,
                ),
            ),
            trade_registry: RwLock::new(TradeRegistry::new()),
            advancements: RwLock::new(HashMap::new()),
            predicates: RwLock::new(HashMap::new()),
            item_modifiers: RwLock::new(HashMap::new()),
            slot_sources: RwLock::new(HashMap::new()),
            tags: RwLock::new(HashMap::new()),
        }
    }

    #[allow(clippy::too_many_lines)]
    pub fn load_all(
        &self,
        world_path: &Path,
        enabled_packs: &[String],
        recipe_manager: &RecipeManager,
    ) {
        let datapacks_dir = world_path.join("datapacks");
        structure_loader::clear_dynamic_worldgen_data();
        let mut loaded_packs_vec = Vec::new();
        let mut all_recipes: Vec<DynamicRecipe> = Vec::new();
        let mut all_functions: HashMap<String, Vec<String>> = HashMap::new();
        let mut all_function_tags: HashMap<String, Vec<String>> = HashMap::new();
        let mut all_test_instances: TestInstanceRegistry = HashMap::new();
        let mut all_context_int_providers: ContextProviderRegistry = HashMap::new();
        let mut all_context_float_providers: ContextProviderRegistry = HashMap::new();
        let mut all_damage_type_defs: HashMap<String, DamageTypeDefinition> = HashMap::new();
        let mut all_loot_tables: HashMap<String, Arc<DynamicLootTable>> = HashMap::new();

        // Embedded test instances are compile-time constants and always load,
        // so on-disk packs can override them by id.
        let embedded_count = test_loader::load_embedded_test_instances(&mut all_test_instances);
        if embedded_count > 0 {
            info!("Loaded {embedded_count} embedded test instance(s)");
        }
        let (embedded_ints, embedded_floats) =
            context_provider_loader::load_embedded_context_providers(
                &mut all_context_int_providers,
                &mut all_context_float_providers,
            );
        if embedded_ints > 0 || embedded_floats > 0 {
            info!(
                "Loaded {embedded_ints} int and {embedded_floats} float embedded context provider(s)"
            );
        }
        let mut all_dynamic_registries: HashMap<String, HashMap<String, RegistryEntryData>> =
            HashMap::new();
        let mut all_trade_registry = TradeRegistry::new();
        let mut all_advancements: HashMap<
            String,
            advancement_loader::DynamicAdvancementDefinition,
        > = HashMap::new();
        let mut all_predicates: HashMap<String, serde_json::Value> = HashMap::new();
        let mut all_item_modifiers: HashMap<String, serde_json::Value> = HashMap::new();
        let mut all_slot_sources: HashMap<String, serde_json::Value> = HashMap::new();
        let mut all_tags: HashMap<String, HashMap<String, tag_loader::DynamicTagEntry>> =
            HashMap::new();

        let mut acc = PackContentAccumulators {
            recipes: &mut all_recipes,
            functions: &mut all_functions,
            function_tags: &mut all_function_tags,
            test_instances: &mut all_test_instances,
            damage_types: &mut all_damage_type_defs,
            context_int_providers: &mut all_context_int_providers,
            context_float_providers: &mut all_context_float_providers,
            loot_tables: &mut all_loot_tables,
            dynamic_registries: &mut all_dynamic_registries,
            trade_registry: &mut all_trade_registry,
            advancements: &mut all_advancements,
            predicates: &mut all_predicates,
            item_modifiers: &mut all_item_modifiers,
            slot_sources: &mut all_slot_sources,
            tags: &mut all_tags,
        };

        load_selected_packs(
            &datapacks_dir,
            enabled_packs,
            &mut acc,
            &mut loaded_packs_vec,
        );

        let damage_type_registry = build_damage_type_registry(all_damage_type_defs);

        recipe_manager.set_recipes(override_recipes(all_recipes));
        *self
            .loaded_packs
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = loaded_packs_vec;
        let all_functions = share_function_bodies(all_functions);
        *self
            .functions
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = all_functions;
        *self
            .function_tags
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = all_function_tags;
        *self
            .test_instances
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = all_test_instances;
        *self
            .context_int_providers
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = all_context_int_providers;
        *self
            .context_float_providers
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = all_context_float_providers;
        for (id, entry) in &damage_type_registry {
            all_dynamic_registries
                .entry("minecraft:damage_type".to_string())
                .or_default()
                .insert(id.clone(), entry.to_registry_entry());
        }
        self.dynamic_registry_manager
            .apply_custom_registries(&all_dynamic_registries);

        *self
            .damage_types
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = damage_type_registry;
        *self
            .loot_tables
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = all_loot_tables;
        enchantment_overlay::declare(&all_dynamic_registries);
        *self
            .dynamic_registries
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = all_dynamic_registries;

        *self
            .trade_registry
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = all_trade_registry;
        crate::entity::player::advancement::install_dynamic_advancements(&all_advancements);
        *self
            .advancements
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = all_advancements;
        *self
            .predicates
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = all_predicates;
        *self
            .item_modifiers
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = all_item_modifiers;
        *self
            .slot_sources
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = all_slot_sources;
        *self
            .tags
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = all_tags;
        self.install_tag_overlay();
        // the enchantments with new ids need the tags (supported items, exclusive sets) resolved
        let registry_order = self
            .dynamic_registry_manager
            .get_all_entry_ids("minecraft:enchantment");
        enchantment_overlay::install(
            &self
                .dynamic_registries
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
            &registry_order,
        );
    }

    /// Resolves the data pack tags (nested `#tag` references flattened, optional unknown ids dropped) into the
    /// `pepo_data::dynamic_tags` overlay consulted by `get_tag_values`/`get_tag_ids` and by every compiled-in
    /// `Tag` constant. A pack file for a tag the build already has (`minecraft:` or `c:`) extends it, or replaces
    /// it with `"replace": true`; built-in tags that include a changed tag are re-flattened from the unflattened
    /// definitions in `pepo_data::tag::TAG_REFS`.
    #[expect(
        clippy::too_many_lines,
        reason = "one flat sequence that follows vanilla's source"
    )]
    fn install_tag_overlay(&self) {
        use pepo_data::tag::RegistryKey;

        struct Ctx<'a> {
            key: RegistryKey,
            pack: &'a HashMap<String, tag_loader::DynamicTagEntry>,
            refs: HashMap<&'static str, &'static [&'static str]>,
            memo: HashMap<String, (Vec<String>, bool)>,
        }

        fn normalise(id: &str) -> String {
            if id.contains(':') {
                id.to_owned()
            } else {
                format!("minecraft:{id}")
            }
        }

        fn resolve(ctx: &mut Ctx, id: &str, visiting: &mut Vec<String>) -> (Vec<String>, bool) {
            if let Some(done) = ctx.memo.get(id) {
                return done.clone();
            }
            if visiting.iter().any(|v| v == id) {
                return (Vec::new(), false);
            }
            visiting.push(id.to_owned());
            // Raw definition: the built-in one (kept with its `#` references), then the packs' values.
            let mut raw: Vec<String> = Vec::new();
            let pack_entry = ctx.pack.get(id);
            if !pack_entry.is_some_and(|e| e.replace) {
                if let Some(refs) = ctx.refs.get(id) {
                    raw.extend(refs.iter().map(|v| (*v).to_owned()));
                } else if let Some(names) = pepo_data::tag::get_latest_map(ctx.key)
                    .get(id)
                    .map(|t| t.static_names)
                {
                    raw.extend(names.iter().map(|n| (*n).to_owned()));
                }
            }
            let mut touched = pack_entry.is_some();
            if let Some(e) = pack_entry {
                raw.extend(e.values.iter().cloned());
            }
            let mut out: Vec<String> = Vec::new();
            for value in raw {
                if let Some(nested) = value.strip_prefix('#') {
                    let (names, t) = resolve(ctx, &normalise(nested), visiting);
                    touched |= t;
                    for n in names {
                        if !out.contains(&n) {
                            out.push(n);
                        }
                    }
                } else {
                    let name = value
                        .strip_prefix("minecraft:")
                        .unwrap_or(&value)
                        .to_owned();
                    if !out.contains(&name) {
                        out.push(name);
                    }
                }
            }
            visiting.pop();
            ctx.memo.insert(id.to_owned(), (out.clone(), touched));
            (out, touched)
        }

        // Numeric ids of registries without a runtime name lookup: the compiled-in tags of the registry list
        // names and ids side by side when every member resolved.
        fn static_name_ids(key: RegistryKey) -> HashMap<&'static str, u16> {
            let mut map = HashMap::new();
            for tag in pepo_data::tag::get_latest_map(key).values() {
                if tag.static_names.len() == tag.static_ids.len() {
                    for (n, i) in tag.static_names.iter().zip(tag.static_ids) {
                        map.insert(*n, *i);
                    }
                }
            }
            map
        }

        if crate::parity_trace() {
            crate::trace_line(format_args!("[PARITY_TRACE tag_overlay] install start"));
        }
        let guard = self
            .tags
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut installs: Vec<(RegistryKey, String, Vec<String>, Vec<u16>)> = Vec::new();
        for (category, cat) in guard.iter() {
            let Some(key) = RegistryKey::from_string(category) else {
                continue;
            };
            let mut ctx = Ctx {
                key,
                pack: cat,
                refs: pepo_data::tag::TAG_REFS
                    .iter()
                    .filter(|(k, _, _)| *k == key)
                    .map(|(_, id, values)| (*id, *values))
                    .collect(),
                memo: HashMap::new(),
            };
            let fallback_ids = match key {
                RegistryKey::Block
                | RegistryKey::Item
                | RegistryKey::EntityType
                | RegistryKey::Fluid
                | RegistryKey::Potion => HashMap::new(),
                _ => static_name_ids(key),
            };
            let mut candidates: Vec<String> = cat.keys().cloned().collect();
            candidates.extend(ctx.refs.keys().map(|id| (*id).to_owned()));
            candidates.sort();
            candidates.dedup();
            for id in candidates {
                let (names, touched) = resolve(&mut ctx, &id, &mut Vec::new());
                if !touched {
                    continue;
                }
                let mut ids: Vec<u16> = Vec::new();
                let mut kept = Vec::new();
                for name in names {
                    let numeric = match key {
                        RegistryKey::Block => {
                            pepo_data::Block::from_name(&name).map(|b| b.id.as_u16())
                        }
                        RegistryKey::Item => {
                            pepo_data::item::Item::from_registry_key(&name).map(|i| i.id)
                        }
                        RegistryKey::EntityType => {
                            pepo_data::entity::EntityType::from_name(&name).map(|e| e.id)
                        }
                        RegistryKey::Fluid => {
                            pepo_data::fluid::Fluid::from_registry_key(&name).map(|f| f.id)
                        }
                        RegistryKey::Potion => {
                            pepo_data::potion::Potion::from_name(&name).map(|p| u16::from(p.id))
                        }
                        RegistryKey::Enchantment => {
                            fallback_ids.get(name.as_str()).copied().or_else(|| {
                                pepo_data::dynamic_enchantments::declared_id(&name).map(u16::from)
                            })
                        }
                        // a data pack's own biomes are in the biome registry, not in compiled-in tags
                        RegistryKey::WorldgenBiome => {
                            fallback_ids.get(name.as_str()).copied().or_else(|| {
                                pepo_data::chunk::Biome::from_name(&name).map(|b| u16::from(b.id))
                            })
                        }
                        _ => fallback_ids.get(name.as_str()).copied(),
                    };
                    let numeric_registry = matches!(
                        key,
                        RegistryKey::Block
                            | RegistryKey::Item
                            | RegistryKey::EntityType
                            | RegistryKey::Fluid
                            | RegistryKey::Potion
                    );
                    if numeric_registry && numeric.is_none() {
                        continue;
                    }
                    if let Some(n) = numeric {
                        ids.push(n);
                    }
                    kept.push(name);
                }
                if key == RegistryKey::Fluid {
                    // Pepo still tells the flowing fluids apart (26.4 merged them into `water` / `lava`).
                    for (still, flowing) in [("water", "flowing_water"), ("lava", "flowing_lava")] {
                        let id_of =
                            |n: &str| pepo_data::fluid::Fluid::from_registry_key(n).map(|f| f.id);
                        if let (Some(s), Some(f)) = (id_of(still), id_of(flowing))
                            && ids.contains(&s)
                            && !ids.contains(&f)
                        {
                            ids.push(f);
                        }
                    }
                }
                ids.sort_unstable();
                ids.dedup();
                if crate::parity_trace() {
                    crate::trace_line(format_args!(
                        "[PARITY_TRACE tag_overlay] {category}/{id}: names={kept:?} ids={ids:?}"
                    ));
                }
                installs.push((key, id, kept, ids));
            }
        }
        drop(guard);
        pepo_data::dynamic_tags::install(installs);
    }

    #[must_use]
    pub fn get_predicate(&self, id: &str) -> Option<serde_json::Value> {
        let guard = self
            .predicates
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let full_id = if id.contains(':') {
            id.to_string()
        } else {
            format!("minecraft:{id}")
        };
        guard
            .get(&full_id)
            .or_else(|| guard.get(id))
            .cloned()
            .or_else(|| {
                pepo_data::loot_table::get_loot_predicate(&full_id)
                    .or_else(|| pepo_data::loot_table::get_loot_predicate(id))
                    .cloned()
            })
    }

    #[must_use]
    pub fn get_predicate_ids(&self) -> Vec<String> {
        let guard = self
            .predicates
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut names: Vec<_> = guard.keys().cloned().collect();
        names.sort_unstable();
        names
    }

    #[must_use]
    pub fn get_item_modifier(&self, id: &str) -> Option<serde_json::Value> {
        let guard = self
            .item_modifiers
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let full_id = if id.contains(':') {
            id.to_string()
        } else {
            format!("minecraft:{id}")
        };
        guard.get(&full_id).or_else(|| guard.get(id)).cloned()
    }

    #[must_use]
    pub fn get_item_modifier_ids(&self) -> Vec<String> {
        let guard = self
            .item_modifiers
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut names: Vec<_> = guard.keys().cloned().collect();
        names.sort_unstable();
        names
    }

    #[must_use]
    pub fn get_slot_source(&self, id: &str) -> Option<serde_json::Value> {
        let guard = self
            .slot_sources
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let full_id = if id.contains(':') {
            id.to_string()
        } else {
            format!("minecraft:{id}")
        };
        guard.get(&full_id).or_else(|| guard.get(id)).cloned()
    }

    #[must_use]
    pub fn get_slot_source_ids(&self) -> Vec<String> {
        let guard = self
            .slot_sources
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut names: Vec<_> = guard.keys().cloned().collect();
        names.sort_unstable();
        names
    }

    #[must_use]
    pub fn get_tag_values(&self, category: &str, tag_id: &str) -> Option<Vec<String>> {
        let guard = self
            .tags
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let cat_map = guard.get(category)?;
        let full_id = if tag_id.contains(':') {
            tag_id.to_string()
        } else {
            format!("minecraft:{tag_id}")
        };
        cat_map
            .get(&full_id)
            .or_else(|| cat_map.get(tag_id))
            .map(|e| e.values.clone())
    }

    #[must_use]
    pub fn get_tags_for_category(&self, category: &str) -> HashMap<String, Vec<String>> {
        let guard = self
            .tags
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.get(category).map_or_else(HashMap::new, |cat_map| {
            cat_map
                .iter()
                .map(|(k, v)| (k.clone(), v.values.clone()))
                .collect()
        })
    }

    pub fn get_advancement(
        &self,
        id: &str,
    ) -> Option<advancement_loader::DynamicAdvancementDefinition> {
        self.advancements
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(id)
            .cloned()
    }

    pub fn get_advancement_ids(&self) -> Vec<String> {
        self.advancements
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .keys()
            .cloned()
            .collect()
    }

    pub fn get_loaded_packs(&self) -> Vec<LoadedDatapack> {
        self.loaded_packs
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    pub fn get_functions(&self) -> HashMap<String, Vec<String>> {
        self.functions
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .map(|(name, lines)| (name.clone(), lines.to_vec()))
            .collect()
    }

    pub fn get_test_instance(&self, name: &str) -> Option<TestInstance> {
        self.test_instances
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(name)
            .cloned()
    }

    pub fn get_test_instance_names(&self) -> Vec<String> {
        let test_instances = self
            .test_instances
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut names: Vec<_> = test_instances.keys().cloned().collect();
        names.sort_unstable();
        names
    }

    #[must_use]
    pub fn get_context_int_provider(&self, id: &str) -> Option<NbtTag> {
        self.context_int_providers
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(id)
            .cloned()
    }

    #[must_use]
    pub fn get_context_float_provider(&self, id: &str) -> Option<NbtTag> {
        self.context_float_providers
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(id)
            .cloned()
    }

    #[must_use]
    pub fn get_context_int_provider_names(&self) -> Vec<String> {
        let providers = self
            .context_int_providers
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut names: Vec<_> = providers.keys().cloned().collect();
        names.sort_unstable();
        names
    }

    #[must_use]
    pub fn get_context_float_provider_names(&self) -> Vec<String> {
        let providers = self
            .context_float_providers
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut names: Vec<_> = providers.keys().cloned().collect();
        names.sort_unstable();
        names
    }

    pub fn insert_context_int_provider(&self, id: String, tag: NbtTag) {
        self.context_int_providers
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(id, tag);
    }

    pub fn insert_context_float_provider(&self, id: String, tag: NbtTag) {
        self.context_float_providers
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(id, tag);
    }

    #[must_use]
    pub fn get_loot_table(&self, key: &str) -> Option<LootTableHandle> {
        let full_key = if key.contains(':') {
            key.to_string()
        } else {
            format!("minecraft:{key}")
        };

        let guard = self
            .loot_tables
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);

        if let Some(table) = guard.get(&full_key).or_else(|| guard.get(key)) {
            return Some(LootTableHandle::Dynamic(table.clone()));
        }

        pepo_data::loot_table::get_loot_table(key)
            .or_else(|| pepo_data::loot_table::get_loot_table(&full_key))
            .map(LootTableHandle::Static)
    }

    #[must_use]
    pub fn get_loot_table_names(&self) -> Vec<String> {
        let guard = self
            .loot_tables
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut names: Vec<_> = guard.keys().cloned().collect();
        names.sort_unstable();
        names
    }

    pub fn insert_loot_table(&self, key: String, table: Arc<DynamicLootTable>) {
        self.loot_tables
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(key, table);
    }

    #[must_use]
    pub fn get_damage_type(&self, id: &str) -> Option<DamageType> {
        let guard = self
            .damage_types
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let full_id = if id.contains(':') {
            id.to_string()
        } else {
            format!("minecraft:{id}")
        };
        guard
            .get(&full_id)
            .or_else(|| guard.get(id))
            .map(|e| e.damage_type)
    }

    #[must_use]
    pub fn get_damage_type_names(&self) -> Vec<String> {
        let guard = self
            .damage_types
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut names: Vec<_> = guard.keys().cloned().collect();
        names.sort_unstable();
        names
    }

    #[must_use]
    pub fn get_damage_type_registry_map(&self) -> HashMap<String, DamageTypeEntry> {
        self.damage_types
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    #[must_use]
    pub fn get_all_damage_type_registry_entries(&self) -> Vec<RegistryEntryData> {
        let guard = self
            .damage_types
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut entries: Vec<RegistryEntryData> = guard
            .values()
            .map(DamageTypeEntry::to_registry_entry)
            .collect();
        entries.sort_by(|a, b| a.entry_id.cmp(&b.entry_id));
        entries
    }

    #[must_use]
    pub fn merge_damage_type_entries(
        &self,
        vanilla_entries: &[RegistryEntryData],
    ) -> Vec<RegistryEntryData> {
        let guard = self
            .damage_types
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        merge_damage_type_entries(vanilla_entries, &guard)
    }

    #[must_use]
    pub fn merge_registry_entries(
        &self,
        registry_id: &str,
        vanilla_entries: &[RegistryEntryData],
    ) -> Vec<RegistryEntryData> {
        let guard = self
            .dynamic_registries
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let custom = guard
            .get(registry_id)
            .or_else(|| guard.get(&format!("minecraft:{registry_id}")))
            .or_else(|| {
                registry_id
                    .strip_prefix("minecraft:")
                    .and_then(|r| guard.get(r))
            });
        custom.map_or_else(
            || vanilla_entries.iter().map(clone_registry_entry).collect(),
            |custom| {
                dynamic_registry_loader::merge_dynamic_registry_entries(vanilla_entries, custom)
            },
        )
    }

    #[must_use]
    pub fn get_custom_registry_entry(
        &self,
        registry_id: &str,
        entry_id: &str,
    ) -> Option<RegistryEntryData> {
        let guard = self
            .dynamic_registries
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let custom_map = guard
            .get(registry_id)
            .or_else(|| guard.get(&format!("minecraft:{registry_id}")))
            .or_else(|| {
                registry_id
                    .strip_prefix("minecraft:")
                    .and_then(|r| guard.get(r))
            })?;
        custom_map.get(entry_id).map(clone_registry_entry)
    }

    #[must_use]
    pub fn get_custom_registry_entries(&self, registry_id: &str) -> Vec<RegistryEntryData> {
        let guard = self
            .dynamic_registries
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let custom_map = guard
            .get(registry_id)
            .or_else(|| guard.get(&format!("minecraft:{registry_id}")))
            .or_else(|| {
                registry_id
                    .strip_prefix("minecraft:")
                    .and_then(|r| guard.get(r))
            });
        custom_map.map_or_else(Vec::new, |entries| {
            let mut list: Vec<_> = entries.values().map(clone_registry_entry).collect();
            list.sort_by(|a, b| a.entry_id.cmp(&b.entry_id));
            list
        })
    }

    #[must_use]
    pub fn get_dynamic_registry_ids(&self) -> Vec<String> {
        let guard = self
            .dynamic_registries
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut ids: Vec<_> = guard.keys().cloned().collect();
        ids.sort();
        ids
    }

    #[must_use]
    pub fn get_dynamic_registry_raw_id(&self, registry_id: &str, entry_id: &str) -> Option<u32> {
        self.dynamic_registry_manager
            .get_raw_id(registry_id, entry_id)
    }

    #[must_use]
    pub fn get_dynamic_registry_entry_id(&self, registry_id: &str, raw_id: u32) -> Option<String> {
        self.dynamic_registry_manager
            .get_entry_id(registry_id, raw_id)
    }

    #[must_use]
    pub fn get_dynamic_registry_entry_data(
        &self,
        registry_id: &str,
        entry_id: &str,
    ) -> Option<Box<[u8]>> {
        self.dynamic_registry_manager
            .get_entry_data(registry_id, entry_id)
    }

    #[must_use]
    pub fn get_dynamic_registry_entries(&self, registry_id: &str) -> Vec<RegistryEntryData> {
        self.dynamic_registry_manager
            .get_registry_entries(registry_id)
    }

    #[must_use]
    pub fn has_dynamic_registry_entry(&self, registry_id: &str, entry_id: &str) -> bool {
        self.dynamic_registry_manager
            .contains_entry(registry_id, entry_id)
    }

    #[must_use]
    pub fn get_all_synced_registries(&self) -> Vec<pepo_data::registry::Registry> {
        self.dynamic_registry_manager.get_synced_registries()
    }

    #[must_use]
    pub fn is_in_tag(&self, category: &str, tag_id: &str, entry_id: &str) -> bool {
        let guard = self
            .tags
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let category = category.strip_prefix("minecraft:").unwrap_or(category);
        if let Some(cat_tags) = guard.get(category) {
            let tag_id = tag_id.strip_prefix('#').unwrap_or(tag_id);
            let full_tag = if tag_id.contains(':') {
                tag_id.to_string()
            } else {
                format!("minecraft:{tag_id}")
            };
            if let Some(tag_entry) = cat_tags.get(&full_tag).or_else(|| cat_tags.get(tag_id)) {
                let full_entry = if entry_id.contains(':') {
                    entry_id.to_string()
                } else {
                    format!("minecraft:{entry_id}")
                };
                return tag_entry
                    .values
                    .iter()
                    .any(|v| v == &full_entry || v == entry_id);
            }
        }
        false
    }

    #[must_use]
    pub fn get_tag_entries(&self, category: &str, tag_id: &str) -> Option<Vec<String>> {
        let guard = self
            .tags
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let category = category.strip_prefix("minecraft:").unwrap_or(category);
        let cat_tags = guard.get(category)?;
        let tag_id = tag_id.strip_prefix('#').unwrap_or(tag_id);
        let full_tag = if tag_id.contains(':') {
            tag_id.to_string()
        } else {
            format!("minecraft:{tag_id}")
        };
        let tag_entry = cat_tags.get(&full_tag).or_else(|| cat_tags.get(tag_id))?;
        Some(tag_entry.values.clone())
    }

    #[must_use]
    pub fn get_villager_trade_set(
        &self,
        profession: &str,
        level: i32,
    ) -> Option<DynamicVillagerTradeSet> {
        let registry = self
            .trade_registry
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        registry.get_villager_trade_set(profession, level)
    }

    #[must_use]
    pub fn get_wandering_trader_trade_set(&self, tier: &str) -> Option<DynamicVillagerTradeSet> {
        let registry = self
            .trade_registry
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        registry.get_wandering_trader_trade_set(tier)
    }

    #[must_use]
    pub fn get_trade_set(&self, key: &str) -> Option<DynamicVillagerTradeSet> {
        let registry = self
            .trade_registry
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        registry.resolve_trade_set(key)
    }

    /// Returns datapack test instances in the protocol's synced-registry entry format.
    /// The vanilla Test Instance Block renderer resolves required/padding/base rotation
    /// through this registry using the controller's `data.test` resource key.
    pub fn get_test_instance_registry_entries(&self) -> Vec<RegistryEntryData> {
        let test_instances = self
            .test_instances
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut entries: Vec<_> = test_instances
            .iter()
            .map(|(id, instance)| to_registry_entry(id.clone(), instance))
            .collect();
        entries.sort_unstable_by(|left, right| left.entry_id.cmp(&right.entry_id));
        entries
    }

    /// Returns the list of known packs for client configuration / pack synchronization,
    /// matching vanilla's `server.getResourceManager().listPacks().flatMap(p -> p.location().knownPackInfo().stream())`.
    pub fn get_known_packs<'a>(
        &self,
        server: &Server,
        server_version: &'a str,
        loaded_packs: &'a [LoadedDatapack],
    ) -> Vec<pepo_protocol::KnownPack<'a>> {
        use pepo_protocol::KnownPack;

        let mut known_packs = Vec::new();

        // 1. Primary vanilla core pack
        known_packs.push(KnownPack {
            namespace: "minecraft",
            id: "core",
            version: server_version,
        });

        // 2. Built-in feature packs that are enabled
        let enabled_packs = Self::get_enabled_packs(server);
        for pack_name in &enabled_packs {
            let id: &'static str = match pack_name.as_str() {
                "trade_rebalance" => "trade_rebalance",
                "minecart_improvements" => "minecart_improvements",
                "redstone_experiments" => "redstone_experiments",
                "bundle" => "bundle",
                _ => continue,
            };
            let pack = KnownPack {
                namespace: "minecraft",
                id,
                version: server_version,
            };
            if !known_packs
                .iter()
                .any(|p| p.namespace == pack.namespace && p.id == pack.id)
            {
                known_packs.push(pack);
            }
        }

        // 3. Loaded packs with known_pack info from pack.mcmeta
        for pack in loaded_packs {
            for kp in &pack.known_packs {
                let p = KnownPack {
                    namespace: &kp.namespace,
                    id: &kp.id,
                    version: &kp.version,
                };
                if !known_packs.iter().any(|existing| {
                    existing.namespace == p.namespace
                        && existing.id == p.id
                        && existing.version == p.version
                }) {
                    known_packs.push(p);
                }
            }
        }

        known_packs
    }

    /// Returns the enabled world feature flags (e.g. `minecraft:vanilla`, `minecraft:trade_rebalance`,
    /// `minecraft:minecart_improvements`, `minecraft:redstone_experiments`, `minecraft:bundle`).
    #[must_use]
    pub fn get_enabled_features(&self, server: &Server) -> Vec<&'static str> {
        let enabled_packs = Self::get_enabled_packs(server);
        Self::resolve_enabled_features(&enabled_packs)
    }

    /// Resolves enabled feature flag names given a list of enabled pack names.
    #[must_use]
    pub fn resolve_enabled_features(enabled_packs: &[String]) -> Vec<&'static str> {
        let mut features = vec!["minecraft:vanilla"];

        for pack_name in enabled_packs {
            let feature: &'static str = match pack_name.as_str() {
                "trade_rebalance" | "file/trade_rebalance" => "minecraft:trade_rebalance",
                "minecart_improvements" | "file/minecart_improvements" => {
                    "minecraft:minecart_improvements"
                }
                "redstone_experiments" | "file/redstone_experiments" => {
                    "minecraft:redstone_experiments"
                }
                "bundle" | "file/bundle" => "minecraft:bundle",
                _ => {
                    if let Some(stripped) = pack_name.strip_prefix("file/") {
                        match stripped {
                            "trade_rebalance" => "minecraft:trade_rebalance",
                            "minecart_improvements" => "minecraft:minecart_improvements",
                            "redstone_experiments" => "minecraft:redstone_experiments",
                            "bundle" => "minecraft:bundle",
                            _ => continue,
                        }
                    } else {
                        continue;
                    }
                }
            };
            if !features.contains(&feature) {
                features.push(feature);
            }
        }

        features
    }

    #[must_use]
    pub fn is_feature_enabled(&self, server: &Server, feature: &str) -> bool {
        self.get_enabled_features(server).contains(&feature)
    }

    /// Loads a Java Edition structure NBT from the currently enabled datapacks.
    ///
    /// Structure identifiers are resource locations such as
    /// `minecraft:village/plains/houses/plains_small_house_1`. Both the current
    /// `structure` directory and the legacy `structures` directory are checked.
    pub async fn load_structure(&self, resource_location: &str) -> Result<NbtCompound, String> {
        let (namespace, path) = parse_structure_resource_location(resource_location)?;

        let nbt_path = {
            let loaded_packs = self
                .loaded_packs
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner);

            let mut nbt_path = None;

            // Runtime datapacks override embedded resources.
            'packs: for pack in loaded_packs.iter().rev() {
                for root in pack.data_roots.iter().rev() {
                    for structure_dir in ["structure", "structures"] {
                        let candidate = root
                            .join("data")
                            .join(namespace)
                            .join(structure_dir)
                            .join(format!("{path}.nbt"));

                        if candidate.is_file() && !pack.hidden_files.contains(&candidate) {
                            nbt_path = Some(candidate);
                            break 'packs;
                        }
                    }
                }
            }

            nbt_path
        };

        if let Some(nbt_path) = nbt_path {
            let display_path = nbt_path.display().to_string();

            return tokio::task::spawn_blocking(move || {
                let file = fs::File::open(&nbt_path).map_err(|error| {
                    format!("Failed to open structure '{display_path}': {error}")
                })?;

                read_gzip_compound_tag(file)
                    .map_err(|error| format!("Failed to parse structure '{display_path}': {error}"))
            })
            .await
            .map_err(|error| format!("Structure loader task failed: {error}"))?;
        }

        // Fall back to compile-time embedded structures.
        let structure_id = format!("{namespace}:{path}");

        if let Some(template) =
            pepo_world::generation::structure::template::get_template(&structure_id)
        {
            return Ok(template.save());
        }

        Err(format!(
            "Structure '{resource_location}' was not found in any enabled datapack or embedded resources"
        ))
    }

    pub fn get_function_names(&self) -> Vec<String> {
        let fns = self
            .functions
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let tags = self
            .function_tags
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut names = Vec::with_capacity(fns.len() + tags.len());
        names.extend(fns.keys().cloned());
        for tag in tags.keys() {
            names.push(format!("#{tag}"));
        }
        names
    }

    pub fn execute_function(
        &self,
        server: &Arc<Server>,
        source: &CommandSource,
        name: &str,
    ) -> Result<usize, String> {
        self.execute_function_with_outcome(server, source, name)
            .map_err(|error| error.to_string())
            .map(|outcome| outcome.executed_count)
    }

    pub fn execute_function_with_outcome(
        &self,
        server: &Arc<Server>,
        source: &CommandSource,
        name: &str,
    ) -> Result<FunctionExecutionOutcome, FunctionExecutionError> {
        // The body's commands must not report into the caller's `execute store` consumers (vanilla clears them).
        let body_source = source.for_function_body();
        self.visit_function_lines(name, source, None, |line| {
            server
                .command_dispatcher
                .load()
                .handle_command(&body_source, line);
        })
    }

    /// Runs a function with macro arguments: lines starting with `$` have every `$(key)` replaced by the
    /// matching argument (numbers as their text, strings unquoted) before being run; a macro line with a
    /// missing key rejects the function invocation.
    pub fn execute_function_with_arguments(
        &self,
        server: &Arc<Server>,
        source: &CommandSource,
        name: &str,
        arguments: &pepo_nbt::compound::NbtCompound,
    ) -> Result<usize, String> {
        self.execute_function_with_arguments_outcome(server, source, name, arguments)
            .map_err(|error| error.to_string())
            .map(|outcome| outcome.executed_count)
    }

    pub fn execute_function_with_arguments_outcome(
        &self,
        server: &Arc<Server>,
        source: &CommandSource,
        name: &str,
        arguments: &pepo_nbt::compound::NbtCompound,
    ) -> Result<FunctionExecutionOutcome, FunctionExecutionError> {
        let body_source = source.for_function_body();
        self.visit_function_lines(name, source, Some(arguments), |line| {
            server
                .command_dispatcher
                .load()
                .handle_command(&body_source, line);
        })
    }

    /// The ids of the functions `name` (a function or `#tag`) resolves to; members of a tag that do not exist are
    /// skipped, like in vanilla's `FunctionArgument.getFunctionCollection`.
    pub fn resolve_function_ids(&self, name: &str) -> Result<Vec<String>, FunctionExecutionError> {
        let all_fns = self
            .functions
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(tag_name) = name.strip_prefix('#') {
            let tags = self
                .function_tags
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let Some(members) = tags.get(tag_name) else {
                return Err(FunctionExecutionError::UnknownFunction(format!(
                    "#{tag_name}"
                )));
            };
            Ok(members
                .iter()
                .filter(|id| all_fns.contains_key(*id))
                .cloned()
                .collect())
        } else if all_fns.contains_key(name) {
            Ok(vec![name.to_owned()])
        } else {
            Err(FunctionExecutionError::UnknownFunction(name.to_owned()))
        }
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one flat sequence that follows vanilla's source"
    )]
    fn visit_function_lines(
        &self,
        name: &str,
        source: &CommandSource,
        macro_arguments: Option<&pepo_nbt::compound::NbtCompound>,
        mut visit: impl FnMut(&str) + Send,
    ) -> Result<FunctionExecutionOutcome, FunctionExecutionError> {
        let (functions_to_run, is_tag) = if let Some(tag_name) = name.strip_prefix('#') {
            let tags = self
                .function_tags
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let Some(fns) = tags.get(tag_name) else {
                return Err(FunctionExecutionError::UnknownFunction(format!(
                    "#{tag_name}"
                )));
            };
            (fns.clone(), true)
        } else {
            (vec![name.to_string()], false)
        };

        let functions = {
            let all_fns = self
                .functions
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let mut functions = Vec::with_capacity(functions_to_run.len());
            for fn_id in functions_to_run {
                let Some(lines) = all_fns.get(&fn_id) else {
                    if !is_tag {
                        return Err(FunctionExecutionError::UnknownFunction(fn_id));
                    }
                    continue;
                };
                functions.push((fn_id, Arc::clone(lines)));
            }
            functions
        };

        // Vanilla instantiates every function before scheduling any of them. Prepare all
        // macro lines first so a missing key cannot partially execute a tag.
        let mut instantiated = Vec::with_capacity(functions.len());
        let mut ids = Vec::with_capacity(functions.len());
        for (function, lines) in functions {
            let expanded = instantiate_function_macro_lines(&function, &lines, macro_arguments)?;
            // Vanilla parses every line of a macro function when it is instantiated.
            if let Some(server) = &source.server {
                let dispatcher = server.command_dispatcher.load();
                for (template, line) in lines.iter().zip(&expanded) {
                    if template.starts_with('$')
                        && let Err(error) = dispatcher.validate_input(line, source)
                    {
                        return Err(FunctionExecutionError::InvalidMacroCommand {
                            function,
                            command: line.clone(),
                            message: brigadier_exception_message(&error),
                        });
                    }
                }
            }
            instantiated.push(expanded);
            ids.push(function);
        }
        let member_count = instantiated.len();
        let mut ran = Vec::with_capacity(member_count);

        let mut total_executed = 0;
        let mut return_value: Option<ReturnValue> = None;
        for (lines, id) in instantiated.into_iter().zip(ids) {
            // A tag schedules each member as its own function call. Returning from one member
            // ends that member's frame, while the next tagged function still runs.
            source.push_function_return_frame();
            let depth = source.function_frame_depth();
            if depth == 1 {
                FUNCTION_COMMAND_COUNT.with(|c| c.set(0));
            }
            let limit = function_command_limit(source);
            let run = |visit: &mut (dyn FnMut(&str) + Send)| -> usize {
                let mut executed = 0;
                for line in &lines {
                    // Vanilla stops a command sequence after `max_command_sequence_length` commands, counted
                    // over the whole tree of nested function calls started by one command.
                    let used = FUNCTION_COMMAND_COUNT.with(|c| {
                        let used = c.get();
                        c.set(used + 1);
                        used
                    });
                    if used >= limit {
                        break;
                    }
                    visit(line);
                    executed += 1;
                    if source.function_return_requested() {
                        break;
                    }
                }
                executed
            };
            // Vanilla keeps function frames in a heap queue, so recursion is bounded only by the command budget.
            // Our commands run on the native stack: every FUNCTION_STACK_HOP nested frames continue on a fresh
            // thread with a large (lazily committed) stack instead of overflowing the server thread.
            let executed = if depth.is_multiple_of(FUNCTION_STACK_HOP) {
                let count = FUNCTION_COMMAND_COUNT.with(std::cell::Cell::get);
                let visit_ref: &mut (dyn FnMut(&str) + Send) = &mut visit;
                let (executed, count) = std::thread::scope(|scope| {
                    std::thread::Builder::new()
                        .stack_size(FUNCTION_STACK_BYTES)
                        .spawn_scoped(scope, || {
                            FUNCTION_COMMAND_COUNT.with(|c| c.set(count));
                            let executed = run(visit_ref);
                            (executed, FUNCTION_COMMAND_COUNT.with(std::cell::Cell::get))
                        })
                        .map_or((0, count), |handle| handle.join().unwrap_or((0, count)))
                });
                FUNCTION_COMMAND_COUNT.with(|c| c.set(count));
                executed
            } else {
                run(&mut visit)
            };
            total_executed += executed;
            let returned = source.pop_function_return_frame();
            if let Some(value) = returned {
                return_value = Some(match (member_count > 1, return_value) {
                    (true, Some(sum)) => ReturnValue::Success(
                        sum.result_value().saturating_add(value.result_value()),
                    ),
                    (true, None) => ReturnValue::Success(value.result_value()),
                    (false, _) => value,
                });
            }
            ran.push((id, returned));
        }

        Ok(FunctionExecutionOutcome {
            executed_count: total_executed,
            return_value,
            functions: ran,
        })
    }

    #[must_use]
    pub fn is_embedded_pack(name: &str) -> bool {
        pepo_world::generation::structure::template::all_embedded_datapack_names().contains(&name)
    }

    /// Whether `dir/pack.mcmeta` is JSON with a `pack` object that has a `description` (vanilla `PackMetadataSection`).
    fn has_valid_pack_meta(dir: &std::path::Path) -> bool {
        let Ok(text) = fs::read_to_string(dir.join("pack.mcmeta")) else {
            return false;
        };
        serde_json::from_str::<serde_json::Value>(&text)
            .ok()
            .and_then(|v| v.get("pack").cloned())
            .is_some_and(|pack| pack.is_object() && pack.get("description").is_some())
    }

    pub fn get_all_known_packs(server: &Server) -> Vec<String> {
        let mut packs: Vec<String> =
            pepo_world::generation::structure::template::all_embedded_datapack_names()
                .iter()
                .map(|name| (*name).to_owned())
                .collect();

        // Bundled feature packs that are known to the server independently of
        // the compile-time structure/test resource embeddings.
        for bundled in [
            "trade_rebalance",
            "minecart_improvements",
            "redstone_experiments",
        ] {
            if !packs.iter().any(|p| p == bundled) {
                packs.push(bundled.to_string());
            }
        }

        // World datapacks directory.
        let datapacks_dir = server.basic_config.get_world_path().join("datapacks");
        if let Ok(entries) = fs::read_dir(datapacks_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                let file_name = entry.file_name().to_string_lossy().to_string();

                if file_name.starts_with('.') {
                    continue;
                }

                // vanilla `FolderRepositorySource` only offers a folder with a readable `pack.mcmeta` (`pack` section with a
                // description); a folder without it or with broken JSON is skipped with a warning
                if (path.is_dir() && Self::has_valid_pack_meta(&path))
                    || path
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"))
                {
                    let pack_name = format!("file/{file_name}");
                    if !packs.iter().any(|p| p == &pack_name) {
                        packs.push(pack_name);
                    }
                }
            }
        }

        let level_info = server.level_info.load();

        for pack in &level_info.data_packs.enabled {
            if !packs.iter().any(|p| p == pack) {
                packs.push(pack.clone());
            }
        }

        for pack in &level_info.data_packs.disabled {
            if !packs.iter().any(|p| p == pack) {
                packs.push(pack.clone());
            }
        }

        packs
    }

    pub fn get_enabled_packs(server: &Server) -> Vec<String> {
        // Compile-time embedded datapacks cannot be disabled at runtime, so
        // expose them as permanently enabled.
        let mut packs: Vec<String> =
            pepo_world::generation::structure::template::all_embedded_datapack_names()
                .iter()
                .map(|name| (*name).to_owned())
                .collect();

        for pack in &server.level_info.load().data_packs.enabled {
            if !packs.iter().any(|existing| existing == pack) {
                packs.push(pack.clone());
            }
        }

        packs
    }

    pub fn get_available_packs(server: &Server) -> Vec<String> {
        let enabled = Self::get_enabled_packs(server);
        let all = Self::get_all_known_packs(server);
        all.into_iter().filter(|p| !enabled.contains(p)).collect()
    }

    pub fn find_pack_name(server: &Server, input: &str) -> Option<String> {
        let known = Self::get_all_known_packs(server);
        if let Some(p) = known.iter().find(|p| *p == input) {
            return Some(p.clone());
        }
        let file_input = format!("file/{input}");
        if let Some(p) = known.iter().find(|p| **p == file_input) {
            return Some(p.clone());
        }
        if let Some(p) = known
            .iter()
            .find(|p| p.strip_prefix("file/") == Some(input))
        {
            return Some(p.clone());
        }
        None
    }

    pub fn get_pack_info(server: &Server, name_or_id: &str) -> Option<DatapackInfo> {
        let resolved_name = Self::find_pack_name(server, name_or_id)?;
        let enabled_packs = Self::get_enabled_packs(server);
        let is_enabled = enabled_packs.contains(&resolved_name);

        let loaded = server.datapack_manager.get_loaded_packs();
        if let Some(pack) = loaded
            .iter()
            .find(|p| p.id == resolved_name || p.name == resolved_name)
        {
            return Some(DatapackInfo {
                id: pack.id.clone(),
                name: pack.name.clone(),
                description: pack.description.clone(),
                pack_format: pack.pack_format,
                is_enabled,
                recipe_count: pack.recipe_count,
                function_count: pack.function_count,
            });
        }

        let (id, name, description, pack_format) = if resolved_name == "vanilla" {
            (
                "vanilla".to_string(),
                "vanilla".to_string(),
                "The default data pack".to_string(),
                pepo_data::game_version::DATA_PACK_FORMAT_MAJOR as u32,
            )
        } else if Self::is_embedded_pack(&resolved_name) {
            (
                resolved_name.clone(),
                resolved_name.clone(),
                format!("Embedded datapack: {resolved_name}"),
                pepo_data::game_version::DATA_PACK_FORMAT_MAJOR as u32,
            )
        } else if let Some(stripped) = resolved_name.strip_prefix("file/") {
            let pack_path = server
                .basic_config
                .get_world_path()
                .join("datapacks")
                .join(stripped);
            let (desc, format, _) = read_pack_mcmeta(&pack_path);
            (resolved_name.clone(), stripped.to_string(), desc, format)
        } else {
            (
                resolved_name.clone(),
                resolved_name.clone(),
                format!("Bundled datapack: {resolved_name}"),
                61,
            )
        };

        Some(DatapackInfo {
            id,
            name,
            description,
            pack_format,
            is_enabled,
            recipe_count: 0,
            function_count: 0,
        })
    }

    pub fn list_all_packs(server: &Server) -> Vec<DatapackInfo> {
        let all = Self::get_all_known_packs(server);
        all.into_iter()
            .filter_map(|p| Self::get_pack_info(server, &p))
            .collect()
    }

    pub fn list_enabled_packs(server: &Server) -> Vec<DatapackInfo> {
        let enabled = Self::get_enabled_packs(server);
        enabled
            .into_iter()
            .filter_map(|p| Self::get_pack_info(server, &p))
            .collect()
    }

    pub fn list_available_packs(server: &Server) -> Vec<DatapackInfo> {
        let available = Self::get_available_packs(server);
        available
            .into_iter()
            .filter_map(|p| Self::get_pack_info(server, &p))
            .collect()
    }

    pub fn is_pack_enabled(server: &Server, name: &str) -> bool {
        let Some(resolved) = Self::find_pack_name(server, name) else {
            return false;
        };
        Self::get_enabled_packs(server).contains(&resolved)
    }

    pub fn enable_pack(
        server: &Arc<Server>,
        name: &str,
        position: DatapackEnablePosition,
    ) -> Result<(), String> {
        let Some(resolved_name) = Self::find_pack_name(server, name) else {
            return Err(format!("Unknown datapack '{name}'"));
        };

        let enabled = Self::get_enabled_packs(server);
        if enabled.contains(&resolved_name) {
            return Err(format!("Datapack '{resolved_name}' is already enabled"));
        }

        let target = resolved_name;
        match position {
            DatapackEnablePosition::First => {
                server.level_info.rcu(|level_info| {
                    let mut new_info = (**level_info).clone();
                    new_info.data_packs.disabled.retain(|p| p != &target);
                    new_info.data_packs.enabled.retain(|p| p != &target);
                    new_info.data_packs.enabled.insert(0, target.clone());
                    new_info
                });
            }
            DatapackEnablePosition::Last => {
                server.level_info.rcu(|level_info| {
                    let mut new_info = (**level_info).clone();
                    new_info.data_packs.disabled.retain(|p| p != &target);
                    new_info.data_packs.enabled.retain(|p| p != &target);
                    new_info.data_packs.enabled.push(target.clone());
                    new_info
                });
            }
            DatapackEnablePosition::Before(existing_name) => {
                let Some(existing_pack) = Self::find_pack_name(server, &existing_name) else {
                    return Err(format!("Unknown existing datapack '{existing_name}'"));
                };
                if !enabled.contains(&existing_pack) {
                    return Err(format!("Datapack '{existing_pack}' is not enabled"));
                }
                server.level_info.rcu(|level_info| {
                    let mut new_info = (**level_info).clone();
                    new_info.data_packs.disabled.retain(|p| p != &target);
                    new_info.data_packs.enabled.retain(|p| p != &target);
                    if let Some(idx) = new_info
                        .data_packs
                        .enabled
                        .iter()
                        .position(|p| p == &existing_pack)
                    {
                        new_info.data_packs.enabled.insert(idx, target.clone());
                    } else {
                        new_info.data_packs.enabled.push(target.clone());
                    }
                    new_info
                });
            }
            DatapackEnablePosition::After(existing_name) => {
                let Some(existing_pack) = Self::find_pack_name(server, &existing_name) else {
                    return Err(format!("Unknown existing datapack '{existing_name}'"));
                };
                if !enabled.contains(&existing_pack) {
                    return Err(format!("Datapack '{existing_pack}' is not enabled"));
                }
                server.level_info.rcu(|level_info| {
                    let mut new_info = (**level_info).clone();
                    new_info.data_packs.disabled.retain(|p| p != &target);
                    new_info.data_packs.enabled.retain(|p| p != &target);
                    if let Some(idx) = new_info
                        .data_packs
                        .enabled
                        .iter()
                        .position(|p| p == &existing_pack)
                    {
                        new_info.data_packs.enabled.insert(idx + 1, target.clone());
                    } else {
                        new_info.data_packs.enabled.push(target.clone());
                    }
                    new_info
                });
            }
        }

        if let Err(err) = server.save_world_info() {
            tracing::error!("Failed to save world info: {err}");
        }

        server.reload_datapacks(server);
        Ok(())
    }

    pub fn disable_pack(server: &Arc<Server>, name: &str) -> Result<(), String> {
        let Some(target_pack) = Self::find_pack_name(server, name) else {
            return Err(format!("Unknown datapack '{name}'"));
        };

        let enabled = Self::get_enabled_packs(server);
        if !enabled.contains(&target_pack) {
            return Err(format!("Datapack '{target_pack}' is not enabled"));
        }

        if Self::is_embedded_pack(&target_pack) {
            return Err(format!(
                "Cannot disable embedded datapack '{target_pack}' because it is compiled into the server"
            ));
        }

        let target = target_pack;
        server.level_info.rcu(|level_info| {
            let mut new_info = (**level_info).clone();
            new_info.data_packs.enabled.retain(|p| p != &target);
            if !new_info.data_packs.disabled.contains(&target) {
                new_info.data_packs.disabled.push(target.clone());
            }
            new_info
        });

        if let Err(err) = server.save_world_info() {
            tracing::error!("Failed to save world info: {err}");
        }

        server.reload_datapacks(server);
        Ok(())
    }

    pub fn reload(server: &Arc<Server>) -> Result<(), String> {
        server.reload_datapacks(server);
        Ok(())
    }

    pub fn execute_function_from_console(
        server: &Arc<Server>,
        name: &str,
    ) -> Result<usize, String> {
        let source = server.function_source();
        server
            .datapack_manager
            .execute_function(server, &source, name)
    }
}

fn parse_structure_resource_location(resource_location: &str) -> Result<(&str, &str), String> {
    let (namespace, raw_path) = resource_location
        .split_once(':')
        .unwrap_or(("minecraft", resource_location));

    if namespace.is_empty()
        || !namespace.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'_' | b'-' | b'.')
        })
    {
        return Err(format!(
            "Invalid structure namespace in '{resource_location}'"
        ));
    }

    let path = raw_path.strip_suffix(".nbt").unwrap_or(raw_path);
    if path.is_empty()
        || path
            .split('/')
            .any(|segment| segment.is_empty() || segment == "." || segment == "..")
        || !path.bytes().all(|byte| {
            byte.is_ascii_lowercase()
                || byte.is_ascii_digit()
                || matches!(byte, b'_' | b'-' | b'.' | b'/')
        })
    {
        return Err(format!("Invalid structure path in '{resource_location}'"));
    }

    Ok((namespace, path))
}

fn build_damage_type_registry(
    mut all_damage_type_defs: HashMap<String, DamageTypeDefinition>,
) -> DamageTypeRegistry {
    let mut damage_type_registry: DamageTypeRegistry = HashMap::new();
    let mut next_custom_id = 51u8;
    let mut static_map: HashMap<String, &'static DamageType> = HashMap::new();
    let mut names = Vec::new();

    let mut sorted_ids: Vec<String> = all_damage_type_defs.keys().cloned().collect();
    sorted_ids.sort();

    for id in sorted_ids {
        let Some(def) = all_damage_type_defs.remove(&id) else {
            continue;
        };
        let path = id.split_once(':').map_or(id.as_str(), |(_, p)| p);
        let numeric_id = pepo_data::damage::DamageType::from_name(path)
            .or_else(|| pepo_data::damage::DamageType::from_name(&id))
            .map_or_else(
                || {
                    let nid = next_custom_id;
                    next_custom_id = next_custom_id.saturating_add(1);
                    nid
                },
                |vanilla_dt| vanilla_dt.id,
            );

        let dt = damage_type_loader::to_damage_type(numeric_id, &def);
        let nbt_data = damage_type_loader::to_registry_nbt_bytes(&def);
        let leaked_dt = Box::leak(Box::new(dt));
        static_map.insert(id.clone(), leaked_dt);
        static_map.insert(path.to_string(), leaked_dt);
        names.push(id.clone());

        damage_type_registry.insert(
            id.clone(),
            DamageTypeEntry {
                id,
                numeric_id,
                definition: def,
                damage_type: dt,
                nbt_data,
            },
        );
    }

    pepo_command::argument_types::resource::register_dynamic_damage_types(
        Box::new(move |req_id: &str| static_map.get(req_id).copied()),
        names,
    );

    damage_type_registry
}

struct PackContentAccumulators<'a> {
    recipes: &'a mut Vec<DynamicRecipe>,
    functions: &'a mut HashMap<String, Vec<String>>,
    function_tags: &'a mut HashMap<String, Vec<String>>,
    test_instances: &'a mut TestInstanceRegistry,
    damage_types: &'a mut HashMap<String, DamageTypeDefinition>,
    context_int_providers: &'a mut ContextProviderRegistry,
    context_float_providers: &'a mut ContextProviderRegistry,
    loot_tables: &'a mut HashMap<String, Arc<DynamicLootTable>>,
    dynamic_registries: &'a mut HashMap<String, HashMap<String, RegistryEntryData>>,
    trade_registry: &'a mut TradeRegistry,
    advancements: &'a mut HashMap<String, advancement_loader::DynamicAdvancementDefinition>,
    predicates: &'a mut HashMap<String, serde_json::Value>,
    item_modifiers: &'a mut HashMap<String, serde_json::Value>,
    slot_sources: &'a mut HashMap<String, serde_json::Value>,
    tags: &'a mut HashMap<String, HashMap<String, tag_loader::DynamicTagEntry>>,
}

#[derive(Default, Clone, Copy)]
struct PackContentCounts {
    recipes: usize,
    functions: usize,
    test_instances: usize,
    damage_types: usize,
    int_providers: usize,
    float_providers: usize,
    loot_tables: usize,
    structures: usize,
    template_pools: usize,
    processor_lists: usize,
    dynamic_registries: usize,
    trade_sets: usize,
    trades: usize,
    trade_tags: usize,
    advancements: usize,
    predicates: usize,
    item_modifiers: usize,
    slot_sources: usize,
    tags: usize,
}

fn find_bundled_datapack_dir(pack_name: &str) -> Option<PathBuf> {
    let sub = format!("assets/datapack/data/minecraft/datapacks/{pack_name}");
    let candidates = [
        PathBuf::from(&sub),
        PathBuf::from(format!("../{sub}")),
        PathBuf::from(format!("../../{sub}")),
    ];
    for candidate in candidates {
        if candidate.is_dir() {
            return Some(candidate);
        }
    }
    if let Ok(manifest_dir) = std::env::var("CARGO_MANIFEST_DIR") {
        let path = Path::new(&manifest_dir).join(format!("../../{sub}"));
        if path.is_dir() {
            return Some(path);
        }
    }
    if let Ok(exe_path) = std::env::current_exe()
        && let Some(exe_dir) = exe_path.parent()
    {
        for ancestor in exe_dir.ancestors().take(5) {
            let path = ancestor.join(&sub);
            if path.is_dir() {
                return Some(path);
            }
        }
    }
    None
}

const BUNDLED_DATAPACKS: [&str; 3] = [
    "trade_rebalance",
    "minecart_improvements",
    "redstone_experiments",
];

/// A pack selected for loading.
struct SelectedPack {
    id: String,
    name: String,
    path: PathBuf,
}

/// Resolves the enabled pack names, keeping their order (later packs override earlier ones, as
/// in vanilla's selected pack list). A world pack wins over a bundled pack of the same name.
fn select_packs(datapacks_dir: &Path, enabled_packs: &[String]) -> Vec<SelectedPack> {
    let mut selected: Vec<SelectedPack> = Vec::new();
    for enabled in enabled_packs {
        let file_name = enabled.strip_prefix("file/").unwrap_or(enabled);
        let world_path = datapacks_dir.join(file_name);
        let is_world_pack = !file_name.is_empty()
            && !file_name.starts_with('.')
            && !file_name.contains(['/', '\\'])
            && world_path.is_dir();

        let pack = if is_world_pack {
            SelectedPack {
                id: format!("file/{file_name}"),
                name: file_name.to_string(),
                path: world_path,
            }
        } else {
            let name = file_name.strip_prefix("minecraft:").unwrap_or(file_name);
            if !BUNDLED_DATAPACKS.contains(&name) {
                continue;
            }
            let Some(path) = find_bundled_datapack_dir(name) else {
                continue;
            };
            SelectedPack {
                id: format!("minecraft:{name}"),
                name: name.to_string(),
                path,
            }
        };

        if !selected.iter().any(|other| other.name == pack.name) {
            selected.push(pack);
        }
    }
    selected
}

/// The documents of the selected packs that make up noise generators (vanilla worldgen registries, read once at startup).
///
/// And the `settings` objects written inline in `dimension` files, as written (NBT cannot hold the mixed lists surface rules use).
///
#[must_use]
pub fn load_worldgen_documents(
    datapacks_dir: &Path,
    enabled_packs: &[String],
) -> pepo_world::generation::pack::PackWorldgen {
    use pepo_world::generation::pack::{PackWorldgen, REGISTRIES};

    let packs = select_packs(datapacks_dir, enabled_packs);
    let sections: Vec<pack_view::PackSections> = packs
        .iter()
        .map(|pack| pack_view::read_pack_sections(&pack.path))
        .collect();
    let mut documents = Vec::new();
    let mut dimensions = HashMap::new();
    let mut content = pepo_world::generation::pack::content::Content::default();
    for (index, pack) in packs.iter().enumerate() {
        let higher_filters: Vec<pack_view::IdentifierPattern> = sections[index + 1..]
            .iter()
            .flat_map(|section| section.filter.iter().cloned())
            .collect();
        let data_roots = pack_view::pack_roots(&pack.path, &sections[index]);
        let hidden_files = Arc::new(pack_view::hidden_files(&data_roots, &higher_filters));
        let _active = pack_view::activate(data_roots.clone(), hidden_files);
        for root in &data_roots {
            let Ok(namespaces) = pack_view::read_dir(&root.join("data")) else {
                continue;
            };
            for namespace in namespaces.flatten() {
                let name = namespace.file_name().to_string_lossy().into_owned();
                let worldgen = namespace.path().join("worldgen");
                for registry in REGISTRIES {
                    for (path, value) in read_json_tree(&worldgen.join(registry)) {
                        documents.push((registry, format!("{name}:{path}"), value));
                    }
                }
                for (folder, registry) in pepo_world::generation::pack::content::REGISTRIES {
                    for (path, value) in read_json_tree(&worldgen.join(folder)) {
                        content
                            .documents
                            .insert((registry, format!("{name}:{path}")), value);
                    }
                }
                for (path, value) in read_json_tree(&namespace.path().join("tags/block")) {
                    content.block_tags.push((format!("{name}:{path}"), value));
                }
                for (path, value) in read_json_tree(&namespace.path().join("dimension")) {
                    if let Some(settings) = value
                        .get("generator")
                        .and_then(|generator| generator.get("settings"))
                        .filter(|settings| settings.is_object())
                    {
                        dimensions.insert(format!("{name}:{path}"), settings.clone());
                    }
                }
            }
        }
    }
    let mut pack = PackWorldgen::new(documents);
    pack.inline_dimension_settings = dimensions;
    pack.content = content;
    pack
}

/// `(path without extension, document)` of every JSON file below `dir`; unreadable files are reported and skipped.
fn read_json_tree(dir: &Path) -> Vec<(String, serde_json::Value)> {
    let mut found = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(current) = pending.pop() {
        let Ok(entries) = pack_view::read_dir(&current) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                pending.push(path);
                continue;
            }
            if path.extension().is_none_or(|ext| ext != "json") {
                continue;
            }
            let Ok(relative) = path.strip_prefix(dir) else {
                continue;
            };
            let id = relative
                .with_extension("")
                .components()
                .map(|part| part.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            match std::fs::read_to_string(&path)
                .map_err(|error| error.to_string())
                .and_then(|text| serde_json::from_str(&text).map_err(|error| error.to_string()))
            {
                Ok(value) => found.push((id, value)),
                Err(error) => tracing::error!("Failed to read {}: {error}", path.display()),
            }
        }
    }
    found
}

fn load_selected_packs(
    datapacks_dir: &Path,
    enabled_packs: &[String],
    acc: &mut PackContentAccumulators<'_>,
    loaded_packs_vec: &mut Vec<LoadedDatapack>,
) {
    let packs = select_packs(datapacks_dir, enabled_packs);
    let sections: Vec<pack_view::PackSections> = packs
        .iter()
        .map(|pack| pack_view::read_pack_sections(&pack.path))
        .collect();

    for (index, pack) in packs.into_iter().enumerate() {
        // Only the filters of higher priority packs apply to a pack.
        let higher_filters: Vec<pack_view::IdentifierPattern> = sections[index + 1..]
            .iter()
            .flat_map(|section| section.filter.iter().cloned())
            .collect();
        let data_roots = pack_view::pack_roots(&pack.path, &sections[index]);
        let hidden_files = Arc::new(pack_view::hidden_files(&data_roots, &higher_filters));

        let (description, pack_format, known_packs) = read_pack_mcmeta(&pack.path);
        let mut counts = PackContentCounts::default();
        {
            let _active = pack_view::activate(data_roots.clone(), Arc::clone(&hidden_files));
            for root in &data_roots {
                load_pack_contents(root, acc, &mut counts);
            }
        }

        info!(
            "Loaded datapack '{}': {} recipe(s), {} function(s), {} test instance(s), {} damage type(s), {} int provider(s), {} float provider(s), {} loot table(s), {} structure(s), {} template pool(s), {} processor list(s), {} dynamic registry entry/entries, {} trade set(s), {} trade(s), {} advancement(s), {} predicate(s), {} tag(s)",
            pack.name,
            counts.recipes,
            counts.functions,
            counts.test_instances,
            counts.damage_types,
            counts.int_providers,
            counts.float_providers,
            counts.loot_tables,
            counts.structures,
            counts.template_pools,
            counts.processor_lists,
            counts.dynamic_registries,
            counts.trade_sets,
            counts.trades,
            counts.advancements,
            counts.predicates,
            counts.tags,
        );

        loaded_packs_vec.push(LoadedDatapack {
            id: pack.id,
            name: pack.name,
            description,
            pack_format,
            root_path: pack.path,
            data_roots,
            hidden_files,
            recipe_count: counts.recipes,
            function_count: counts.functions,
            known_packs,
        });
    }
}

/// Vanilla `RegistryDataLoader` for the loot registries Pepo keeps as raw JSON.
///
/// Every `predicate`, `item_modifier` and `recipe` element of the selected packs (the highest pack providing an id wins) must decode, else the whole load fails.
///
/// Returns the elements that do not.
#[must_use]
pub fn check_selected_packs(
    datapacks_dir: &Path,
    enabled_packs: &[String],
) -> Vec<registry_check::RegistryLoadError> {
    let packs = select_packs(datapacks_dir, enabled_packs);
    let sections: Vec<pack_view::PackSections> = packs
        .iter()
        .map(|pack| pack_view::read_pack_sections(&pack.path))
        .collect();
    // registry -> element -> (pack, value); later packs override earlier ones
    let mut elements: [HashMap<String, (String, serde_json::Value)>; 2] = Default::default();
    let mut recipes: HashMap<String, (String, bool)> = HashMap::default();
    for (index, pack) in packs.iter().enumerate() {
        let higher_filters: Vec<pack_view::IdentifierPattern> = sections[index + 1..]
            .iter()
            .flat_map(|section| section.filter.iter().cloned())
            .collect();
        let data_roots = pack_view::pack_roots(&pack.path, &sections[index]);
        let hidden_files = Arc::new(pack_view::hidden_files(&data_roots, &higher_filters));
        let _active = pack_view::activate(data_roots.clone(), hidden_files);
        for root in &data_roots {
            let Ok(ns_entries) = pack_view::read_dir(&root.join("data")) else {
                continue;
            };
            for ns_entry in ns_entries.flatten() {
                let ns_path = ns_entry.path();
                if !ns_path.is_dir() {
                    continue;
                }
                let namespace = ns_entry.file_name().to_string_lossy().to_string();
                let mut found: [HashMap<String, serde_json::Value>; 2] = Default::default();
                for sub in ["predicate", "predicates"] {
                    let dir = ns_path.join(sub);
                    if dir.is_dir() {
                        predicate_loader::load_predicates_from_dir(&namespace, &dir, &mut found[0]);
                    }
                }
                for sub in ["item_modifier", "item_modifiers"] {
                    let dir = ns_path.join(sub);
                    if dir.is_dir() {
                        item_modifier_loader::load_item_modifiers_from_dir(
                            &namespace,
                            &dir,
                            &mut found[1],
                        );
                    }
                }
                for sub in ["recipe", "recipes"] {
                    let dir = ns_path.join(sub);
                    if dir.is_dir() {
                        check_recipes(&namespace, &dir, &dir, &pack.id, &mut recipes);
                    }
                }
                for (registry, found) in elements.iter_mut().zip(found) {
                    for (id, value) in found {
                        registry.insert(id, (pack.id.clone(), value));
                    }
                }
            }
        }
    }
    let mut errors = Vec::new();
    for (registry, (name, entries)) in ["minecraft:predicate", "minecraft:item_modifier"]
        .into_iter()
        .zip(elements.iter())
        .enumerate()
    {
        for (element, (pack, value)) in entries {
            let checked = if registry == 0 {
                registry_check::check_condition(value, false)
            } else {
                registry_check::check_function(value)
            };
            if let Err(detail) = checked {
                errors.push(registry_check::RegistryLoadError {
                    registry: name,
                    element: element.clone(),
                    pack: pack.clone(),
                    detail,
                });
            }
        }
    }
    for (element, (pack, decodes)) in recipes {
        if !decodes {
            errors.push(registry_check::RegistryLoadError {
                registry: "minecraft:recipe",
                detail: format!("Failed to parse recipe {element}"),
                element,
                pack,
            });
        }
    }
    errors
}

fn check_recipes(
    namespace: &str,
    base_dir: &Path,
    current_dir: &Path,
    pack: &str,
    found: &mut HashMap<String, (String, bool)>,
) {
    let Ok(entries) = pack_view::read_dir(current_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            check_recipes(namespace, base_dir, &path, pack, found);
        } else if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
            && let Ok(relative) = path.strip_prefix(base_dir)
        {
            let name = relative
                .with_extension("")
                .to_string_lossy()
                .replace('\\', "/");
            let decodes = fs::read_to_string(&path).is_ok_and(|content| {
                recipe_loader::parse_recipe(namespace, &name, &content).is_some()
            });
            found.insert(format!("{namespace}:{name}"), (pack.to_owned(), decodes));
        }
    }
}

/// The log lines of vanilla `FolderRepositorySource.discoverPacks` / `Pack.readPackMetadata` for the entries of `world/datapacks` that are no pack.
///
/// A folder without `pack.mcmeta` (or a file that is no zip) is `Found non-pack entry`, a `pack.mcmeta` that is no JSON gets gson's error twice (main and fallback metadata type).
///
pub fn log_pack_discovery_problems(datapacks_dir: &Path) {
    let Ok(entries) = fs::read_dir(datapacks_dir) else {
        return;
    };
    let shown = if datapacks_dir.is_relative() && !datapacks_dir.starts_with(".") {
        Path::new(".").join(datapacks_dir)
    } else {
        datapacks_dir.to_path_buf()
    };
    for entry in entries.flatten() {
        let file_name = entry.file_name().to_string_lossy().to_string();
        if file_name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        if path.is_dir() {
            let Ok(text) = fs::read_to_string(path.join("pack.mcmeta")) else {
                info!(
                    "Found non-pack entry '{}', ignoring",
                    shown.join(&file_name).display()
                );
                continue;
            };
            if let Err(err) = serde_json::from_str::<serde_json::Value>(&text) {
                let exception = gson_exception(&err);
                tracing::warn!(
                    "Error reading pack metadata, attempting fallback type\n{exception}"
                );
                tracing::warn!("Failed to read pack file/{file_name} metadata\n{exception}");
            }
        } else if !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"))
        {
            info!(
                "Found non-pack entry '{}', ignoring",
                shown.join(&file_name).display()
            );
        }
    }
}

/// gson's `JsonParseException` text (with its cause) for a `pack.mcmeta` `serde_json` could not read.
fn gson_exception(err: &serde_json::Error) -> String {
    const SEE: &str =
        "See https://github.com/google/gson/blob/main/Troubleshooting.md#malformed-json";
    // gson reports the column after the offending character
    let (line, column) = (err.line(), err.column() + 1);
    if err.is_eof() {
        let inner =
            format!("java.io.EOFException: End of input at line {line} column {column} path $");
        return format!("com.google.gson.JsonSyntaxException: {inner}\nCaused by: {inner}");
    }
    let path = if err.to_string().starts_with("key must be a string") {
        "$."
    } else {
        "$"
    };
    let inner = format!(
        "com.google.gson.stream.MalformedJsonException: Use JsonReader.setStrictness(Strictness.LENIENT) to accept malformed JSON at line {line} column {column} path {path}"
    );
    format!("com.google.gson.JsonParseException: {inner}\n{SEE}\nCaused by: {inner}\n{SEE}")
}

/// A recipe of a higher pack replaces the one with the same id.
fn override_recipes(recipes: Vec<DynamicRecipe>) -> Vec<DynamicRecipe> {
    let mut seen = HashSet::new();
    let mut kept: Vec<DynamicRecipe> = recipes
        .into_iter()
        .rev()
        .filter(|recipe| {
            recipe
                .recipe_id()
                .is_none_or(|id| seen.insert(id.to_owned()))
        })
        .collect();
    kept.reverse();
    kept
}

/// Loads recipes, functions, function tags, test instances, damage types, context number providers,
/// and loot tables from a single datapack directory, returning per-pack counts as [`PackContentCounts`].
#[allow(clippy::too_many_lines)]
fn load_pack_contents(
    pack_path: &Path,
    acc: &mut PackContentAccumulators<'_>,
    counts: &mut PackContentCounts,
) {
    let data_dir = pack_path.join("data");

    if data_dir.is_dir()
        && let Ok(ns_entries) = pack_view::read_dir(&data_dir)
    {
        for ns_entry in ns_entries.flatten() {
            let ns_path = ns_entry.path();
            if !ns_path.is_dir() {
                continue;
            }
            let namespace = ns_entry.file_name().to_string_lossy().to_string();

            // Load recipes
            for recipe_sub in ["recipe", "recipes"] {
                let recipe_dir = ns_path.join(recipe_sub);
                if recipe_dir.is_dir() {
                    load_recipes_from_dir(
                        &namespace,
                        &recipe_dir,
                        acc.recipes,
                        &mut counts.recipes,
                    );
                }
            }

            // Load functions
            for fn_sub in ["function", "functions"] {
                let fn_dir = ns_path.join(fn_sub);
                if fn_dir.is_dir() {
                    let before = acc.functions.len();
                    function_loader::load_functions_from_dir(&namespace, &fn_dir, acc.functions);
                    counts.functions += acc.functions.len() - before;
                }
            }

            // Load tags
            let tags_dir = ns_path.join("tags");
            if tags_dir.is_dir() {
                function_loader::load_function_tags_from_dir(
                    &namespace,
                    &tags_dir,
                    acc.function_tags,
                );
                counts.tags += tag_loader::load_tags_from_dir(&namespace, &tags_dir, acc.tags);
            }
            // Load game test instances
            let test_instance_dir = ns_path.join("test_instance");
            if test_instance_dir.is_dir() {
                counts.test_instances += load_test_instances_from_dir(
                    &namespace,
                    &test_instance_dir,
                    acc.test_instances,
                );
            }

            // Load damage types
            for dt_sub in ["damage_type", "damage_types"] {
                let dt_dir = ns_path.join(dt_sub);
                if dt_dir.is_dir() {
                    counts.damage_types += damage_type_loader::load_damage_types_from_dir(
                        &namespace,
                        &dt_dir,
                        acc.damage_types,
                    );
                }
            }

            // Load context int providers
            for int_sub in ["context_int_provider", "context_int_providers"] {
                let provider_dir = ns_path.join(int_sub);
                if provider_dir.is_dir() {
                    counts.int_providers +=
                        context_provider_loader::load_context_providers_from_dir(
                            &namespace,
                            &provider_dir,
                            acc.context_int_providers,
                        );
                }
            }

            // Load context float providers
            for float_sub in ["context_float_provider", "context_float_providers"] {
                let provider_dir = ns_path.join(float_sub);
                if provider_dir.is_dir() {
                    counts.float_providers +=
                        context_provider_loader::load_context_providers_from_dir(
                            &namespace,
                            &provider_dir,
                            acc.context_float_providers,
                        );
                }
            }

            // Load loot tables
            for lt_sub in ["loot_table", "loot_tables"] {
                let lt_dir = ns_path.join(lt_sub);
                if lt_dir.is_dir() {
                    counts.loot_tables += loot_table_loader::load_loot_tables_from_dir(
                        &namespace,
                        &lt_dir,
                        acc.loot_tables,
                    );
                }
            }

            // Load advancements
            for adv_sub in ["advancement", "advancements"] {
                let adv_dir = ns_path.join(adv_sub);
                if adv_dir.is_dir() {
                    counts.advancements += advancement_loader::load_advancements_from_dir(
                        &namespace,
                        &adv_dir,
                        acc.advancements,
                    );
                }
            }

            // Load predicates
            for pred_sub in ["predicate", "predicates"] {
                let pred_dir = ns_path.join(pred_sub);
                if pred_dir.is_dir() {
                    counts.predicates += predicate_loader::load_predicates_from_dir(
                        &namespace,
                        &pred_dir,
                        acc.predicates,
                    );
                }
            }

            // Load item modifiers
            for im_sub in ["item_modifier", "item_modifiers"] {
                let im_dir = ns_path.join(im_sub);
                if im_dir.is_dir() {
                    counts.item_modifiers += item_modifier_loader::load_item_modifiers_from_dir(
                        &namespace,
                        &im_dir,
                        acc.item_modifiers,
                    );
                }
            }

            // Load slot sources
            for ss_sub in ["slot_source", "slot_sources"] {
                let ss_dir = ns_path.join(ss_sub);
                if ss_dir.is_dir() {
                    counts.slot_sources += slot_source_loader::load_slot_sources_from_dir(
                        &namespace,
                        &ss_dir,
                        acc.slot_sources,
                    );
                }
            }

            // Load structure templates
            for st_sub in ["structure", "structures"] {
                let st_dir = ns_path.join(st_sub);
                if st_dir.is_dir() {
                    counts.structures +=
                        structure_loader::load_structures_from_dir(&namespace, &st_dir);
                }
            }

            // Load worldgen template pools and processor lists
            let worldgen_dir = ns_path.join("worldgen");
            if worldgen_dir.is_dir() {
                let pool_dir = worldgen_dir.join("template_pool");
                if pool_dir.is_dir() {
                    counts.template_pools +=
                        structure_loader::load_template_pools_from_dir(&namespace, &pool_dir);
                }
                let proc_dir = worldgen_dir.join("processor_list");
                if proc_dir.is_dir() {
                    counts.processor_lists +=
                        structure_loader::load_processor_lists_from_dir(&namespace, &proc_dir);
                }
            }

            // Load dynamic registry entries (wolf_variant, cat_variant, frog_variant, instrument,
            // trim_material, trim_pattern, banner_pattern, decorated_pot_pattern, chat_type, etc.)
            counts.dynamic_registries += dynamic_registry_loader::load_dynamic_registries_from_ns(
                &namespace,
                &ns_path,
                acc.dynamic_registries,
            );

            // Load trade sets
            for ts_sub in ["trade_set", "trade_sets"] {
                let ts_dir = ns_path.join(ts_sub);
                if ts_dir.is_dir() {
                    counts.trade_sets += trade_loader::load_trade_sets_from_dir(
                        &namespace,
                        &ts_dir,
                        &mut acc.trade_registry.trade_sets,
                    );
                }
            }

            // Load villager trades
            for vt_sub in ["villager_trade", "villager_trades"] {
                let vt_dir = ns_path.join(vt_sub);
                if vt_dir.is_dir() {
                    counts.trades += trade_loader::load_trades_from_dir(
                        &namespace,
                        &vt_dir,
                        &mut acc.trade_registry.trades,
                    );
                }
            }

            // Load villager trade tags
            let tags_dir = ns_path.join("tags");
            if tags_dir.is_dir() {
                for vt_tag_sub in ["villager_trade", "villager_trades"] {
                    let vt_tag_dir = tags_dir.join(vt_tag_sub);
                    if vt_tag_dir.is_dir() {
                        counts.trade_tags += trade_loader::load_trade_tags_from_dir(
                            &namespace,
                            &vt_tag_dir,
                            &mut acc.trade_registry.trade_tags,
                        );
                    }
                }
            }
        }
    }
}

#[must_use]
pub fn clone_registry_entry(entry: &RegistryEntryData) -> RegistryEntryData {
    RegistryEntryData {
        entry_id: entry.entry_id.clone(),
        data: entry.data.clone(),
    }
}

#[must_use]
pub fn merge_damage_type_entries<S: std::hash::BuildHasher>(
    vanilla_entries: &[RegistryEntryData],
    custom_entries: &HashMap<String, DamageTypeEntry, S>,
) -> Vec<RegistryEntryData> {
    if custom_entries.is_empty() {
        return vanilla_entries.iter().map(clone_registry_entry).collect();
    }

    let mut merged = Vec::with_capacity(vanilla_entries.len() + custom_entries.len());
    let mut overridden = std::collections::HashSet::new();

    for entry in vanilla_entries {
        let full_id = if entry.entry_id.contains(':') {
            entry.entry_id.clone()
        } else {
            format!("minecraft:{}", entry.entry_id)
        };

        if let Some(custom) = custom_entries
            .get(&full_id)
            .or_else(|| custom_entries.get(&entry.entry_id))
        {
            let mut reg_entry = custom.to_registry_entry();
            reg_entry.entry_id.clone_from(&entry.entry_id);
            merged.push(reg_entry);
            overridden.insert(full_id);
            overridden.insert(entry.entry_id.clone());
        } else {
            merged.push(clone_registry_entry(entry));
        }
    }

    let mut sorted_custom: Vec<&DamageTypeEntry> = custom_entries
        .values()
        .filter(|e| !overridden.contains(&e.id))
        .collect();
    sorted_custom.sort_by_key(|e| e.numeric_id);

    for custom in sorted_custom {
        merged.push(custom.to_registry_entry());
    }

    merged
}

fn read_pack_mcmeta(pack_path: &Path) -> (String, u32, Vec<KnownPackData>) {
    let mcmeta_path = pack_path.join("pack.mcmeta");
    if let Ok(content) = fs::read_to_string(mcmeta_path)
        && let Ok(val) = serde_json::from_str::<serde_json::Value>(&content)
    {
        let pack = val.get("pack");
        let description = pack
            .and_then(|p| p.get("description"))
            .map(|d| {
                d.as_str()
                    .map_or_else(|| d.to_string(), ToString::to_string)
            })
            .unwrap_or_default();
        let pack_format =
            pack.and_then(|p| {
                p.get("pack_format")
                    .or_else(|| p.get("max_format"))
                    .or_else(|| p.get("min_format"))
            })
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(pepo_data::game_version::DATA_PACK_FORMAT_MAJOR as u64) as u32;

        let mut known_packs = Vec::new();
        let parse_item = |item: &serde_json::Value| -> Option<KnownPackData> {
            let ns = item.get("namespace").and_then(serde_json::Value::as_str)?;
            let id = item.get("id").and_then(serde_json::Value::as_str)?;
            let ver = item.get("version").and_then(serde_json::Value::as_str)?;
            Some(KnownPackData {
                namespace: ns.to_string(),
                id: id.to_string(),
                version: ver.to_string(),
            })
        };

        if let Some(packs_array) = val.get("known_packs").and_then(serde_json::Value::as_array) {
            for item in packs_array {
                if let Some(kp) = parse_item(item) {
                    known_packs.push(kp);
                }
            }
        } else if let Some(item) = val.get("known_pack") {
            if let Some(kp) = parse_item(item) {
                known_packs.push(kp);
            }
        } else if let Some(pack_obj) = pack {
            if let Some(packs_array) = pack_obj
                .get("known_packs")
                .and_then(serde_json::Value::as_array)
            {
                for item in packs_array {
                    if let Some(kp) = parse_item(item) {
                        known_packs.push(kp);
                    }
                }
            } else if let Some(item) = pack_obj.get("known_pack")
                && let Some(kp) = parse_item(item)
            {
                known_packs.push(kp);
            }
        }

        return (description, pack_format, known_packs);
    }
    (String::new(), 61, Vec::new())
}

fn load_recipes_recursive(
    namespace: &str,
    base_dir: &Path,
    current_dir: &Path,
    all_recipes: &mut Vec<DynamicRecipe>,
    count: &mut usize,
) {
    let Ok(entries) = pack_view::read_dir(current_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            load_recipes_recursive(namespace, base_dir, &path, all_recipes, count);
        } else if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
        {
            let Ok(relative_path) = path.strip_prefix(base_dir) else {
                continue;
            };

            let recipe_name = relative_path
                .with_extension("")
                .to_string_lossy()
                .replace('\\', "/");

            if let Ok(content) = fs::read_to_string(&path)
                && let Some(recipe) = recipe_loader::parse_recipe(namespace, &recipe_name, &content)
            {
                all_recipes.push(recipe);
                *count += 1;
            }
        }
    }
}

fn load_recipes_from_dir(
    namespace: &str,
    dir: &Path,
    all_recipes: &mut Vec<DynamicRecipe>,
    count: &mut usize,
) {
    load_recipes_recursive(namespace, dir, dir, all_recipes, count);
}

/// Expands `$(key)` placeholders; returns the missing key or an empty string for
/// an unterminated placeholder.
pub fn expand_function_macro_line(
    template: &str,
    arguments: &pepo_nbt::compound::NbtCompound,
) -> Result<String, String> {
    use pepo_nbt::tag::NbtTag;
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find("$(") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let end = after.find(')').ok_or_else(String::new)?;
        let key = &after[..end];
        let text = match arguments.get(key).ok_or_else(|| key.to_owned())? {
            NbtTag::String(s) => s.to_string(),
            NbtTag::Byte(v) => v.to_string(),
            NbtTag::Short(v) => v.to_string(),
            NbtTag::Int(v) => v.to_string(),
            NbtTag::Long(v) => v.to_string(),
            NbtTag::Float(v) => format_macro_decimal(f64::from(*v)),
            NbtTag::Double(v) => format_macro_decimal(*v),
            other => macro_nbt_to_string(other),
        };
        out.push_str(&text);
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

fn format_macro_decimal(value: f64) -> String {
    if value == 0.0 {
        return "0".to_owned();
    }
    if value.is_nan() {
        return "NaN".to_owned();
    }
    if value.is_infinite() {
        return if value.is_sign_negative() {
            "-∞".to_owned()
        } else {
            "∞".to_owned()
        };
    }
    let mut formatted = format!("{value:.15}");
    while formatted.ends_with('0') {
        formatted.pop();
    }
    if formatted.ends_with('.') {
        formatted.pop();
    }
    if let Some(stripped) = formatted.strip_prefix("0.") {
        formatted = format!(".{stripped}");
    } else if let Some(stripped) = formatted.strip_prefix("-0.") {
        formatted = format!("-.{stripped}");
    }
    formatted
}

fn macro_nbt_to_string(tag: &NbtTag) -> String {
    match tag {
        NbtTag::End => "END".to_owned(),
        NbtTag::Byte(value) => format!("{value}b"),
        NbtTag::Short(value) => format!("{value}s"),
        NbtTag::Int(value) => value.to_string(),
        NbtTag::Long(value) => format!("{value}L"),
        NbtTag::Float(value) => format!("{value}f"),
        NbtTag::Double(value) => format!("{value}d"),
        NbtTag::String(value) => quote_macro_snbt(value),
        NbtTag::List(values) => format!(
            "[{}]",
            values
                .iter()
                .map(macro_nbt_to_string)
                .collect::<Vec<_>>()
                .join(",")
        ),
        NbtTag::Compound(compound) => {
            let mut entries = compound.child_tags.iter().collect::<Vec<_>>();
            entries.sort_unstable_by(|left, right| left.0.cmp(right.0));
            format!(
                "{{{}}}",
                entries
                    .into_iter()
                    .map(|(key, value)| format!(
                        "{}:{}",
                        quote_macro_snbt_key(key),
                        macro_nbt_to_string(value)
                    ))
                    .collect::<Vec<_>>()
                    .join(",")
            )
        }
        NbtTag::ByteArray(values) => format!(
            "[B;{}]",
            values
                .iter()
                .map(|value| format!("{value}B"))
                .collect::<Vec<_>>()
                .join(",")
        ),
        NbtTag::IntArray(values) => format!(
            "[I;{}]",
            values
                .iter()
                .map(i32::to_string)
                .collect::<Vec<_>>()
                .join(",")
        ),
        NbtTag::LongArray(values) => format!(
            "[L;{}]",
            values
                .iter()
                .map(|value| format!("{value}L"))
                .collect::<Vec<_>>()
                .join(",")
        ),
    }
}

fn quote_macro_snbt_key(value: &str) -> String {
    let allowed = !value.is_empty()
        && !value.eq_ignore_ascii_case("true")
        && !value.eq_ignore_ascii_case("false")
        && value.chars().enumerate().all(|(index, ch)| {
            if index == 0 {
                ch.is_ascii_alphabetic() || matches!(ch, '.' | '_')
            } else {
                ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '+' | '-')
            }
        });
    if allowed {
        value.to_owned()
    } else {
        quote_macro_snbt(value)
    }
}

fn quote_macro_snbt(value: &str) -> String {
    let mut quote = None;
    let mut escaped = String::with_capacity(value.len() + 2);
    for ch in value.chars() {
        match ch {
            '\\' => escaped.push_str("\\\\"),
            '"' | '\'' => {
                let delimiter = quote.get_or_insert(if ch == '"' { '\'' } else { '"' });
                if *delimiter == ch {
                    escaped.push('\\');
                }
                escaped.push(ch);
            }
            '\u{0008}' => escaped.push_str("\\b"),
            '\t' => escaped.push_str("\\t"),
            '\n' => escaped.push_str("\\n"),
            '\u{000c}' => escaped.push_str("\\f"),
            '\r' => escaped.push_str("\\r"),
            ch if ch < ' ' => {
                let _ = write!(escaped, "\\u{:04x}", u32::from(ch));
            }
            ch => escaped.push(ch),
        }
    }
    let delimiter = quote.unwrap_or('"');
    format!("{delimiter}{escaped}{delimiter}")
}
#[cfg(test)]
mod tests {
    use super::{DatapackManager, FunctionExecutionError};
    use crate::command::CommandSource;

    #[test]
    fn a_recipe_that_does_not_decode_fails_the_load() {
        let root = std::env::temp_dir().join(format!("pepo_bad_recipe_{}", std::process::id()));
        let recipes = root.join("bad/data/test/recipe");
        std::fs::create_dir_all(&recipes).expect("dirs");
        std::fs::write(
            root.join("bad/pack.mcmeta"),
            r#"{"pack":{"description":"bad","min_format":1,"max_format":9999}}"#,
        )
        .expect("mcmeta");
        std::fs::write(
            recipes.join("good.json"),
            r#"{"type":"minecraft:stonecutting","ingredient":"minecraft:stone","result":{"id":"minecraft:stone_slab"}}"#,
        )
        .expect("good");
        std::fs::write(
            recipes.join("broken.json"),
            r#"{"type":"minecraft:stonecutting"}"#,
        )
        .expect("broken");

        let errors = super::check_selected_packs(&root, &["file/bad".to_string()]);
        std::fs::remove_dir_all(&root).expect("cleanup");

        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].registry, "minecraft:recipe");
        assert_eq!(errors[0].element, "test:broken");
    }

    #[test]
    fn function_dispatch_releases_the_functions_lock() {
        let manager = DatapackManager::new();
        manager
            .functions
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(
                "test:reentrant".to_string(),
                vec!["first command".to_string(), "second command".to_string()].into(),
            );

        let mut visited = Vec::new();
        let source = CommandSource::dummy();
        let executed = manager
            .visit_function_lines("test:reentrant", &source, None, |line| {
                let functions = manager
                    .functions
                    .try_write()
                    .expect("function dispatch must not hold the functions read lock");
                drop(functions);
                visited.push(line.to_string());
            })
            .expect("execute function lines");

        assert_eq!(executed.executed_count, 2);
        assert_eq!(visited, ["first command", "second command"]);
    }

    #[test]
    fn function_resolution_preserves_unknown_errors_and_skips_missing_tag_entries() {
        let manager = DatapackManager::new();
        manager
            .functions
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(
                "test:known".to_string(),
                vec!["known command".to_string()].into(),
            );
        manager
            .function_tags
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(
                "test:mixed".to_string(),
                vec!["test:missing".to_string(), "test:known".to_string()],
            );

        let mut visited = Vec::new();
        let source = CommandSource::dummy();
        let executed = manager
            .visit_function_lines("#test:mixed", &source, None, |line| {
                visited.push(line.to_string());
            })
            .expect("execute function tag");
        assert_eq!(executed.executed_count, 1);
        assert_eq!(visited, ["known command"]);

        assert_eq!(
            manager
                .visit_function_lines("test:missing", &source, None, |_| {})
                .expect_err("unknown function must fail"),
            FunctionExecutionError::UnknownFunction("test:missing".to_owned())
        );
        assert_eq!(
            manager
                .visit_function_lines("#test:missing", &source, None, |_| {})
                .expect_err("unknown function tag must fail"),
            FunctionExecutionError::UnknownFunction("#test:missing".to_owned())
        );
    }

    #[test]
    fn read_pack_mcmeta_parses_known_packs() {
        let temp_dir = tempfile::tempdir().expect("tempdir");
        let pack_path = temp_dir.path();

        // 1. Test root known_packs array
        let mcmeta_content = r#"{
            "pack": {
                "description": "Test Pack",
                "pack_format": 61
            },
            "known_packs": [
                {
                    "namespace": "example",
                    "id": "content",
                    "version": "1.0.0"
                }
            ]
        }"#;
        std::fs::write(pack_path.join("pack.mcmeta"), mcmeta_content).unwrap();

        let (desc, format, known_packs) = super::read_pack_mcmeta(pack_path);
        assert_eq!(desc, "Test Pack");
        assert_eq!(format, 61);
        assert_eq!(known_packs.len(), 1);
        assert_eq!(known_packs[0].namespace, "example");
        assert_eq!(known_packs[0].id, "content");
        assert_eq!(known_packs[0].version, "1.0.0");

        // 2. Test nested pack.known_packs
        let mcmeta_content_nested = r#"{
            "pack": {
                "description": "Nested Pack",
                "pack_format": 61,
                "known_packs": [
                    {
                        "namespace": "nested",
                        "id": "pack",
                        "version": "2.0.0"
                    }
                ]
            }
        }"#;
        std::fs::write(pack_path.join("pack.mcmeta"), mcmeta_content_nested).unwrap();

        let (_, _, known_packs) = super::read_pack_mcmeta(pack_path);
        assert_eq!(known_packs.len(), 1);
        assert_eq!(known_packs[0].namespace, "nested");
        assert_eq!(known_packs[0].id, "pack");
        assert_eq!(known_packs[0].version, "2.0.0");
    }

    #[test]
    fn resolve_enabled_features_works() {
        // Default only vanilla
        let default_features = DatapackManager::resolve_enabled_features(&[]);
        assert_eq!(default_features, ["minecraft:vanilla"]);

        // With minecart improvements
        let minecart_features =
            DatapackManager::resolve_enabled_features(&["file/minecart_improvements".to_string()]);
        assert_eq!(
            minecart_features,
            ["minecraft:vanilla", "minecraft:minecart_improvements"]
        );

        // Multiple experimental features
        let multi_features = DatapackManager::resolve_enabled_features(&[
            "trade_rebalance".to_string(),
            "redstone_experiments".to_string(),
            "file/bundle".to_string(),
        ]);
        assert_eq!(
            multi_features,
            [
                "minecraft:vanilla",
                "minecraft:trade_rebalance",
                "minecraft:redstone_experiments",
                "minecraft:bundle"
            ]
        );
    }

    fn count_files(dir: &std::path::Path, extension: &str) -> usize {
        std::fs::read_dir(dir).map_or(0, |entries| {
            entries
                .flatten()
                .map(|entry| {
                    let path = entry.path();
                    if path.is_dir() {
                        count_files(&path, extension)
                    } else {
                        usize::from(path.extension().is_some_and(|ext| ext == extension))
                    }
                })
                .sum()
        })
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn vanilla_datapack_coverage_test() {
        let datapack_path = std::env::current_exe()
            .unwrap()
            .with_file_name("assets")
            .join("datapack");
        let datapack_path = if datapack_path.is_dir() {
            datapack_path
        } else {
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/datapack")
        };
        if !datapack_path.join("data/minecraft").is_dir() {
            return;
        }

        let mut recipes = Vec::new();
        let mut functions = std::collections::HashMap::new();
        let mut function_tags = std::collections::HashMap::new();
        let mut test_instances = std::collections::HashMap::new();
        let mut damage_types = std::collections::HashMap::new();
        let mut context_int_providers = std::collections::HashMap::new();
        let mut context_float_providers = std::collections::HashMap::new();
        let mut loot_tables = std::collections::HashMap::new();
        let mut dynamic_registries = std::collections::HashMap::new();
        let mut trade_registry = super::TradeRegistry::new();
        let mut advancements = std::collections::HashMap::new();
        let mut predicates = std::collections::HashMap::new();
        let mut item_modifiers = std::collections::HashMap::new();
        let mut slot_sources = std::collections::HashMap::new();
        let mut tags = std::collections::HashMap::new();

        let mut acc = super::PackContentAccumulators {
            recipes: &mut recipes,
            functions: &mut functions,
            function_tags: &mut function_tags,
            test_instances: &mut test_instances,
            damage_types: &mut damage_types,
            context_int_providers: &mut context_int_providers,
            context_float_providers: &mut context_float_providers,
            loot_tables: &mut loot_tables,
            dynamic_registries: &mut dynamic_registries,
            trade_registry: &mut trade_registry,
            advancements: &mut advancements,
            predicates: &mut predicates,
            item_modifiers: &mut item_modifiers,
            slot_sources: &mut slot_sources,
            tags: &mut tags,
        };

        let mut counts = super::PackContentCounts::default();
        super::load_pack_contents(&datapack_path, &mut acc, &mut counts);
        let minecraft = datapack_path.join("data/minecraft");
        let recipe_files = count_files(&minecraft.join("recipe"), "json");
        let loot_table_files = count_files(&minecraft.join("loot_table"), "json");
        let advancement_files = count_files(&minecraft.join("advancement"), "json");
        let structure_files = count_files(&minecraft.join("structure"), "nbt");
        assert_eq!(
            counts.recipes, recipe_files,
            "all vanilla recipes must load"
        );
        assert_eq!(
            counts.loot_tables, loot_table_files,
            "all vanilla loot tables must load"
        );
        assert_eq!(
            counts.advancements, advancement_files,
            "all vanilla advancements must load"
        );
        assert_eq!(
            counts.structures, structure_files,
            "all vanilla structures must load"
        );
        assert_eq!(
            counts.template_pools, 245,
            "all vanilla template pools must load"
        );
        assert_eq!(
            counts.processor_lists, 40,
            "all vanilla processor lists must load"
        );
        assert_eq!(
            counts.damage_types, 51,
            "all vanilla damage types must load"
        );
        assert_eq!(
            counts.int_providers, 26,
            "all vanilla int providers must load"
        );
        assert_eq!(
            counts.float_providers, 4,
            "all vanilla float providers must load"
        );
        assert_eq!(
            counts.test_instances, 1,
            "all vanilla test instances must load"
        );
        assert!(
            counts.dynamic_registries >= 2080,
            "all vanilla dynamic registry entries must load"
        );
        assert!(counts.tags >= 1406, "all vanilla tags must load");
        assert_eq!(counts.predicates, 3, "all vanilla predicates must load");
    }

    #[test]
    fn bundled_trade_rebalance_coverage_test() {
        if let Some(pack_path) = super::find_bundled_datapack_dir("trade_rebalance") {
            let mut recipes = Vec::new();
            let mut functions = std::collections::HashMap::new();
            let mut function_tags = std::collections::HashMap::new();
            let mut test_instances = std::collections::HashMap::new();
            let mut damage_types = std::collections::HashMap::new();
            let mut context_int_providers = std::collections::HashMap::new();
            let mut context_float_providers = std::collections::HashMap::new();
            let mut loot_tables = std::collections::HashMap::new();
            let mut dynamic_registries = std::collections::HashMap::new();
            let mut trade_registry = super::TradeRegistry::new();
            let mut advancements = std::collections::HashMap::new();
            let mut predicates = std::collections::HashMap::new();
            let mut item_modifiers = std::collections::HashMap::new();
            let mut slot_sources = std::collections::HashMap::new();
            let mut tags = std::collections::HashMap::new();

            let mut acc = super::PackContentAccumulators {
                recipes: &mut recipes,
                functions: &mut functions,
                function_tags: &mut function_tags,
                test_instances: &mut test_instances,
                damage_types: &mut damage_types,
                context_int_providers: &mut context_int_providers,
                context_float_providers: &mut context_float_providers,
                loot_tables: &mut loot_tables,
                dynamic_registries: &mut dynamic_registries,
                trade_registry: &mut trade_registry,
                advancements: &mut advancements,
                predicates: &mut predicates,
                item_modifiers: &mut item_modifiers,
                slot_sources: &mut slot_sources,
                tags: &mut tags,
            };

            let mut counts = super::PackContentCounts::default();
            super::load_pack_contents(&pack_path, &mut acc, &mut counts);
            assert!(counts.trades > 0, "trade rebalance must load trades");
            assert!(
                counts.trade_tags > 0,
                "trade rebalance must load trade tags"
            );
            assert!(
                counts.loot_tables > 0,
                "trade rebalance must load loot tables"
            );
        }
    }

    #[test]
    fn datapack_manager_dynamic_registry_and_tag_test() {
        let manager = super::DatapackManager::new();
        assert!(
            manager
                .dynamic_registry_manager
                .get_synced_registries()
                .len()
                >= 30
        );
        let synced = manager.get_all_synced_registries();
        assert!(
            synced
                .iter()
                .any(|r| r.registry_id == "minecraft:painting_variant")
        );
        assert!(
            synced
                .iter()
                .any(|r| r.registry_id == "minecraft:wolf_variant")
        );
    }
}
