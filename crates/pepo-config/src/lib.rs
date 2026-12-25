//! Configuration management and serialization for the Pepo Minecraft server.
#![deny(missing_docs)]
#![deny(clippy::unwrap_used)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

use fun::FunConfig;

use logging::LoggingConfig;
use pepo_util::world_seed::Seed;
use pepo_util::{Difficulty, GameMode, PermissionLvl, random};
use recipe::RecipeConfig;
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use std::path::PathBuf;
use std::{fs, num::NonZero, path::Path};
use tracing::{debug, warn};

/// Fun and experimental configuration options.
pub mod fun;
/// Server logging configuration options.
pub mod logging;
/// Networking and protocol configuration options.
pub mod networking;
/// Plugin management configuration options.
pub mod plugins;
/// Recipe system configuration options.
pub mod recipe;

/// Resource pack configuration options.
pub mod resource_pack;

pub use chat::{AntiSpamConfig, ChatConfig};
pub use commands::{CommandOverride, CommandsConfig};
pub use networking::auth::AuthenticationConfig;
pub use networking::bedrock::BedrockConfig;
pub use networking::compression::CompressionConfig;
pub use networking::java::JavaConfig;
pub use networking::lan_broadcast::LANBroadcastConfig;
pub use networking::management::ManagementServerConfig;
pub use networking::packet_limiter::PacketLimiterConfig;
pub use plugins::{PluginOverride, PluginsConfig};
pub use pvp::PVPConfig;
pub use server_links::ServerLinksConfig;
pub use telemetry::TelemetryConfig;
pub use update_checker::UpdateCheckerConfig;

/// Telemetry configuration options.
pub mod telemetry;
/// Update checker configuration options.
pub mod update_checker;

mod commands;

mod chat;
/// Chunk loading and saving configuration options.
pub mod chunk;
/// Lighting engine configuration options.
pub mod lighting;
/// Operator permission level configuration options.
pub mod op;

mod advancement;
mod player_data;
mod pvp;
mod server_links;
/// Whitelist configuration options.
pub mod whitelist;
/// World generation and dimension configuration options.
pub mod world;

/// Writes a file that only its owner may read.
///
/// For configuration and data files that may hold secrets (the RCON password, proxy secrets) or data about players.
/// On Unix a new file is created with mode 0600 and a file that is there already is set to it before its contents
/// are replaced. When the mode of an existing file cannot be changed, that is logged and the file is written anyway.
pub fn write_private_file(path: &Path, contents: impl AsRef<[u8]>) -> std::io::Result<()> {
    use std::io::Write;

    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(false);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(path)?;
    // The file is written also when its mode cannot be changed (it may belong to another user): losing its
    // contents would be worse than leaving it as readable as it was.
    #[cfg(unix)]
    if let Err(err) = file.set_permissions(std::os::unix::fs::PermissionsExt::from_mode(0o600)) {
        warn!(
            "Couldn't make {} readable by its owner only: {err}",
            path.display()
        );
    }
    file.set_len(0)?;
    file.write_all(contents.as_ref())
}

use advancement::AdvancementConfig;
use networking::NetworkingConfig;
use player_data::PlayerDataConfig;
use resource_pack::ResourcePackConfig;
use world::LevelConfig;

/// Root configuration container for Pepo server settings.
#[derive(Deserialize, Serialize, Default)]
#[serde(default)]
pub struct PepoConfig {
    /// Core basic configuration settings.
    #[serde(flatten)]
    pub basic: BasicConfiguration,
    /// Advanced and feature-specific configuration settings.
    #[serde(flatten)]
    pub advanced: AdvancedConfiguration,
    /// Anonymous telemetry configuration settings.
    #[serde(default)]
    pub telemetry: TelemetryConfig,
}

