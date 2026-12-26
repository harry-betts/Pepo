use crate::chunk_system::{ChunkListener, ChunkLoading, GenerationSchedule, LevelChannel};
use crate::generation::generator::WorldGenerator;
use crate::lighting::DynamicLightEngine;
use crate::{
    chunk::{
        ChunkData, ChunkEntityData, ChunkReadingError,
        io::{
            Dirtiable, FileIO, LoadedData,
            file_manager::{ChunkFileManager, LevelFileIO},
        },
    },
    generation::get_world_gen_with_all_settings,
    tick::{OrderedTick, ScheduledTick, TickPriority, order},
    world::WorldPortalExt,
};
use arc_swap::ArcSwap;
use crossbeam::queue::SegQueue;
use dashmap::{DashMap, Entry};
use pepo_config::{chunk::ChunkConfig, lighting::LightingEngineConfig, world::LevelConfig};
use pepo_data::biome::Biome;
use pepo_data::dimension::Dimension;
use pepo_data::{Block, BlockStateId, fluid::Fluid};
use pepo_util::math::{position::BlockPos, vector2::Vector2};
use pepo_util::world_seed::Seed;
use rustc_hash::FxBuildHasher;
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::Duration;
use std::{
    path::PathBuf,
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
    thread,
};
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;
use tracing::{debug, error, info, trace, warn};
// use tokio::runtime::Handle;
use tokio::{
    select,
    sync::{
        mpsc::{self, Receiver},
        oneshot,
    },
    task::JoinHandle,
};
use tokio_util::task::TaskTracker;

pub type SyncChunk = Arc<ChunkData>;
pub type SyncEntityChunk = Arc<ChunkEntityData>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadedChunkChange {
    Loaded(Vector2<i32>),
    Unloaded(Vector2<i32>),
}

pub type ChunkSaver = LevelFileIO<ChunkData>;

pub type EntitySaver = LevelFileIO<ChunkEntityData>;

/// A force ticket that is removed when this is dropped.
struct ForceTicket<'a> {
    level: &'a Level,
    pos: Vector2<i32>,
}

impl<'a> ForceTicket<'a> {
    fn new(level: &'a Level, pos: Vector2<i32>) -> Self {
        let mut lock = level
            .chunk_loading
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        lock.add_force_ticket(pos);
        lock.send_change();
        drop(lock);
        Self { level, pos }
    }
}

impl Drop for ForceTicket<'_> {
    fn drop(&mut self) {
        let mut lock = self
            .level
            .chunk_loading
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        lock.remove_force_ticket(self.pos);
        lock.send_change();
    }
}

/// The `Level` module provides functionality for working with chunks within or outside a Minecraft world.
///
/// Key features include:
///
/// - **Chunk Loading:** Efficiently loads chunks from disk.
/// - **Chunk Caching:** Stores accessed chunks in memory for faster access.
/// - **Chunk Generation:** Generates new chunks on-demand using a specified `WorldGenerator`.
///
/// For more details on world generation, refer to the `WorldGenerator` module.
pub struct Level {
    pub seed: Seed,
    pub world_portal: ArcSwap<Option<Arc<dyn WorldPortalExt>>>,
    pub level_folder: Arc<LevelFolder>,
    pub lighting_config: LightingEngineConfig,
    /// `world.decoration_passes` of the configuration (1 or 2).
    pub decoration_passes: u8,

    /// Counts the number of ticks that have been scheduled for this world
    schedule_tick_counts: AtomicU64,

    // Chunks that are paired with chunk watchers. When a chunk is no longer watched, it is removed
    // from the loaded chunks map and sent to the underlying ChunkIO
    pub loaded_chunks: Arc<DashMap<Vector2<i32>, SyncChunk, FxBuildHasher>>,
    pub(crate) loaded_chunk_changes: Arc<SegQueue<LoadedChunkChange>>,
    loaded_entity_chunks: Arc<DashMap<Vector2<i32>, SyncEntityChunk, FxBuildHasher>>,
    pub chunks_with_scheduled_ticks: Arc<dashmap::DashSet<Vector2<i32>>>,
    pub chunk_loading: Mutex<ChunkLoading>,

    chunk_watchers: Arc<DashMap<Vector2<i32>, usize>>,

    pub chunk_saver: Arc<ChunkSaver>,
    /// Probe results of "is this chunk an old chunk carrying `blending_data`" for the chunk blending (see
    /// `chunk_system::blending`); `None` = not old / not present.
    pub(crate) old_chunk_cache: DashMap<
        Vector2<i32>,
        Option<Arc<crate::generation::blender::blending_data::BlendingColumns>>,
        FxBuildHasher,
    >,
    entity_saver: Arc<EntitySaver>,

    pub world_gen: Arc<ArcSwap<WorldGenerator>>,

    /// Structure starts explorer maps already used (vanilla `StructureStart.references >= 1`), see `chunk::save_context`.
    referenced_starts: Arc<crate::chunk::save_context::ReferencedStarts>,
    /// The world's game time, for the `LastUpdate` of saved chunks.
    game_time: Arc<std::sync::atomic::AtomicI64>,

    /// Handles runtime lighting updates
    pub light_engine: DynamicLightEngine,

    /// Tracks tasks associated with this world instance
    tasks: TaskTracker,
    pub rt_handle: OnceLock<tokio::runtime::Handle>,
    pub chunk_system_tasks: TaskTracker,
    /// Notification that interrupts tasks for shutdown
    pub cancel_token: CancellationToken,

    pub shut_down_chunk_system: AtomicBool,
    pub should_save: AtomicBool,
    pub should_unload: AtomicBool,
    /// Whether periodic autosaving is enabled. Toggled by `/save-off` and `/save-on`;
    /// a manual `/save-all` still saves while this is `false`.
    pub save_enabled: AtomicBool,
    /// Number of ticks between autosave checks. If 0, autosave is disabled.
    pub autosave_ticks: u64,

    pending_entity_generations: Arc<DashMap<Vector2<i32>, Vec<oneshot::Sender<SyncEntityChunk>>>>,

    pub level_channel: Arc<LevelChannel>,
    pub thread_tracker: Mutex<Vec<thread::JoinHandle<()>>>,
    pub chunk_listener: Arc<ChunkListener>,
}

pub struct TickData {
    pub block_ticks: Vec<OrderedTick<&'static Block>>,
    pub fluid_ticks: Vec<OrderedTick<&'static Fluid>>,
}

pub struct LevelFolder {
    pub root_folder: PathBuf,
    pub dim_folder: PathBuf,
    pub region_folder: PathBuf,
    pub entities_folder: PathBuf,
    pub poi_folder: PathBuf,
}

