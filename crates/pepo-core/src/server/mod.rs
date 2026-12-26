use crate::block::registry::BlockRegistry;
use crate::command::commands::default_dispatcher;
use crate::command::commands::defaultgamemode::DefaultGamemode;
use crate::data::VanillaData;
use crate::data::player_server::ServerPlayerData;
use crate::entity::NBTStorage;
use crate::item::registry::ItemRegistry;
use crate::net::authentication::fetch_mojang_public_keys;
use crate::net::{ClientPlatform, DisconnectReason, EncryptionError, GameProfile, PlayerConfig};
use crate::plugin::PluginManager;
use crate::plugin::loader::PluginLoader;
use crate::plugin::player::player_login::PlayerLoginEvent;
use crate::plugin::server::server_broadcast::ServerBroadcastEvent;
use crate::server::tick_rate_manager::ServerTickRateManager;
use crate::world::WorldPortal;
use crate::world::custom_bossbar::CustomBossbars;
use crate::{
    command::node::dispatcher::CommandDispatcher, entity::player::Player, world::World,
    world::map::MapManager,
};
use arc_swap::ArcSwap;
use connection_cache::{CachedBranding, CachedStatus};
use key_store::KeyStore;
use pepo_config::{AdvancedConfiguration, BasicConfiguration, TelemetryConfig};
use pepo_data::dimension::Dimension;
use pepo_util::permission::PermissionManager;
use pepo_util::text::color::NamedColor;
use pepo_world::dimension::into_level;
use pepo_world::world::WorldPortalExt;
use tracing::{debug, error, info, warn};

use pepo_protocol::java::client::login::CEncryptionRequest;
use pepo_protocol::java::client::play::{CChangeDifficulty, CTabList};
use pepo_protocol::{ClientPacket, java::client::config::CPluginMessage};
use pepo_util::Difficulty;
use pepo_util::text::TextComponent;
use pepo_world::world_info::anvil::{
    AnvilLevelInfo, LEVEL_DAT_BACKUP_FILE_NAME, LEVEL_DAT_FILE_NAME,
};
use pepo_world::world_info::{LevelData, WorldInfoError, WorldInfoReader, WorldInfoWriter};
use rand::seq::IndexedRandom;
use rayon::prelude::*;
use rsa::PublicKey as RsaPublicKey;
use std::fs;
use std::net::IpAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicI64, AtomicU32};
use std::{future::Future, sync::atomic::Ordering, time::Duration};
use tokio::sync::OnceCell;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;

pub mod builtin_game_tests;
mod connection_cache;
mod custom_dimensions;
pub(crate) mod debug_profiler;
pub mod enchantment;
mod key_store;
pub mod online_profiles;
pub mod recipe;
mod saved_data;
pub mod scheduler;
pub mod seasonal_events;
pub mod server_test_manager;
pub mod session_key_exchange;
pub mod tick_rate_manager;
pub mod ticker;
pub mod watchdog;

pub use recipe::RecipeManager;

use crate::data::advancement_data::AdvancementManager;

/// Represents a Minecraft server instance.
#[repr(C)]
pub struct Server {
    pub basic_config: BasicConfiguration,
    pub advanced_config: AdvancedConfiguration,
    pub telemetry_config: TelemetryConfig,

    pub data: VanillaData,

    /// Plugin manager
    pub plugin_manager: Arc<PluginManager>,

    /// Permission manager for the server.
    pub permission_manager: Arc<PermissionManager>,

    /// Handles cryptographic keys for secure communication.
    key_store: OnceCell<Arc<KeyStore>>,
    /// Bedrock OIDC provider keys, fetched on startup for 1.26.10+ token validation.
    pub bedrock_oidc_keys: Arc<OnceCell<(String, pepo_auth::jwt::Jwks)>>,
    /// Cached Bedrock server private key (process-lifetime). Generated on first Bedrock login and reused.
    /// Manages server status information.
    listing: std::sync::Mutex<CachedStatus>,
    /// Saves server branding information.
    branding: CachedBranding,
    /// Saves and dispatches commands to appropriate handlers.
    pub command_dispatcher: ArcSwap<CommandDispatcher>,
    /// Block behaviour.
    pub block_registry: Arc<BlockRegistry>,
    /// Item behaviour.
    pub item_registry: Arc<ItemRegistry>,
    /// Manages multiple worlds within the server.
    pub worlds: ArcSwap<Vec<Arc<World>>>,
    /// All the dimensions that exist on the server.
    pub dimensions: Vec<Dimension>,
    /// Assigns unique IDs to containers.
    container_id: AtomicU32,
    pub recipe_manager: Arc<recipe::RecipeManager>,
    pub datapack_manager: Arc<crate::data::datapack::DatapackManager>,
    pub enchantment_manager: Arc<enchantment::EnchantmentManager>,
    /// Assigns unique IDs to maps.
    map_id: AtomicI32,
    /// Mojang's public keys, used for chat session signing
    /// Pulled from Mojang API on startup
    pub mojang_public_keys: ArcSwap<Vec<RsaPublicKey>>,
    /// The server's custom bossbars
    pub bossbars: std::sync::Mutex<CustomBossbars>,
    /// Manages all maps on the server
    pub map_manager: MapManager,
    /// The default gamemode when a player joins the server (reset every restart)
    pub defaultgamemode: std::sync::Mutex<DefaultGamemode>,
    /// Manages player data storage
    pub player_data_storage: ServerPlayerData,
    /// Command storage for `/data` command
    pub command_storage:
        std::sync::Mutex<std::collections::HashMap<String, pepo_nbt::compound::NbtCompound>>,
    /// Global server stopwatches
    pub stopwatches: std::sync::Mutex<crate::world::stopwatches::Stopwatches>,
    /// Global server random sequences
    pub random_sequences: std::sync::Mutex<crate::world::random_sequences::RandomSequences>,
    // Manages player advancement
    pub advancement_manager: Arc<AdvancementManager>,
    // Whether the server whitelist is on or off
    pub white_list: AtomicBool,
    /// Manages the server's tick rate, freezing, and sprinting
    pub tick_rate_manager: Arc<ServerTickRateManager>,
    /// Stores the duration of the last 100 ticks for performance analysis
    pub tick_times_nanos: std::sync::Mutex<[i64; 100]>,
    /// Aggregated tick times for efficient rolling average calculation
    pub aggregated_tick_times_nanos: AtomicI64,
    /// Total number of ticks processed by the server
    pub tick_count: AtomicI32,
    /// Owns the server-wide tick profiling session used by `/debug`.
    pub(crate) debug_profiler: debug_profiler::DebugProfiler,
    /// Random unique Server ID used by Bedrock Edition
    pub server_guid: u64,
    /// Player idle timeout in minutes (0 = disabled)
    pub player_idle_timeout: AtomicI32,
    /// Manages scheduled tasks (e.g. from plugins)
    /// Manages scheduled datapack functions (`/schedule`)
    pub scheduled_functions: Arc<crate::server::scheduler::ScheduledFunctionQueue>,
    tasks: TaskTracker,
    /// Portal transitions started in the running tick, see [`Self::finish_portal_transitions`].
    portal_transitions: std::sync::Mutex<Vec<JoinHandle<()>>>,
    pub runtime: tokio::runtime::Handle,
    /// Dedicated Rayon thread pool for synchronous world and entity simulation (ticks).
    pub simulation_pool: Arc<rayon::ThreadPool>,
    /// Dedicated Rayon thread pool for background CPU computation (RSA, Bedrock crypto, compression).
    pub compute_pool: Arc<rayon::ThreadPool>,
    pub management_hub: Arc<crate::net::management::hub::ManagementHub>,
    /// Cancelled when this server should stop. A child of [`crate::STOP_INTERRUPT`], so a
    /// process-wide stop reaches it, while an integrated server can stop without ending the
    /// process.
    pub stop_token: CancellationToken,
    /// Set once shutdown closes admission, so the shutdown kick pass sees every admitted player.
    admission_closed: std::sync::RwLock<bool>,
    /// The profiles that are joining or in the game: each is there at most once.
    pub online_profiles: online_profiles::OnlineProfiles<Player>,
    /// Stores the latest available Pepo release if the startup update checker found a newer version.
    pub available_update: std::sync::OnceLock<crate::update_checker::GitHubRelease>,
    /// The newest release that fixes a security problem this server still has, when there is one.
    pub security_update: std::sync::Mutex<Option<crate::update_checker::SecurityNotice>>,
    /// Counts the Java connections that have not finished logging in.
    pub connection_limiter: Arc<crate::net::connection_limiter::ConnectionLimiter>,

    // world stuff which maybe should be put into a struct
    pub level_info: Arc<ArcSwap<LevelData>>,
    world_info_writer: Arc<dyn WorldInfoWriter>,
    /// Holds the exclusive `session.lock` of the world folder for the life of the server (vanilla `DirectoryLock`).
    _session_lock: std::fs::File,
}