impl LoadConfiguration for PepoConfig {
    fn get_path() -> &'static Path {
        Path::new("pepo.toml")
    }

    fn legacy_path() -> Option<&'static Path> {
        Some(Path::new("pumpkin.toml"))
    }

    fn validate(&self) {
        self.basic.validate();
        self.advanced.validate();
        self.telemetry.validate();

        let Some(min_vd) = NonZero::new(2) else {
            return;
        };
        let Some(max_vd) = NonZero::new(64) else {
            return;
        };

        // Validate Java
        assert!(
            self.advanced.networking.java.keep_alive_time > 0,
            "Java Keep alive time must be greater than 0"
        );
        assert!(
            self.advanced.networking.java.view_distance >= min_vd,
            "Java View distance must be at least 2"
        );
        assert!(
            self.advanced.networking.java.view_distance <= max_vd,
            "Java View distance must be less than 64"
        );
        if self.advanced.networking.java.online_mode {
            assert!(
                self.advanced.networking.java.encryption,
                "When online mode is enabled, encryption must be enabled"
            );
        }

        let proxy_problems = self.advanced.networking.proxy.problems();
        assert!(
            proxy_problems.is_empty(),
            "Invalid proxy configuration:\n{}",
            proxy_problems.join("\n")
        );

        // Validate Bedrock
        assert!(
            self.advanced.networking.bedrock.view_distance >= min_vd,
            "Bedrock View distance must be at least 2"
        );
        assert!(
            self.advanced.networking.bedrock.view_distance <= max_vd,
            "Bedrock View distance must be less than 64"
        );
        if self.basic.allow_chat_reports {
            assert!(
                self.advanced.networking.java.online_mode,
                "When allow_chat_reports is enabled, java.online_mode must be enabled"
            );
        }
    }
}

/// Advanced configuration for optional and feature-specific server settings.
///
/// Allows enabling/disabling features, customizing behaviour, and
/// tweaking performance or experimental options.
///
/// `Important`: The configuration should match vanilla by default.
#[derive(Deserialize, Serialize, Default)]
#[serde(default)]
pub struct AdvancedConfiguration {
    /// Logging-related configuration such as log levels and output behaviour.
    pub logging: LoggingConfig,
    /// Resource pack configuration, including enforcement and pack metadata.
    pub resource_pack: ResourcePackConfig,
    /// World and level-related settings beyond basic configuration.
    pub world: LevelConfig,
    /// Networking-related features such as compression, authentication, and LAN broadcast.
    pub networking: NetworkingConfig,
    /// Command system configuration, including availability and permissions.
    pub commands: CommandsConfig,
    /// Chat-related features such as formatting, filtering, and message behaviour.
    pub chat: ChatConfig,
    /// Player-vs-player rules and mechanics.
    pub pvp: PVPConfig,
    /// Server links configuration exposed to clients.
    pub server_links: ServerLinksConfig,
    /// Persistent player data handling and storage behaviour.
    pub player_data: PlayerDataConfig,
    /// Optional fun and experimental features.
    pub fun: FunConfig,
    /// Recipe-related configuration.
    pub recipe: RecipeConfig,
    /// Plugin-related configuration.
    pub plugins: PluginsConfig,
    /// Advancement configuration
    pub advancement: AdvancementConfig,
    /// Update checker configuration.
    pub update_checker: UpdateCheckerConfig,
}