impl Level {
    /// Diagnostics: per-structure heap accounting of all loaded chunks.
    #[must_use]
    #[expect(
        clippy::too_many_lines,
        reason = "one flat sequence that follows vanilla's source"
    )]
    pub fn memstat_report(&self) -> String {
        let mut n = 0usize;
        let (
            mut blocks,
            mut biomes,
            mut sky,
            mut blk,
            mut hm,
            mut meta,
            mut het,
            mut be,
            mut skyfull,
            mut blkfull,
        ) = (
            0usize, 0usize, 0usize, 0usize, 0usize, 0usize, 0usize, 0usize, 0usize, 0usize,
        );
        let mut uniform_skyfull = 0usize;
        let mut sections = 0usize;
        for e in self.loaded_chunks.iter() {
            let c = e.value();
            n += 1;
            meta += std::mem::size_of::<ChunkData>() + std::mem::size_of::<usize>() * 2;
            let b = c
                .section
                .block_sections
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            sections += b.len();
            meta += b.len() * std::mem::size_of::<crate::chunk::palette::BlockPalette>();
            for s in b.iter() {
                let h = s.heap_bytes();
                blocks += h;
                if h > 0 {
                    het += 1;
                }
            }
            let bi = c
                .section
                .biome_sections
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            meta += bi.len() * std::mem::size_of::<crate::chunk::palette::BiomePalette>();
            for s in bi.iter() {
                biomes += s.heap_bytes();
            }
            if let Some(r) = c
                .section
                .random_tick_sections
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .as_ref()
            {
                meta += r.len() * 4;
            }
            let l = c
                .light_engine
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            sky += l.sky_light.len() * std::mem::size_of::<crate::chunk::format::LightContainer>();
            blk +=
                l.block_light.len() * std::mem::size_of::<crate::chunk::format::LightContainer>();
            for x in &l.sky_light {
                if let crate::chunk::format::LightContainer::Full(d) = x {
                    sky += d.len();
                    skyfull += 1;
                    if d.iter().all(|v| *v == d[0]) {
                        uniform_skyfull += 1;
                    }
                }
            }
            for x in &l.block_light {
                if let crate::chunk::format::LightContainer::Full(d) = x {
                    blk += d.len();
                    blkfull += 1;
                }
            }
            let h = c
                .heightmap
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            for m in [
                &h.world_surface,
                &h.motion_blocking,
                &h.motion_blocking_no_leaves,
            ] {
                if m.is_some() {
                    hm += 37 * 8;
                }
            }
            be += c
                .pending_block_entities
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .capacity()
                * 40;
        }
        let nn = n.max(1);
        format!(
            "MEMSTAT chunks={n} per-chunk bytes: blocks={} (hetero sections {:.1}/{:.1}) biomes={} sky={} (full {:.1}, uniform-full {:.1}) block_light={} (full {:.1}) heightmaps={} meta={} be_maps={}",
            blocks / nn,
            het as f64 / nn as f64,
            sections as f64 / nn as f64,
            biomes / nn,
            sky / nn,
            skyfull as f64 / nn as f64,
            uniform_skyfull as f64 / nn as f64,
            blk / nn,
            blkfull as f64 / nn as f64,
            hm / nn,
            meta / nn,
            be / nn,
        )
    }
}

impl Level {
    #[must_use]
    pub fn from_root_folder(
        level_config: &LevelConfig,
        root_folder: PathBuf,
        seed: i64,
        dimension: Dimension,
    ) -> Arc<Self> {
        // the built-in dimensions' generators live in `level.dat` (`WorldGenSettings.dimensions`)
        let generator = crate::world_info::data_files::read_world_gen_settings(&root_folder)
            .and_then(|wgs| {
                wgs.dimensions
                    .get(dimension.minecraft_name)
                    .map(|d| d.generator.clone())
            });
        Self::from_root_folder_with_generator(
            level_config,
            root_folder,
            seed,
            dimension,
            generator.as_ref(),
        )
    }