/// Vanilla `DirectoryLock.create`: `<world>/session.lock` holds the UTF-8 snowman and is locked exclusively, so a second server on the
/// same world refuses to start ("already locked (possibly by other Minecraft instance?)").
fn acquire_session_lock(world_path: &std::path::Path) -> Result<std::fs::File, WorldInfoError> {
    use std::io::Write;
    std::fs::create_dir_all(world_path)?;
    let path = world_path.join("session.lock");
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)?;
    file.write_all("\u{2603}".as_bytes())?;
    file.sync_all()?;
    if file.try_lock().is_err() {
        return Err(WorldInfoError::IoError(std::io::Error::new(
            std::io::ErrorKind::WouldBlock,
            format!(
                "{}: already locked (possibly by other Minecraft instance?)",
                path.display()
            ),
        )));
    }
    Ok(file)
}

/// Reads the noise generator documents of the packs a start with this selection loads (the enabled ones and the world
/// packs not listed yet) and makes the generators created afterwards use them. Vanilla reads worldgen registries only
/// at startup.
fn install_pack_worldgen(world_path: &std::path::Path, enabled: &[String], disabled: &[String]) {
    let datapacks = world_path.join("datapacks");
    let mut selected = enabled.to_vec();
    let mut discovered: Vec<String> = fs::read_dir(&datapacks)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.path().is_dir())
        .map(|entry| format!("file/{}", entry.file_name().to_string_lossy()))
        .filter(|name| !selected.contains(name) && !disabled.contains(name))
        .collect();
    discovered.sort();
    selected.append(&mut discovered);
    let pack = crate::data::datapack::load_worldgen_documents(&datapacks, &selected);
    pepo_world::generation::pack::install((!pack.is_empty()).then_some(pack));
}

