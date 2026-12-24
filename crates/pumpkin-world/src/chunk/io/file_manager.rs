use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex, RwLock,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use futures::future::join_all;
use pumpkin_util::math::vector2::Vector2;
use rayon::prelude::*;
use rustc_hash::{FxHashMap, FxHashSet};
use tokio::sync::{OnceCell, mpsc};
use tracing::{error, warn};
use xxhash_rust::xxh64::xxh64;

use crate::{
    chunk::{
        ChunkReadingError, ChunkWritingError, MAX_CHUNK_NBT_BYTES,
        format::{
            anvil::{AnvilRegion, CHUNK_COUNT, SingleChunkDataSerializer},
            linear::LinearV2File,
            pump::PumpFile,
        },
    },
    level::LevelFolder,
};

use super::{
    FileIO, LoadedData, RegionFile, aside_dir, aside_stamp, move_aside, region_chunk_index,
    region_of, run_blocking,
};
use crate::chunk::save_context::ChunkSaveContext;

/// A region nobody touched for this long is closed, once its staged chunks are written.
const REGION_IDLE_TIMEOUT: Duration = Duration::from_secs(60);

pub(crate) trait PathFromLevelFolder {
    fn file_path(folder: &LevelFolder, file_name: &str) -> PathBuf;
}

struct RegionState<R> {
    file: R,
    staged_since: Option<Instant>,
}

struct RegionEntry<R, D> {
    path: PathBuf,
    region: Vector2<i32>,
    pending: Mutex<FxHashMap<usize, Arc<D>>>,
    save_lock: tokio::sync::Mutex<()>,
    state: OnceCell<RwLock<RegionState<R>>>,
    /// xxh64 of the NBT last read or staged for each chunk, 0 when unknown. Saving a chunk whose
    /// NBT hashes the same is skipped, which catches chunks marked dirty without a real change.
    hashes: Box<[AtomicU64]>,
    /// Milliseconds since the manager was created.
    last_used: AtomicU64,
}

impl<R: RegionFile, D> RegionEntry<R, D> {
    fn new(now: u64, path: PathBuf, region: Vector2<i32>) -> Self {
        Self {
            path,
            region,
            pending: Mutex::new(FxHashMap::default()),
            save_lock: tokio::sync::Mutex::new(()),
            state: OnceCell::new(),
            hashes: (0..CHUNK_COUNT).map(|_| AtomicU64::new(0)).collect(),
            last_used: AtomicU64::new(now),
        }
    }

    async fn open(&self) -> Result<(), ChunkReadingError> {
        self.state
            .get_or_try_init(|| async {
                let path = self.path.clone();
                let region = self.region;
                let file = run_blocking(move || match R::open(&path, region) {
                    // A file that is not a region of this format cannot give or take any chunk. It is moved out
                    // of the way whole and the region starts empty; a failing read leaves everything in place.
                    Err(err) if !matches!(err, ChunkReadingError::IoError(_)) => {
                        let name = format!(
                            "{}.{}",
                            path.file_name().unwrap_or_default().to_string_lossy(),
                            aside_stamp()
                        );
                        let kept = move_aside(&path, &aside_dir(&path), &name)
                            .map_err(ChunkReadingError::IoError)?;
                        error!(
                            "Region file {} cannot be read ({err}). It was moved to {} and its chunks are generated again.",
                            path.display(),
                            kept.display()
                        );
                        R::open(&path, region)
                    }
                    result => result,
                })
                .await
                    .map_err(|_| {
                        ChunkReadingError::IoError(std::io::Error::other("region open task failed"))
                    })??;
                Ok(RwLock::new(RegionState {
                    file,
                    staged_since: None,
                }))
            })
            .await
            .map(|_| ())
    }

    /// Only valid after `open` succeeded.
    fn state(&self) -> Option<&RwLock<RegionState<R>>> {
        self.state.get()
    }

    fn has_staged(&self) -> bool {
        let pending = !self
            .pending
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_empty();
        pending
            || self.state().is_some_and(|state| {
                state
                    .read()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .file
                    .has_staged()
            })
    }

    fn flush(&self, sync: bool, only_due: bool) -> std::io::Result<()> {
        let Some(state) = self.state() else {
            return Ok(());
        };
        let mut state = state
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if only_due
            && state
                .staged_since
                .is_none_or(|since| since.elapsed() < R::FLUSH_DELAY)
        {
            return Ok(());
        }
        state.file.flush(sync)?;
        state.staged_since = None;
        Ok(())
    }
}

/// What became of a chunk that is stored but could not be read.
enum Unreadable<D> {
    /// A second read went through.
    Read(Option<Arc<D>>),
    /// What was stored is in a file of its own now and the place in the region is free.
    Kept(ChunkReadingError, PathBuf),
    /// It is still where it was, so nothing may be saved there.
    Left(ChunkReadingError),
}

impl<R: RegionFile, D: SingleChunkDataSerializer> RegionEntry<R, D> {
    /// The chunk of a `read_chunk` result.
    fn decode(
        &self,
        pos: Vector2<i32>,
        raw: Result<Option<R::Raw>, ChunkReadingError>,
    ) -> Result<Option<Arc<D>>, ChunkReadingError> {
        let Some(raw) = raw? else {
            return Ok(None);
        };
        let nbt = R::decode_chunk(raw)?;
        let chunk = D::from_bytes(&nbt, pos)?;
        // Keep a hash a concurrent save already recorded.
        let _ = self.hashes[region_chunk_index(pos)].compare_exchange(
            0,
            xxh64(&nbt, 0),
            Ordering::Relaxed,
            Ordering::Relaxed,
        );
        Ok(Some(Arc::new(chunk)))
    }