    /// Like [`Self::from_root_folder`] with an explicit generator: a data-pack dimension (vanilla `LevelStem`) brings
    /// its own, `None` is the dimension's default noise generator.
    #[expect(
        clippy::too_many_lines,
        reason = "one flat sequence that follows vanilla's source"
    )]
    pub fn from_root_folder_with_generator(
        level_config: &LevelConfig,
        root_folder: PathBuf,
        seed: i64,
        dimension: Dimension,
        generator: Option<&crate::world_info::Generator>,
    ) -> Arc<Self> {
        let (namespace, name) = match dimension.minecraft_name.split_once(':') {
            Some((ns, n)) => (ns, n),
            None => ("minecraft", dimension.minecraft_name),
        };

        // 26.2 canonical layout: root_folder/dimensions/<namespace>/<name>
        let canonical_dim_folder = root_folder.join("dimensions").join(namespace).join(name);

        // Check if canonical 26.2 folder exists, or fall back to pre-26.2 legacy folders
        let dim_folder = if canonical_dim_folder.exists() {
            canonical_dim_folder
        } else if dimension.minecraft_name == Dimension::OVERWORLD.minecraft_name
            && root_folder.join("region").exists()
        {
            root_folder.clone()
        } else if dimension.minecraft_name == Dimension::THE_NETHER.minecraft_name
            && root_folder.join("DIM-1").join("region").exists()
        {
            root_folder.join("DIM-1")
        } else if dimension.minecraft_name == Dimension::THE_END.minecraft_name
            && root_folder.join("DIM1").join("region").exists()
        {
            root_folder.join("DIM1")
        } else {
            canonical_dim_folder
        };

        let region_folder = dim_folder.join("region");
        let entities_folder = dim_folder.join("entities");
        let poi_folder = dim_folder.join("poi");

        let _ = std::fs::create_dir_all(&region_folder);
        let _ = std::fs::create_dir_all(&entities_folder);
        let _ = std::fs::create_dir_all(&poi_folder);

        let level_folder = Arc::new(LevelFolder {
            root_folder,
            dim_folder,
            region_folder,
            entities_folder,
            poi_folder,
        });

        let dim_min_y = dimension.min_y;
        let dim_height = dimension.height;
        let seed_value = seed;
        let world_gen = build_world_gen(
            generator,
            seed_value,
            dimension,
            generates_structures(&level_folder.root_folder),
        );
        let seed = Seed(seed_value as u64);

        let world_gen_cell = Arc::new(ArcSwap::new(world_gen));
        let referenced_starts = Arc::new(crate::chunk::save_context::ReferencedStarts::load(Some(
            level_folder
                .dim_folder
                .join("data")
                .join("pumpkin_structure_references.txt"),
        )));
        let game_time = Arc::new(std::sync::atomic::AtomicI64::new(0));
        let save_context: Arc<dyn crate::chunk::save_context::ChunkSaveContext> =
            Arc::new(LevelSaveContext {
                world_gen: world_gen_cell.clone(),
                referenced: referenced_starts.clone(),
                game_time: game_time.clone(),
            });

        let target_format =
            crate::chunk::io::converter::RegionFormat::from_config(&level_config.chunk);
        for folder in [&level_folder.region_folder, &level_folder.entities_folder] {
            let ctx: Option<&dyn crate::chunk::save_context::ChunkSaveContext> =
                (folder == &level_folder.region_folder).then(|| save_context.as_ref());
            match crate::chunk::io::converter::convert_folder_with(
                folder,
                &level_config.chunk,
                true,
                ctx,
            ) {
                Ok(stats) if stats.regions_converted > 0 => {
                    info!(
                        "Converted {} region(s) ({} chunk(s)) in {} to {} format",
                        stats.regions_converted,
                        stats.chunks_converted,
                        folder.display(),
                        target_format.name()
                    );
                }
                Ok(_) => {}
                Err(err) => {
                    error!(
                        "Failed converting region files in {} to {} format: {err}",
                        folder.display(),
                        target_format.name()
                    );
                }
            }
        }

        let chunk_saver = match &level_config.chunk {
            ChunkConfig::Linear => Arc::new(ChunkSaver::Linear(ChunkFileManager::new(()))),
            ChunkConfig::Anvil(config) => {
                Arc::new(ChunkSaver::Anvil(ChunkFileManager::new(config.clone())))
            }
            ChunkConfig::Pump => Arc::new(ChunkSaver::Pump(ChunkFileManager::new(()))),
        };
        let entity_saver = match &level_config.chunk {
            ChunkConfig::Linear => Arc::new(EntitySaver::Linear(ChunkFileManager::new(()))),
            ChunkConfig::Anvil(config) => {
                Arc::new(EntitySaver::Anvil(ChunkFileManager::new(config.clone())))
            }
            ChunkConfig::Pump => Arc::new(EntitySaver::Pump(ChunkFileManager::new(()))),
        };

        chunk_saver.set_save_context(save_context);

        let pending_entity_generations = Arc::new(DashMap::new());
        let level_channel = Arc::new(LevelChannel::new());
        let thread_tracker = Mutex::new(Vec::new());
        let listener = Arc::new(ChunkListener::new());
        let rt_handle = OnceLock::new();
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            let _ = rt_handle.set(handle);
        }

        let level_ref = Arc::new(Self {
            seed,
            world_portal: ArcSwap::new(Arc::new(None)),
            world_gen: world_gen_cell,
            referenced_starts,
            game_time,
            level_folder,
            lighting_config: level_config.lighting,
            decoration_passes: level_config.decoration_passes,
            light_engine: DynamicLightEngine::new(dim_min_y, dim_min_y + dim_height),
            chunk_saver,
            old_chunk_cache: DashMap::default(),
            entity_saver,
            schedule_tick_counts: AtomicU64::new(0),
            loaded_chunks: Arc::default(),
            loaded_chunk_changes: Arc::new(SegQueue::new()),
            loaded_entity_chunks: Arc::default(),
            chunks_with_scheduled_ticks: Arc::new(dashmap::DashSet::new()),
            chunk_loading: Mutex::new({
                let mut chunk_loading = ChunkLoading::new(level_channel.clone());
                chunk_loading.force_ring = level_config.forceload_ring;
                chunk_loading
            }),
            chunk_watchers: Arc::new(DashMap::new()),
            tasks: TaskTracker::new(),
            rt_handle,
            chunk_system_tasks: TaskTracker::new(),
            cancel_token: CancellationToken::new(),
            shut_down_chunk_system: AtomicBool::new(false),
            should_save: AtomicBool::new(false),
            should_unload: AtomicBool::new(false),
            save_enabled: AtomicBool::new(true),
            autosave_ticks: level_config.autosave_ticks,
            pending_entity_generations,
            level_channel: level_channel.clone(),
            thread_tracker,
            chunk_listener: listener.clone(),
        });

        if std::env::var_os("PEPO_MEMSTAT").is_some() {
            let weak = Arc::downgrade(&level_ref);
            let _ = thread::Builder::new()
                .name("memstat".into())
                .spawn(move || {
                    loop {
                        thread::sleep(Duration::from_secs(5));
                        let Some(l) = weak.upgrade() else { break };
                        if !l.loaded_chunks.is_empty() {
                            crate::trace_line(format_args!("{}", l.memstat_report()));
                        }
                    }
                });
        }

        GenerationSchedule::create(
            4,
            level_ref.clone(),
            level_channel,
            listener,
            level_ref
                .thread_tracker
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .as_mut(),
        );

        level_ref
    }

    /// Records the world's game time (saved chunks carry it as `LastUpdate`).
    pub fn set_game_time(&self, time: i64) {
        self.game_time.store(time, Ordering::Relaxed);
    }

    /// Whether an explorer map already used the structure start of `structure` in chunk `(x, z)` (vanilla
    /// `StructureStart.references >= 1`): remembered by this level, or read from the chunk when it was loaded.
    #[must_use]
    pub fn is_structure_start_referenced(
        &self,
        structure: pepo_data::structures::StructureKeys,
        x: i32,
        z: i32,
    ) -> bool {
        self.referenced_starts.contains(structure, x, z)
            || self
                .read_chunk_sync(&Vector2::new(x, z), |chunk| {
                    chunk.has_referenced_start(structure)
                })
                .unwrap_or(false)
    }

    /// Vanilla `StructureStart.addReference` (`tryAddReference`): the start was handed to an explorer map. Returns
    /// `false` when it had been used before.
    pub fn add_structure_start_reference(
        &self,
        structure: pepo_data::structures::StructureKeys,
        x: i32,
        z: i32,
    ) -> bool {
        if self.is_structure_start_referenced(structure, x, z) {
            return false;
        }
        self.referenced_starts.add(structure, x, z)
    }

    pub fn set_world_gen(&self, generator: Arc<WorldGenerator>) {
        self.world_gen.store(generator);
    }

    #[must_use]
    pub fn world_gen(&self) -> Arc<WorldGenerator> {
        self.world_gen.load_full()
    }

    pub fn spawn_entity_generation(self: &Arc<Self>, pos: Vector2<i32>) {
        let arc_chunk = Arc::new(ChunkEntityData {
            x: pos.x,
            z: pos.y,
            data: std::sync::Mutex::new(Vec::new()),
            live: AtomicBool::new(false),
            dirty: AtomicBool::new(false),
        });

        self.loaded_entity_chunks.insert(pos, arc_chunk.clone());

        if let Some((_, waiters)) = self.pending_entity_generations.remove(&pos) {
            for tx in waiters {
                let _ = tx.send(arc_chunk.clone());
            }
        }
    }

    /// Spawns a task associated with this world. All tasks spawned with this method are awaited
    /// when the client. This means tasks should complete in a reasonable (no looping) amount of time.
    pub fn spawn_task<F>(&self, task: F) -> Option<JoinHandle<F::Output>>
    where
        F: Future + Send + 'static,
        F::Output: Send + 'static,
    {
        if let Some(handle) = self.rt_handle.get() {
            Some(self.tasks.spawn_on(task, handle))
        } else if let Ok(handle) = tokio::runtime::Handle::try_current() {
            let _ = self.rt_handle.set(handle.clone());
            Some(self.tasks.spawn_on(task, &handle))
        } else {
            None
        }
    }

    pub async fn shutdown(&self) {
        let world_id = self.level_folder.root_folder.display();
        info!("Saving level ({})...", world_id);
        self.cancel_token.cancel();
        self.shut_down_chunk_system.store(true, Ordering::Relaxed);
        self.level_channel.notify();

        self.tasks.close();
        self.chunk_system_tasks.close();

        let handles = {
            let mut lock = self
                .thread_tracker
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            lock.drain(..).collect::<Vec<_>>()
        };

        let handle_count = handles.len();
        info!("Joining {} threads for {}...", handle_count, world_id);
        let (tx, rx) = tokio::sync::oneshot::channel();
        let _ = std::thread::Builder::new()
            .name("Thread-Joiner".into())
            .spawn(move || {
                let mut failed_count = 0;
                for handle in handles {
                    if handle.join().is_err() {
                        failed_count += 1;
                    }
                }
                let _ = tx.send(failed_count);
            });

        match timeout(Duration::from_secs(3), rx).await {
            Ok(Ok(failed_count)) => {
                if failed_count > 0 {
                    warn!(
                        "{} threads failed to join properly for {}.",
                        failed_count, world_id
                    );
                }
            }
            Ok(Err(_)) => {
                warn!("Thread join task panicked for {}.", world_id);
            }
            Err(_) => {
                warn!("Timed out waiting for threads to join for {}.", world_id);
            }
        }

        self.tasks.wait().await;
        self.chunk_system_tasks.wait().await;

        // save all chunks currently in memory
        let chunks_to_write = self
            .loaded_entity_chunks
            .iter()
            .map(|chunk| (*chunk.key(), chunk.value().clone()))
            .collect::<Vec<_>>();
        self.loaded_entity_chunks.clear();

        self.write_entity_chunks(chunks_to_write).await;

        info!("Flushing chunk data to disk for {}...", world_id);
        self.chunk_saver.flush_all().await;
        info!("Flushing entity data to disk for {}...", world_id);
        self.entity_saver.flush_all().await;
    }

    /// Writes region files whose saved chunks have waited long enough.
    pub async fn flush_due_regions(&self) {
        self.chunk_saver.flush_due().await;
        self.entity_saver.flush_due().await;
    }

    pub fn loaded_chunk_count(&self) -> usize {
        self.loaded_chunks.len()
    }

    pub fn list_cached(&self) {
        for entry in self.loaded_chunks.iter() {
            debug!("In map: {:?}", entry.key());
        }
    }

    /// Marks chunks as "watched" by a unique player. When no players are watching a chunk,
    /// it is removed from memory. Should only be called on chunks the player was not watching
    /// before
    pub fn mark_chunks_as_newly_watched(&self, chunks: &[Vector2<i32>]) {
        for chunk in chunks {
            self.chunk_watchers
                .entry(*chunk)
                .and_modify(|count| *count = count.saturating_add(1))
                .or_insert(1);
        }
    }

    /// Marks chunks no longer "watched" by a unique player. When no players are watching a chunk,
    /// it is removed from memory. Should only be called on chunks the player was watching before
    pub fn mark_chunks_as_not_watched(
        &self,
        chunks: impl IntoIterator<Item = impl std::borrow::Borrow<Vector2<i32>>>,
    ) -> Vec<Vector2<i32>> {
        let mut chunks_to_clean = Vec::new();

        for chunk in chunks {
            let chunk = chunk.borrow();
            if let Entry::Occupied(mut entry) = self.chunk_watchers.entry(*chunk) {
                *entry.get_mut() = entry.get().saturating_sub(1);
                if *entry.get() == 0 {
                    entry.remove();
                    chunks_to_clean.push(*chunk);
                }
            }
        }

        chunks_to_clean
    }

    /// Returns whether the chunk should be removed from memory
    #[inline]
    pub fn mark_chunk_as_not_watched(&self, chunk: Vector2<i32>) -> bool {
        !self.mark_chunks_as_not_watched([chunk]).is_empty()
    }

    // In Level::clean_entity_chunks()
    pub fn clean_entity_chunks(
        self: &Arc<Self>,
        chunks: impl IntoIterator<Item = impl std::borrow::Borrow<Vector2<i32>>>,
    ) {
        let chunks_to_process: Vec<_> = chunks
            .into_iter()
            .filter_map(|pos_borrow| {
                let pos = pos_borrow.borrow();
                // Only include chunks with no watchers
                let has_watchers = self
                    .chunk_watchers
                    .get(pos)
                    .is_some_and(|count| *count != 0);

                if has_watchers {
                    return None;
                }

                // Remove immediately to prevent race conditions
                self.loaded_entity_chunks.remove(pos)
            })
            .collect();

        if chunks_to_process.is_empty() {
            return;
        }

        let level = self.clone();
        self.spawn_task(async move {
            debug!("Writing {} entity chunks to disk", chunks_to_process.len());
            level.write_entity_chunks(chunks_to_process).await;
        });
    }

    /// Collects the scheduled block/fluid ticks that are due. Random ticks are NOT sampled here: they consume the
    /// world random stream in vanilla order and are driven by `World::tick_chunks` (`World::random_tick_chunks`).
    /// The scheduled ticks due this tick in the chunks `ticks_blocks` accepts.
    pub fn get_tick_data(&self, ticks_blocks: impl Fn(Vector2<i32>) -> bool) -> TickData {
        let mut ticks = TickData {
            block_ticks: Vec::new(),
            fluid_ticks: Vec::new(),
        };

        // 2. Process chunks with scheduled ticks
        // We collect keys first to avoid holding DashSet shard lock while accessing loaded_chunks (deadlock risk)
        let scheduled_chunk_pos: Vec<_> = self
            .chunks_with_scheduled_ticks
            .iter()
            .map(|p| *p)
            .collect();
        for pos in scheduled_chunk_pos {
            if let Some(chunk) = self.loaded_chunks.get(&pos) {
                let chunk = chunk.value();
                if !ticks_blocks(pos) {
                    chunk.block_ticks.hold_tick();
                    chunk.fluid_ticks.hold_tick();
                    continue;
                }
                ticks.block_ticks.append(&mut chunk.block_ticks.step_tick());
                ticks.fluid_ticks.append(&mut chunk.fluid_ticks.step_tick());

                // Remove from set if it no longer has ticks
                if !chunk.block_ticks.has_ticks() && !chunk.fluid_ticks.has_ticks() {
                    self.chunks_with_scheduled_ticks.remove(&pos);
                }
            } else {
                self.chunks_with_scheduled_ticks.remove(&pos); // Chunk unloaded
            }
        }

        ticks.block_ticks.sort_unstable();
        ticks.fluid_ticks.sort_unstable();

        ticks
    }

    pub fn clean_entity_chunk(self: &Arc<Self>, chunk: &Vector2<i32>) {
        self.clean_entity_chunks([*chunk]);
    }

    pub fn is_chunk_watched(&self, chunk: &Vector2<i32>) -> bool {
        self.chunk_watchers.get(chunk).is_some()
    }

    pub fn clean_memory(self: &Arc<Self>) -> Vec<Vector2<i32>> {
        self.chunk_watchers.retain(|_, watcher| *watcher != 0);

        let entity_chunks_to_remove: Vec<_> = self
            .loaded_entity_chunks
            .iter()
            .filter(|entry| !self.chunk_watchers.contains_key(entry.key()))
            .map(|entry| *entry.key())
            .collect();

        // We do not clean them here because we want the caller to save any active entities in them first.

        // if the difference is too big, we can shrink the loaded chunks
        // (1024 chunks is the equivalent to a 32x32 chunks area)
        if self.chunk_watchers.capacity() - self.chunk_watchers.len() >= 4096 {
            self.chunk_watchers.shrink_to_fit();
        }

        if self.loaded_chunks.capacity() - self.loaded_chunks.len() >= 4096 {
            self.loaded_chunks.shrink_to_fit();
        }

        if self.loaded_entity_chunks.capacity() - self.loaded_entity_chunks.len() >= 4096 {
            self.loaded_entity_chunks.shrink_to_fit();
        }
        entity_chunks_to_remove
    }

    pub async fn get_or_fetch_chunk<R, F: Fn(&SyncChunk) -> R>(
        self: &Arc<Self>,
        pos: Vector2<i32>,
        f: F,
    ) -> R {
        // Check if already in memory
        if let Some(res) = self.read_chunk_sync(&pos, &f) {
            return res;
        }
        let chunk = self.fetch_chunk(pos).await;
        if self.loaded_chunks.insert(pos, chunk.clone()).is_none() {
            self.loaded_chunk_changes
                .push(LoadedChunkChange::Loaded(pos));
        }
        f(&chunk)
    }

    /// Returns whether the chunk at `pos` is currently loaded in memory or exists on disk.
    pub async fn is_chunk_generated(&self, pos: Vector2<i32>) -> bool {
        if self.is_chunk_loaded(&pos) {
            return true;
        }
        self.chunk_saver
            .is_chunk_generated(&self.level_folder, pos)
            .await
    }

    /// Deletes an unloaded chunk (and its entity chunk) from disk storage.
    /// Returns `false` if the chunk is currently loaded or did not exist on disk.
    pub async fn delete_chunk(&self, pos: Vector2<i32>) -> bool {
        if self.is_chunk_loaded(&pos) {
            return false;
        }
        let chunk_deleted = self.chunk_saver.delete_chunk(&self.level_folder, pos).await;
        let entity_deleted = self
            .entity_saver
            .delete_chunk(&self.level_folder, pos)
            .await;
        chunk_deleted || entity_deleted
    }

    pub fn loaded_chunk_changes(&self) -> impl Iterator<Item = LoadedChunkChange> + '_ {
        std::iter::from_fn(|| self.loaded_chunk_changes.pop())
    }

    async fn fetch_chunk(self: &Arc<Self>, pos: Vector2<i32>) -> SyncChunk {
        let recv = self.chunk_listener.add_single_chunk_listener(pos);
        // Looked up again once the listener is registered: a chunk published between the caller's lookup and the
        // registration is not announced a second time, and the wait below never ended (several players respawning in
        // one tick fetch the same spawn chunks; the tick blocked on them for good).
        if let Some(chunk) = self.loaded_chunks.get(&pos) {
            return chunk.value().clone();
        }

        // released also when this future is dropped while it waits
        let _ticket = ForceTicket::new(self, pos);

        recv.await
            .unwrap_or_else(|_| ChunkData::empty_sync(pos.x, pos.y))
    }

    async fn load_single_entity_chunk(
        &self,
        pos: Vector2<i32>,
    ) -> Result<(SyncEntityChunk, bool), ChunkReadingError> {
        let (tx, mut rx) = tokio::sync::mpsc::channel(1);
        self.entity_saver
            .fetch_chunks(&self.level_folder, &[pos], tx)
            .await;

        match rx.recv().await {
            Some(LoadedData::Loaded(chunk)) => Ok((chunk, false)),
            Some(LoadedData::Error((_, err))) => Err(err),
            _ => Err(ChunkReadingError::ChunkNotExist),
        }
    }

    pub fn receive_entity_chunks(
        self: &Arc<Self>,
        chunks: Vec<Vector2<i32>>,
    ) -> Receiver<(Weak<ChunkEntityData>, bool)> {
        let (sender, receiver) = mpsc::channel(64);
        let level = self.clone();

        self.spawn_task(async move {
            let cancel_notifier = level.cancel_token.cancelled();

            let fetch_task = async {
                let to_fetch: Vec<_> = chunks
                    .iter()
                    .filter(|pos| {
                        level.loaded_entity_chunks.get(pos).is_none_or(|chunk| {
                            let _ = sender.try_send((Arc::downgrade(chunk.value()), false));
                            false // Don't fetch
                        })
                    })
                    .copied()
                    .collect();

                if !to_fetch.is_empty() {
                    let (tx, mut rx) = tokio::sync::mpsc::channel::<
                        LoadedData<SyncEntityChunk, ChunkReadingError>,
                    >(to_fetch.len());

                    level
                        .entity_saver
                        .fetch_chunks(&level.level_folder, &to_fetch, tx)
                        .await;

                    while let Some(data) = rx.recv().await {
                        match data {
                            LoadedData::Loaded(chunk) => {
                                let pos = Vector2::new(chunk.x, chunk.z);
                                level.loaded_entity_chunks.insert(pos, chunk.clone());
                                let _ = sender.send((Arc::downgrade(&chunk), true)).await;
                            }
                            LoadedData::Missing(pos) | LoadedData::Error((pos, _)) => {
                                let (tx, rx) = oneshot::channel();
                                match level.pending_entity_generations.entry(pos) {
                                    dashmap::mapref::entry::Entry::Occupied(mut entry) => {
                                        entry.get_mut().push(tx);
                                    }
                                    dashmap::mapref::entry::Entry::Vacant(entry) => {
                                        entry.insert(vec![tx]);
                                        level.spawn_entity_generation(pos);
                                    }
                                }
                                let sender_clone = sender.clone();
                                level.spawn_task(async move {
                                    if let Ok(chunk) = rx.await {
                                        let _ =
                                            sender_clone.send((Arc::downgrade(&chunk), true)).await;
                                    }
                                });
                            }
                        }
                    }
                }
            };

            select! {
                () = cancel_notifier => {},
                () = fetch_task => {}
            }
        });

        receiver
    }

    pub async fn get_entity_chunk(self: &Arc<Self>, pos: Vector2<i32>) -> SyncEntityChunk {
        if let Some(chunk) = self.loaded_entity_chunks.get(&pos) {
            return chunk.clone();
        }

        if let Ok((chunk, _)) = self.load_single_entity_chunk(pos).await {
            self.loaded_entity_chunks.insert(pos, chunk.clone());
            chunk
        } else {
            let (tx, rx) = oneshot::channel();
            match self.pending_entity_generations.entry(pos) {
                dashmap::mapref::entry::Entry::Occupied(mut entry) => {
                    entry.get_mut().push(tx);
                }
                dashmap::mapref::entry::Entry::Vacant(entry) => {
                    entry.insert(vec![tx]);
                    self.spawn_entity_generation(pos);
                }
            }
            rx.await.unwrap_or_else(|_| {
                Arc::new(ChunkEntityData {
                    x: pos.x,
                    z: pos.y,
                    data: std::sync::Mutex::new(Vec::new()),
                    live: AtomicBool::new(false),
                    dirty: AtomicBool::new(false),
                })
            })
        }
    }

    #[must_use]
    pub fn biome_zoom_seed(&self) -> i64 {
        crate::biome::hash_seed(self.seed.0)
    }

    pub fn get_block_state(&self, position: &BlockPos) -> BlockStateId {
        let (chunk_coordinate, relative) = position.chunk_and_chunk_relative_position();
        let id = self
            .read_chunk_sync(&chunk_coordinate, |chunk| {
                chunk.section.get_block_absolute_y(
                    relative.x as usize,
                    relative.y,
                    relative.z as usize,
                )
            })
            .flatten();

        id.unwrap_or(Block::VOID_AIR.default_state.id)
    }

    pub fn set_block_state(
        &self,
        position: &BlockPos,
        block_state_id: BlockStateId,
    ) -> BlockStateId {
        let (chunk_coordinate, relative) = position.chunk_and_chunk_relative_position();
        self.read_chunk_sync(&chunk_coordinate, |chunk| {
            let replaced_block_state_id = chunk.set_block_absolute_y(
                relative.x as usize,
                relative.y,
                relative.z as usize,
                block_state_id,
            );
            if replaced_block_state_id != block_state_id {
                chunk.mark_dirty(true);
            }
            replaced_block_state_id
        })
        .unwrap_or(Block::VOID_AIR.default_state.id)
    }

    pub async fn write_chunks(&self, chunks_to_write: Vec<(Vector2<i32>, SyncChunk)>) {
        if chunks_to_write.is_empty() {
            return;
        }

        let chunk_saver = self.chunk_saver.clone();
        let level_folder = self.level_folder.clone();

        // vanilla saves a biome per block: derive it from the noise cells for chunks that have none yet
        let seed = self.biome_zoom_seed();
        for (_, chunk) in &chunks_to_write {
            crate::biome::cached_chunk_resolver::ensure_block_biomes(
                chunk,
                &self.loaded_chunks,
                seed,
            );
        }

        trace!("Sending chunks to ChunkIO {:}", chunks_to_write.len());
        if let Err(error) = chunk_saver
            .save_chunks(&level_folder, chunks_to_write)
            .await
        {
            error!("Failed writing Chunk to disk {error}");
        }
    }

    pub async fn write_entity_chunks(&self, chunks_to_write: Vec<(Vector2<i32>, SyncEntityChunk)>) {
        if chunks_to_write.is_empty() {
            return;
        }

        let chunk_saver = self.entity_saver.clone();
        let level_folder = self.level_folder.clone();

        trace!("Sending chunks to ChunkIO {:}", chunks_to_write.len());
        if let Err(error) = chunk_saver
            .save_chunks(&level_folder, chunks_to_write)
            .await
        {
            error!("Failed writing Chunk to disk {error}");
        }
    }

    pub fn is_chunk_loaded(&self, coordinates: &Vector2<i32>) -> bool {
        self.loaded_chunks.contains_key(coordinates)
    }

    pub fn read_chunk_sync<R, F: Fn(&SyncChunk) -> R>(
        &self,
        coordinates: &Vector2<i32>,
        f: F,
    ) -> Option<R> {
        self.loaded_chunks.get(coordinates).map(|x| f(x.value()))
    }

    pub fn read_entity_chunk_sync<R, F: Fn(&SyncEntityChunk) -> R>(
        &self,
        coordinates: &Vector2<i32>,
        f: F,
    ) -> Option<R> {
        self.loaded_entity_chunks
            .get(coordinates)
            .map(|x| f(x.value()))
    }

    pub fn get_rough_biome(&self, position: &BlockPos) -> &'static Biome {
        let (chunk_coordinate, relative) = position.chunk_and_chunk_relative_position();
        let id = self.read_chunk_sync(&chunk_coordinate, |chunk| {
            chunk
                .section
                .get_biome_absolute_y(relative.x as usize, relative.y, relative.z as usize)
        });
        Biome::from_id(id.flatten().unwrap_or(0)).unwrap_or(&Biome::THE_VOID)
    }

    pub fn get_entity_chunk_sync(&self, pos: &Vector2<i32>) -> Option<SyncEntityChunk> {
        self.loaded_entity_chunks
            .get(pos)
            .map(|x| x.value().clone())
    }

    #[must_use]
    pub fn live_entity_chunk_positions(&self) -> Vec<Vector2<i32>> {
        self.loaded_entity_chunks
            .iter()
            .filter(|entry| entry.value().live.load(Ordering::Relaxed))
            .map(|entry| *entry.key())
            .collect()
    }

    pub async fn get_or_fetch_entity_chunk<R, F: Fn(&SyncEntityChunk) -> R>(
        self: &Arc<Self>,
        pos: Vector2<i32>,
        f: F,
    ) -> R {
        if let Some(res) = self.read_entity_chunk_sync(&pos, &f) {
            return res;
        }
        let chunk = self.get_entity_chunk(pos).await;
        f(&chunk)
    }

    pub fn try_get_entity_chunk(
        &self,
        coordinates: Vector2<i32>,
    ) -> Option<dashmap::mapref::one::Ref<'_, Vector2<i32>, Arc<ChunkEntityData>>> {
        self.loaded_entity_chunks.try_get(&coordinates).try_unwrap()
    }

    /// Reserves tick orders for `entities` entities; entity `i` starts at
    /// `first + i * ORDERS_PER_ENTITY`.
    pub fn reserve_entity_tick_orders(&self, entities: usize) -> u64 {
        self.schedule_tick_counts.fetch_add(
            entities as u64 * order::ORDERS_PER_ENTITY,
            Ordering::Relaxed,
        )
    }

    pub fn schedule_block_tick(
        &self,
        block: &Block,
        block_pos: BlockPos,
        delay: u8,
        priority: TickPriority,
    ) {
        self.schedule_block_tick_long(block, block_pos, u32::from(delay), priority);
    }

    /// `schedule_block_tick` for delays beyond a `u8` (vanilla delays are `int` ticks).
    pub fn schedule_block_tick_long(
        &self,
        block: &Block,
        block_pos: BlockPos,
        delay: u32,
        priority: TickPriority,
    ) {
        let tick_order = order::next_entity_order()
            .unwrap_or_else(|| self.schedule_tick_counts.fetch_add(1, Ordering::Relaxed));
        let scheduled_tick = ScheduledTick {
            delay,
            position: block_pos,
            priority,
            // SAFETY: `block` is a valid reference that outlives this function call for scheduling.
            value: unsafe { &*std::ptr::from_ref::<Block>(block) },
        };

        let chunk_pos = block_pos.chunk_position();
        if self
            .read_chunk_sync(&chunk_pos, |chunk| {
                chunk.block_ticks.schedule_tick(&scheduled_tick, tick_order);
            })
            .is_some()
        {
            self.chunks_with_scheduled_ticks.insert(chunk_pos);
        }
    }

    pub fn schedule_fluid_tick(
        &self,
        fluid: &Fluid,
        block_pos: BlockPos,
        delay: u8,
        priority: TickPriority,
    ) {
        let tick_order = order::next_entity_order()
            .unwrap_or_else(|| self.schedule_tick_counts.fetch_add(1, Ordering::Relaxed));
        let scheduled_tick = ScheduledTick {
            delay: u32::from(delay),
            position: block_pos,
            priority,
            // SAFETY: `fluid` is a valid reference that outlives this function call for scheduling.
            value: unsafe { &*std::ptr::from_ref::<Fluid>(fluid) },
        };

        let chunk_pos = block_pos.chunk_position();
        if self
            .read_chunk_sync(&chunk_pos, |chunk| {
                chunk.fluid_ticks.schedule_tick(&scheduled_tick, tick_order);
            })
            .is_some()
        {
            self.chunks_with_scheduled_ticks.insert(chunk_pos);
        }
    }

    pub fn is_block_tick_scheduled(&self, block_pos: &BlockPos, block: &Block) -> bool {
        self.read_chunk_sync(&block_pos.chunk_position(), |chunk| {
            chunk.block_ticks.is_scheduled(*block_pos, block)
        })
        .unwrap_or(false)
    }

    pub fn is_fluid_tick_scheduled(&self, block_pos: &BlockPos, fluid: &Fluid) -> bool {
        self.read_chunk_sync(&block_pos.chunk_position(), |chunk| {
            chunk.fluid_ticks.is_scheduled(*block_pos, fluid)
        })
        .unwrap_or(false)
    }
}