/// Basic configuration for core server settings.
///
/// Covers edition support, world, networking, gameplay rules, and security options.
#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct BasicConfiguration {
    /// The seed for the world generation.
    pub seed: Seed,
    /// The default game difficulty.
    pub default_difficulty: Difficulty,
    /// The op level assigned by the /op command.
    pub op_permission_level: PermissionLvl,
    /// Whether the Nether dimension is enabled.
    pub allow_nether: bool,
    /// Whether the End dimension is enabled.
    pub allow_end: bool,
    /// Whether the server is in hardcore mode.
    pub hardcore: bool,
    /// The server's ticks per second.
    pub tps: f32,
    /// The default gamemode for players.
    pub default_gamemode: GameMode,
    /// If the server forces the gamemode on-join.
    pub force_gamemode: bool,
    /// Whether to remove IPs from logs or not.
    pub scrub_ips: bool,
    /// Whether to use a server favicon.
    pub use_favicon: bool,
    /// Path to optional server favicon.
    pub favicon_path: Option<String>,
    /// The default level name
    pub default_level_name: String,
    /// Whether chat messages should be signed or not.
    pub allow_chat_reports: bool,
    /// Vanilla `enforce-secure-profile`: sent as `enforcesSecureChat` (login and status) when `allow_chat_reports` is on.
    /// With reports off the flag is always sent as true (it hides the client's "can't be verified" popup).
    #[serde(alias = "enforce-secure-profile")]
    pub enforce_secure_profile: bool,
    /// Whether to enable the whitelist.
    pub white_list: bool,
    /// Whether to enforce the whitelist.
    pub enforce_whitelist: bool,
    /// Whether this server accepts incoming transfers from other servers.
    #[serde(alias = "accepts-transfers", alias = "accepts_transfers")]
    pub accepts_transfers: bool,
    /// The radius of the spawn protection area around the world spawn point.
    /// Players without operator privileges cannot break or place blocks within this radius.
    /// Set to 0 to disable spawn protection.
    pub spawn_protection: u32,
    /// Contact details shown in the server list (vanilla `status-contact-details`).
    /// Left out of the status response when empty.
    #[serde(alias = "status-contact-details")]
    pub status_contact_details: String,
    /// Whether survival players may stay airborne (`allow-flight`). When off, a player or the
    /// vehicle it controls is kicked after floating for about 80 ticks, as in vanilla. Defaults to off like vanilla.
    #[serde(alias = "allow-flight")]
    pub allow_flight: bool,
    /// Milliseconds a single tick may take before the watchdog considers the server crashed
    /// and shuts it down (`max-tick-time`). `-1` or `0` disables the watchdog.
    #[serde(alias = "max-tick-time")]
    pub max_tick_time: i64,
    /// Seconds without any player after which the server stops ticking its worlds
    /// (`pause-when-empty-seconds`). `0` or less never pauses.
    #[serde(alias = "pause-when-empty-seconds")]
    pub pause_when_empty_seconds: i32,
    /// World preset used when a world is created (`level-type`): `normal`, `flat`, `large_biomes`, `amplified`,
    /// `single_biome_surface`, `flat_all_dimensions` or `debug_all_block_states`. Ignored for existing worlds.
    #[serde(alias = "level-type")]
    pub level_type: String,
    /// JSON flat generator settings used when a `flat` world is created (`generator-settings`).
    #[serde(alias = "generator-settings")]
    pub generator_settings: String,
    /// Comma separated data packs enabled when a world is created (`initial-enabled-packs`).
    #[serde(alias = "initial-enabled-packs")]
    pub initial_enabled_packs: String,
    /// Comma separated data packs disabled when a world is created (`initial-disabled-packs`).
    #[serde(alias = "initial-disabled-packs")]
    pub initial_disabled_packs: String,
    /// Whether a world created by the server generates structures (`generate-structures`). Existing worlds keep their
    /// own setting.
    #[serde(alias = "generate-structures")]
    pub generate_structures: bool,
    /// How many neighbor updates one change may chain (`max-chained-neighbor-updates`); negative for no limit.
    #[serde(alias = "max-chained-neighbor-updates")]
    pub max_chained_neighbor_updates: i32,
    /// Scales how far away entities are sent to players (`entity-broadcast-range-percentage`, 10 to 1000).
    #[serde(alias = "entity-broadcast-range-percentage")]
    pub entity_broadcast_range_percentage: u32,
    /// The furthest the world border reaches from the origin (`max-world-size`, 1 to 29999984).
    #[serde(alias = "max-world-size")]
    pub max_world_size: u32,
    /// Permission level of the commands in `load`, `tick` and scheduled functions (`function-permission-level`).
    #[serde(alias = "function-permission-level")]
    pub function_permission_level: PermissionLvl,
}

impl Default for BasicConfiguration {
    fn default() -> Self {
        Self {
            seed: Seed(random::get_seed()),
            // `server.properties` defaults to easy.
            default_difficulty: Difficulty::Easy,
            op_permission_level: PermissionLvl::Four,
            allow_nether: true,
            allow_end: true,
            hardcore: false,
            tps: 20.0,
            default_gamemode: GameMode::Survival,
            force_gamemode: false,
            scrub_ips: true,
            use_favicon: true,
            favicon_path: None,
            default_level_name: "world".to_string(),
            allow_chat_reports: false,
            enforce_secure_profile: true,
            white_list: false,
            enforce_whitelist: false,
            accepts_transfers: false,
            spawn_protection: 16,
            status_contact_details: String::new(),
            allow_flight: false,
            max_tick_time: 60_000,
            pause_when_empty_seconds: 60,
            level_type: "minecraft:normal".to_string(),
            generator_settings: "{}".to_string(),
            initial_enabled_packs: "vanilla".to_string(),
            initial_disabled_packs: String::new(),
            generate_structures: true,
            max_chained_neighbor_updates: 1_000_000,
            entity_broadcast_range_percentage: 100,
            max_world_size: 29_999_984,
            function_permission_level: PermissionLvl::Two,
        }
    }
}