    /// Deals with a stored chunk that failed to load with `err`, so that whoever generates it again cannot
    /// lose what is stored: the bytes are copied into the `corrupted` folder beside the region file before
    /// their place is given up, and when that is not possible they stay where they are.
    async fn unreadable(
        self: &Arc<Self>,
        pos: Vector2<i32>,
        err: ChunkReadingError,
    ) -> Unreadable<D> {
        if err.is_unsupported_version() {
            return Unreadable::Left(err);
        }
        let _save = self.save_lock.lock().await;
        let entry = self.clone();
        let outcome = run_blocking(move || {
            let index = region_chunk_index(pos);
            let state = entry.state()?;
            let mut state = state
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            // the first failure may have been a passing one
            let err = match entry.decode(pos, state.file.read_chunk(index)) {
                Ok(chunk) => return Some(Unreadable::Read(chunk)),
                Err(err) if err.is_unsupported_version() => return Some(Unreadable::Left(err)),
                Err(err) => err,
            };
            let dir = aside_dir(&entry.path);
            let name = format!(
                "{}.c.{}.{}.{}",
                entry.path.file_name().unwrap_or_default().to_string_lossy(),
                pos.x,
                pos.y,
                aside_stamp()
            );
            let kept = state
                .file
                .keep_aside(index, &dir, &name)
                .and_then(|()| state.file.delete_chunk(index));
            Some(match kept {
                Ok(_) => {
                    entry.hashes[index].store(0, Ordering::Relaxed);
                    if state.file.has_staged() {
                        state.staged_since.get_or_insert_with(Instant::now);
                    }
                    Unreadable::Kept(err, dir)
                }
                Err(io_err) => {
                    warn!(
                        "Chunk {} {} of {} could not be copied to {}: {io_err}",
                        pos.x,
                        pos.y,
                        entry.path.display(),
                        dir.display()
                    );
                    Unreadable::Left(err)
                }
            })
        })
        .await;
        match outcome {
            Ok(Some(outcome)) => outcome,
            _ => Unreadable::Left(err_unavailable()),
        }
    }

    async fn read_pending(
        &self,
        chunks: &mut Vec<Vector2<i32>>,
    ) -> Vec<LoadedData<Arc<D>, ChunkReadingError>> {
        let pending_chunks = {
            let pending = self
                .pending
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let mut pending_chunks = Vec::new();
            chunks.retain(|pos| {
                pending.get(&region_chunk_index(*pos)).is_none_or(|chunk| {
                    pending_chunks.push((*pos, chunk.clone()));
                    false
                })
            });
            pending_chunks
        };
        if pending_chunks.is_empty() {
            return Vec::new();
        }
        let positions: Vec<_> = pending_chunks.iter().map(|(pos, _)| *pos).collect();
        run_blocking(move || {
            pending_chunks
                .into_par_iter()
                .map(|(pos, chunk)| {
                    // Loading consumes entity and block-entity NBT; keep the retry source intact.
                    let loaded = R::serialize_chunk(&*chunk, None)
                        .map_err(|err| {
                            ChunkReadingError::IoError(std::io::Error::other(err.to_string()))
                        })
                        .and_then(|nbt| D::from_bytes(&nbt, pos));
                    match loaded {
                        Ok(chunk) => LoadedData::Loaded(Arc::new(chunk)),
                        Err(err) => LoadedData::Error((pos, err)),
                    }
                })
                .collect()
        })
        .await
        .unwrap_or_else(|err| {
            positions
                .into_iter()
                .map(|pos| {
                    LoadedData::Error((
                        pos,
                        ChunkReadingError::IoError(std::io::Error::other(err.to_string())),
                    ))
                })
                .collect()
        })
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one save: encode, stage, and what happens to each chunk that failed"
    )]
    async fn save_pending(
        self: &Arc<Self>,
        config: R::Config,
        ctx: Option<Arc<dyn ChunkSaveContext>>,
    ) -> Result<(), ChunkWritingError> {
        let _save = self.save_lock.lock().await;
        if self
            .pending
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_empty()
        {
            return Ok(());
        }
        self.open().await.map_err(|err| match err {
            ChunkReadingError::IoError(err) => ChunkWritingError::IoError(err),
            err => ChunkWritingError::IoError(std::io::Error::other(err.to_string())),
        })?;
        let chunks = std::mem::take(
            &mut *self
                .pending
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        );
        let retry = chunks.clone();
        let entry = self.clone();
        // Chunks over the limit of the readers: (index, what to report). They keep their last save.
        let too_large = Arc::new(Mutex::new(Vec::<(usize, String)>::new()));
        let found_too_large = too_large.clone();
        let result = run_blocking(move || {
            let encoded: Vec<_> = chunks
                .into_par_iter()
                .map(|(index, chunk)| {
                    // A mutation during serialization must mark the chunk dirty again.
                    chunk.mark_dirty(false);
                    let nbt = R::serialize_chunk(&*chunk, ctx.as_deref())
                        .map_err(|err| ChunkWritingError::ChunkSerializingError(err.to_string()))?;
                    // what is written must be readable: a chunk over the limit of the readers keeps its last save
                    if nbt.len() > MAX_CHUNK_NBT_BYTES {
                        let (x, z) = chunk.position();
                        // still changed, so the next save of its world tries again; it is not queued here, where
                        // it would be written out for nothing on every flush
                        chunk.mark_dirty(true);
                        found_too_large
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner)
                            .push((
                                index,
                                format!(
                                    "chunk {x} {z} takes {} bytes, more than the {MAX_CHUNK_NBT_BYTES} that can be stored; it is not saved",
                                    nbt.len()
                                ),
                            ));
                        return Ok(None);
                    }
                    let hash = xxh64(&nbt, 0);
                    if entry.hashes[index].load(Ordering::Relaxed) == hash {
                        return Ok(None);
                    }
                    R::encode_chunk(nbt, &config).map(|chunk| Some((index, hash, chunk)))
                })
                .collect();
            let Some(state) = entry.state() else {
                return Ok(());
            };
            let mut state = state
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let mut error = None;
            let mut staged = false;
            for chunk in encoded {
                match chunk {
                    Ok(Some((index, hash, chunk))) => {
                        state.file.stage_chunk(index, chunk);
                        entry.hashes[index].store(hash, Ordering::Relaxed);
                        staged = true;
                    }
                    Ok(None) => {}
                    Err(err) => {
                        error.get_or_insert(err);
                    }
                }
            }
            if staged {
                state.staged_since.get_or_insert_with(Instant::now);
                if R::FLUSH_DELAY.is_zero() {
                    state
                        .file
                        .flush(false)
                        .map_err(ChunkWritingError::IoError)?;
                    state.staged_since = None;
                }
            }
            error.map_or(Ok(()), Err)
        })
        .await
        .unwrap_or_else(|_| {
            Err(ChunkWritingError::IoError(std::io::Error::other(
                "chunk save task failed",
            )))
        });
        let too_large = std::mem::take(
            &mut *too_large
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        );
        if result.is_err() {
            let mut pending = self
                .pending
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            for (index, chunk) in retry {
                if too_large.iter().any(|(large, _)| *large == index) {
                    continue;
                }
                chunk.mark_dirty(true);
                // A later save may already have queued a newer chunk at this position.
                pending.entry(index).or_insert(chunk);
            }
        }
        result?;
        too_large.into_iter().next().map_or(Ok(()), |(_, message)| {
            Err(ChunkWritingError::ChunkSerializingError(message))
        })
    }
}