impl Server {
    #[expect(clippy::too_many_lines)]
    pub async fn new(
        basic_config: BasicConfiguration,
        advanced_config: AdvancedConfiguration,
        telemetry_config: TelemetryConfig,
        vanilla_data: VanillaData,
        plugin_loaders: Vec<Arc<dyn PluginLoader>>,
    ) -> Result<Arc<Self>, WorldInfoError> {
        let permission_manager = Arc::new(PermissionManager::new());
        // First register the default commands. After that, plugins can put in their own.
        let command_dispatcher = ArcSwap::from_pointee(default_dispatcher(
            &permission_manager,
            &advanced_config.commands,
        ));

        crate::command::set_broadcast_console_to_ops(
            advanced_config.commands.broadcast_console_to_ops,
        );
        crate::command::set_broadcast_rcon_to_ops(advanced_config.networking.rcon.broadcast_to_ops);

        let world_path = basic_config.get_world_path();
        // before anything in the world is read or written: a link in it would take that outside the folder
        if let Err(err) = pepo_world::symlinks::validate_world_folder(
            &world_path,
            std::path::Path::new(pepo_world::symlinks::ALLOWED_SYMLINKS_FILE),
        ) {
            error!("Failed to load the world: {err}");
            std::process::exit(1);
        }
        let session_lock = acquire_session_lock(&world_path)?;

        let block_registry = super::block::registry::default_registry();

        // a world saved by an older version: vanilla's folder layout and saved data files, before anything reads them
        if let Err(err) = pepo_world::datafix::upgrade_world_folder(&world_path) {
            error!("Failed to upgrade the world folder, nothing else was changed: {err}");
            std::process::exit(1);
        }

        // data pack noise generators are read before the generators that use them exist
        pepo_world::generation::pack::install(None);
        let level_info = match AnvilLevelInfo.read_world_info(&world_path) {
            Ok(level_info) => {
                let dat_path = world_path.join(LEVEL_DAT_FILE_NAME);
                if dat_path.exists() {
                    let backup_path = world_path.join(LEVEL_DAT_BACKUP_FILE_NAME);
                    if let Err(err) = fs::copy(&dat_path, &backup_path) {
                        warn!("Failed to create backup {LEVEL_DAT_BACKUP_FILE_NAME}: {err}");
                    }
                }
                level_info
            }
            Err(WorldInfoError::InfoNotFound) => {
                warn!(
                    "No {LEVEL_DAT_FILE_NAME} in {}, creating a new world with seed {}",
                    world_path.display(),
                    basic_config.seed.0 as i64
                );
                // vanilla reads these properties only when it creates the world
                let mut world_gen_settings =
                    pepo_world::world_info::WorldGenSettings::from_properties(
                        &basic_config.level_type,
                        &basic_config.generator_settings,
                        basic_config.seed,
                    );
                world_gen_settings.generate_structures = basic_config.generate_structures;
                let split = |list: &str| -> Vec<String> {
                    list.split(',')
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(ToString::to_string)
                        .collect()
                };
                let enabled = split(&basic_config.initial_enabled_packs);
                let disabled = split(&basic_config.initial_disabled_packs);
                // the spawn search of a new world already needs the packs' noise generators
                install_pack_worldgen(&world_path, &enabled, &disabled);
                let mut default_data = LevelData::new_world(world_gen_settings, basic_config.seed);
                default_data.data_packs.enabled = enabled;
                default_data.data_packs.disabled = disabled;
                // the vanilla pack is required
                if !default_data
                    .data_packs
                    .enabled
                    .iter()
                    .any(|p| p == "vanilla")
                {
                    default_data
                        .data_packs
                        .enabled
                        .insert(0, "vanilla".to_string());
                    default_data.data_packs.disabled.retain(|p| p != "vanilla");
                }
                if basic_config.hardcore {
                    // vanilla creates a hardcore world on hard and does not lock the difficulty
                    default_data.difficulty = Difficulty::Hard;
                    default_data.hardcore = true;
                }
                AnvilLevelInfo.write_world_info(&default_data, &world_path)?;
                default_data
            }
            Err(
                error @ (WorldInfoError::UnsupportedDataVersion(_)
                | WorldInfoError::UnsupportedLevelVersion(_)),
            ) => {
                error!("Failed to load world info!");
                error!("{error}");
                error!("Unsupported world version! See the logs for more info.");
                return Err(error);
            }
            Err(error) => {
                error!("Failed to load the world data in {}!", world_path.display());
                error!("{error}");
                error!(
                    "Refusing to continue: a default world would generate different terrain on top of the existing region files. Restore {LEVEL_DAT_FILE_NAME} from {LEVEL_DAT_BACKUP_FILE_NAME}, which also holds a copy of the world seed, or move the world folder aside to start a new world."
                );
                error!("Failed to load the world data! See the logs for more info.");
                return Err(error);
            }
        };

        let mut level_info = level_info;
        if basic_config.hardcore {
            level_info.difficulty = Difficulty::Hard;
            level_info.difficulty_locked = true;
            if let Err(err) = AnvilLevelInfo.write_world_info(&level_info, &world_path) {
                error!("Failed to persist hardcore difficulty fix: {err}");
            }
        } else {
            // `DedicatedServer.forceDifficulty`: the configured difficulty replaces the saved one on every start,
            // even when the difficulty is locked.
            level_info.difficulty = basic_config.default_difficulty;
        }

        install_pack_worldgen(
            &world_path,
            &level_info.data_packs.enabled,
            &level_info.data_packs.disabled,
        );
        let seed = level_info.world_gen_settings.seed;
        let level_info = Arc::new(ArcSwap::new(Arc::new(level_info)));

        let listing = std::sync::Mutex::new(CachedStatus::new(
            &basic_config,
            &advanced_config.networking.java.motd,
            advanced_config.networking.java.max_players,
        ));
        let defaultgamemode = std::sync::Mutex::new(DefaultGamemode {
            gamemode: basic_config.default_gamemode,
        });
        let players_dir = world_path.join("players");
        let player_data_storage = ServerPlayerData::new(
            players_dir.join("data"),
            Duration::from_secs(advanced_config.player_data.save_player_cron_interval),
            advanced_config.player_data.save_player_data,
        );
        let advancement_manager = Arc::new(AdvancementManager::new(
            players_dir.clone(),
            advanced_config.advancement.enabled,
            advanced_config.advancement.save_advancements,
        ));
        let white_list = AtomicBool::new(basic_config.white_list);

        let tick_rate_manager = Arc::new(ServerTickRateManager::new(basic_config.tps));

        let dimensions = {
            let mut dimensions = vec![Dimension::OVERWORLD];
            if basic_config.allow_nether {
                dimensions.push(Dimension::THE_NETHER);
            }
            if basic_config.allow_end {
                dimensions.push(Dimension::THE_END);
            }
            dimensions
        };
        info!(
            "Enabled dimensions: {:?}",
            dimensions
                .iter()
                .map(|d| d.minecraft_name)
                .collect::<Vec<_>>()
        );

        let management_settings = Arc::new(crate::net::management::hub::ManagementSettings::new(
            &basic_config,
            &advanced_config,
            &advanced_config.networking.management,
        ));
        let management_hub = Arc::new(crate::net::management::hub::ManagementHub::new(
            management_settings,
        ));

        let cpus = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
        let simulation_pool = Arc::new(
            rayon::ThreadPoolBuilder::new()
                .num_threads(cpus)
                .thread_name(|i| format!("Simulation-{i}"))
                .build()
                .map_err(|e| WorldInfoError::IoError(std::io::Error::other(e)))?,
        );
        let compute_threads = (cpus / 2).clamp(2, 8);
        let compute_pool = Arc::new(
            rayon::ThreadPoolBuilder::new()
                .num_threads(compute_threads)
                .thread_name(|i| format!("Compute-{i}"))
                .build()
                .map_err(|e| WorldInfoError::IoError(std::io::Error::other(e)))?,
        );

        let random_sequences =
            crate::world::random_sequences::RandomSequences::load(&basic_config.get_world_path());
        let connection_limiter = Arc::new(crate::net::connection_limiter::ConnectionLimiter::new(
            advanced_config.networking.java.connection_limiter.clone(),
            advanced_config.networking.proxy.enabled,
        ));
        let server = Self {
            basic_config,
            advanced_config,
            telemetry_config,
            data: vanilla_data,
            plugin_manager: Arc::new(PluginManager::new(plugin_loaders)),
            permission_manager,
            container_id: 0.into(),
            recipe_manager: Arc::new(recipe::RecipeManager::new()),
            datapack_manager: Arc::new(crate::data::datapack::DatapackManager::new()),
            enchantment_manager: Arc::new(enchantment::EnchantmentManager::new()),
            map_id: level_info.load().map_id.into(),
            worlds: ArcSwap::from_pointee(vec![]),
            dimensions,
            command_dispatcher,
            block_registry: block_registry.clone(),
            item_registry: super::item::items::default_registry(),
            key_store: OnceCell::new(),
            bedrock_oidc_keys: Arc::new(OnceCell::new()),
            listing,
            branding: CachedBranding::new(),
            bossbars: std::sync::Mutex::new(CustomBossbars::new()),
            map_manager: MapManager::new(),
            defaultgamemode,
            player_data_storage,
            command_storage: std::sync::Mutex::new(std::collections::HashMap::new()),
            stopwatches: std::sync::Mutex::new(crate::world::stopwatches::Stopwatches::new()),
            random_sequences: std::sync::Mutex::new(random_sequences),
            advancement_manager,
            white_list,
            tick_rate_manager,
            tick_times_nanos: std::sync::Mutex::new([0; 100]),
            aggregated_tick_times_nanos: AtomicI64::new(0),
            tick_count: AtomicI32::new(0),
            debug_profiler: debug_profiler::DebugProfiler::new(),
            tasks: TaskTracker::new(),
            portal_transitions: std::sync::Mutex::default(),
            stop_token: crate::STOP_INTERRUPT.child_token(),
            admission_closed: std::sync::RwLock::new(false),
            online_profiles: online_profiles::OnlineProfiles::default(),
            runtime: tokio::runtime::Handle::current(),
            simulation_pool,
            compute_pool,
            scheduled_functions: Arc::new(crate::server::scheduler::ScheduledFunctionQueue::new()),
            server_guid: rand::random(),
            player_idle_timeout: AtomicI32::new(0),
            mojang_public_keys: ArcSwap::from_pointee(Vec::new()),
            world_info_writer: Arc::new(AnvilLevelInfo),
            _session_lock: session_lock,
            level_info,
            management_hub,
            available_update: std::sync::OnceLock::new(),
            security_update: std::sync::Mutex::new(None),
            connection_limiter,
        };
        let server = Arc::new(server);
        crate::command::registry_lookup::install(
            server.datapack_manager.clone(),
            server.recipe_manager.clone(),
        );

        // Fetch / generate keys in background tasks to avoid blocking startup
        let server_clone = server.clone();
        server.spawn_task(async move {
            let key_store = Arc::new(KeyStore::new());
            let _ = server_clone.key_store.set(key_store);
        });

        if server.basic_config.allow_chat_reports {
            let server_clone = server.clone();
            server.spawn_task(async move {
                let auth_config = server_clone
                    .advanced_config
                    .networking
                    .java
                    .authentication
                    .clone();
                let keys = fetch_mojang_public_keys(&auth_config)
                    .await
                    .unwrap_or_else(|e| {
                        error!("Failed to fetch Mojang keys: {e}");
                        Vec::new()
                    });
                server_clone.mojang_public_keys.store(Arc::new(keys));
            });
        }

        if server.advanced_config.networking.bedrock.online_mode
            && server
                .advanced_config
                .networking
                .bedrock
                .authentication
                .enabled
        {
            let server_clone = server.clone();
            server.spawn_task(async move {
                let auth = server_clone
                    .advanced_config
                    .networking
                    .bedrock
                    .authentication
                    .clone();
                let keys = match pepo_auth::jwt::fetch_oidc_jwks(
                    auth.url.as_deref(),
                    auth.connect_timeout,
                    auth.read_timeout,
                )
                .await
                {
                    Ok(keys) => keys,
                    Err(error) => {
                        error!("Failed to fetch Bedrock OIDC keys: {error}");
                        (String::new(), pepo_auth::jwt::Jwks { keys: Vec::new() })
                    }
                };
                let _ = server_clone.bedrock_oidc_keys.set(keys);
            });
        }

        let mut worlds_vec = Vec::new();
        let shared_scoreboard: Arc<std::sync::Mutex<crate::world::scoreboard::Scoreboard>> =
            Arc::default();
        for dim in &server.dimensions {
            info!(
                "Loading {}",
                TextComponent::text(dim.minecraft_name.to_string())
                    .color_named(NamedColor::DarkGreen)
                    .to_pretty_console()
            );
            let config = Arc::new(server.advanced_config.world.clone());
            let level = into_level(dim.clone(), &config, world_path.clone(), seed);
            let world = Arc::new(World::load_with_scoreboard(
                level.clone(),
                server.level_info.clone(),
                dim.clone(),
                block_registry.clone(),
                Arc::downgrade(&server),
                shared_scoreboard.clone(),
            ));
            let portal: Arc<dyn WorldPortalExt> = Arc::new(WorldPortal(world.clone()));
            level.world_portal.store(Arc::new(Some(portal)));
            worlds_vec.push(world);
        }

        for world in &worlds_vec {
            let mut world_init_event =
                crate::plugin::api::events::world::world_init::WorldInitEvent::new(world.clone());
            server
                .plugin_manager
                .fire(&server, &mut world_init_event)
                .await;

            let mut world_load_event =
                crate::plugin::api::events::world::world_load::WorldLoadEvent::new(world.clone());
            server
                .plugin_manager
                .fire(&server, &mut world_load_event)
                .await;
        }

        server.worlds.store(Arc::new(worlds_vec));
        server.load_saved_data(&world_path);
        info!("All worlds loaded successfully.");

        // vanilla `MinecraftServer.configurePackRepository`: new world packs are enabled on every start
        // vanilla `MinecraftServer.configurePackRepository`: new world packs are enabled on every start. A pack whose
        // registry elements do not decode fails vanilla's load (the server stops); Pepo logs the errors and starts
        // without the failing packs, keeping new failing packs unselected.
        let mut enabled_packs = server.discover_new_packs();
        let errors = crate::data::datapack::check_selected_packs(
            &world_path.join("datapacks"),
            &enabled_packs,
        );
        let mut skipped: Vec<String> = Vec::new();
        if !errors.is_empty() {
            error!(
                "{}",
                crate::data::datapack::registry_check::format_registry_errors(&errors)
            );
            skipped = errors.into_iter().map(|e| e.pack).collect();
            skipped.sort();
            skipped.dedup();
            let previously = server.level_info.load().data_packs.enabled.clone();
            enabled_packs.retain(|p| !skipped.contains(p) || previously.contains(p));
            warn!("Starting without the data packs that failed to load: {skipped:?}");
        }
        server.level_info.rcu(|level_info| {
            let mut new_info = (**level_info).clone();
            new_info.data_packs.enabled.clone_from(&enabled_packs);
            new_info
        });
        enabled_packs.retain(|p| !skipped.contains(p));
        server
            .datapack_manager
            .load_all(&world_path, &enabled_packs, &server.recipe_manager);

        // vanilla `createLevels`: a level per `LevelStem` of the data packs' `minecraft:dimension` registry
        for world in server.load_datapack_dimensions(&world_path) {
            let mut world_init_event =
                crate::plugin::api::events::world::world_init::WorldInitEvent::new(world.clone());
            server
                .plugin_manager
                .fire(&server, &mut world_init_event)
                .await;
            let mut world_load_event =
                crate::plugin::api::events::world::world_load::WorldLoadEvent::new(world);
            server
                .plugin_manager
                .fire(&server, &mut world_load_event)
                .await;
        }

        // Force-loaded chunks restored from `chunk_tickets.dat` keep their entities live without a watching player.
        // This runs after the data packs are loaded: the entities (items with a pack's enchantments, ...) are parsed
        // against the packs' registries (before, the restore task raced the pack load and dropped such equipment).
        for world in server.worlds.load().iter() {
            let forced: Vec<_> = world
                .forced_chunks
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .iter()
                .copied()
                .collect();
            world.spawn_forced_entity_chunks(forced);
        }

        let source = crate::command::CommandSender::Console.into_source(&server);
        let _ = server
            .datapack_manager
            .execute_function(&server, &source, "#minecraft:load");

        Ok(server)
    }

    /// Spawns a task associated with this server. All tasks spawned with this method are awaited
    /// when the server stops. This means tasks should complete in a reasonable (no looping) amount of time.
    pub fn spawn_task<F>(&self, task: F) -> JoinHandle<F::Output>
    where
        F: Future + Send + 'static,
        F::Output: Send + 'static,
    {
        self.tasks.spawn_on(task, &self.runtime)
    }

    pub fn add_portal_transition(&self, task: JoinHandle<()>) {
        self.portal_transitions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(task);
    }