impl BasicConfiguration {
    /// Returns the path to the server's default world folder.
    #[must_use]
    pub fn get_world_path(&self) -> PathBuf {
        PathBuf::from(&self.default_level_name)
    }

    /// Validates basic configuration options.
    pub const fn validate(&self) {}
}

impl AdvancedConfiguration {
    /// Validates advanced configuration options.
    pub const fn validate(&self) {
        //self.resource_pack.validate();
    }
}

/// Trait for loading and validating configuration from a TOML file.
///
/// Provides default implementations for loading, merging with defaults,
/// and writing missing values back to disk. Also requires validation logic.
pub trait LoadConfiguration {
    /// Load configuration from the given directory.
    ///
    /// Creates the directory if it doesn't exist, reads the TOML file,
    /// merges it with defaults, writes missing fields, and validates the result.
    #[must_use]
    // NOTE: Logger may not be ready.
    #[expect(clippy::print_stdout)]
    #[expect(clippy::panic, reason = "an unusable configuration stops the start")]
    fn load(config_dir: &Path) -> Self
    where
        Self: Sized + Default + Serialize + DeserializeOwned,
    {
        if !config_dir.exists() {
            debug!("creating new config root folder");
            let _ = fs::create_dir(config_dir);
        }

        let mut path = config_dir.join(Self::get_path());
        // A file under the old name is used where it is: it is neither replaced by defaults nor moved (an older
        // binary can still be started on the same directory).
        if let Some(legacy) = Self::legacy_path().map(|name| config_dir.join(name))
            && legacy.exists()
        {
            if path.exists() {
                println!(
                    "{} is ignored because {} exists.",
                    legacy.display(),
                    path.display()
                );
            } else {
                path = legacy;
            }
        }

        let config = if path.exists() {
            let file_content = match fs::read_to_string(&path) {
                Ok(content) => content,
                // Going on with the defaults would silently drop the operator's settings (the whitelist, online
                // mode, the proxy secret), so a file that cannot be used stops the start.
                Err(err) => panic!(
                    "Couldn't read configuration file at {}: {err}",
                    path.display()
                ),
            };

            let parsed_toml_value: toml::Value = match toml::from_str(&file_content) {
                Ok(val) => val,
                Err(err) => panic!("Couldn't parse TOML at {}: {err}", path.display()),
            };

            let (merged_config, changed) = Self::merge_with_default_toml(parsed_toml_value)
                .unwrap_or_else(|err| panic!("Invalid setting in {}: {err}", path.display()));

            if changed {
                let file_name = path.file_name().map_or_else(
                    || path.display().to_string(),
                    |f| f.to_string_lossy().into_owned(),
                );
                println!(
                    "{file_name} changed because values were missing. The missing values were filled with default values."
                );
                match toml::to_string(&merged_config) {
                    Ok(toml_str) => {
                        if let Err(err) = write_private_file(&path, toml_str) {
                            warn!(
                                "Couldn't write merged config to {}. Reason: {}",
                                path.display(),
                                err
                            );
                        }
                    }
                    Err(err) => {
                        warn!(
                            "Couldn't serialize merged config for {}. Reason: {}",
                            path.display(),
                            err
                        );
                    }
                }
            }

            merged_config
        } else {
            let content = Self::default();
            match toml::to_string(&content) {
                Ok(toml_str) => {
                    if let Err(err) = write_private_file(&path, toml_str) {
                        warn!(
                            "Couldn't write default config to {:?}. Reason: {}",
                            path.display(),
                            err
                        );
                    }
                }
                Err(err) => {
                    warn!(
                        "Couldn't serialize default config for {:?}. Reason: {}",
                        path.display(),
                        err
                    );
                }
            }

            content
        };

        config.validate();
        config
    }