/// The generator of a dimension (`generator` is its `level.dat` entry, `None` the default noise generator).
/// The world's `generate_structures` option (every dimension shares it).
fn generates_structures(root_folder: &std::path::Path) -> bool {
    crate::world_info::data_files::read_world_gen_settings(root_folder)
        .is_none_or(|settings| settings.generate_structures)
}

fn build_world_gen(
    generator: Option<&crate::world_info::Generator>,
    seed: i64,
    dimension: Dimension,
    generate_structures: bool,
) -> Arc<WorldGenerator> {
    let mut is_flat = false;
    let mut flat_layers = Vec::new();
    let mut flat_biome = "minecraft:plains".to_string();
    let mut generator_settings_name: Option<String> = None;
    let mut biome_source: Option<crate::world_info::BiomeSource> = None;
    let mut structure_overrides: Option<Vec<String>> = None;
    let mut is_debug = false;

    let mut inline_tables = None;
    if let Some(generator) = generator {
        biome_source.clone_from(&generator.biome_source);

        if generator.generator_type == "minecraft:debug" {
            is_debug = true;
        } else if generator.generator_type == "minecraft:flat" {
            is_flat = true;
            let flat_settings = generator
                .settings
                .as_ref()
                .and_then(crate::world_info::GeneratorSettings::as_flat_settings)
                .or_else(|| {
                    crate::world_info::FlatLevelGeneratorPreset::from_name("classic_flat")
                        .map(|p| p.settings)
                });
            if let Some(flat_settings) = flat_settings {
                flat_layers = flat_settings.to_flat_layers();
                structure_overrides = flat_settings.structure_overrides_vec();
                flat_biome = flat_settings.biome;
            }
        } else if let Some(crate::world_info::GeneratorSettings::Reference(s)) = &generator.settings
        {
            generator_settings_name = Some(s.clone());
        } else if let Some(crate::world_info::GeneratorSettings::Compound(document)) =
            &generator.settings
        {
            inline_tables = crate::generation::pack::inline_tables(document);
        }
    }
    if !generate_structures {
        // no structure set is enabled
        structure_overrides = Some(Vec::new());
    }
    let seed = Seed(seed as u64);
    let world_gen: Arc<WorldGenerator> = if is_debug {
        Arc::new(WorldGenerator::Custom(Arc::new(
            crate::generation::generator::debug::DebugGenerator::new(seed, dimension),
        )))
    } else if let Some(tables) = inline_tables {
        Arc::new(WorldGenerator::Noise(Box::new(
            crate::generation::generator::VanillaGenerator::new_with_tables(
                seed,
                dimension,
                &tables,
                biome_source.as_ref(),
                structure_overrides.as_deref(),
            ),
        )))
    } else {
        Arc::from(get_world_gen_with_all_settings(
            seed,
            dimension,
            is_flat,
            flat_layers,
            flat_biome,
            generator_settings_name.as_deref(),
            biome_source.as_ref(),
            structure_overrides.as_deref(),
        ))
    };
    if let Some(cache) = world_gen.global_structure_cache() {
        cache.ensure_strongholds_generated();
    }
    world_gen
}