    /// Vanilla moves a traveller inside the tick that used the portal. Waits for this tick's transitions, so that with a
    /// loaded destination the arrival is in the same tick; one that has to load or generate chunks goes on in the
    /// background instead of stalling the server.
    fn finish_portal_transitions(&self) {
        const BUDGET: std::time::Duration = std::time::Duration::from_millis(40);

        let tasks = std::mem::take(
            &mut *self
                .portal_transitions
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        );
        if tasks.is_empty() {
            return;
        }
        let wait = async {
            let all = async {
                for task in tasks {
                    let _ = task.await;
                }
            };
            // dropping a `JoinHandle` leaves its task running
            let _ = tokio::time::timeout(BUDGET, all).await;
        };
        if tokio::runtime::Handle::try_current().is_ok() {
            tokio::task::block_in_place(|| self.runtime.block_on(wait));
        } else {
            self.runtime.block_on(wait);
        }
    }

    pub fn get_world_from_dimension(&self, dimension: &Dimension) -> Arc<World> {
        let worlds = self.worlds.load();
        worlds
            .iter()
            .find(|w| w.dimension.minecraft_name == dimension.minecraft_name)
            .cloned()
            .or_else(|| worlds.first().cloned())
            .unwrap_or_else(|| {
                error!("No default world exists");
                std::process::exit(1);
            })
    }

    pub fn create_world(self: &Arc<Self>, name: String, dimension: Dimension) -> Arc<World> {
        {
            let worlds = self.worlds.load();
            let world = worlds
                .iter()
                .find(|w| w.get_world_name() == name && w.dimension == dimension)
                .cloned();
            if let Some(world) = world {
                return world;
            }
        }

        let world_path = self.basic_config.get_world_path().join(name);
        let registry = self.block_registry.clone();
        let l_info = self.level_info.clone();
        let weak = Arc::downgrade(self);
        let config = Arc::new(self.advanced_config.world.clone());
        let seed = self.level_info.load().world_gen_settings.seed;

        let level = pepo_world::dimension::into_level(dimension.clone(), &config, world_path, seed);
        let scoreboard = self
            .worlds
            .load()
            .first()
            .map(|world| world.scoreboard.clone())
            .unwrap_or_default();
        let world: World = World::load_with_scoreboard(
            level.clone(),
            l_info,
            dimension,
            registry,
            weak,
            scoreboard,
        );
        let world = Arc::new(world);
        let portal: Arc<dyn WorldPortalExt> = Arc::new(WorldPortal(world.clone()));
        level.world_portal.store(Arc::new(Some(portal)));
        self.worlds.rcu(|worlds| {
            let mut new_worlds = (**worlds).clone();
            new_worlds.push(world.clone());
            new_worlds
        });
        let mut event =
            crate::plugin::api::events::world::world_init::WorldInitEvent::new(world.clone());
        self.plugin_manager.fire_blocking(self, &mut event);
        world
    }

    pub async fn unload_world(&self, name: &str) -> Result<(), String> {
        let worlds = self.worlds.load();
        let world_to_unload = worlds
            .iter()
            .find(|w| w.get_world_name() == name || w.dimension.minecraft_name == name)
            .cloned()
            .ok_or_else(|| format!("World '{name}' not found"))?;

        if let Some(first_world) = worlds.first()
            && Arc::ptr_eq(first_world, &world_to_unload)
        {
            return Err("Cannot unload the primary/default world".to_string());
        }

        let player_count = world_to_unload.players.load().len();
        if player_count > 0 {
            return Err(format!(
                "Cannot unload world '{name}': {player_count} players are still in this world"
            ));
        }

        world_to_unload.shutdown().await;
        world_to_unload.unload().await;

        self.worlds.rcu(|w_list| {
            let mut new_list = (**w_list).clone();
            new_list.retain(|w| !Arc::ptr_eq(w, &world_to_unload));
            new_list
        });

        Ok(())
    }

    /// `level.dat` data with the overworld's current game time, clock and weather (they live in the world, not in
    /// `level_info`, while the server runs).
    fn level_data_with_overworld_state(&self) -> Arc<LevelData> {
        let mut info = (**self.level_info.load()).clone();
        if let Some(world) = self
            .worlds
            .load()
            .iter()
            .find(|w| w.dimension.minecraft_name == Dimension::OVERWORLD.minecraft_name)
        {
            {
                let time = world
                    .level_time
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                info.day_time = time.time_of_day;
                info.game_time = time.world_age;
            };
            world.with_weather_data(|weather| {
                info.clear_weather_time = weather.clear_weather_time;
                info.raining = weather.raining;
                info.rain_time = weather.rain_time;
                info.thundering = weather.thundering;
                info.thunder_time = weather.thunder_time;
            });
        }
        if let Some(world) = self
            .worlds
            .load()
            .iter()
            .find(|w| w.dimension.minecraft_name == Dimension::THE_END.minecraft_name)
        {
            info.end_day_time = world
                .level_time
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .time_of_day;
        }
        info.game_type = self
            .defaultgamemode
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .gamemode as i32;
        Arc::new(info)
    }

    pub fn save_world_info(&self) -> Result<(), WorldInfoError> {
        let level_data = self.level_data_with_overworld_state();
        let world_path = self.basic_config.get_world_path();
        self.world_info_writer
            .write_world_info(&level_data, &world_path)?;
        self.save_random_sequences(&world_path, level_data.data_version);
        self.save_saved_data(&world_path, level_data.data_version);
        Ok(())
    }

    fn save_random_sequences(&self, world_path: &std::path::Path, data_version: i32) {
        if let Err(err) = self
            .random_sequences
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .save(world_path, data_version)
        {
            error!("Failed to save random_sequences.dat: {err}");
        }
    }

    /// Vanilla `ReloadCommand.discoverNewPacks`: world packs that are not in the disabled list are enabled (after
    /// the packs already selected).
    /// vanilla `ReloadCommand.discoverNewPacks` (after `PackRepository.reload`, which logs the world entries that are
    /// no pack): the current selection plus the world packs that are neither selected nor disabled.
    #[must_use]
    pub fn discover_new_packs(&self) -> Vec<String> {
        crate::data::datapack::log_pack_discovery_problems(
            &self.basic_config.get_world_path().join("datapacks"),
        );
        let level_info = self.level_info.load();
        let mut selected = level_info.data_packs.enabled.clone();
        let mut discovered: Vec<String> =
            crate::data::datapack::DatapackManager::get_available_packs(self)
                .into_iter()
                .filter(|name| name.starts_with("file/"))
                .collect();
        discovered.sort();
        for name in discovered {
            if !selected.contains(&name) && !level_info.data_packs.disabled.contains(&name) {
                selected.push(name);
            }
        }
        selected
    }

    /// `/reload` without a command source: discovers new packs and reloads, keeping the old data when that fails.
    pub fn reload_datapacks(&self, server: &Arc<Self>) {
        let selected = self.discover_new_packs();
        let disabled = self.level_info.load().data_packs.disabled.clone();
        if self.reload_resources(server, selected, disabled).is_err() {
            warn!("Failed to execute reload");
        }
    }