/// Loads and saves chunks of one storage (block chunks or entity chunks) through a cache of open
/// region files.
///
/// Saving only touches the chunks that changed: the region stays open between saves, chunks
/// whose NBT did not change are skipped, and the region format decides how much of the file a
/// flush rewrites. All file access and compression runs on blocking or Rayon threads.
pub struct ChunkFileManager<R: RegionFile, D> {
    regions: Mutex<RegionCache<R, D>>,
    config: R::Config,
    created: Instant,
    /// Supplies the structure starts and `LastUpdate` of chunks written as vanilla NBT (set once by the level).
    save_context: std::sync::OnceLock<Arc<dyn ChunkSaveContext>>,
    /// Chunks that failed to load while what is stored for them stayed in place. What stands in for them in
    /// memory is not saved, until the position reads again.
    unwritable: Mutex<FxHashSet<Vector2<i32>>>,
}

fn err_unavailable() -> ChunkReadingError {
    ChunkReadingError::IoError(std::io::Error::other("the region file is not available"))
}

type RegionCache<R, D> = FxHashMap<Vector2<i32>, Arc<RegionEntry<R, D>>>;

impl<R: RegionFile, D: SingleChunkDataSerializer> ChunkFileManager<R, D> {
    pub fn new(config: R::Config) -> Self {
        Self {
            regions: Mutex::new(FxHashMap::default()),
            config,
            created: Instant::now(),
            save_context: std::sync::OnceLock::new(),
            unwritable: Mutex::new(FxHashSet::default()),
        }
    }

    fn set_unwritable(&self, pos: Vector2<i32>, unwritable: bool) {
        let mut set = self
            .unwritable
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if unwritable {
            set.insert(pos);
        } else if !set.is_empty() {
            set.remove(&pos);
        }
    }

    fn is_unwritable(&self, pos: Vector2<i32>) -> bool {
        let set = self
            .unwritable
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        !set.is_empty() && set.contains(&pos)
    }

    /// Turns the outcome of a read from the region file into what the level is told. A chunk that is reported as
    /// an error is generated again by the level, which is safe because by then what was stored is either in a file
    /// of its own or protected from being saved over.
    async fn loaded(
        &self,
        entry: &Arc<RegionEntry<R, D>>,
        pos: Vector2<i32>,
        result: Result<Option<Arc<D>>, ChunkReadingError>,
    ) -> LoadedData<Arc<D>, ChunkReadingError> {
        let outcome = match result {
            Ok(chunk) => Unreadable::Read(chunk),
            Err(err) => entry.unreadable(pos, err).await,
        };
        match outcome {
            Unreadable::Read(chunk) => {
                self.set_unwritable(pos, false);
                chunk.map_or(LoadedData::Missing(pos), LoadedData::Loaded)
            }
            Unreadable::Kept(err, dir) => {
                self.set_unwritable(pos, false);
                error!(
                    "Chunk {} {} of {} cannot be read ({err}). What was stored is kept in {} and the chunk is generated again.",
                    pos.x,
                    pos.y,
                    entry.path.display(),
                    dir.display()
                );
                LoadedData::Error((pos, err))
            }
            Unreadable::Left(err) => {
                self.set_unwritable(pos, true);
                error!(
                    "Chunk {} {} of {} cannot be read ({err}). It stays as it is in the file: nothing is saved at that position until it reads again.",
                    pos.x,
                    pos.y,
                    entry.path.display()
                );
                LoadedData::Error((pos, err))
            }
        }
    }

    pub fn set_save_context(&self, ctx: Arc<dyn ChunkSaveContext>) {
        let _ = self.save_context.set(ctx);
    }

    fn now(&self) -> u64 {
        self.created.elapsed().as_millis() as u64
    }

    fn entry(&self, region: Vector2<i32>, path: PathBuf) -> Arc<RegionEntry<R, D>> {
        let now = self.now();
        let mut regions = self
            .regions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let entry = regions
            .entry(region)
            .or_insert_with(|| Arc::new(RegionEntry::new(now, path, region)));
        entry.last_used.store(now, Ordering::Relaxed);
        entry.clone()
    }

    fn entries(&self) -> Vec<Arc<RegionEntry<R, D>>> {
        self.regions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .values()
            .cloned()
            .collect()
    }

    /// Closes regions that are idle or over the cache capacity. Regions with staged chunks or
    /// an operation in flight stay open.
    fn evict(&self) {
        let now = self.now();
        let idle_ms = REGION_IDLE_TIMEOUT.as_millis() as u64;
        let mut regions = self
            .regions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);

        // The map holds the only reference while nothing uses the entry, and new references are
        // only handed out under this lock.
        let mut closable: Vec<(Vector2<i32>, u64)> = regions
            .iter()
            .filter(|(_, entry)| Arc::strong_count(entry) == 1 && !entry.has_staged())
            .map(|(pos, entry)| (*pos, entry.last_used.load(Ordering::Relaxed)))
            .collect();
        closable.sort_unstable_by_key(|(_, last_used)| *last_used);