impl Level {
    /// Vanilla `StructureManager.getStructureWithPieceAt(pos, structures)`: whether a piece of a structure `wanted`
    /// accepts (a registry name such as `minecraft:village_plains`) contains the block `(x, y, z)`. The starts that
    /// reach the chunk and their pieces are derived from the seed like the saved form of the chunk is (D45), so nothing
    /// is kept in memory for this.
    #[must_use]
    pub fn structure_with_piece_at(
        &self,
        x: i32,
        y: i32,
        z: i32,
        wanted: &dyn Fn(&str) -> bool,
    ) -> bool {
        use pepo_data::chunk::ChunkStatus;
        let context = LevelSaveContext {
            world_gen: self.world_gen.clone(),
            referenced: self.referenced_starts.clone(),
            game_time: self.game_time.clone(),
        };
        let (chunk_x, chunk_z) = (x >> 4, z >> 4);
        let structures = crate::chunk::save_context::ChunkSaveContext::structures(
            &context,
            chunk_x,
            chunk_z,
            ChunkStatus::Full,
        );
        let Some(references) = structures.get_compound("References") else {
            return false;
        };
        for (name, starts) in &references.child_tags {
            if !wanted(name) {
                continue;
            }
            let pepo_nbt::tag::NbtTag::LongArray(starts) = starts else {
                continue;
            };
            for packed in starts {
                let (start_x, start_z) = (*packed as i32, (*packed >> 32) as i32);
                let owner = crate::chunk::save_context::ChunkSaveContext::structures(
                    &context,
                    start_x,
                    start_z,
                    ChunkStatus::Full,
                );
                let Some(start) = owner
                    .get_compound("starts")
                    .and_then(|starts| starts.get_compound(name))
                else {
                    continue;
                };
                let hit = start.get_list("Children").is_some_and(|children| {
                    children.iter().any(|child| {
                        child
                            .extract_compound()
                            .and_then(|c| c.get_int_array("BB"))
                            .is_some_and(|b| {
                                b.len() >= 6
                                    && x >= b[0]
                                    && x <= b[3]
                                    && y >= b[1]
                                    && y <= b[4]
                                    && z >= b[2]
                                    && z <= b[5]
                            })
                    })
                });
                if hit {
                    return true;
                }
            }
        }
        false
    }
}