    /// vanilla `MinecraftServer.reloadResources`: loads the `enabled` packs and, when every registry element of them
    /// decodes, makes `enabled` / `disabled` the world's pack selection. On registry errors (logged like vanilla
    /// `RegistryDataLoader`) nothing changes: the old data and selection are kept.
    #[expect(
        clippy::result_unit_err,
        reason = "the error carries nothing: the reload keeps the old data and logs why"
    )]
    #[expect(
        clippy::needless_pass_by_value,
        reason = "the signature matches its siblings"
    )]
    pub fn reload_resources(
        &self,
        server: &Arc<Self>,
        enabled: Vec<String>,
        disabled: Vec<String>,
    ) -> Result<(), ()> {
        let world_path = self.basic_config.get_world_path();
        let errors =
            crate::data::datapack::check_selected_packs(&world_path.join("datapacks"), &enabled);
        if !errors.is_empty() {
            error!(
                "{}",
                crate::data::datapack::registry_check::format_registry_errors(&errors)
            );
            return Err(());
        }
        let current = self.level_info.load();
        if current.data_packs.enabled != enabled || current.data_packs.disabled != disabled {
            self.level_info.rcu(|level_info| {
                let mut new_info = (**level_info).clone();
                new_info.data_packs.enabled.clone_from(&enabled);
                new_info.data_packs.disabled.clone_from(&disabled);
                new_info
            });
            if let Err(err) = self.save_world_info() {
                error!("Failed to save world info: {err}");
            }
        }
        drop(current);
        self.datapack_manager
            .load_all(&world_path, &enabled, &self.recipe_manager);

        let source = server.function_source();
        let _ = self
            .datapack_manager
            .execute_function(server, &source, "#minecraft:load");

        let dynamic_recipes = self.recipe_manager.get_dynamic_recipes_internal();
        for player in self.get_all_players() {
            if let Ok(mut advancements) = player.advancements.lock() {
                advancements.resync_after_reload(&player);
            }
            if let crate::net::ClientPlatform::Java(java_client) = player.client.as_ref() {
                let (known, highlight) = player
                    .recipe_book
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .join_sets();
                let filter = crate::entity::player::recipe_book::recipe_filter(&known, &highlight);
                let add_packet = pepo_protocol::java::client::play::CRecipeBookAdd::filtered(
                    true,
                    &dynamic_recipes,
                    &filter,
                );
                if let Ok(data) = java_client.serialize_packet(&add_packet) {
                    java_client.try_enqueue_packet(data);
                }
                // ... and the recipe property sets and stonecutter list
                let version = java_client.version.load();
                if version >= pepo_util::version::JavaMinecraftVersion::V_26_1 {
                    let data = self.recipe_manager.update_recipes_payload(version);
                    let packet = pepo_protocol::java::client::play::CUpdateRecipes::new(&data);
                    if let Ok(data) = java_client.serialize_packet(&packet) {
                        java_client.try_enqueue_packet(data);
                    }
                }
                // Vanilla `PlayerList.reloadResources` re-sends the tags (data pack tags included).
                let tags: Vec<pepo_data::tag::RegistryKey> =
                    pepo_data::tag::RegistryKey::NETWORK_KEYS
                        .iter()
                        .copied()
                        .filter(|key| {
                            pepo_data::tag::get_registry_key_tags(java_client.version.load(), *key)
                                .is_some_and(|map| !map.is_empty())
                        })
                        .collect();
                let tags_packet = pepo_protocol::java::client::play::CUpdateTagsPlay::new(&tags);
                if let Ok(data) = java_client.serialize_packet(&tags_packet) {
                    java_client.try_enqueue_packet(data);
                }
            }
        }
        Ok(())
    }

    #[must_use]
    pub fn get_known_packs<'a>(
        &self,
        server_version: &'a str,
        loaded_packs: &'a [crate::data::datapack::LoadedDatapack],
    ) -> Vec<pepo_protocol::KnownPack<'a>> {
        self.datapack_manager
            .get_known_packs(self, server_version, loaded_packs)
    }

    #[must_use]
    pub fn get_enabled_features(&self) -> Vec<&'static str> {
        self.datapack_manager.get_enabled_features(self)
    }

    #[must_use]
    pub fn is_feature_enabled(&self, feature: &str) -> bool {
        self.datapack_manager.is_feature_enabled(self, feature)
    }

    pub async fn save_all(&self) -> Result<(), String> {
        self.management_hub.broadcast_server_saving();

        if let Err(err) = self.save_world_info() {
            error!("Failed to save world info: {err}");
            return Err(format!("Failed to save world info: {err}"));
        }

        if let Err(err) = self.player_data_storage.save_all_players(self) {
            error!("Failed to save player data: {err}");
            return Err(format!("Failed to save player data: {err}"));
        }

        if let Err(err) = self
            .advancement_manager
            .save_all_players(&self.get_all_players())
            .await
        {
            error!("Failed to save player advancements: {err}");
            return Err(format!("Failed to save player advancements: {err}"));
        }

        for world in self.worlds.load().iter() {
            world.save().await;
        }

        self.management_hub.broadcast_server_saved();

        Ok(())
    }

    /// Adds a new player to the server.
    ///
    /// This function takes an `Arc<Client>` representing the connected client and performs the following actions:
    ///
    /// 1. Generates a new entity ID for the player.
    /// 2. Determines the player's gamemode (defaulting to Survival if not specified in configuration).
    /// 3. **(TODO: Select default from config)** Selects the world for the player (currently uses the first world).
    /// 4. Creates a new `Player` instance using the provided information.
    /// 5. Adds the player to the chosen world.
    /// 6. **(TODO: Config if we want increase online)** Optionally updates server listing information based on the player's configuration.
    ///
    /// # Arguments
    ///
    /// * `client`: An `Arc<Client>` representing the connected client.
    ///
    /// # Returns
    ///
    /// A tuple containing:
    ///
    /// - `Arc<Player>`: A reference to the newly created player object.
    /// - `Arc<World>`: A reference to the world the player was added to.
    ///
    /// # Note
    ///
    /// You still have to spawn the `Player` in a `World` to let them join and make them visible.
    /// The world a player joins and its saved data. `Err` when the player has saved data that cannot be loaded.
    #[allow(clippy::type_complexity)]
    fn load_player_world(
        &self,
        id: &uuid::Uuid,
    ) -> Result<
        Option<(Arc<World>, Option<pepo_nbt::compound::NbtCompound>)>,
        pepo_world::data::player_data::PlayerDataError,
    > {
        let Some(first_world) = self.worlds.load().first().cloned() else {
            return Ok(None);
        };
        let Some(data) = self.player_data_storage.load_data(id)? else {
            return Ok(Some((first_world, None)));
        };
        let Some(dimension_key) = data.get_string("Dimension") else {
            return Ok(Some((first_world, Some(data))));
        };
        let Some(dimension) = Dimension::from_name(dimension_key) else {
            warn!("Invalid dimension key in player data: {dimension_key}");
            return Ok(Some((first_world, Some(data))));
        };
        Ok(Some((self.get_world_from_dimension(dimension), Some(data))))
    }

    /// [`Self::load_player_world`] for a client that is joining. A player whose saved data cannot be loaded is
    /// refused: a new player in the place of that data would be saved over it.
    #[allow(clippy::type_complexity)]
    fn load_player_world_or_kick(
        &self,
        client: &ClientPlatform,
        id: &uuid::Uuid,
    ) -> Option<(Arc<World>, Option<pepo_nbt::compound::NbtCompound>)> {
        let Ok(loaded) = self.load_player_world(id) else {
            client.try_kick(
                DisconnectReason::Kicked,
                &TextComponent::text(
                    "Your saved player data could not be read, so you cannot join. Please tell the operator of this server.",
                ),
            );
            return None;
        };
        loaded
    }

    /// The message of vanilla `PlayerList.DUPLICATE_LOGIN_DISCONNECT_MESSAGE`.
    fn duplicate_login_message() -> TextComponent {
        TextComponent::translate_cross(
            pepo_data::translation::java::MULTIPLAYER_DISCONNECT_DUPLICATE_LOGIN,
            pepo_data::translation::bedrock::DISCONNECTIONSCREEN_LOGGEDINOTHERLOCATION,
            [],
        )
    }

    /// Adds a player for `profile`, which replaces a player of the same profile that is still in
    /// the game: that one is disconnected with vanilla's "You logged in from another location"
    /// (`PlayerList.disconnectAllPlayersWithProfile`), and the new player is created only after
    /// the old one has left and its data is saved, so it starts from that data. A profile that
    /// does not become free in time refuses the new connection instead, with the same message
    /// (`ServerConfigurationPacketListenerImpl.handleConfigurationFinished`).
    pub async fn add_player_when_free(
        self: &Arc<Self>,
        client: Arc<ClientPlatform>,
        profile: GameProfile,
        config: Option<PlayerConfig>,
    ) -> Option<(Arc<Player>, Arc<World>)> {
        /// How often the profile is tried, [`PROFILE_RETRY`] apart.
        const PROFILE_TRIES: u32 = 100;
        const PROFILE_RETRY: std::time::Duration = std::time::Duration::from_millis(50);

        let mut asked_to_leave: Option<Arc<Player>> = None;
        for _ in 0..PROFILE_TRIES {
            let claim = match self.online_profiles.claim(profile.id, &profile.name) {
                Ok(claim) => claim,
                Err(taken) => {
                    if let online_profiles::ProfileTaken::By(holder) = taken
                        && asked_to_leave
                            .as_ref()
                            .is_none_or(|asked| !Arc::ptr_eq(asked, &holder))
                    {
                        debug!(
                            "Player '{}' ('{}') joined again, disconnecting the earlier connection",
                            profile.name, profile.id
                        );
                        holder
                            .client
                            .try_kick(DisconnectReason::Kicked, &Self::duplicate_login_message());
                        asked_to_leave = Some(holder);
                    }
                    if client.closed() || self.stop_token.is_cancelled() {
                        return None;
                    }
                    tokio::time::sleep(PROFILE_RETRY).await;
                    continue;
                }
            };
            return self.add_claimed_player(client, profile, config, claim);
        }
        client.try_kick(DisconnectReason::Kicked, &Self::duplicate_login_message());
        None
    }

    /// Adds a player for `profile` unless one with the same profile is joining or in the game;
    /// the new connection is then refused with vanilla's duplicate login message. See
    /// [`Self::add_player_when_free`] for the variant that replaces the earlier player.
    pub fn add_player(
        self: &Arc<Self>,
        client: Arc<ClientPlatform>,
        profile: GameProfile,
        config: Option<PlayerConfig>,
    ) -> Option<(Arc<Player>, Arc<World>)> {
        let Ok(claim) = self.online_profiles.claim(profile.id, &profile.name) else {
            client.try_kick(DisconnectReason::Kicked, &Self::duplicate_login_message());
            return None;
        };
        self.add_claimed_player(client, profile, config, claim)
    }

    /// Gives up the profile `player` held, once its data is saved. Only the player object that
    /// holds the profile frees it.
    pub fn release_profile(&self, player: &Arc<Player>) {
        self.online_profiles.release(player);
        // The player owns its client, which would otherwise keep the player alive for good
        player.client.clear_player();
    }

    #[expect(clippy::too_many_lines)]
    fn add_claimed_player(
        self: &Arc<Self>,
        client: Arc<ClientPlatform>,
        profile: GameProfile,
        config: Option<PlayerConfig>,
        claim: online_profiles::ProfileClaim<'_, Player>,
    ) -> Option<(Arc<Player>, Arc<World>)> {
        let gamemode = self
            .defaultgamemode
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .gamemode;

        let (world, nbt) = self.load_player_world_or_kick(&client, &profile.id)?;

        let mut player = Player::new(
            client,
            profile,
            config.clone().unwrap_or_default(),
            &world,
            gamemode,
        );

        if let Some(mut nbt_data) = nbt {
            player.read_nbt(&mut nbt_data);
            // Vanilla `PlayerList.calculateGameModeForNewPlayer`: `force-gamemode` replaces the saved
            // game mode of a returning player with the world's default game mode.
            if self
                .management_hub
                .settings
                .force_game_mode
                .load(Ordering::Relaxed)
                && player.gamemode.load() != gamemode
            {
                player.gamemode.store(gamemode);
                player
                    .abilities
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .set_for_gamemode(gamemode);
            }
            // The data file itself proves this is a returning player. Older Bedrock
            // sessions could persist HasPlayedBefore as false and mask a valid Pos.
            player.has_played_before.store(true, Ordering::Relaxed);
        }

        // Vanilla `placeNewPlayer` runs between two ticks; the Java join runs beside the tick loop, so the
        // ticks skip this player until `World::spawn_java_player` is done.
        player.joining.store(
            config.is_some() && player.client.java().is_some(),
            Ordering::Relaxed,
        );

        // Wrap in Arc after data is loaded
        let player = Arc::new(player);
        claim.bind(&player);
        // Joining already sends play packets, which must reach `PacketSentEvent` for translation.
        player.client.set_player(player.clone());
        let player_clone = player.clone();
        self.spawn_task(async move {
            let properties = player_clone.gameprofile.properties.load().clone();
            if let Some(mut skin) = Player::fetch_skin(&properties).await {
                if skin.skin_id == "Standard_Custom" {
                    let skin_id = format!("pumpkin:{}", player_clone.gameprofile.id);
                    skin.skin_id.clone_from(&skin_id);
                    skin.full_id = skin_id;
                }
                player_clone.bedrock_skin.store(Arc::new(skin));
            }
        });
        {
            let mut advancements = player
                .advancements
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Err(e) = advancements.load() {
                warn!("Error loading player {}: {e}", player.gameprofile.id);
            }
            advancements.player = Arc::downgrade(&player);
        };

        send_cancellable_blocking! {{
            self;
            &mut PlayerLoginEvent::new(player.clone(), TextComponent::text("You have been kicked from the server"));
            'after: {
                player.screen_handler_sync_handler.store_player(&player);
                if !self.admit_player(&world, &player) {
                    player.kick(DisconnectReason::Shutdown, &TextComponent::text("Server stopped"));
                    player.client.clear_player();
                    return None;
                }
                claim.keep();
                Some({
                    {
                        let mut user_cache = self
                            .data
                            .user_cache
                            .write()
                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                        user_cache.upsert(player.gameprofile.id, player.gameprofile.name.clone());
                    };

                    // TODO: Config if we want increase online
                    if let Some(config) = config {
                        // TODO: Config so we can also just ignore this hehe
                        if config.server_listing {
                            self.listing
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner)
                                .add_player(&player);
                        }
                    }

                    let player_dto = crate::net::management::dto::PlayerDto::new(
                        Some(player.gameprofile.id),
                        Some(player.gameprofile.name.clone()),
                    );
                    self.management_hub.broadcast_player_joined(&player_dto);

                    (player, world)
                })
            }

            'cancelled: {
                player.kick(DisconnectReason::Kicked, &event.kick_message);
                player.client.clear_player();
                None
            }
        }}
    }

    pub fn remove_player(&self, player: &Player) {
        let player_dto = crate::net::management::dto::PlayerDto::new(
            Some(player.gameprofile.id),
            Some(player.gameprofile.name.clone()),
        );
        self.management_hub.broadcast_player_left(&player_dto);

        player.increment_stat(
            pepo_data::statistic::StatisticCategory::Custom,
            pepo_data::statistic::CustomStatistic::LeaveGame as i32,
            1,
        );
        // TODO: Config if we want decrease online
        self.listing
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove_player(player);
    }

    /// Adds player to `world` unless shutdown already closed admission.
    fn admit_player(&self, world: &World, player: &Arc<Player>) -> bool {
        let closed = self
            .admission_closed
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        !*closed && world.add_player(player).is_ok()
    }

    /// Refuses all later joins. Returns once every join in progress is in a world
    pub fn close_admission(&self) {
        *self
            .admission_closed
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = true;
    }

    /// Asks this server to stop: the ticker ends and a standalone server stops accepting
    /// connections and shuts down.
    pub fn stop(&self) {
        self.stop_token.cancel();
    }

    pub async fn shutdown(&self) {
        self.management_hub.broadcast_server_stopping();

        self.tasks.close();
        debug!("Awaiting tasks for server");
        self.tasks.wait().await;
        debug!("Done awaiting tasks for server");

        // vanilla `MinecraftServer.stopServer` saves the world after announcing the stop (saving / saved notifications)
        self.management_hub.broadcast_server_saving();
        info!("Starting worlds");
        for world in self.worlds.load().iter() {
            world.shutdown().await;
        }
        let level_data = self.level_data_with_overworld_state();
        // then lets save the world info

        let world_path = self.basic_config.get_world_path();
        if let Err(err) = self
            .world_info_writer
            .write_world_info(&level_data, &world_path)
        {
            error!("Failed to save level.dat: {err}");
        }
        self.save_random_sequences(&world_path, level_data.data_version);
        self.save_saved_data(&world_path, level_data.data_version);
        self.management_hub.broadcast_server_saved();
        self.management_hub.flush().await;
        info!("Completed worlds");
    }

    /// Broadcasts a packet to all players in all worlds.
    ///
    /// This function sends the specified packet to every connected player in every world managed by the server.
    ///
    /// # Arguments
    ///
    /// * `packet`: A reference to the packet to be broadcast. The packet must implement the `ClientPacket` trait.
    pub fn broadcast_packet_all<P: ClientPacket>(&self, packet: &P) {
        for world in self.worlds.load().iter() {
            world.broadcast_packet_all(packet);
        }
    }

    /// Broadcasts custom server links to all players on the server.
    pub fn broadcast_server_links(&self, links: &[pepo_protocol::Link<'_>]) {
        let packet = pepo_protocol::java::client::play::CPlayServerLinks::new(links);
        self.broadcast_packet_all(&packet);
    }

    pub fn broadcast_tab_list_header_footer(&self, header: &TextComponent, footer: &TextComponent) {
        let packet = CTabList::new(header, footer);
        for world in self.worlds.load().iter() {
            for player in world.players.load().iter() {
                *player
                    .tab_list_header
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = header.clone();
                *player
                    .tab_list_footer
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = footer.clone();
            }
            world.broadcast_packet_all(&packet);
        }
    }

    pub fn broadcast_message(
        self: &Arc<Self>,
        message: &TextComponent,
        sender_name: &TextComponent,
        chat_type: u8,
        target_name: Option<&TextComponent>,
    ) {
        let mut event = ServerBroadcastEvent::new(message.clone(), sender_name.clone());
        self.plugin_manager.fire_blocking(self, &mut event);
        if !event.cancelled {
            for world in self.worlds.load().iter() {
                world.broadcast_message(&event.message, &event.sender, chat_type, target_name);
            }
        }
    }

    pub fn broadcast_chat_message(
        self: &Arc<Self>,
        message: &crate::net::chat::PlayerChatMessage,
        is_filtered: impl Fn(&crate::entity::player::Player) -> bool,
        sender_player: Option<&Arc<crate::entity::player::Player>>,
        chat_type: pepo_protocol::codec::var_int::VarInt,
        sender_name: &TextComponent,
        target_name: Option<&TextComponent>,
    ) {
        for world in self.worlds.load().iter() {
            world.broadcast_chat_message(
                message,
                &is_filtered,
                sender_player,
                chat_type,
                sender_name,
                target_name,
            );
        }
    }

    /// Gets the current difficulty of the server.
    pub fn get_difficulty(&self) -> Difficulty {
        self.level_info.load().difficulty
    }

    /// Sets the difficulty of the server.
    ///
    /// This function updates the difficulty level of the server and broadcasts the change to all players.
    /// It also iterates through all worlds to ensure the difficulty is applied consistently.
    /// If `force_update` is `Some(true)`, the difficulty will be set regardless of the current state.
    /// If `force_update` is `Some(false)` or `None`, the difficulty will only be updated if it is not locked.
    ///
    /// # Arguments
    ///
    /// * `difficulty`: The new difficulty level to set. This should be one of the variants of the `Difficulty` enum.
    /// * `force_update`: An optional boolean that, if set to `Some(true)`, forces the difficulty to be updated even if it is currently locked.
    ///
    /// # Note
    ///
    /// The spawn settings vanilla updates here (`setSpawnSettings`) are derived from the difficulty every tick.
    pub fn set_difficulty(&self, difficulty: Difficulty, force_update: bool) {
        let current_info = self.level_info.load();
        if current_info.difficulty_locked && !force_update {
            return;
        }

        // a hardcore world is always hard (vanilla `Level.getDifficulty`), the command still reports the requested one
        let new_difficulty = if self.basic_config.hardcore {
            Difficulty::Hard
        } else {
            difficulty
        };

        let mut new_info = (**current_info).clone();

        new_info.difficulty = new_difficulty;
        let locked = new_info.difficulty_locked;
        self.level_info.store(Arc::new(new_info));

        for world in self.worlds.load().iter() {
            world.set_difficulty(new_difficulty);
            world.broadcast_editioned(
                &CChangeDifficulty::new(new_difficulty as u8, locked),
                &pepo_protocol::bedrock::client::CSetDifficulty {
                    difficulty: (new_difficulty as u32).into(),
                },
            );
        }
    }

    /// Sets the difficulty lock status of the server and broadcasts the update to all players.
    pub fn set_difficulty_locked(&self, locked: bool) {
        let current_info = self.level_info.load();
        let mut new_info = (**current_info).clone();
        new_info.difficulty_locked = locked;
        let difficulty = new_info.difficulty;
        self.level_info.store(Arc::new(new_info));

        for world in self.worlds.load().iter() {
            world.broadcast_editioned(
                &CChangeDifficulty::new(difficulty as u8, locked),
                &pepo_protocol::bedrock::client::CSetDifficulty {
                    difficulty: (difficulty as u32).into(),
                },
            );
        }
    }

    /// Searches for a player by their username across all worlds.
    ///
    /// This function iterates through each world managed by the server and attempts to find a player with the specified username.
    /// If a player is found in any world, it returns an `Arc<Player>` reference to that player. Otherwise, it returns `None`.
    ///
    /// # Arguments
    ///
    /// * `name`: The username of the player to search for.
    ///
    /// # Returns
    ///
    /// An `Option<Arc<Player>>` containing the player if found, or `None` if not found.
    pub fn get_player_by_name(&self, name: &str) -> Option<Arc<Player>> {
        for world in self.worlds.load().iter() {
            if let Some(player) = world.get_player_by_name(name) {
                return Some(player);
            }
        }
        None
    }

    pub fn get_players_by_ip(&self, ip: IpAddr) -> Vec<Arc<Player>> {
        let mut players = Vec::<Arc<Player>>::new();

        for world in self.worlds.load().iter() {
            for player in world.players.load().iter() {
                if player.client.address().ip() == ip {
                    players.push(player.clone());
                }
            }
        }

        players
    }

    /// Returns all players from all worlds.
    pub fn get_all_players(&self) -> Vec<Arc<Player>> {
        let mut players = Vec::<Arc<Player>>::new();

        for world in self.worlds.load().iter() {
            players.extend(world.players.load().iter().cloned());
        }

        players
    }

    pub fn for_each_player<F>(&self, mut f: F)
    where
        F: FnMut(&Arc<Player>),
    {
        let worlds = self.worlds.load();

        for world in worlds.iter() {
            let players = world.players.load();
            for player in players.iter() {
                f(player);
            }
        }
    }

    /// Returns a random player from any of the worlds, or `None` if all worlds are empty.
    pub fn get_random_player(&self) -> Option<Arc<Player>> {
        let players = self.get_all_players();
        players.choose(&mut rand::rng()).map(Arc::<_>::clone)
    }

    /// Searches for a player by their UUID across all worlds.
    ///
    /// This function iterates through each world managed by the server and attempts to find a player with the specified UUID.
    /// If a player is found in any world, it returns an `Arc<Player>` reference to that player. Otherwise, it returns `None`.
    ///
    /// # Arguments
    ///
    /// * `id`: The UUID of the player to search for.
    ///
    /// # Returns
    ///
    /// An `Option<Arc<Player>>` containing the player if found, or `None` if not found.
    pub fn get_player_by_uuid(&self, id: uuid::Uuid) -> Option<Arc<Player>> {
        for world in self.worlds.load().iter() {
            if let Some(player) = world.get_player_by_uuid(id) {
                return Some(player);
            }
        }
        None
    }

    /// Counts the total number of players across all worlds.
    ///
    /// This function iterates through each world and sums up the number of players currently connected to that world.
    ///
    /// # Returns
    ///
    /// The total number of players connected to the server.
    pub fn get_player_count(&self) -> usize {
        let mut count = 0;
        for world in self.worlds.load().iter() {
            count += world.players.load().len();
        }
        count
    }

    /// Similar to [`Server::get_player_count`] >= n, but may be more efficient since it stops its iteration through all worlds as soon as n players were found.
    pub fn has_n_players(&self, n: usize) -> bool {
        let mut count = 0;
        for world in self.worlds.load().iter() {
            count += world.players.load().len();
            if count >= n {
                return true;
            }
        }
        false
    }

    /// Returns the maximum number of players allowed on the server.
    #[must_use]
    pub const fn max_players(&self) -> u32 {
        self.advanced_config.networking.java.max_players
    }

    /// Starts the background telemetry task if enabled in configuration.
    pub fn start_telemetry(self: &Arc<Self>) {
        crate::telemetry::start_telemetry(self.clone());
    }

    /// Starts the background update checker task if enabled in configuration.
    pub fn start_update_checker(self: &Arc<Self>) {
        crate::update_checker::start_update_checker(self);
    }

    /// Notifies a joining player in chat if they are an operator and a Pepo update is available.
    pub fn notify_update_if_op(&self, player: &Player) {
        crate::update_checker::notify_update_if_op(self, player);
    }

    /// The network id of `dimension`'s TYPE: its index in the synced `minecraft:dimension_type` registry (vanilla
    /// entries and data-pack types in vanilla's registry order). Falls back to the dimension's own `id`.
    #[must_use]
    pub fn dimension_type_network_id(&self, dimension: &Dimension) -> u8 {
        self.datapack_manager
            .get_dynamic_registry_raw_id("minecraft:dimension_type", dimension.dimension_type)
            .and_then(|id| u8::try_from(id).ok())
            .unwrap_or(dimension.id)
    }

    /// Generates a new container id.
    pub fn new_container_id(&self) -> u32 {
        self.container_id.fetch_add(1, Ordering::SeqCst)
    }

    /// Generates a new map id.
    pub fn next_map_id(&self) -> i32 {
        let id = self.map_id.fetch_add(1, Ordering::SeqCst);
        self.level_info.rcu(|level_info| {
            let mut new_level_info = (**level_info).clone();
            new_level_info.map_id = self.map_id.load(Ordering::SeqCst);
            new_level_info
        });
        id
    }

    pub const fn get_branding(&self) -> CPluginMessage<'_> {
        self.branding.get_branding()
    }

    pub const fn get_status(&self) -> &std::sync::Mutex<CachedStatus> {
        &self.listing
    }

    async fn get_or_init_key_store(&self) -> &Arc<KeyStore> {
        self.key_store
            .get_or_init(|| async {
                let (tx, rx) = tokio::sync::oneshot::channel();
                self.compute_pool.spawn(move || {
                    let _ = tx.send(Arc::new(KeyStore::new()));
                });
                rx.await.unwrap_or_else(|_| Arc::new(KeyStore::new()))
            })
            .await
    }

    pub async fn encryption_request<'a>(
        &'a self,
        verification_token: &'a [u8; 4],
        should_authenticate: bool,
    ) -> CEncryptionRequest<'a> {
        self.get_or_init_key_store().await.encryption_request(
            "",
            verification_token,
            should_authenticate,
        )
    }

    pub async fn decrypt(&self, data: &[u8]) -> Result<Vec<u8>, EncryptionError> {
        let key_store = self.get_or_init_key_store().await.clone();
        let data = data.to_vec();
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.compute_pool.spawn(move || {
            let _ = tx.send(key_store.decrypt(&data));
        });
        rx.await.map_err(|_| EncryptionError::FailedDecrypt)?
    }

    pub fn digest_secret(&self, secret: &[u8]) -> String {
        self.key_store.get().map_or_else(
            || KeyStore::new().get_digest(secret),
            |key_store| key_store.get_digest(secret),
        )
    }

    /// Vanilla `ServerCommonPacketListenerImpl.suspendFlushing`. Returns the suspended players.
    fn suspend_player_flushes(&self) -> Vec<Arc<Player>> {
        let mut suspended = Vec::new();
        self.for_each_player(|player| {
            if let Some(java) = player.client.java() {
                java.suspend_flushing();
                suspended.push(player.clone());
            }
        });
        suspended
    }

    /// Vanilla `resumeFlushing` / `Connection.flushChannel` at tick end (~50ms).
    /// Resumes the suspended set, not a fresh world scan
    /// off-tick respawn or world change can leave a player in no world's list at tick end.
    fn resume_player_flushes(suspended: &[Arc<Player>]) {
        for player in suspended {
            if let Some(java) = player.client.java() {
                java.resume_flushing();
            }
        }
    }

    /// Main server tick method. This now handles both player/network ticking (which always runs)
    /// and world/game logic ticking (which is affected by freeze state).
    pub fn tick(self: &Arc<Self>) {
        self.simulation_pool.install(|| {
            // Do not flush mid-tick; `Flush` is `flushChannel`.
            let suspended = self.suspend_player_flushes();
            if self.tick_rate_manager.runs_normally() || self.tick_rate_manager.is_sprinting() {
                self.tick_worlds();
                // Always run player and network ticking, even when game is frozen
            } else {
                self.sync_game_time();
                self.tick_players_and_network();
            }
            self.flush_pending_block_updates();
            Self::resume_player_flushes(&suspended);
        });
        self.finish_portal_transitions();
    }

    fn flush_pending_block_updates(&self) {
        for world in self.worlds.load().iter() {
            world.flush_block_updates();
        }
    }

    /// Ticks essential server functions that must run even when the game is frozen.
    /// This includes player ticking (network, keep-alives) and flushing world updates to clients.
    pub fn tick_players_and_network(self: &Arc<Self>) {
        let worlds = self.worlds.load();

        for world in worlds.iter() {
            world.flush_block_updates();
            world.flush_synced_block_events();

            let players = world.ticking_players();
            // one player after another, see `World::tick`
            for player in &players {
                player.process_inbound_packets();
            }
            world.entity_tracker.update_tracking(world);
            players.par_iter().for_each(|player| {
                player.tick(self);
            });
            // vanilla keeps sending entity changes while frozen (`/tp`, `/data merge`, a player's own moves)
            world.send_entity_changes(self);
            // frozen: no level tick, so the living tick (vanilla `doTick`) keeps running here
            players.par_iter().for_each(|player| {
                player.do_tick(self);
            });
            for player in &players {
                player.tick_block_breaking();
            }
        }
    }

    /// Vanilla `ServerFunctionManager.getGameLoopSender`: the server's source, limited to
    /// `function-permission-level`.
    #[must_use]
    pub fn function_source(
        self: &Arc<Self>,
    ) -> crate::command::context::command_source::CommandSource {
        let mut source = crate::command::CommandSender::Console.into_source(self);
        source.permission_cap = Some(self.basic_config.function_permission_level);
        source
    }

    /// Ticks the game logic for all worlds. This is the part that is affected by `/tick freeze`.
    pub fn tick_worlds(self: &Arc<Self>) {
        let source = self.function_source().with_silent();
        let _ = self
            .datapack_manager
            .execute_function(self, &source, "#minecraft:tick");

        self.plugin_manager.tick_loaders(self);
        // vanilla `/schedule` events are keyed by the overworld's game time (`getGameTime()`), not by a server tick counter
        self.scheduled_functions
            .tick(self, self.overworld_game_time());

        self.sync_game_time();

        let worlds = self.worlds.load();
        worlds.par_iter().for_each(|world| {
            world.tick(self);
        });

        // Global tasks
        self.player_data_storage.tick(self);
    }

    /// Vanilla `tickChildren` "timeSync": every 20 ticks, also while frozen.
    /// The overworld's game time (vanilla `overworld().getGameTime()`), the clock of `/schedule`.
    #[must_use]
    pub fn overworld_game_time(&self) -> u64 {
        self.worlds
            .load()
            .iter()
            .find(|world| world.dimension.minecraft_name == Dimension::OVERWORLD.minecraft_name)
            .map_or(0, |world| {
                world
                    .level_time
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .query_gametime()
                    .max(0) as u64
            })
    }

    /// Sync before `tickTime()`. `tick_count + 1` is this vanilla tick.
    fn sync_game_time(&self) {
        if self.tick_count.load(Ordering::Relaxed).wrapping_add(1) % 20 == 0
            && let Some(overworld) =
                self.worlds.load().iter().find(|world| {
                    world.dimension.minecraft_name == Dimension::OVERWORLD.minecraft_name
                })
        {
            overworld.force_game_time_synchronization(self);
        }
    }

    /// Updates the tick time statistics with the duration of the last tick.
    pub fn update_tick_times(&self, tick_duration_nanos: i64) {
        crate::command::commands::profiler::perf_tick(self, tick_duration_nanos);
        let tick_count = self.tick_count.fetch_add(1, Ordering::Relaxed);
        let index = tick_count.rem_euclid(100) as usize;

        let mut tick_times = self
            .tick_times_nanos
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let old_time = tick_times[index];
        tick_times[index] = tick_duration_nanos;
        drop(tick_times);

        self.aggregated_tick_times_nanos
            .fetch_add(tick_duration_nanos - old_time, Ordering::Relaxed);

        let target_tick_nanos = self.tick_rate_manager.nanoseconds_per_tick();
        let idle_nanos = target_tick_nanos.saturating_sub(tick_duration_nanos);

        let sample_slice = [
            tick_duration_nanos.max(target_tick_nanos),
            tick_duration_nanos,
            0,
            idle_nanos,
        ];
        let packet = pepo_protocol::java::client::play::CDebugSample::new(
            &sample_slice,
            pepo_protocol::codec::var_int::VarInt(0),
        );
        for world in self.worlds.load().iter() {
            let players = world.players.load();
            let recipients = players
                .iter()
                .filter(|player| {
                    player.subscribed_debug_sample.load(Ordering::Relaxed)
                        && player.permission_lvl.load() >= pepo_util::PermissionLvl::Two
                })
                .filter_map(|player| player.client.java());
            World::broadcast_java_clients(&packet, recipients);
        }
    }

    /// Gets the rolling average tick time over the last 100 ticks, in nanoseconds.
    pub fn get_average_tick_time_nanos(&self) -> i64 {
        let tick_count = self.tick_count.load(Ordering::Relaxed);
        let sample_size = (tick_count as usize).min(100);
        if sample_size == 0 {
            return 0;
        }
        self.aggregated_tick_times_nanos.load(Ordering::Relaxed) / sample_size as i64
    }

    /// Returns the average Milliseconds Per Tick (MSPT).
    pub fn get_mspt(&self) -> f64 {
        let avg_nanos = self.get_average_tick_time_nanos();
        // Convert nanoseconds to decimal milliseconds
        avg_nanos as f64 / 1_000_000.0
    }

    /// Returns the Ticks Per Second (TPS).
    pub fn get_tps(&self) -> f64 {
        let mspt = self.get_mspt();
        if mspt <= 0.0 {
            return 0.0;
        }
        1000.0 / mspt
    }

    /// Returns a copy of the last 100 tick times.
    pub fn get_tick_times_nanos_copy(&self) -> [i64; 100] {
        *self
            .tick_times_nanos
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub async fn register_service(self: &Arc<Self>, service_name: String) {
        let mut service_event =
            crate::plugin::api::events::server::service_register::ServiceRegisterEvent::new(
                service_name,
            );
        self.plugin_manager.fire(self, &mut service_event).await;
    }

    pub async fn unregister_service(self: &Arc<Self>, service_name: String) {
        let mut service_event =
            crate::plugin::api::events::server::service_unregister::ServiceUnregisterEvent::new(
                service_name,
            );
        self.plugin_manager.fire(self, &mut service_event).await;
    }

    pub async fn tab_complete(self: &Arc<Self>, buffer: String, completions: Vec<String>) {
        let mut tab_event = crate::plugin::api::events::server::tab_complete::TabCompleteEvent::new(
            buffer,
            completions,
        );
        self.plugin_manager.fire(self, &mut tab_event).await;
    }

    pub async fn enable_plugin(self: &Arc<Self>, plugin_name: String) {
        let mut enable_event =
            crate::plugin::api::events::server::plugin_enable::PluginEnableEvent::new(plugin_name);
        self.plugin_manager.fire(self, &mut enable_event).await;
    }

    pub async fn disable_plugin(self: &Arc<Self>, plugin_name: String) {
        let mut disable_event =
            crate::plugin::api::events::server::plugin_disable::PluginDisableEvent::new(
                plugin_name,
            );
        self.plugin_manager.fire(self, &mut disable_event).await;
    }
}