        let mut over_capacity = regions.len().saturating_sub(R::CACHE_CAPACITY);
        for (pos, last_used) in closable {
            if over_capacity > 0 {
                over_capacity -= 1;
            } else if now.saturating_sub(last_used) < idle_ms {
                break;
            }
            regions.remove(&pos);
        }
    }

    async fn flush_entries(&self, sync: bool, only_due: bool) {
        let entries = self.entries();
        join_all(entries.iter().map(|entry| async {
            if let Err(err) = entry
                .save_pending(self.config.clone(), self.save_context.get().cloned())
                .await
            {
                error!("Failed saving pending chunks: {err}");
            }
        }))
        .await;
        let result = run_blocking(move || {
            for entry in entries {
                if let Err(err) = entry.flush(sync, only_due) {
                    error!("Failed writing region file: {err}");
                }
            }
        })
        .await;
        if result.is_err() {
            error!("Region flush task failed");
        }
    }
}

impl<R, D> FileIO for ChunkFileManager<R, D>
where
    R: RegionFile,
    D: SingleChunkDataSerializer + PathFromLevelFolder,
{
    type Data = Arc<D>;

    async fn fetch_chunks<'a>(
        &'a self,
        folder: &'a LevelFolder,
        chunk_coords: &'a [Vector2<i32>],
        stream: mpsc::Sender<LoadedData<Self::Data, ChunkReadingError>>,
    ) {
        let mut regions_chunks: FxHashMap<Vector2<i32>, Vec<Vector2<i32>>> = FxHashMap::default();
        for at in chunk_coords {
            regions_chunks.entry(region_of(*at)).or_default().push(*at);
        }

        let region_tasks = regions_chunks.into_iter().map(|(region, chunks)| {
            let stream = stream.clone();
            async move {
                let path = D::file_path(folder, &R::file_name(region));
                let entry = self.entry(region, path.clone());
                let save = entry.save_lock.lock().await;
                let mut disk_chunks = chunks;
                for loaded in entry.read_pending(&mut disk_chunks).await {
                    if let LoadedData::Error((pos, err)) = &loaded {
                        // the chunk itself is still waiting to be written; nothing generated in its place may
                        // take that over
                        self.set_unwritable(*pos, true);
                        error!(
                            "Chunk {} {} waiting to be saved to {} cannot be read back: {err}",
                            pos.x,
                            pos.y,
                            path.display()
                        );
                    }
                    if stream.send(loaded).await.is_err() {
                        return;
                    }
                }
                if disk_chunks.is_empty() {
                    return;
                }
                if let Err(err) = entry.open().await {
                    error!("Failed to open region file {}: {err}", path.display());
                    for pos in disk_chunks {
                        // whatever the file holds stays as it is
                        self.set_unwritable(pos, true);
                        let err = ChunkReadingError::IoError(std::io::Error::other(
                            "region file could not be opened",
                        ));
                        if stream.send(LoadedData::Error((pos, err))).await.is_err() {
                            return;
                        }
                    }
                    return;
                }

                let read_entry = entry.clone();
                let Ok(raw_chunks) = run_blocking(move || {
                    let Some(state) = read_entry.state() else {
                        return Vec::new();
                    };
                    let state = state
                        .read()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    disk_chunks
                        .into_iter()
                        .map(|pos| (pos, state.file.read_chunk(region_chunk_index(pos))))
                        .collect::<Vec<_>>()
                })
                .await
                else {
                    error!("Region read task failed for {}", path.display());
                    return;
                };
                drop(save);

                let (tx, mut rx) = mpsc::channel(raw_chunks.len().max(1));
                let decode_entry = entry.clone();
                rayon::spawn(move || {
                    raw_chunks.into_par_iter().for_each(|(pos, raw)| {
                        let _ = tx.blocking_send((pos, decode_entry.decode(pos, raw)));
                    });
                });

                while let Some((pos, result)) = rx.recv().await {
                    let item = self.loaded(&entry, pos, result).await;
                    if stream.send(item).await.is_err() {
                        return;
                    }
                }
            }
        });

        join_all(region_tasks).await;
    }

    async fn save_chunks<'a>(
        &'a self,
        folder: &'a LevelFolder,
        chunks_data: Vec<(Vector2<i32>, Self::Data)>,
    ) -> Result<(), ChunkWritingError> {
        let mut entries = FxHashMap::default();
        for (pos, chunk) in chunks_data {
            if chunk.is_dirty() && !self.is_unwritable(pos) {
                let region = region_of(pos);
                let entry = entries.entry(region).or_insert_with(|| {
                    self.entry(region, D::file_path(folder, &R::file_name(region)))
                });
                entry
                    .pending
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .insert(region_chunk_index(pos), chunk);
            }
        }

        let results = join_all(entries.values().map(|entry| {
            entry.save_pending(self.config.clone(), self.save_context.get().cloned())
        }))
        .await;
        results.into_iter().find(Result::is_err).unwrap_or(Ok(()))
    }

    async fn flush_due(&self) {
        self.flush_entries(false, true).await;
        self.evict();
    }

    async fn flush_all(&self) {
        self.flush_entries(true, false).await;
        self.evict();
    }

    async fn is_chunk_generated(&self, folder: &LevelFolder, coord: Vector2<i32>) -> bool {
        let region = region_of(coord);
        let index = region_chunk_index(coord);
        let path = D::file_path(folder, &R::file_name(region));

        let cached = self
            .regions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(&region)
            .cloned();

        let entry = if let Some(entry) = cached {
            if entry
                .pending
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .contains_key(&index)
            {
                return true;
            }
            if entry.state().is_none() && !path.exists() {
                return false;
            }
            entry
        } else {
            if !path.exists() {
                return false;
            }
            self.entry(region, path)
        };

        let _save = entry.save_lock.lock().await;
        if entry
            .pending
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .contains_key(&index)
        {
            return true;
        }
        if entry.open().await.is_err() {
            return false;
        }
        entry.state().is_some_and(|state| {
            state
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .file
                .has_chunk(index)
        })
    }

    async fn delete_chunk(&self, folder: &LevelFolder, coord: Vector2<i32>) -> bool {
        let region = region_of(coord);
        let index = region_chunk_index(coord);
        let path = D::file_path(folder, &R::file_name(region));

        let cached = self
            .regions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(&region)
            .cloned();

        let entry = if let Some(entry) = cached {
            entry
        } else {
            if !path.exists() {
                return false;
            }
            self.entry(region, path.clone())
        };

        let _save = entry.save_lock.lock().await;
        let removed_pending = entry
            .pending
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&index)
            .is_some();
        entry.hashes[index].store(0, Ordering::Relaxed);

        if entry.state().is_none() && !path.exists() {
            return removed_pending;
        }
        if let Err(err) = entry.open().await {
            error!("Failed to open region file {}: {err}", path.display());
            return removed_pending;
        }

        let delete_entry = entry.clone();
        let deleted_from_file = run_blocking(move || {
            let Some(state) = delete_entry.state() else {
                return false;
            };
            let mut state = state
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            match state.file.delete_chunk(index) {
                Ok(deleted) => {
                    if deleted && state.file.has_staged() {
                        state.staged_since.get_or_insert_with(Instant::now);
                    }
                    deleted
                }
                Err(err) => {
                    error!("Failed deleting chunk at index {index}: {err}");
                    false
                }
            }
        })
        .await
        .unwrap_or(false);

        removed_pending || deleted_from_file
    }
}