/// The save context `--convert-world` gives a dimension folder.
///
/// The starts a vanilla chunk file carries are derived from the seed exactly like the level does while it saves (the world is not loaded, so `LastUpdate` is the current time of day 0).
///
#[must_use]
pub fn conversion_save_context(
    root_folder: &std::path::Path,
    dimension: Dimension,
    dim_folder: &std::path::Path,
    seed: i64,
) -> Arc<dyn crate::chunk::save_context::ChunkSaveContext> {
    let generator =
        crate::world_info::data_files::read_world_gen_settings(root_folder).and_then(|wgs| {
            wgs.dimensions
                .get(dimension.minecraft_name)
                .map(|d| d.generator.clone())
        });
    let world_gen = build_world_gen(
        generator.as_ref(),
        seed,
        dimension,
        generates_structures(root_folder),
    );
    Arc::new(LevelSaveContext {
        world_gen: Arc::new(ArcSwap::new(world_gen)),
        referenced: Arc::new(crate::chunk::save_context::ReferencedStarts::load(Some(
            dim_folder
                .join("data")
                .join("pumpkin_structure_references.txt"),
        ))),
        game_time: Arc::new(std::sync::atomic::AtomicI64::new(0)),
    })
}

/// The level data a chunk written as vanilla NBT needs (D45): structure starts and references derived from the seed
/// while the chunk is serialised, the starts explorer maps used, and the game time for `LastUpdate`.
struct LevelSaveContext {
    world_gen: Arc<ArcSwap<WorldGenerator>>,
    referenced: Arc<crate::chunk::save_context::ReferencedStarts>,
    game_time: Arc<std::sync::atomic::AtomicI64>,
}