#[cfg(test)]
mod player_release_tests {
    use std::sync::{Arc, Weak};

    use arc_swap::ArcSwap;
    use pepo_config::{AdvancedConfiguration, BasicConfiguration, TelemetryConfig};

    use super::Server;
    use crate::data::VanillaData;
    use crate::net::{
        ClientPlatform, GameProfile, PlayerConfig,
        java::{JavaClient, pending::PendingConnection},
        packet_limiter::PacketRateLimiter,
    };

    /// Joins and leaves the way a connection does, then nothing may hold the player.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_player_who_left_is_dropped() {
        let folder = tempfile::tempdir().unwrap();
        let basic_config = BasicConfiguration {
            default_level_name: folder.path().join("world").display().to_string(),
            ..Default::default()
        };
        let server = Server::new(
            basic_config,
            AdvancedConfiguration::default(),
            TelemetryConfig {
                enabled: false,
                ..Default::default()
            },
            VanillaData::default(),
            Vec::new(),
        )
        .await
        .unwrap();
        let pending = PendingConnection::from_transport(
            Box::new(tokio::io::empty()),
            Box::new(tokio::io::sink()),
            "127.0.0.1:1".parse().unwrap(),
            0,
            PacketRateLimiter::new(false, 0.0, 0.0),
            Weak::new(),
        );
        let profile = GameProfile {
            id: uuid::Uuid::from_u128(1),
            name: "Leaver".to_owned(),
            properties: ArcSwap::new(Arc::new(Vec::new())),
            profile_actions: None,
        };
        let client = JavaClient::from_pending(pending, profile.clone(), PlayerConfig::default());
        let (player, _world) = server
            .add_player(Arc::new(ClientPlatform::Java(client)), profile, None)
            .unwrap();

        player.remove().await;
        server.remove_player(&player);
        server.release_profile(&player);

        let weak = Arc::downgrade(&player);
        drop(player);
        // The skin lookup started by the join holds the player until it ends
        for _ in 0..200 {
            if weak.upgrade().is_none() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        assert!(weak.upgrade().is_none(), "{} left", weak.strong_count());
        server.stop();
    }
}
