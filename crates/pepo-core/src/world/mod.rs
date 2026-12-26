use crate::block::entities::{BlockEntity, block_entity_from_nbt};
use crossbeam::channel::Receiver;
use dashmap::DashMap;
use pepo_data::chunk::Biome;
use pepo_data::item::{BedrockItem, BedrockItemVersion};
use pepo_data::poi_type::PoiType;
use pepo_protocol::bedrock::client::item_registry::{CItemRegistry, ItemData};
use pepo_protocol::bedrock::client::level_event::{CLevelEvent, LevelEvent};
use pepo_protocol::bedrock::client::{
    CBiomeDefinitionList, CJigsawStructureData, CVoxelShapes, block_actor_data::CBlockActorData,
};
use pepo_protocol::bedrock::network_item::NetworkItemDescriptor;
use pepo_protocol::codec::data_component::data_to_proto_sound;
use pepo_world::generation::proto_chunk::GenerationCache;
use pepo_world::poi::{PoiStorage, SectionPos};
use rayon::prelude::*;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, RwLock, Weak};
use std::{
    collections::{BTreeMap, HashMap},
    sync::atomic::Ordering,
};
use tracing::{debug, error, info, trace, warn};

mod active_chunks;
pub mod brightness;
pub mod chunker;
mod entity_index;
mod light_broadcast;
pub(crate) use entity_index::EntityIndex;
pub mod cat_spawner;
pub mod entity_islands;
pub mod explosion;
pub mod game_event;
pub mod generation_cache;
pub mod loot;
pub mod map;
mod neighbor_updater;
pub mod patrol_spawner;
pub mod phantom_spawner;
pub mod poi_scan;
pub mod portal;
mod post_processing;
mod precipitation;
pub mod raid;
pub mod random_sequences;
pub mod stopwatches;
pub mod time;
pub mod village_siege;
pub mod wandering_trader_spawner;
pub mod waypoint;
pub mod world_random;

use crate::block::RandomTickArgs;
use crate::world::chunker::is_within_chebyshev_distance;
use crate::{
    block::{BlockEvent, BlockEventQueue},
    entity::item::ItemEntity,
};
use crate::{
    block::{
        registry::BlockRegistry,
        {OnNeighborUpdateArgs, OnScheduledTickArgs},
    },
    command::client_suggestions,
    entity::{
        Entity, EntityBase, RemovalReason,
        player::Player,
        r#type::{load_entity_from_nbt, load_static_entity_from_nbt, self_and_passengers},
    },
    error::PepoError,
    net::{ClientPlatform, bedrock::BedrockClient, java::JavaClient},
    plugin::{
        block::block_break::BlockBreakEvent,
        player::{
            player_change_world::PlayerChangeWorldEvent, player_join::PlayerJoinEvent,
            player_leave::PlayerLeaveEvent, player_respawn::PlayerRespawnEvent,
        },
    },
    server::Server,
};
use active_chunks::{ActiveChunkTracker, ActivePlayerArea};
use arc_swap::ArcSwap;
use border::Worldborder;
use bytes::BufMut;
pub use explosion::{
    BlockInteraction, DefaultExplosionDamageCalculator, Explosion, ExplosionDamageCalculator,
    ExplosionInteraction, SimpleExplosionDamageCalculator,
};
use pepo_config::BasicConfiguration;
use pepo_data::block_properties::{blocks_movement, is_air};
use pepo_data::block_rotation::{Mirror, Rotation};
use pepo_data::data_component_impl::EquipmentSlot;
use pepo_data::dimension::Dimension;
use pepo_data::entity::MobCategory;
use pepo_data::fluid::FluidState;
use pepo_data::game_rules::{GameRule, GameRuleValue};
use pepo_data::noise_settings::NoiseSettings;
use pepo_data::tag::{self, Taggable};
use pepo_data::{
    Block, BlockStateId,
    entity::{EntityStatus, EntityType},
    fluid::Fluid,
    item_stack::ItemStack,
    particle::Particle,
    sound::{Sound, SoundCategory},
    world::{RAW, WorldEvent},
};
use pepo_data::{BlockDirection, BlockState, HorizontalFacingExt, translation};
use pepo_inventory::crafting::recipe_provider::RecipeProvider;
use pepo_inventory::screen_handler::InventoryPlayer;
use pepo_inventory::{Clearable, Inventory};
use pepo_nbt::{compound::NbtCompound, nbt_compress::read_gzip_compound_tag, tag::NbtTag};
use pepo_protocol::bedrock::client::set_actor_data::{CSetActorData, PropertySyncData};
use pepo_protocol::bedrock::client::start_game::{BlockProperty, CStartGame, ServerTelemetryData};
use pepo_protocol::java::client::play::{
    CBlockUpdate, CDisguisedChatMessage, CExplosion, CRespawn, CSetBlockDestroyStage, CWorldEvent,
    PlayerSpawnData,
};
use pepo_protocol::java::client::play::{
    CPlayerSpawnPosition, CRecipeBookAdd, CRecipeBookSettings, CSystemChatMessage,
};
use pepo_protocol::java::client::play::{CSetEntityMetadata, Metadata};
use pepo_protocol::{
    BClientPacket, ClientPacket, IdOr, SoundEvent,
    bedrock::{
        client::{
            block_event::CBlockEvent as CBedrockBlockEvent,
            common::BuildPlatform,
            creative_content::{
                CCreativeContent, CreativeCategory, CreativeGroupInfoPayload,
                CreativeItemEntryPayload,
            },
            level_sound_event::CLevelSoundEvent,
            player_list::{CPlayerList, PlayerListEntry, Skin},
            remove_actor::CRemoveActor,
            start_game::{Experiments, GamePublishSetting, LevelSettings},
            update_attributes::{AttributeData, CUpdateAttributes},
        },
        server::{
            actor_event::{ActorEventID, SActorEvent},
            text::SText,
        },
    },
    codec::{var_int::VarInt, var_long::VarLong, var_uint::VarUInt, var_ulong::VarULong},
    java::{
        self,
        client::play::{
            CBlockEntityData, CDamageEvent, CEntityStatus, CGameEvent, CLogin, CMultiBlockUpdate,
            CPlayerInfoUpdate, CRemoveEntities, CRemovePlayerInfo, CSetSelectedSlot, CSoundEffect,
            GameEvent, InitChat, PlayerAction, PlayerInfoFlags,
        },
        server::play::SChatMessage,
    },
};
use pepo_protocol::{
    codec::item_stack_seralizer::ItemStackSerializer,
    java::client::play::{
        CBlockEvent, CParticle, CRemoveMobEffect, CSetEquipment, CUpdateMobEffect,
    },
};
use pepo_util::resource_location::ResourceLocation;
use pepo_util::text::{TextComponent, color::NamedColor};
use pepo_util::version::JavaMinecraftVersion;
use pepo_util::{
    Difficulty,
    math::{boundingbox::BoundingBox, position::BlockPos, vector3::Vector3},
};
use pepo_util::{
    math::{get_section_cord, position::chunk_section_from_pos, vector2::Vector2},
    random::{RandomImpl, get_seed},
};
use pepo_world::world::{GetBlockError, WorldPortalExt};
use pepo_world::{
    CURRENT_BEDROCK_MC_VERSION, biome,
    chunk::{io::Dirtiable, palette::bedrock_water_state},
};
use pepo_world::{chunk::ChunkData, chunk_system::ChunkPos, world::BlockAccessor};
use pepo_world::{
    level::Level,
    tick::{TickPriority, order},
};
pub use pepo_world::{world::BlockFlags, world_info::LevelData};
use rand::seq::{IndexedRandom, SliceRandom};
use rand::{RngExt, rng};
use scoreboard::Scoreboard;
use time::LevelTime;

pub mod block_placer;
pub mod border;
pub mod bossbar;
pub mod custom_bossbar;
pub mod dragon_fight;
pub mod end_podium;
pub mod entity_tracker;
pub mod environment;
pub mod natural_spawner;
mod player_touch;
pub mod scoreboard;
pub mod weather;

pub use environment::EnvironmentAttributes;
pub use pepo_data::environment_attribute::{Activity, MoonPhase};

use crate::world::natural_spawner::{SpawnState, spawn_for_chunk};
use crate::world::player_touch::{pickup_body, touch_entities};
use pepo_config::lighting::LightingEngineConfig;
use pepo_data::effect::StatusEffect;
use pepo_world::chunk::ChunkHeightmapType::{self, MotionBlocking, WorldSurface};
use uuid::Uuid;
use weather::Weather;

const MAX_LIGHT_LEVEL: u8 = 15;
const LIGHTNING_ROD_SEARCH_RADIUS: i32 = 128;
pub const MOON_BRIGHTNESS_PER_PHASE: [f32; 8] = [1.0, 0.75, 0.5, 0.25, 0.0, 0.25, 0.5, 0.75];

fn bedrock_chest_block_actor(state_id: BlockStateId, position: BlockPos) -> Option<NbtCompound> {
    crate::block::entities::chest_like_block_entity::build_chest_actor(position, state_id, None)
}

use rustc_hash::{FxHashMap, FxHashSet};

impl PepoError for GetBlockError {
    fn is_kick(&self) -> bool {
        false
    }

    fn severity(&self) -> tracing::Level {
        tracing::Level::WARN
    }

    fn client_kick_reason(&self) -> Option<String> {
        None
    }
}

/// Represents a Minecraft world, containing entities, players, and the underlying level data.
///
/// Each dimension (Overworld, Nether, End) typically has its own `World`.
///
/// **Key Responsibilities:**
///
/// - Manages the `Level` instance for handling chunk-related operations.
/// - Stores and tracks active `Player` entities within the world.
/// - Provides a central hub for interacting with the world's entities and environment.
#[repr(C)]
pub struct World {
    /// Represents the World's Unique Identifier
    pub uuid: Uuid,
    /// The underlying level, responsible for chunk management and terrain generation.
    pub level: Arc<Level>,
    pub level_info: Arc<ArcSwap<LevelData>>,
    /// A map of active players within the world, keyed by their unique UUID.
    pub players: ArcSwap<Vec<Arc<Player>>>,
    /// A map of active entities within the world, keyed by their unique UUID.
    /// This does not include players.
    pub entities: ArcSwap<Vec<Arc<dyn EntityBase>>>,
    pub(crate) entity_index: Arc<EntityIndex>,
    island_schedule: std::sync::Mutex<entity_islands::Schedule>,
    /// The world's scoreboard, used for tracking scores, objectives, and display information.
    /// Vanilla has one server scoreboard: every dimension shares this one.
    pub scoreboard: Arc<std::sync::Mutex<Scoreboard>>,
    /// The world's worldborder, defining the playable area and controlling its expansion or contraction.
    pub worldborder: std::sync::Mutex<Worldborder>,
    /// The world's time, including counting ticks for weather, time cycles, and statistics.
    pub level_time: std::sync::Mutex<LevelTime>,
    /// The type of dimension the world is in.
    pub dimension: Dimension,
    pub sea_level: i32,
    pub min_y: i32,
    /// The dimension's smoothed rain and thunder levels (vanilla `Level.rainLevel` / `thunderLevel`).
    pub weather: std::sync::Mutex<Weather>,
    /// The weather flags and timers (vanilla `WeatherData`): one per server, held by the overworld; read and written through
    /// [`Self::with_weather_data`]. Lock order: `weather`, then the data.
    weather_data: std::sync::Mutex<weather::WeatherData>,
    /// Vanilla `SleepStatus`: active players (high 16 bits) and sleeping players (low 16 bits) at the last update.
    sleep_status: std::sync::atomic::AtomicU32,
    /// Block Behaviour
    pub block_registry: Arc<BlockRegistry>,
    pub server: Weak<Server>,
    synced_block_event_queue: std::sync::Mutex<BlockEventQueue>,
    /// A map of unsent block changes, keyed by block position.
    unsent_block_changes: std::sync::Mutex<HashMap<BlockPos, BlockStateId>>,
    /// Persisted vanilla POI storage for portal and villager lookups.
    pub portal_poi: std::sync::Mutex<portal::PortalPoiStorage>,
    poi_chunk_receiver: std::sync::Mutex<Receiver<(ChunkPos, Weak<ChunkData>)>>,
    /// Villager job sites and their current owners.
    pub wandering_trader_spawner: wandering_trader_spawner::WanderingTraderSpawner,
    pub patrol_spawner: patrol_spawner::PatrolSpawner,
    pub phantom_spawner: phantom_spawner::PhantomSpawner,
    pub cat_spawner: cat_spawner::CatSpawner,
    pub village_siege: village_siege::VillageSiege,
    /// Active raids in this world.
    pub raids: std::sync::Mutex<raid::Raids>,
    /// End Dragon fight manager (only present in `THE_END` dimension).
    pub dragon_fight: Option<std::sync::Mutex<dragon_fight::DragonFight>>,
    pub spawn_state: ArcSwap<SpawnState>,
    natural_spawn_chunk_cache: std::sync::Mutex<NaturalSpawnChunkCache>,
    pub active_chunks: RwLock<Arc<FxHashSet<Vector2<i32>>>>,
    /// vanilla `Level.random` / `Level.randValue` (see `world_random`).
    #[expect(clippy::struct_field_names, reason = "vanilla's `Level.random` stream")]
    world_random: std::sync::Mutex<world_random::WorldRandom>,
    pub(crate) navigation_change_sequence: std::sync::atomic::AtomicU64,
    /// Entities spawned by ticking entities, with their sequential order.
    tick_spawns: std::sync::Mutex<Vec<(u64, i32)>>,
    active_chunk_tracker: std::sync::Mutex<ActiveChunkTracker>,
    pub forced_chunks: std::sync::Mutex<FxHashSet<Vector2<i32>>>,
    /// Chunks that entities keep ticking with a temporary ticket (flying ender pearls, vanilla `TicketType.ENDER_PEARL`), with their holder count.
    entity_ticket_chunks: std::sync::Mutex<FxHashMap<Vector2<i32>, u32>>,
    /// Block entities indexed by chunk, so ticking only visits the currently
    /// active chunks instead of scanning every loaded block entity each tick.
    pub block_entities: DashMap<Vector2<i32>, FxHashMap<BlockPos, Arc<dyn BlockEntity>>>,
    /// Order in which block entities were added, like vanilla's `blockEntityTickers` list. Ticking follows it
    /// because chains such as hopper -> hopper -> chest depend on which entity ticks first in a game tick.
    block_entity_order: DashMap<BlockPos, u64>,
    /// Block entities that listen to game events (sculk sensors, shriekers), by chunk.
    /// Hashed world seed of the fuzzy biome zoom (vanilla `BiomeManager.biomeZoomSeed`).
    biome_zoom_seed: std::sync::OnceLock<i64>,
    pub(crate) game_event_block_listeners: DashMap<Vector2<i32>, Vec<Arc<dyn BlockEntity>>>,
    /// Vanilla `ServerLevel.handlingTick`: true from the start of the level tick until the block
    /// events are done (before entities and block entities tick).
    handling_tick: std::sync::atomic::AtomicBool,
    /// Locator-bar waypoint connections between the players of this world.
    waypoints: std::sync::Mutex<waypoint::WaypointTracker>,
    /// True while the inbound packets are handled (vanilla runs them as server tasks before the level tick).
    packet_phase: std::sync::atomic::AtomicBool,
    block_entity_seq: std::sync::atomic::AtomicU64,
    pending_block_entity_migrations: crossbeam::queue::SegQueue<Vector2<i32>>,
    /// Chunks that started ticking with generation post-processing marks (see `post_processing`).
    pending_post_processing: crossbeam::queue::SegQueue<Vector2<i32>>,
    /// Persistent custom data for the world (matching Bukkit's `PersistentDataHolder`)
    pub custom_data: std::sync::Mutex<NbtCompound>,
    /// Persistent custom data for block entities at specific positions
    pub custom_block_entity_data: DashMap<BlockPos, NbtCompound>,
    /// Entity tracker responsible for tracking entity visibility and sending delta/status packets to watchers.
    pub entity_tracker: entity_tracker::EntityTracker,
}

#[derive(Clone, Copy)]
pub(crate) enum BlockBreakingProgress {
    Start { stage: i32, speed: f32 },
    Update { stage: i32, speed: Option<f32> },
    Stop,
}

impl PartialEq for World {
    fn eq(&self, other: &Self) -> bool {
        self.uuid == other.uuid
    }
}

impl Eq for World {}

/// Removes `target` itself from `list`. An entry that only has the same uuid or name stays.
fn take_entry<T>(list: &mut Vec<Arc<T>>, target: &Arc<T>) -> Option<Arc<T>> {
    let pos = list.iter().position(|entry| Arc::ptr_eq(entry, target))?;
    Some(list.remove(pos))
}

#[cfg(test)]
mod take_entry_tests {
    use std::sync::Arc;

    use super::take_entry;

    #[test]
    fn the_given_object_is_removed_not_one_that_looks_the_same() {
        let first = Arc::new(7u32);
        let second = Arc::new(7u32);
        let mut list = vec![first.clone(), second.clone()];
        let removed = take_entry(&mut list, &second).unwrap();
        assert!(Arc::ptr_eq(&removed, &second));
        assert_eq!(list.len(), 1);
        assert!(Arc::ptr_eq(&list[0], &first));

        // an object that is not in the list removes nothing
        let stranger = Arc::new(7u32);
        assert!(take_entry(&mut list, &stranger).is_none());
        assert_eq!(list.len(), 1);
    }
}

impl World {
    /// Vanilla `ClientboundPlayerInfoUpdatePacket.createPlayerInitializing` sends every action (an absent chat
    /// session and display name are one `false` byte each).
    const TAB_LIST_ADD_FLAGS: u8 = PlayerInfoFlags::ADD_PLAYER.bits()
        | PlayerInfoFlags::INITIALIZE_CHAT.bits()
        | PlayerInfoFlags::UPDATE_DISPLAY_NAME.bits()
        | PlayerInfoFlags::UPDATE_LISTED.bits()
        | PlayerInfoFlags::UPDATE_GAME_MODE.bits()
        | PlayerInfoFlags::UPDATE_LATENCY.bits()
        | PlayerInfoFlags::UPDATE_LIST_PRIORITY.bits()
        | PlayerInfoFlags::UPDATE_HAT.bits();

    /// This world's dimension as sent in the login / respawn packets: `id` is the network id of its dimension TYPE in
    /// the `minecraft:dimension_type` registry the clients receive (data-pack types can shift the built-in ones).
    #[must_use]
    pub fn network_dimension(&self) -> Dimension {
        let mut dimension = self.dimension.clone();
        if let Some(server) = self.server.upgrade() {
            dimension.id = server.dimension_type_network_id(&self.dimension);
        }
        dimension
    }

    /// Vanilla `ServerLevel.isDebug` (debug generator in the overworld entry), sent as the `debug` spawn flag.
    #[must_use]
    pub fn is_debug(&self) -> bool {
        self.level_info
            .load()
            .world_gen_settings
            .dimensions
            .get(Dimension::OVERWORLD.minecraft_name)
            .is_some_and(|dimension| dimension.generator.generator_type == "minecraft:debug")
    }

    #[must_use]
    pub fn is_flat(&self) -> bool {
        // Vanilla ServerLevel.isFlat uses the Overworld generator for every dimension.
        self.level_info
            .load()
            .world_gen_settings
            .dimensions
            .get(Dimension::OVERWORLD.minecraft_name)
            .is_some_and(|dimension| dimension.generator.generator_type == "minecraft:flat")
    }

    pub async fn get_block_state_id_async(&self, position: &BlockPos) -> BlockStateId {
        if !self.is_in_build_limit(*position) {
            return Block::AIR.default_state.id;
        }

        let (chunk_coordinate, relative) = position.chunk_and_chunk_relative_position();
        self.level
            .get_or_fetch_chunk(chunk_coordinate, |chunk| {
                chunk
                    .section
                    .get_block_absolute_y(relative.x as usize, relative.y, relative.z as usize)
                    .unwrap_or(Block::AIR.default_state.id)
            })
            .await
    }

    pub async fn get_block_state_async(&self, position: &BlockPos) -> &'static BlockState {
        let id = self.get_block_state_id_async(position).await;
        BlockState::from_id(id)
    }

    pub async fn get_heightmap_height_async(
        &self,
        height_map: ChunkHeightmapType,
        x: i32,
        z: i32,
    ) -> i32 {
        let chunk_pos = Vector2::new(x >> 4, z >> 4);
        self.level
            .get_or_fetch_chunk(chunk_pos, |chunk| {
                chunk
                    .heightmap
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .get(height_map, x, z, self.min_y)
            })
            .await
    }

    #[must_use]
    pub fn load(
        level: Arc<Level>,
        level_info: Arc<ArcSwap<LevelData>>,
        dimension: Dimension,
        block_registry: Arc<BlockRegistry>,
        server: Weak<Server>,
    ) -> Self {
        Self::load_with_scoreboard(
            level,
            level_info,
            dimension,
            block_registry,
            server,
            Arc::default(),
        )
    }

    /// Like [`Self::load`], with the server-wide scoreboard shared between the dimensions.
    #[must_use]
    #[expect(
        clippy::too_many_lines,
        reason = "one flat sequence that follows vanilla's source"
    )]
    pub fn load_with_scoreboard(
        level: Arc<Level>,
        level_info: Arc<ArcSwap<LevelData>>,
        dimension: Dimension,
        block_registry: Arc<BlockRegistry>,
        server: Weak<Server>,
        scoreboard: Arc<std::sync::Mutex<Scoreboard>>,
    ) -> Self {
        // TODO
        let generation_settings = NoiseSettings::from_dimension(&dimension);
        // Vanilla `Level.getSeaLevel` is the dimension generator's: `FlatLevelSource.getSeaLevel` is -63 (a flat world's
        // water mob rules, rain and `/locate`-style sea level checks use it), every noise generator keeps its settings value.
        // The generator decides (data-pack dimensions have no `level.dat` entry): flat -63, noise its settings' value.
        let sea_level = match &*level.world_gen() {
            pepo_world::generation::generator::WorldGenerator::Flat(_) => -63,
            pepo_world::generation::generator::WorldGenerator::Noise(noise) => {
                noise.settings.sea_level
            }
            pepo_world::generation::generator::WorldGenerator::Custom(_) => {
                generation_settings.sea_level
            }
        };
        // vanilla `Level.getMinY` is the dimension type's `min_y`
        let dimension_min_y = dimension.min_y;

        // Load portal POI from disk (PoiStorage::new automatically loads from disk if files exist)
        let portal_poi = portal::PortalPoiStorage::new(level.level_folder.poi_folder.clone());
        let poi_chunk_receiver = level.chunk_listener.add_global_chunk_listener();
        // vanilla `ServerLevel` creates the fight when the dimension TYPE has `has_ender_dragon_fight` (the built-in
        // `the_end` type, or a data-pack type with the flag)
        let dragon_fight = dimension.has_ender_dragon_fight.then(|| {
            std::sync::Mutex::new(dragon_fight::DragonFight::new_with_seed(
                level.seed.0,
                pepo_util::math::position::BlockPos::new(0, 0, 0),
            ))
        });

        let custom_data_path = level
            .level_folder
            .root_folder
            .join("pumpkin_custom_data.nbt");
        let custom_data = if custom_data_path.exists()
            && let Ok(bytes) = std::fs::read(&custom_data_path)
            && let Ok(nbt) =
                pepo_nbt::Nbt::read_unnamed(&mut pepo_nbt::deserializer::NbtReadHelperJava::new(
                    &mut std::io::Cursor::new(bytes),
                )) {
            nbt.root_tag
        } else {
            NbtCompound::new()
        };

        let forced_chunks = Self::load_forced_chunks(&level.level_folder.dim_folder);

        if let Some(server_arc) = server.upgrade() {
            let _ = level.rt_handle.set(server_arc.runtime.clone());
        }

        let world = Self {
            uuid: Uuid::new_v4(),
            level,
            level_info,
            players: ArcSwap::new(Arc::new(Vec::new())),
            entities: ArcSwap::new(Arc::new(Vec::new())),
            entity_index: Arc::default(),
            island_schedule: std::sync::Mutex::default(),
            scoreboard,
            worldborder: std::sync::Mutex::new({
                let mut border = Worldborder::new(0.0, 0.0, 5.999_996_8E7, 0, 5, 300);
                if let Some(server) = server.upgrade() {
                    border.absolute_max =
                        f64::from(server.basic_config.max_world_size.clamp(1, 29_999_984));
                }
                border
            }),
            level_time: std::sync::Mutex::new(LevelTime::new()),
            world_random: std::sync::Mutex::new(world_random::WorldRandom::new(&dimension)),
            dimension,
            weather: std::sync::Mutex::new(Weather::new()),
            weather_data: std::sync::Mutex::new(weather::WeatherData::default()),
            sleep_status: std::sync::atomic::AtomicU32::new(0),
            block_registry,
            sea_level,
            min_y: dimension_min_y,
            synced_block_event_queue: std::sync::Mutex::default(),
            unsent_block_changes: std::sync::Mutex::new(HashMap::new()),
            portal_poi: std::sync::Mutex::new(portal_poi),
            poi_chunk_receiver: std::sync::Mutex::new(poi_chunk_receiver),
            wandering_trader_spawner: wandering_trader_spawner::WanderingTraderSpawner::default(),
            patrol_spawner: patrol_spawner::PatrolSpawner::default(),
            phantom_spawner: phantom_spawner::PhantomSpawner::default(),
            cat_spawner: cat_spawner::CatSpawner::default(),
            village_siege: village_siege::VillageSiege::default(),
            raids: std::sync::Mutex::new(raid::Raids::default()),
            dragon_fight,
            spawn_state: ArcSwap::new(Arc::new(SpawnState::empty())),
            natural_spawn_chunk_cache: std::sync::Mutex::new(NaturalSpawnChunkCache::default()),
            active_chunks: RwLock::new(Arc::default()),
            navigation_change_sequence: std::sync::atomic::AtomicU64::new(0),
            tick_spawns: std::sync::Mutex::new(Vec::new()),
            active_chunk_tracker: std::sync::Mutex::new(ActiveChunkTracker::default()),
            forced_chunks: std::sync::Mutex::new(forced_chunks.clone()),
            entity_ticket_chunks: std::sync::Mutex::new(FxHashMap::default()),
            server,
            block_entities: DashMap::new(),
            block_entity_order: DashMap::new(),
            biome_zoom_seed: std::sync::OnceLock::new(),
            game_event_block_listeners: DashMap::new(),
            handling_tick: std::sync::atomic::AtomicBool::new(false),
            waypoints: std::sync::Mutex::new(waypoint::WaypointTracker::default()),
            packet_phase: std::sync::atomic::AtomicBool::new(false),
            block_entity_seq: std::sync::atomic::AtomicU64::new(0),
            pending_block_entity_migrations: crossbeam::queue::SegQueue::new(),
            pending_post_processing: crossbeam::queue::SegQueue::new(),
            custom_data: std::sync::Mutex::new(custom_data),
            custom_block_entity_data: DashMap::new(),
            entity_tracker: entity_tracker::EntityTracker::new(),
        };

        if world.dimension.minecraft_name == Dimension::THE_END.minecraft_name {
            world
                .level_time
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .time_of_day = world.level_info.load().end_day_time;
        }

        // The overworld owns the persisted game time, clock and weather (`level.dat` `Time`, `world_clocks.dat`,
        // `weather.dat`); vanilla `ServerLevel.prepareWeather` starts a saved rain/thunder at full strength.
        if world.dimension.minecraft_name == Dimension::OVERWORLD.minecraft_name {
            let info = world.level_info.load();
            world
                .level_time
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .load_from(info.day_time, info.game_time);
            {
                let mut data = world
                    .weather_data
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                data.clear_weather_time = info.clear_weather_time.max(0);
                data.raining = info.raining;
                data.rain_time = info.rain_time;
                data.thundering = info.thundering;
                data.thunder_time = info.thunder_time;
            };
            let mut weather = world
                .weather
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if info.raining {
                weather.rain_level = 1.0;
                weather.old_rain_level = 1.0;
                if info.thundering {
                    weather.thunder_level = 1.0;
                    weather.old_thunder_level = 1.0;
                }
            }
        }

        if !forced_chunks.is_empty() {
            let mut chunk_loading = world
                .level
                .chunk_loading
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            for pos in forced_chunks {
                chunk_loading.add_force_ticket(pos);
            }
            chunk_loading.send_change();
        }
        world
    }

    fn load_forced_chunks(folder: &std::path::Path) -> FxHashSet<Vector2<i32>> {
        // Vanilla keeps `TicketStorage` in `data/minecraft/`; older Pumpkin builds wrote `data/`.
        let mut path = Self::chunk_tickets_path(folder);
        if !path.exists() {
            path = folder.join("data").join("chunk_tickets.dat");
        }
        let Ok(file) = std::fs::File::open(&path) else {
            return FxHashSet::default();
        };
        let Ok(root) = pepo_nbt::nbt_compress::read_gzip_compound_tag(file) else {
            warn!("Failed to read forced chunk data from {}", path.display());
            return FxHashSet::default();
        };
        let data = root.get_compound("data").unwrap_or(&root);
        let Some(pepo_nbt::tag::NbtTag::List(tickets)) = data.get("tickets") else {
            return FxHashSet::default();
        };
        tickets
            .iter()
            .filter_map(|tag| {
                let pepo_nbt::tag::NbtTag::Compound(ticket) = tag else {
                    return None;
                };
                if ticket.get_string("type")? != "minecraft:forced" {
                    return None;
                }
                let pos = ticket.get_int_array("chunk_pos")?;
                (pos.len() == 2).then(|| Vector2::new(pos[0], pos[1]))
            })
            .collect()
    }

    fn chunk_tickets_path(folder: &std::path::Path) -> std::path::PathBuf {
        folder
            .join("data")
            .join("minecraft")
            .join("chunk_tickets.dat")
    }

    fn save_forced_chunks(&self) {
        let chunks = self
            .forced_chunks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let path = Self::chunk_tickets_path(&self.level.level_folder.dim_folder);
        let Some(data_dir) = path.parent().map(std::path::Path::to_path_buf) else {
            return;
        };
        // TicketStorage also persists other ticket types (notably portal tickets). Preserve their
        // codec entries when replacing the forced-ticket set so an edit cannot erase vanilla data.
        let mut entries: Vec<pepo_nbt::tag::NbtTag> = if path.exists() {
            let file = match std::fs::File::open(&path) {
                Ok(file) => file,
                Err(error) => {
                    error!(
                        "Failed to read existing ticket data at {}: {error}",
                        path.display()
                    );
                    return;
                }
            };
            let root = match pepo_nbt::nbt_compress::read_gzip_compound_tag(file) {
                Ok(root) => root,
                Err(error) => {
                    error!(
                        "Failed to decode existing ticket data at {}: {error}",
                        path.display()
                    );
                    return;
                }
            };
            let data = root.get_compound("data").unwrap_or(&root);
            match data.get("tickets") {
                // The vanilla codec omits its optional field when the ticket list is empty.
                None => Vec::new(),
                Some(pepo_nbt::tag::NbtTag::List(tickets)) => {
                    let mut preserved = Vec::with_capacity(tickets.len());
                    for entry in tickets {
                        let pepo_nbt::tag::NbtTag::Compound(ticket) = entry else {
                            error!(
                                "Existing ticket data at {} has a non-compound ticket; refusing to overwrite",
                                path.display()
                            );
                            return;
                        };
                        let Some(ticket_type) = ticket.get_string("type") else {
                            error!(
                                "Existing ticket data at {} has a ticket without a type; refusing to overwrite",
                                path.display()
                            );
                            return;
                        };
                        if ticket_type != "minecraft:forced" {
                            preserved.push(entry.clone());
                        }
                    }
                    preserved
                }
                Some(_) => {
                    error!(
                        "Existing ticket data at {} has an invalid tickets field; refusing to overwrite",
                        path.display()
                    );
                    return;
                }
            }
        } else {
            Vec::new()
        };
        for pos in chunks.iter() {
            let mut ticket = NbtCompound::new();
            ticket.put(
                "chunk_pos",
                pepo_nbt::tag::NbtTag::IntArray(vec![pos.x, pos.y]),
            );
            ticket.put_string("type", "minecraft:forced".to_string());
            // Vanilla's FORCED_TICKET_LEVEL is ChunkLevel.byStatus(ENTITY_TICKING), 31.
            ticket.put_int("level", 31);
            entries.push(pepo_nbt::tag::NbtTag::Compound(ticket));
        }
        let temporary = data_dir.join("chunk_tickets.dat_new");
        let mut data = NbtCompound::new();
        data.put_list("tickets", entries);
        let mut root = NbtCompound::new();
        root.put_int(
            "DataVersion",
            pepo_world::world_info::MAXIMUM_SUPPORTED_WORLD_DATA_VERSION,
        );
        root.put_compound("data", data);
        let result = std::fs::create_dir_all(&data_dir).and_then(|()| {
            let file = std::fs::File::create(&temporary)?;
            pepo_nbt::nbt_compress::write_gzip_compound_tag(root, std::io::BufWriter::new(file))
                .map_err(|error| std::io::Error::other(error.to_string()))?;
            std::fs::rename(&temporary, &path)
        });
        if let Err(err) = result {
            error!(
                "Failed to save forced chunk data to {}: {err}",
                path.display()
            );
        }
    }

    /// Keeps the (2 * radius + 1)^2 chunks around `center` entity ticking until `remove_entity_ticket_area` (ender pearl tickets).
    pub fn add_entity_ticket_area(&self, center: Vector2<i32>, radius: i32) {
        let mut chunks = self
            .entity_ticket_chunks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for dx in -radius..=radius {
            for dz in -radius..=radius {
                *chunks.entry(center.add_raw(dx, dz)).or_insert(0) += 1;
            }
        }
    }

    pub fn remove_entity_ticket_area(&self, center: Vector2<i32>, radius: i32) {
        let mut chunks = self
            .entity_ticket_chunks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for dx in -radius..=radius {
            for dz in -radius..=radius {
                let pos = center.add_raw(dx, dz);
                if let Some(count) = chunks.get_mut(&pos) {
                    *count -= 1;
                    if *count == 0 {
                        chunks.remove(&pos);
                    }
                }
            }
        }
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one flat sequence that follows vanilla's source"
    )]
    pub fn update_active_chunks(&self) {
        let sim_dist = self.server.upgrade().map_or(10, |s| {
            s.advanced_config.networking.java.simulation_distance.get()
        }) as i32;
        let players = self.players.load();
        let mut forced_chunks = self
            .forced_chunks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        forced_chunks.extend(
            self.entity_ticket_chunks
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .keys()
                .copied(),
        );
        let mut tracker = self
            .active_chunk_tracker
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut active_chunks = self
            .active_chunks
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut newly_active = Vec::new();
        let mut migrations = Vec::new();
        let mut current_players = FxHashSet::default();

        let spectators_generate_chunks =
            self.level_info.load().game_rules.spectators_generate_chunks;

        for player in players.iter() {
            if player.is_spectator() && !spectators_generate_chunks {
                continue;
            }
            let id = player.gameprofile.id;
            current_players.insert(id);
            tracker.update_player(
                id,
                ActivePlayerArea {
                    center: player.get_entity().chunk_pos.load(),
                    simulation_distance: sim_dist,
                },
                Arc::make_mut(&mut active_chunks),
                &mut newly_active,
            );
        }
        let removed_players: Vec<_> = tracker
            .players
            .keys()
            .filter(|id| !current_players.contains(id))
            .copied()
            .collect();
        for id in removed_players {
            tracker.remove_player(id, Arc::make_mut(&mut active_chunks));
        }
        tracker.sync_forced_chunks(
            &forced_chunks,
            Arc::make_mut(&mut active_chunks),
            &mut newly_active,
        );

        for pos in newly_active {
            if self.level.is_chunk_loaded(&pos) && tracker.loaded_active_chunks.insert(pos) {
                migrations.push(pos);
            }
        }
        for change in self.level.loaded_chunk_changes() {
            match change {
                pepo_world::level::LoadedChunkChange::Loaded(pos) => {
                    self.retry_post_processing_near(pos);
                    // A chunk that was unloaded with pending scheduled ticks gets them back from its
                    // saved data (vanilla `block_ticks`/`fluid_ticks`); re-register it, otherwise the
                    // ticks would never run again (e.g. a repeater stays unpowered forever).
                    if self
                        .level
                        .read_chunk_sync(&pos, |chunk| {
                            chunk.block_ticks.has_ticks() || chunk.fluid_ticks.has_ticks()
                        })
                        .unwrap_or(false)
                    {
                        self.level.chunks_with_scheduled_ticks.insert(pos);
                    }
                    if active_chunks.contains(&pos)
                        && self.level.is_chunk_loaded(&pos)
                        && tracker.loaded_active_chunks.insert(pos)
                    {
                        migrations.push(pos);
                    }
                }
                pepo_world::level::LoadedChunkChange::Unloaded(pos) => {
                    if !self.level.is_chunk_loaded(&pos) {
                        tracker.loaded_active_chunks.remove(&pos);
                    }
                }
            }
        }
        let mut pending_migrations = FxHashSet::default();
        while let Some(pos) = self.pending_block_entity_migrations.pop() {
            pending_migrations.insert(pos);
        }
        for pos in pending_migrations {
            if active_chunks.contains(&pos) && self.level.is_chunk_loaded(&pos) {
                migrations.push(pos);
            }
        }
        drop(active_chunks);
        drop(tracker);
        let spawnable_chunks = self.count_natural_spawn_chunks(
            players
                .iter()
                .filter(|player| spectators_generate_chunks || !player.is_spectator())
                .map(|player| player.get_entity().chunk_pos.load()),
        );
        for pos in migrations {
            self.queue_post_processing(pos);
            self.migrate_pending_block_entities(pos);
        }

        self.spawn_state.store(Arc::new(SpawnState::new(
            spawnable_chunks,
            &self.entities,
            self,
        )));
    }

    fn process_poi_chunks(self: &Arc<Self>) {
        let mut chunks = Vec::new();
        if let Ok(receiver) = self.poi_chunk_receiver.try_lock() {
            for _ in 0..poi_scan::MAX_CHUNKS_PER_TICK {
                let Ok((_, chunk)) = receiver.try_recv() else {
                    break;
                };
                if let Some(chunk) = chunk.upgrade() {
                    chunks.push(chunk);
                }
            }
        }
        if chunks.is_empty() {
            return;
        }
        {
            let mut storage = self
                .portal_poi
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            for chunk in &chunks {
                poi_scan::scan_chunk(&mut storage, chunk);
            }
        }
        for chunk in &chunks {
            self.spawn_pending_chunk_mobs(chunk);
        }
    }

    /// Chunk generation creature spawning (vanilla's `SPAWN` chunk status) for a newly generated chunk.
    fn spawn_pending_chunk_mobs(self: &Arc<Self>, chunk: &ChunkData) {
        use pepo_world::chunk::{PENDING_MOB_SPAWN_KEY, PENDING_MOB_SPAWN_NAMESPACE};
        if !chunk.has_custom_data(PENDING_MOB_SPAWN_NAMESPACE, PENDING_MOB_SPAWN_KEY)
            || !self.level.is_chunk_loaded(&Vector2::new(chunk.x, chunk.z))
        {
            return;
        }
        chunk.remove_custom_data(PENDING_MOB_SPAWN_NAMESPACE, PENDING_MOB_SPAWN_KEY);
        // Flat and custom generators have no `spawnOriginalMobs`.
        if !matches!(
            &**self.level.world_gen.load(),
            pepo_world::generation::generator::WorldGenerator::Noise(_)
        ) {
            return;
        }
        let biome = chunk
            .section
            .get_rough_biome_absolute_y(0, self.get_top_y(), 0)
            .and_then(Biome::from_id)
            .unwrap_or(&Biome::PLAINS);
        natural_spawner::spawn_mobs_for_chunk_generation(self, biome, chunk.x, chunk.z);
    }

    fn count_natural_spawn_chunks(&self, player_chunks: impl Iterator<Item = Vector2<i32>>) -> i32 {
        self.natural_spawn_chunk_cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .count(player_chunks.collect())
    }

    pub fn get_lighting_config(&self) -> LightingEngineConfig {
        self.server
            .upgrade()
            .map(|s| s.advanced_config.world.lighting)
            .unwrap_or_default()
    }

    /// Get the world folder name (e.g., `world`, `world_nether`, `world_the_end`).
    /// Falls back to "world" if the name cannot be determined.
    pub fn get_world_name(&self) -> &str {
        self.level
            .level_folder
            .root_folder
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("world")
    }

    /// Returns the configured shared world spawn block position and rotation.
    #[must_use]
    pub fn get_spawn_location(&self) -> (BlockPos, f32, f32) {
        let level_info = self.level_info.load();
        (
            BlockPos::new(level_info.spawn_x, level_info.spawn_y, level_info.spawn_z),
            level_info.spawn_yaw,
            level_info.spawn_pitch,
        )
    }

    #[must_use]
    pub fn is_in_spawn_protection(&self, player: &Player, position: &BlockPos) -> bool {
        // Vanilla `DedicatedServer.isUnderSpawnProtection`: only the dimension of the respawn data is
        // protected, and nothing is protected while the ops list is empty.
        if self.dimension.minecraft_name != Dimension::OVERWORLD.minecraft_name {
            return false;
        }

        let Some(server) = self.server.upgrade() else {
            return false;
        };

        {
            let ops = server
                .data
                .operator_config
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if ops.ops.is_empty() || ops.get_entry(&player.gameprofile.id).is_some() {
                return false;
            }
        }

        // the management protocol can change it while running
        let radius = server
            .management_hub
            .settings
            .spawn_protection_radius
            .load(Relaxed);
        if radius == 0 {
            return false;
        }

        let radius = i32::try_from(radius).unwrap_or(i32::MAX);
        let spawn = self.get_spawn_location().0;
        let dx = (spawn.0.x - position.0.x).abs();
        let dz = (spawn.0.z - position.0.z).abs();

        dx <= radius && dz <= radius
    }

    pub async fn shutdown(&self) {
        self.save_forced_chunks();

        let entities = self.entities.load_full();
        self.save_entities_by_chunk(&entities, self.level.live_entity_chunk_positions())
            .await;

        let chunks: Vec<Vector2<i32>> = self
            .block_entities
            .iter()
            .map(|chunk_block_entities| *chunk_block_entities.key())
            .collect();
        for chunk_pos in chunks {
            self.save_block_entities(chunk_pos);
        }

        // Save portal POI to disk
        let save_result = self
            .portal_poi
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .save_all();
        if let Err(e) = save_result {
            error!("Failed to save portal POI: {e}");
        }

        self.level.shutdown().await;
    }

    /// Writes `entities` into the saved data of the chunks they are in. A live chunk is
    /// rebuilt from scratch, so `snapshot_chunks` lists the live chunks that must be rewritten
    /// even when nothing is left in them; a chunk that never went live keeps its records.
    async fn save_entities_by_chunk(
        &self,
        entities: &[Arc<dyn EntityBase>],
        snapshot_chunks: impl IntoIterator<Item = Vector2<i32>>,
    ) {
        let mut groups: FxHashMap<Vector2<i32>, Vec<NbtCompound>> = FxHashMap::default();
        for entity in entities {
            let base_entity = entity.get_entity();
            if base_entity.is_removed()
                || is_saved_as_passenger(entity.as_ref())
                // saved in the owner's player data
                || entity
                    .cast_any()
                    .downcast_ref::<crate::entity::projectile::ender_pearl::EnderPearlEntity>()
                    .is_some_and(
                        crate::entity::projectile::ender_pearl::EnderPearlEntity::is_saved_with_player,
                    )
            {
                continue;
            }
            let mut nbt = NbtCompound::new();
            entity.write_nbt(&mut nbt);
            groups
                .entry(base_entity.chunk_pos.load())
                .or_default()
                .push(nbt);
        }
        for pos in snapshot_chunks {
            groups.entry(pos).or_default();
        }

        for (pos, records) in groups {
            let chunk = if records.is_empty() {
                let Some(chunk) = self.level.get_entity_chunk_sync(&pos) else {
                    continue;
                };
                chunk
            } else {
                self.level.get_entity_chunk(pos).await
            };
            let live = chunk.live.load(Relaxed);
            if !live && records.is_empty() {
                continue;
            }
            let mut data = chunk
                .data
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            merge_entity_records(&mut data, live, records);
            drop(data);
            chunk.mark_dirty(true);
        }
    }

    /// Serializes the live block entities of a chunk back into that chunk's block
    /// entity data. The live map is the source of truth while a chunk is loaded -
    /// `get_block_entity` takes the saved NBT out of the chunk when it wakes an
    /// entity up - so this has to run before the chunk is dropped, or everything
    /// the entity did since it was loaded is lost.
    fn save_block_entities(&self, chunk_pos: Vector2<i32>) {
        let Some(block_entities) = self
            .block_entities
            .get(&chunk_pos)
            .map(|chunk_block_entities| chunk_block_entities.values().cloned().collect::<Vec<_>>())
        else {
            return;
        };

        for block_entity in block_entities {
            let mut nbt = NbtCompound::new();
            block_entity.write_internal(&mut nbt);
            if let Some(custom_data) = self
                .custom_block_entity_data
                .get(&block_entity.get_position())
                && !custom_data.is_empty()
            {
                nbt.put_compound("PumpkinCustomData", custom_data.clone());
            }
            self.add_block_entity_nbt(block_entity.get_position(), &nbt);
        }
    }

    /// Broadcasts an entity status update / event to all players tracking the specified entity,
    /// and to the entity itself if it is a player.
    /// Matching Vanilla's `ServerLevel.broadcastEntityEvent(entity, event)`.
    pub fn broadcast_entity_event(
        &self,
        entity: &Entity,
        java_status: EntityStatus,
        bedrock_status: ActorEventID,
    ) {
        let je_packet = CEntityStatus::new(entity.entity_id, java_status as i8);
        if bedrock_status == ActorEventID::None {
            self.send_to_tracking_players_and_self(entity, &je_packet);
        } else {
            let be_packet = SActorEvent {
                target_runtime_id: VarULong(entity.entity_id as u64),
                event_id: bedrock_status,
                data: VarInt(0),
                fire_at_position: None,
            };
            self.send_to_tracking_players_and_self_editioned(entity, &je_packet, &be_packet);
        }
    }

    /// Broadcasts a damage event to all players tracking the specified entity,
    /// and to the entity itself if it is a player.
    /// Matching Vanilla's `ServerLevel.broadcastDamageEvent(entity, source)`.
    pub fn broadcast_damage_event(
        &self,
        entity: &Entity,
        damage_type_id: i32,
        source_entity_id: Option<i32>,
        cause_entity_id: Option<i32>,
        position: Option<Vector3<f64>>,
    ) {
        let je_packet = CDamageEvent::new(
            entity.entity_id.into(),
            damage_type_id.into(),
            source_entity_id.map(Into::into),
            cause_entity_id.map(Into::into),
            position,
        );
        self.send_to_tracking_players_and_self(entity, &je_packet);
    }

    /// Sends an entity status update to all players tracking the specified entity.
    pub fn send_entity_status(
        &self,
        entity: &Entity,
        java_status: EntityStatus,
        bedrock_status: ActorEventID,
    ) {
        self.broadcast_entity_event(entity, java_status, bedrock_status);
    }

    pub fn send_remove_mob_effect(&self, entity: &Entity, effect_type: &'static StatusEffect) {
        let je_packet =
            CRemoveMobEffect::new(entity.entity_id.into(), VarInt(i32::from(effect_type.id)));

        let be_packet = pepo_protocol::bedrock::client::CMobEffect {
            target_runtime_id: VarULong(entity.entity_id as u64),
            event_id: pepo_protocol::bedrock::client::CMobEffect::EVENT_REMOVE,
            effect_id: VarInt(effect_type.to_bedrock_id()),
            effect_amplifier: VarInt(0),
            show_particles: false,
            effect_duration_ticks: VarInt(0),
            tick: VarULong(0),
            ambient: false,
        };
        self.send_mob_effect_packet(entity, &je_packet, &be_packet);
    }

    /// Vanilla `ServerPlayer.onEffectAdded/onEffectsRemoved` send the effect packet to the player's own connection only; other
    /// entities' effects go to everyone tracking them.
    fn send_mob_effect_packet<J: ClientPacket + Sync, B: BClientPacket + Sync>(
        &self,
        entity: &Entity,
        je_packet: &J,
        be_packet: &B,
    ) {
        if entity.entity_type.id == EntityType::PLAYER.id {
            if let Some(player) = self.get_player_by_id(entity.entity_id) {
                player.try_enqueue_packet_editioned(je_packet, be_packet);
            }
        } else {
            self.send_to_tracking_players_and_self_editioned(entity, je_packet, be_packet);
        }
    }

    pub fn send_add_mob_effect(&self, entity: &Entity, effect: &pepo_data::potion::Effect) {
        let mut flags: i8 = 0;
        if effect.ambient {
            flags |= 0x01;
        }
        if effect.show_particles {
            flags |= 0x02;
        }
        if effect.show_icon {
            flags |= 0x04;
        }

        let je_packet = CUpdateMobEffect::new(
            VarInt(entity.entity_id),
            VarInt(i32::from(effect.effect_type.id)),
            VarInt(i32::from(effect.amplifier)),
            VarInt(effect.duration),
            flags,
        );

        let be_packet = pepo_protocol::bedrock::client::CMobEffect {
            target_runtime_id: VarULong(entity.entity_id as u64),
            event_id: pepo_protocol::bedrock::client::CMobEffect::EVENT_ADD,
            effect_id: VarInt(effect.effect_type.to_bedrock_id()),
            effect_amplifier: VarInt(i32::from(effect.amplifier)),
            show_particles: effect.show_particles,
            effect_duration_ticks: VarInt(effect.duration),
            tick: VarULong(0),
            ambient: effect.ambient,
        };

        self.send_mob_effect_packet(entity, &je_packet, &be_packet);
    }

    pub fn send_to_tracking_players<P: ClientPacket + Sync>(&self, entity: &Entity, packet: &P) {
        if let Some(tracked) = self.entity_tracker.get_tracked_entity(entity.entity_id) {
            tracked.send_to_tracking_players(packet, self);
        }
    }

    pub fn send_to_tracking_players_bedrock<P: BClientPacket + Sync>(
        &self,
        entity: &Entity,
        packet: &P,
    ) {
        if let Some(tracked) = self.entity_tracker.get_tracked_entity(entity.entity_id) {
            tracked.send_to_tracking_players_bedrock(packet, self);
        }
    }

    pub fn send_to_tracking_players_editioned<J: ClientPacket + Sync, B: BClientPacket + Sync>(
        &self,
        entity: &Entity,
        je_packet: &J,
        be_packet: &B,
    ) {
        if let Some(tracked) = self.entity_tracker.get_tracked_entity(entity.entity_id) {
            tracked.send_to_tracking_players_editioned(je_packet, be_packet, self);
        }
    }

    pub fn send_to_tracking_players_and_self<P: ClientPacket + Sync>(
        &self,
        entity: &Entity,
        packet: &P,
    ) {
        if let Some(tracked) = self.entity_tracker.get_tracked_entity(entity.entity_id) {
            tracked.send_to_tracking_players_and_self(packet, self);
        } else if let Some(player) = self.get_player_by_id(entity.entity_id) {
            player.try_send_client_packet(packet);
        }
    }

    pub fn send_to_tracking_players_and_self_editioned<
        J: ClientPacket + Sync,
        B: BClientPacket + Sync,
    >(
        &self,
        entity: &Entity,
        je_packet: &J,
        be_packet: &B,
    ) {
        if let Some(tracked) = self.entity_tracker.get_tracked_entity(entity.entity_id) {
            tracked.send_to_tracking_players_and_self_editioned(je_packet, be_packet, self);
        } else if let Some(player) = self.get_player_by_id(entity.entity_id) {
            player.try_enqueue_packet_editioned(je_packet, be_packet);
        }
    }

    pub fn send_to_tracking_players_filtered<P: ClientPacket + Sync, F: Fn(&Player) -> bool>(
        &self,
        entity: &Entity,
        packet: &P,
        filter: F,
    ) {
        if let Some(tracked) = self.entity_tracker.get_tracked_entity(entity.entity_id) {
            tracked.send_to_tracking_players_filtered(packet, self, filter);
        }
    }

    pub fn send_to_tracking_players_filtered_editioned<
        J: ClientPacket + Sync,
        B: BClientPacket + Sync,
        F: Fn(&Player) -> bool,
    >(
        &self,
        entity: &Entity,
        je_packet: &J,
        be_packet: &B,
        filter: F,
    ) {
        if let Some(tracked) = self.entity_tracker.get_tracked_entity(entity.entity_id) {
            tracked.send_to_tracking_players_filtered_editioned(je_packet, be_packet, self, filter);
        }
    }

    #[must_use]
    pub fn is_tracked_by_any_player(&self, entity: &Entity) -> bool {
        self.entity_tracker
            .is_tracked_by_any_player(entity.entity_id)
    }

    pub fn set_difficulty(&self, difficulty: Difficulty) {
        let current_info = self.level_info.load();
        let mut new_info = (**current_info).clone();
        new_info.difficulty = difficulty;
        self.level_info.store(Arc::new(new_info));
    }

    pub fn get_game_rule(&self, rule: &GameRule) -> GameRuleValue<i64, bool> {
        let level_info = self.level_info.load();
        match level_info.game_rules.get(rule) {
            GameRuleValue::Int(v) => GameRuleValue::Int(*v),
            GameRuleValue::Bool(v) => GameRuleValue::Bool(*v),
        }
    }

    pub fn set_game_rule(&self, rule: &GameRule, value: GameRuleValue<i64, bool>) {
        let current_info = self.level_info.load();
        let mut new_info = (**current_info).clone();
        match (new_info.game_rules.get_mut(rule), value) {
            (GameRuleValue::Int(target), GameRuleValue::Int(val)) => {
                *target = val;
            }
            (GameRuleValue::Bool(target), GameRuleValue::Bool(val)) => {
                *target = val;
            }
            _ => {}
        }
        self.level_info.store(Arc::new(new_info));
        if *rule == GameRule::AdvanceTime {
            let level_time = self
                .level_time
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clone();
            level_time.send_time(self);
        }
    }

    /// Vanilla `ServerLevel.isHandlingTick`.
    pub fn is_handling_tick(&self) -> bool {
        self.handling_tick.load(Ordering::Acquire)
    }

    pub fn add_synced_block_event(&self, pos: BlockPos, r#type: u8, data: u8) {
        let block = self.get_block(&pos).id.as_u16();
        self.synced_block_event_queue
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(BlockEvent {
                pos,
                block,
                r#type,
                data,
            });
    }

    pub fn flush_synced_block_events(self: &Arc<Self>) {
        // Vanilla `runBlockEvents`: pop from the front until empty, so events queued while
        // processing run in this same call. The lock is not held while handling an event.
        loop {
            let event = {
                let mut queue = self
                    .synced_block_event_queue
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                queue.pop()
            };
            let Some(event) = event else { break };
            let block = self.get_block(&event.pos);
            if block.id.as_u16() != event.block {
                continue;
            }
            if !self.block_registry.on_synced_block_event(
                block,
                self,
                &event.pos,
                event.r#type,
                event.data,
            ) {
                continue;
            }
            self.broadcast_near_editioned(
                event.pos.0.to_f64(),
                64.0,
                None,
                &CBlockEvent::new(
                    event.pos,
                    event.r#type,
                    event.data,
                    VarInt(block.id.as_u16() as i32),
                ),
                &CBedrockBlockEvent {
                    block_position: event.pos,
                    event_type: event.r#type.into(),
                    event_value: event.data.into(),
                },
            );
        }
    }

    /// Keyed by encode version: the client's own version when Pepo supports it natively,
    /// otherwise `CURRENT_MC_VERSION` (converted per connection by the multiversion plugin).
    pub(crate) fn collect_java_recipients_by_version<'a>(
        players: impl Iterator<Item = &'a Arc<Player>>,
    ) -> BTreeMap<JavaMinecraftVersion, Vec<&'a JavaClient>> {
        let mut recipients_by_version: BTreeMap<JavaMinecraftVersion, Vec<&'a JavaClient>> =
            BTreeMap::new();
        for player in players {
            if let ClientPlatform::Java(java_client) = player.client.as_ref() {
                recipients_by_version
                    .entry(java_client.wire_version())
                    .or_default()
                    .push(java_client);
            }
        }
        recipients_by_version
    }

    pub fn broadcast_java_clients<'a, P: ClientPacket>(
        packet: &P,
        recipients: impl Iterator<Item = &'a JavaClient>,
    ) {
        let mut recipients_by_version: BTreeMap<JavaMinecraftVersion, Vec<&JavaClient>> =
            BTreeMap::new();
        for client in recipients {
            recipients_by_version
                .entry(client.wire_version())
                .or_default()
                .push(client);
        }
        Self::broadcast_java_grouped(packet, recipients_by_version);
    }

    fn broadcast_java_grouped<P: ClientPacket>(
        packet: &P,
        recipients_by_version: BTreeMap<JavaMinecraftVersion, Vec<&JavaClient>>,
    ) {
        for (version, recipients) in recipients_by_version {
            let packet_data = match JavaClient::serialize_packet_for_version(packet, version) {
                Ok(packet_data) => packet_data,
                Err(pepo_protocol::ser::WritingError::UnsupportedVersion(_)) => {
                    continue;
                }
                Err(err) => {
                    error!(
                        "Failed to serialize packet {} for version {:?}: {}",
                        std::any::type_name::<P>(),
                        version,
                        err
                    );
                    continue;
                }
            };

            for recipient in recipients {
                recipient.try_enqueue_packet(packet_data.clone());
            }
        }
    }

    fn broadcast_bedrock_grouped<'a, P: BClientPacket>(
        packet: &P,
        recipients: impl Iterator<Item = &'a Arc<BedrockClient>>,
    ) {
        for recipient in recipients {
            match recipient.serialize_packet(packet) {
                Ok(packet_data) => recipient.try_enqueue_packet(packet_data),
                Err(err) => {
                    error!(
                        "Failed to serialize bedrock packet {}: {}",
                        std::any::type_name::<P>(),
                        err
                    );
                }
            }
        }
    }

    /// Broadcasts a packet to all connected players within the world.
    /// Please avoid this as we want to replace it with `broadcast_editioned`
    ///
    /// Sends the specified packet to every player currently logged in to the world.
    ///
    /// **Note:** This function acquires a lock on the `current_players` map, ensuring thread safety.
    pub fn broadcast_packet_all<P: ClientPacket>(&self, packet: &P) {
        let players = self.players.load();
        let recipients_by_version = Self::collect_java_recipients_by_version(players.iter());
        Self::broadcast_java_grouped(packet, recipients_by_version);
    }

    pub fn broadcast_bedrock_all<P: BClientPacket>(&self, packet: &P) {
        let players = self.players.load();
        Self::broadcast_bedrock_grouped(
            packet,
            players.iter().filter_map(|p| match p.client.as_ref() {
                ClientPlatform::Bedrock(be) => Some(be),
                ClientPlatform::Java(_) => None,
            }),
        );
    }

    /// Every world's players, this world's first: vanilla's `PlayerList.broadcastSystemMessage` reaches all of them.
    fn players_of_all_worlds(&self) -> Vec<Arc<Player>> {
        let mut all: Vec<Arc<Player>> = self.players.load().iter().cloned().collect();
        if let Some(server) = self.server.upgrade() {
            for world in server.worlds.load().iter() {
                if !std::ptr::eq(world.as_ref(), self) {
                    all.extend(world.players.load().iter().cloned());
                }
            }
        }
        all
    }

    /// A system message for the players of every world (join, leave and advancement messages are server wide).
    pub fn broadcast_system_message_all_worlds(&self, message: &TextComponent) {
        for player in self.players_of_all_worlds() {
            player.send_system_message(message);
        }
    }

    pub fn broadcast_system_message(&self, message: &TextComponent, overlay: bool) {
        let je_packet = CSystemChatMessage::new(message, overlay);
        let be_packet = Self::component_to_bedrock_text(message);
        self.broadcast_editioned(&je_packet, &be_packet);
    }

    /// Vanilla `PlayerList.placeNewPlayer` broadcasts the join message before the new player is in the player list, so
    /// the joining player itself never receives it.
    pub fn broadcast_system_message_except(&self, message: &TextComponent, except: uuid::Uuid) {
        for player in self.players_of_all_worlds() {
            if player.gameprofile.id != except {
                player.send_system_message(message);
            }
        }
    }

    fn component_to_bedrock_text(message: &TextComponent) -> SText<'static> {
        match &*message.0.content {
            pepo_util::text::TextContent::Translate {
                translate,
                bedrock_translate,
                with,
            } => {
                let key = bedrock_translate.as_deref().unwrap_or(translate.as_ref());
                let parameters = with
                    .iter()
                    .map(pepo_util::text::TextComponentBase::to_bedrock_string)
                    .collect();
                SText::translation(key.to_string(), parameters)
            }
            _ => SText::system_message(
                message
                    .0
                    .to_bedrock_legacy(pepo_util::translation::Locale::EnUs),
            ),
        }
    }

    pub fn broadcast_message(
        &self,
        message: &TextComponent,
        sender_name: &TextComponent,
        chat_type: u8,
        target_name: Option<&TextComponent>,
    ) {
        let be_packet = SText::new(message.clone().get_text(), sender_name.clone().get_text());
        let je_packet =
            CDisguisedChatMessage::new(message, (chat_type + 1).into(), sender_name, target_name);

        self.broadcast_editioned(&je_packet, &be_packet);
    }

    // This should replace broadcast_packet_all at some point
    pub fn broadcast_editioned<J: ClientPacket, B: BClientPacket>(
        &self,
        je_packet: &J,
        be_packet: &B,
    ) {
        let players = self.players.load();
        let je_recipients_by_version = Self::collect_java_recipients_by_version(players.iter());

        Self::broadcast_java_grouped(je_packet, je_recipients_by_version);
        Self::broadcast_bedrock_grouped(
            be_packet,
            players.iter().filter_map(|p| match p.client.as_ref() {
                ClientPlatform::Bedrock(be) => Some(be),
                ClientPlatform::Java(_) => None,
            }),
        );
    }

    pub fn broadcast_chat_message(
        &self,
        message: &crate::net::chat::PlayerChatMessage,
        is_filtered: impl Fn(&Player) -> bool,
        sender_player: Option<&Arc<Player>>,
        chat_type: VarInt,
        sender_name: &TextComponent,
        target_name: Option<&TextComponent>,
    ) {
        let tracked = crate::net::chat::OutgoingChatMessage::create(message.clone());
        let mut was_fully_filtered = false;

        let players = self.players.load();
        for player in players.iter() {
            // vanilla `ServerPlayer.acceptsChatMessages`: only with chat visibility "full"
            if !matches!(
                player.config.load().chat_mode,
                crate::entity::player::ChatMode::Enabled
            ) {
                continue;
            }
            let filtered = is_filtered(player);
            tracked.send_to_player(player, filtered, chat_type, sender_name, target_name);
            was_fully_filtered |= filtered && message.is_fully_filtered();
        }

        if was_fully_filtered && let Some(sender) = sender_player {
            let filter_notice =
                TextComponent::translate(pepo_data::translation::java::CHAT_FILTERED_FULL, [])
                    .color_named(pepo_util::text::color::NamedColor::Red)
                    .italic();
            sender.send_system_message(&filter_notice);
        }
    }

    /// Relays a verified signed chat message (`PlayerList.broadcastChatMessage` of a `PlayerChatMessage` from the sender's `SignedMessageChain`).
    pub fn broadcast_secure_player_chat(
        &self,
        sender: &Arc<Player>,
        chat_message: &SChatMessage<'_>,
        decorated_message: &TextComponent,
        index: i32,
        sender_last_seen: Vec<Box<[u8]>>,
        vanilla_decoration: bool,
    ) {
        let session_id = sender
            .chat_session
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .session_id;

        let link =
            crate::net::chat::SignedMessageLink::new(index, sender.gameprofile.id, session_id);
        let signed_body = crate::net::chat::SignedMessageBody::new(
            chat_message.message.to_string(),
            chat_message.timestamp,
            chat_message.salt,
            sender_last_seen,
        );
        let player_chat_msg = crate::net::chat::PlayerChatMessage::new(
            link,
            chat_message.signature.map(std::convert::Into::into),
            signed_body,
            (!vanilla_decoration).then(|| decorated_message.clone()),
            crate::net::chat::FilterMask::PassThrough,
        );

        if vanilla_decoration {
            // vanilla: chat type `minecraft:chat` bound to the sender's display name (click / hover / insertion)
            self.broadcast_chat_message(
                &player_chat_msg,
                Player::is_text_filtering_enabled,
                Some(sender),
                (pepo_data::world::CHAT + 1).into(),
                &sender.get_display_name(),
                None,
            );
        } else {
            self.broadcast_chat_message(
                &player_chat_msg,
                Player::is_text_filtering_enabled,
                Some(sender),
                (RAW + 1).into(),
                &TextComponent::empty(),
                None,
            );
        }
    }

    pub fn broadcast_packet_except_editioned<J: ClientPacket, B: BClientPacket>(
        &self,
        except: &[uuid::Uuid],
        je_packet: &J,
        be_packet: &B,
    ) {
        let players = self.players.load();
        let mut java_recipients = Vec::new();
        let mut bedrock_recipients = Vec::new();

        for p in players.iter() {
            if except.contains(&p.gameprofile.id) {
                continue;
            }
            match p.client.as_ref() {
                ClientPlatform::Java(_) => java_recipients.push(p),
                ClientPlatform::Bedrock(be_client) => bedrock_recipients.push(be_client),
            }
        }

        let recipients_by_version =
            Self::collect_java_recipients_by_version(java_recipients.into_iter());
        Self::broadcast_java_grouped(je_packet, recipients_by_version);
        Self::broadcast_bedrock_grouped(be_packet, bedrock_recipients.into_iter());
    }

    /// Broadcasts the skin layers of a player, encoding the metadata for each Java client's own
    /// protocol version since the tracked data index differs between versions.
    fn broadcast_skin_parts<B: BClientPacket>(
        &self,
        except: &[uuid::Uuid],
        entity_id: i32,
        skin_parts: u8,
        be_packet: &B,
    ) {
        let players = self.players.load();
        let mut java_recipients = Vec::new();
        let mut bedrock_recipients = Vec::new();

        for p in players.iter() {
            if except.contains(&p.gameprofile.id) {
                continue;
            }
            match p.client.as_ref() {
                ClientPlatform::Java(_) => java_recipients.push(p),
                ClientPlatform::Bedrock(be_client) => bedrock_recipients.push(be_client),
            }
        }

        let recipients_by_version =
            Self::collect_java_recipients_by_version(java_recipients.into_iter());

        for (version, recipients) in recipients_by_version {
            let mut buf = Vec::new();
            for meta in [
                Metadata::new(
                    pepo_data::tracked_data::player::PLAYER_MODE_CUSTOMISATION,
                    skin_parts,
                ),
                Metadata::new(
                    pepo_data::tracked_data::player::PLAYER_MODE_CUSTOMIZATION_ID,
                    skin_parts,
                ),
            ] {
                let _ = meta.write(&mut buf, &version);
            }
            buf.put_u8(255);
            let packet = CSetEntityMetadata::new(entity_id.into(), buf.into());
            if let Ok(packet_data) = JavaClient::serialize_packet_for_version(&packet, version) {
                for recipient in recipients {
                    recipient.try_enqueue_packet(packet_data.clone());
                }
            }
        }

        Self::broadcast_bedrock_grouped(be_packet, bedrock_recipients.into_iter());
    }

    /// Broadcasts a packet to all connected players within the world, excluding the specified players.
    ///
    /// Sends the specified packet to every player currently logged in to the world, excluding the players listed in the `except` parameter.
    ///
    /// **Note:** This function acquires a lock on the `current_players` map, ensuring thread safety.
    pub fn broadcast_packet_except<P: ClientPacket>(&self, except: &[uuid::Uuid], packet: &P) {
        let players = self.players.load();
        let recipients_by_version = Self::collect_java_recipients_by_version(
            players
                .iter()
                .filter(|candidate| !except.contains(&candidate.gameprofile.id)),
        );
        Self::broadcast_java_grouped(packet, recipients_by_version);
    }

    /// Vanilla `ServerLevel.sendParticles`: only players whose block centre is within 32 blocks of the particle get it.
    fn broadcast_particle_near<P: ClientPacket>(&self, packet: &P, position: Vector3<f64>) {
        let players = self.players.load();
        let near = players.iter().filter(|player| {
            let p = player.position();
            let dx = f64::from(p.x.floor() as i32) + 0.5 - position.x;
            let dy = f64::from(p.y.floor() as i32) + 0.5 - position.y;
            let dz = f64::from(p.z.floor() as i32) + 0.5 - position.z;
            dx * dx + dy * dy + dz * dz < 32.0 * 32.0
        });
        let recipients_by_version = Self::collect_java_recipients_by_version(near);
        Self::broadcast_java_grouped(packet, recipients_by_version);
    }

    /// Like [`Self::spawn_particle`] for particle types whose vanilla `overrideLimiter` flag is set (`damage_indicator`).
    pub fn spawn_particle_override_limiter(
        &self,
        position: Vector3<f64>,
        offset: Vector3<f32>,
        max_speed: f32,
        particle_count: i32,
        particle: Particle,
    ) {
        let packet = CParticle::new(
            true,
            false,
            position,
            offset,
            max_speed,
            particle_count,
            VarInt(particle as i32),
            &[],
        );
        self.broadcast_particle_near(&packet, position);
    }

    pub fn spawn_particle(
        &self,
        position: Vector3<f64>,
        offset: Vector3<f32>,
        max_speed: f32,
        particle_count: i32,
        particle: Particle,
    ) {
        let packet = CParticle::new(
            false,
            false,
            position,
            offset,
            max_speed,
            particle_count,
            VarInt(particle as i32),
            &[],
        );
        self.broadcast_particle_near(&packet, position);
    }

    /// Spawns `minecraft:block` particles textured like the given block state.
    pub fn spawn_block_particle(
        &self,
        position: Vector3<f64>,
        offset: Vector3<f32>,
        max_speed: f32,
        particle_count: i32,
        state_id: u16,
    ) {
        let mut data = Vec::new();
        if VarInt(i32::from(state_id)).encode(&mut data).is_err() {
            return;
        }
        let packet = CParticle::new(
            false,
            false,
            position,
            offset,
            max_speed,
            particle_count,
            (pepo_data::particle::Particle::Block.to_id() as i32).into(),
            &data,
        );
        self.broadcast_particle_near(&packet, position);
    }

    /// Sends one particle packet with the caller's already encoded extra data (`ServerLevel.sendParticles` with a
    /// `ParticleOptions` such as the creaking heart's `trail`); `force` sets `overrideLimiter` and `alwaysShow`.
    #[expect(clippy::too_many_arguments)]
    pub fn spawn_particle_with_data(
        &self,
        force: bool,
        position: Vector3<f64>,
        offset: Vector3<f32>,
        max_speed: f32,
        particle_count: i32,
        particle: Particle,
        data: &[u8],
    ) {
        let packet = CParticle::new(
            force,
            force,
            position,
            offset,
            max_speed,
            particle_count,
            VarInt(particle as i32),
            data,
        );
        self.broadcast_particle_near(&packet, position);
    }

    /// Spawns `minecraft:item` particles textured like `stack`.
    pub fn spawn_item_particle(
        &self,
        position: Vector3<f64>,
        offset: Vector3<f32>,
        max_speed: f32,
        particle_count: i32,
        stack: &ItemStack,
    ) {
        // `ItemParticleOption` carries an `ItemStackTemplate` (item, count, component patch) since 26.1, the same
        // encoding `/particle item` writes; `CParticle` converts it for older clients.
        let mut data = Vec::new();
        if ItemStackSerializer::from(stack.clone())
            .write_template_with_version(
                &mut data,
                &pepo_util::version::JavaMinecraftVersion::V_26_4,
            )
            .is_err()
        {
            return;
        }
        let packet = CParticle::new(
            false,
            false,
            position,
            offset,
            max_speed,
            particle_count,
            (pepo_data::particle::Particle::Item.to_id() as i32).into(),
            &data,
        );
        self.broadcast_particle_near(&packet, position);
    }

    pub fn play_sound(&self, sound: Sound, category: SoundCategory, position: &Vector3<f64>) {
        self.play_sound_raw(sound as u16, category, position, 1.0, 1.0);
    }

    pub fn play_sound_event(
        &self,
        sound: &pepo_data::data_component_impl::IdOr<pepo_data::data_component_impl::SoundEvent>,
        category: SoundCategory,
        position: &Vector3<f64>,
    ) {
        self.play_sound_event_fine(sound, category, position, 1.0, 1.0);
    }

    pub fn play_sound_event_fine(
        &self,
        sound: &pepo_data::data_component_impl::IdOr<pepo_data::data_component_impl::SoundEvent>,
        category: SoundCategory,
        position: &Vector3<f64>,
        volume: f32,
        pitch: f32,
    ) {
        let seed = rng().random::<i64>();
        let packet = CSoundEffect::new(
            data_to_proto_sound(sound),
            category,
            position,
            volume,
            pitch,
            seed,
        );
        self.broadcast_sound_in_range(&packet, position, volume, &[]);
    }

    /// Vanilla `PlayerList.broadcast(except, x, y, z, radius, ...)` for sounds: radius 16 (x volume above 1).
    fn broadcast_sound_in_range(
        &self,
        packet: &CSoundEffect,
        position: &Vector3<f64>,
        volume: f32,
        except: &[uuid::Uuid],
    ) {
        let radius = if volume > 1.0 {
            f64::from(volume) * 16.0
        } else {
            16.0
        };
        let radius_sq = radius * radius;
        let players = self.players.load();
        let recipients = players.iter().filter(|p| {
            !except.contains(&p.gameprofile.id)
                && p.position().squared_distance_to_vec(position) < radius_sq
        });
        let recipients_by_version = Self::collect_java_recipients_by_version(recipients);
        Self::broadcast_java_grouped(packet, recipients_by_version);
    }

    /// [`Self::play_sound_event_fine`] for everyone but `player` (vanilla `Player.playSound`: the client plays its own).
    pub fn play_sound_event_fine_expect(
        &self,
        player: &Player,
        sound: &pepo_data::data_component_impl::IdOr<pepo_data::data_component_impl::SoundEvent>,
        category: SoundCategory,
        position: &Vector3<f64>,
        volume: f32,
        pitch: f32,
    ) {
        let seed = rng().random::<i64>();
        let packet = CSoundEffect::new(
            data_to_proto_sound(sound),
            category,
            position,
            volume,
            pitch,
            seed,
        );
        self.broadcast_sound_in_range(&packet, position, volume, &[player.gameprofile.id]);
    }

    pub fn play_sound_event_expect(
        &self,
        player: &Player,
        sound: &pepo_data::data_component_impl::IdOr<pepo_data::data_component_impl::SoundEvent>,
        category: SoundCategory,
        position: &Vector3<f64>,
    ) {
        let seed = rng().random::<i64>();
        let packet = CSoundEffect::new(
            data_to_proto_sound(sound),
            category,
            position,
            1.0,
            1.0,
            seed,
        );
        self.broadcast_sound_in_range(&packet, position, 1.0, &[player.gameprofile.id]);
    }

    pub fn play_sound_fine(
        &self,
        sound: Sound,
        category: SoundCategory,
        position: &Vector3<f64>,
        volume: f32,
        pitch: f32,
    ) {
        self.play_sound_raw(sound as u16, category, position, volume, pitch);
    }

    /// Plays a custom sound event by identifier for all players in range.
    pub fn play_custom_sound(
        &self,
        sound_name: &str,
        category: SoundCategory,
        position: &Vector3<f64>,
        volume: f32,
        pitch: f32,
    ) {
        let seed = rand::random::<i64>();
        let packet = CSoundEffect::new(
            pepo_protocol::IdOr::Value(pepo_protocol::SoundEvent {
                sound_name: sound_name.into(),
                range: None,
            }),
            category,
            position,
            volume,
            pitch,
            seed,
        );
        self.broadcast_packet_all(&packet);
    }

    /// Spawns a cluster of particles in the world for all players in range.
    pub fn spawn_particles(
        &self,
        particle: pepo_data::particle::Particle,
        pos: Vector3<f64>,
        count: u32,
        offset: Vector3<f32>,
        max_speed: f32,
    ) {
        let packet = CParticle::new(
            false,
            false,
            pos,
            offset,
            max_speed,
            count as i32,
            (particle.to_id() as i32).into(),
            &[],
        );
        self.broadcast_particle_near(&packet, pos);
    }

    /// Plays a Bedrock level sound for players close enough to hear it.
    pub fn play_bedrock_level_sound(
        &self,
        sound_id: &str,
        position: &Vector3<f64>,
        extra_data: i32,
    ) {
        let packet = CLevelSoundEvent {
            sound_event: sound_id.to_string(),
            position: Vector3::new(position.x as f32, position.y as f32, position.z as f32),
            data: VarInt(extra_data),
            actor_identifier: String::new(),
            is_baby: false,
            is_global: false,
            actor_unique_id: 0,
            fire_at_position: None,
        };
        let chunk_pos = BlockPos::floored_v(*position).chunk_position();

        for player in self.players.load().iter() {
            if is_within_chebyshev_distance(chunk_pos, player.get_entity().chunk_pos.load(), 1)
                && let ClientPlatform::Bedrock(client) = player.client.as_ref()
                && let Ok(data) = client.serialize_packet(&packet)
            {
                client.try_enqueue_packet(data);
            }
        }
    }

    pub fn play_sound_expect(
        &self,
        player: &Player,
        sound: Sound,
        category: SoundCategory,
        position: &Vector3<f64>,
    ) {
        self.play_sound_raw_expect(player, sound as u16, category, position, 1.0, 1.0);
    }

    pub fn play_sound_raw(
        &self,
        sound_id: u16,
        category: SoundCategory,
        position: &Vector3<f64>,
        volume: f32,
        pitch: f32,
    ) {
        let seed = rand::rng().random::<i64>();
        let packet = CSoundEffect::new(IdOr::Id(sound_id), category, position, volume, pitch, seed);

        // Calculate the number of chunks the sound can be heard from based on its volume.
        let audible_chunks = f64::from(volume.max(1.0)).ceil() as i32;
        let chunk_pos = BlockPos::floored_v(*position).chunk_position();

        let players = self.players.load();
        // Vanilla `PlayerList.broadcast`: true 3D distance, radius 16 (16 * volume above 1.0).
        let radius = if volume > 1.0 {
            f64::from(volume) * 16.0
        } else {
            16.0
        };
        let radius_sq = radius * radius;
        let recipients = players.iter().filter(|p| {
            let center = p.get_entity().chunk_pos.load();
            // Cheap chunk pre-filter, then the exact distance.
            is_within_chebyshev_distance(chunk_pos, center, audible_chunks)
                && p.position().squared_distance_to_vec(position) < radius_sq
        });

        let recipients_by_version = Self::collect_java_recipients_by_version(recipients);
        Self::broadcast_java_grouped(&packet, recipients_by_version);
    }

    /// Vanilla `Level.playSound(null, entity, ..)`: an entity-bound sound (`ClientboundSoundEntityPacket`) for the players
    /// near the entity.
    pub fn play_sound_at_entity(
        &self,
        sound: Sound,
        category: SoundCategory,
        entity: &Entity,
        volume: f32,
        pitch: f32,
    ) {
        self.play_sound_at_entity_except(None, sound, category, entity, volume, pitch);
    }

    /// Like [`Self::play_sound_at_entity`], skipping `except` (vanilla `Level.playSound(player, entity, ..)`).
    pub fn play_sound_at_entity_except(
        &self,
        except: Option<&Player>,
        sound: Sound,
        category: SoundCategory,
        entity: &Entity,
        volume: f32,
        pitch: f32,
    ) {
        let seed = rand::rng().random::<i64>();
        let packet = pepo_protocol::java::client::play::CEntitySoundEffect::new(
            IdOr::Id(sound as u16),
            category,
            VarInt(entity.entity_id),
            volume,
            pitch,
            seed,
        );
        let radius = f64::from(volume.max(1.0)) * 16.0;
        let origin = entity.pos.load();
        let players = self.players.load();
        let recipients = players.iter().filter(|p| {
            except.is_none_or(|e| e.gameprofile.id != p.gameprofile.id)
                && p.position().squared_distance_to_vec(&origin) < radius * radius
        });
        let recipients_by_version = Self::collect_java_recipients_by_version(recipients);
        Self::broadcast_java_grouped(&packet, recipients_by_version);
    }

    pub fn play_sound_raw_expect(
        &self,
        player: &Player,
        sound_id: u16,
        category: SoundCategory,
        position: &Vector3<f64>,
        volume: f32,
        pitch: f32,
    ) {
        let seed = rand::rng().random::<i64>();
        let packet = CSoundEffect::new(IdOr::Id(sound_id), category, position, volume, pitch, seed);

        let audible_chunks = f64::from(volume.max(1.0)).ceil() as i32;
        let chunk_pos = BlockPos::floored_v(*position).chunk_position();

        let players = self.players.load();
        let recipients = players.iter().filter(|p| {
            // Skip the expected player
            if p.gameprofile.id == player.gameprofile.id {
                return false;
            }

            let center = p.get_entity().chunk_pos.load();
            let radius = if volume > 1.0 {
                f64::from(volume) * 16.0
            } else {
                16.0
            };
            is_within_chebyshev_distance(chunk_pos, center, audible_chunks)
                && p.position().squared_distance_to_vec(position) < radius * radius
        });

        let recipients_by_version = Self::collect_java_recipients_by_version(recipients);
        Self::broadcast_java_grouped(&packet, recipients_by_version);
    }

    pub fn play_block_sound(&self, sound: Sound, category: SoundCategory, position: BlockPos) {
        let new_vec = Vector3::new(
            f64::from(position.0.x) + 0.5,
            f64::from(position.0.y) + 0.5,
            f64::from(position.0.z) + 0.5,
        );
        self.play_sound(sound, category, &new_vec);
    }

    pub fn play_block_sound_expect(
        &self,
        player: &Player,
        sound: Sound,
        category: SoundCategory,
        position: BlockPos,
    ) {
        let new_vec = Vector3::new(
            f64::from(position.0.x) + 0.5,
            f64::from(position.0.y) + 0.5,
            f64::from(position.0.z) + 0.5,
        );
        self.play_sound_expect(player, sound, category, &new_vec);
    }

    #[expect(clippy::too_many_lines)]
    pub fn tick(self: &Arc<Self>, server: &Arc<Server>) {
        let start = std::time::Instant::now();

        self.handling_tick.store(true, Ordering::Release);
        if server.tick_rate_manager.runs_normally() {
            let now = self.get_world_age();
            self.worldborder
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .tick(now);
        }
        self.level.light_engine.flush_pending(&self.level);
        self.flush_block_updates();
        self.update_active_chunks();
        self.run_pending_post_processing();
        self.process_poi_chunks();
        self.tick_environment();
        let mut raids = {
            let mut guard = self
                .raids
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            std::mem::take(&mut *guard)
        };
        raids.tick(self);
        {
            let mut guard = self
                .raids
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            for (id, raid) in guard.raid_map.drain() {
                raids.raid_map.insert(id, raid);
            }
            raids.next_id = raids.next_id.max(guard.next_id);
            *guard = raids;
        };

        let t_chunks = std::time::Instant::now();
        self.tick_chunks();
        let chunk_elapsed = t_chunks.elapsed();
        // Vanilla `runBlockEvents`: after scheduled and random ticks, before entities
        let t_ev = std::time::Instant::now();
        self.flush_synced_block_events();
        let _ev_elapsed = t_ev.elapsed();
        self.level.light_engine.flush_pending(&self.level);
        self.handling_tick.store(false, Ordering::Release);

        let players = self.ticking_players();
        let player_count = players.len();

        let t_players = std::time::Instant::now();
        // Vanilla handles all packets before any player ticks
        self.packet_phase.store(true, Ordering::Release);
        // One player after another, like vanilla: packet handlers read and then write shared state
        // (containers, blocks, entities) without further locking.
        for player in &players {
            player.process_inbound_packets();
        }
        self.packet_phase.store(false, Ordering::Release);
        // Vanilla handles the packets (server tasks) before the level tick, so a block event a packet queued (note
        // block, chest lid, ...) runs in the same tick; here the packets run after it, so run the queue again now.
        let has_block_events = !self
            .synced_block_event_queue
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_empty();
        if has_block_events {
            self.handling_tick.store(true, Ordering::Release);
            self.flush_synced_block_events();
            self.handling_tick.store(false, Ordering::Release);
        }
        // Vanilla `ServerChunkCache.tick` -> `ChunkMap.tick`: who sees whom is settled before the entities tick; what
        // changed is sent after them (`send_entity_changes`).
        self.entity_tracker.update_tracking(self);
        players.par_iter().for_each(|player| {
            player.tick(server);
        });
        for player in &players {
            player.tick_block_breaking();
        }
        // Vanilla `ServerPlayer.pushEntities`: one player after another, not while frozen
        if server.tick_rate_manager.runs_normally() {
            for player in &players {
                player.push_entities();
            }
        }
        {
            let locator_bar = self.level_info.load().game_rules.locator_bar;
            let mut waypoints = self
                .waypoints
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            // a joining player takes part once the join sequence has added it
            let tracked: Vec<_> = self
                .players
                .load()
                .iter()
                .filter(|p| {
                    !p.joining.load(Ordering::Relaxed) || waypoints.is_receiver(p.gameprofile.id)
                })
                .cloned()
                .collect();
            waypoints.tick(locator_bar, &tracked);
        };
        let player_elapsed = t_players.elapsed();

        let entities_to_tick = self.entities.load();
        let entity_count = entities_to_tick.len();
        let active_chunks = self
            .active_chunks
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        let level_for_entities = self.level.clone();

        let t_entities = std::time::Instant::now();
        let tickable: Vec<_> = entities_to_tick
            .par_iter()
            .filter_map(|entity| {
                let entity_chunk = entity.get_entity().chunk_pos.load();
                if !active_chunks.contains(&entity_chunk) {
                    return None;
                }
                if !level_for_entities.is_chunk_loaded(&entity_chunk) {
                    return None;
                }
                // spawned by a player packet this tick: its first tick is the next one
                if entity
                    .get_entity()
                    .skip_next_tick
                    .swap(false, Ordering::Relaxed)
                {
                    return None;
                }
                Some((entity, entity_chunk))
            })
            .collect();

        // Entities that can affect each other tick in list order; separate islands run in
        // parallel.
        let islands_config = &server.advanced_config.world.entity_islands;
        let plan_islands = !entity_islands::plugins_observe_entity_ticks(server)
            && self
                .island_schedule
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .should_plan(tickable.len());
        let islands = if plan_islands {
            let islands = (|| {
                let reports: Vec<_> = tickable
                    .par_iter()
                    .map(|(entity, _)| {
                        entity_islands::EntityReach::of(entity.as_ref(), islands_config)
                    })
                    .collect();
                let block_write_checks: Vec<_> = reports
                    .iter()
                    .zip(&tickable)
                    .map(|(report, (entity, _))| report.block_write_check(entity.as_ref()))
                    .collect();
                let mut reaches = entity_islands::resolve(reports, islands_config)?;
                entity_islands::prune_block_writes(self, &mut reaches, &block_write_checks)?;
                let nodes: Vec<_> = tickable
                    .iter()
                    .map(|(entity, _)| entity.get_entity().entity_id)
                    .zip(reaches)
                    .collect();
                let ticking: FxHashSet<i32> = nodes.iter().map(|(id, _)| *id).collect();
                let idle_entities: Vec<_> = entities_to_tick
                    .iter()
                    .map(|entity| entity.get_entity())
                    .filter(|entity| !ticking.contains(&entity.entity_id))
                    .map(|entity| (entity.entity_id, entity.bounding_box.load()))
                    .collect();
                // Includes the vehicle, like the pickup area.
                let player_bodies: Vec<_> = players
                    .iter()
                    .map(|player| (player.get_entity().entity_id, pickup_body(player).0))
                    .collect();
                let mut islands =
                    entity_islands::partition(&nodes, &idle_entities, &player_bodies)?;
                // Start the largest islands first.
                islands
                    .islands
                    .sort_by_key(|island| std::cmp::Reverse(island.len()));
                Some(islands)
            })();
            let parallel = self
                .island_schedule
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .record_plan(islands.as_ref().map_or(tickable.len(), |islands| {
                    islands.islands.first().map_or(0, Vec::len)
                }));
            islands.filter(|_| parallel)
        } else {
            None
        };
        let first_order = self.level.reserve_entity_tick_orders(tickable.len());

        let server_ref = server.as_ref();
        let tick_entity = |index: usize| {
            let (entity, _) = &tickable[index];
            order::set_entity_order(Some(first_order + index as u64 * order::ORDERS_PER_ENTITY));

            let base = entity.get_entity();
            base.tick_count.fetch_add(1, Relaxed);
            // Vanilla `rideTick`: a rider starts its tick without motion
            if base.has_vehicle() {
                base.velocity.store(Vector3::default());
            }
            let y_before_tick = base.pos.load().y;
            entity.tick(entity.as_ref(), server_ref);
            // Vanilla projectiles move through `Entity.move`: the distance their position really changed by (after the
            // hit clipped it) is their fall distance
            if crate::entity::projectile::is_projectile(base.entity_type) {
                let nudge = base.fall_nudge_y.swap(0.0);
                base.count_fall_distance(base.pos.load().y - y_before_tick + nudge);
            }
            // Vanilla runs `applyEffectsFromBlocks` (entityInside) every tick for these types; Pepo's own tick only
            // does so for items, orbs, TNT, falling blocks and living entities.
            if base.is_alive() && crate::entity::applies_block_effects_after_tick(base.entity_type)
            {
                base.tick_block_collisions(entity.as_ref());
            }
        };
        if let Some(islands) = islands {
            islands
                .islands
                .par_iter()
                .with_max_len(1)
                .for_each(|island| {
                    for &index in island {
                        #[cfg(debug_assertions)]
                        entity_islands::enter(&islands, tickable[index].0.get_entity().entity_id);
                        tick_entity(index);
                    }
                    order::set_entity_order(None);
                    #[cfg(debug_assertions)]
                    entity_islands::leave();
                });
        } else {
            for index in 0..tickable.len() {
                tick_entity(index);
            }
            order::set_entity_order(None);
        }
        // Vanilla `rideTick`: riders follow their vehicle's seat once it has moved
        tickable.par_iter().for_each(|(entity, _)| {
            if !entity.is_passenger() && entity.get_entity().has_passengers() {
                crate::entity::ride_tick_riders(entity.as_ref());
            }
        });
        self.order_tick_spawns();
        let entity_elapsed = t_entities.elapsed();

        // Vanilla ticks block entities in block-ticking chunks, which reach one chunk past the active (entity-ticking)
        // ones: a hopper in the chunk next to a force-loaded one still works.
        let mut block_entities: Vec<Arc<dyn BlockEntity>> = Vec::new();
        for chunk_block_entities in &self.block_entities {
            let pos = *chunk_block_entities.key();
            if active_chunks::is_block_ticking(&active_chunks, pos) {
                block_entities.extend(chunk_block_entities.values().cloned());
            }
        }
        let block_entity_count = block_entities.len();

        let t_be = std::time::Instant::now();
        // Vanilla ticks block entities sequentially in the order they were added to the level.
        block_entities.sort_by_cached_key(|be| {
            self.block_entity_order
                .get(&be.get_position())
                .map_or(u64::MAX, |order| *order)
        });
        // Never in parallel: hoppers and the like move items between block entities.
        for be in &block_entities {
            be.tick(self);
        }
        // Drained after all ticks, so changes (hopper -> chest) land in the same tick.
        self.flush_comparator_updates(&block_entities);
        let block_entity_elapsed = t_be.elapsed();

        self.level
            .chunk_loading
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .send_change();

        if let Some(ref fight_mutex) = self.dragon_fight {
            dragon_fight::DragonFight::tick(fight_mutex, self);
        }

        // Vanilla `ServerLevel.tick` ends with `ChunkMap.sendEntityChanges`; `doTick` below comes after it.
        let t_sync = std::time::Instant::now();
        self.send_entity_changes(server);
        let sync_elapsed = t_sync.elapsed();

        let t_do_tick = std::time::Instant::now();
        // Vanilla `ServerPlayer.doTick` (pickup in `Player.aiStep`) runs after the level tick, so an item's
        // pickup delay and an orb's attraction have already advanced this tick. One player after another.
        // Vanilla `ServerPlayer.doTick`: the player's living tick (`HurtTime`, fire, effects) runs after the level
        // tick, so damage dealt by an entity this tick lands before the `HurtTime` decrement.
        players.par_iter().for_each(|player| {
            player.do_tick(server);
        });
        for player in &players {
            touch_entities(self, player);
            // an item picked up just now fires `inventory_changed` in the same tick (vanilla `broadcastChanges`)
            player.check_inventory_advancements();
            // vanilla `doTick` also syncs health/food after the level tick: damage dealt by an entity this tick is sent now
            player.hunger_manager.tick(player);
            player.tick_health();
        }
        let do_tick_elapsed = t_do_tick.elapsed();

        self.level.light_engine.flush_pending(&self.level);
        let total_elapsed = start.elapsed();
        if total_elapsed.as_millis() > 50 {
            debug!(
                "Slow Tick [{}ms]: Chunks: {:?} | Players({}): {:?} | Entities({}): {:?} | Block Entities({}): {:?} | Entity changes: {:?} | DoTick: {:?}",
                total_elapsed.as_millis(),
                chunk_elapsed,
                player_count,
                player_elapsed,
                entity_count,
                entity_elapsed,
                block_entity_count,
                block_entity_elapsed,
                sync_elapsed,
                do_tick_elapsed,
            );
        }
    }

    /// Vanilla `ChunkMap.sendEntityChanges`: the movement, data and velocity every viewer gets once per tick.
    pub(crate) fn send_entity_changes(&self, server: &Server) {
        for player in self.ticking_players() {
            player.send_velocity_changes();
        }
        self.entity_tracker.send_changes(self);
        // the item-frame map branch of `ServerEntity.sendChanges` (frame markers and their map packets) belongs to the
        // same pass, before the players' map updates of `doTick`
        let active_chunks = self
            .active_chunks
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for entity in self.entities.load().iter() {
            if let Some(frame) = entity
                .cast_any()
                .downcast_ref::<crate::entity::decoration::item_frame::ItemFrameEntity>(
            ) && active_chunks.contains(&entity.get_entity().chunk_pos.load())
            {
                frame.tracker_tick(server);
            }
        }
    }

    fn send_block_updated(
        &self,
        position: &BlockPos,
        old_state: BlockStateId,
        new_state: BlockStateId,
    ) {
        self.register_block_change(*position, new_state);
        // Extracted collision lists are canonical VoxelShape.toAabbs() geometry.
        if old_state.to_state().collision_shapes == new_state.to_state().collision_shapes {
            return;
        }
        let ticking = {
            let active = self
                .active_chunks
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            active.contains(&position.chunk_position())
        };
        if !ticking {
            return;
        }
        let sequence = self
            .navigation_change_sequence
            .fetch_add(1, Ordering::AcqRel)
            + 1;
        let entities = self.entities.load_full();
        for entity in entities.iter() {
            if let Some(mob) = entity.get_mob() {
                mob.get_mob_entity()
                    .on_navigation_block_changed(*position, self.uuid, sequence);
            }
        }
    }

    pub fn register_block_change(&self, position: BlockPos, block_state_id: BlockStateId) {
        self.unsent_block_changes
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(position, block_state_id);
    }

    /// Queues block state changes for broadcast to nearby players.
    ///
    /// Call [`flush_block_updates`](Self::flush_block_updates) afterward to send the packets.
    pub fn queue_block_updates(&self, changes: &[(BlockPos, BlockStateId)]) {
        let mut guard = self
            .unsent_block_changes
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for (pos, state_id) in changes {
            guard.insert(*pos, *state_id);
        }
    }

    #[expect(clippy::too_many_lines)]
    pub fn flush_block_updates(&self) {
        // vanilla `ChunkHolder.broadcastChanges`: the light update of a chunk goes out before its block changes
        self.broadcast_light_changes();
        let mut block_state_updates_by_chunk_section: HashMap<
            Vector3<i32>,
            Vec<(BlockPos, BlockStateId)>,
        > = HashMap::new();
        let changes = {
            let mut guard = self
                .unsent_block_changes
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            std::mem::take(&mut *guard)
        };
        for (position, marked_state_id) in changes {
            // vanilla `ChunkHolder.broadcastChanges` reads the state when it flushes, not the one of the marking write: a
            // piston that replaced a block silently (flag 68) after a fluid update marked the cell shows its moving block
            let block_state_id = if self.level.is_chunk_loaded(&position.chunk_position()) {
                self.get_block_state_id(&position)
            } else {
                marked_state_id
            };
            let chunk_section = chunk_section_from_pos(&position);
            block_state_updates_by_chunk_section
                .entry(chunk_section)
                .or_default()
                .push((position, block_state_id));
        }

        // The water layer is a Bedrock-only packet: do not build it for a Java-only audience
        let any_bedrock = !block_state_updates_by_chunk_section.is_empty()
            && self
                .players
                .load()
                .iter()
                .any(|p| matches!(p.client.as_ref(), ClientPlatform::Bedrock(_)));
        for (chunk_section, updates) in block_state_updates_by_chunk_section {
            if updates.is_empty() {
                continue;
            }
            let chunk_pos = Vector2::new(chunk_section.x, chunk_section.z);
            if updates.len() == 1 {
                let (block_pos, block_state_id) = updates[0];
                let be_block_id = BlockState::to_be_network_id(block_state_id);
                self.broadcast_to_chunk_editioned(
                    chunk_pos,
                    &CBlockUpdate::new(block_pos, i32::from(block_state_id.as_u16()).into()),
                    &pepo_protocol::bedrock::client::CUpdateBlock::new(block_pos, be_block_id),
                );
                if let Some(block_entity) = self.get_block_entity(&block_pos)
                    && let Some(nbt) = Self::java_update_tag(block_entity.as_ref())
                {
                    let bytes = pepo_nbt::Nbt::from(nbt).write_unnamed();
                    self.broadcast_to_chunk(
                        chunk_pos,
                        &CBlockEntityData::new(
                            block_pos,
                            VarInt(block_entity.get_id() as i32),
                            bytes.as_ref().into(),
                        ),
                    );
                }
                if let Some(data) = self.bedrock_block_entity_data(block_state_id, block_pos) {
                    self.broadcast_to_chunk_bedrock(
                        chunk_pos,
                        &CBlockActorData::new(block_pos, data),
                    );
                }
            } else {
                let players = self.players.load();
                let mut java_recipients = Vec::new();

                let recipients = players.iter().filter(|p| {
                    p.watched_section
                        .load()
                        .is_within_distance(chunk_pos.x, chunk_pos.y)
                });

                let mut bedrock_packets = Vec::new();
                for (block_pos, block_state_id) in &updates {
                    let be_block_id = BlockState::to_be_network_id(*block_state_id);
                    let update_packet =
                        pepo_protocol::bedrock::client::CUpdateBlock::new(*block_pos, be_block_id);
                    let actor_packet = self
                        .bedrock_block_entity_data(*block_state_id, *block_pos)
                        .map(|data| CBlockActorData::new(*block_pos, data));
                    bedrock_packets.push((update_packet, actor_packet));
                }

                let mut bedrock_recipients = Vec::new();
                for p in recipients {
                    match p.client.as_ref() {
                        ClientPlatform::Java(_) => java_recipients.push(p),
                        ClientPlatform::Bedrock(be_client) => {
                            bedrock_recipients.push(be_client);
                        }
                    }
                }

                for be_client in bedrock_recipients {
                    for (update_packet, actor_packet) in &bedrock_packets {
                        if let Ok(data) = be_client.serialize_packet(update_packet) {
                            be_client.try_enqueue_packet(data);
                        }
                        if let Some(actor_packet) = actor_packet
                            && let Ok(data) = be_client.serialize_packet(actor_packet)
                        {
                            be_client.try_enqueue_packet(data);
                        }
                    }
                }

                let recipients_by_version =
                    Self::collect_java_recipients_by_version(java_recipients.into_iter());
                Self::broadcast_java_grouped(
                    &CMultiBlockUpdate::new(&updates),
                    recipients_by_version,
                );

                for (block_pos, _) in &updates {
                    if let Some(block_entity) = self.get_block_entity(block_pos)
                        && let Some(nbt) = Self::java_update_tag(block_entity.as_ref())
                    {
                        let bytes = pepo_nbt::Nbt::from(nbt).write_unnamed();
                        self.broadcast_to_chunk(
                            chunk_pos,
                            &CBlockEntityData::new(
                                *block_pos,
                                VarInt(block_entity.get_id() as i32),
                                bytes.as_ref().into(),
                            ),
                        );
                    }
                }
            }

            let mut bedrock_water_packets = Vec::new();
            for (block_pos, block_state_id) in updates.iter().filter(|_| any_bedrock) {
                let water_state = bedrock_water_state(*block_state_id);
                let packet = pepo_protocol::bedrock::client::CUpdateBlock::with_layer(
                    *block_pos,
                    BlockState::to_be_network_id(water_state),
                    1,
                );
                bedrock_water_packets.push(packet);
            }

            if !bedrock_water_packets.is_empty() {
                let players = self.players.load();
                let recipients = players.iter().filter(|player| {
                    player
                        .watched_section
                        .load()
                        .is_within_distance(chunk_pos.x, chunk_pos.y)
                });
                for player in recipients {
                    if let ClientPlatform::Bedrock(client) = player.client.as_ref() {
                        for packet in &bedrock_water_packets {
                            if let Ok(data) = client.serialize_packet(packet) {
                                client.try_enqueue_packet(data);
                            }
                        }
                    }
                }
            }
        }
    }

    pub fn tick_environment(self: &Arc<Self>) {
        {
            let mut level_time = self
                .level_time
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let advance_time = self.level_info.load().game_rules.advance_time;
            // Vanilla `ServerLevel.tickTime`. Periodic `CUpdateTime` is
            // `forceGameTimeSynchronization` in `Server::tick_worlds`, *before*
            // this increment.
            level_time.tick(advance_time);
            self.level.set_game_time(level_time.world_age);

            // Auto-save logic
            if level_time.world_age % 100 == 0 {
                self.level.should_unload.store(true, Relaxed);
                let cleaned_chunks = self.without_forced(&self.level.clean_memory());
                if !cleaned_chunks.is_empty() {
                    let world_clone = self.clone();
                    if let Some(server) = self.server.upgrade() {
                        server.spawn_task(async move {
                            world_clone.remove_entities_in_chunks(&cleaned_chunks).await;
                            world_clone.level.clean_entity_chunks(&cleaned_chunks);
                        });
                    }
                }
                // If autosave is configured and this tick will trigger an autosave, don't double notify
                if self.level.autosave_ticks == 0 {
                    self.level.level_channel.notify();
                } else {
                    let autosave = self.level.autosave_ticks as i64;
                    if autosave == 0 || level_time.world_age % autosave != 0 {
                        self.level.level_channel.notify();
                    }
                }
            }
            if self.level.autosave_ticks > 0 && self.level.save_enabled.load(Relaxed) {
                let autosave = self.level.autosave_ticks as i64;
                if autosave > 0 && level_time.world_age % autosave == 0 {
                    self.level.should_save.store(true, Relaxed);
                    self.level.level_channel.notify();
                    // Vanilla's periodic save also rewrites `level.dat` (game time, weather, game rules).
                    if self.dimension.minecraft_name == Dimension::OVERWORLD.minecraft_name
                        && let Some(server) = self.server.upgrade()
                    {
                        let server_clone = server.clone();
                        server.spawn_task(async move {
                            if let Err(err) = server_clone.save_world_info() {
                                error!("Failed to autosave level.dat: {err}");
                            }
                        });
                    }
                }
            }
        }

        // Vanilla `Level.canHaveWeather`
        if self.dimension.has_skylight
            && !self.dimension.has_ceiling
            && self.dimension.minecraft_name != Dimension::THE_END.minecraft_name
        {
            let advance = self.level_info.load().game_rules.advance_weather;
            let mut levels = self
                .weather
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            self.with_weather_data(|data| levels.tick_weather(self, data, advance));
        }

        self.update_sleeping_player_list();
        // Vanilla's clock ticks before the level, so the skip lands exactly on the morning marker: after `tick` here
        self.tick_sleeping();
    }

    /// Vanilla `ServerLevel.tick`: enough deep sleepers skip to the next morning, day-time thunderstorms included.
    fn tick_sleeping(self: &Arc<Self>) {
        if !self.should_skip_night() {
            return;
        }
        let (advance_time, advance_weather) = {
            let info = self.level_info.load();
            (
                info.game_rules.advance_time,
                info.game_rules.advance_weather,
            )
        };
        if advance_time {
            let level_time = {
                let mut guard = self
                    .level_time
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                let time = guard.time_of_day + 24000;
                guard.set_time(time - time % 24000);
                guard.clone()
            };
            level_time.send_time(self);
        }

        // Vanilla `wakeUpAllPlayers`: the sleepers are removed first, so waking them announces nothing
        self.sleep_status.fetch_and(0xFFFF_0000, Relaxed);
        for player in self.players.load().iter() {
            if player.is_sleeping() {
                player.stop_sleep(false);
            }
        }

        if advance_weather && self.is_raining() {
            self.with_weather_data(weather::WeatherData::reset_weather_cycle);
        }
    }

    pub fn tick_chunks(self: &Arc<Self>) {
        const INHABITED_TIME_BATCH_SIZE: usize = 1024;
        let active_chunks = self
            .active_chunks
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        let tick_data = self
            .level
            .get_tick_data(|pos| active_chunks::is_block_ticking(&active_chunks, pos));

        // 1. Scheduled block ticks run sequentially in (priority, sub-tick order), like vanilla
        // `LevelTicks`: a tick reads and writes its neighbours and schedules follow-up ticks, so
        // running batches of the sorted list concurrently made redstone timing depend on threads.
        for scheduled_tick in &tick_data.block_ticks {
            let pos = scheduled_tick.position;
            let block = self.get_block(&pos);
            // vanilla `ServerLevel.tickBlock`: a tick only runs if the block is still the scheduled one
            if block.id != scheduled_tick.value.id {
                continue;
            }
            if let Some(pepo_block) = self.block_registry.get_pepo_block(block.id) {
                pepo_block.on_scheduled_tick(OnScheduledTickArgs {
                    world: self,
                    block,
                    position: &pos,
                });
            }
        }

        // 2. Fluid ticks run sequentially in (priority, sub-tick order), like vanilla `LevelTicks`: a fluid tick
        // reads and writes its neighbours and schedules follow-up ticks, so running batches of the sorted list
        // concurrently made the outcome depend on thread timing.
        for scheduled_tick in &tick_data.fluid_ticks {
            let pos = scheduled_tick.position;
            let fluid = self.get_fluid(&pos);
            // vanilla `ServerLevel.tickFluid`: a tick only runs if the cell still holds the scheduled fluid
            if !fluid.matches_type(scheduled_tick.value) {
                continue;
            }
            if let Some(pumpkin_fluid) = self.block_registry.get_pepo_fluid(fluid.id) {
                pumpkin_fluid.on_scheduled_tick(self, fluid, &pos);
            }
        }

        // 4. Calculate Spawn List (Sequential setup)
        let spawn_state = self.spawn_state.load();
        let (spawn_mobs, spawn_monsters, peaceful) = {
            let lock = self.level_info.load();
            (
                lock.game_rules.spawn_mobs,
                lock.game_rules.spawn_monsters,
                lock.difficulty == Difficulty::Peaceful,
            )
        };
        let spawn_enemies = !peaceful && spawn_monsters && spawn_mobs;
        let spawn_list = spawn_list_for_tick(self, &spawn_state, spawn_mobs, spawn_enemies);

        // 5. Sequential Chunk Spawners (vanilla `tickSpawningChunks`)
        // vanilla `ChunkMap.collectSpawningChunks`: only chunks with a non-spectator player within 128 blocks of the
        // chunk's middle (`anyPlayerCloseEnoughForSpawning`) spawn mobs, get lightning and gain inhabited time; a
        // force-loaded chunk nobody is near does not
        let near_players: Vec<(f64, f64)> = self
            .players
            .load()
            .iter()
            .filter(|player| !player.is_spectator())
            .map(|player| {
                let pos = player.get_entity().pos.load();
                (pos.x, pos.z)
            })
            .collect();
        let near_chunks: Vec<Vector2<i32>> = active_chunks
            .iter()
            .copied()
            .filter(|pos| {
                let (mx, mz) = (f64::from(pos.x * 16 + 8), f64::from(pos.y * 16 + 8));
                near_players
                    .iter()
                    .any(|(x, z)| (x - mx) * (x - mx) + (z - mz) * (z - mz) < 16384.0)
            })
            .collect();

        // Thunder does not depend on the spawn list (vanilla `tickSpawningChunk`)
        let thundering = self.is_raining() && self.is_thundering();
        if thundering || !spawn_list.is_empty() {
            let mut spawning_chunks = Vec::with_capacity(near_chunks.len());
            for pos in &near_chunks {
                if let Some(chunk) = self.level.read_chunk_sync(pos, std::clone::Clone::clone) {
                    spawning_chunks.push((*pos, chunk));
                }
            }

            spawning_chunks.shuffle(&mut rng());

            for (pos, chunk) in spawning_chunks {
                self.tick_spawning_chunk(pos, &chunk, &spawn_list, &spawn_state, thundering);
            }
        }

        // 6. Random ticks (vanilla `ServerChunkCache.tickChunks` -> `ServerLevel.tickChunk` per block-ticking chunk).
        self.random_tick_chunks(&active_chunks);

        // 7. vanilla `tickCustomSpawners`, after the chunk ticks
        if spawn_mobs && self.dimension == Dimension::OVERWORLD {
            self.phantom_spawner.tick(self, spawn_enemies);
            self.patrol_spawner.tick(self, spawn_enemies);
            self.cat_spawner.tick(self);
            self.village_siege.tick(self, spawn_enemies);
            self.wandering_trader_spawner.tick(self);
        }

        // Batch these cheap lookups and atomic increments to avoid waking Rayon
        // workers for tiny tasks every tick, while retaining parallelism for large sets.
        let loaded_chunks = self.level.loaded_chunks.clone();
        near_chunks
            .par_iter()
            .with_min_len(INHABITED_TIME_BATCH_SIZE)
            .for_each(|pos| {
                if let Some(chunk) = loaded_chunks.get(pos) {
                    chunk.inhabited_time.fetch_add(1, Relaxed);
                }
            });
    }

    /// The shared world random stream (vanilla `Level.random`), see `world_random`.
    pub fn world_random(&self) -> std::sync::MutexGuard<'_, world_random::WorldRandom> {
        self.world_random
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// vanilla `Level.random.nextInt(bound)`.
    pub fn random_int(&self, bound: i32) -> i32 {
        self.world_random().random.next_bounded_i32(bound)
    }

    /// Runs `f` with the world stream (vanilla `Level.random`) wrapped as a `RandomGenerator`. The stream is moved out of
    /// the mutex for the duration of `f` (a nested `random_int` from a callback inside `f` would see a scratch stream
    /// instead; tree placement does not draw from the world stream).
    pub fn with_world_random_generator<R>(
        &self,
        f: impl FnOnce(&mut pepo_util::random::RandomGenerator) -> R,
    ) -> R {
        let taken = std::mem::replace(
            &mut self.world_random().random,
            pepo_util::random::legacy_rand::LegacyRand::from_seed(get_seed()),
        );
        let mut generator = pepo_util::random::RandomGenerator::Legacy(taken);
        let result = f(&mut generator);
        if let pepo_util::random::RandomGenerator::Legacy(l) = generator {
            self.world_random().random = l;
        }
        result
    }

    /// vanilla `Direction.Plane.HORIZONTAL.getRandomDirection(level.random)`.
    pub fn random_horizontal(&self) -> pepo_data::block_properties::HorizontalFacing {
        let dirs = pepo_data::BlockDirection::horizontal_worldgen();
        dirs[self.random_int(dirs.len() as i32) as usize]
    }

    /// vanilla `Level.random.nextFloat()`.
    pub fn random_float(&self) -> f32 {
        self.world_random().random.next_f32()
    }

    /// vanilla `Level.random.nextDouble()`.
    pub fn random_double(&self) -> f64 {
        self.world_random().random.next_f64()
    }

    /// vanilla `Level.random.nextBoolean()`.
    pub fn random_bool(&self) -> bool {
        self.world_random().random.next_bool()
    }

    /// Runs the block and fluid `randomTick` callbacks of one sampled position (vanilla `ServerLevel.tickChunk` body).
    fn run_random_tick(self: &Arc<Self>, pos: &BlockPos) {
        let (block, fluid) = self.get_block_and_fluid(pos);
        let state = self.get_block_state_id(pos);
        if world_random::parity_trace() {
            crate::trace_line(format_args!(
                "[parity-rt] {} {} {} {} random={:x}",
                pos.0.x,
                pos.0.y,
                pos.0.z,
                block.name,
                self.world_random().random.state()
            ));
        }
        if pepo_data::block_properties::has_random_ticks(state)
            && let Some(pepo_block) = self.block_registry.get_pepo_block(block.id)
        {
            pepo_block.random_tick(RandomTickArgs {
                world: self,
                block,
                position: pos,
            });
        }
        // vanilla `LiquidBlock.randomTick` forwards to `FluidState.randomTick` (so a sampled lava block runs the fluid
        // callback twice: once as the block's randomTick and once from `ServerLevel.tickChunk`'s fluid step).
        if (block == &Block::LAVA || block == &Block::WATER)
            && pepo_world::chunk::palette::has_random_ticking_fluid(state)
            && let Some(pumpkin_fluid) = self.block_registry.get_pepo_fluid(fluid.id)
        {
            pumpkin_fluid.random_tick(fluid, self, pos);
        }
        // vanilla re-reads the fluid state of the state it sampled before the block callback; a callback that changed
        // the block is not visible to the fluid check.
        if pepo_world::chunk::palette::has_random_ticking_fluid(state)
            && let Some(pumpkin_fluid) = self.block_registry.get_pepo_fluid(fluid.id)
        {
            pumpkin_fluid.random_tick(fluid, self, pos);
        }
    }

    /// Vanilla `ServerChunkCache.tickChunks` -> `ServerLevel.tickChunk`.
    ///
    /// Chunks are processed in vanilla order (ascending `ChunkPos.asLong`, i.e. z then x as unsigned). Per chunk
    /// `randomTickSpeed` `random.nextInt(48)` precipitation draws come first, then per randomly-ticking section
    /// `randomTickSpeed` positions from the `randValue` LCG, each followed immediately by the block and fluid callbacks
    /// (they run on the tick thread, sequentially, so one callback sees the changes of the previous one and the shared
    /// stream is consumed in vanilla order). Precipitation (ice/snow/cauldron fill) is in `precipitation.rs`.
    fn random_tick_chunks(self: &Arc<Self>, active_chunks: &FxHashSet<Vector2<i32>>) {
        let speed = self.level_info.load().game_rules.random_tick_speed.max(0);
        if speed == 0 || active_chunks.is_empty() {
            return;
        }
        // Seeded parity mode: strictly vanilla order and interleaving. Production (no PEPO_PARITY_SEED): positions are
        // sampled the same way but the callbacks run in parallel afterwards (performance first; same distribution,
        // not vanilla ordering; see DEVIATIONS.md).
        let sequential = world_random::parity_seed().is_some();
        let mut deferred: Vec<BlockPos> = Vec::new();
        let mut order: Vec<Vector2<i32>> = active_chunks.iter().copied().collect();
        order.sort_unstable_by_key(|p| (p.y, p.x as u32));
        for pos in order {
            let (chunk_x, chunk_z) = (pos.x * 16, pos.y * 16);
            if world_random::parity_trace() {
                let st = self.world_random().random.state();
                crate::trace_line(format_args!(
                    "[parity-chunk] {} {} random={st:x}",
                    pos.x, pos.y
                ));
            }
            {
                let mut wr = self.world_random();
                for _ in 0..speed {
                    if wr.random.next_bounded_i32(48) == 0 {
                        let (px, _, pz) = wr.block_random_pos(chunk_x, 0, chunk_z, 15);
                        // `tickPrecipitation` itself draws from the stream; run it between the draws like vanilla
                        drop(wr);
                        self.tick_precipitation(px, pz);
                        wr = self.world_random();
                    }
                }
            }
            let Some(chunk) = self
                .level
                .loaded_chunks
                .get(&pos)
                .map(|c| c.value().clone())
            else {
                continue;
            };
            let (section_count, min_y) = (chunk.section.count, chunk.section.min_y);
            let mask = chunk
                .section
                .randomly_ticking_mask
                .load(std::sync::atomic::Ordering::Relaxed);
            if mask == 0 {
                continue;
            }
            if sequential {
                for i in 0..section_count {
                    // vanilla reads `isRandomlyTicking()` of each section as it gets there (a callback can change it)
                    let live = chunk
                        .section
                        .randomly_ticking_mask
                        .load(std::sync::atomic::Ordering::Relaxed);
                    if live & (1 << i) == 0 {
                        continue;
                    }
                    let y_base = min_y + (i as i32 * 16);
                    for _ in 0..speed {
                        let (x, y, z) = self
                            .world_random()
                            .block_random_pos(chunk_x, y_base, chunk_z, 15);
                        let block_pos = BlockPos::new(x, y, z);
                        let state = self.get_block_state_id(&block_pos);
                        if pepo_data::block_properties::has_random_ticks(state)
                            || pepo_world::chunk::palette::has_random_ticking_fluid(state)
                        {
                            self.run_random_tick(&block_pos);
                        }
                    }
                }
            } else {
                // production: one chunk handle and one lock of the stream for all picks of the chunk (the callbacks run
                // afterwards, so nothing draws from the stream in between)
                let mut wr = self.world_random();
                for i in 0..section_count {
                    if mask & (1 << i) == 0 {
                        continue;
                    }
                    let y_base = min_y + (i as i32 * 16);
                    for _ in 0..speed {
                        let (x, y, z) = wr.block_random_pos(chunk_x, y_base, chunk_z, 15);
                        let Some(state) = chunk.section.get_block_absolute_y(
                            (x & 15) as usize,
                            y,
                            (z & 15) as usize,
                        ) else {
                            continue;
                        };
                        if pepo_data::block_properties::has_random_ticks(state)
                            || pepo_world::chunk::palette::has_random_ticking_fluid(state)
                        {
                            deferred.push(BlockPos::new(x, y, z));
                        }
                    }
                }
            }
        }
        if !deferred.is_empty() {
            deferred.par_chunks(32).for_each(|batch| {
                for pos in batch {
                    self.run_random_tick(pos);
                }
            });
        }
    }

    pub fn contains_any_liquid(&self, bounding_box: BoundingBox) -> bool {
        let min_x = bounding_box.min.x.floor() as i32;
        let max_x = bounding_box.max.x.floor() as i32;
        let min_y = bounding_box.min.y.floor() as i32;
        let max_y = bounding_box.max.y.floor() as i32;
        let min_z = bounding_box.min.z.floor() as i32;
        let max_z = bounding_box.max.z.floor() as i32;

        // LevelReader.containsAnyLiquid scans BlockPos.containing(min)..=BlockPos.containing(max), both inclusive
        // (a 1.0 wide box on a block edge, like the shulker's, reaches the next block).
        for x in min_x..=max_x {
            for y in min_y..=max_y {
                for z in min_z..=max_z {
                    let pos = BlockPos::new(x, y, z);
                    if self.get_fluid_and_fluid_state(&pos).0.id != Fluid::EMPTY.id {
                        return true;
                    }
                }
            }
        }

        false
    }

    // FlowingFluid.getFlow()
    pub fn get_fluid_velocity(
        &self,
        pos0: BlockPos,
        fluid0: &Fluid,
        state0: &FluidState,
    ) -> Vector3<f64> {
        let mut velo = Vector3::default();

        for dir in BlockDirection::horizontal() {
            let offset = dir.to_offset();
            let pos = pos0.offset(offset);

            let (neighbor_fluid, neighbor_state) = self.get_fluid_and_fluid_state(&pos);

            if neighbor_fluid.matches_type(fluid0) {
                let mut neighbor_height = neighbor_state.height;
                let mut amplitude = 0.0;

                if neighbor_height == 0.0 {
                    let state_id = self.get_block_state_id(&pos);
                    let block_id = state_id.to_block_id();
                    let block_state = state_id.to_state();

                    let blocks_movement = blocks_movement(block_state, block_id);

                    if !blocks_movement {
                        let down_pos = pos.down();
                        let (down_fluid, down_state) = self.get_fluid_and_fluid_state(&down_pos);

                        if down_fluid.matches_type(fluid0) {
                            neighbor_height = down_state.height;
                            if neighbor_height > 0.0 {
                                amplitude = f64::from(state0.height)
                                    - (f64::from(neighbor_height) - 0.888_888_9);
                            }
                        }
                    }
                } else if neighbor_height > 0.0 {
                    amplitude = f64::from(state0.height) - f64::from(neighbor_height);
                }

                if amplitude != 0.0 {
                    velo.x += f64::from(offset.x) * amplitude;
                    velo.z += f64::from(offset.z) * amplitude;
                }
            }
        }

        if state0.falling {
            for dir in BlockDirection::horizontal() {
                let pos = pos0.offset(dir.to_offset());

                if self.is_solid_face(fluid0.id, pos, dir.to_block_direction())
                    || self.is_solid_face(fluid0.id, pos.up(), dir.to_block_direction())
                {
                    if velo.length_squared() != 0.0 {
                        velo = velo.normalize();
                    }

                    velo.y -= 6.0;
                    break;
                }
            }
        }

        if velo.length_squared() == 0.0 {
            velo
        } else {
            velo.normalize()
        }
    }

    // FlowingFluid.isSolidFace()
    fn is_solid_face(&self, fluid0_id: u16, pos: BlockPos, direction: BlockDirection) -> bool {
        let id = self.get_block_state_id(&pos);

        let fluid = Fluid::from_state_id(id).unwrap_or(&Fluid::EMPTY);

        if Fluid::same_fluid_type(fluid.id, fluid0_id) {
            return false;
        }

        if direction == BlockDirection::Up {
            return true;
        }

        let block = Block::from_state_id(id);
        let state = BlockState::from_id(id);

        // Doesn't count blue ice or packed ice

        if block == &Block::ICE || block == &Block::FROSTED_ICE {
            return false;
        }

        state.is_side_solid(direction)
    }

    pub fn check_outline<F>(
        bounding_box: &BoundingBox,
        pos: BlockPos,
        state: &BlockState,
        use_outline_shape: bool,
        mut using_outline_shape: F,
    ) -> bool
    where
        F: FnMut(&BoundingBox),
    {
        if state.outline_shapes.is_empty() {
            // Apparently we need this for air and moving pistons

            return true;
        }

        let mut inside = false;
        'shapes: for shape in state.get_block_outline_shapes_at(&pos) {
            let outline_shape = shape.at_pos(pos);

            if outline_shape.intersects(bounding_box) {
                inside = true;

                if !use_outline_shape {
                    break 'shapes;
                }

                using_outline_shape(&outline_shape);
            }
        }

        inside
    }

    pub fn check_collision<F>(
        bounding_box: &BoundingBox,
        pos: BlockPos,
        state: &BlockState,
        use_collision_shape: bool,
        mut on_collision: F,
    ) -> bool
    where
        F: FnMut(&BoundingBox),
    {
        if state.is_air() || !state.is_solid() {
            return false;
        }

        let mut shapes = state
            .get_block_collision_shapes_at(&pos)
            .map(|shape| shape.at_pos(pos));

        if use_collision_shape {
            let mut collided = false;
            for collision_shape in shapes {
                if collision_shape.intersects(bounding_box) {
                    collided = true;
                    // Convert to BB and trigger the callback
                    on_collision(&collision_shape);
                }
            }
            collided
        } else {
            shapes.any(|s| s.intersects(bounding_box))
        }
    }

    /// Vanilla `LiquidBlock.getCollisionShape` for the one entity that can stand on a fluid: a strider above the
    /// lower half of a lava source block with no lava above it collides with that half block.
    fn strider_lava_shape(
        &self,
        entity: &dyn EntityBase,
        pos: &BlockPos,
        state_id: BlockStateId,
    ) -> Option<BoundingBox> {
        let entity = entity.get_entity();
        let top = f64::from(pos.0.y) + 0.5;
        (entity.entity_type == &EntityType::STRIDER
            && state_id == Block::LAVA.default_state.id
            && entity.pos.load().y > top - 1.0E-5
            && self.get_block(&pos.up()) != &Block::LAVA)
            .then(|| {
                BoundingBox::new(
                    pos.0.to_f64(),
                    Vector3::new(f64::from(pos.0.x) + 1.0, top, f64::from(pos.0.z) + 1.0),
                )
            })
    }

    // For adjusting movement
    pub fn get_block_collisions(
        &self,
        bounding_box: BoundingBox,
        entity: &dyn EntityBase,
    ) -> (Vec<BoundingBox>, Vec<(usize, BlockPos)>) {
        let mut collisions = Vec::new();

        let mut positions = Vec::new();

        let min = BlockPos::floored_v(bounding_box.min.add_raw(0.0, -0.50001, 0.0));
        let max = bounding_box.max_block_pos();
        let pos_iter = BlockPos::iterate(min, max);

        for pos in pos_iter {
            let state = self.get_block_state(&pos);

            if state.is_air() {
                continue;
            }

            let block = Block::from_state_id(state.id);
            let mut collided = false;

            if block == &Block::LAVA {
                if let Some(shape) = self.strider_lava_shape(entity, &pos, state.id)
                    && shape.intersects(&bounding_box)
                {
                    collided = true;
                    collisions.push(shape);
                }
            } else if block == &Block::POWDER_SNOW {
                if let Some(shape) =
                    crate::block::blocks::powder_snow::collision_shape_for_entity(entity, &pos)
                {
                    let shape = shape.at_pos(pos);
                    if shape.intersects(&bounding_box) {
                        collided = true;
                        collisions.push(shape);
                    }
                }
            } else if block == &Block::MOVING_PISTON {
                if let Some(entity_block) = self.get_block_entity(&pos)
                    && let Some(piston) = entity_block
                        .as_any()
                        .downcast_ref::<crate::block::entities::piston::PistonBlockEntity>(
                    )
                {
                    for shape in piston.collision_boxes() {
                        if shape.intersects(&bounding_box) {
                            collided = true;
                            collisions.push(shape);
                        }
                    }
                }
            } else {
                for shape in state.get_block_collision_shapes_at(&pos) {
                    let shape = shape.at_pos(pos);
                    if shape.intersects(&bounding_box) {
                        collided = true;
                        collisions.push(shape);
                    }
                }
            }

            if collided {
                positions.push((collisions.len(), pos));
            }
        }

        // vanilla `BlockCollisions` also visits the ring of cells around the box (`Cursor3D` edge and corner types): a
        // `moving_piston` block (dynamic shape) there contributes its shape, which extends out of its own cell, so an
        // entity resting on a block that a piston moves keeps its support. Only scanned while a piston is moving.
        if crate::block::entities::piston::piston_active(self.get_world_age()) {
            let ring_min = BlockPos::new(min.0.x - 1, min.0.y - 1, min.0.z - 1);
            let ring_max = BlockPos::new(max.0.x + 1, max.0.y + 1, max.0.z + 1);
            for pos in BlockPos::iterate(ring_min, ring_max) {
                let inside = pos.0.x >= min.0.x
                    && pos.0.x <= max.0.x
                    && pos.0.y >= min.0.y
                    && pos.0.y <= max.0.y
                    && pos.0.z >= min.0.z
                    && pos.0.z <= max.0.z;
                if inside || self.get_block(&pos) != &Block::MOVING_PISTON {
                    continue;
                }
                if let Some(entity_block) = self.get_block_entity(&pos)
                    && let Some(piston) = entity_block
                        .as_any()
                        .downcast_ref::<crate::block::entities::piston::PistonBlockEntity>(
                    )
                {
                    let mut collided = false;
                    for shape in piston.collision_boxes() {
                        if shape.intersects(&bounding_box) {
                            collided = true;
                            collisions.push(shape);
                        }
                    }
                    if collided {
                        positions.push((collisions.len(), pos));
                    }
                }
            }
        }

        (collisions, positions)
    }

    /// Vanilla `findFreePosition`: the point in `allowed_centers` closest to `preferred_center`
    /// where a box of `size` touches no block inside the world border.
    pub fn find_free_position(
        &self,
        source: &dyn EntityBase,
        allowed_centers: &BoundingBox,
        preferred_center: Vector3<f64>,
        size: Vector3<f64>,
    ) -> Option<Vector3<f64>> {
        let (collisions, _) =
            self.get_block_collisions(allowed_centers.expand(size.x, size.y, size.z), source);
        let mut free_spots = vec![*allowed_centers];
        {
            let border = self
                .worldborder
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            for shape in collisions {
                if !border.contains(shape.min.x, shape.min.z)
                    || !border.contains(shape.max.x - 1.0E-5, shape.max.z - 1.0E-5)
                {
                    continue;
                }
                let blocked = shape.expand(size.x / 2.0, size.y / 2.0, size.z / 2.0);
                free_spots = free_spots
                    .iter()
                    .flat_map(|spot| spot.subtract(&blocked))
                    .collect();
            }
        }
        free_spots
            .iter()
            .map(|spot| spot.closest_point_to(preferred_center))
            .min_by(|a, b| {
                (*a - preferred_center)
                    .length_squared()
                    .total_cmp(&(*b - preferred_center).length_squared())
            })
    }

    pub fn is_space_empty(&self, bounding_box: BoundingBox) -> bool {
        // vanilla `BlockCollisions` also visits the ring of blocks around the box, so a tall shape (fence,
        // wall, gate: 1.5 high) in the block below the box still collides
        let min = bounding_box.min_block_pos();
        let max = bounding_box.max_block_pos();
        let min = BlockPos::new(min.0.x - 1, min.0.y - 1, min.0.z - 1);
        let max = BlockPos::new(max.0.x + 1, max.0.y + 1, max.0.z + 1);

        for pos in BlockPos::iterate(min, max) {
            let state = self.get_block_state(&pos);
            if state.is_air() {
                continue;
            }
            // vanilla `BlockCollisions` does not look at a legacy "solid" flag: any block with a collision shape counts
            // (`snow[layers=8]` is not `is_solid` but its 14/16 high shape still blocks)
            if state
                .get_block_collision_shapes_at(&pos)
                .any(|shape| shape.at_pos(pos).intersects(&bounding_box))
            {
                return false;
            }
        }
        true
    }

    /// No other entity that blocks building overlaps `entity`, ignoring its own vehicle group.
    pub fn is_unobstructed(&self, entity: &Entity) -> bool {
        let bounds = entity.bounding_box.load();
        let root_vehicle = entity.root_vehicle_id();
        let unobstructed = |other: &dyn EntityBase| {
            let other = other.get_entity();
            !other.is_alive() || !other.blocks_building || other.root_vehicle_id() == root_vehicle
        };
        self.get_entities_at_box(&bounds)
            .iter()
            .all(|other| unobstructed(other.as_ref()))
            && self
                .get_players_at_box(&bounds)
                .iter()
                .all(|player| player.is_spectator() || unobstructed(player.as_ref()))
    }

    /// A living, non-spectator player is within `range` of `pos`; a negative range matches any.
    pub fn has_nearby_alive_player(&self, pos: Vector3<f64>, range: f64) -> bool {
        self.players.load().iter().any(|player| {
            !player.is_spectator()
                && player.get_entity().is_alive()
                && (range < 0.0
                    || player.get_entity().pos.load().squared_distance_to_vec(&pos) < range * range)
        })
    }

    pub fn no_collision(&self, source: &dyn EntityBase, bounding_box: BoundingBox) -> bool {
        self.is_space_empty(bounding_box)
            && self.no_entity_collision(source, bounding_box)
            && self.no_border_collision(source, bounding_box)
    }

    pub fn no_entity_collision(&self, source: &dyn EntityBase, bounding_box: BoundingBox) -> bool {
        let average_size = ((bounding_box.max.x - bounding_box.min.x)
            + (bounding_box.max.y - bounding_box.min.y)
            + (bounding_box.max.z - bounding_box.min.z))
            / 3.0;
        if average_size < 1.0E-7 {
            return true;
        }

        let area = bounding_box.expand_all(1.0E-7);
        !self.get_all_at_box(&area).iter().any(|entity| {
            let other = entity.get_entity();
            !entity.is_spectator()
                && (other.entity_type == &EntityType::SHULKER
                    || other.entity_type == &EntityType::HAPPY_GHAST
                    || other.entity_type.has_tag(&tag::EntityType::C_BOATS))
                && !source.get_entity().is_passenger_of_same_vehicle(other)
        })
    }

    /// Vanilla `Entity.collectColliders`: the world border shape takes part in an entity's movement collision while
    /// the entity is inside the border and close to it.
    pub fn border_collisions(
        &self,
        source: &dyn EntityBase,
        bounding_box: &BoundingBox,
    ) -> Option<[BoundingBox; 4]> {
        let border = self
            .worldborder
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        border
            .is_inside_close_to_border(source.get_entity(), bounding_box)
            .then(|| border.collision_boxes())
    }

    pub fn no_border_collision(&self, source: &dyn EntityBase, bounding_box: BoundingBox) -> bool {
        let border = self
            .worldborder
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        !border.is_inside_close_to_border(source.get_entity(), &bounding_box)
            || border.collision_shape_contains(&bounding_box)
    }

    /// Vanilla's `BlockView.getDismountHeight()`.
    /// Returns the Y surface height for dismounting at the given block position,
    /// or `f64::NEG_INFINITY` if no valid surface exists.
    pub fn get_dismount_height(&self, pos: &BlockPos) -> f64 {
        let state = self.get_block_state(pos);
        let max_y = state
            .get_block_collision_shapes_at(pos)
            .map(|s| s.max.y)
            .fold(f64::NEG_INFINITY, f64::max);
        if max_y != f64::NEG_INFINITY {
            return max_y;
        }
        // No collision at pos — check block below
        let below = BlockPos(Vector3::new(pos.0.x, pos.0.y - 1, pos.0.z));
        let below_state = self.get_block_state(&below);
        let below_max_y = below_state
            .get_block_collision_shapes_at(&below)
            .map(|s| s.max.y)
            .fold(f64::NEG_INFINITY, f64::max);
        if below_max_y >= 1.0 {
            below_max_y - 1.0
        } else {
            f64::NEG_INFINITY
        }
    }

    pub fn tick_spawning_chunk(
        self: &Arc<Self>,
        chunk_pos: Vector2<i32>,
        chunk: &Arc<ChunkData>,
        spawn_list: &Vec<&'static MobCategory>,
        spawn_state: &Arc<SpawnState>,
        thundering: bool,
    ) {
        if thundering && rng().random_range(0..100_000) == 0 {
            self.tick_thunder(chunk_pos);
        }

        if spawn_list.is_empty() {
            return;
        }
        // vanilla `canSpawnEntitiesInChunk`: the chunk has to be inside the world border
        {
            let border = self
                .worldborder
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let (x, z) = (chunk_pos.x * 16, chunk_pos.y * 16);
            if !border.contains(f64::from(x), f64::from(z))
                || !border.contains(f64::from(x + 15), f64::from(z + 15))
            {
                return;
            }
        }
        let is_thundering = self.is_thundering();
        spawn_for_chunk(
            self,
            chunk_pos,
            chunk,
            spawn_state,
            spawn_list,
            is_thundering,
        );
    }

    fn tick_thunder(self: &Arc<Self>, chunk_pos: Vector2<i32>) {
        let rand_value = rng().random::<i32>() >> 2;
        let random_pos = BlockPos(Vector3::new(
            (chunk_pos.x << 4) + (rand_value & 15),
            (rand_value >> 16) & 15,
            (chunk_pos.y << 4) + ((rand_value >> 8) & 15),
        ));
        let pos = self.find_lightning_target_around(random_pos);
        if !self.is_raining_at(&pos) {
            return;
        }
        let difficulty = crate::entity::mob::equipment::RegionalDifficulty::at(self, pos.to_f64());
        let is_trap = self.level_info.load().game_rules.spawn_mobs
            && rng().random::<f64>() < f64::from(difficulty.effective_difficulty) * 0.01
            && !pepo_data::tag::Taggable::has_tag(
                self.get_block(&pos.down()),
                &pepo_data::tag::Block::MINECRAFT_LIGHTNING_RODS,
            );
        if is_trap {
            let horse = crate::entity::r#type::from_type(
                &EntityType::SKELETON_HORSE,
                Vector3::new(f64::from(pos.0.x), f64::from(pos.0.y), f64::from(pos.0.z)),
                self,
                uuid::Uuid::new_v4(),
            );
            if let Some(skeleton_horse) =
                horse
                    .cast_any()
                    .downcast_ref::<crate::entity::passive::skeleton_horse::SkeletonHorseEntity>()
            {
                skeleton_horse.set_trap(true);
                crate::entity::ageable::AgeableMob::set_age(skeleton_horse, 0);
            }
            self.spawn_entity(horse);
        }
        let bolt = crate::entity::r#type::from_type(
            &EntityType::LIGHTNING_BOLT,
            // vanilla `Vec3.atBottomCenterOf(pos)` (`to_f64` already adds the half block: with another 0.5 the bolt struck
            // the cell diagonally next to its target and never hit a lightning rod)
            pos.to_f64(),
            self,
            uuid::Uuid::new_v4(),
        );
        if let Some(lightning) = bolt
            .cast_any()
            .downcast_ref::<crate::entity::lightning::LightningBoltEntity>()
        {
            lightning.set_visual_only(is_trap);
        }
        self.spawn_entity(bolt);
    }

    fn find_lightning_target_around(&self, pos: BlockPos) -> BlockPos {
        let mut center = BlockPos(Vector3::new(
            pos.0.x,
            self.get_heightmap_height(MotionBlocking, pos.0.x, pos.0.z) + 1,
            pos.0.z,
        ));
        if let Some(rod) = self.find_lightning_rod(center) {
            return rod;
        }
        let max_y = self.dimension.min_y + self.dimension.height - 1;
        let search = BoundingBox::new(
            Vector3::new(
                f64::from(center.0.x),
                f64::from(center.0.y),
                f64::from(center.0.z),
            ),
            Vector3::new(
                f64::from(center.0.x + 1),
                f64::from(max_y + 2),
                f64::from(center.0.z + 1),
            ),
        )
        .expand(3.0, 3.0, 3.0);
        let mut targets: Vec<BlockPos> = self
            .get_entities_at_box(&search)
            .iter()
            .filter_map(|entity| entity.get_living_entity().map(|_| entity.get_entity()))
            .chain(
                self.get_players_at_box(&search)
                    .iter()
                    .map(|player| &player.living_entity.entity),
            )
            .filter(|entity| entity.is_alive() && self.can_see_sky(&entity.block_pos.load()))
            .map(|entity| entity.block_pos.load())
            .collect();
        if !targets.is_empty() {
            return targets.swap_remove(rng().random_range(0..targets.len()));
        }
        if center.0.y == self.dimension.min_y - 1 {
            center = center.up_height(2);
        }
        center
    }

    pub fn sections_to_village(&self, section: SectionPos) -> i32 {
        self.portal_poi
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .sections_to_village(section)
    }

    pub fn is_close_to_village(&self, pos: &BlockPos, section_distance: i32) -> bool {
        section_distance <= PoiStorage::MAX_VILLAGE_DISTANCE
            && self.sections_to_village(SectionPos::of(pos)) <= section_distance
    }

    pub fn is_village(&self, pos: &BlockPos) -> bool {
        self.is_close_to_village(pos, 1)
    }

    fn find_lightning_rod(&self, center: BlockPos) -> Option<BlockPos> {
        let (rod, _) = self
            .portal_poi
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .find_closest_where(center, LIGHTNING_ROD_SEARCH_RADIUS, |poi_type, rod_pos| {
                PoiType::from_name(poi_type) == Some(PoiType::LightningRod)
                    && rod_pos.squared_distance(&center)
                        <= LIGHTNING_ROD_SEARCH_RADIUS * LIGHTNING_ROD_SEARCH_RADIUS
                    && rod_pos.0.y
                        == self.get_heightmap_height(WorldSurface, rod_pos.0.x, rod_pos.0.z)
            })?;
        Some(rod.up())
    }

    pub fn get_world_age(&self) -> i64 {
        self.level_time
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .world_age
    }

    /// Vanilla `MinecraftServer.forceGameTimeSynchronization`.
    ///
    /// Broadcasts current overworld `getGameTime()` with an empty clock map.
    /// Must run before [`crate::world::time::LevelTime::tick`]: the client
    /// already advanced to this number in `ClientLevel.tickTime()`. Sending the
    /// post-increment value, or a clock snapshot, makes `getGameTime()` hold
    /// for two client ticks, so `Entity.limitPistonMovement` does not reset
    /// `pistonDeltas` and clips the second honey/piston step at ±0.51.
    pub fn force_game_time_synchronization(&self, server: &Server) {
        let level_time = self
            .level_time
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        level_time.send_game_time_sync(server);
    }

    pub fn get_time_of_day(&self) -> i64 {
        self.level_time
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .time_of_day
    }

    pub fn set_time_of_day(&self, time: i64) {
        let level_time = {
            let mut guard = self
                .level_time
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            guard.set_time(time);
            guard.clone()
        };
        level_time.send_time(self);
    }

    /// Runs `f` on the server's weather flags and timers (vanilla `MinecraftServer.getWeatherData`, shared by every dimension; the
    /// overworld holds them, so `/weather` run in the Nether or the End changes the overworld's weather like vanilla).
    pub fn with_weather_data<R>(&self, f: impl FnOnce(&mut weather::WeatherData) -> R) -> R {
        let holder = self.server.upgrade().and_then(|server| {
            server
                .worlds
                .load()
                .iter()
                .find(|world| world.dimension.minecraft_name == Dimension::OVERWORLD.minecraft_name)
                .cloned()
        });
        let world = holder.as_deref().unwrap_or(self);
        let mut data = world
            .weather_data
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        f(&mut data)
    }

    pub fn is_raining(&self) -> bool {
        self.weather
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_raining_level()
    }

    pub fn is_raining_at(&self, pos: &BlockPos) -> bool {
        if !self.is_raining() {
            return false;
        }
        if self.get_heightmap_height(MotionBlocking, pos.0.x, pos.0.z) + 1 > pos.0.y {
            return false;
        }
        self.can_see_sky(pos)
            && self
                .get_biome(pos)
                .weather
                .is_rain_at(pos.0.x, pos.0.y, pos.0.z, self.sea_level)
    }

    pub fn set_raining(&self, raining: bool) {
        if let Some(server) = self.server.upgrade() {
            let world_arc = server.get_world_from_dimension(&self.dimension);
            let mut event =
                crate::plugin::api::events::world::weather_change::WeatherChangeEvent::new(
                    world_arc, raining,
                );
            server.plugin_manager.fire_blocking(&server, &mut event);
            if event.cancelled {
                return;
            }
        }
        self.with_weather_data(|data| {
            if data.raining != raining {
                let thundering = data.thundering;
                data.set_weather_parameters(0, 0, raining, thundering);
            }
        });
    }

    /// Vanilla `Level.isThundering()` (smoothed levels). The raw `weather thunder` flag is `Weather::thundering`.
    pub fn is_thundering(&self) -> bool {
        self.weather
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_thundering_level()
    }

    pub fn set_thundering(&self, thundering: bool) {
        if let Some(server) = self.server.upgrade() {
            let world_arc = server.get_world_from_dimension(&self.dimension);
            let mut event =
                crate::plugin::api::events::world::weather_change::ThunderChangeEvent::new(
                    world_arc, thundering,
                );
            server.plugin_manager.fire_blocking(&server, &mut event);
            if event.cancelled {
                return;
            }
        }
        self.with_weather_data(|data| {
            if data.thundering != thundering {
                let raining = data.raining;
                data.set_weather_parameters(0, 0, raining, thundering);
            }
        });
    }

    /// Gets the y position of the first non air block from the top down
    pub fn get_top_block(&self, position: Vector2<i32>) -> i32 {
        let chunk_pos = Vector2::new(position.x >> 4, position.y >> 4);
        let relative_x = (position.x & 15) as usize;
        let relative_z = (position.y & 15) as usize;

        self.level
            .read_chunk_sync(&chunk_pos, |chunk| {
                let height = chunk
                    .heightmap
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .get(
                        ChunkHeightmapType::WorldSurface,
                        position.x,
                        position.y,
                        self.dimension.min_y,
                    );

                if height >= self.dimension.min_y {
                    return height;
                }

                for y in (self.dimension.min_y..self.dimension.min_y + self.dimension.height).rev()
                {
                    if let Some(block_id) = chunk
                        .section
                        .get_block_absolute_y(relative_x, y, relative_z)
                        && !is_air(block_id)
                    {
                        return y;
                    }
                }
                self.dimension.min_y
            })
            .unwrap_or(self.dimension.min_y)
    }

    pub fn get_heightmap_height(&self, height_map: ChunkHeightmapType, x: i32, z: i32) -> i32 {
        let chunk_pos = Vector2::new(x >> 4, z >> 4);
        self.level
            .read_chunk_sync(&chunk_pos, |chunk| {
                chunk
                    .heightmap
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .get(height_map, x, z, self.min_y)
            })
            .unwrap_or(self.min_y)
    }

    #[allow(clippy::too_many_lines)]
    pub async fn spawn_bedrock_player(
        &self,
        base_config: &BasicConfiguration,
        player: Arc<Player>,
        server: &Arc<Server>,
    ) {
        static CREATIVE_CONTENT: std::sync::OnceLock<(
            Vec<CreativeGroupInfoPayload>,
            Vec<CreativeItemEntryPayload>,
        )> = std::sync::OnceLock::new();
        static DATA_DRIVEN_BLOCKS: std::sync::OnceLock<Vec<BlockProperty>> =
            std::sync::OnceLock::new();

        let level_info = server.level_info.load();
        let (rain_level, lightning_level) = {
            let weather = self
                .weather
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            (weather.rain_level, weather.thunder_level)
        };
        let runtime_id = player.entity_id() as u64;
        let (position, yaw, pitch) = if player.has_played_before.load(Ordering::Relaxed) {
            let position = player.position();
            let yaw = player.get_entity().yaw.load(); //info.spawn_angle;
            let pitch = player.get_entity().pitch.load();

            (position, yaw, pitch)
        } else {
            let spawn_position = Vector2::new(level_info.spawn_x, level_info.spawn_z);
            let chunk_pos = Vector2::new(level_info.spawn_x >> 4, level_info.spawn_z >> 4);
            self.level.get_or_fetch_chunk(chunk_pos, |_| ()).await;
            let top = self.get_top_block(spawn_position);
            let pos_y = if top > self.dimension.min_y {
                top + 1
            } else {
                level_info.spawn_y
            };

            let position = Vector3::new(
                f64::from(level_info.spawn_x) + 0.5,
                f64::from(pos_y),
                f64::from(level_info.spawn_z) + 0.5,
            );
            (position, level_info.spawn_yaw, level_info.spawn_pitch)
        };

        // Keep the server-side transform aligned with the StartGame position. In
        // particular, this ensures an early disconnect persists the real spawn.
        player.living_entity.entity.set_pos(position);
        player.living_entity.entity.set_rotation(yaw, pitch);
        player.living_entity.entity.last_pos.store(position);

        // Todo make the data less spread
        let level_settings = LevelSettings {
            seed: self.level.seed.0,
            spawn_biome_type: 0,
            custom_biome_name: String::new(),
            dimension: VarInt(0),
            generator_type: VarInt(1),
            world_gamemode: server
                .defaultgamemode
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .gamemode
                .into(),
            hardcore: base_config.hardcore,
            difficulty: VarInt(level_info.difficulty as i32),
            spawn_position: BlockPos::new(
                level_info.spawn_x,
                level_info.spawn_y,
                level_info.spawn_z,
            ),
            has_achievements_disabled: false,
            editor_world_type: VarInt(0),
            is_created_in_editor: false,
            is_exported_from_editor: false,
            editor_level_migration_version: 0,
            day_cycle_stop_time: VarInt(-1),
            education_edition_offer: VarUInt(0),
            has_education_features_enabled: false,
            education_product_id: String::new(),
            rain_level,
            lightning_level,
            has_confirmed_platform_locked_content: false,
            was_multiplayer_intended: true,
            was_lan_broadcasting_intended: true,
            xbox_live_broadcast_setting: GamePublishSetting::Public,
            platform_broadcast_setting: GamePublishSetting::Public,
            commands_enabled: level_info.allow_commands,
            is_texture_packs_required: false,
            rule_data: Vec::new(),
            experiments: Experiments {
                toggles: Vec::new(),
                experiments_ever_toggled: false,
            },
            bonus_chest: false,
            has_start_with_map_enabled: false,
            // TODO Bedrock permission level are different
            permission_level: 2,
            server_simulation_distance: server
                .advanced_config
                .networking
                .bedrock
                .simulation_distance
                .get()
                .into(),
            has_locked_behavior_pack: false,
            has_locked_resource_pack: false,
            is_from_locked_world_template: false,
            is_using_msa_gamertags_only: false,
            is_from_world_template: false,
            is_world_template_option_locked: false,
            is_only_spawning_v1_villagers: false,
            is_disabling_personas: false,
            is_disabling_custom_skins: false,
            emote_chat_muted: false,
            game_version: CURRENT_BEDROCK_MC_VERSION.into(),
            limited_world_width: 0,
            limited_world_height: 0,
            new_nether: true,
            edu_shared_uri_button_name: String::new(),
            edu_shared_uri_link_uri: String::new(),
            override_force_experimental_gameplay_has_value: false,
            chat_restriction_level: 0,
            disable_player_interactions: false,
            server_editor_connection_policy: VarInt(0),
            allow_anonymous_block_drops_in_editor_worlds: false,
        };
        drop(level_info);

        let Some(client) = player.client.bedrock() else {
            return;
        };

        let start_game = CStartGame {
            entity_id: VarLong(runtime_id as _),
            runtime_entity_id: VarULong(runtime_id),
            player_gamemode: player.gamemode.load().into(),
            // Bedrock represents the local player at eye height; Pepo stores feet position.
            position: Vector3::new(
                position.x as f32,
                position.y as f32 + player.get_entity().entity_type.eye_height,
                position.z as f32,
            ),
            pitch,
            yaw,
            level_settings,
            level_id: String::new(),
            level_name: "Pepo world".to_string(),
            premium_world_template_id: String::new(),
            is_trial: false,
            // Vanilla rewind window so a tick-tagged `SetActorMotion` can replay a jump
            rewind_history_size: VarInt(40),
            server_authoritative_block_breaking: true,
            current_level_time: self.get_world_age() as _,
            enchantment_seed: VarInt(0),
            block_properties: DATA_DRIVEN_BLOCKS
                .get_or_init(|| {
                    let data = include_bytes!("../../../../assets/bedrock/data_driven_blocks.nbt");
                    let mut blocks: Vec<_> = read_gzip_compound_tag(std::io::Cursor::new(data))
                        .into_iter()
                        .flatten()
                        .filter_map(|(name, tag)| match tag {
                            NbtTag::Compound(properties) => {
                                Some(BlockProperty::new(name, properties))
                            }
                            _ => None,
                        })
                        .collect();
                    blocks.sort_unstable_by(|a, b| a.name.cmp(&b.name));
                    blocks
                })
                .clone(),
            // TODO Make this unique
            multiplayer_correlation_id: Uuid::default().to_string(),
            enable_itemstack_net_manager: true,
            server_version: "Pepo Rust Server".to_string(),
            compound_id: 10,
            compound_len: VarUInt(0),
            compound_end: 0,
            block_registry_checksum: 0,
            world_template_id: Uuid::nil(),
            enable_clientside_generation: false,
            blocknetwork_ids_are_hashed: true,
            server_auth_sounds: true,
            server_join_information: None,
            telemetry: ServerTelemetryData {
                server_id: String::new(),
                scenario_id: String::new(),
                world_id: String::new(),
                owner_id: String::new(),
            },
        };
        client.send_packet(&CJigsawStructureData).await;
        client.send_packet(&CVoxelShapes).await;
        if let Ok(data) = client.serialize_packet(&start_game) {
            client.send_game_packet(data).await;
        }

        if let Ok(data) = client.serialize_packet(&CBiomeDefinitionList) {
            client.send_game_packet(data).await;
        }

        let item_registry = CItemRegistry {
            items: BedrockItem::ALL_BEDROCK_ITEMS
                .iter()
                .map(|b| ItemData {
                    item_name: b.registry_key.into(),
                    item_id: b.id,
                    is_component_based: b.component_based,
                    item_version: VarInt::from(match b.version {
                        BedrockItemVersion::Legacy => 0,
                        BedrockItemVersion::DataDriven => 1,
                        BedrockItemVersion::None => 2,
                    }),
                    component_data: b.definition_components.into(),
                })
                .collect::<Vec<_>>(),
        };
        if let Ok(data) = client.serialize_packet(&item_registry) {
            client.send_game_packet(data).await;
        }

        let (groups, entries) = CREATIVE_CONTENT.get_or_init(|| {
            let groups = pepo_data::bedrock_creative::CREATIVE_GROUPS
                .iter()
                .map(|g| {
                    let creative_category = match g.category {
                        1 => CreativeCategory::Construction,
                        2 => CreativeCategory::Nature,
                        3 => CreativeCategory::Equipment,
                        4 => CreativeCategory::Items,
                        5 => CreativeCategory::ItemCommandOnly,
                        _ => CreativeCategory::Undefined,
                    };
                    let icon_item = if g.icon_item_id != 0 {
                        NetworkItemDescriptor {
                            id: VarInt::from(g.icon_item_id),
                            stack_size: 1,
                            aux_value: VarUInt(g.icon_item_aux_value),
                            block_runtime_id: VarInt(0),
                            nbt_data: pepo_nbt::Nbt::default(),
                            place_on_blocks: Vec::new(),
                            destroy_blocks: Vec::new(),
                            shield_blocking_tick: 0,
                        }
                    } else {
                        NetworkItemDescriptor::default()
                    };

                    CreativeGroupInfoPayload {
                        creative_category,
                        name: g.name.to_string(),
                        group_icon_item: icon_item,
                    }
                })
                .collect::<Vec<_>>();

            let entries = pepo_data::bedrock_creative::CREATIVE_ENTRIES
                .iter()
                .enumerate()
                .map(|(i, e)| CreativeItemEntryPayload {
                    id: VarUInt((i + 1) as u32),
                    item: NetworkItemDescriptor {
                        id: VarInt::from(e.item_id),
                        stack_size: 1,
                        aux_value: VarUInt(e.item_aux_value),
                        block_runtime_id: VarInt(0),
                        nbt_data: pepo_nbt::Nbt::default(),
                        place_on_blocks: Vec::new(),
                        destroy_blocks: Vec::new(),
                        shield_blocking_tick: 0,
                    },
                    group_index: VarUInt(e.group_index),
                })
                .collect::<Vec<_>>();

            (groups, entries)
        });
        let creative_content = CCreativeContent { groups, entries };
        if let Ok(data) = client.serialize_packet(&creative_content) {
            client.send_game_packet(data).await;
        }

        let crafting_data = pepo_protocol::bedrock::client::CCraftingData {
            recipes: crate::net::bedrock::recipe::crafting_data(&server.recipe_manager),
            clean_recipes: true,
        };
        if let Ok(data) = client.serialize_packet(&crafting_data) {
            client.send_game_packet(data).await;
        }

        player.on_screen_handler_opened(&player.player_screen_handler);

        {
            let mut abilities = player
                .abilities
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            abilities.set_for_gamemode(player.gamemode.load());
        };

        let entity = &player.get_entity();
        let metadata = entity.bedrock_metadata();

        let actor_data = CSetActorData {
            target_runtime_id: VarULong(runtime_id),
            actor_data: metadata,
            synced_properties: PropertySyncData {
                int_entries_list: HashMap::new(),
                float_entries_list: HashMap::new(),
            },
            tick: VarULong(0),
        };
        if let Ok(data) = client.serialize_packet(&actor_data) {
            client.send_game_packet(data).await;
        }
        player.send_abilities_update();

        {
            let command_dispatcher = server.command_dispatcher.load();
            client_suggestions::send_bedrock_commands_packet(&player, server, &command_dispatcher);
        };

        client
            .enqueue_client_packet(&CUpdateAttributes {
                target_runtime_id: VarULong(runtime_id),
                attribute_list: vec![
                    AttributeData {
                        min_value: 0.0,
                        max_value: 3.402_823_5E38,
                        current_value: 0.1,
                        default_min_value: 0.0,
                        default_max_value: 3.402_823_5E38,
                        default_value: 0.1,
                        name: "minecraft:movement".to_string(),
                        modifiers: Vec::new(),
                    },
                    AttributeData {
                        min_value: 0.0,
                        max_value: 3.402_823_5E38,
                        current_value: 0.02,
                        default_min_value: 0.0,
                        default_max_value: 3.402_823_5E38,
                        default_value: 0.02,
                        name: "minecraft:underwater_movement".to_string(),
                        modifiers: Vec::new(),
                    },
                    AttributeData {
                        min_value: 0.0,
                        max_value: 1.0,
                        current_value: 0.08,
                        default_min_value: 0.0,
                        default_max_value: 1.0,
                        default_value: 0.08,
                        name: "minecraft:gravity".to_string(),
                        modifiers: Vec::new(),
                    },
                    AttributeData {
                        min_value: 0.0,
                        max_value: 400.0,
                        current_value: 400.0,
                        default_min_value: 0.0,
                        default_max_value: 400.0,
                        default_value: 400.0,
                        name: "minecraft:air".to_string(),
                        modifiers: Vec::new(),
                    },
                    AttributeData {
                        min_value: 0.0,
                        max_value: 20.0,
                        current_value: player.living_entity.health.load(),
                        default_min_value: 0.0,
                        default_max_value: 20.0,
                        default_value: 20.0,
                        name: "minecraft:health".to_string(),
                        modifiers: Vec::new(),
                    },
                    AttributeData {
                        min_value: 0.0,
                        max_value: 20.0,
                        current_value: player.hunger_manager.level.load().into(),
                        default_min_value: 0.0,
                        default_max_value: 20.0,
                        default_value: 20.0,
                        name: "minecraft:player.hunger".to_string(),
                        modifiers: Vec::new(),
                    },
                ],
                tick: VarULong(0),
            })
            .await;

        // --- MULTIPLAYER BROADCASTING ---

        let gameprofile = &player.gameprofile;

        // 1. Broadcast the new Bedrock player to everyone else (Java + Bedrock)
        let bedrock_player_list = CPlayerList {
            action: CPlayerList::ACTION_ADD,
            entries: vec![PlayerListEntry {
                uuid: gameprofile.id,
                entity_unique_id: VarLong(runtime_id as i64),
                username: gameprofile.name.clone(),
                xuid: String::new(),
                platform_chat_id: String::new(),
                build_platform: BuildPlatform::Unknown,
                skin: (**player.bedrock_skin.load()).clone(),
                is_teacher: false,
                is_host: false,
                is_sub_client: false,
                player_color: [0, 0, 0, 0],
            }],
        };

        let gamemode = player.gamemode.load();
        self.broadcast_packet_except_editioned(
            &[gameprofile.id],
            &CPlayerInfoUpdate::new(
                (PlayerInfoFlags::ADD_PLAYER
                    | PlayerInfoFlags::UPDATE_GAME_MODE
                    | PlayerInfoFlags::UPDATE_LISTED
                    | PlayerInfoFlags::UPDATE_LATENCY
                    | PlayerInfoFlags::UPDATE_LIST_PRIORITY
                    | PlayerInfoFlags::UPDATE_HAT)
                    .bits(),
                &[pepo_protocol::java::client::play::Player {
                    uuid: gameprofile.id,
                    actions: &[
                        PlayerAction::AddPlayer {
                            name: &gameprofile.name,
                            properties: &gameprofile.properties.load(),
                        },
                        PlayerAction::UpdateGameMode(VarInt(gamemode as i32)),
                        PlayerAction::UpdateListed(true),
                        PlayerAction::UpdateLatency(VarInt(0)),
                        PlayerAction::UpdateListOrder(VarInt(0)),
                        PlayerAction::UpdateHat(true),
                    ],
                }],
            ),
            &bedrock_player_list,
        );

        // Vanilla `level.addNewPlayer`: in-range viewers get the spawn from the tracker.
        self.entity_tracker
            .add_entity(&(player.clone() as Arc<dyn EntityBase>), self);
        player.spawn_stored_ender_pearls(server);

        self.send_player_equipment(&player);
        player
            .living_entity
            .send_current_equipment_attribute_modifiers();

        // Broadcast metadata to Java players so they can correctly interact with the new player
        let skin_parts = player.config.load().skin_parts;

        self.broadcast_skin_parts(
            &[gameprofile.id],
            runtime_id as i32,
            skin_parts,
            &actor_data,
        );

        // 2. Spawn existing players for our new Bedrock client
        let players = self.players.load();

        for existing_player in players
            .iter()
            .filter(|p| p.gameprofile.id != gameprofile.id)
        {
            client
                .send_packet(&existing_player.bedrock_player_list())
                .await;
        }
        // Actors come from the tracker, in range only.
        self.pair_new_player_with_tracked_entities(&player);

        player.has_played_before.store(true, Ordering::Relaxed);

        // 3. Trigger Join Event and Broadcast Join Message
        let msg_comp = TextComponent::translate_cross(
            translation::java::MULTIPLAYER_PLAYER_JOINED,
            translation::bedrock::MULTIPLAYER_PLAYER_JOINED,
            [EntityBase::get_display_name(player.as_ref())],
        )
        .color_named(NamedColor::Yellow);

        let mut event = PlayerJoinEvent::new(player.clone(), msg_comp);
        server.plugin_manager.fire(server, &mut event).await;

        if !event.cancelled {
            self.broadcast_system_message_all_worlds(&event.join_message);
            info!("{}", event.join_message.to_pretty_console());
        }
        server.notify_update_if_op(&player);
    }

    /// The players the tick works on: all but those whose join sequence is still running.
    pub(crate) fn ticking_players(&self) -> Vec<Arc<Player>> {
        self.players
            .load()
            .iter()
            .filter(|player| !player.joining.load(Ordering::Relaxed))
            .cloned()
            .collect()
    }

    #[expect(clippy::too_many_lines)]
    pub async fn spawn_java_player(
        &self,
        base_config: &BasicConfiguration,
        player: &Arc<Player>,
        server: &Arc<Server>,
    ) {
        struct Joined<'a>(&'a Player);
        impl Drop for Joined<'_> {
            fn drop(&mut self) {
                self.0.joining.store(false, Ordering::Relaxed);
            }
        }
        let _joined = Joined(player);
        // vanilla `MinecraftServer.levelKeys()`: every loaded level, data-pack dimensions included
        let dimensions: Vec<ResourceLocation> = server
            .worlds
            .load()
            .iter()
            .map(|w| ResourceLocation::from(w.dimension.minecraft_name))
            .collect();

        // This code follows the vanilla packet order
        let entity_id = player.entity_id();
        let gamemode = player.gamemode.load();
        debug!(
            "spawning player {}, entity id {}",
            player.gameprofile.name, entity_id
        );

        let Some(client) = player.client.java() else {
            return;
        };
        let last_death_location = player
            .last_death_location
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        // Send the login packet for our new player
        let (reduced_debug_info, immediate_respawn, limited_crafting) = {
            let info = self.level_info.load();
            (
                info.game_rules.reduced_debug_info,
                info.game_rules.immediate_respawn,
                info.game_rules.limited_crafting,
            )
        };
        client
            .send_packet(&CLogin::new(
                entity_id,
                base_config.hardcore,
                &dimensions,
                server
                    .advanced_config
                    .networking
                    .java
                    .max_players
                    .try_into()
                    .unwrap_or(u16::MAX.into()),
                server
                    .advanced_config
                    .networking
                    .java
                    .view_distance
                    .get()
                    .into(), //  TODO: view distance
                server
                    .advanced_config
                    .networking
                    .java
                    .simulation_distance
                    .get()
                    .into(), // TODO: sim view dinstance
                reduced_debug_info,
                !immediate_respawn,
                limited_crafting,
                PlayerSpawnData::new(
                    self.network_dimension(),
                    biome::hash_seed(self.level.seed.0), // seed
                    gamemode as u8,
                    player
                        .previous_gamemode
                        .load()
                        .map_or(-1, |gamemode| gamemode as i8),
                    self.is_debug(),
                    self.is_flat(),
                    last_death_location,
                    VarInt(player.get_entity().portal_cooldown.load(Ordering::Relaxed) as i32),
                    self.sea_level.into(),
                ),
                server.advanced_config.networking.java.online_mode,
                // `enforcesSecureChat`: vanilla sends `enforce-secure-profile && online-mode`. With signed chat on
                // (`allow_chat_reports`, which needs online mode) that value is sent. With it off it stays true:
                // it prevents the "chat messages can't be verified" popup when joining an unsigned server (D35).
                !base_config.allow_chat_reports
                    || (base_config.enforce_secure_profile
                        && server.advanced_config.networking.java.online_mode),
            ))
            .await;

        // tab list before `level.addNewPlayer`.
        // Java drops a player spawn whose info entry is missing and never retries,
        // so this must precede entity tracking and the first chunks.
        let gameprofile = &player.gameprofile;
        let bedrock_player_list = CPlayerList {
            action: CPlayerList::ACTION_ADD,
            entries: vec![PlayerListEntry {
                uuid: gameprofile.id,
                entity_unique_id: VarLong(entity_id as i64),
                username: gameprofile.name.clone(),
                xuid: String::new(),
                platform_chat_id: String::new(),
                build_platform: BuildPlatform::Unknown,
                skin: (**player.bedrock_skin.load()).clone(),
                is_teacher: false,
                is_host: false,
                is_sub_client: false,
                player_color: [0, 0, 0, 0],
            }],
        };

        let own_tab_list_name = player.get_tab_list_name();
        let player_actions = [
            PlayerAction::AddPlayer {
                name: &gameprofile.name,
                properties: &gameprofile.properties.load(),
            },
            PlayerAction::InitializeChat(None),
            PlayerAction::UpdateGameMode(VarInt(gamemode as i32)),
            PlayerAction::UpdateListed(true),
            PlayerAction::UpdateLatency(VarInt(0)),
            PlayerAction::UpdateDisplayName(own_tab_list_name.as_ref()),
            PlayerAction::UpdateListOrder(VarInt(0)),
            PlayerAction::UpdateHat(true),
        ];
        let java_player = [pepo_protocol::java::client::play::Player {
            uuid: gameprofile.id,
            actions: &player_actions,
        }];
        let player_info_update = CPlayerInfoUpdate::new(Self::TAB_LIST_ADD_FLAGS, &java_player);

        self.broadcast_editioned(&player_info_update, &bedrock_player_list);

        // Here, we send all the infos of players who already joined.
        {
            let players = self.players.load();
            let mut data_to_process = Vec::new();
            for p in players
                .iter()
                .filter(|p| p.gameprofile.id != player.gameprofile.id)
            {
                let props_guard = p.gameprofile.properties.load();
                data_to_process.push((props_guard, p));
            }

            let tab_list_names: Vec<Option<TextComponent>> = data_to_process
                .iter()
                .map(|(_, p)| p.get_tab_list_name())
                .collect();
            let mut current_player_data = Vec::new();
            for ((properties, player), tab_list_name) in
                data_to_process.iter().zip(tab_list_names.iter())
            {
                let chat_session = player
                    .chat_session
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);

                let mut player_actions = vec![PlayerAction::AddPlayer {
                    name: &player.gameprofile.name,
                    properties,
                }];

                // Vanilla always sends every action; an absent chat session is one `false` byte.
                let initialized = base_config.allow_chat_reports
                    && chat_session.session_id != uuid::Uuid::nil()
                    && !chat_session.public_key.is_empty()
                    && !chat_session.signature.is_empty();
                player_actions.push(PlayerAction::InitializeChat(initialized.then(|| {
                    InitChat {
                        session_id: chat_session.session_id,
                        expires_at: chat_session.expires_at,
                        public_key: chat_session.public_key.clone(),
                        signature: chat_session.signature.clone(),
                    }
                })));

                player_actions.extend([
                    PlayerAction::UpdateGameMode(VarInt(player.gamemode.load() as i32)),
                    PlayerAction::UpdateListed(player.tab_list_listed.load(Ordering::Relaxed)),
                    PlayerAction::UpdateLatency(VarInt(
                        player.tab_list_latency.load(Ordering::Relaxed),
                    )),
                    PlayerAction::UpdateDisplayName(tab_list_name.as_ref()),
                    PlayerAction::UpdateListOrder(VarInt(
                        player.tab_list_order.load(Ordering::Relaxed),
                    )),
                    PlayerAction::UpdateHat(true),
                ]);
                drop(chat_session);

                current_player_data.push((&player.gameprofile.id, player_actions));
            }

            let action_flags = PlayerInfoFlags::ADD_PLAYER
                | PlayerInfoFlags::INITIALIZE_CHAT
                | PlayerInfoFlags::UPDATE_LISTED
                | PlayerInfoFlags::UPDATE_LATENCY
                | PlayerInfoFlags::UPDATE_DISPLAY_NAME
                | PlayerInfoFlags::UPDATE_LIST_PRIORITY
                | PlayerInfoFlags::UPDATE_GAME_MODE
                | PlayerInfoFlags::UPDATE_HAT;

            let entries = current_player_data
                .iter()
                .map(|(id, actions)| java::client::play::Player {
                    uuid: **id,
                    actions,
                })
                .collect::<Vec<_>>();

            debug!("Sending player info to {}", player.gameprofile.name);
            client
                .enqueue_client_packet(&CPlayerInfoUpdate::new(action_flags.bits(), &entries))
                .await;
        };

        // Send the current ticking state to the new player so they are in sync.
        server.tick_rate_manager.update_joining_player(player).await;

        // Vanilla `PlayerList.placeNewPlayer` order: login, difficulty, abilities, held slot, (recipes),
        // entity event (permission level), commands, recipe book, player position, then chunks.
        player.send_difficulty_update();
        player.send_abilities_update();
        player.enqueue_set_held_item_packet(&CSetSelectedSlot::new(
            player.get_inventory().get_selected_slot() as i8,
        ));
        if client.version.load() >= JavaMinecraftVersion::V_1_21_2 {
            // Vanilla `update_recipes`: the recipe property sets (smithing, furnaces, brewing) and the stonecutter recipes the
            // client menus use. Clients below 26.1 keep the empty packet (their set layout is not verified).
            let version = client.version.load();
            let data = if version >= JavaMinecraftVersion::V_26_1 {
                server.recipe_manager.update_recipes_payload(version)
            } else {
                vec![0, 0]
            };
            client
                .send_packet(&pepo_protocol::java::client::play::CUpdateRecipes::new(
                    &data,
                ))
                .await;
        }
        player.send_permission_lvl_update();
        // Vanilla `placeNewPlayer` sends the player's syncable attributes (in the player attribute map's order).
        if matches!(player.client.as_ref(), crate::net::ClientPlatform::Java(_)) {
            use pepo_data::attributes::Attributes;
            use pepo_protocol::java::client::play::{
                AttributeModifier, CUpdateAttributes, Property,
            };
            let living = &player.living_entity;
            // Vanilla's attribute map creates instances lazily: a returning player (saved attributes, created by the first
            // ticks) lists `armor` and `armor_toughness` in the join packet while a brand new one does not have them yet.
            let armor_used = player.has_played_before.load(Ordering::Relaxed)
                || living.get_attribute_value(&Attributes::ARMOR) != 0.0
                || living.get_attribute_value(&Attributes::ARMOR_TOUGHNESS) != 0.0;
            let props: Vec<Property> = [
                Attributes::ARMOR_TOUGHNESS,
                Attributes::MOVEMENT_SPEED,
                Attributes::ENTITY_INTERACTION_RANGE,
                Attributes::BLOCK_INTERACTION_RANGE,
                Attributes::ARMOR,
            ]
            .iter()
            .filter(|a| !matches!(a.id, 1 | 2) || armor_used)
            .map(|a| {
                let modifiers = living
                    .attributes
                    .read()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .get(&a.id)
                    // armor modifiers follow in the equipment sync below (vanilla sends none in this packet)
                    .filter(|_| !matches!(a.id, 1 | 2))
                    .map(|inst| {
                        inst.modifiers
                            .iter()
                            .map(|m| {
                                AttributeModifier::new(m.id.clone(), m.amount, m.operation as i8)
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                Property::new(
                    pepo_protocol::codec::var_int::VarInt(i32::from(a.id)),
                    living.get_attribute_base(a),
                    modifiers,
                )
            })
            .collect();
            client
                .send_packet(&CUpdateAttributes::new(
                    player.living_entity.entity.entity_id.into(),
                    props,
                ))
                .await;
        }
        {
            let command_dispatcher = server.command_dispatcher.load();

            client_suggestions::send_c_commands_packet(player, server, &command_dispatcher);
        };
        if let crate::net::ClientPlatform::Java(java_client) = player.client.as_ref()
            && server.advanced_config.recipe.send_recipes
            && java_client.version.load() >= JavaMinecraftVersion::V_1_21_2
        {
            // Vanilla `PlayerList.placeNewPlayer` sends the player's saved recipe book settings.
            let [crafting, furnace, blast_furnace, smoker] = player
                .recipe_book
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .settings();
            let settings_packet = CRecipeBookSettings {
                crafting_open: crafting[0],
                crafting_filtering: crafting[1],
                furnace_open: furnace[0],
                furnace_filtering: furnace[1],
                blast_furnace_open: blast_furnace[0],
                blast_furnace_filtering: blast_furnace[1],
                smoker_open: smoker[0],
                smoker_filtering: smoker[1],
            };
            if let Ok(data) = java_client.serialize_packet(&settings_packet) {
                java_client.send_packet_now(data).await;
            }
            // vanilla `ServerRecipeBook.sendInitialRecipeBook`: only the recipes the player knows
            let dynamic_recipes = server.recipe_manager.get_dynamic_recipes();
            let (known, highlight) = player
                .recipe_book
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .join_sets();
            let filter = crate::entity::player::recipe_book::recipe_filter(&known, &highlight);
            let add_packet = CRecipeBookAdd::filtered(true, &dynamic_recipes, &filter);
            if let Ok(data) = java_client.serialize_packet(&add_packet) {
                java_client.send_packet_now(data).await;
            }
        }
        if client.version.load() < JavaMinecraftVersion::V_1_20_2
            && client.version.load() >= JavaMinecraftVersion::V_1_13
        {
            let version = client.version.load();
            let mut tags = Vec::new();
            for &key in pepo_data::tag::RegistryKey::NETWORK_KEYS {
                if pepo_data::tag::get_registry_key_tags(version, key)
                    .is_some_and(|map| !map.is_empty())
                {
                    tags.push(key);
                }
            }
            let packet = pepo_protocol::java::client::play::CUpdateTagsPlay::new(&tags);
            client.send_packet(&packet).await;
        }

        // Sends initial scoreboard state (vanilla `PlayerList.placeNewPlayer`: `updateEntireScoreboard` right after the recipe book,
        // before the teleport).
        player.send_scoreboard();

        let (position, yaw, pitch) = if player.has_played_before.load(Ordering::Relaxed) {
            let position = player.position();
            let yaw = player.get_entity().yaw.load(); //info.spawn_angle;
            let pitch = player.get_entity().pitch.load();

            (position, yaw, pitch)
        } else {
            let info = &self.level_info.load();
            let radius = info.game_rules.respawn_radius.clamp(0, 64);
            // vanilla `PlayerSpawnFinder.findSpawn` for every radius (0 has the one candidate column, found like the other
            // candidates: first full-top-face block below the heightmap, then `fixupSpawnHeight`)
            let reach = radius as i32 + 1;
            for cx in (info.spawn_x - reach) >> 4..=(info.spawn_x + reach) >> 4 {
                for cz in (info.spawn_z - reach) >> 4..=(info.spawn_z + reach) >> 4 {
                    self.level
                        .get_or_fetch_chunk(Vector2::new(cx, cz), |_| ())
                        .await;
                }
            }
            let (x, y, z) =
                self.find_level_spawn_in_radius(info.spawn_x, info.spawn_y, info.spawn_z, radius);
            let position = Vector3::new(f64::from(x) + 0.5, f64::from(y), f64::from(z) + 0.5);
            (position, info.spawn_yaw, info.spawn_pitch)
        };

        // Load chunks around the real spawn position before teleporting the client there.
        player.living_entity.entity.set_pos(position);
        player.living_entity.entity.set_rotation(yaw, pitch);
        player.living_entity.entity.last_pos.store(position);

        debug!("Sending player teleport to {}", player.gameprofile.name);
        // The teleport packet goes out before the center chunk and chunk batch, as in vanilla.
        player.request_teleport_ext(position, yaw, pitch, false);

        // Vanilla `placeNewPlayer`: server data, then `sendLevelInfo` (border, time, spawn) right after the teleport.
        if let crate::net::ClientPlatform::Java(java_client) = player.client.as_ref() {
            let (motd, favicon) = {
                let status = server
                    .get_status()
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                (
                    status.status_response.description.clone(),
                    status.status_response.favicon.clone(),
                )
            };
            java_client
                .send_packet(&pepo_protocol::java::client::play::CServerData::new(
                    &motd,
                    favicon.as_deref(),
                ))
                .await;
        }
        self.worldborder
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .init_client(client);
        player.send_time(self);
        let (spawn_block_pos, yaw, pitch) = {
            let level_info_lock = self.level_info.load();
            (
                BlockPos::new(
                    level_info_lock.spawn_x,
                    level_info_lock.spawn_y,
                    level_info_lock.spawn_z,
                ),
                level_info_lock.spawn_yaw,
                level_info_lock.spawn_pitch,
            )
        };

        client
            .send_packet(&CPlayerSpawnPosition::new(
                spawn_block_pos,
                yaw,
                pitch,
                pepo_data::dimension::Dimension::OVERWORLD
                    .minecraft_name
                    .to_owned(),
            ))
            .await;

        // Vanilla `sendLevelInfo`: weather, then LEVEL_CHUNKS_LOAD_START, all before any chunk work.
        // Send initial weather state
        let (is_raining, rain_level, thunder_level) = {
            let weather = self
                .weather
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            (
                weather.is_raining_level(),
                weather.rain_level.clamp(0.0, 1.0),
                weather.thunder_level.clamp(0.0, 1.0),
            )
        };
        if is_raining {
            client
                .send_packet(&CGameEvent::new(GameEvent::BeginRaining, 0.0))
                .await;

            client
                .send_packet(&CGameEvent::new(GameEvent::RainLevelChange, rain_level))
                .await;
            client
                .send_packet(&CGameEvent::new(
                    GameEvent::ThunderLevelChange,
                    thunder_level,
                ))
                .await;
        }

        if client.version.load() >= JavaMinecraftVersion::V_1_20_2 {
            // Start waiting for level chunks. Sets the "Loading Terrain" screen (Added in 1.20.2)
            debug!("Sending waiting chunks to {}", player.gameprofile.name);
            client
                .send_packet(&CGameEvent::new(GameEvent::StartWaitingChunks, 0.0))
                .await;
        }

        chunker::update_position(player);
        // Vanilla `ServerWaypointManager.addPlayer` (attribute init, right after the centre chunk): locator bar entries
        // for the transmitting players that are already here.
        if self.level_info.load().game_rules.locator_bar {
            let players = self.players.load();
            self.waypoints
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .add_receiver(player, &players);
        }
        player.send_post_effects();

        // Vanilla pairs after the teleport; range, watched section and chunk readiness need the spawn position.
        self.pair_new_player_with_tracked_entities(player);

        // Vanilla `level.addNewPlayer`: in-range viewers get the spawn from the tracker.
        self.entity_tracker
            .add_entity(&(player.clone() as Arc<dyn EntityBase>), self);
        player.spawn_stored_ender_pearls(server);

        // Broadcast metadata to Java players so they can correctly interact with the new player
        let skin_parts = player.config.load().skin_parts;

        self.broadcast_skin_parts(
            &[gameprofile.id],
            entity_id,
            skin_parts,
            &CSetActorData {
                target_runtime_id: VarULong(entity_id as u64),
                actor_data: player.get_entity().bedrock_metadata(),
                synced_properties: PropertySyncData {
                    int_entries_list: HashMap::new(),
                    float_entries_list: HashMap::new(),
                },
                tick: VarULong(0),
            },
        );

        // Spawn players for our client.
        let id = player.gameprofile.id;
        for existing_player in self
            .players
            .load()
            .iter()
            .filter(|c| c.gameprofile.id != id)
        {
            // The tab list entries of the players already here went out in one packet above
            // (vanilla `placeNewPlayer`: own entry, then one packet with the others).
            let config = existing_player.config.load();
            let mut buf = Vec::new();
            {
                let meta = Metadata::new(
                    pepo_data::tracked_data::player::PLAYER_MODE_CUSTOMISATION,
                    config.skin_parts,
                );
                let _ = meta.write(&mut buf, &client.wire_version());
            };
            {
                let meta = Metadata::new(
                    pepo_data::tracked_data::player::PLAYER_MODE_CUSTOMIZATION_ID,
                    config.skin_parts,
                );
                let _ = meta.write(&mut buf, &client.wire_version());
            };
            drop(config);
            // END
            buf.put_u8(255);
            client
                .enqueue_client_packet(&CSetEntityMetadata::new(
                    existing_player.get_entity().entity_id.into(),
                    buf.into(),
                ))
                .await;

            {
                let held_item = existing_player.inventory.held_item();
                let equipment_list = {
                    let mut equipment_list =
                        vec![(EquipmentSlot::MAIN_HAND.discriminant(), held_item.clone())];

                    let equipment_guard = existing_player
                        .inventory
                        .entity_equipment
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    for (slot, item_stack) in &equipment_guard.equipment {
                        equipment_list.push((slot.discriminant(), item_stack.clone()));
                    }
                    equipment_list
                };

                let equipment: Vec<(i8, ItemStackSerializer)> = equipment_list
                    .iter()
                    .map(|(slot, stack)| (*slot, ItemStackSerializer::from(stack.clone())))
                    .collect();

                let je_packet = CSetEquipment::new(existing_player.entity_id().into(), equipment);

                let be_mob_equipment = pepo_protocol::bedrock::client::CMobEquipment {
                    target_runtime_id: (existing_player.entity_id() as u64).into(),
                    item: (&held_item).into(),
                    slot: 0,
                    selected_slot: 0,
                    container_id: 0,
                };

                player
                    .client
                    .enqueue_packet_editioned(&je_packet, &be_mob_equipment)
                    .await;
            }
        }
        player.send_client_information();

        let player_bossbars = server
            .bossbars
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get_player_bars(&player.gameprofile.id)
            .map(|bars| bars.into_iter().cloned().collect::<Vec<_>>());
        if let Some(bossbars) = player_bossbars {
            for bossbar in &bossbars {
                player.send_bossbar(bossbar);
            }
        }

        player.has_played_before.store(true, Ordering::Relaxed);
        player.on_screen_handler_opened(&player.player_screen_handler);

        // Vanilla join order: the inventory content, advancements, health and experience go out before the first
        // chunk batch (the batch is queued by the first connection tick there).
        // The `minecraft:tick` roots complete in the first player tick, which vanilla runs before the first chunk batch.
        player.trigger_advancement(
            crate::entity::player::advancement::trigger::AdvancementTrigger::Tick,
        );
        if let Ok(mut adv) = player.advancements.try_lock() {
            adv.flush_dirty(player, true);
        }
        player.tick_health();
        player.send_experience_if_changed();
        self.send_center_chunk(player).await;

        player.send_active_effects();
        player.breath_manager.send_air_supply(player);
        self.send_player_equipment(player);
        player
            .living_entity
            .send_current_equipment_attribute_modifiers();

        let msg_comp = TextComponent::translate_cross(
            translation::java::MULTIPLAYER_PLAYER_JOINED,
            translation::bedrock::MULTIPLAYER_PLAYER_JOINED,
            [EntityBase::get_display_name(player.as_ref())],
        )
        .color_named(NamedColor::Yellow);
        let mut event = PlayerJoinEvent::new(player.clone(), msg_comp);

        server.plugin_manager.fire(server, &mut event).await;

        {
            // Vanilla logs `Name[/ip:port] logged in with entity id N at (x, y, z)` (`log-ips` = `scrub_ips` off).
            let addr = player.client.address().to_string();
            let addr = if base_config.scrub_ips {
                addr.chars()
                    .map(|c| if c == '.' || c == ':' { c } else { 'x' })
                    .collect()
            } else {
                addr
            };
            let pos = player.position();
            info!(
                "{}[/{}] logged in with entity id {} at ({}, {}, {})",
                player.gameprofile.name,
                addr,
                player.entity_id(),
                pos.x,
                pos.y,
                pos.z
            );
        };
        if !event.cancelled {
            self.broadcast_system_message_except(&event.join_message, player.gameprofile.id);
            // TODO: Switch to structured logging, e.g. info!(player = %name, "connected")
            info!("{}", event.join_message.to_pretty_console());
        }
        server.notify_update_if_op(player);
    }

    fn send_player_equipment(&self, from: &Player) {
        let held_item = from.inventory.held_item();
        let mut equipment_list = vec![(EquipmentSlot::MAIN_HAND.discriminant(), held_item.clone())];

        let equipment_guard = from
            .inventory
            .entity_equipment
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for (slot, item_stack) in &equipment_guard.equipment {
            equipment_list.push((slot.discriminant(), item_stack.clone()));
        }
        drop(equipment_guard);

        let equipment: Vec<(i8, ItemStackSerializer)> = equipment_list
            .iter()
            .map(|(slot, stack)| (*slot, ItemStackSerializer::from(stack.clone())))
            .collect();
        let je_packet = CSetEquipment::new(from.entity_id().into(), equipment);

        let be_mob_equipment = pepo_protocol::bedrock::client::CMobEquipment {
            target_runtime_id: (from.entity_id() as u64).into(),
            item: (&held_item).into(),
            slot: 0,
            selected_slot: 0,
            container_id: 0,
        };
        let be_offhand_equipment = pepo_protocol::bedrock::client::CMobEquipment {
            target_runtime_id: (from.entity_id() as u64).into(),
            item: (&from.inventory.get_slot(
                pepo_inventory::player::player_inventory::PlayerInventory::OFF_HAND_SLOT,
            ))
                .into(),
            slot: 0,
            selected_slot: 0,
            container_id: 119,
        };
        let be_armor_equipment = from.living_entity.bedrock_armor_packet(&[]);

        self.send_to_tracking_players_editioned(from.get_entity(), &je_packet, &be_mob_equipment);
        self.send_to_tracking_players_bedrock(from.get_entity(), &be_offhand_equipment);
        self.send_to_tracking_players_bedrock(from.get_entity(), &be_armor_equipment);
    }

    /// The `ClientboundSetDefaultSpawnPositionPacket` of vanilla `PlayerList.sendLevelInfo` (the level's spawn).
    pub fn send_default_spawn_position(&self, player: &Arc<Player>) {
        let level_info = self.level_info.load();
        player.try_send_client_packet(&CPlayerSpawnPosition::new(
            BlockPos::new(level_info.spawn_x, level_info.spawn_y, level_info.spawn_z),
            level_info.spawn_yaw,
            level_info.spawn_pitch,
            // The level spawn (`RespawnData`) always lives in the overworld, whatever dimension the player is in.
            pepo_data::dimension::Dimension::OVERWORLD
                .minecraft_name
                .to_owned(),
        ));
    }

    pub fn send_world_info(&self, player: &Arc<Player>) {
        if let ClientPlatform::Java(client) = player.client.as_ref() {
            self.worldborder
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .init_client(client);
        }

        // Vanilla `PlayerList.sendLevelInfo`: time, weather, chunk load start, tick rate (the callers send the spawn
        // position)
        player.send_time(self);
        let (is_raining, rain_level, thunder_level) = {
            let weather = self
                .weather
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            (
                weather.is_raining_level(),
                weather.rain_level,
                weather.thunder_level,
            )
        };
        if is_raining {
            player.try_send_client_packet(&CGameEvent::new(GameEvent::BeginRaining, 0.0));
            player.try_send_client_packet(&CGameEvent::new(GameEvent::RainLevelChange, rain_level));
            player.try_send_client_packet(&CGameEvent::new(
                GameEvent::ThunderLevelChange,
                thunder_level,
            ));
        }

        if let ClientPlatform::Java(client) = player.client.as_ref()
            && client.version.load() >= JavaMinecraftVersion::V_1_20_2
        {
            player.try_send_client_packet(&CGameEvent::new(GameEvent::StartWaitingChunks, 0.0));
        }
        if let Some(server) = self.server.upgrade() {
            server.tick_rate_manager.send_level_info(player);
        }

        player.send_client_information();
        // The client just re-created the player entity (respawn or dimension change), so
        // it dropped its entity data; push it again or things like the second skin layer
        // stay hidden until the next change.
        player.get_entity().refresh_synced_data();

        chunker::update_position(player);
        // Update commands
    }

    pub fn explode(
        self: &Arc<Self>,
        position: Vector3<f64>,
        power: f32,
        interaction: ExplosionInteraction,
    ) {
        self.explode_with_calculator(position, power, interaction, None);
    }

    /// `Level.explode(source, ...)` for an exploding entity (primed TNT): it is the damage source's direct entity.
    pub fn explode_from_entity(
        self: &Arc<Self>,
        source: Arc<dyn EntityBase>,
        position: Vector3<f64>,
        power: f32,
        interaction: ExplosionInteraction,
    ) {
        let block_interaction = self.get_block_interaction(interaction);
        let mut explosion =
            Explosion::new(power, position, block_interaction).with_direct_source(source);
        if interaction == ExplosionInteraction::Mob {
            explosion = explosion.from_mob();
        }
        self.run_explosion(&explosion, position, power);
    }

    /// `PrimedTnt.explode`: the TNT is the direct source, its owner the cause.
    pub fn explode_tnt(
        self: &Arc<Self>,
        source: Arc<dyn EntityBase>,
        owner: Option<Arc<dyn EntityBase>>,
        position: Vector3<f64>,
        power: f32,
    ) {
        let block_interaction = self.get_block_interaction(ExplosionInteraction::Tnt);
        let mut explosion =
            Explosion::new(power, position, block_interaction).with_direct_source(source);
        if let Some(owner) = owner {
            explosion = explosion.with_owner(owner);
        }
        self.run_explosion(&explosion, position, power);
    }

    pub fn explode_with_calculator(
        self: &Arc<Self>,
        position: Vector3<f64>,
        power: f32,
        interaction: ExplosionInteraction,
        damage_calculator: Option<Arc<dyn ExplosionDamageCalculator>>,
    ) {
        self.explode_full(position, power, false, interaction, damage_calculator);
    }

    /// Vanilla `Level.explode(source, x, y, z, power, fire, interaction)`: `fire` sets air above solid blocks alight.
    pub fn explode_full(
        self: &Arc<Self>,
        position: Vector3<f64>,
        power: f32,
        fire: bool,
        interaction: ExplosionInteraction,
        damage_calculator: Option<Arc<dyn ExplosionDamageCalculator>>,
    ) {
        let block_interaction = self.get_block_interaction(interaction);
        let mut explosion = Explosion::new(power, position, block_interaction).with_fire(fire);
        if interaction == ExplosionInteraction::Mob {
            explosion = explosion.from_mob();
        }
        if let Some(calc) = damage_calculator {
            explosion = explosion.with_damage_calculator(calc);
        }
        self.run_explosion(&explosion, position, power);
    }

    pub fn explode_tnt_minecart(self: &Arc<Self>, position: Vector3<f64>, power: f32) {
        let block_interaction = self.get_block_interaction(ExplosionInteraction::Tnt);
        let explosion = Explosion::new(power, position, block_interaction).preserving_rails();
        self.run_explosion(&explosion, position, power);
    }

    #[must_use]
    pub fn get_block_interaction(&self, interaction: ExplosionInteraction) -> BlockInteraction {
        let game_rules = &self.level_info.load().game_rules;
        match interaction {
            ExplosionInteraction::None => BlockInteraction::Keep,
            ExplosionInteraction::Block => {
                Self::get_destroy_type(game_rules.block_explosion_drop_decay)
            }
            ExplosionInteraction::Mob => {
                if game_rules.mob_griefing {
                    Self::get_destroy_type(game_rules.mob_explosion_drop_decay)
                } else {
                    BlockInteraction::Keep
                }
            }
            ExplosionInteraction::Tnt => {
                Self::get_destroy_type(game_rules.tnt_explosion_drop_decay)
            }
            ExplosionInteraction::Trigger => BlockInteraction::TriggerBlock,
        }
    }

    #[must_use]
    pub const fn get_destroy_type(drop_decay: bool) -> BlockInteraction {
        if drop_decay {
            BlockInteraction::DestroyWithDecay
        } else {
            BlockInteraction::Destroy
        }
    }

    pub fn run_explosion(
        self: &Arc<Self>,
        explosion: &Explosion,
        position: Vector3<f64>,
        power: f32,
    ) {
        let mut event = crate::plugin::api::events::entity::entity_explode::EntityExplodeEvent::new(
            0, position, power,
        );
        if let Some(server) = self.server.upgrade() {
            server.plugin_manager.fire_blocking(&server, &mut event);
        }
        if event.cancelled {
            return;
        }

        let outcome = explosion.explode(self);
        let block_count = outcome.block_count;
        let particle = explosion.particle();
        let sound = IdOr::<SoundEvent>::Id(explosion.sound() as u16);
        let plays_sound = explosion.plays_sound();
        for player in self.players.load().iter() {
            if player.position().squared_distance_to_vec(&position) > 4096.0 {
                continue;
            }
            let knockback = outcome
                .hit_players
                .iter()
                .find(|(id, _)| *id == player.entity_id())
                .map(|(_, k)| *k);
            let mut packet = CExplosion::new(
                position,
                power,
                block_count as i32,
                knockback,
                VarInt(particle as i32),
                sound.clone(),
            );
            packet.play_sound = plays_sound;
            packet.default_block_particles = matches!(
                particle,
                pepo_data::particle::Particle::Explosion
                    | pepo_data::particle::Particle::ExplosionEmitter
            );
            player.try_send_client_packet(&packet);
        }
    }

    pub(crate) fn despawn_dead_java_player_for_bedrock(&self, subject: &Entity) {
        let Some(player) = self.get_player_by_id(subject.entity_id) else {
            return;
        };
        if matches!(player.client.as_ref(), ClientPlatform::Java(_)) {
            self.broadcast_to_chunk_bedrock(
                subject.chunk_pos.load(),
                &CRemoveActor::new(VarLong(subject.entity_id.into())),
            );
        }
    }

    async fn refresh_java_player_for_bedrock(&self, subject: &Player) {
        if !matches!(subject.client.as_ref(), ClientPlatform::Java(_)) {
            return;
        }

        let (player_list, add_player) = subject.bedrock_spawn_packets();
        let remove = CRemoveActor::new(VarLong(subject.entity_id().into()));

        let Some(tracked) = self.entity_tracker.get_tracked_entity(subject.entity_id()) else {
            return;
        };
        for recipient in self.players.load().iter() {
            if tracked.is_seen_by(&recipient.gameprofile.id)
                && let ClientPlatform::Bedrock(client) = recipient.client.as_ref()
            {
                client.send_packet(&remove).await;
                client.send_packet(&player_list).await;
                client.send_packet(&add_player).await;
            }
        }
    }

    #[allow(clippy::too_many_lines)]
    /// `noCollisionNoLiquid` for a player-sized spot: feet and head blocks are neither solid nor liquid.
    fn spot_is_clear(&self, pos: &BlockPos) -> bool {
        let clear = |p: &BlockPos| {
            let state = self.get_block_state(p);
            state.is_air() || (!state.is_solid() && !state.is_liquid())
        };
        clear(pos) && clear(&pos.up())
    }

    /// Vanilla `PlayerSpawnFinder.getLevelRespawnPos`: the first non-fluid block with a sturdy top found going down
    /// from the surface of the column; returns the feet Y above it.
    fn level_respawn_y(&self, x: i32, z: i32) -> Option<i32> {
        let top = self.get_top_block(Vector2::new(x, z));
        if top < self.dimension.min_y {
            return None;
        }
        let mut y = top + 1;
        while y >= self.dimension.min_y {
            let state = self.get_block_state(&BlockPos::new(x, y, z));
            if !state.is_air() {
                if state.is_liquid() {
                    return None;
                }
                if state.is_side_solid(BlockDirection::Up) {
                    return Some(y + 1);
                }
            }
            y -= 1;
        }
        None
    }

    /// Vanilla `PlayerSpawnFinder.findSpawn` for a `respawn_radius` above 0: the (2r+1)^2 candidate columns around the
    /// world spawn are tried from a random start with a stride coprime to their count (`getCoprime`), the radius is
    /// clamped to the border distance. Falls back to the radius-0 search.
    pub(crate) fn find_level_spawn_in_radius(
        &self,
        sx: i32,
        sy: i32,
        sz: i32,
        radius: i64,
    ) -> (i32, i32, i32) {
        let mut r = radius.clamp(0, i64::from(i32::MAX / 4)) as i32;
        if r > 0 {
            let dist = self
                .worldborder
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .get_distance_to_border(f64::from(sx), f64::from(sz))
                .floor() as i32;
            if dist < r {
                r = dist;
            }
            if dist <= 1 {
                r = 1;
            }
        }
        if r <= 0 {
            return self.find_level_spawn(sx, sy, sz);
        }
        let side = i64::from(r) * 2 + 1;
        let k = (side * side).min(i64::from(i32::MAX));
        let stride = if k <= 16 { k - 1 } else { 17 };
        let start = rand::rng().random_range(0..k);
        for p in 0..k {
            let q = (start + stride * p) % k;
            let (x, z) = (sx + (q % side) as i32 - r, sz + (q / side) as i32 - r);
            if let Some(y) = self.level_respawn_y(x, z)
                && self.spot_is_clear(&BlockPos::new(x, y, z))
            {
                return (x, y, z);
            }
        }
        self.find_level_spawn(sx, sy, sz)
    }

    /// Spawn column for a player without a respawn point of their own (vanilla `PlayerSpawnFinder`, radius 1).
    fn find_level_spawn(&self, sx: i32, sy: i32, sz: i32) -> (i32, i32, i32) {
        // `PlayerSpawnFinder` with radius 0 has a single candidate: the spawn column itself (a radius of 1 only
        // comes from a border closer than 2 blocks, handled by the radius search).
        if let Some(y) = self.level_respawn_y(sx, sz)
            && self.spot_is_clear(&BlockPos::new(sx, y, sz))
        {
            return (sx, y, sz);
        }
        // `fixupSpawnHeight`: up out of solid blocks, then down onto the ground.
        let max_y = self.dimension.min_y + self.dimension.height;
        let mut y = sy;
        while !self.spot_is_clear(&BlockPos::new(sx, y, sz)) && y < max_y {
            y += 1;
        }
        while y > self.dimension.min_y && self.spot_is_clear(&BlockPos::new(sx, y - 1, sz)) {
            y -= 1;
        }
        (sx, y, sz)
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one flat sequence that follows vanilla's source"
    )]
    pub async fn respawn_player(self: &Arc<Self>, player: &Arc<Player>, alive: bool) {
        // vanilla builds a new `ServerPlayer` on respawn: its `lastRecorded*` fields start over, so every scoreboard criterion is pushed again
        for slot in &player.last_recorded_criteria {
            slot.store(i32::MIN, std::sync::atomic::Ordering::Relaxed);
        }
        // Vanilla `PlayerList.respawn` removes the old `ServerPlayer` from the level before the new one joins, so the
        // sleep status passes through a state without this player (observers see "skipping the night" when the
        // remaining sleepers are enough, then the progress message once the new player is added).
        self.update_sleeping_player_list_without(Some(player.gameprofile.id));
        let last_death_location = player
            .last_death_location
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();

        let data_kept = u8::from(alive);
        // a player removed from the level 20 ticks after death (D80) is added back like vanilla's new `ServerPlayer`
        let was_removed = player.removed_from_level.swap(false, Ordering::Relaxed);

        let server = self.server.upgrade();
        let default_world = server.as_ref().map_or_else(
            || self.clone(),
            |s| s.get_world_from_dimension(&Dimension::OVERWORLD),
        );

        // Copy spawn info from default world level_info to avoid holding lock across await
        let (spawn_x, spawn_y, spawn_z, spawn_yaw, spawn_pitch, keep_inventory) = {
            let info = default_world.level_info.load();
            (
                info.spawn_x,
                info.spawn_y,
                info.spawn_z,
                info.spawn_yaw,
                info.spawn_pitch,
                info.game_rules.keep_inventory,
            )
        };

        // Get respawn position and dimension
        let (position, yaw, pitch, respawn_dimension) = if let Some(respawn) =
            player.calculate_respawn_point().await
        {
            (
                respawn.position,
                respawn.yaw,
                respawn.pitch,
                respawn.dimension,
            )
        } else {
            // No valid respawn point - send notification if player had one set
            if player
                .respawn_point
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .is_some()
            {
                player
                    .send_client_packet(&CGameEvent::new(GameEvent::NoRespawnBlockAvailable, 0.0))
                    .await;
                let mut guard = player
                    .respawn_point
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                if let Some(point) = guard.as_ref()
                    && !point.force
                {
                    *guard = None;
                }
            }

            // Vanilla `PlayerSpawnFinder.findSpawn` with respawn radius 0 (radius clamped to 1): the 3x3 candidate
            // columns around the world spawn, then `fixupSpawnHeight` on the suggestion itself.
            let radius = default_world
                .level_info
                .load()
                .game_rules
                .respawn_radius
                .max(0);
            let reach = radius.min(64) as i32 + 1;
            for cx in (spawn_x - reach) >> 4..=(spawn_x + reach) >> 4 {
                for cz in (spawn_z - reach) >> 4..=(spawn_z + reach) >> 4 {
                    default_world
                        .level
                        .get_or_fetch_chunk(Vector2::new(cx, cz), |_| ())
                        .await;
                }
            }
            let (spawn_x, pos_y, spawn_z) =
                default_world.find_level_spawn_in_radius(spawn_x, spawn_y, spawn_z, radius.min(64));
            (
                Vector3::new(
                    f64::from(spawn_x) + 0.5,
                    f64::from(pos_y),
                    f64::from(spawn_z) + 0.5,
                ),
                spawn_yaw,
                spawn_pitch,
                default_world.dimension.clone(),
            )
        };

        let mut spawn_loc_event = crate::plugin::api::events::player::player_spawn_location::PlayerSpawnLocationEvent::new(
            player.clone(),
            position,
        );
        if let Some(ref s) = server {
            s.plugin_manager.fire(s, &mut spawn_loc_event).await;
        }
        let position = spawn_loc_event.spawn_pos;

        // Candidate destination world for a cross-dimension respawn.
        let candidate_world = if respawn_dimension == self.dimension {
            None
        } else {
            server.as_ref().map_or_else(
                || {
                    warn!("Could not get server for cross-dimension respawn");
                    None
                },
                |s| {
                    let worlds = s.worlds.load();
                    worlds
                        .iter()
                        .find(|w| w.dimension == respawn_dimension)
                        .cloned()
                },
            )
        };

        // Fire PlayerChangeWorldEvent (cancellable) before the transfer; it runs before
        // the non-cancellable PlayerRespawnEvent, which observes the resolved world.
        let (resolved_world, position, yaw, pitch) = if let Some(new_world) = candidate_world {
            if let Some(ref s) = server {
                let mut event = PlayerChangeWorldEvent {
                    player: player.clone(),
                    previous_world: self.clone(),
                    new_world: new_world.clone(),
                    position,
                    yaw,
                    pitch,
                    cancelled: false,
                };
                s.plugin_manager.fire(s, &mut event).await;

                if event.cancelled {
                    (None, position, yaw, pitch)
                } else {
                    let destination = event.new_world;
                    let position = event.position;
                    let yaw = event.yaw;
                    let pitch = event.pitch;

                    // Skip the transfer if redirected back to the current world.
                    if destination.uuid != self.uuid {
                        debug!(
                            "Cross-dimension respawn: {} -> {}",
                            self.dimension.minecraft_name, destination.dimension.minecraft_name
                        );

                        // Detach from the old world before publishing into the new one, so no
                        // observer sees the player in a world whose chunk manager doesn't match.
                        self.remove_player(player, false).await;
                        player.unload_watched_chunks(self).await;
                        player.change_world_chunks(&self.level, &destination);
                        player.living_entity.entity.set_world(destination.clone());
                        destination.players.rcu(|current_list| {
                            let mut new_list = (**current_list).clone();
                            new_list.push(player.clone());
                            new_list
                        });
                    }

                    (Some(destination), position, yaw, pitch)
                }
            } else {
                warn!("Server dropped during cross-dimension respawn");
                (None, position, yaw, pitch)
            }
        } else {
            if respawn_dimension != self.dimension {
                warn!(
                    "Target world {:?} not found, using world spawn in {:?}",
                    respawn_dimension, self.dimension
                );
            }
            (None, position, yaw, pitch)
        };

        // Cancelled or unresolved cross-dimension respawns fall back to the current
        // world's spawn below; otherwise the resolved values from the event apply.
        let (target_world, position, yaw, pitch) = resolved_world.as_ref().map_or_else(
            || (self.clone(), position, yaw, pitch),
            |new_world| (new_world.clone(), position, yaw, pitch),
        );

        // Notify plugins that the player has respawned (non-cancellable).
        if let Some(server) = self.server.upgrade() {
            server
                .plugin_manager
                .fire(
                    &server,
                    &mut PlayerRespawnEvent::new(
                        player.clone(),
                        self.clone(),
                        target_world.clone(),
                        position,
                        yaw,
                        pitch,
                        alive,
                    ),
                )
                .await;
        }

        // Send respawn packet with target dimension (using send_packet_now to ensure proper order)
        player
            .send_client_packet(&CRespawn::new(
                PlayerSpawnData::new(
                    target_world.network_dimension(),
                    biome::hash_seed(target_world.level.seed.0),
                    player.gamemode.load() as u8,
                    player
                        .previous_gamemode
                        .load()
                        .map_or(-1, |gamemode| gamemode as i8),
                    target_world.is_debug(),
                    target_world.is_flat(),
                    last_death_location,
                    VarInt(player.get_entity().portal_cooldown.load(Ordering::Relaxed) as i32),
                    target_world.sea_level.into(),
                ),
                data_kept,
            ))
            .await;

        // Inform the client of the default spawn position so the client doesn't
        // fall back to (0, 2, 0) while the world reloads (fixes rubberbanding).
        // This must be sent after the CRespawn packet for proper client positioning.
        let spawn_block_pos = BlockPos(Vector3::new(
            position.x.round() as i32,
            position.y.round() as i32,
            position.z.round() as i32,
        ));
        // Bedrock's dimension id is the client environment: follow the dimension type
        let bedrock_dimension = if target_world.dimension.same_type_as(&Dimension::THE_NETHER) {
            1
        } else if target_world.dimension.same_type_as(&Dimension::THE_END) {
            2
        } else {
            0
        };
        // Vanilla sends the level spawn (`RespawnData`, always the overworld's) here, twice: once from
        // `PlayerList.respawn` and once from `sendLevelInfo`.
        let level_spawn = {
            let info = self.level_info.load();
            CPlayerSpawnPosition::new(
                BlockPos::new(info.spawn_x, info.spawn_y, info.spawn_z),
                info.spawn_yaw,
                info.spawn_pitch,
                pepo_data::dimension::Dimension::OVERWORLD
                    .minecraft_name
                    .to_owned(),
            )
        };
        player
            .send_packet_now_editioned(
                &level_spawn,
                &pepo_protocol::bedrock::client::CSetSpawnPosition {
                    spawn_position_type:
                        pepo_protocol::bedrock::client::SpawnPositionType::WorldRespawn,
                    block_position: spawn_block_pos,
                    dimension_type: bedrock_dimension.into(),
                    spawn_block_pos,
                },
            )
            .await;
        player.try_send_client_packet(&level_spawn);

        // Vanilla `restartClientLoadTimerAfterRespawn`: invulnerable and still until loaded
        player.set_client_loaded(false);
        player.living_entity.reset_state();
        // Vanilla `resetSentInfo`: health, food and experience go out again once the client has loaded.
        player.last_sent_health.store(-1, Ordering::Relaxed);
        player.last_sent_food.store(u8::MAX, Ordering::Relaxed);
        player.last_sent_xp.store(-1, Ordering::Relaxed);

        player.send_permission_lvl_update();

        player.hunger_manager.restart();

        if !keep_inventory {
            player.set_experience(0, 0.0, 0);
            player.inventory.clear();
        }

        // Set entity position BEFORE loading chunks, so chunks load at the right location
        // This mirrors the initial spawn flow where update_position is called before teleport
        player.get_entity().set_pos(position);
        player.get_entity().set_rotation(yaw, pitch);
        player.get_entity().last_pos.store(position);

        // experience is resent by `last_sent_xp` below; a new player has no effects
        player.send_difficulty_update();

        // Registered after positioning; a same-dimension respawn keeps its client entities.
        if target_world.uuid == self.uuid {
            // Clients never remove a dead entity themselves, so viewers would keep the corpse.
            target_world
                .entity_tracker
                .respawn_entity(&(player.clone() as Arc<dyn EntityBase>), &target_world);
            if was_removed {
                target_world
                    .entity_tracker
                    .repair_respawned_player(player, &target_world);
            }
        } else {
            target_world.add_arriving_player(player);
            target_world
                .entity_tracker
                .repair_respawned_player(player, &target_world);
        }

        // Load chunks and send world info FIRST (before teleport packet)
        target_world.send_world_info(player);
        target_world.send_center_chunk(player).await;

        // Send teleport packet after at least the center chunk was delivered
        player.request_teleport(position, yaw, pitch);

        target_world.refresh_java_player_for_bedrock(player).await;
        // the new player counts as active again: progress message for everybody (vanilla `addNewPlayer`)
        target_world.update_sleeping_player_list();
    }

    /// Vanilla `ServerLevel.updateSleepingPlayerList` / `announceSleepStatus`: when the number of active or sleeping
    /// players changed while somebody sleeps, every player of the level gets the overlay message with the progress.
    pub fn update_sleeping_player_list(&self) {
        self.update_sleeping_player_list_without(None);
    }

    /// [`Self::update_sleeping_player_list`] as if `excluded` was not in the level.
    fn update_sleeping_player_list_without(&self, excluded: Option<uuid::Uuid>) {
        let players = self.players.load();
        if players.is_empty() {
            return;
        }
        let (mut active, mut sleeping) = (0u32, 0u32);
        for player in players.iter() {
            if excluded == Some(player.gameprofile.id) {
                continue;
            }
            if player.gamemode.load() != pepo_util::GameMode::Spectator {
                active += 1;
                if player.is_sleeping() {
                    sleeping += 1;
                }
            }
        }
        let previous = self
            .sleep_status
            .swap((active << 16) | sleeping.min(0xFFFF), Relaxed);
        let (prev_active, prev_sleeping) = (previous >> 16, previous & 0xFFFF);
        if !((prev_sleeping > 0 || sleeping > 0)
            && (prev_active != active || prev_sleeping != sleeping))
        {
            return;
        }
        let percentage = self
            .level_info
            .load()
            .game_rules
            .players_sleeping_percentage;
        if percentage > 100 {
            return;
        }
        let needed = (((active as f32) * percentage as f32 / 100.0).ceil() as u32).max(1);
        let message = if sleeping >= needed {
            TextComponent::translate(translation::java::SLEEP_SKIPPING_NIGHT, [])
        } else {
            TextComponent::translate(
                translation::java::SLEEP_PLAYERS_SLEEPING,
                [
                    TextComponent::text(sleeping.to_string()),
                    TextComponent::text(needed.to_string()),
                ],
            )
        };
        for player in players.iter() {
            if excluded == Some(player.gameprofile.id) {
                continue;
            }
            player.send_system_message_raw(&message, true);
        }
    }

    /// Returns true if enough players are sleeping and we should skip the night.
    pub fn should_skip_night(&self) -> bool {
        let players = self.players.load();

        // Vanilla `SleepStatus`: spectators do not count
        let eligible_players: Vec<_> = players
            .iter()
            .filter(|player| {
                !player.is_spectator()
                    && !player
                        .sleeping_ignored
                        .load(std::sync::atomic::Ordering::Relaxed)
            })
            .collect();
        let player_count = eligible_players.len();
        let sleeping_player_count = eligible_players
            .iter()
            .filter(|player| {
                player.is_sleeping() && player.get_sleep_timer() >= Player::FULL_SLEEP_TICKS
            })
            .count();
        drop(players);

        if player_count == 0 {
            return false;
        }

        // above 100 percent more sleepers are needed than there are players: nights are never skipped
        let sleep_percentage = self
            .level_info
            .load()
            .game_rules
            .players_sleeping_percentage
            .max(0);
        let required_sleeping =
            ((player_count as f64 * sleep_percentage as f64) / 100.0).ceil() as usize;
        let required_sleeping = required_sleeping.max(1);

        sleeping_player_count >= required_sleeping
    }

    // NOTE: This function doesn't actually await on anything, it just spawns two tokio tasks
    /// IMPORTANT: Chunks have to be non-empty
    fn spawn_world_entity_chunks(self: &Arc<Self>, player: Arc<Player>, chunks: Vec<Vector2<i32>>) {
        #[cfg(debug_assertions)]
        let inst = std::time::Instant::now();

        // Note: `chunks` originates from `Cylindrical::changed_chunks`, which is
        // already ordered from closest to farthest from center by the precompiled
        // cylindrical chunk view LUT. No re-sorting needed.

        let mut entity_receiver = self.level.receive_entity_chunks(chunks);
        let level = self.level.clone();
        let world = self.clone();

        player.clone().spawn_task(async move {
            'main: loop {
                let recv_result = tokio::select! {
                    () = player.client.await_close_interrupt() => {
                        debug!("Canceling player packet processing");
                        None
                    },
                    recv_result = entity_receiver.recv() => {
                        recv_result
                    }
                };

                let Some((chunk_weak, first_load)) = recv_result else {
                    break;
                };

                let Some(chunk) = chunk_weak.upgrade() else {
                    continue;
                };

                let position = Vector2::new(chunk.x, chunk.z);

                if !level.is_chunk_watched(&position) {
                    // No longer watched: don't make its entities live. Leave the
                    // serialized data untouched so the normal unload path persists
                    // it as-is (nothing went live, so there is nothing to save).
                    trace!(
                        "Received entity chunk {:?}, but it is no longer watched; leaving it for the unload path",
                        &position
                    );
                    continue 'main;
                }

                if first_load {
                    // First watcher: consume the serialized entities and make them
                    // live. The live entity list becomes the single source of
                    // truth, so the chunk's NBT is taken (cleared) to avoid keeping
                    // a duplicate copy that would be re-appended on the next unload
                    // and doubled on every reload.
                    world.make_entity_chunk_live(&chunk, Some(&player));
                } else {
                    // Already live for other watchers: pair this player now so
                    // spawn packets and vehicle restore do not wait on a tracker tick.
                    world
                        .entity_tracker
                        .update_player_chunks(&player, &world, &[position]);
                }
            }

            #[cfg(debug_assertions)]
            debug!("Chunks queued after {}ms", inst.elapsed().as_millis());
        });
    }

    /// Turns the serialized entities of a freshly loaded entity chunk into live entities (the chunk's NBT is taken so
    /// it is not re-appended on the next unload). `player` restores a vehicle the player was riding.
    fn make_entity_chunk_live(
        self: &Arc<Self>,
        chunk: &pepo_world::chunk::ChunkEntityData,
        player: Option<&Arc<Player>>,
    ) {
        let world = self;
        let entity_nbts = std::mem::take(
            &mut *chunk
                .data
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        );
        chunk.live.store(true, Relaxed);
        for entity_nbt in &entity_nbts {
            let Some(root) = load_entity_from_nbt(entity_nbt, Vector3::default(), world) else {
                continue;
            };
            for entity in self_and_passengers(&root) {
                match entity.get_mob() {
                    Some(mob) => mob.mob_init_data_tracker(),
                    None => entity.init_data_tracker(),
                }
                entity.get_entity().velocity.store(Vector3::default());
                world.add_entity_silent(entity.clone());
                if let Some(player) = player {
                    player.try_restore_vehicle(&entity);
                }
            }
        }
    }

    /// Chunks of `chunks` that no `/forceload` keeps loaded: forced chunks keep their entities without a watching player.
    #[must_use]
    pub fn without_forced(&self, chunks: &[Vector2<i32>]) -> Vec<Vector2<i32>> {
        let forced = self
            .forced_chunks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        chunks
            .iter()
            .copied()
            .filter(|pos| !forced.contains(pos))
            .collect()
    }

    /// Makes the saved entities of newly force-loaded chunks live (vanilla loads the entities of every loaded chunk,
    /// not only of chunks a player watches).
    pub fn spawn_forced_entity_chunks(self: &Arc<Self>, chunks: Vec<Vector2<i32>>) {
        if chunks.is_empty() {
            return;
        }
        let mut receiver = self.level.receive_entity_chunks(chunks);
        let world = self.clone();
        let Some(server) = self.server.upgrade() else {
            return;
        };
        server.spawn_task(async move {
            while let Some((chunk_weak, first_load)) = receiver.recv().await {
                let Some(chunk) = chunk_weak.upgrade() else {
                    continue;
                };
                if !first_load {
                    continue;
                }
                let pos = Vector2::new(chunk.x, chunk.z);
                if !world
                    .forced_chunks
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .contains(&pos)
                {
                    continue;
                }
                world.make_entity_chunk_live(&chunk, None);
            }
        });
    }

    /// Saves and unloads the entities of chunks that lost their last force ticket, unless a player still watches them.
    pub fn unload_unforced_entity_chunks(self: &Arc<Self>, chunks: Vec<Vector2<i32>>) {
        let chunks: Vec<_> = chunks
            .into_iter()
            .filter(|pos| !self.level.is_chunk_watched(pos))
            .collect();
        if chunks.is_empty() {
            return;
        }
        let world = self.clone();
        let Some(server) = self.server.upgrade() else {
            return;
        };
        server.spawn_task(async move {
            world.remove_entities_in_chunks(&chunks).await;
            world.level.clean_entity_chunks(&chunks);
        });
    }

    /// Gets a `Player` by an entity id
    pub fn get_player_by_id(&self, id: i32) -> Option<Arc<Player>> {
        for player in self.players.load().iter() {
            if player.entity_id() == id {
                entity_islands::check_reached(id);
                return Some(player.clone());
            }
        }
        None
    }

    /// Gets an entity by an entity id
    pub fn get_entity_by_id(&self, id: i32) -> Option<Arc<dyn EntityBase>> {
        for entity in self.entities.load().iter() {
            if entity.get_entity().entity_id == id {
                entity_islands::check_reached(id);
                return Some(entity.clone());
            }
        }
        for player in self.players.load().iter() {
            if player.get_entity().entity_id == id {
                entity_islands::check_reached(id);
                return Some(player.clone() as Arc<dyn EntityBase>);
            }
        }
        None
    }

    /// `/waypoint modify`: reconnect every receiver of `source`'s locator-bar waypoint so it carries the new icon.
    pub fn remake_waypoint_connections(&self, source: uuid::Uuid) {
        let players = self.players.load();
        self.waypoints
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remake(source, &players);
    }

    /// Gets a `Player` by a username
    pub fn get_player_by_name(&self, name: &str) -> Option<Arc<Player>> {
        for player in self.players.load().iter() {
            if player.gameprofile.name.eq_ignore_ascii_case(name) {
                return Some(player.clone());
            }
        }
        None
    }

    // Gets all entities at a Box
    pub fn get_all_at_box(&self, aabb: &BoundingBox) -> Vec<Arc<dyn EntityBase>> {
        let players_guard = self.players.load();
        let min_chunk_x = get_section_cord(aabb.min.x.floor() as i32) - 1;
        let max_chunk_x = get_section_cord(aabb.max.x.floor() as i32) + 1;
        let min_chunk_z = get_section_cord(aabb.min.z.floor() as i32) - 1;
        let max_chunk_z = get_section_cord(aabb.max.z.floor() as i32) + 1;

        self.entity_index
            .query(self.entities.load_full(), *aabb)
            .chain(
                players_guard
                    .iter()
                    .filter(move |player| {
                        if player.removed_from_level.load(Ordering::Relaxed) {
                            return false;
                        }
                        let entity = player.get_entity();
                        let chunk_pos = entity.chunk_pos.load();
                        chunk_pos.x >= min_chunk_x
                            && chunk_pos.x <= max_chunk_x
                            && chunk_pos.y >= min_chunk_z
                            && chunk_pos.y <= max_chunk_z
                            && entity.bounding_box.load().intersects(aabb)
                    })
                    .map(|p| p.clone() as Arc<dyn EntityBase>),
            )
            .inspect(|entity| entity_islands::check_reached(entity.get_entity().entity_id))
            .collect()
    }

    // Gets all non Player entities at a Box
    pub fn get_entities_at_box(&self, aabb: &BoundingBox) -> Vec<Arc<dyn EntityBase>> {
        self.entity_index
            .query(self.entities.load_full(), *aabb)
            .inspect(|entity| entity_islands::check_reached(entity.get_entity().entity_id))
            .collect()
    }

    /// Non-player entities at a box whose type passes `matches`, in list order.
    pub fn get_entities_of_type_at_box(
        &self,
        aabb: &BoundingBox,
        matches: impl Fn(&'static EntityType) -> bool,
    ) -> Vec<Arc<dyn EntityBase>> {
        self.entity_index
            .query_types(self.entities.load_full(), *aabb, matches)
            .inspect(|entity| entity_islands::check_reached(entity.get_entity().entity_id))
            .collect()
    }

    // Gets all Player entities at a Box
    pub fn get_players_at_box(&self, aabb: &BoundingBox) -> Vec<Arc<Player>> {
        let players_guard = self.players.load();
        let min_chunk_x = get_section_cord(aabb.min.x.floor() as i32) - 1;
        let max_chunk_x = get_section_cord(aabb.max.x.floor() as i32) + 1;
        let min_chunk_z = get_section_cord(aabb.min.z.floor() as i32) - 1;
        let max_chunk_z = get_section_cord(aabb.max.z.floor() as i32) + 1;

        players_guard
            .iter()
            .filter(move |player| {
                if player.removed_from_level.load(Ordering::Relaxed) {
                    return false;
                }
                let entity = player.get_entity();
                let chunk_pos = entity.chunk_pos.load();
                chunk_pos.x >= min_chunk_x
                    && chunk_pos.x <= max_chunk_x
                    && chunk_pos.y >= min_chunk_z
                    && chunk_pos.y <= max_chunk_z
                    && entity.bounding_box.load().intersects(aabb)
            })
            .inspect(|player| entity_islands::check_reached(player.entity_id()))
            .cloned()
            .collect()
    }

    /// Retrieves a player by their unique UUID.
    ///
    /// This function searches the world's active player list for a player with the specified UUID.
    /// If found, it returns an `Arc<Player>` reference to the player. Otherwise, it returns `None`.
    ///
    /// # Arguments
    ///
    /// * `id`: The UUID of the player to retrieve.
    ///
    /// # Returns
    ///
    /// An `Option<Arc<Player>>` containing the player if found, or `None` if not.
    pub fn get_player_by_uuid(&self, id: uuid::Uuid) -> Option<Arc<Player>> {
        self.players
            .load()
            .iter()
            .find(|p| p.gameprofile.id == id)
            .inspect(|player| entity_islands::check_reached(player.entity_id()))
            .cloned()
    }

    /// Retrieves an entity by their unique UUID.
    ///
    /// This function searches the world's entities for one with the specified UUID.
    /// If found, it returns an `Arc<dyn EntityBase>` reference to that entity. Otherwise, it returns `None`.
    ///
    /// # Arguments
    ///
    /// * `id`: The UUID of the entity to retrieve.
    ///
    /// # Returns
    ///
    /// An `Option<Arc<dyn EntityBase>>` containing the player if found, or `None` if not.
    pub fn get_entity_by_uuid(&self, id: uuid::Uuid) -> Option<Arc<dyn EntityBase>> {
        self.entity_index
            .by_uuid(&self.entities.load_full(), id)
            .inspect(|entity| entity_islands::check_reached(entity.get_entity().entity_id))
    }

    /// Gets a list of players whose location equals the given position in the world.
    ///
    /// It iterates through the players in the world and checks their location. If the player's location matches the
    /// given position, it will add this to a `Vec` which it later returns. If no
    /// player was found in that position, it will just return an empty `Vec`.
    ///
    /// # Arguments
    ///
    /// * `position`: The position the function will check.
    pub fn get_players_by_pos(&self, position: BlockPos) -> Vec<Arc<Player>> {
        self.players
            .load()
            .iter()
            .filter_map(|player| {
                if player.removed_from_level.load(Ordering::Relaxed) {
                    return None;
                }
                let player_block_pos = player.get_entity().block_pos.load().0;
                (position.0.x == player_block_pos.x
                    && position.0.y == player_block_pos.y
                    && position.0.z == player_block_pos.z)
                    .then(|| Arc::clone(player))
            })
            .collect::<_>()
    }

    /// Gets the nearby players around a given world position.
    /// It "creates" a sphere and checks if whether players are inside
    /// and returns a `HashMap` where the UUID is the key and the `Player`
    /// object is the value.
    ///
    /// # Arguments
    /// * `pos`: The center of the sphere.
    /// * `radius`: The radius of the sphere. The higher the radius, the more area will be checked (in every direction).
    pub fn get_nearby_players(&self, pos: Vector3<f64>, radius: f64) -> Vec<Arc<Player>> {
        let radius_squared = radius.powi(2);

        self.players
            .load()
            .iter()
            .filter_map(|player| {
                if player.removed_from_level.load(Ordering::Relaxed) {
                    return None;
                }
                let player_pos = player.get_entity().pos.load();
                (player_pos.squared_distance_to_vec(&pos) <= radius_squared).then(|| {
                    entity_islands::check_reached(player.entity_id());
                    player.clone()
                })
            })
            .collect()
    }

    pub fn get_nearby_entities(
        &self,
        pos: Vector3<f64>,
        radius: f64,
    ) -> HashMap<uuid::Uuid, Arc<dyn EntityBase>> {
        let radius_squared = radius.powi(2);

        self.entities
            .load()
            .iter()
            .filter_map(|entity| {
                let entity_pos = entity.get_entity().pos.load();
                (entity_pos.squared_distance_to_vec(&pos) <= radius_squared).then(|| {
                    entity_islands::check_reached(entity.get_entity().entity_id);
                    (entity.get_entity().entity_uuid, entity.clone())
                })
            })
            .collect()
    }

    /// Closest player that satisfies `predicate`. Unlike [`Self::get_closest_player`], a nearer
    /// player failing the predicate does not hide a farther one that passes it.
    pub fn get_nearest_player(
        &self,
        pos: Vector3<f64>,
        radius: f64,
        predicate: impl Fn(&Arc<Player>) -> bool,
    ) -> Option<Arc<Player>> {
        self.get_nearby_players(pos, radius)
            .into_iter()
            .filter(|player| predicate(player))
            .min_by(|a, b| {
                a.get_entity()
                    .pos
                    .load()
                    .squared_distance_to_vec(&pos)
                    .total_cmp(&b.get_entity().pos.load().squared_distance_to_vec(&pos))
            })
    }

    /// Closest entity that satisfies `predicate`. See [`Self::get_nearest_player`] for why this is
    /// not [`Self::get_closest_entity`] followed by a check.
    pub fn get_nearest_entity(
        &self,
        pos: Vector3<f64>,
        radius: f64,
        entity_types: Option<&[&'static EntityType]>,
        predicate: impl Fn(&Arc<dyn EntityBase>) -> bool,
    ) -> Option<Arc<dyn EntityBase>> {
        self.get_nearby_entities(pos, radius)
            .into_values()
            .filter(|entity| {
                entity_types.is_none_or(|types| types.contains(&entity.get_entity().entity_type))
                    && predicate(entity)
            })
            .min_by(|a, b| {
                a.get_entity()
                    .pos
                    .load()
                    .squared_distance_to_vec(&pos)
                    .total_cmp(&b.get_entity().pos.load().squared_distance_to_vec(&pos))
            })
    }

    /// Vanilla `ServerLevel.anyPlayerCloseEnoughForSpawning`: chunk based, horizontal only. A player within 5 chunks counts
    /// (spectators too when they generate chunks), otherwise a non-spectator within 128 blocks of the chunk centre.
    pub fn any_player_close_enough_for_spawning(&self, pos: &BlockPos) -> bool {
        let (cx, cz) = (pos.0.x >> 4, pos.0.z >> 4);
        let (mx, mz) = (f64::from(cx * 16 + 8), f64::from(cz * 16 + 8));
        let spectators_count = self.level_info.load().game_rules.spectators_generate_chunks;
        self.players.load().iter().any(|player| {
            let p = player.get_entity().pos.load();
            let spectator = player.is_spectator();
            let near_chunk = ((p.x.floor() as i32 >> 4) - cx).abs() <= 5
                && ((p.z.floor() as i32 >> 4) - cz).abs() <= 5;
            (near_chunk && (!spectator || spectators_count))
                || (!spectator && (p.x - mx) * (p.x - mx) + (p.z - mz) * (p.z - mz) < 16384.0)
        })
    }

    pub fn get_closest_player(&self, pos: Vector3<f64>, radius: f64) -> Option<Arc<Player>> {
        self.get_nearest_player(pos, radius, |_| true)
    }

    /// Gets the closest entity to a position, with optional filtering by entity type.
    ///
    /// # Arguments
    ///
    /// * `pos` - The position to search around.
    /// * `radius` - The radius to search within.
    /// * `entity_types` - Optional array of entity types to filter by. If None, all entity types are included.
    ///
    /// # Returns
    ///
    /// The closest entity that matches the filter criteria, or None if no entities are found.
    pub fn get_closest_entity(
        &self,
        pos: Vector3<f64>,
        radius: f64,
        entity_types: Option<&[&'static EntityType]>,
    ) -> Option<Arc<dyn EntityBase>> {
        self.get_nearest_entity(pos, radius, entity_types, |_| true)
    }

    /// Adds entities to the provided [`Vec`] that satisfy a particular condition and are
    /// present in the provided [`BoundingBox`].
    ///
    /// # Arguments
    ///
    /// * `list`: The `Vec` to add to.
    /// * `max_list_capacity`: The maximum capacity of `list` for adding entities. If this limit is reached, no more
    ///   entities will be added to the list. If `list` already reaches this limit, nothing happens.
    /// * `bounding_box`: The bounding box to filter any added entities.
    /// * `predicate`: A predicate function, which has to be `true` for an entity to be added to the list.
    pub fn extend_entities_in_box_where(
        &self,
        list: &mut Vec<Arc<dyn EntityBase>>,
        max_list_capacity: usize,
        bounding_box: BoundingBox,
        predicate: impl Fn(&dyn EntityBase) -> bool,
    ) {
        if list.len() >= max_list_capacity {
            return;
        }
        for player in self.players.load().iter() {
            if !player.removed_from_level.load(Ordering::Relaxed)
                && bounding_box.intersects(&player.get_entity().bounding_box.load())
                && predicate(player.as_ref())
            {
                entity_islands::check_reached(player.entity_id());
                list.push(player.clone());
                if list.len() > max_list_capacity {
                    return;
                }
            }
        }
        for entity in self
            .entity_index
            .query(self.entities.load_full(), bounding_box)
        {
            if predicate(entity.as_ref()) {
                entity_islands::check_reached(entity.get_entity().entity_id);
                list.push(entity);
                if list.len() > max_list_capacity {
                    return;
                }
            }
        }
    }

    /// Adds entities to the provided [`Vec`] that satisfy a particular condition.
    ///
    /// # Arguments
    ///
    /// * `list`: The `Vec` to add to.
    /// * `max_list_capacity`: The maximum capacity of `list` for adding entities. If this limit is reached, no more
    ///   entities will be added to the list. If `list` already reaches this limit, nothing happens.
    /// * `predicate`: A predicate function, which has to be `true` for an entity to be added to the list.
    pub fn extend_entities_where(
        &self,
        list: &mut Vec<Arc<dyn EntityBase>>,
        max_list_capacity: usize,
        predicate: impl Fn(&dyn EntityBase) -> bool,
    ) {
        if list.len() >= max_list_capacity {
            return;
        }
        // Loop the players.
        for player in self.players.load().iter() {
            if player.removed_from_level.load(Ordering::Relaxed) || !predicate(player.as_ref()) {
                continue;
            }
            entity_islands::check_reached(player.entity_id());
            // We add the player to the list.
            list.push(player.clone());
            // Check if the list is too big.
            if list.len() > max_list_capacity {
                return;
            }
        }
        // Same with entities.
        for entity in self.entities.load().iter() {
            if !predicate(entity.as_ref()) {
                continue;
            }
            entity_islands::check_reached(entity.get_entity().entity_id);
            list.push(entity.clone());
            if list.len() > max_list_capacity {
                return;
            }
            // TODO: Implement ender dragon handling
        }
    }

    /// Adds a player to the world and broadcasts a join message if enabled.
    ///
    /// This function takes a player's UUID and an `Arc<Player>` reference.
    /// It inserts the player into the world's `current_players` map using the UUID as the key.
    /// Additionally, it broadcasts a join message to all connected players in the world.
    ///
    /// # Arguments
    ///
    /// * `player`: An `Arc<Player>` reference to the player object.
    pub fn add_player(&self, player: &Arc<Player>) -> Result<(), String> {
        self.players.rcu(|current_list| {
            let mut new_list = (**current_list).clone();
            new_list.push(player.clone());
            new_list
        });
        // Entity tracking starts in the spawn path, after the tab list reached viewers.
        Ok(())
    }

    /// Tab-list add entry for `player` from its stored state, as Java and Bedrock packets.
    fn with_player_list_entry<R>(
        player: &Player,
        f: impl FnOnce(&CPlayerInfoUpdate<'_>, &CPlayerList) -> R,
    ) -> R {
        let profile = &player.gameprofile;
        let properties = profile.properties.load();
        let tab_list_name = player.get_tab_list_name();
        let actions = [
            PlayerAction::AddPlayer {
                name: &profile.name,
                properties: &properties,
            },
            PlayerAction::InitializeChat(None),
            PlayerAction::UpdateGameMode(VarInt(player.gamemode.load() as i32)),
            PlayerAction::UpdateListed(player.tab_list_listed.load(Ordering::Relaxed)),
            PlayerAction::UpdateLatency(VarInt(player.tab_list_latency.load(Ordering::Relaxed))),
            PlayerAction::UpdateDisplayName(tab_list_name.as_ref()),
            PlayerAction::UpdateListOrder(VarInt(player.tab_list_order.load(Ordering::Relaxed))),
            PlayerAction::UpdateHat(true),
        ];
        let entry = [pepo_protocol::java::client::play::Player {
            uuid: profile.id,
            actions: &actions,
        }];
        f(
            &CPlayerInfoUpdate::new(Self::TAB_LIST_ADD_FLAGS, &entry),
            &player.bedrock_player_list(),
        )
    }

    /// Publishes a player from another world -> tab list first, Java drops spawns without it.
    pub fn add_arriving_player(&self, player: &Arc<Player>) {
        let id = player.gameprofile.id;
        Self::with_player_list_entry(player, |java, bedrock| {
            self.broadcast_packet_except_editioned(&[id], java, bedrock);
        });
        for existing in self
            .players
            .load()
            .iter()
            .filter(|p| p.gameprofile.id != id)
        {
            Self::with_player_list_entry(existing, |java, bedrock| {
                player.client.try_enqueue_packet_editioned(java, bedrock);
            });
        }

        self.entity_tracker
            .add_entity(&(player.clone() as Arc<dyn EntityBase>), self);
    }

    /// Sends the centre chunk ahead of the teleport and records it as held.
    pub async fn send_center_chunk(&self, player: &Player) {
        let ClientPlatform::Java(java_client) = player.client.as_ref() else {
            return;
        };
        let center_chunk = player.get_entity().chunk_pos.load();
        let epoch = player.chunk_send_epoch.load(Ordering::Relaxed);
        let chunk = self
            .level
            .get_or_fetch_chunk(center_chunk, std::clone::Clone::clone)
            .await;
        // A cancelled `ChunkSend` keeps the chunk pending -> the batch path fires it again,
        // and parks it for a later retry if cancelled there too.
        if java_client
            .send_chunks(&[chunk])
            .await
            .sent
            .contains(&center_chunk)
        {
            let mut sender = player
                .chunk_sender
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            // A world change resets the sender under this lock, after bumping the epoch,
            // so the chunk of the old world is not recorded in the new world's sender
            if player.chunk_send_epoch.load(Ordering::Relaxed) == epoch {
                sender.mark_sent_out_of_band(center_chunk);
                drop(sender);
                // The entities of this chunk were not ready for the pairing at join (and the chunk is no part of a
                // batch that pairs): pair them now, else an entity that stands in the centre chunk and stays still
                // is never shown to the joiner (depending on whether its entity chunk arrived before this mark).
                if let Some(player) = self.get_player_by_uuid(player.gameprofile.id) {
                    self.entity_tracker
                        .update_player_chunks(&player, self, &[center_chunk]);
                }
            }
        }
    }

    /// Must only be called after the player's own `CLogin` packet has been sent.
    pub fn pair_new_player_with_tracked_entities(&self, player: &Arc<Player>) {
        self.entity_tracker
            .pair_new_player_with_tracked_entities(player, self);
    }

    /// Removes a player from the world and broadcasts a disconnect message if enabled.
    ///
    /// This function removes a player from the world based on their `Player` reference.
    /// It performs the following actions:
    ///
    /// 1. Removes the player from the `current_players` map using their UUID.
    /// 2. Broadcasts a `CRemovePlayerInfo` packet to all connected players to inform them about the player leaving.
    /// 3. Removes the player's entity from the world using its entity ID.
    /// 4. Optionally sends a disconnect message to all other players notifying them about the player leaving.
    ///
    /// # Arguments
    ///
    /// * `player`: A reference to the `Player` object to be removed.
    /// * `fire_event`: A boolean flag indicating whether to fire a `PlayerLeaveEvent` event.
    ///
    /// # Notes
    ///
    /// - This function assumes `broadcast_packet_expect` and `remove_entity` are defined elsewhere.
    /// - The disconnect message sending is currently optional. Consider making it a configurable option.
    pub async fn remove_player(
        &self,
        player: &Arc<Player>,
        fire_event: bool,
    ) -> Option<Arc<Player>> {
        let mut removed_player: Option<Arc<Player>> = None;

        self.players.rcu(|current_list| {
            let mut new_list = (**current_list).clone();
            removed_player = take_entry(&mut new_list, player);
            new_list
        });
        if let Some(ref player) = removed_player {
            self.entity_tracker
                .remove_entity(player.as_ref() as &dyn EntityBase, self);
            let uuid = player.gameprofile.id;
            let entity_id = player.entity_id();

            let bedrock_remove_player = CPlayerList {
                action: CPlayerList::ACTION_REMOVE,
                entries: vec![PlayerListEntry {
                    uuid,
                    entity_unique_id: VarLong(entity_id as i64),
                    username: player.gameprofile.name.clone(),
                    xuid: String::new(),
                    platform_chat_id: String::new(),
                    build_platform: BuildPlatform::Unknown,
                    skin: Skin::steve(),
                    is_teacher: false,
                    is_host: false,
                    is_sub_client: false,
                    player_color: [0, 0, 0, 0],
                }],
            };

            self.broadcast_editioned(&CRemovePlayerInfo::new(&[uuid]), &bedrock_remove_player);

            self.broadcast_editioned(
                &CRemoveEntities::new(&[entity_id.into()]),
                &CRemoveActor::new(VarLong(entity_id as i64)),
            );

            if fire_event {
                let msg_comp = TextComponent::translate_cross(
                    translation::java::MULTIPLAYER_PLAYER_LEFT,
                    translation::bedrock::MULTIPLAYER_PLAYER_LEFT,
                    [EntityBase::get_display_name(player.as_ref())],
                )
                .color_named(NamedColor::Yellow);
                let mut event = PlayerLeaveEvent::new(player.clone(), msg_comp);

                if let Some(server) = self.server.upgrade() {
                    server.plugin_manager.fire(&server, &mut event).await;

                    if !event.cancelled {
                        self.broadcast_system_message_all_worlds(&event.leave_message);
                        info!("{}", event.leave_message.to_pretty_console());
                    }
                }
            }
        }
        removed_player
    }

    #[expect(clippy::needless_pass_by_value)]
    pub fn spawn_entity_non_save(&self, entity: Arc<dyn EntityBase>) {
        let base_entity = entity.get_entity();
        if self.packet_phase.load(Ordering::Acquire) {
            base_entity.skip_next_tick.store(true, Ordering::Relaxed);
        }
        self.entity_tracker.add_entity(&entity, self);
        self.spawn_state.load().add_entity(self, entity.as_ref());

        self.entities.rcu(|current_entities| {
            let mut new_entities = (**current_entities).clone();
            new_entities.push(entity.clone());
            new_entities
        });
        self.record_tick_spawn(entity.get_entity().entity_id);
        self.add_pending_riders(&entity);
    }

    /// Records the sequential order of an entity spawned while an entity ticks.
    fn record_tick_spawn(&self, entity_id: i32) {
        if let Some(order) = order::next_entity_order() {
            self.tick_spawns
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push((order, entity_id));
        }
    }

    /// Moves entities spawned by islands into sequential order, which is their next tick order.
    fn order_tick_spawns(&self) {
        let mut spawns = std::mem::take(
            &mut *self
                .tick_spawns
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        );
        if spawns.len() < 2 {
            return;
        }
        spawns.sort_unstable();
        let rank: FxHashMap<i32, usize> = spawns
            .iter()
            .enumerate()
            .map(|(rank, (_, entity_id))| (*entity_id, rank))
            .collect();
        self.entities.rcu(|current_entities| {
            let (mut spawned, mut kept): (Vec<_>, Vec<_>) = current_entities
                .iter()
                .cloned()
                .partition(|entity| rank.contains_key(&entity.get_entity().entity_id));
            spawned.sort_by_key(|entity| rank[&entity.get_entity().entity_id]);
            kept.append(&mut spawned);
            kept
        });
    }

    /// Adds the riders a mob queued while being finalized (vanilla `addFreshEntityWithPassengers`).
    fn add_pending_riders(&self, vehicle: &Arc<dyn EntityBase>) {
        let Some(mob) = vehicle.get_mob() else {
            return;
        };
        if let Some(own_vehicle) = mob.get_mob_entity().take_pending_vehicle() {
            // Taken first so this mob mounts before the vehicle's other riders.
            let riders = own_vehicle
                .get_mob()
                .map(|vehicle| vehicle.get_mob_entity().take_pending_riders())
                .unwrap_or_default();
            // A jockey can mount a mob that is already in the world.
            if self
                .get_entity_by_id(own_vehicle.get_entity().entity_id)
                .is_none()
            {
                own_vehicle.init_data_tracker();
                self.add_entity_silent(own_vehicle.clone());
            }
            own_vehicle
                .get_entity()
                .add_passenger(own_vehicle.clone(), vehicle.clone());
            for rider in riders {
                rider.init_data_tracker();
                self.add_entity_silent(rider.clone());
                own_vehicle
                    .get_entity()
                    .add_passenger(own_vehicle.clone(), rider);
            }
        }
        for rider in mob.get_mob_entity().take_pending_riders() {
            rider.init_data_tracker();
            self.add_entity_silent(rider.clone());
            vehicle.get_entity().add_passenger(vehicle.clone(), rider);
        }
    }

    /// Returns `false` when a plugin cancels the [`EntitySpawnEvent`].
    ///
    /// [`EntitySpawnEvent`]: crate::plugin::api::events::entity::entity_spawn::EntitySpawnEvent
    pub fn spawn_entity(self: &Arc<Self>, entity: Arc<dyn EntityBase>) -> bool {
        let mut event = crate::plugin::api::events::entity::entity_spawn::EntitySpawnEvent::new(
            entity.get_entity().entity_id,
            entity.get_entity().entity_type.id.to_string(),
            entity.get_entity().pos.load(),
            self.clone(),
        );
        if let Some(server) = self.server.upgrade() {
            server.plugin_manager.fire_blocking(&server, &mut event);
        }
        if event.cancelled {
            return false;
        }

        entity.init_data_tracker();
        self.add_entity_silent(entity);
        true
    }

    /// Fires [`CreatureSpawnEvent`], then spawns the entity; `false` if either event is cancelled.
    ///
    /// [`CreatureSpawnEvent`]: crate::plugin::api::events::entity::creature_spawn::CreatureSpawnEvent
    pub fn spawn_creature(
        self: &Arc<Self>,
        entity: Arc<dyn EntityBase>,
        reason: crate::plugin::api::events::entity::creature_spawn::CreatureSpawnReason,
        player: Option<Arc<Player>>,
    ) -> bool {
        let base = entity.get_entity();
        let mut event = crate::plugin::api::events::entity::creature_spawn::CreatureSpawnEvent::new(
            base.entity_id,
            base.entity_type.resource_name.to_string(),
            base.pos.load(),
            self.clone(),
            reason,
            player,
        );
        if let Some(server) = self.server.upgrade() {
            server.plugin_manager.fire_blocking(&server, &mut event);
        }
        if event.cancelled {
            return false;
        }
        self.spawn_entity(entity)
    }

    #[expect(clippy::needless_pass_by_value)]
    pub fn add_entity_silent(&self, entity: Arc<dyn EntityBase>) {
        let base_entity = entity.get_entity();

        // Guard against duplicate entities with the same UUID.
        // This can happen when chunk entity data is loaded while the entity
        // already exists in the world (e.g. another player is still tracking it).
        let already_exists = self
            .entities
            .load()
            .iter()
            .any(|e| e.get_entity().entity_uuid == base_entity.entity_uuid);
        if already_exists {
            return;
        }

        // The entity stays live-only: it is written to its chunk's saved data on
        // unload (see `save_entities_by_chunk`), never at spawn, so it can't be both live and
        // serialized at once (which would double it on the next reload).
        self.spawn_state.load().add_entity(self, entity.as_ref());
        self.entity_tracker.add_entity(&entity, self);

        self.entities.rcu(|current_entities| {
            let mut new_entities = (**current_entities).clone();
            new_entities.push(entity.clone());
            new_entities
        });
        self.record_tick_spawn(entity.get_entity().entity_id);
        self.add_pending_riders(&entity);
        if let Some(mob) = entity.get_mob() {
            mob.on_added_to_world();
        }
    }

    pub fn remove_entity(&self, entity: &dyn EntityBase) {
        // Entity::remove passes its base projection; retain the registered living owner.
        let registered = self.get_entity_by_id(entity.get_entity().entity_id);
        let entity = registered.as_deref().unwrap_or(entity);
        let base_entity = entity.get_entity();
        if base_entity
            .removal_reason
            .compare_exchange(None, Some(RemovalReason::Discarded))
            .is_err()
        {
            return;
        }
        entity.on_remove(RemovalReason::Discarded);
        base_entity.removed.store(true, Ordering::Release);

        if let Some(vehicle) = base_entity.get_vehicle() {
            vehicle
                .get_entity()
                .remove_passenger_on_disconnect(base_entity.entity_id);
        }
        let passengers = base_entity
            .passengers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        for passenger in passengers {
            // Vanilla `Entity.ejectPassengers` -> `stopRiding` only unlinks: a mob keeps its seat position (and falls from
            // there) and the removed vehicle sends no passenger list; only players get the dismount search.
            if passenger.get_player().is_some() {
                base_entity.remove_passenger(passenger.get_entity().entity_id);
            } else {
                base_entity.remove_passenger_before_teleport(passenger.get_entity().entity_id);
            }
        }

        self.spawn_state.load().remove_entity(self, entity);
        self.entity_tracker.remove_entity(entity, self);
        self.entities.rcu(|current_entities| {
            let mut new_entities = (**current_entities).clone();
            new_entities.retain(|e| e.get_entity().entity_uuid != base_entity.entity_uuid);
            new_entities
        });
        if let Some(mob) = entity.get_mob() {
            mob.get_mob_entity().finish_removal(mob);
        }
    }

    pub async fn remove_entities_in_chunks(
        &self,
        chunks: impl IntoIterator<Item = impl std::borrow::Borrow<Vector2<i32>>>,
    ) {
        let chunks_set: FxHashSet<_> = chunks.into_iter().map(|c| *c.borrow()).collect();
        if chunks_set.is_empty() {
            return;
        }
        let mut entities_to_remove = Vec::new();

        self.entities.rcu(|current_entities| {
            entities_to_remove.clear();
            let mut new_entities = (**current_entities).clone();
            new_entities.retain(|entity| {
                let pos = saved_chunk_pos(entity.as_ref());
                if chunks_set.contains(&pos) {
                    entities_to_remove.push(entity.clone());
                    false
                } else {
                    true
                }
            });
            new_entities
        });

        self.save_entities_by_chunk(&entities_to_remove, chunks_set.iter().copied())
            .await;

        for entity in entities_to_remove {
            let base = entity.get_entity();
            if base
                .removal_reason
                .compare_exchange(None, Some(RemovalReason::UnloadedToChunk))
                .is_ok()
            {
                base.removed.store(true, Ordering::Release);
            }
            self.entity_tracker.remove_entity(entity.as_ref(), self);
            self.spawn_state.load().remove_entity(self, entity.as_ref());
            if let Some(mob) = entity.get_mob() {
                mob.get_mob_entity().finish_removal(mob);
            }
        }

        for chunk_pos in &chunks_set {
            self.save_block_entities(*chunk_pos);
            self.game_event_block_listeners.remove(chunk_pos);
            if let Some((_, removed)) = self.block_entities.remove(chunk_pos) {
                for pos in removed.keys() {
                    self.block_entity_order.remove(pos);
                }
            }
        }
    }

    pub(crate) fn set_block_breaking(
        &self,
        from: &Entity,
        location: BlockPos,
        progress: BlockBreakingProgress,
    ) {
        let (stage, bedrock_event) = match progress {
            BlockBreakingProgress::Start { stage, speed } => (
                stage,
                Some((
                    LevelEvent::BlockStartBreak,
                    bedrock_block_breaking_rate(speed),
                )),
            ),
            BlockBreakingProgress::Update { stage, speed } => (
                stage,
                speed.map(|speed| {
                    (
                        LevelEvent::BlockUpdateBreak,
                        bedrock_block_breaking_rate(speed),
                    )
                }),
            ),
            BlockBreakingProgress::Stop => (-1, Some((LevelEvent::BlockStopBreak, 0))),
        };
        let je_packet = CSetBlockDestroyStage::new(from.entity_id.into(), location, stage as i8);

        if let Some((event_id, data)) = bedrock_event {
            let be_packet = CLevelEvent {
                event_id: VarInt(event_id as i32),
                position: Vector3::new(
                    location.0.x as f32,
                    location.0.y as f32,
                    location.0.z as f32,
                ),
                data: VarInt(data),
            };

            if let Some(player) = self.get_player_by_uuid(from.entity_uuid)
                && let ClientPlatform::Bedrock(client) = player.client.as_ref()
                && let Ok(packet_data) = client.serialize_packet(&be_packet)
            {
                client.try_enqueue_packet(packet_data);
            }

            self.broadcast_near_editioned(
                location.0.to_f64(),
                32.0,
                Some(from.entity_uuid),
                &je_packet,
                &be_packet,
            );
        } else {
            let players = self.players.load();
            let origin = location.0.to_f64();
            let near = players.iter().filter(|p| {
                p.entity_id() != from.entity_id
                    && p.position().squared_distance_to_vec(&origin) < 32.0 * 32.0
            });
            Self::broadcast_java_grouped(
                &je_packet,
                Self::collect_java_recipients_by_version(near),
            );
        }
    }

    pub fn set_block_state(
        self: &Arc<Self>,
        position: &BlockPos,
        block_state_id: BlockStateId,
        flags: BlockFlags,
    ) -> BlockStateId {
        if !self.is_in_build_limit(*position) {
            return Block::AIR.default_state.id;
        }
        let replaced_block_state_id = self
            .write_block_state_if(position, block_state_id, |_| true)
            .unwrap_or(Block::AIR.default_state.id);
        self.on_block_state_set(position, replaced_block_state_id, block_state_id, flags)
    }

    /// `set_block_state`, but only when `condition` accepts the current state. The check and
    /// the write are atomic, so a block another task placed in between is never overwritten.
    /// Returns the replaced state, or `None` when nothing was written.
    pub fn set_block_state_if(
        self: &Arc<Self>,
        position: &BlockPos,
        block_state_id: BlockStateId,
        flags: BlockFlags,
        condition: impl Fn(BlockStateId) -> bool,
    ) -> Option<BlockStateId> {
        if !self.is_in_build_limit(*position) {
            return None;
        }
        let replaced_block_state_id =
            self.write_block_state_if(position, block_state_id, condition)?;
        Some(self.on_block_state_set(position, replaced_block_state_id, block_state_id, flags))
    }

    /// Writes the state into the loaded chunk
    fn write_block_state_if(
        &self,
        position: &BlockPos,
        block_state_id: BlockStateId,
        condition: impl Fn(BlockStateId) -> bool,
    ) -> Option<BlockStateId> {
        let (chunk_coordinate, relative) = position.chunk_and_chunk_relative_position();
        self.level
            .read_chunk_sync(&chunk_coordinate, |chunk| {
                let replaced_block_state_id = chunk.set_block_absolute_y_if(
                    relative.x as usize,
                    relative.y,
                    relative.z as usize,
                    block_state_id,
                    &condition,
                )?;
                // Mark chunk dirty if it isn't already
                if replaced_block_state_id != block_state_id && !chunk.is_dirty() {
                    chunk.mark_dirty(true);
                }
                Some(replaced_block_state_id)
            })
            .flatten()
    }

    /// Everything `set_block_state` does after the chunk write: callbacks, neighbour updates,
    /// client sync, POI and lighting.
    pub(crate) fn update_poi(
        &self,
        position: &BlockPos,
        old_state_id: BlockStateId,
        new_state_id: BlockStateId,
    ) {
        let old = PoiType::from_state_id(old_state_id.as_u16());
        let new = PoiType::from_state_id(new_state_id.as_u16());
        if old == new {
            return;
        }
        let mut poi = self
            .portal_poi
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if old.is_some() {
            poi.remove(position);
        }
        if let Some(poi_type) = new {
            poi.add_poi(*position, poi_type);
        }
    }

    /// Vanilla `ServerLevel.updateNeighboursOnBlockSet`: after a command wrote a block with flag 2 only, a replaced block
    /// runs its removal side effects (`affectNeighborsAfterRemoval`), then the neighbours of the position are updated.
    pub(crate) fn update_neighbours_on_block_set(
        self: &Arc<Self>,
        position: &BlockPos,
        old_state_id: BlockStateId,
    ) {
        let (current_block, current_state_id) = {
            let id = self.get_block_state_id(position);
            (Block::from_state_id(id), id)
        };
        let old_block = Block::from_state_id(old_state_id);
        if old_block != current_block {
            self.block_registry
                .on_state_replaced(self, old_block, position, old_state_id, false);
        }
        self.update_neighbors_at(position, current_block, None);
        if current_state_id.has_analog_output_signal() {
            self.update_neighbour_for_output_signal(position, current_block);
        }
    }

    fn on_block_state_set(
        self: &Arc<Self>,
        position: &BlockPos,
        replaced_block_state_id: BlockStateId,
        block_state_id: BlockStateId,
        flags: BlockFlags,
    ) -> BlockStateId {
        if !flags.contains(BlockFlags::FORCE_STATE) && replaced_block_state_id == block_state_id {
            return block_state_id;
        }

        let old_block = Block::from_state_id(replaced_block_state_id);
        let new_block = Block::from_state_id(block_state_id);
        let is_new_block = old_block != new_block;
        let block_moved = flags.contains(BlockFlags::MOVED);

        if is_new_block
            && old_block.default_state.block_entity_type != u16::MAX
            && old_block.default_state.block_entity_type
                != new_block.default_state.block_entity_type
            && let Some(entity) = self.get_block_entity(position)
        {
            if !flags.contains(BlockFlags::SKIP_BLOCK_ENTITY_REPLACED_CALLBACK) {
                entity.on_block_replaced(self, position);
            }
            self.remove_block_entity(position);
        }

        if is_new_block && (flags.contains(BlockFlags::NOTIFY_NEIGHBORS) || block_moved) {
            self.block_registry.on_state_replaced(
                self,
                old_block,
                position,
                replaced_block_state_id,
                block_moved,
            );
        }

        if !flags.contains(BlockFlags::SKIP_BLOCK_ADDED_CALLBACK) && is_new_block {
            self.on_block_placed(
                position,
                new_block,
                block_state_id,
                replaced_block_state_id,
                block_moved,
            );
        } else if !flags.contains(BlockFlags::SKIP_BLOCK_ADDED_CALLBACK)
            && new_block.id == Block::FIRE.id
        {
            // vanilla `FireBlock.onPlace` also runs for age/shape changes of an existing fire and draws
            // `getFireTickDelay(level.random)` for its scheduleTick (deduplicated).
            self.on_block_placed(
                position,
                new_block,
                block_state_id,
                replaced_block_state_id,
                block_moved,
            );
        } else if !flags.contains(BlockFlags::SKIP_BLOCK_ADDED_CALLBACK)
            && (new_block.id == Block::WATER.id || new_block.id == Block::LAVA.id)
        {
            // Vanilla `LevelChunk.setBlockState` runs `onPlace` for every state change, so a liquid whose level
            // changes (same block) still schedules its own fluid tick before the neighbour updates run.
            let new_fluid = self.get_fluid(position);
            self.block_registry.on_placed_fluid(
                self,
                new_fluid,
                block_state_id,
                position,
                replaced_block_state_id,
                block_moved,
            );
        }

        // Level.java setBlock
        if self.get_block_state_id(position) == block_state_id {
            if flags.contains(BlockFlags::NOTIFY_LISTENERS) {
                self.send_block_updated(position, replaced_block_state_id, block_state_id);
            }

            if flags.contains(BlockFlags::NOTIFY_NEIGHBORS) {
                self.update_neighbors_at(position, old_block, None);
                if block_state_id.has_analog_output_signal() {
                    self.update_neighbour_for_output_signal(position, new_block);
                }
            }

            // Vanilla only skips shape updates for flag 16 (`UPDATE_KNOWN_SHAPE`); the piston flag 64 does not.
            if !flags.intersects(BlockFlags::UPDATE_KNOWN_SHAPE) {
                self.update_shapes_after_set(
                    position,
                    old_block,
                    replaced_block_state_id,
                    new_block,
                    block_state_id,
                    flags,
                );
            }

            self.update_poi(position, replaced_block_state_id, block_state_id);
        }

        let old_state = replaced_block_state_id.to_state();
        let new_state = block_state_id.to_state();
        if pepo_world::lighting::LightEngine::has_different_light_properties(old_state, new_state) {
            self.level
                .light_engine
                .defer_lighting_at(*position, old_state, new_state);
        }

        replaced_block_state_id
    }

    /// The shape-update half of vanilla `Level.setBlock` (`oldState.updateIndirectNeighbourShapes`,
    /// `newState.updateNeighbourShapes`, `newState.updateIndirectNeighbourShapes`).
    pub(crate) fn update_shapes_after_set(
        self: &Arc<Self>,
        position: &BlockPos,
        old_block: &Block,
        old_state_id: BlockStateId,
        new_block: &Block,
        new_state_id: BlockStateId,
        flags: BlockFlags,
    ) {
        let mut neighbour_update_flags = flags;
        neighbour_update_flags.remove(BlockFlags::NOTIFY_NEIGHBORS);
        neighbour_update_flags.remove(BlockFlags::SKIP_DROPS);
        self.block_registry.prepare(
            self,
            position,
            old_block,
            old_state_id,
            neighbour_update_flags,
        );
        self.block_registry
            .update_neighbors(self, position, neighbour_update_flags);
        self.block_registry.prepare(
            self,
            position,
            new_block,
            new_state_id,
            neighbour_update_flags,
        );
    }

    /// Runs the placed callbacks for a block and its fluid, like vanilla `BlockState.onPlace`.
    pub(crate) fn on_block_placed(
        self: &Arc<Self>,
        position: &BlockPos,
        new_block: &Block,
        block_state_id: BlockStateId,
        replaced_block_state_id: BlockStateId,
        moved: bool,
    ) {
        self.block_registry.on_placed(
            self,
            new_block,
            block_state_id,
            position,
            replaced_block_state_id,
            moved,
        );
        // Vanilla only `LiquidBlock.onPlace` schedules a fluid tick; blocks that merely hold a fluid (waterlogged
        // blocks, kelp, seagrass) schedule it in their own `updateShape`.
        if new_block.id == Block::WATER.id || new_block.id == Block::LAVA.id {
            let new_fluid = self.get_fluid(position);
            self.block_registry.on_placed_fluid(
                self,
                new_fluid,
                block_state_id,
                position,
                replaced_block_state_id,
                moved,
            );
        }
    }

    /// 26.4: a straw bed plays no break sound.
    fn destroy_particles_event(block: &Block) -> WorldEvent {
        if block == &Block::STRAW_BED {
            WorldEvent::ParticlesDestroyBlock
        } else {
            WorldEvent::ParticlesAndSoundDestroyBlock
        }
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one flat sequence that follows vanilla's source"
    )]
    pub fn break_block(
        self: &Arc<Self>,
        position: &BlockPos,
        cause: Option<&Arc<Player>>,
        flags: BlockFlags,
    ) -> Option<BlockStateId> {
        if let Some(player) = cause
            && self.is_in_spawn_protection(player, position)
        {
            crate::net::java::play::send_spawn_protection_message(player, position);
            return None;
        }

        let (broken_block, broken_block_state) = self.get_block_and_state(position);
        if broken_block_state.is_air() {
            return None;
        }

        let mut flags = flags;
        if flags.contains(BlockFlags::SKIP_DROPS)
            && cause.is_some_and(|p| p.gamemode.load() == pepo_util::GameMode::Creative)
            && self
                .get_block_entity(position)
                .is_some_and(|entity| entity.drops_for_creative_player())
        {
            flags.remove(BlockFlags::SKIP_DROPS);
        }

        let mut event = BlockBreakEvent::new(
            cause.cloned(),
            broken_block,
            *position,
            0,
            !flags.contains(BlockFlags::SKIP_DROPS),
        );
        if let Some(server) = self.server.upgrade() {
            server.plugin_manager.fire_blocking(&server, &mut event);
        }
        if event.cancelled {
            return None;
        }

        // vanilla `CreakingHeartBlock.playerWillDestroy`: the heart's creaking dies with the player as the source
        if cause.is_some()
            && broken_block.id == Block::CREAKING_HEART.id
            && let Some(heart) = self.get_block_entity(position)
            && let Some(heart) = heart
                .as_any()
                .downcast_ref::<crate::block::entities::creaking_heart::CreakingHeartBlockEntity>(
            )
        {
            heart.remove_protector(
                self,
                crate::block::entities::creaking_heart::ProtectorRemoval::Killed,
            );
        }

        // vanilla `TripWireBlock.playerWillDestroy`: before the wire leaves the world
        if let Some(player) = cause
            && broken_block.id == Block::TRIPWIRE.id
        {
            crate::block::blocks::redstone::tripwire::TripwireBlock::player_will_destroy(
                self,
                player,
                position,
                broken_block_state.id,
            );
        }

        // vanilla `Block.playerWillDestroy`; it may change the state the loot table reads (decorated pot `cracked`)
        if let Some(player) = cause
            && let Some(server) = self.server.upgrade()
        {
            self.block_registry.player_will_destroy(
                self,
                broken_block,
                player,
                position,
                &server,
                broken_block_state,
            );
        }
        let broken_block_state = self.get_block_state(position);

        if event.drop {
            flags.remove(BlockFlags::SKIP_DROPS);
        } else {
            flags.insert(BlockFlags::SKIP_DROPS);
        }

        if !flags.contains(BlockFlags::SKIP_DROPS) {
            let tool = cause.as_ref().and_then(|p| {
                let item = p.inventory().held_item();
                if item.is_empty() { None } else { Some(item) }
            });
            let params = crate::world::loot::LootContextParameters {
                world: Some(self),
                tool,
                block_state: Some(broken_block_state),
                position: Some(position.to_f64()),
                killed_by_player: Some(cause.is_some()),
                // vanilla `LootContextParams.THIS_ENTITY` is the breaking player (`blocks/snow.json` requires it)
                this_entity: cause.map(|player| player.as_ref() as &dyn EntityBase),
                ..Default::default()
            };
            crate::block::drop_loot(self, broken_block, position, true, &params);
        }

        let new_state_id = if self.get_fluid(position).matches_type(&Fluid::WATER) {
            Block::WATER.default_state.id
        } else {
            Block::AIR.default_state.id
        };

        let broken_state_id = self.set_block_state(position, new_state_id, flags);
        let broken_block = Block::from_state_id(broken_state_id);
        // 26.4: fire breaks with particles like any other block
        if !broken_block.is_air() && broken_state_id != new_state_id {
            let je_packet = CWorldEvent::new(
                if cause.is_some() {
                    WorldEvent::ParticlesAndSoundDestroyBlock
                } else {
                    Self::destroy_particles_event(broken_block)
                } as i32,
                *position,
                broken_state_id.as_u16().into(),
                false,
            );
            let be_packet = CLevelEvent {
                event_id: VarInt(LevelEvent::ParticlesDestroyBlock as i32),
                position: position.to_centered_f64().to_f32_lossy(),
                data: VarInt(BlockState::to_be_network_id(broken_state_id) as i32),
            };
            // Java predicts its own break effect; Bedrock needs the server event.
            if let Some(player) = cause
                && let ClientPlatform::Bedrock(client) = player.client.as_ref()
            {
                client.try_enqueue_client_packet(&be_packet);
            }
            let except = cause.map(|player| player.get_entity().entity_uuid);
            self.broadcast_level_event_editioned(*position, except, &je_packet, &be_packet);
        }

        Some(broken_state_id)
    }

    #[must_use]
    pub fn get_block_drops(
        self: &Arc<Self>,
        position: &BlockPos,
        tool: Option<ItemStack>,
        entity: Option<&dyn EntityBase>,
    ) -> Vec<ItemStack> {
        let (block, state) = self.get_block_and_state(position);
        if state.is_air() {
            return Vec::new();
        }
        if state.tool_required()
            && !tool
                .as_ref()
                .is_some_and(|stack| stack.is_correct_for_drops(block))
        {
            return Vec::new();
        }
        let Some(loot_table) = block.loot_table.and_then(|key| self.get_loot_table(key)) else {
            return Vec::new();
        };
        let params = crate::world::loot::LootContextParameters {
            world: Some(self),
            tool: Some(tool.unwrap_or_else(|| ItemStack::EMPTY.clone())),
            block_state: Some(state),
            position: Some(position.to_f64()),
            this_entity: entity,
            ..Default::default()
        };
        let mut items = crate::world::loot::generate_loot_from_handle(&loot_table, 0, &params);
        if !items.is_empty()
            && let Some(block_entity) = self.get_block_entity(position)
        {
            for stack in &mut items {
                if Block::from_item_id(stack.item.id) == Some(block) {
                    block_entity.collect_item_components(stack);
                }
            }
        }
        items
    }

    pub fn break_block_naturally(
        self: &Arc<Self>,
        position: &BlockPos,
        tool: Option<ItemStack>,
        trigger_effect: bool,
        mut flags: BlockFlags,
    ) -> bool {
        let (broken_block, broken_block_state) = self.get_block_and_state(position);
        if broken_block_state.is_air() {
            return false;
        }

        let can_harvest = !broken_block_state.tool_required()
            || tool
                .as_ref()
                .is_none_or(|stack| stack.is_correct_for_drops(broken_block));

        if !flags.contains(BlockFlags::SKIP_DROPS) && can_harvest {
            let params = crate::world::loot::LootContextParameters {
                world: Some(self),
                tool: tool.filter(|item| !item.is_empty()),
                block_state: Some(broken_block_state),
                position: Some(position.to_f64()),
                ..Default::default()
            };
            crate::block::drop_loot(self, broken_block, position, true, &params);
        }

        flags.insert(BlockFlags::SKIP_DROPS);
        let new_state_id = if self.get_fluid(position).matches_type(&Fluid::WATER) {
            Block::WATER.default_state.id
        } else {
            Block::AIR.default_state.id
        };

        let broken_state_id = self.set_block_state(position, new_state_id, flags);
        let broken_block = Block::from_state_id(broken_state_id);
        if trigger_effect && !broken_block.is_air() && broken_state_id != new_state_id {
            let je_packet = CWorldEvent::new(
                Self::destroy_particles_event(broken_block) as i32,
                *position,
                broken_state_id.as_u16().into(),
                false,
            );
            let be_packet = CLevelEvent {
                event_id: VarInt(LevelEvent::ParticlesDestroyBlock as i32),
                position: position.to_centered_f64().to_f32_lossy(),
                data: VarInt(BlockState::to_be_network_id(broken_state_id) as i32),
            };
            self.broadcast_level_event_editioned(*position, None, &je_packet, &be_packet);
        }

        broken_state_id != new_state_id || !broken_block.is_air()
    }

    /// Vanilla `Level.destroyBlock`'s `levelEvent(2001, pos, stateId)` (break particles and sound), sent before the
    /// block goes, fire included since 26.4. Callers that break blocks without a client doing it itself use this.
    pub fn broadcast_destroy_block_effect(&self, position: &BlockPos, state_id: BlockStateId) {
        let block = Block::from_state_id(state_id);
        if block.is_air() {
            return;
        }
        let je_packet = CWorldEvent::new(
            WorldEvent::ParticlesAndSoundDestroyBlock as i32,
            *position,
            state_id.as_u16().into(),
            false,
        );
        let be_packet = CLevelEvent {
            event_id: VarInt(LevelEvent::ParticlesDestroyBlock as i32),
            position: position.to_centered_f64().to_f32_lossy(),
            data: VarInt(BlockState::to_be_network_id(state_id) as i32),
        };
        self.broadcast_level_event_editioned(*position, None, &je_packet, &be_packet);
    }

    #[must_use]
    pub const fn environment_attributes(&self) -> EnvironmentAttributes<'_> {
        EnvironmentAttributes::new(self)
    }

    #[must_use]
    pub fn get_sky_darken(&self) -> i32 {
        let sky_light_level = self.environment_attributes().get_dimension_value_f32(
            pepo_data::environment_attribute::EnvironmentAttribute::GameplaySkyLightLevel,
        );
        (15.0 - sky_light_level).clamp(0.0, 15.0) as i32
    }

    #[must_use]
    pub fn is_bright_outside(&self) -> bool {
        !self.dimension.has_fixed_time && self.get_sky_darken() < 4
    }

    #[must_use]
    pub fn is_dark_outside(&self) -> bool {
        !self.dimension.has_fixed_time && !self.is_bright_outside()
    }

    /// Checks if daylight burns undead monsters (`EnvironmentAttributes.MONSTERS_BURN`).
    #[must_use]
    pub fn monsters_burn(&self, pos: &BlockPos) -> bool {
        self.environment_attributes().get_value_bool(
            pepo_data::environment_attribute::EnvironmentAttribute::GameplayMonstersBurn,
            pos,
        )
    }

    /// Checks if water evaporates here (`EnvironmentAttributes.WATER_EVAPORATES`).
    #[must_use]
    pub fn water_evaporates(&self, pos: &BlockPos) -> bool {
        self.environment_attributes().get_value_bool(
            pepo_data::environment_attribute::EnvironmentAttribute::GameplayWaterEvaporates,
            pos,
        )
    }

    /// Checks if bees should stay inside beehives/nests (`EnvironmentAttributes.BEES_STAY_IN_HIVE`).
    #[must_use]
    pub fn bees_stay_in_hive(&self, pos: &BlockPos) -> bool {
        self.environment_attributes().get_value_bool(
            pepo_data::environment_attribute::EnvironmentAttribute::GameplayBeesStayInHive,
            pos,
        )
    }

    /// Checks if a creaking heart is active (`EnvironmentAttributes.CREAKING_ACTIVE`).
    #[must_use]
    pub fn creaking_active(&self, pos: &BlockPos) -> bool {
        self.environment_attributes().get_value_bool(
            pepo_data::environment_attribute::EnvironmentAttribute::GameplayCreakingActive,
            pos,
        )
    }

    /// Checks if an eyeblossom flower should be open (`EnvironmentAttributes.EYEBLOSSOM_OPEN`).
    #[must_use]
    pub fn eyeblossom_open(&self, pos: &BlockPos) -> Option<bool> {
        self.environment_attributes().get_value_tri_state(
            pepo_data::environment_attribute::EnvironmentAttribute::GameplayEyeblossomOpen,
            pos,
        )
    }

    #[must_use]
    pub fn get_effective_sky_brightness(&self, pos: &BlockPos) -> i32 {
        self.effective_sky_brightness_from(self.get_sky_light_level(pos))
    }

    fn effective_sky_brightness_from(&self, sky_light: u8) -> i32 {
        i32::from(sky_light) - self.get_sky_darken()
    }

    #[must_use]
    pub fn get_sun_angle(&self, pos: &BlockPos) -> f32 {
        let sun_angle_deg = self.environment_attributes().get_value_f32(
            pepo_data::environment_attribute::EnvironmentAttribute::VisualSunAngle,
            pos,
        );
        sun_angle_deg * (std::f32::consts::PI / 180.0)
    }

    #[must_use]
    pub fn get_moon_phase(&self) -> MoonPhase {
        self.environment_attributes()
            .get_dimension_value_moon_phase()
    }

    #[must_use]
    pub fn get_moon_brightness(&self, pos: &BlockPos) -> f32 {
        let moon_phase = self.environment_attributes().get_value_moon_phase(pos);
        MOON_BRIGHTNESS_PER_PHASE[usize::from(moon_phase.index())]
    }

    #[must_use]
    pub fn can_pillager_patrol_spawn(&self, pos: &BlockPos) -> bool {
        self.environment_attributes().get_value_bool(
            pepo_data::environment_attribute::EnvironmentAttribute::GameplayCanPillagerPatrolSpawn,
            pos,
        )
    }

    #[must_use]
    pub fn surface_slime_spawn_chance(&self, pos: &BlockPos) -> f32 {
        self.environment_attributes().get_value_f32(
            pepo_data::environment_attribute::EnvironmentAttribute::GameplaySurfaceSlimeSpawnChance,
            pos,
        )
    }

    #[must_use]
    pub fn villager_activity(&self, pos: &BlockPos, baby: bool) -> Activity {
        self.environment_attributes().get_value_activity(baby, pos)
    }

    pub fn get_raw_brightness(&self, pos: &BlockPos, sky_darken: u8) -> u8 {
        let sky_light = self.get_sky_light_level(pos).saturating_sub(sky_darken);
        let block_light = self.get_block_light_level(pos).unwrap_or(0);
        sky_light.max(block_light)
    }

    pub fn get_max_local_raw_brightness(&self, pos: &BlockPos) -> u8 {
        self.get_raw_brightness(pos, self.get_sky_darken() as u8)
    }

    /// local brightness through the dimension curve.
    #[must_use]
    pub fn get_light_level_dependent_magic_value(&self, pos: &BlockPos) -> f32 {
        self.light_level_dependent_magic_value_with_sky(pos, self.get_sky_light_level(pos))
    }

    #[must_use]
    pub fn get_pathfinding_cost_from_light_levels(&self, pos: &BlockPos) -> f32 {
        self.get_light_level_dependent_magic_value(pos) - 0.5
    }

    /// [`Self::get_light_level_dependent_magic_value`] for a sky light the caller already read.
    #[must_use]
    pub fn light_level_dependent_magic_value_with_sky(&self, pos: &BlockPos, sky_light: u8) -> f32 {
        let sky_light = sky_light.saturating_sub(self.get_sky_darken() as u8);
        let block_light = self.get_block_light_level(pos).unwrap_or(0);
        brightness::light_level_curve(sky_light.max(block_light), self.dimension.ambient_light)
    }

    pub fn get_block_light_level(&self, position: &BlockPos) -> Option<u8> {
        self.level
            .light_engine
            .get_block_light_level(&self.level, position)
    }

    pub fn get_sky_light_level(&self, position: &BlockPos) -> u8 {
        self.level
            .light_engine
            .get_sky_light_level(&self.level, position)
    }

    #[must_use]
    pub fn can_see_sky(&self, position: &BlockPos) -> bool {
        self.is_within_build_height(position)
            && self.get_sky_light_level(position) >= MAX_LIGHT_LEVEL
    }

    /// `LevelReader.canSeeSkyFromBelowWater`: below sea level the sky is visible when the sea-level block sees the sky
    /// and every block between is transparent to light or liquid.
    #[must_use]
    pub fn can_see_sky_from_below_water(&self, position: &BlockPos) -> bool {
        if position.0.y >= self.sea_level {
            return self.can_see_sky(position);
        }
        let mut pos = BlockPos::new(position.0.x, self.sea_level, position.0.z);
        if !self.can_see_sky(&pos) {
            return false;
        }
        pos = pos.down();
        while pos.0.y > position.0.y {
            let state = self.get_block_state(&pos);
            if state.opacity > 0 && !state.is_liquid_block() {
                return false;
            }
            pos = pos.down();
        }
        true
    }

    /// [`Self::can_see_sky`] for a sky light the caller already read.
    #[must_use]
    pub const fn can_see_sky_with_light(&self, position: &BlockPos, sky_light: u8) -> bool {
        self.is_within_build_height(position) && sky_light >= MAX_LIGHT_LEVEL
    }

    const fn is_within_build_height(&self, position: &BlockPos) -> bool {
        position.0.y >= self.dimension.min_y
            && position.0.y < self.dimension.min_y + self.dimension.height
    }

    pub fn set_block_light_level(&self, position: &BlockPos, light_level: u8) {
        let _ = self
            .level
            .light_engine
            .set_block_light_level(&self.level, position, light_level);
    }

    pub fn set_sky_light_level(&self, position: &BlockPos, light_level: u8) {
        let _ = self
            .level
            .light_engine
            .set_sky_light_level(&self.level, position, light_level);
    }

    /// Vanilla `BiomeManager.getBiome`: the fuzzy zoom picks one of the eight surrounding biome cells.
    pub fn get_biome(&self, position: &BlockPos) -> &'static Biome {
        // 26.4 reads the biome stored for the block; only a chunk that never got block resolution biomes is zoomed
        if let Some(id) = self
            .level
            .loaded_chunks
            .get(&Vector2::new(position.0.x >> 4, position.0.z >> 4))
            .and_then(|chunk| {
                chunk.section.get_block_biome_absolute_y(
                    (position.0.x & 15) as usize,
                    position.0.y,
                    (position.0.z & 15) as usize,
                )
            })
        {
            return Biome::from_id(id).unwrap_or(&Biome::PLAINS);
        }
        let seed = *self
            .biome_zoom_seed
            .get_or_init(|| pepo_world::biome::hash_seed(self.level.seed.0));
        let cell = pepo_world::generation::biome::get_biome_blend(
            self.dimension.min_y as i16,
            self.dimension.height as u16,
            seed,
            position.0.x,
            position.0.y,
            position.0.z,
        );
        let chunk_pos = Vector2::new(cell.x >> 2, cell.z >> 2);
        if let Some(chunk) = self.level.loaded_chunks.get(&chunk_pos) {
            let id = chunk
                .section
                .get_rough_biome_absolute_y(
                    ((cell.x & 3) * 4) as usize,
                    cell.y * 4,
                    ((cell.z & 3) * 4) as usize,
                )
                .unwrap_or(0);
            Biome::from_id(id).unwrap_or(&Biome::PLAINS)
        } else {
            // vanilla `LevelReader.getNoiseBiome`: the generator's biome where the chunk is not loaded (the zoom can
            // pick a cell of an unloaded neighbour chunk)
            pepo_world::generation::generator::biome_finder::uncached_noise_biome(
                &self.level.world_gen.load(),
                cell.x,
                cell.y,
                cell.z,
            )
            .unwrap_or(&Biome::PLAINS)
        }
    }

    /// `true` while the players' inbound packets are handled: vanilla does that before the level tick, here it runs after it, so
    /// game-time based deadlines set by a packet (a block entity's `gameTime + n`) are one tick late unless they subtract one.
    #[must_use]
    pub fn in_packet_phase(&self) -> bool {
        self.packet_phase.load(Ordering::Acquire)
    }

    pub fn schedule_block_tick(
        &self,
        block: &Block,
        block_pos: BlockPos,
        delay: u8,
        priority: TickPriority,
    ) {
        // Vanilla handles the packets before the level tick (the scheduled ticks of that tick are already done
        // when they run here), so a tick a packet schedules with delay d fires d - 1 ticks later, not d.
        let delay = if delay > 1 && self.packet_phase.load(Ordering::Acquire) {
            delay - 1
        } else {
            delay
        };
        self.level
            .schedule_block_tick(block, block_pos, delay, priority);
    }

    /// `schedule_block_tick` for delays beyond a `u8` (sniffer egg stages are thousands of ticks away).
    pub fn schedule_block_tick_long(
        &self,
        block: &Block,
        block_pos: BlockPos,
        delay: u32,
        priority: TickPriority,
    ) {
        let delay = if delay > 1 && self.packet_phase.load(Ordering::Acquire) {
            delay - 1
        } else {
            delay
        };
        self.level
            .schedule_block_tick_long(block, block_pos, delay, priority);
    }

    pub fn schedule_fluid_tick(
        &self,
        fluid: &Fluid,
        block_pos: BlockPos,
        delay: u8,
        priority: TickPriority,
    ) {
        // Same packet-phase rule as `schedule_block_tick` (B16: a bucket-placed source spread one tick late).
        let delay = if delay > 1 && self.packet_phase.load(Ordering::Acquire) {
            delay - 1
        } else {
            delay
        };
        self.level
            .schedule_fluid_tick(Self::canonical_fluid(fluid), block_pos, delay, priority);
    }

    /// Vanilla keys a scheduled fluid tick by the fluid type of the cell (`fluidState.getType()`), so a tick scheduled by a waterlogged
    /// block and one scheduled by the water block itself are the same tick. Pepo runs a tick for every fluid of the same family, so
    /// both spellings are folded into one entry (two entries ran a source twice in one tick).
    fn canonical_fluid(fluid: &Fluid) -> &Fluid {
        if fluid.matches_type(&Fluid::WATER) {
            &Fluid::WATER
        } else if fluid.matches_type(&Fluid::LAVA) {
            &Fluid::LAVA
        } else {
            fluid
        }
    }

    pub fn is_block_tick_scheduled(&self, block_pos: &BlockPos, block: &Block) -> bool {
        self.level.is_block_tick_scheduled(block_pos, block)
    }

    pub fn is_fluid_tick_scheduled(&self, block_pos: &BlockPos, fluid: &Fluid) -> bool {
        self.level
            .is_fluid_tick_scheduled(block_pos, Self::canonical_fluid(fluid))
    }

    /// Close container screens for all players who have a container open at the given block position.
    pub fn close_container_screens_at(&self, position: &BlockPos) {
        let players = self.players.load();
        for player in players.iter() {
            if player.open_container_pos.load() == Some(*position) {
                player.close_handled_screen();
            }
        }
    }

    pub fn drop_stack(self: &Arc<Self>, pos: &BlockPos, stack: ItemStack) {
        let half_height = f64::from(EntityType::ITEM.dimension[1]) / 2.0;
        // vanilla `Block.popResource`: three `Mth.nextDouble(level.random, -0.25, 0.25)` draws, x then y then z.
        let spawn_pos = {
            let mut wr = self.world_random();
            if world_random::parity_trace() {
                crate::trace_line(format_args!(
                    "[parity-pop] {},{},{} random={:x}",
                    pos.0.x,
                    pos.0.y,
                    pos.0.z,
                    wr.random.state()
                ));
            }
            let dx = wr.random.next_f64() * 0.5 - 0.25;
            let dy = wr.random.next_f64() * 0.5 - 0.25;
            let dz = wr.random.next_f64() * 0.5 - 0.25;
            Vector3::new(
                f64::from(pos.0.x) + 0.5 + dx,
                f64::from(pos.0.y) + 0.5 + dy - half_height,
                f64::from(pos.0.z) + 0.5 + dz,
            )
        };
        // vanilla draws the offsets before it skips an empty stack
        if stack.is_empty() {
            return;
        }

        let entity = Entity::new(self.clone(), spawn_pos, &EntityType::ITEM);
        let mut item_event = crate::plugin::api::events::entity::item_spawn::ItemSpawnEvent::new(
            entity.entity_id,
            spawn_pos,
            stack.item.registry_key.to_string(),
        );
        if let Some(server) = self.server.upgrade() {
            server
                .plugin_manager
                .fire_blocking(&server, &mut item_event);
        }
        if item_event.cancelled {
            return;
        }

        let item_entity = Arc::new(ItemEntity::new(entity, stack));
        self.spawn_entity(item_entity);
    }

    pub fn drop_stack_from_face(
        self: &Arc<Self>,
        pos: &BlockPos,
        face: BlockDirection,
        stack: ItemStack,
    ) {
        if stack.is_empty() {
            return;
        }

        let offset = face.to_offset();
        let step_x = offset.x;
        let step_y = offset.y;
        let step_z = offset.z;

        let half_width = f64::from(EntityType::ITEM.dimension[0]) / 2.0;
        let half_height = f64::from(EntityType::ITEM.dimension[1]) / 2.0;

        let (spawn_pos, velocity) = {
            let mut r = rand::rng();
            let x = f64::from(pos.0.x)
                + 0.5
                + if step_x == 0 {
                    r.random_range(-0.25..0.25)
                } else {
                    f64::from(step_x) * (0.5 + half_width)
                };
            let y = f64::from(pos.0.y)
                + 0.5
                + if step_y == 0 {
                    r.random_range(-0.25..0.25)
                } else {
                    f64::from(step_y) * (0.5 + half_height)
                }
                - half_height;
            let z = f64::from(pos.0.z)
                + 0.5
                + if step_z == 0 {
                    r.random_range(-0.25..0.25)
                } else {
                    f64::from(step_z) * (0.5 + half_width)
                };

            let delta_x = if step_x == 0 {
                r.random_range(-0.1..0.1)
            } else {
                f64::from(step_x) * 0.1
            };
            let delta_y = if step_y == 0 {
                r.random_range(0.0..0.1)
            } else {
                f64::from(step_y) * 0.1 + 0.1
            };
            let delta_z = if step_z == 0 {
                r.random_range(-0.1..0.1)
            } else {
                f64::from(step_z) * 0.1
            };

            (
                Vector3::new(x, y, z),
                Vector3::new(delta_x, delta_y, delta_z),
            )
        };

        let entity = Entity::new(self.clone(), spawn_pos, &EntityType::ITEM);
        let mut item_event = crate::plugin::api::events::entity::item_spawn::ItemSpawnEvent::new(
            entity.entity_id,
            spawn_pos,
            stack.item.registry_key.to_string(),
        );
        if let Some(server) = self.server.upgrade() {
            server
                .plugin_manager
                .fire_blocking(&server, &mut item_event);
        }
        if item_event.cancelled {
            return;
        }

        let item_entity = Arc::new(ItemEntity::new_with_velocity(entity, stack, velocity, 10));
        self.spawn_entity(item_entity);
    }

    /// Vanilla `PumpkinBlock.useItemOn` seed drop: the stack appears 0.65 blocks out of the carved face at `y + 0.1` and
    /// moves `0.05 * step + random * 0.02` horizontally and `0.05` up (not `Block.popResourceFromFace`).
    pub fn drop_carved_pumpkin_stack(
        self: &Arc<Self>,
        pos: &BlockPos,
        face: BlockDirection,
        stack: ItemStack,
    ) {
        if stack.is_empty() {
            return;
        }
        let offset = face.to_offset();
        let (step_x, step_z) = (f64::from(offset.x), f64::from(offset.z));
        let (rx, rz) = {
            let mut r = rand::rng();
            (r.random_range(0.0..1.0), r.random_range(0.0..1.0))
        };
        let spawn_pos = Vector3::new(
            f64::from(pos.0.x) + 0.5 + step_x * 0.65,
            f64::from(pos.0.y) + 0.1,
            f64::from(pos.0.z) + 0.5 + step_z * 0.65,
        );
        let velocity = Vector3::new(0.05 * step_x + rx * 0.02, 0.05, 0.05 * step_z + rz * 0.02);

        let entity = Entity::new(self.clone(), spawn_pos, &EntityType::ITEM);
        let mut item_event = crate::plugin::api::events::entity::item_spawn::ItemSpawnEvent::new(
            entity.entity_id,
            spawn_pos,
            stack.item.registry_key.to_string(),
        );
        if let Some(server) = self.server.upgrade() {
            server
                .plugin_manager
                .fire_blocking(&server, &mut item_event);
        }
        if item_event.cancelled {
            return;
        }
        let item_entity = Arc::new(ItemEntity::new_with_velocity(entity, stack, velocity, 10));
        self.spawn_entity(item_entity);
    }

    pub fn strike_lightning(self: &Arc<Self>, pos: Vector3<f64>, effect_only: bool) {
        use pepo_data::entity::EntityType;
        use uuid::Uuid;
        let server_ref = self.server.upgrade();
        if let Some(server_ref) = server_ref {
            let mut event =
                crate::plugin::api::events::world::lightning_strike::LightningStrikeEvent::new(
                    pos,
                    effect_only,
                );
            server_ref
                .plugin_manager
                .fire_blocking(&server_ref, &mut event);
            if event.cancelled {
                return;
            }
        }

        let lightning = crate::entity::r#type::from_type(
            &EntityType::LIGHTNING_BOLT,
            pos,
            self,
            Uuid::new_v4(),
        );

        if let Some(bolt) = lightning
            .cast_any()
            .downcast_ref::<crate::entity::lightning::LightningBoltEntity>()
        {
            bolt.set_visual_only(effect_only);
        }

        self.spawn_entity(lightning);
    }

    /* ItemScatterer.java */
    pub fn scatter_inventory(
        self: &Arc<Self>,
        position: &BlockPos,
        inventory: &Arc<dyn Inventory>,
    ) {
        for i in 0..inventory.size() {
            self.scatter_stack(
                f64::from(position.0.x),
                f64::from(position.0.y),
                f64::from(position.0.z),
                inventory.remove_stack(i),
            );
        }
    }
    pub fn scatter_stack(self: &Arc<Self>, x: f64, y: f64, z: f64, mut stack: ItemStack) {
        const TRIANGULAR_DEVIATION: f64 = 0.114_850_001_711_398_36;

        const XZ_MODE: f64 = 0.0;
        const Y_MODE: f64 = 0.2;

        let width = f64::from(EntityType::ITEM.dimension[0]);
        let half_width = width / 2.0;
        let spawn_area = 1.0 - width;

        // vanilla `Containers.dropItemStack`: the three spawn-offset draws happen before the loop (so even an empty stack
        // advances `Level.random`), then `nextInt(21)` and three `triangle` draws per split stack, all from `level.random`.
        let (x, y, z) = {
            let mut wr = self.world_random();
            let x = x.floor() + wr.random.next_f64() * spawn_area + half_width;
            let y = y.floor() + wr.random.next_f64() * spawn_area;
            let z = z.floor() + wr.random.next_f64() * spawn_area + half_width;
            (x, y, z)
        };

        while !stack.is_empty() {
            let (count, velocity) = {
                let mut wr = self.world_random();
                let count = (wr.random.next_bounded_i32(21) + 10) as u8;
                let velocity = Vector3::new(
                    wr.random.next_triangular(XZ_MODE, TRIANGULAR_DEVIATION),
                    wr.random.next_triangular(Y_MODE, TRIANGULAR_DEVIATION),
                    wr.random.next_triangular(XZ_MODE, TRIANGULAR_DEVIATION),
                );
                (count, velocity)
            };
            let item = stack.split(count);

            let entity = Entity::new(self.clone(), Vector3::new(x, y, z), &EntityType::ITEM);
            let entity = Arc::new(ItemEntity::new_with_velocity(entity, item, velocity, 10));
            self.spawn_entity(entity);
        }
    }
    /* End ItemScatterer.java */

    /// Vanilla `MinecraftServer.onGameRuleChanged` for `locator_bar`: on, every player of the level is added to the
    /// waypoint manager again; off, all connections are broken (untrack packets to the receivers).
    pub fn on_locator_bar_changed(&self, enabled: bool) {
        let players = self.players.load();
        let mut tracker = self
            .waypoints
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if enabled {
            for player in players.iter() {
                tracker.add_receiver(player, &players);
            }
        } else {
            tracker.break_all(&players);
        }
    }

    pub fn sync_world_event(&self, world_event: WorldEvent, position: BlockPos, data: i32) {
        self.broadcast_level_event(
            position,
            &CWorldEvent::new(world_event as i32, position, data, false),
        );
    }

    /// Vanilla `Level.levelEvent(player, ..)`: like [`Self::sync_world_event`] but the acting player (who predicts it) gets none.
    pub fn sync_world_event_except(
        &self,
        except: &Player,
        world_event: WorldEvent,
        position: BlockPos,
        data: i32,
    ) {
        let players = self.players.load();
        let recipients =
            Self::level_event_recipients(&players, position, Some(except.get_entity().entity_uuid));
        Self::broadcast_java_grouped(
            &CWorldEvent::new(world_event as i32, position, data, false),
            Self::collect_java_recipients_by_version(recipients),
        );
    }

    /// Vanilla `ServerLevel.levelEvent`: `PlayerList.broadcast` to players within 64 blocks.
    fn level_event_recipients(
        players: &[Arc<Player>],
        position: BlockPos,
        except: Option<uuid::Uuid>,
    ) -> impl Iterator<Item = &Arc<Player>> {
        let origin = position.0.to_f64();
        players.iter().filter(move |p| {
            except != Some(p.get_entity().entity_uuid)
                && p.position().squared_distance_to_vec(&origin) < 64.0 * 64.0
        })
    }

    pub fn broadcast_level_event(&self, position: BlockPos, packet: &CWorldEvent) {
        let players = self.players.load();
        let recipients = Self::level_event_recipients(&players, position, None);
        Self::broadcast_java_grouped(packet, Self::collect_java_recipients_by_version(recipients));
    }

    fn broadcast_level_event_editioned(
        &self,
        position: BlockPos,
        except: Option<uuid::Uuid>,
        je_packet: &CWorldEvent,
        be_packet: &CLevelEvent,
    ) {
        let players = self.players.load();
        let recipients = Self::level_event_recipients(&players, position, except);
        Self::broadcast_java_grouped(
            je_packet,
            Self::collect_java_recipients_by_version(recipients),
        );
        let bedrock = Self::level_event_recipients(&players, position, except).filter_map(|p| {
            match p.client.as_ref() {
                ClientPlatform::Bedrock(client) => Some(client),
                ClientPlatform::Java(_) => None,
            }
        });
        Self::broadcast_bedrock_grouped(be_packet, bedrock);
    }

    pub fn sync_global_world_event(&self, world_event: WorldEvent, position: BlockPos, data: i32) {
        // Vanilla `ServerLevel.globalLevelEvent`: with `global_sound_events` off the event is a normal level event.
        if !self.level_info.load().game_rules.global_sound_events {
            self.sync_world_event(world_event, position, data);
            return;
        }
        // Vanilla sends it to every player of the server; in this level a far source is moved to 32 blocks
        // from the player towards it, elsewhere the player's own position is sent.
        let center = position.to_centered_f64();
        let event_id = world_event as i32;
        let send = |world: &Self| {
            for player in world.players.load().iter() {
                let pos = player.position();
                let sent = if world.uuid != self.uuid {
                    BlockPos::floored_v(pos)
                } else if pos.squared_distance_to_vec(&center) < 1024.0 {
                    position
                } else {
                    BlockPos::floored_v(pos + (center - pos).normalize() * 32.0)
                };
                player.try_send_client_packet(&CWorldEvent::new(event_id, sent, data, true));
            }
        };
        if let Some(server) = self.server.upgrade() {
            for world in server.worlds.load().iter() {
                send(world);
            }
        } else {
            send(self);
        }
    }

    /// Vanilla `ServerLevel.destroyBlockProgress`: the players within 32 blocks, without the breaking entity itself.
    pub fn set_block_destroy_stage(&self, entity_id: i32, location: BlockPos, stage: i8) {
        let packet = CSetBlockDestroyStage::new(entity_id.into(), location, stage);
        let players = self.players.load();
        let origin = location.0.to_f64();
        let near = players.iter().filter(|p| {
            p.entity_id() != entity_id
                && p.position().squared_distance_to_vec(&origin) < 32.0 * 32.0
        });
        Self::broadcast_java_grouped(&packet, Self::collect_java_recipients_by_version(near));
    }

    /// Vanilla `PlayerList.broadcast(except, x, y, z, radius, ..)` for both editions.
    fn broadcast_near_editioned<J: ClientPacket, B: BClientPacket>(
        &self,
        origin: Vector3<f64>,
        radius: f64,
        except: Option<uuid::Uuid>,
        je_packet: &J,
        be_packet: &B,
    ) {
        let players = self.players.load();
        let mut java_recipients = Vec::new();
        let mut bedrock_recipients = Vec::new();
        for player in players.iter() {
            if except == Some(player.get_entity().entity_uuid)
                || player.position().squared_distance_to_vec(&origin) >= radius * radius
            {
                continue;
            }
            match player.client.as_ref() {
                ClientPlatform::Java(_) => java_recipients.push(player),
                ClientPlatform::Bedrock(client) => bedrock_recipients.push(client),
            }
        }
        Self::broadcast_java_grouped(
            je_packet,
            Self::collect_java_recipients_by_version(java_recipients.into_iter()),
        );
        Self::broadcast_bedrock_grouped(be_packet, bedrock_recipients.into_iter());
    }
    #[must_use]
    pub fn is_valid(dest: BlockPos) -> bool {
        Self::is_valid_horizontally(dest) && Self::is_valid_vertically(dest.0.y)
    }
    #[must_use]
    pub fn is_valid_horizontally(dest: BlockPos) -> bool {
        // Note: 30_000_000 is not valid, but -30_000_000 is.
        (-30_000_000..30_000_000).contains(&dest.0.x)
            && (-30_000_000..30_000_000).contains(&dest.0.z)
    }
    #[must_use]
    pub fn is_valid_vertically(y: i32) -> bool {
        // Note: 20_000_000 is not valid, but -20_000_000 is.
        (-20_000_000..20_000_000).contains(&y)
    }
    #[must_use]
    pub fn is_in_build_limit(&self, dest: BlockPos) -> bool {
        self.is_in_height_limit(dest.0.y) && Self::is_valid_horizontally(dest)
    }
    #[must_use]
    pub fn is_in_height_limit(&self, y: i32) -> bool {
        (self.get_bottom_y()..=self.get_top_y()).contains(&y)
    }
    pub const fn get_bottom_y(&self) -> i32 {
        self.dimension.min_y
    }
    pub const fn get_top_y(&self) -> i32 {
        self.dimension.min_y + self.dimension.height - 1
    }
    /// Gets a `Block` from the block registry. Returns `Block::AIR` if the block was not found.
    pub fn get_block(&self, position: &BlockPos) -> &'static Block {
        self.get_block_state_id_if_loaded(position)
            .map_or(&Block::AIR, Block::from_state_id)
    }

    #[must_use]
    pub fn get_block_state_id_if_loaded(&self, position: &BlockPos) -> Option<BlockStateId> {
        if !self.is_in_build_limit(*position) {
            return None;
        }

        let (chunk_coordinate, relative) = position.chunk_and_chunk_relative_position();
        self.level.read_chunk_sync(&chunk_coordinate, |chunk| {
            chunk
                .section
                .get_block_absolute_y(relative.x as usize, relative.y, relative.z as usize)
        })?
    }

    #[must_use]
    pub fn get_block_state_if_loaded(&self, position: &BlockPos) -> Option<&'static BlockState> {
        self.get_block_state_id_if_loaded(position)
            .map(BlockState::from_id)
    }

    #[must_use]
    pub fn is_loaded(&self, position: &BlockPos) -> bool {
        self.get_block_state_id_if_loaded(position).is_some()
    }

    /// Whether every chunk touching the block rectangle is loaded.
    #[must_use]
    pub fn has_chunks_at(&self, x0: i32, z0: i32, x1: i32, z1: i32) -> bool {
        (x0 >> 4..=x1 >> 4).all(|chunk_x| {
            (z0 >> 4..=z1 >> 4)
                .all(|chunk_z| self.level.is_chunk_loaded(&Vector2::new(chunk_x, chunk_z)))
        })
    }

    /// Vanilla `ServerLevel.isPositionEntityTicking`: the block's chunk is loaded and entity ticking (forced or within a
    /// player's simulation distance).
    #[must_use]
    pub fn is_position_entity_ticking(&self, pos: &BlockPos) -> bool {
        let chunk = Vector2::new(pos.0.x >> 4, pos.0.z >> 4);
        self.active_chunks
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .contains(&chunk)
            && self.level.is_chunk_loaded(&chunk)
    }

    /// Whether `pos` lies in a piece of a generated structure from the `structures` tag.
    #[must_use]
    pub fn has_structure_piece_at(&self, pos: BlockPos, structures: &pepo_data::tag::Tag) -> bool {
        let wanted: Vec<_> = structures
            .names()
            .iter()
            .filter_map(|name| pepo_data::structures::StructureKeys::from_name(name))
            .collect();
        self.level
            .world_gen
            .load()
            .has_structure_piece_at(pos, &wanted)
    }

    /// A random living player in this world.
    #[must_use]
    pub fn get_random_player(&self) -> Option<Arc<Player>> {
        let players: Vec<_> = self
            .players
            .load()
            .iter()
            .filter(|player| player.living_entity.entity.is_alive())
            .cloned()
            .collect();
        players.choose(&mut rng()).cloned()
    }

    pub(crate) fn get_fluid_from_state_id(id: BlockStateId) -> &'static pepo_data::fluid::Fluid {
        if let Some(fluid) = Fluid::from_state_id(id) {
            return fluid.to_flowing();
        }
        // These blocks contain source water without a `waterlogged` property.
        if matches!(
            id.to_block_id(),
            pepo_data::BlockId::KELP
                | pepo_data::BlockId::KELP_PLANT
                | pepo_data::BlockId::SEAGRASS
                | pepo_data::BlockId::TALL_SEAGRASS
                | pepo_data::BlockId::BUBBLE_COLUMN
        ) || id.is_waterlogged()
        {
            &Fluid::FLOWING_WATER
        } else {
            &Fluid::EMPTY
        }
    }

    fn fluid_state_from_block_state(id: BlockStateId) -> (&'static Fluid, FluidState) {
        let fluid = Self::get_fluid_from_state_id(id);
        let source = if fluid.matches_type(&Fluid::WATER) {
            &Fluid::WATER
        } else if fluid.matches_type(&Fluid::LAVA) {
            &Fluid::LAVA
        } else {
            &Fluid::EMPTY
        };
        let mut state = source.states[source.default_state_index as usize].clone();

        if matches!(
            id.to_block_id(),
            pepo_data::BlockId::WATER | pepo_data::BlockId::LAVA
        ) {
            // LiquidBlock#getFluidState: source, amounts 7..1, then falling amount 8.
            // The fluid family's first state is not the state of the actual block.
            let level = pepo_data::block_properties::WaterLikeProperties::from_state_id(id).level;
            let amount = if level == 0 || level >= 8 {
                8
            } else {
                8 - level
            };
            state.height = f32::from(amount) / 9.0;
            state.level = i16::from(amount);
            state.is_source = level == 0;
            state.is_still = state.is_source;
            state.falling = level >= 8;
            state.block_state_id = pepo_data::block_properties::WaterLikeProperties {
                level: level.min(8),
            }
            .to_state_id(id.to_block());
        }

        // Keep the normalized family used by fluid callbacks, independently of source state.
        (fluid, state)
    }

    pub fn get_fluid(&self, position: &BlockPos) -> &'static pepo_data::fluid::Fluid {
        let id = self.get_block_state_id(position);
        Self::get_fluid_from_state_id(id)
    }

    pub fn get_block_and_fluid(
        &self,
        position: &BlockPos,
    ) -> (&'static pepo_data::Block, &'static pepo_data::fluid::Fluid) {
        let id = self.get_block_state_id(position);
        (id.to_block(), Self::get_fluid_from_state_id(id))
    }

    pub fn get_fluid_and_fluid_state(&self, position: &BlockPos) -> (&'static Fluid, FluidState) {
        let id = self.get_block_state_id(position);
        Self::fluid_state_from_block_state(id)
    }

    /// Whether the fluid at `position` is in `tag`, with a source counting as the still fluid.
    pub fn fluid_state_has_tag(
        &self,
        position: &BlockPos,
        tag: &'static pepo_data::tag::Tag,
    ) -> bool {
        use pepo_data::tag::Taggable;
        let (fluid, state) = self.get_fluid_and_fluid_state(position);
        let fluid = if !state.is_source {
            fluid
        } else if fluid.matches_type(&Fluid::WATER) {
            &Fluid::WATER
        } else if fluid.matches_type(&Fluid::LAVA) {
            &Fluid::LAVA
        } else {
            fluid
        };
        fluid.has_tag(tag)
    }

    /// `FluidState#getHeight` includes the full block when the same fluid is above.
    /// Keep `state.height` as the own height used by flow-velocity calculations.
    pub fn get_fluid_height(&self, position: &BlockPos, fluid: &Fluid, state: &FluidState) -> f32 {
        if state.is_empty {
            0.0
        } else if fluid.matches_type(self.get_fluid(&position.up())) {
            1.0
        } else {
            state.height
        }
    }

    /// Vanilla `LevelChunkSection.hasOnlyAir` for the section of `position` (false for an unloaded chunk). Sums the
    /// palette counts: meant for rare checks (commands), not for the block write path.
    pub fn section_has_only_air(&self, position: &BlockPos) -> bool {
        let (chunk_coordinate, relative) = position.chunk_and_chunk_relative_position();
        self.level
            .read_chunk_sync(&chunk_coordinate, |chunk| {
                let y = relative.y - chunk.section.min_y;
                let sections = chunk
                    .section
                    .block_sections
                    .read()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                usize::try_from(y)
                    .ok()
                    .and_then(|y| sections.get(y / 16))
                    .is_some_and(|section| section.non_air_block_count() == 0)
            })
            .unwrap_or(false)
    }

    pub fn get_block_state_id(&self, position: &BlockPos) -> BlockStateId {
        self.get_block_state_id_if_loaded(position)
            .unwrap_or(Block::AIR.default_state.id)
    }

    /// Gets the `BlockState` from the block registry. Returns Air if the block state was not found.
    pub fn get_block_state(&self, position: &BlockPos) -> &'static BlockState {
        let id = self.get_block_state_id(position);
        BlockState::from_id(id)
    }

    /// Gets the Block + Block state from the Block Registry, Returns Air if the Block state has not been found
    pub fn get_block_and_state(
        &self,
        position: &BlockPos,
    ) -> (&'static Block, &'static BlockState) {
        let id = self.get_block_state_id(position);
        BlockState::from_id_with_block(id)
    }

    /// Gets the Block + state id from the Block Registry, Returns Air if the Block state has not been found
    pub fn get_block_and_state_id(&self, position: &BlockPos) -> (&'static Block, BlockStateId) {
        let id = self.get_block_state_id(position);
        (Block::from_state_id(id), id)
    }

    /// Updates neighboring blocks of a block with a specified source block
    pub fn update_neighbors_at(
        self: &Arc<Self>,
        block_pos: &BlockPos,
        source_block: &Block,
        except: Option<BlockDirection>,
    ) {
        neighbor_updater::update_neighbors_at(self, block_pos, source_block, except);
    }

    /// Updates neighboring blocks of a block
    pub fn update_neighbors(
        self: &Arc<Self>,
        block_pos: &BlockPos,
        except: Option<BlockDirection>,
    ) {
        let source_block = self.get_block(block_pos);
        self.update_neighbors_at(block_pos, source_block, except);
    }

    pub fn update_neighbor(self: &Arc<Self>, neighbor_block_pos: &BlockPos, source_block: &Block) {
        neighbor_updater::update_neighbor(self, neighbor_block_pos, source_block);
    }

    fn execute_neighbor_update(
        self: &Arc<Self>,
        position: &BlockPos,
        source_position: &BlockPos,
        source_block: &Block,
        include_fluid: bool,
    ) {
        let (block, fluid) = if include_fluid {
            let (block, fluid) = self.get_block_and_fluid(position);
            (block, Some(fluid))
        } else {
            (self.get_block(position), None)
        };

        let mut event = crate::plugin::api::events::block::block_physics::BlockPhysicsEvent::new(
            *position,
            *source_position,
        );
        if let Some(server) = self.server.upgrade() {
            server.plugin_manager.fire_blocking(&server, &mut event);
        }
        if event.cancelled {
            return;
        }

        if let Some(pepo_block) = self.block_registry.get_pepo_block(block.id) {
            pepo_block.on_neighbor_update(OnNeighborUpdateArgs {
                world: self,
                block,
                position,
                source_block,
                notify: false,
            });
        }

        // Vanilla only `LiquidBlock.neighborChanged` schedules a fluid tick from a neighbour update; blocks that merely
        // hold a fluid (waterlogged blocks, kelp, seagrass) schedule it in their own `updateShape`.
        if let Some(fluid) = fluid
            && (block.id == Block::WATER.id || block.id == Block::LAVA.id)
            && let Some(pumpkin_fluid) = self.block_registry.get_pepo_fluid(fluid.id)
        {
            pumpkin_fluid.on_neighbor_update(self, fluid, position, false);
        }
    }

    pub fn update_neighbour_for_output_signal(
        self: &Arc<Self>,
        pos: &BlockPos,
        changed_block: &Block,
    ) {
        for direction in BlockDirection::horizontal() {
            let mut relative_pos = pos.offset(direction.to_offset());
            if self.is_loaded(&relative_pos) {
                let state = self.get_block_state(&relative_pos);
                if state.id.to_block() == &Block::COMPARATOR {
                    self.update_neighbor(&relative_pos, changed_block);
                } else if state.is_solid_block() {
                    relative_pos = relative_pos.offset(direction.to_offset());
                    if self.is_loaded(&relative_pos) {
                        let second_state = self.get_block_state(&relative_pos);
                        if second_state.id.to_block() == &Block::COMPARATOR {
                            self.update_neighbor(&relative_pos, changed_block);
                        }
                    }
                }
            }
        }
    }

    /// Sends output-signal updates for block entities changed this tick, in list order.
    fn flush_comparator_updates(self: &Arc<Self>, block_entities: &[Arc<dyn BlockEntity>]) {
        for be in block_entities {
            // Vanilla `BlockEntity.setChanged` -> `Level.updateNeighbourForOutputSignal`.
            if !be.is_comparator_dirty() {
                continue;
            }
            be.clear_comparator_dirty();
            let pos = be.get_position();
            // The list is a snapshot, so the chunk may be gone by now.
            if let Some(state_id) = self.get_block_state_id_if_loaded(&pos) {
                self.update_neighbour_for_output_signal(&pos, state_id.to_block());
            }
        }
    }

    pub fn update_from_neighbor_shapes(
        self: &Arc<Self>,
        state_id: BlockStateId,
        pos: &BlockPos,
    ) -> BlockStateId {
        let mut current_state_id = state_id;
        // Vanilla `Block.UPDATE_SHAPE_ORDER`: west, east, north, south, down, up.
        for direction in [
            BlockDirection::West,
            BlockDirection::East,
            BlockDirection::North,
            BlockDirection::South,
            BlockDirection::Down,
            BlockDirection::Up,
        ] {
            let neighbor_pos = pos.offset(direction.to_offset());
            let neighbor_state_id = self.get_block_state_id(&neighbor_pos);
            // each step runs `newState.updateShape`, so a state that already became another block (air) is
            // handled by that block's callback, not the original one
            current_state_id = self.block_registry.get_state_for_neighbor_update(
                self,
                Block::from_state_id(current_state_id),
                current_state_id,
                pos,
                direction,
                &neighbor_pos,
                neighbor_state_id,
            );
        }
        current_state_id
    }

    pub fn replace_with_state_for_neighbor_update(
        self: &Arc<Self>,
        block_pos: &BlockPos,
        direction: BlockDirection,
        flags: BlockFlags,
    ) {
        neighbor_updater::update_shape(self, block_pos, direction, flags);
    }

    fn execute_shape_update(
        self: &Arc<Self>,
        block_pos: &BlockPos,
        direction: BlockDirection,
        neighbor_pos: &BlockPos,
        neighbor_state_id: BlockStateId,
        flags: BlockFlags,
    ) {
        let (block, block_state_id) = self.get_block_and_state_id(block_pos);

        if flags.contains(BlockFlags::SKIP_REDSTONE_WIRE_STATE_REPLACEMENT)
            && *block == Block::REDSTONE_WIRE
        {
            return;
        }

        let new_state_id = self.block_registry.get_state_for_neighbor_update(
            self,
            block,
            block_state_id,
            block_pos,
            direction,
            neighbor_pos,
            neighbor_state_id,
        );

        if new_state_id != block_state_id {
            if is_air(new_state_id) {
                // vanilla `Block.updateOrDestroy` -> `Level.destroyBlock`: once the block is gone, BLOCK_DESTROY at
                // its centre with no source entity and the destroyed state as the affected state (sculk hears it)
                if self
                    .break_block(block_pos, None, flags | BlockFlags::NOTIFY_ALL)
                    .is_some()
                {
                    self.emit_game_event_affecting_block(
                        pepo_data::game_event::GameEvent::BlockDestroy.name(),
                        block_pos.to_centered_f64(),
                        &game_event::GameEventContext {
                            source_entity: None,
                        },
                        block,
                    );
                }
            } else {
                self.set_block_state(block_pos, new_state_id, flags);
            }
        }
    }

    /// Returns whether monsters can be spawned in the world
    pub fn should_spawn_monsters(&self) -> bool {
        let level_data = self.level_info.load();
        level_data.game_rules.spawn_mobs
            && level_data.game_rules.spawn_monsters
            && level_data.difficulty != Difficulty::Peaceful
    }

    /// The saved NBT of the block entity at the position, if any.
    pub fn get_block_entity_nbt(&self, block_pos: &BlockPos) -> Option<NbtCompound> {
        self.get_block_entity(block_pos)
            .map(|be| block_entity_nbt(be.as_ref()))
    }

    /// Like [`Self::get_block_entity_nbt`], for a caller already inside `read_chunk_sync`
    /// of the chunk holding `block_pos`. Reading that chunk again could deadlock.
    pub fn get_block_entity_nbt_in_chunk(
        &self,
        chunk: &ChunkData,
        block_pos: &BlockPos,
    ) -> Option<NbtCompound> {
        if let Some(nbt) = self
            .block_entities
            .get(&block_pos.chunk_position())
            .and_then(|m| m.get(block_pos).map(|be| block_entity_nbt(be.as_ref())))
        {
            return Some(nbt);
        }
        chunk
            .pending_block_entities
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(block_pos)
            .cloned()
    }

    pub fn get_block_entity(&self, block_pos: &BlockPos) -> Option<Arc<dyn BlockEntity>> {
        let chunk_pos = block_pos.chunk_position();
        if let Some(entity) = self
            .block_entities
            .get(&chunk_pos)
            .and_then(|m| m.get(block_pos).cloned())
        {
            return Some(entity);
        }

        let nbt = self
            .level
            .read_chunk_sync(&chunk_pos, |chunk| {
                chunk
                    .pending_block_entities
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .get(block_pos)
                    .cloned()
            })
            .flatten()?;
        if let Some(custom_data) = nbt
            .get_compound("PumpkinCustomData")
            .or_else(|| nbt.get_compound("BukkitValues"))
        {
            self.custom_block_entity_data
                .insert(*block_pos, custom_data.clone());
        }
        let entity = block_entity_from_nbt(&nbt)?;
        // vanilla `BlockEntity.validateBlockState`: a saved block entity whose block is not there is not created
        // (its saved tag stays with the chunk)
        if u32::from(self.get_block_state(block_pos).block_entity_type) != entity.get_id() {
            return None;
        }
        self.note_block_entity_added(*block_pos);
        self.index_game_event_listener(&entity);
        self.block_entities
            .entry(chunk_pos)
            .or_default()
            .insert(*block_pos, entity.clone());
        Some(entity)
    }

    fn bedrock_block_entity_data(
        &self,
        state_id: BlockStateId,
        position: BlockPos,
    ) -> Option<NbtCompound> {
        self.get_block_entity(&position)?
            .bedrock_block_actor_data(state_id)
    }

    /// Builds Bedrock block actor tags that are not represented by Java block states alone.
    pub fn bedrock_chunk_block_actors(&self, chunk: &ChunkData) -> Vec<NbtCompound> {
        let chunk_pos = Vector2::new(chunk.x, chunk.z);
        let live_entities: FxHashMap<_, _> = self
            .block_entities
            .get(&chunk_pos)
            .map(|entities| {
                entities
                    .iter()
                    .map(|(position, entity)| (*position, entity.clone()))
                    .collect()
            })
            .unwrap_or_default();
        let pending = chunk
            .pending_block_entities
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);

        live_entities
            .iter()
            .filter_map(|(position, entity)| {
                let relative = position.chunk_relative_position();
                chunk
                    .section
                    .get_block_absolute_y(relative.x as usize, relative.y, relative.z as usize)
                    .and_then(|state_id| {
                        bedrock_chest_block_actor(state_id, *position)
                            .or_else(|| entity.bedrock_block_actor_data(state_id))
                    })
            })
            .chain(
                pending
                    .iter()
                    .filter(|(position, _)| !live_entities.contains_key(position))
                    .filter_map(|(position, nbt)| {
                        let relative = position.chunk_relative_position();
                        let state_id = chunk.section.get_block_absolute_y(
                            relative.x as usize,
                            relative.y,
                            relative.z as usize,
                        )?;
                        bedrock_chest_block_actor(state_id, *position).or_else(|| {
                            block_entity_from_nbt(nbt)?.bedrock_block_actor_data(state_id)
                        })
                    }),
            )
            .collect()
    }

    fn index_game_event_listener(&self, entity: &Arc<dyn BlockEntity>) {
        let pos = entity.get_position();
        let chunk_pos = pos.chunk_position();
        let mut listeners = self
            .game_event_block_listeners
            .entry(chunk_pos)
            .or_default();
        listeners.retain(|other| other.get_position() != pos);
        if entity.game_event_listener().is_some() {
            listeners.push(entity.clone());
        }
        let empty = listeners.is_empty();
        drop(listeners);
        if empty {
            self.game_event_block_listeners
                .remove_if(&chunk_pos, |_, listeners| listeners.is_empty());
        }
    }

    fn unindex_game_event_listener(&self, pos: &BlockPos) {
        if self.game_event_block_listeners.is_empty() {
            return;
        }
        let chunk_pos = pos.chunk_position();
        if let Some(mut listeners) = self.game_event_block_listeners.get_mut(&chunk_pos) {
            listeners.retain(|other| other.get_position() != *pos);
        }
        self.game_event_block_listeners
            .remove_if(&chunk_pos, |_, listeners| listeners.is_empty());
    }

    fn note_block_entity_added(&self, pos: BlockPos) {
        let seq = self
            .block_entity_seq
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.block_entity_order.insert(pos, seq);
    }

    /// The update tag a Java client gets for a block entity: vanilla sends one only for the types that override
    /// `getUpdatePacket` (signs, banners, skulls, spawners, campfires, pots, ...), never for containers or machines.
    fn java_update_tag(block_entity: &dyn BlockEntity) -> Option<NbtCompound> {
        if Self::has_java_update_tag(block_entity.resource_location()) {
            block_entity.chunk_data_nbt()
        } else {
            None
        }
    }

    /// Whether a block entity type (`minecraft:sign`) has client sync data; see [`Self::java_update_tag`].
    #[must_use]
    pub fn has_java_update_tag(id: &str) -> bool {
        const WITH_UPDATE_PACKET: &[&str] = &[
            "minecraft:banner",
            "minecraft:beacon",
            "minecraft:brushable_block",
            "minecraft:campfire",
            "minecraft:conduit",
            "minecraft:copper_golem_statue",
            "minecraft:creaking_heart",
            "minecraft:decorated_pot",
            "minecraft:jigsaw",
            "minecraft:shelf",
            "minecraft:sign",
            "minecraft:hanging_sign",
            "minecraft:skull",
            "minecraft:mob_spawner",
            "minecraft:structure_block",
            "minecraft:test_block",
            "minecraft:test_instance_block",
            "minecraft:end_gateway",
            "minecraft:trial_spawner",
            "minecraft:vault",
        ];
        WITH_UPDATE_PACKET.contains(&id)
    }

    pub fn add_block_entity(&self, block_entity: Arc<dyn BlockEntity>) {
        if block_entity.resource_location() == crate::block::entities::piston::PistonBlockEntity::ID
        {
            crate::block::entities::piston::mark_piston_active(self.get_world_age());
        }
        let block_pos = block_entity.get_position();
        let chunk_pos = block_pos.chunk_position();
        let block_entity_nbt = Self::java_update_tag(block_entity.as_ref());
        let entity_id = block_entity.resource_location().to_string();

        let state = self.get_block_state(&block_pos);
        // vanilla never sends block entity data when a block entity is set: the cell goes through `ChunkHolder.blockChanged`
        // and `broadcastChanges` sends the block update with the entity's update tag once, at the end of the tick (a sign
        // placed by `/setblock` with NBT is one `block_entity_data` carrying the loaded text, not one per write)
        if block_entity_nbt.is_some() {
            self.register_block_change(block_pos, state.id);
        }
        if let Some(data) = bedrock_chest_block_actor(state.id, block_pos)
            .or_else(|| block_entity.bedrock_block_actor_data(state.id))
        {
            self.broadcast_to_chunk_bedrock(chunk_pos, &CBlockActorData::new(block_pos, data));
        }

        self.note_block_entity_added(block_pos);
        self.index_game_event_listener(&block_entity);
        self.block_entities
            .entry(chunk_pos)
            .or_default()
            .insert(block_pos, block_entity);

        let has_update_tag = block_entity_nbt.is_some();
        if let Some(nbt) = block_entity_nbt {
            let mut full_nbt = nbt;
            full_nbt.put_string("id", entity_id.clone());
            full_nbt.put_int("x", block_pos.0.x);
            full_nbt.put_int("y", block_pos.0.y);
            full_nbt.put_int("z", block_pos.0.z);
            self.add_block_entity_nbt(block_pos, &full_nbt);
        }

        self.level.read_chunk_sync(&chunk_pos, |chunk| {
            if !has_update_tag && entity_id != crate::block::entities::piston::PistonBlockEntity::ID
            {
                // Vanilla lists every block entity of a chunk in the chunk packet (without a tag when it has no
                // client data). The packet is built from the chunk alone, so a new chest or furnace leaves a
                // marker there; the next save replaces it with the full data (`save_block_entities`). Moving piston
                // blocks (short-lived, many per tick) are left out.
                let mut pending = chunk
                    .pending_block_entities
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                if pending
                    .get(&block_pos)
                    .is_none_or(|nbt| nbt.get_string("id") != Some(entity_id.as_str()))
                {
                    let mut marker = NbtCompound::new();
                    marker.put_string("id", entity_id.clone());
                    marker.put_int("x", block_pos.0.x);
                    marker.put_int("y", block_pos.0.y);
                    marker.put_int("z", block_pos.0.z);
                    pending.insert(block_pos, marker);
                }
            }
            chunk.mark_dirty(true);
        });
    }

    pub fn add_block_entity_nbt(&self, block_pos: BlockPos, nbt: &NbtCompound) {
        if self
            .level
            .read_chunk_sync(&block_pos.chunk_position(), |chunk| {
                chunk
                    .pending_block_entities
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .insert(block_pos, nbt.clone());
                chunk.mark_dirty(true);
            })
            .is_some()
        {
            self.pending_block_entity_migrations
                .push(block_pos.chunk_position());
        }
    }

    pub fn remove_block_entity(&self, block_pos: &BlockPos) {
        let chunk_pos = block_pos.chunk_position();
        // The NBT copy also serves lazy loading; leaving it revives removed entities.
        let removed_pending = self
            .level
            .read_chunk_sync(&chunk_pos, |chunk| {
                let removed = chunk
                    .pending_block_entities
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .remove(block_pos)
                    .is_some();
                if removed {
                    chunk.mark_dirty(true);
                }
                removed
            })
            .unwrap_or(false);
        let removed =
            self.block_entities
                .get_mut(&chunk_pos)
                .is_some_and(|mut chunk_block_entities| {
                    chunk_block_entities.remove(block_pos).is_some()
                });
        if removed || removed_pending {
            self.unindex_game_event_listener(block_pos);
            self.block_entity_order.remove(block_pos);
            self.custom_block_entity_data.remove(block_pos);
            // Drop the chunk's map once its last block entity is gone.
            self.block_entities
                .remove_if(&chunk_pos, |_, entities| entities.is_empty());
            self.level.read_chunk_sync(&chunk_pos, |chunk| {
                chunk.mark_dirty(true);
            });
        }
    }

    fn migrate_pending_block_entities(&self, chunk_pos: Vector2<i32>) {
        let positions: Vec<BlockPos> = self
            .level
            .read_chunk_sync(&chunk_pos, |chunk| {
                chunk
                    .pending_block_entities
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .keys()
                    .copied()
                    .collect()
            })
            .unwrap_or_default();
        for pos in positions {
            let already_loaded = self
                .block_entities
                .get(&chunk_pos)
                .is_some_and(|m| m.contains_key(&pos));
            if !already_loaded && let Some(entity) = self.get_block_entity(&pos) {
                // the Java chunk packet already carried this block entity (vanilla sends no separate
                // `block_entity_data` when a loaded chunk's entities come alive)
                self.refresh_block_entity(&entity, false);
            }
        }
    }

    pub fn update_block_entity(&self, block_entity: &Arc<dyn BlockEntity>) {
        self.refresh_block_entity(block_entity, true);
    }

    /// Writes the update tag back to the chunk and tells the Bedrock watchers; `send_java` also sends the Java
    /// `block_entity_data` packet.
    fn refresh_block_entity(&self, block_entity: &Arc<dyn BlockEntity>, send_java: bool) {
        let block_pos = block_entity.get_position();
        let chunk_pos = block_pos.chunk_position();
        let block_entity_nbt = Self::java_update_tag(block_entity.as_ref());

        if let Some(nbt) = &block_entity_nbt {
            if send_java {
                let bytes = pepo_nbt::Nbt::from(nbt.clone()).write_unnamed();
                self.broadcast_to_chunk(
                    chunk_pos,
                    &CBlockEntityData::new(
                        block_entity.get_position(),
                        VarInt(block_entity.get_id() as i32),
                        bytes.as_ref().into(),
                    ),
                );
            }
            let mut full_nbt = nbt.clone();
            full_nbt.put_string("id", block_entity.resource_location().to_string());
            let pos = block_entity.get_position();
            full_nbt.put_int("x", pos.0.x);
            full_nbt.put_int("y", pos.0.y);
            full_nbt.put_int("z", pos.0.z);
            self.add_block_entity_nbt(block_pos, &full_nbt);
        }

        let state = self.get_block_state(&block_pos);
        if let Some(data) = bedrock_chest_block_actor(state.id, block_pos)
            .or_else(|| block_entity.bedrock_block_actor_data(state.id))
        {
            self.broadcast_to_chunk_bedrock(chunk_pos, &CBlockActorData::new(block_pos, data));
        }

        self.level.read_chunk_sync(&chunk_pos, |chunk| {
            chunk.mark_dirty(true);
        });
    }

    #[must_use]
    pub fn intersects_aabb_with_hit(
        from: Vector3<f64>,
        to: Vector3<f64>,
        min: Vector3<f64>,
        max: Vector3<f64>,
    ) -> Option<(f64, BlockDirection, Vector3<f64>)> {
        let dir = to.sub(&from);
        let mut tmin: f64 = 0.0;
        let mut tmax: f64 = 1.0;

        let mut hit_axis = None;
        let mut hit_is_min = false;

        macro_rules! check_axis {
            ($axis:ident, $dir_axis:ident, $min_axis:ident, $max_axis:ident) => {{
                if dir.$dir_axis.abs() < 1e-8 {
                    if from.$dir_axis < min.$min_axis || from.$dir_axis > max.$max_axis {
                        return None;
                    }
                } else {
                    let inv_d = 1.0 / dir.$dir_axis;
                    let t_near = (min.$min_axis - from.$dir_axis) * inv_d;
                    let t_far = (max.$max_axis - from.$dir_axis) * inv_d;

                    let (t_entry, t_exit, is_min_face) = if inv_d >= 0.0 {
                        (t_near, t_far, true)
                    } else {
                        (t_far, t_near, false)
                    };

                    if t_entry > tmin {
                        tmin = t_entry;
                        hit_axis = Some(stringify!($axis));
                        hit_is_min = is_min_face;
                    }
                    tmax = tmax.min(t_exit);
                    if tmax < tmin {
                        return None;
                    }
                }
            }};
        }

        check_axis!(x, x, x, x);
        check_axis!(y, y, y, y);
        check_axis!(z, z, z, z);

        if tmax < 0.0 || tmin > 1.0 {
            return None;
        }

        let direction = match (hit_axis, hit_is_min) {
            (Some("x"), true) => BlockDirection::West,
            (Some("x"), false) => BlockDirection::East,
            (Some("y"), true) => BlockDirection::Down,
            (Some("y"), false) => BlockDirection::Up,
            (Some("z"), true) => BlockDirection::North,
            (Some("z"), false) => BlockDirection::South,
            _ => {
                if dir.y < 0.0 {
                    BlockDirection::Up
                } else if dir.y > 0.0 {
                    BlockDirection::Down
                } else {
                    BlockDirection::North
                }
            }
        };

        let t_hit = tmin.max(0.0);
        let hit_pos = from + dir * t_hit;
        Some((t_hit, direction, hit_pos))
    }

    /// Clips the segment against the outline shapes of `state`. A shapeless block,
    /// air above all, cannot be hit.
    fn clip_outline_shapes(
        state: &BlockState,
        block_pos: &BlockPos,
        from: Vector3<f64>,
        to: Vector3<f64>,
    ) -> Option<(BlockDirection, Vector3<f64>)> {
        let mut closest_hit: Option<(f64, BlockDirection, Vector3<f64>)> = None;

        for shape in state.get_block_outline_shapes_at(block_pos) {
            let world_min = shape.min.add(&block_pos.0.to_f64());
            let world_max = shape.max.add(&block_pos.0.to_f64());

            if let Some((t, dir, hit_pos)) =
                Self::intersects_aabb_with_hit(from, to, world_min, world_max)
                && closest_hit
                    .as_ref()
                    .is_none_or(|(closest_t, _, _)| t < *closest_t)
            {
                closest_hit = Some((t, dir, hit_pos));
            }
        }

        closest_hit.map(|(_, dir, hit_pos)| (dir, hit_pos))
    }

    pub fn ray_outline_check_detailed(
        &self,
        block_pos: &BlockPos,
        from: Vector3<f64>,
        to: Vector3<f64>,
    ) -> Option<(BlockDirection, Vector3<f64>)> {
        Self::clip_outline_shapes(self.get_block_state(block_pos), block_pos, from, to)
    }

    fn ray_outline_check(
        &self,
        block_pos: &BlockPos,
        from: Vector3<f64>,
        to: Vector3<f64>,
    ) -> (bool, Option<BlockDirection>) {
        if let Some((dir, _)) = self.ray_outline_check_detailed(block_pos, from, to) {
            (true, Some(dir))
        } else {
            let state = self.get_block_state(block_pos);
            if state.outline_shapes.is_empty() {
                (true, None)
            } else {
                (false, None)
            }
        }
    }

    /// Traces a ray through the world, testing blocks and fluids according to `context`.
    /// Vanilla: `BlockGetter.clip(ClipContext)`.
    pub fn clip(
        &self,
        context: &pepo_world::clip::ClipContext,
    ) -> pepo_world::clip::BlockHitResult {
        pepo_world::clip::clip(self, context)
    }

    pub fn ray_trace_block(
        &self,
        start_pos: Vector3<f64>,
        end_pos: Vector3<f64>,
        include_fluids: bool,
    ) -> Option<(BlockPos, BlockDirection, Vector3<f64>)> {
        let fluid = if include_fluids {
            pepo_world::clip::ClipFluid::Any
        } else {
            pepo_world::clip::ClipFluid::None
        };
        let hit = self.clip(&pepo_world::clip::ClipContext::new(
            start_pos,
            end_pos,
            pepo_world::clip::ClipBlock::Outline,
            fluid,
        ));
        if hit.is_miss {
            None
        } else {
            Some((hit.block_pos, hit.direction, hit.location))
        }
    }

    pub fn ray_trace_entities(
        &self,
        start: Vector3<f64>,
        end: Vector3<f64>,
    ) -> Vec<(Arc<dyn EntityBase>, Vector3<f64>, f64)> {
        if start == end {
            return Vec::new();
        }

        let min_x = start.x.min(end.x) - 1.0;
        let max_x = start.x.max(end.x) + 1.0;
        let min_y = start.y.min(end.y) - 1.0;
        let max_y = start.y.max(end.y) + 1.0;
        let min_z = start.z.min(end.z) - 1.0;
        let max_z = start.z.max(end.z) + 1.0;
        let ray_box = BoundingBox::new(
            Vector3::new(min_x, min_y, min_z),
            Vector3::new(max_x, max_y, max_z),
        );

        let mut hits = Vec::new();

        for entity in self.entities.load().iter() {
            let bb = entity.get_entity().bounding_box.load();
            if bb.intersects(&ray_box)
                && let Some((t, _, hit_pos)) =
                    Self::intersects_aabb_with_hit(start, end, bb.min, bb.max)
            {
                let distance = (hit_pos - start).length();
                hits.push((entity.clone(), hit_pos, distance, t));
            }
        }

        for player in self.players.load().iter() {
            let bb = player.get_entity().bounding_box.load();
            if bb.intersects(&ray_box)
                && let Some((t, _, hit_pos)) =
                    Self::intersects_aabb_with_hit(start, end, bb.min, bb.max)
            {
                let distance = (hit_pos - start).length();
                hits.push((player.clone() as Arc<dyn EntityBase>, hit_pos, distance, t));
            }
        }

        hits.sort_by(|a, b| a.3.partial_cmp(&b.3).unwrap_or(std::cmp::Ordering::Equal));
        hits.into_iter()
            .map(|(ent, hit_pos, dist, _)| (ent, hit_pos, dist))
            .collect()
    }

    /// Returns the closest entity the segment from `start` to `end` hits, or
    /// `None`. Convenience wrapper over [`Self::ray_trace_entities`].
    pub fn ray_trace_entity(
        &self,
        start: Vector3<f64>,
        end: Vector3<f64>,
    ) -> Option<(Arc<dyn EntityBase>, Vector3<f64>, f64)> {
        self.ray_trace_entities(start, end).into_iter().next()
    }

    /// Traces the block grid from `start_pos` to `end_pos` (vanilla
    /// `Block.clip` semantics) and returns the first block the ray actually
    /// passes through whose outline collides and whose `hit_check` returns
    /// true, together with the direction reported for that hit. The start
    /// block is tested like any other; since the ray begins inside it, the
    /// reported direction there is a fallback rather than a true entry face.
    /// Returns `None` when nothing is hit or the ray starts and ends in the
    /// same block.
    pub fn raycast(
        self: &Arc<Self>,
        start_pos: Vector3<f64>,
        end_pos: Vector3<f64>,
        hit_check: impl Fn(&BlockPos, &Arc<Self>) -> bool,
    ) -> Option<(BlockPos, BlockDirection)> {
        if start_pos == end_pos {
            return None;
        }

        let adjust = -1.0e-7f64;
        let to = end_pos.lerp(&start_pos, adjust);
        let from = start_pos.lerp(&end_pos, adjust);

        let mut block = BlockPos::floored(from.x, from.y, from.z);

        if hit_check(&block, self) {
            let (collision, direction) = self.ray_outline_check(&block, from, to);
            if let Some(dir) = direction
                && collision
            {
                return Some((block, dir));
            }
        }

        let difference = to.sub(&from);

        let step = difference.sign();

        let delta = Vector3::new(
            if step.x == 0 {
                f64::MAX
            } else {
                (f64::from(step.x)) / difference.x
            },
            if step.y == 0 {
                f64::MAX
            } else {
                (f64::from(step.y)) / difference.y
            },
            if step.z == 0 {
                f64::MAX
            } else {
                (f64::from(step.z)) / difference.z
            },
        );

        let mut next = Vector3::new(
            delta.x
                * (if step.x > 0 {
                    1.0 - (from.x - from.x.floor())
                } else {
                    from.x - from.x.floor()
                }),
            delta.y
                * (if step.y > 0 {
                    1.0 - (from.y - from.y.floor())
                } else {
                    from.y - from.y.floor()
                }),
            delta.z
                * (if step.z > 0 {
                    1.0 - (from.z - from.z.floor())
                } else {
                    from.z - from.z.floor()
                }),
        );

        while next.x <= 1.0 || next.y <= 1.0 || next.z <= 1.0 {
            let block_direction = match (next.x, next.y, next.z) {
                (x, y, z) if x < y && x < z => {
                    block.0.x += step.x;
                    next.x += delta.x;
                    if step.x > 0 {
                        BlockDirection::West
                    } else {
                        BlockDirection::East
                    }
                }
                (_, y, z) if y < z => {
                    block.0.y += step.y;
                    next.y += delta.y;
                    if step.y > 0 {
                        BlockDirection::Down
                    } else {
                        BlockDirection::Up
                    }
                }
                _ => {
                    block.0.z += step.z;
                    next.z += delta.z;
                    if step.z > 0 {
                        BlockDirection::North
                    } else {
                        BlockDirection::South
                    }
                }
            };

            if hit_check(&block, self) {
                let (collision, direction) = self.ray_outline_check(&block, from, to);
                if collision {
                    if let Some(dir) = direction {
                        return Some((block, dir));
                    }
                    return Some((block, block_direction));
                }
            }
        }

        None
    }

    /// Broadcasts a packet to all players who currently have the target chunk loaded.
    pub fn broadcast_to_chunk<P: ClientPacket>(&self, chunk_pos: Vector2<i32>, packet: &P) {
        let players = self.players.load();

        let recipients = players.iter().filter(|p| {
            p.watched_section
                .load()
                .is_within_distance(chunk_pos.x, chunk_pos.y)
        });

        let recipients_by_version = Self::collect_java_recipients_by_version(recipients);
        Self::broadcast_java_grouped(packet, recipients_by_version);
    }

    pub fn broadcast_to_chunk_bedrock<P: BClientPacket>(
        &self,
        chunk_pos: Vector2<i32>,
        packet: &P,
    ) {
        let players = self.players.load();
        let recipients = players.iter().filter_map(|player| {
            if player
                .watched_section
                .load()
                .is_within_distance(chunk_pos.x, chunk_pos.y)
                && let ClientPlatform::Bedrock(client) = player.client.as_ref()
            {
                return Some(client);
            }
            None
        });
        Self::broadcast_bedrock_grouped(packet, recipients);
    }

    pub fn broadcast_to_chunk_editioned<J: ClientPacket, B: BClientPacket>(
        &self,
        chunk_pos: Vector2<i32>,
        je_packet: &J,
        be_packet: &B,
    ) {
        let players = self.players.load();
        let mut java_recipients = Vec::new();
        let mut bedrock_recipients = Vec::new();

        let recipients = players.iter().filter(|p| {
            p.watched_section
                .load()
                .is_within_distance(chunk_pos.x, chunk_pos.y)
        });

        for p in recipients {
            match p.client.as_ref() {
                ClientPlatform::Java(_) => java_recipients.push(p),
                ClientPlatform::Bedrock(be_client) => bedrock_recipients.push(be_client),
            }
        }

        let recipients_by_version =
            Self::collect_java_recipients_by_version(java_recipients.into_iter());
        Self::broadcast_java_grouped(je_packet, recipients_by_version);
        Self::broadcast_bedrock_grouped(be_packet, bedrock_recipients.into_iter());
    }

    /// Broadcasts a packet to chunk watchers, excluding specific players.
    pub fn broadcast_to_chunk_except<P: ClientPacket>(
        &self,
        chunk_pos: Vector2<i32>,
        except: &[uuid::Uuid],
        packet: &P,
    ) {
        let players = self.players.load();

        let recipients = players.iter().filter(|p| {
            if except.contains(&p.get_entity().entity_uuid) {
                return false;
            }
            p.watched_section
                .load()
                .is_within_distance(chunk_pos.x, chunk_pos.y)
        });

        let recipients_by_version = Self::collect_java_recipients_by_version(recipients);
        Self::broadcast_java_grouped(packet, recipients_by_version);
    }

    pub fn broadcast_to_chunk_except_editioned<J: ClientPacket, B: BClientPacket>(
        &self,
        chunk_pos: Vector2<i32>,
        except: &[uuid::Uuid],
        je_packet: &J,
        be_packet: &B,
    ) {
        let players = self.players.load();
        let recipients = players.iter().filter(|p| {
            if except.contains(&p.get_entity().entity_uuid) {
                return false;
            }
            p.watched_section
                .load()
                .is_within_distance(chunk_pos.x, chunk_pos.y)
        });

        let mut java_recipients = Vec::new();
        let mut bedrock_recipients = Vec::new();

        for p in recipients {
            match p.client.as_ref() {
                ClientPlatform::Java(_) => java_recipients.push(p),
                ClientPlatform::Bedrock(be_client) => bedrock_recipients.push(be_client),
            }
        }

        let je_recipients_by_version =
            Self::collect_java_recipients_by_version(java_recipients.into_iter());
        Self::broadcast_java_grouped(je_packet, je_recipients_by_version);
        Self::broadcast_bedrock_grouped(be_packet, bedrock_recipients.into_iter());
    }

    pub fn emit_game_event(
        &self,
        event_key: impl AsRef<str> + Into<String>,
        position: Vector3<f64>,
    ) {
        self.emit_game_event_with_context(
            event_key,
            position,
            &game_event::GameEventContext {
                source_entity: None,
            },
        );
    }

    pub fn emit_game_event_with_context(
        &self,
        event_key: impl AsRef<str> + Into<String>,
        position: Vector3<f64>,
        context: &game_event::GameEventContext<'_>,
    ) {
        // Without a plugin listening, skip the event object and its `String`: this runs for every step and block change
        let server = self.server.upgrade().filter(|server| {
            server
                .plugin_manager
                .has_handlers::<crate::plugin::api::events::world::generic_game::GenericGameEvent>()
        });
        let Some(server) = server else {
            if let Some(kind) = pepo_data::game_event::GameEvent::from_name(event_key.as_ref()) {
                self.post_game_event(kind, position, context);
            }
            return;
        };
        let mut event = crate::plugin::api::events::world::generic_game::GenericGameEvent::new(
            event_key.into(),
            position,
        );
        server.plugin_manager.fire_blocking(&server, &mut event);
        if event.cancelled {
            return;
        }
        if let Some(kind) = pepo_data::game_event::GameEvent::from_name(&event.event_key) {
            self.post_game_event(kind, event.position, context);
        }
    }

    pub async fn unload(self: &Arc<Self>) {
        let mut event =
            crate::plugin::api::events::world::world_load::WorldUnloadEvent::new(self.clone());
        if let Some(server) = self.server.upgrade() {
            server.plugin_manager.fire(&server, &mut event).await;
        }
    }

    pub async fn save(&self) {
        self.save_forced_chunks();

        let entities = self.entities.load_full();
        self.save_entities_by_chunk(&entities, self.level.live_entity_chunk_positions())
            .await;

        let chunks: Vec<Vector2<i32>> = self
            .block_entities
            .iter()
            .map(|chunk_block_entities| *chunk_block_entities.key())
            .collect();
        for chunk_pos in chunks {
            self.save_block_entities(chunk_pos);
        }

        if let Ok(mut portal_poi) = self.portal_poi.try_lock() {
            let _ = portal_poi.save_all();
        }

        {
            let custom_data = self
                .custom_data
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if !custom_data.is_empty() {
                let custom_data_path = self
                    .level
                    .level_folder
                    .root_folder
                    .join("pumpkin_custom_data.nbt");
                let nbt = pepo_nbt::Nbt::from(custom_data.clone());
                let _ = std::fs::write(custom_data_path, nbt.write());
            }
        }

        self.level
            .should_save
            .store(true, std::sync::atomic::Ordering::Relaxed);
        self.level.level_channel.notify();

        let mut save_event = crate::plugin::api::events::world::world_save::WorldSaveEvent::new(
            format!("{:?}", self.dimension),
        );
        if let Some(server) = self.server.upgrade() {
            server.plugin_manager.fire(&server, &mut save_event).await;
        }
    }

    pub fn set_custom_data(&self, namespace: &str, key: &str, value: pepo_nbt::tag::NbtTag) {
        let mut custom_data = self
            .custom_data
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);

        let mut namespace_data = custom_data
            .child_tags
            .remove(namespace)
            .and_then(|tag| match tag {
                pepo_nbt::tag::NbtTag::Compound(compound) => Some(compound),
                _ => None,
            })
            .unwrap_or_default();

        namespace_data.child_tags.insert(key.into(), value);
        custom_data.child_tags.insert(
            namespace.into(),
            pepo_nbt::tag::NbtTag::Compound(namespace_data),
        );
    }

    pub fn get_custom_data(&self, namespace: &str, key: &str) -> Option<pepo_nbt::tag::NbtTag> {
        let custom_data = self
            .custom_data
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        custom_data
            .get(namespace)?
            .extract_compound()?
            .get(key)
            .cloned()
    }

    pub fn remove_custom_data(&self, namespace: &str, key: &str) {
        let mut custom_data = self
            .custom_data
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);

        let Some(pepo_nbt::tag::NbtTag::Compound(mut namespace_data)) =
            custom_data.child_tags.remove(namespace)
        else {
            return;
        };

        namespace_data.child_tags.remove(key);
        if !namespace_data.is_empty() {
            custom_data.child_tags.insert(
                namespace.into(),
                pepo_nbt::tag::NbtTag::Compound(namespace_data),
            );
        }
    }

    pub fn has_custom_data(&self, namespace: &str, key: &str) -> bool {
        self.get_custom_data(namespace, key).is_some()
    }

    pub fn set_block_entity_custom_data(
        &self,
        pos: &BlockPos,
        namespace: &str,
        key: &str,
        value: pepo_nbt::tag::NbtTag,
    ) {
        let mut entry = self.custom_block_entity_data.entry(*pos).or_default();
        let mut namespace_data = entry
            .child_tags
            .remove(namespace)
            .and_then(|tag| match tag {
                pepo_nbt::tag::NbtTag::Compound(compound) => Some(compound),
                _ => None,
            })
            .unwrap_or_default();

        namespace_data.child_tags.insert(key.into(), value);
        entry.child_tags.insert(
            namespace.into(),
            pepo_nbt::tag::NbtTag::Compound(namespace_data),
        );
    }

    pub fn get_block_entity_custom_data(
        &self,
        pos: &BlockPos,
        namespace: &str,
        key: &str,
    ) -> Option<pepo_nbt::tag::NbtTag> {
        self.custom_block_entity_data
            .get(pos)?
            .get(namespace)?
            .extract_compound()?
            .get(key)
            .cloned()
    }

    pub fn remove_block_entity_custom_data(&self, pos: &BlockPos, namespace: &str, key: &str) {
        if let Some(mut entry) = self.custom_block_entity_data.get_mut(pos) {
            let Some(pepo_nbt::tag::NbtTag::Compound(mut namespace_data)) =
                entry.child_tags.remove(namespace)
            else {
                return;
            };

            namespace_data.child_tags.remove(key);
            if !namespace_data.is_empty() {
                entry.child_tags.insert(
                    namespace.into(),
                    pepo_nbt::tag::NbtTag::Compound(namespace_data),
                );
            }
        }
    }

    pub fn has_block_entity_custom_data(&self, pos: &BlockPos, namespace: &str, key: &str) -> bool {
        self.get_block_entity_custom_data(pos, namespace, key)
            .is_some()
    }

    pub fn populate_chunk(&self, chunk_pos: Vector2<i32>) {
        let mut populate_event =
            crate::plugin::api::events::world::chunk_populate::ChunkPopulateEvent::new(chunk_pos);
        if let Some(server) = self.server.upgrade() {
            server
                .plugin_manager
                .fire_blocking(&server, &mut populate_event);
        }
    }

    pub fn unload_chunk(&self, chunk_pos: Vector2<i32>) {
        let mut unload_event =
            crate::plugin::api::events::world::chunk_unload::ChunkUnloadEvent::new(chunk_pos);
        if let Some(server) = self.server.upgrade() {
            server
                .plugin_manager
                .fire_blocking(&server, &mut unload_event);
        }
    }

    pub fn load_entities(&self, chunk_pos: Vector2<i32>, entity_count: usize) {
        let mut load_event =
            crate::plugin::api::events::world::entities_load::EntitiesLoadEvent::new(
                chunk_pos,
                entity_count,
            );
        if let Some(server) = self.server.upgrade() {
            server
                .plugin_manager
                .fire_blocking(&server, &mut load_event);
        }
    }

    pub fn unload_entities(&self, chunk_pos: Vector2<i32>, entity_count: usize) {
        let mut unload_event =
            crate::plugin::api::events::world::entities_unload::EntitiesUnloadEvent::new(
                chunk_pos,
                entity_count,
            );
        if let Some(server) = self.server.upgrade() {
            server
                .plugin_manager
                .fire_blocking(&server, &mut unload_event);
        }
    }

    #[must_use]
    pub fn get_loot_table(&self, key: &str) -> Option<crate::world::loot::LootTableHandle> {
        self.server.upgrade().map_or_else(
            || {
                let full_key = if key.contains(':') {
                    key.to_string()
                } else {
                    format!("minecraft:{key}")
                };
                pepo_data::loot_table::get_loot_table(key)
                    .or_else(|| pepo_data::loot_table::get_loot_table(&full_key))
                    .map(crate::world::loot::LootTableHandle::Static)
            },
            |server| server.datapack_manager.get_loot_table(key),
        )
    }

    pub fn generate_loot(&self, loot_table: String) {
        let mut loot_event =
            crate::plugin::api::events::world::loot_generate::LootGenerateEvent::new(loot_table);
        if let Some(server) = self.server.upgrade() {
            server
                .plugin_manager
                .fire_blocking(&server, &mut loot_event);
        }
    }

    pub fn skip_time(&self, skip_amount: i64) {
        let mut time_event =
            crate::plugin::api::events::world::time_skip::TimeSkipEvent::new(skip_amount);
        if let Some(server) = self.server.upgrade() {
            server
                .plugin_manager
                .fire_blocking(&server, &mut time_event);
        }
    }

    pub fn trigger_raid(&self, pos: BlockPos) {
        let mut raid_event =
            crate::plugin::api::events::raid::raid_trigger::RaidTriggerEvent::new(pos);
        if let Some(server) = self.server.upgrade() {
            server
                .plugin_manager
                .fire_blocking(&server, &mut raid_event);
        }
    }

    pub fn spawn_raid_wave(&self, wave: u32, pos: BlockPos) {
        let mut wave_event =
            crate::plugin::api::events::raid::raid_spawn_wave::RaidSpawnWaveEvent::new(wave, pos);
        if let Some(server) = self.server.upgrade() {
            server
                .plugin_manager
                .fire_blocking(&server, &mut wave_event);
        }
    }

    pub fn finish_raid(&self, victory: bool) {
        let mut raid_event =
            crate::plugin::api::events::raid::raid_finish::RaidFinishEvent::new(victory);
        if let Some(server) = self.server.upgrade() {
            server
                .plugin_manager
                .fire_blocking(&server, &mut raid_event);
        }
    }

    pub fn stop_raid(&self, reason: String) {
        let mut raid_event =
            crate::plugin::api::events::raid::raid_stop::RaidStopEvent::new(reason);
        if let Some(server) = self.server.upgrade() {
            server
                .plugin_manager
                .fire_blocking(&server, &mut raid_event);
        }
    }

    pub fn async_structure_generate(
        &self,
        world_name: String,
        structure_name: String,
        pos: BlockPos,
    ) {
        let mut event = crate::plugin::api::events::world::async_structure_generate::AsyncStructureGenerateEvent::new(
            world_name,
            structure_name,
            pos,
        );
        if let Some(server) = self.server.upgrade() {
            server.plugin_manager.fire_blocking(&server, &mut event);
        }
    }

    pub fn async_structure_spawn(&self, world_name: String, structure_name: String, pos: BlockPos) {
        let mut event =
            crate::plugin::api::events::world::async_structure_spawn::AsyncStructureSpawnEvent::new(
                world_name,
                structure_name,
                pos,
            );
        if let Some(server) = self.server.upgrade() {
            server.plugin_manager.fire_blocking(&server, &mut event);
        }
    }
}

impl BlockAccessor for World {
    fn get_block(&self, position: &BlockPos) -> &'static Block {
        self.get_block_state_id_if_loaded(position)
            .map_or(&Block::AIR, Block::from_state_id)
    }
    fn get_block_state(&self, position: &BlockPos) -> &'static BlockState {
        self.get_block_state_id_if_loaded(position)
            .map_or(Block::AIR.default_state, BlockState::from_id)
    }

    fn get_block_state_id(&self, position: &BlockPos) -> BlockStateId {
        self.get_block_state_id_if_loaded(position)
            .unwrap_or(Block::AIR.default_state.id)
    }

    fn get_block_and_state(&self, position: &BlockPos) -> (&'static Block, &'static BlockState) {
        let id = self
            .get_block_state_id_if_loaded(position)
            .unwrap_or(Block::AIR.default_state.id);
        BlockState::from_id_with_block(id)
    }
}

fn bedrock_block_breaking_rate(speed: f32) -> i32 {
    (speed.clamp(0.0, 1.0) * f32::from(u16::MAX)) as i32
}

/// Fixed radius-8 spawning footprint around every player that loads chunks,
/// independent of simulation distance.
fn natural_spawn_chunk_count(player_chunks: impl Iterator<Item = Vector2<i32>>) -> i32 {
    let offsets =
        pepo_data::chunk_view_lut::get_chebyshev_square(natural_spawner::SPAWN_DISTANCE_CHUNK);
    let mut chunks = FxHashSet::default();
    for center in player_chunks {
        for &(dx, dz) in offsets {
            chunks.insert(center.add_raw(i32::from(dx), i32::from(dz)));
        }
    }
    chunks.len() as i32
}

#[derive(Default)]
struct NaturalSpawnChunkCache {
    player_chunks: Vec<Vector2<i32>>,
    count: i32,
}

impl NaturalSpawnChunkCache {
    fn count(&mut self, mut player_chunks: Vec<Vector2<i32>>) -> i32 {
        player_chunks.sort_unstable_by_key(|pos| (pos.x, pos.y));
        if self.player_chunks != player_chunks {
            self.count = natural_spawn_chunk_count(player_chunks.iter().copied());
            self.player_chunks = player_chunks;
        }
        self.count
    }
}

/// Vanilla `ServerChunkCache.tickChunks` gates persistent categories on game
/// time, so daylight changes do not shift the 400-tick schedule.
fn spawn_persistent(world: &World) -> bool {
    world.get_world_age() % 400 == 0
}

fn spawn_list_for_tick(
    world: &World,
    spawn_state: &SpawnState,
    spawn_mobs: bool,
    spawn_enemies: bool,
) -> Vec<&'static MobCategory> {
    let spawn_passives = spawn_persistent(world) && spawn_mobs;
    natural_spawner::get_filtered_spawning_categories(
        spawn_state,
        spawn_mobs,
        spawn_enemies,
        spawn_passives,
    )
}

pub struct WorldPortal(pub Arc<World>);

// Pure Beauty :cap:
impl WorldPortalExt for WorldPortal {
    fn can_place_at(
        &self,
        block: &pepo_data::Block,
        state: &BlockState,
        block_accessor: &dyn BlockAccessor,
        block_pos: &BlockPos,
    ) -> bool {
        self.0.block_registry.can_place_at(
            None,
            None,
            block_accessor,
            None,
            block,
            state,
            block_pos,
            None,
            None,
        )
    }

    fn mirror(&self, block: &Block, state_id: BlockStateId, mirror: Mirror) -> &'static BlockState {
        self.0.block_registry.mirror(block, state_id, mirror)
    }

    fn rotate(
        &self,
        block: &Block,
        state_id: BlockStateId,
        rotation: Rotation,
    ) -> &'static BlockState {
        self.0.block_registry.rotate(block, state_id, rotation)
    }

    fn spawn_mobs_for_chunk_generation(
        &self,
        cache: &mut dyn GenerationCache,
        _biome: &'static Biome,
        _chunk_x: i32,
        _chunk_z: i32,
    ) {
        // The chunk is not part of the level yet; `World::spawn_pending_chunk_mobs` spawns once it is.
        cache.get_center_chunk_mut().pending_mob_spawn = true;
    }

    fn spawn_structure_entities(&self, entities: Vec<(NbtCompound, &'static Biome)>) {
        for (mut nbt, biome) in entities {
            nbt.child_tags.remove("UUID");
            if let Some(entity) = load_static_entity_from_nbt(&nbt, Vector3::default(), &self.0) {
                if let Some(mob) = entity.get_mob() {
                    mob.finalize_spawn_in_biome(biome);
                }
                self.0.spawn_entity(entity);
            }
        }
    }
}

struct CubicCurve {
    a: f32,
    b: f32,
    c: f32,
}

impl CubicCurve {
    fn new(v1: f32, v2: f32) -> Self {
        Self {
            a: 3.0 * v1 - 3.0 * v2 + 1.0,
            b: -6.0 * v1 + 3.0 * v2,
            c: 3.0 * v1,
        }
    }

    fn sample(&self, t: f32) -> f32 {
        ((self.a * t + self.b) * t + self.c) * t
    }

    fn sample_gradient(&self, t: f32) -> f32 {
        (3.0 * self.a * t + 2.0 * self.b) * t + self.c
    }
}

/// Calculates the celestial (sun) angle fraction in `[0.0, 1.0]`.
/// Matches vanilla 26.2 `EnvironmentAttributes.SUN_ANGLE` easing with `symmetricCubicBezier(0.362, 0.241)`.
#[must_use]
pub fn calculate_celestial_angle(time_of_day: i64) -> f32 {
    let ticks = time_of_day.rem_euclid(24000);
    let alpha = if ticks < 6000 {
        (ticks + 18000) as f32 / 24000.0
    } else {
        (ticks - 6000) as f32 / 24000.0
    };

    let x_curve = CubicCurve::new(0.362, 0.638);
    let y_curve = CubicCurve::new(0.241, 0.759);

    let mut t = alpha;
    let mut solved = false;
    for _ in 0..4 {
        let error = x_curve.sample(t) - alpha;
        if error.abs() < 1e-5 {
            solved = true;
            break;
        }
        let gradient = x_curve.sample_gradient(t);
        if gradient < 1e-5 {
            break;
        }
        t -= (error / gradient).clamp(-0.25, 0.25);
    }

    if !solved {
        let mut t0 = 0.0f32;
        let mut t1 = 1.0f32;
        for _ in 0..64 {
            if t0 >= t1 {
                break;
            }
            let error = x_curve.sample(t) - alpha;
            if error.abs() < 1e-5 {
                break;
            }
            if error < 0.0 {
                t0 = t;
            } else {
                t1 = t;
            }
            t = f32::midpoint(t1, t0);
        }
    }

    y_curve.sample(t)
}

fn saving_vehicle(entity: &dyn EntityBase) -> Option<Arc<dyn EntityBase>> {
    entity
        .get_entity()
        .get_vehicle()
        .filter(|vehicle| vehicle.get_player().is_none() && !vehicle.get_entity().is_removed())
}

fn is_saved_as_passenger(entity: &dyn EntityBase) -> bool {
    saving_vehicle(entity).is_some()
}

fn saved_chunk_pos(entity: &dyn EntityBase) -> Vector2<i32> {
    saving_vehicle(entity).map_or_else(
        || entity.get_entity().chunk_pos.load(),
        |vehicle| saved_chunk_pos(vehicle.as_ref()),
    )
}

/// A live chunk's records were already spawned, so `fresh` replaces them. Otherwise the
/// records are the only copy of unspawned entities, so they stay and are only replaced by UUID.
fn merge_entity_records(data: &mut Vec<NbtCompound>, live: bool, fresh: Vec<NbtCompound>) {
    if live {
        *data = fresh;
        return;
    }

    for record in fresh {
        if let Some(uuid) = record.get_uuid("UUID") {
            data.retain(|existing| existing.get_uuid("UUID") != Some(uuid));
        }
        data.push(record);
    }
}

fn block_entity_nbt(block_entity: &dyn BlockEntity) -> NbtCompound {
    let mut nbt = NbtCompound::new();
    block_entity.write_internal(&mut nbt);
    nbt
}

#[cfg(test)]
mod tests {
    use pepo_data::{
        Block,
        block_properties::{ChestLikeProperties, ChestType, HorizontalFacing, WaterLikeProperties},
        fluid::Fluid,
    };
    use pepo_nbt::compound::NbtCompound;
    use pepo_util::math::position::BlockPos;
    use pepo_util::math::vector2::Vector2;
    use uuid::Uuid;

    use super::{
        NaturalSpawnChunkCache, World, bedrock_block_breaking_rate, bedrock_chest_block_actor,
        merge_entity_records, natural_spawn_chunk_count, spawn_list_for_tick,
    };

    fn record(uuid: Option<Uuid>, id: &str) -> NbtCompound {
        let mut nbt = NbtCompound::new();
        nbt.put_string("id", id.to_string());
        if let Some(uuid) = uuid {
            nbt.put_uuid("UUID", uuid);
        }
        nbt
    }

    fn ids(data: &[NbtCompound]) -> Vec<&str> {
        data.iter()
            .filter_map(|record| record.get_string("id"))
            .collect()
    }

    #[test]
    fn merge_entity_records_replaces_everything_in_a_live_chunk() {
        let stale = Uuid::from_u128(1);
        let fresh = Uuid::from_u128(2);
        let mut data = vec![record(Some(stale), "minecraft:piglin")];

        merge_entity_records(
            &mut data,
            true,
            vec![record(Some(fresh), "minecraft:zombie")],
        );

        assert_eq!(ids(&data), ["minecraft:zombie"]);
        assert_eq!(data[0].get_uuid("UUID"), Some(fresh));
    }

    #[test]
    fn merge_entity_records_empties_a_live_chunk_with_no_entities_left() {
        let mut data = vec![
            record(Some(Uuid::from_u128(1)), "minecraft:piglin"),
            record(Some(Uuid::from_u128(2)), "minecraft:zombie"),
        ];

        merge_entity_records(&mut data, true, Vec::new());

        assert!(data.is_empty());
    }

    #[test]
    fn merge_entity_records_keeps_unspawned_records_of_a_dormant_chunk() {
        let dormant = Uuid::from_u128(1);
        let mut data = vec![record(Some(dormant), "minecraft:piglin")];

        merge_entity_records(
            &mut data,
            false,
            vec![record(Some(Uuid::from_u128(2)), "minecraft:zombie")],
        );

        assert_eq!(ids(&data), ["minecraft:piglin", "minecraft:zombie"]);
    }

    #[test]
    fn merge_entity_records_replaces_a_same_uuid_record_of_a_dormant_chunk() {
        let shared = Uuid::from_u128(1);
        let mut data = vec![
            record(Some(shared), "minecraft:piglin"),
            record(Some(Uuid::from_u128(2)), "minecraft:zombie"),
        ];

        merge_entity_records(
            &mut data,
            false,
            vec![record(Some(shared), "minecraft:hoglin")],
        );

        assert_eq!(ids(&data), ["minecraft:zombie", "minecraft:hoglin"]);
        assert_eq!(
            data.iter()
                .filter(|r| r.get_uuid("UUID") == Some(shared))
                .count(),
            1
        );
    }

    #[test]
    fn merge_entity_records_never_matches_a_record_without_a_uuid() {
        let mut data = vec![record(None, "minecraft:piglin")];

        merge_entity_records(&mut data, false, vec![record(None, "minecraft:zombie")]);

        assert_eq!(ids(&data), ["minecraft:piglin", "minecraft:zombie"]);
    }

    #[test]
    fn merge_entity_records_is_idempotent_on_a_dormant_chunk() {
        let uuid = Uuid::from_u128(1);
        let mut data = Vec::new();

        for _ in 0..3 {
            merge_entity_records(
                &mut data,
                false,
                vec![record(Some(uuid), "minecraft:piglin")],
            );
        }

        assert_eq!(ids(&data), ["minecraft:piglin"]);
    }

    #[test]
    fn liquid_block_states_preserve_source_flow_and_falling_depths() {
        // Liquid block level and fluid amount are different: all falling levels
        // resolve to amount 8, rather than wrapping through the fluid state array.
        let amounts = [8, 7, 6, 5, 4, 3, 2, 1, 8, 8, 8, 8, 8, 8, 8, 8];
        for (block, expected_fluid) in [
            (&Block::WATER, &Fluid::FLOWING_WATER),
            (&Block::LAVA, &Fluid::FLOWING_LAVA),
        ] {
            for (level, amount) in amounts.into_iter().enumerate() {
                let id = WaterLikeProperties { level: level as u8 }.to_state_id(block);
                let (fluid, state) = World::fluid_state_from_block_state(id);
                assert_eq!(fluid.id, expected_fluid.id);
                assert_eq!(state.level, amount);
                assert!((state.height - f32::from(amount) / 9.0).abs() < f32::EPSILON);
                assert_eq!(state.is_source, level == 0);
                assert_eq!(state.is_still, level == 0);
                assert_eq!(state.falling, level >= 8);
                assert!(!state.is_empty);
                assert_eq!(
                    state.block_state_id,
                    WaterLikeProperties {
                        level: level.min(8) as u8
                    }
                    .to_state_id(block)
                );
            }
        }
    }

    #[test]
    fn aquatic_and_waterlogged_blocks_contain_source_water() {
        let wet_stairs = Block::OAK_STAIRS
            .set_waterlogged(Block::OAK_STAIRS.default_state.id, true)
            .unwrap();
        for id in [
            Block::KELP.default_state.id,
            Block::KELP_PLANT.default_state.id,
            Block::SEAGRASS.default_state.id,
            Block::TALL_SEAGRASS.default_state.id,
            Block::BUBBLE_COLUMN.default_state.id,
            wet_stairs,
        ] {
            let (fluid, state) = World::fluid_state_from_block_state(id);
            assert!(fluid.matches_type(&Fluid::WATER));
            assert!(state.is_source && state.is_still && !state.is_empty && !state.falling);
            assert_eq!(state.level, 8);
            assert!((state.height - 8.0 / 9.0).abs() < f32::EPSILON);
        }

        for block in [&Block::AIR, &Block::OAK_STAIRS, &Block::WATER_CAULDRON] {
            let (fluid, state) = World::fluid_state_from_block_state(block.default_state.id);
            assert_eq!(fluid.id, Fluid::EMPTY.id);
            assert!(state.is_empty);
            assert_eq!(state.height, 0.0);
        }
    }

    #[test]
    fn a_shapeless_block_never_stops_a_ray() {
        // The ray always starts inside a block, usually air, and that block must not
        // count as a hit or every raycast would stop where it began.
        let pos = BlockPos::new(10, 64, 10);
        let from = pepo_util::math::vector3::Vector3::new(10.5, 64.5, 10.5);
        let to = pepo_util::math::vector3::Vector3::new(20.5, 64.5, 10.5);

        assert!(
            super::World::clip_outline_shapes(Block::AIR.default_state, &pos, from, to).is_none()
        );
        assert!(
            super::World::clip_outline_shapes(Block::STONE.default_state, &pos, from, to).is_some()
        );
    }

    #[test]
    fn bedrock_block_breaking_rate_uses_progress_per_tick() {
        assert_eq!(bedrock_block_breaking_rate(0.0), 0);
        assert_eq!(bedrock_block_breaking_rate(1.0 / 30.0), 2_184);
        assert_eq!(bedrock_block_breaking_rate(1.0), 65_535);
    }

    #[test]
    fn bedrock_double_chest_block_actor_identifies_pair_and_lead() {
        let position = BlockPos::new(5, 64, 7);
        let properties = ChestLikeProperties {
            facing: HorizontalFacing::North,
            r#type: ChestType::Right,
            waterlogged: false,
        };
        let actor =
            bedrock_chest_block_actor(properties.to_state_id(&Block::CHEST), position).unwrap();

        assert_eq!(actor.get_int("pairx"), Some(4));
        assert_eq!(actor.get_int("pairz"), Some(7));
        assert_eq!(actor.get_bool("pairlead"), Some(true));
    }

    #[test]
    fn game_rules_registry() {
        use pepo_data::game_rules::{GameRule, GameRuleRegistry, GameRuleValue};

        let mut registry = GameRuleRegistry::default();
        match registry.get(&GameRule::KeepInventory) {
            GameRuleValue::Bool(v) => assert!(!v),
            GameRuleValue::Int(_) => panic!("expected bool"),
        }

        match registry.get_mut(&GameRule::KeepInventory) {
            GameRuleValue::Bool(v) => *v = true,
            GameRuleValue::Int(_) => panic!("expected bool"),
        }

        match registry.get(&GameRule::KeepInventory) {
            GameRuleValue::Bool(v) => assert!(v),
            GameRuleValue::Int(_) => panic!("expected bool"),
        }

        match registry.get(&GameRule::RandomTickSpeed) {
            GameRuleValue::Int(v) => assert_eq!(*v, 3),
            GameRuleValue::Bool(_) => panic!("expected int"),
        }

        match registry.get_mut(&GameRule::RandomTickSpeed) {
            GameRuleValue::Int(v) => *v = 20,
            GameRuleValue::Bool(_) => panic!("expected int"),
        }

        match registry.get(&GameRule::RandomTickSpeed) {
            GameRuleValue::Int(v) => assert_eq!(*v, 20),
            GameRuleValue::Bool(_) => panic!("expected int"),
        }
    }

    #[tokio::test]
    async fn listener_collision_changes_in_ticking_chunks_invalidate_nearby_routes()
    -> Result<(), Box<dyn std::error::Error>> {
        use crate::entity::{
            Entity,
            ai::{
                pathfinder::{Navigator, node::Node, path::Path},
                test_support::world,
            },
            passive::cow::CowEntity,
        };
        use pepo_data::entity::EntityType;
        use pepo_util::math::{vector2::Vector2, vector3::Vector3};
        use pepo_world::{chunk::ChunkData, world::BlockFlags};
        use std::sync::Arc;

        let folder = tempfile::tempdir()?;
        let world = world(&folder);
        world
            .level_time
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .world_age = 21;
        let chunk = Vector2::new(0, 0);
        world
            .level
            .loaded_chunks
            .insert(chunk, ChunkData::empty_sync(0, 0));
        let cow = CowEntity::new(Entity::new(
            world.clone(),
            Vector3::new(0.5, 64.0, 0.5),
            &EntityType::COW,
        ));
        cow.mob_entity.set_no_ai(true);
        let mut route = Path::new(
            vec![
                Node::new(BlockPos::new(0, 64, 0)),
                Node::new(BlockPos::new(4, 64, 0)),
                Node::new(BlockPos::new(8, 64, 0)),
            ],
            BlockPos::new(8, 64, 0),
            true,
        );
        route.set_next_node_index(1);
        {
            let mut nav = cow
                .mob_entity
                .navigator
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            *nav = Navigator::flying();
            nav.move_to_path(Some(route), 1.0, &cow.mob_entity.living_entity)
        };
        world.entities.store(Arc::new(vec![cow.clone()]));
        let next_node_index = || {
            cow.mob_entity
                .navigator
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .get_path()
                .map(Path::get_next_node_index)
        };
        let near = BlockPos::new(4, 64, 0);
        let flags = BlockFlags::NOTIFY_LISTENERS
            | BlockFlags::SKIP_BLOCK_ADDED_CALLBACK
            | BlockFlags::UPDATE_KNOWN_SHAPE;
        world.set_block_state(&near, Block::STONE.default_state.id, flags);
        assert_eq!(next_node_index(), Some(1));
        world
            .forced_chunks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(chunk);
        world.update_active_chunks();
        world.set_block_state(&near, Block::DIRT.default_state.id, flags);
        world.set_block_state(
            &near,
            Block::AIR.default_state.id,
            flags & !BlockFlags::NOTIFY_LISTENERS,
        );
        world.set_block_state(
            &BlockPos::new(15, 64, 0),
            Block::STONE.default_state.id,
            flags,
        );
        assert_eq!(next_node_index(), Some(1));
        world.set_block_state(&near, Block::STONE.default_state.id, flags);
        let index = next_node_index();
        world.level.shutdown().await;
        assert_eq!(index, Some(0));
        assert!(cow.mob_entity.is_no_ai());
        Ok(())
    }
    #[tokio::test]
    async fn removal_clears_brain_memories_after_unload_serialization()
    -> Result<(), Box<dyn std::error::Error>> {
        use crate::entity::{
            Entity, EntityBase, RemovalReason,
            ai::{
                brain::memory::{GlobalPos, types},
                test_support::world,
            },
            passive::cow::CowEntity,
        };
        use pepo_data::{dimension::Dimension, entity::EntityType};
        use pepo_util::math::{vector2::Vector2, vector3::Vector3};
        use std::sync::Arc;
        for unload in [false, true] {
            let folder = tempfile::tempdir()?;
            let world = world(&folder);
            let cow = CowEntity::new(Entity::new(
                world.clone(),
                Vector3::new(0.5, 64.0, 0.5),
                &EntityType::COW,
            ));
            cow.mob_entity.with_brain(cow.as_ref(), |brain| {
                brain.register_memory(types::HOME.id());
                brain.set(
                    types::HOME,
                    GlobalPos::new(&Dimension::OVERWORLD, BlockPos::new(3, 64, 4)),
                );
            });
            world.entities.store(Arc::new(vec![cow.clone()]));
            if unload {
                world.remove_entities_in_chunks([Vector2::new(0, 0)]).await;
                let chunk = world.level.get_entity_chunk(Vector2::new(0, 0)).await;
                let saved_home = {
                    let records = chunk
                        .data
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    records
                        .first()
                        .and_then(|record| record.get_compound("Brain"))
                        .and_then(|brain| brain.get_compound("memories"))
                        .is_some_and(|memories| memories.get(types::HOME.id().name()).is_some())
                };
                assert!(saved_home);
                assert!(
                    cow.get_entity().removal_reason.load() == Some(RemovalReason::UnloadedToChunk)
                );
                cow.get_entity().remove();
                assert!(
                    cow.get_entity().removal_reason.load() == Some(RemovalReason::UnloadedToChunk)
                );
            } else {
                cow.get_entity().remove();
            }
            let retained_memory = cow.mob_entity.with_brain(cow.as_ref(), |brain| {
                brain.has_memory_value(types::HOME.id())
            });
            assert!(!retained_memory);
            assert!(cow.get_entity().is_removed());
            assert!(world.get_entity_by_id(cow.get_entity().entity_id).is_none());
            world.level.shutdown().await;
        }
        Ok(())
    }
    #[tokio::test]
    async fn removing_a_wither_clears_its_bossbar_registration_without_dropping_loot()
    -> Result<(), Box<dyn std::error::Error>> {
        use crate::entity::{
            Entity, EntityBase, ai::test_support::world, boss::wither::WitherEntity,
        };
        use pepo_data::entity::EntityType;
        use pepo_util::math::vector3::Vector3;
        use std::sync::Arc;
        let folder = tempfile::tempdir()?;
        let world = world(&folder);
        let wither = WitherEntity::new(Entity::new(
            world.clone(),
            Vector3::new(0.0, 64.0, 0.0),
            &EntityType::WITHER,
        ));
        wither
            .bossbar_players
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(uuid::Uuid::new_v4());
        world.entities.store(Arc::new(vec![wither.clone()]));
        wither.get_entity().remove();
        let empty = wither
            .bossbar_players
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_empty();
        let no_entities = world.entities.load().is_empty();
        world.level.shutdown().await;
        assert!(empty);
        assert!(no_entities);
        Ok(())
    }

    #[test]
    fn natural_spawn_cap_uses_fixed_eight_chunk_radius() {
        assert_eq!(
            natural_spawn_chunk_count([Vector2::new(0, 0)].into_iter()),
            289
        );
        assert_eq!(
            natural_spawn_chunk_count([Vector2::new(0, 0), Vector2::new(1, 0)].into_iter()),
            306
        );
    }

    #[test]
    fn natural_spawn_chunk_cache_invalidates_when_players_move() {
        let mut cache = NaturalSpawnChunkCache::default();
        assert_eq!(cache.count(vec![Vector2::new(0, 0)]), 289);
        assert_eq!(
            cache.count(vec![Vector2::new(0, 0), Vector2::new(1, 0)]),
            306
        );
        assert_eq!(cache.count(vec![Vector2::new(1, 0)]), 289);
    }

    #[tokio::test]
    async fn passive_cadence_selects_persistent_categories_by_world_age()
    -> Result<(), Box<dyn std::error::Error>> {
        use crate::world::natural_spawner::SpawnState;
        use pepo_data::entity::MobCategory;

        let folder = tempfile::tempdir()?;
        let world = crate::entity::ai::test_support::world(&folder);
        let mut state = SpawnState::empty();
        state.set_spawnable_chunk_count(289);

        world
            .level_time
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .load_from(400, 1);
        let categories = spawn_list_for_tick(&world, &state, true, false);
        assert!(
            !categories
                .iter()
                .any(|category| category.id == MobCategory::CREATURE.id)
        );

        world
            .level_time
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .load_from(1, 400);
        let categories = spawn_list_for_tick(&world, &state, true, false);
        assert!(
            categories
                .iter()
                .any(|category| category.id == MobCategory::CREATURE.id)
        );

        world.level.shutdown().await;
        Ok(())
    }
}