impl crate::chunk::save_context::ChunkSaveContext for LevelSaveContext {
    fn structures(
        &self,
        x: i32,
        z: i32,
        status: pepo_data::chunk::ChunkStatus,
    ) -> pepo_nbt::compound::NbtCompound {
        let generator = self.world_gen.load();
        if let WorldGenerator::Noise(noise) = generator.as_ref() {
            crate::generation::proto_chunk::ProtoChunk::derive_structures_nbt(
                noise,
                x,
                z,
                status,
                &|key, cx, cz| self.referenced.contains(key, cx, cz),
            )
        } else {
            let mut structures = pepo_nbt::compound::NbtCompound::new();
            structures.put_compound("References", pepo_nbt::compound::NbtCompound::new());
            structures.put_compound("starts", pepo_nbt::compound::NbtCompound::new());
            structures
        }
    }

    fn last_update(&self) -> i64 {
        // one value per in-game day: a chunk saved again without a change keeps its serialised bytes (the writer skips
        // chunks whose bytes hash the same as the last write)
        let time = self.game_time.load(Ordering::Relaxed);
        time - time.rem_euclid(24_000)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pepo_config::world::LevelConfig;
    use tempfile::TempDir;

    #[tokio::test]
    async fn dimension_paths_26_2() {
        let temp_dir = TempDir::new().unwrap();
        let root = temp_dir.path().to_path_buf();
        let config = LevelConfig::default();

        let overworld_level =
            Level::from_root_folder(&config, root.clone(), 0, Dimension::OVERWORLD);
        assert_eq!(
            overworld_level.level_folder.dim_folder,
            root.join("dimensions").join("minecraft").join("overworld")
        );
        assert_eq!(
            overworld_level.level_folder.region_folder,
            root.join("dimensions")
                .join("minecraft")
                .join("overworld")
                .join("region")
        );

        let nether_level = Level::from_root_folder(&config, root.clone(), 0, Dimension::THE_NETHER);
        assert_eq!(
            nether_level.level_folder.dim_folder,
            root.join("dimensions").join("minecraft").join("the_nether")
        );

        let end_level = Level::from_root_folder(&config, root.clone(), 0, Dimension::THE_END);
        assert_eq!(
            end_level.level_folder.dim_folder,
            root.join("dimensions").join("minecraft").join("the_end")
        );
    }

    #[tokio::test]
    async fn legacy_dimension_fallback() {
        let temp_dir = TempDir::new().unwrap();
        let root = temp_dir.path().to_path_buf();
        let config = LevelConfig::default();

        // Create legacy directories
        std::fs::create_dir_all(root.join("region")).unwrap();
        std::fs::create_dir_all(root.join("DIM-1").join("region")).unwrap();
        std::fs::create_dir_all(root.join("DIM1").join("region")).unwrap();

        let overworld_level =
            Level::from_root_folder(&config, root.clone(), 0, Dimension::OVERWORLD);
        assert_eq!(overworld_level.level_folder.dim_folder, root);

        let nether_level = Level::from_root_folder(&config, root.clone(), 0, Dimension::THE_NETHER);
        assert_eq!(nether_level.level_folder.dim_folder, root.join("DIM-1"));

        let end_level = Level::from_root_folder(&config, root.clone(), 0, Dimension::THE_END);
        assert_eq!(end_level.level_folder.dim_folder, root.join("DIM1"));
    }
}