    /// Merge a parsed TOML value with the default configuration.
    ///
    /// Returns the merged configuration and a flag indicating if any values were filled.
    ///
    /// # Errors
    ///
    /// A setting has a value of the wrong kind.
    fn merge_with_default_toml(parsed_toml: toml::Value) -> Result<(Self, bool), toml::de::Error>
    where
        Self: Sized + Default + Serialize + DeserializeOwned,
    {
        let default_config = Self::default();

        let Ok(default_toml_value) = toml::Value::try_from(&default_config) else {
            return Ok((default_config, false));
        };

        let (merged_value, changed) = Self::merge_toml_values(default_toml_value, parsed_toml);

        Ok((merged_value.try_into()?, changed))
    }

    /// Merge two TOML values recursively.
    ///
    /// Base is treated as default; overlay overwrites values.
    #[must_use]
    fn merge_toml_values(base: toml::Value, overlay: toml::Value) -> (toml::Value, bool) {
        match (base, overlay) {
            (toml::Value::Table(mut base_table), toml::Value::Table(overlay_table)) => {
                let mut changed = false;

                for key in base_table.keys() {
                    if !overlay_table.contains_key(key) {
                        changed = true;
                        break;
                    }
                }

                for (key, overlay_value) in overlay_table {
                    if let Some(base_value) = base_table.get(&key).cloned() {
                        let (merged_value, value_changed) =
                            Self::merge_toml_values(base_value, overlay_value);
                        base_table.insert(key, merged_value);
                        if value_changed {
                            changed = true;
                        }
                    } else {
                        base_table.insert(key, overlay_value);
                    }
                }
                (toml::Value::Table(base_table), changed)
            }
            (_, overlay) => (overlay, false),
        }
    }

    /// Returns the path to the configuration file relative to the config directory.
    fn get_path() -> &'static Path;

    /// Returns the name the file had before, if it had another one. It is still read when the new one is missing.
    #[must_use]
    fn legacy_path() -> Option<&'static Path> {
        None
    }

    /// Validates the configuration after loading or merging.
    fn validate(&self);
}

#[cfg(test)]
mod tests {
    use toml::from_str;

    use super::BasicConfiguration;

    #[test]
    fn a_setting_of_the_wrong_kind_is_an_error_not_the_defaults() {
        use super::{LoadConfiguration, PepoConfig};
        let parsed: toml::Value = from_str("white_list = 3").unwrap();
        assert!(PepoConfig::merge_with_default_toml(parsed).is_err());
    }

    #[test]
    fn a_pumpkin_toml_is_used_in_place_and_never_replaced_by_defaults() {
        use super::{LoadConfiguration, PepoConfig};

        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join("pumpkin.toml");
        let new = dir.path().join("pepo.toml");
        std::fs::write(&old, "white_list = true\n").unwrap();

        assert!(PepoConfig::load(dir.path()).basic.white_list);
        assert!(!new.exists());
        let kept = std::fs::read_to_string(&old).unwrap();
        assert!(kept.contains("white_list = true"), "{kept}");

        // once there is a pepo.toml it is the one that counts
        std::fs::write(&new, "white_list = false\n").unwrap();
        assert!(!PepoConfig::load(dir.path()).basic.white_list);
        assert_eq!(std::fs::read_to_string(&old).unwrap(), kept);
    }

    #[test]
    fn a_new_server_gets_a_pepo_toml() {
        use super::{LoadConfiguration, PepoConfig};

        let dir = tempfile::tempdir().unwrap();
        let _ = PepoConfig::load(dir.path());
        assert!(dir.path().join("pepo.toml").exists());
        assert!(!dir.path().join("pumpkin.toml").exists());
    }

    #[test]
    fn accepts_transfers_defaults_to_false() {
        let config: BasicConfiguration = BasicConfiguration::default();
        assert!(!config.accepts_transfers);
    }

    #[test]
    fn accepts_transfers_reads_vanilla_aliases() {
        let config: BasicConfiguration = from_str("accepts-transfers = true").unwrap();
        assert!(config.accepts_transfers);

        let config: BasicConfiguration = from_str("accepts_transfers = true").unwrap();
        assert!(config.accepts_transfers);
    }
}