pub enum LevelFileIO<D> {
    Linear(ChunkFileManager<LinearV2File, D>),
    Anvil(ChunkFileManager<AnvilRegion, D>),
    Pump(ChunkFileManager<PumpFile, D>),
}

impl<D: SingleChunkDataSerializer> LevelFileIO<D> {
    /// Gives the saver the level data a chunk written as vanilla NBT needs (structure starts, `LastUpdate`).
    pub fn set_save_context(&self, ctx: Arc<dyn ChunkSaveContext>) {
        match self {
            Self::Linear(io) => io.set_save_context(ctx),
            Self::Anvil(io) => io.set_save_context(ctx),
            Self::Pump(io) => io.set_save_context(ctx),
        }
    }
}

impl<D> FileIO for LevelFileIO<D>
where
    D: SingleChunkDataSerializer + PathFromLevelFolder,
{
    type Data = Arc<D>;

    async fn fetch_chunks<'a>(
        &'a self,
        folder: &'a LevelFolder,
        chunk_coords: &'a [Vector2<i32>],
        stream: mpsc::Sender<LoadedData<Self::Data, ChunkReadingError>>,
    ) {
        match self {
            Self::Linear(io) => io.fetch_chunks(folder, chunk_coords, stream).await,
            Self::Anvil(io) => io.fetch_chunks(folder, chunk_coords, stream).await,
            Self::Pump(io) => io.fetch_chunks(folder, chunk_coords, stream).await,
        }
    }

    async fn save_chunks<'a>(
        &'a self,
        folder: &'a LevelFolder,
        chunks_data: Vec<(Vector2<i32>, Self::Data)>,
    ) -> Result<(), ChunkWritingError> {
        match self {
            Self::Linear(io) => io.save_chunks(folder, chunks_data).await,
            Self::Anvil(io) => io.save_chunks(folder, chunks_data).await,
            Self::Pump(io) => io.save_chunks(folder, chunks_data).await,
        }
    }

    async fn flush_due(&self) {
        match self {
            Self::Linear(io) => io.flush_due().await,
            Self::Anvil(io) => io.flush_due().await,
            Self::Pump(io) => io.flush_due().await,
        }
    }

    async fn flush_all(&self) {
        match self {
            Self::Linear(io) => io.flush_all().await,
            Self::Anvil(io) => io.flush_all().await,
            Self::Pump(io) => io.flush_all().await,
        }
    }

    async fn is_chunk_generated(&self, folder: &LevelFolder, coord: Vector2<i32>) -> bool {
        match self {
            Self::Linear(io) => io.is_chunk_generated(folder, coord).await,
            Self::Anvil(io) => io.is_chunk_generated(folder, coord).await,
            Self::Pump(io) => io.is_chunk_generated(folder, coord).await,
        }
    }

    async fn delete_chunk(&self, folder: &LevelFolder, coord: Vector2<i32>) -> bool {
        match self {
            Self::Linear(io) => io.delete_chunk(folder, coord).await,
            Self::Anvil(io) => io.delete_chunk(folder, coord).await,
            Self::Pump(io) => io.delete_chunk(folder, coord).await,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chunk::{ChunkEntityData, ChunkSerializingError, io::Dirtiable};
    use bytes::Bytes;
    use pumpkin_config::chunk::AnvilChunkConfig;
    use std::{path::Path, sync::atomic::AtomicBool};

    fn folder(root: &Path) -> LevelFolder {
        LevelFolder {
            root_folder: root.into(),
            dim_folder: root.into(),
            region_folder: root.join("region"),
            entities_folder: root.join("entities"),
            poi_folder: root.join("poi"),
        }
    }

    fn entity_chunk(x: i32) -> ChunkEntityData {
        ChunkEntityData {
            x,
            z: 0,
            data: Mutex::new(Vec::new()),
            live: AtomicBool::new(false),
            dirty: AtomicBool::new(true),
        }
    }

    struct FallibleChunk {
        chunk: ChunkEntityData,
        fail: AtomicBool,
    }

    impl Dirtiable for FallibleChunk {
        fn is_dirty(&self) -> bool {
            self.chunk.is_dirty()
        }

        fn mark_dirty(&self, flag: bool) {
            self.chunk.mark_dirty(flag);
        }
    }

    impl PathFromLevelFolder for FallibleChunk {
        fn file_path(folder: &LevelFolder, file_name: &str) -> PathBuf {
            ChunkEntityData::file_path(folder, file_name)
        }
    }

    impl SingleChunkDataSerializer for FallibleChunk {
        fn to_bytes(&self) -> Result<Bytes, ChunkSerializingError> {
            if self.fail.load(Ordering::Relaxed) {
                return Err(ChunkSerializingError::ErrorSerializingChunk(
                    pumpkin_nbt::Error::SerdeError("serialization failed".into()),
                ));
            }
            self.chunk.to_bytes()
        }

        fn from_bytes(bytes: &Bytes, pos: Vector2<i32>) -> Result<Self, ChunkReadingError> {
            Ok(Self {
                chunk: ChunkEntityData::from_bytes(bytes, pos)?,
                fail: AtomicBool::new(false),
            })
        }

        fn position(&self) -> (i32, i32) {
            self.chunk.position()
        }
    }

    #[tokio::test]
    async fn failed_region_open_retries_unloaded_chunks() {
        let dir = tempfile::TempDir::new().unwrap();
        let folder = folder(dir.path());
        let entities = &folder.entities_folder;
        std::fs::write(entities, b"not a directory").unwrap();
        let manager =
            ChunkFileManager::<AnvilRegion, ChunkEntityData>::new(AnvilChunkConfig::default());
        let chunk = Arc::new(entity_chunk(0));
        let mut entity = pumpkin_nbt::compound::NbtCompound::new();
        entity.put_string("id", "minecraft:item".into());
        entity.put_int("Age", 123);
        chunk.data.lock().unwrap().push(entity.clone());
        assert!(
            manager
                .save_chunks(&folder, vec![(Vector2::new(0, 0), chunk.clone())])
                .await
                .is_err()
        );
        assert!(chunk.is_dirty());
        drop(chunk);
        std::fs::remove_file(entities).unwrap();
        std::fs::create_dir(entities).unwrap();
        let (tx, mut rx) = mpsc::channel(1);
        manager
            .fetch_chunks(&folder, &[Vector2::new(0, 0)], tx)
            .await;
        let Some(LoadedData::Loaded(chunk)) = rx.recv().await else {
            panic!("pending chunk was not returned");
        };
        assert_eq!(
            std::mem::take(&mut *chunk.data.lock().unwrap()),
            vec![entity.clone()]
        );
        drop(chunk);
        manager.flush_all().await;

        let reopened = AnvilRegion::open(&entities.join("r.0.0.mca"), Vector2::new(0, 0)).unwrap();
        let nbt = AnvilRegion::decode_chunk(reopened.read_chunk(0).unwrap().unwrap()).unwrap();
        let chunk = ChunkEntityData::from_bytes(&nbt, Vector2::new(0, 0)).unwrap();
        assert_eq!(*chunk.data.lock().unwrap(), vec![entity]);
    }

    #[tokio::test]
    async fn serialization_failure_preserves_the_rest_of_the_batch() {
        let dir = tempfile::TempDir::new().unwrap();
        let folder = folder(dir.path());
        let manager =
            ChunkFileManager::<AnvilRegion, FallibleChunk>::new(AnvilChunkConfig::default());
        let chunks = [false, true].map(|fail| {
            Arc::new(FallibleChunk {
                chunk: entity_chunk(i32::from(fail)),
                fail: AtomicBool::new(fail),
            })
        });
        assert!(
            manager
                .save_chunks(
                    &folder,
                    chunks
                        .iter()
                        .enumerate()
                        .map(|(index, chunk)| (Vector2::new(index as i32, 0), chunk.clone()))
                        .collect(),
                )
                .await
                .is_err()
        );
        let path = folder.entities_folder.join("r.0.0.mca");
        let region = AnvilRegion::open(&path, Vector2::new(0, 0)).unwrap();
        assert!(region.read_chunk(0).unwrap().is_some());
        assert!(chunks[1].is_dirty());
        chunks[1].fail.store(false, Ordering::Relaxed);
        drop(chunks);
        manager.flush_all().await;
        let region = AnvilRegion::open(&path, Vector2::new(0, 0)).unwrap();
        assert!(region.read_chunk(1).unwrap().is_some());
    }

    #[tokio::test]
    async fn chunk_generated_and_deleted_across_lifecycle() {
        let dir = tempfile::TempDir::new().unwrap();
        let folder = folder(dir.path());
        let manager =
            ChunkFileManager::<AnvilRegion, ChunkEntityData>::new(AnvilChunkConfig::default());
        let pos = Vector2::new(3, 5);
        let other_pos = Vector2::new(4, 5);

        assert!(!manager.is_chunk_generated(&folder, pos).await);
        assert!(!folder.entities_folder.join("r.0.0.mca").exists());
        assert!(!manager.delete_chunk(&folder, pos).await);

        let chunk = Arc::new(ChunkEntityData {
            x: pos.x,
            z: pos.y,
            data: Mutex::new(Vec::new()),
            live: AtomicBool::new(false),
            dirty: AtomicBool::new(true),
        });
        manager
            .save_chunks(&folder, vec![(pos, chunk)])
            .await
            .unwrap();

        assert!(manager.is_chunk_generated(&folder, pos).await);
        assert!(!manager.is_chunk_generated(&folder, other_pos).await);

        assert!(manager.delete_chunk(&folder, pos).await);
        assert!(!manager.is_chunk_generated(&folder, pos).await);
        assert!(!manager.delete_chunk(&folder, pos).await);

        let reopened = AnvilRegion::open(
            &folder.entities_folder.join("r.0.0.mca"),
            Vector2::new(0, 0),
        )
        .unwrap();
        assert!(!reopened.has_chunk(region_chunk_index(pos)));
    }

    fn marked_entity_chunk(mark: i32) -> Arc<ChunkEntityData> {
        let chunk = entity_chunk(0);
        let mut entity = pumpkin_nbt::compound::NbtCompound::new();
        entity.put_string("id", "minecraft:item".into());
        entity.put_int("Age", mark);
        chunk.data.lock().unwrap().push(entity);
        Arc::new(chunk)
    }

    async fn fetch_one<R: RegionFile>(
        manager: &ChunkFileManager<R, ChunkEntityData>,
        folder: &LevelFolder,
    ) -> LoadedData<Arc<ChunkEntityData>, ChunkReadingError> {
        let (tx, mut rx) = mpsc::channel(1);
        manager
            .fetch_chunks(folder, &[Vector2::new(0, 0)], tx)
            .await;
        rx.recv().await.expect("an answer for the chunk")
    }

    fn mark_of(loaded: &LoadedData<Arc<ChunkEntityData>, ChunkReadingError>) -> Option<i32> {
        match loaded {
            LoadedData::Loaded(chunk) => chunk.data.lock().unwrap()[0].get_int("Age"),
            _ => None,
        }
    }

    fn kept_files(folder: &LevelFolder) -> Vec<Vec<u8>> {
        std::fs::read_dir(folder.entities_folder.join("corrupted"))
            .map(|entries| {
                entries
                    .map(|entry| std::fs::read(entry.unwrap().path()).unwrap())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Saves a chunk, damages its stored record at `record_start + 20`, and lets the level do what it does with a
    /// chunk that fails to load: generate it again and save that.
    async fn damaged_chunk_is_kept<R: RegionFile>(
        config: R::Config,
        record_start: usize,
        record_len: impl Fn(&[u8]) -> usize,
    ) {
        let dir = tempfile::TempDir::new().unwrap();
        let folder = folder(dir.path());
        let pos = Vector2::new(0, 0);
        let path = folder.entities_folder.join(R::file_name(pos));

        let manager = ChunkFileManager::<R, ChunkEntityData>::new(config.clone());
        manager
            .save_chunks(&folder, vec![(pos, marked_entity_chunk(1))])
            .await
            .unwrap();
        manager.flush_all().await;
        drop(manager);

        let mut bytes = std::fs::read(&path).unwrap();
        bytes[record_start + 20] ^= 0xff;
        std::fs::write(&path, &bytes).unwrap();
        let record = bytes[record_start..record_start + record_len(&bytes)].to_vec();

        let manager = ChunkFileManager::<R, ChunkEntityData>::new(config.clone());
        assert!(matches!(
            fetch_one(&manager, &folder).await,
            LoadedData::Error(_)
        ));
        manager
            .save_chunks(&folder, vec![(pos, marked_entity_chunk(2))])
            .await
            .unwrap();
        manager.flush_all().await;
        drop(manager);

        assert_eq!(kept_files(&folder), vec![record]);
        let manager = ChunkFileManager::<R, ChunkEntityData>::new(config);
        assert_eq!(mark_of(&fetch_one(&manager, &folder).await), Some(2));
    }

    #[tokio::test]
    async fn damaged_pump_chunk_is_kept_aside_before_it_is_replaced() {
        damaged_chunk_is_kept::<PumpFile>((), 33 * 256, |bytes| {
            u32::from_be_bytes(bytes[260..264].try_into().unwrap()) as usize
        })
        .await;
    }

    #[tokio::test]
    async fn damaged_anvil_chunk_is_kept_aside_before_it_is_replaced() {
        damaged_chunk_is_kept::<AnvilRegion>(AnvilChunkConfig::default(), 8192, |_| 4096).await;
    }

    #[tokio::test]
    async fn damaged_linear_region_is_kept_aside_before_it_is_replaced() {
        let dir = tempfile::TempDir::new().unwrap();
        let folder = folder(dir.path());
        let pos = Vector2::new(0, 0);
        let path = folder.entities_folder.join("r.0.0.linear");

        let manager = ChunkFileManager::<LinearV2File, ChunkEntityData>::new(());
        manager
            .save_chunks(&folder, vec![(pos, marked_entity_chunk(1))])
            .await
            .unwrap();
        manager.flush_all().await;
        drop(manager);

        let mut bytes = std::fs::read(&path).unwrap();
        let end = bytes.len() - 1;
        bytes[end] ^= 0xff;
        std::fs::write(&path, &bytes).unwrap();

        let manager = ChunkFileManager::<LinearV2File, ChunkEntityData>::new(());
        assert!(mark_of(&fetch_one(&manager, &folder).await).is_none());
        manager
            .save_chunks(&folder, vec![(pos, marked_entity_chunk(2))])
            .await
            .unwrap();
        manager.flush_all().await;
        drop(manager);

        assert_eq!(kept_files(&folder), vec![bytes]);
        let manager = ChunkFileManager::<LinearV2File, ChunkEntityData>::new(());
        assert_eq!(mark_of(&fetch_one(&manager, &folder).await), Some(2));
    }

    #[tokio::test]
    async fn pump_region_without_a_valid_header_is_kept_aside() {
        let dir = tempfile::TempDir::new().unwrap();
        let folder = folder(dir.path());
        let pos = Vector2::new(0, 0);
        let path = folder.entities_folder.join("r.0.0.pump");
        std::fs::create_dir_all(&folder.entities_folder).unwrap();
        let bytes = vec![7u8; 10_000];
        std::fs::write(&path, &bytes).unwrap();

        let manager = ChunkFileManager::<PumpFile, ChunkEntityData>::new(());
        assert!(matches!(
            fetch_one(&manager, &folder).await,
            LoadedData::Missing(_)
        ));
        manager
            .save_chunks(&folder, vec![(pos, marked_entity_chunk(2))])
            .await
            .unwrap();
        manager.flush_all().await;
        drop(manager);

        assert_eq!(kept_files(&folder), vec![bytes]);
        let manager = ChunkFileManager::<PumpFile, ChunkEntityData>::new(());
        assert_eq!(mark_of(&fetch_one(&manager, &folder).await), Some(2));
    }

    #[tokio::test]
    async fn chunk_of_an_unsupported_version_stays_in_its_region() {
        let dir = tempfile::TempDir::new().unwrap();
        let folder = folder(dir.path());
        let pos = Vector2::new(0, 0);
        let path = folder.entities_folder.join("r.0.0.mca");
        std::fs::create_dir_all(&folder.entities_folder).unwrap();

        let mut root = pumpkin_nbt::compound::NbtCompound::new();
        root.put_int("DataVersion", i32::MAX);
        root.put("Position", pumpkin_nbt::tag::NbtTag::IntArray(vec![0, 0]));
        let nbt = pumpkin_nbt::Nbt::new(String::new(), root).write();
        let mut region = AnvilRegion::open(&path, pos).unwrap();
        region.stage_chunk(
            0,
            AnvilRegion::encode_chunk(nbt, &AnvilChunkConfig::default()).unwrap(),
        );
        region.flush(true).unwrap();
        drop(region);
        let before = std::fs::read(&path).unwrap();

        let manager =
            ChunkFileManager::<AnvilRegion, ChunkEntityData>::new(AnvilChunkConfig::default());
        assert!(matches!(
            fetch_one(&manager, &folder).await,
            LoadedData::Error(_)
        ));
        // the same position in another dimension or storage is not affected
        let other =
            ChunkFileManager::<AnvilRegion, ChunkEntityData>::new(AnvilChunkConfig::default());
        let other_dir = tempfile::TempDir::new().unwrap();
        let other_folder = self::folder(other_dir.path());
        other
            .save_chunks(&other_folder, vec![(pos, marked_entity_chunk(3))])
            .await
            .unwrap();
        other.flush_all().await;
        assert_eq!(mark_of(&fetch_one(&other, &other_folder).await), Some(3));

        manager
            .save_chunks(&folder, vec![(pos, marked_entity_chunk(2))])
            .await
            .unwrap();
        manager.flush_all().await;
        drop(manager);
        assert_eq!(std::fs::read(&path).unwrap(), before);
        assert!(kept_files(&folder).is_empty());
    }

    #[tokio::test]
    async fn chunk_of_a_region_that_cannot_be_opened_is_not_saved_over() {
        let dir = tempfile::TempDir::new().unwrap();
        let folder = folder(dir.path());
        let pos = Vector2::new(0, 0);
        let path = folder.entities_folder.join("r.0.0.pump");
        // a directory in its place makes the open fail the way a failing disk would
        std::fs::create_dir_all(&path).unwrap();

        let manager = ChunkFileManager::<PumpFile, ChunkEntityData>::new(());
        assert!(matches!(
            fetch_one(&manager, &folder).await,
            LoadedData::Error(_)
        ));
        std::fs::remove_dir(&path).unwrap();
        manager
            .save_chunks(&folder, vec![(pos, marked_entity_chunk(2))])
            .await
            .unwrap();
        manager.flush_all().await;
        assert!(!path.exists());

        // once the position reads again it is saved as usual
        assert!(matches!(
            fetch_one(&manager, &folder).await,
            LoadedData::Missing(_)
        ));
        manager
            .save_chunks(&folder, vec![(pos, marked_entity_chunk(4))])
            .await
            .unwrap();
        manager.flush_all().await;
        assert_eq!(mark_of(&fetch_one(&manager, &folder).await), Some(4));
    }

    /// An entity chunk whose saved form is padded to `size` bytes.
    struct PaddedChunk {
        chunk: ChunkEntityData,
        size: usize,
        saves: std::sync::atomic::AtomicUsize,
    }

    impl Dirtiable for PaddedChunk {
        fn is_dirty(&self) -> bool {
            self.chunk.is_dirty()
        }

        fn mark_dirty(&self, flag: bool) {
            self.chunk.mark_dirty(flag);
        }
    }

    impl PathFromLevelFolder for PaddedChunk {
        fn file_path(folder: &LevelFolder, file_name: &str) -> PathBuf {
            ChunkEntityData::file_path(folder, file_name)
        }
    }

    impl SingleChunkDataSerializer for PaddedChunk {
        fn to_bytes(&self) -> Result<Bytes, ChunkSerializingError> {
            self.saves.fetch_add(1, Ordering::Relaxed);
            let mut bytes = self.chunk.to_bytes()?.to_vec();
            bytes.resize(bytes.len().max(self.size), 0);
            Ok(bytes.into())
        }

        fn from_bytes(bytes: &Bytes, pos: Vector2<i32>) -> Result<Self, ChunkReadingError> {
            Ok(Self {
                chunk: ChunkEntityData::from_bytes(bytes, pos)?,
                size: 0,
                saves: std::sync::atomic::AtomicUsize::new(0),
            })
        }

        fn position(&self) -> (i32, i32) {
            self.chunk.position()
        }
    }

    async fn chunk_over_the_size_limit_keeps_its_last_save<R: RegionFile>(config: R::Config) {
        let dir = tempfile::TempDir::new().unwrap();
        let folder = folder(dir.path());
        let pos = Vector2::new(0, 0);
        let padded = |size| {
            Arc::new(PaddedChunk {
                chunk: entity_chunk(0),
                size,
                saves: std::sync::atomic::AtomicUsize::new(0),
            })
        };
        let limit = 64 * 1024 * 1024;

        let manager = ChunkFileManager::<R, PaddedChunk>::new(config.clone());
        // the largest chunk that is written is read back
        manager
            .save_chunks(&folder, vec![(pos, padded(limit))])
            .await
            .unwrap();
        manager.flush_all().await;
        drop(manager);
        let manager = ChunkFileManager::<R, PaddedChunk>::new(config.clone());
        let (tx, mut rx) = mpsc::channel(1);
        manager.fetch_chunks(&folder, &[pos], tx).await;
        assert!(matches!(rx.recv().await, Some(LoadedData::Loaded(_))));

        // a larger one is refused and what was stored stays
        let large = padded(limit + 1);
        assert!(
            manager
                .save_chunks(&folder, vec![(pos, large.clone())])
                .await
                .is_err()
        );
        // it is not written out again and again; it stays marked as changed for the next save of its world
        manager.flush_due().await;
        manager.flush_due().await;
        assert_eq!(large.saves.load(Ordering::Relaxed), 1);
        assert!(large.is_dirty());
        drop(manager);
        let manager = ChunkFileManager::<R, PaddedChunk>::new(config);
        let (tx, mut rx) = mpsc::channel(1);
        manager.fetch_chunks(&folder, &[pos], tx).await;
        assert!(matches!(rx.recv().await, Some(LoadedData::Loaded(_))));
        assert!(kept_files(&folder).is_empty());
    }

    #[tokio::test]
    async fn pump_chunk_over_the_size_limit_keeps_its_last_save() {
        chunk_over_the_size_limit_keeps_its_last_save::<PumpFile>(()).await;
    }

    #[tokio::test]
    async fn anvil_chunk_over_the_size_limit_keeps_its_last_save() {
        chunk_over_the_size_limit_keeps_its_last_save::<AnvilRegion>(AnvilChunkConfig::default())
            .await;
    }
}
