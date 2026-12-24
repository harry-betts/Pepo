use crate::{
    entity::{NBTStorage, player::Player},
    server::Server,
};
use crossbeam::atomic::AtomicCell;
use pumpkin_inventory::screen_handler::ScreenHandler;
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_world::data::player_data::{PlayerDataError, PlayerDataStorage};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU64, Ordering},
};
use std::{
    collections::HashMap,
    path::PathBuf,
    time::{Duration, Instant},
};
use tracing::{debug, error};

/// Keeps a snapshot from being written over a newer one of the same player.
#[derive(Default)]
struct SaveOrder {
    next: AtomicU64,
    written: Mutex<HashMap<uuid::Uuid, u64>>,
}

impl SaveOrder {
    /// To be taken when the snapshot is.
    fn stamp(&self) -> u64 {
        self.next.fetch_add(1, Ordering::Relaxed)
    }

    /// Runs `write` unless a later snapshot of `uuid` was written already. Writes take turns.
    fn write<T>(&self, uuid: uuid::Uuid, stamp: u64, write: impl FnOnce() -> T) -> Option<T> {
        let mut written = self
            .written
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if written.get(&uuid).is_some_and(|last| *last > stamp) {
            return None;
        }
        written.insert(uuid, stamp);
        Some(write())
    }
}

/// Helper for managing player data in the server context.
///
/// This struct provides server-wide access to the `PlayerDataStorage` and
/// convenience methods for player handling.
pub struct ServerPlayerData {
    storage: Arc<PlayerDataStorage>,
    save_interval: Duration,
    last_save: AtomicCell<Instant>,
    /// Players whose connection ended but whose data is not saved yet; a login of the same player waits for them.
    leaving: std::sync::Mutex<std::collections::HashSet<uuid::Uuid>>,
    /// `players/stats`, one vanilla `ServerStatsCounter` JSON file per player.
    stats_dir: PathBuf,
    save_order: Arc<SaveOrder>,
}

impl ServerPlayerData {
    /// Creates a new `ServerPlayerData` with specified configuration.
    pub fn new(data_path: impl Into<PathBuf>, save_interval: Duration, enabled: bool) -> Self {
        let data_path = data_path.into();
        let stats_dir = data_path
            .parent()
            .map_or_else(|| PathBuf::from("stats"), |p| p.join("stats"));
        Self {
            stats_dir,
            storage: Arc::new(PlayerDataStorage::new(data_path, enabled)),
            save_interval,
            last_save: AtomicCell::new(Instant::now()),
            leaving: std::sync::Mutex::new(std::collections::HashSet::new()),
            save_order: Arc::default(),
        }
    }

    fn stats_json(player: &Player) -> String {
        player
            .stats
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .to_json()
    }

    fn write_stats_file(dir: &std::path::Path, uuid: &uuid::Uuid, json: &str) {
        // written beside the file and renamed over it, so a save that stops half way leaves the file before it
        let temporary = dir.join(format!("{uuid}.json_tmp"));
        if let Err(e) = std::fs::create_dir_all(dir)
            .and_then(|()| std::fs::write(&temporary, json))
            .and_then(|()| std::fs::rename(&temporary, dir.join(format!("{uuid}.json"))))
        {
            error!("Failed to save statistics for {uuid}: {e}");
        }
    }

    /// Marks a player as disconnecting until `handle_player_leave` has saved its data.
    pub fn mark_leaving(&self, uuid: uuid::Uuid) {
        self.leaving
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(uuid);
    }

    /// Whether a disconnecting player's data is still being saved.
    pub fn is_leaving(&self, uuid: &uuid::Uuid) -> bool {
        self.leaving
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .contains(uuid)
    }

    /// Handles a player leaving the server.
    ///
    /// This function saves player data when they disconnect.
    ///
    /// # Arguments
    ///
    /// * `player` - The player who left.
    ///
    /// # Returns
    ///
    /// A Result indicating success or the error that occurred.
    pub fn handle_player_leave(&self, player: &Arc<Player>) -> Result<(), PlayerDataError> {
        player
            .player_screen_handler
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .on_closed(player.as_ref());
        player.on_handled_screen_closed();

        let uuid = player.gameprofile.id;
        let mut nbt = NbtCompound::new();
        let stamp = self.save_order.stamp();
        player.write_nbt(&mut nbt);

        let result = self
            .save_order
            .write(uuid, stamp, || {
                if self.storage.is_save_enabled() {
                    Self::write_stats_file(&self.stats_dir, &uuid, &Self::stats_json(player));
                }
                self.storage.save_player_data(&uuid, nbt)
            })
            .unwrap_or(Ok(()));
        self.leaving
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&player.gameprofile.id);
        result?;
        Ok(())
    }

    /// Performs periodic maintenance tasks.
    ///
    /// This function is called synchronously on the server tick loop to check
    /// if it is time to save player data.
    pub fn tick(&self, server: &Server) {
        let now = Instant::now();

        // Only save players periodically based on save_interval
        let last_save = self.last_save.load();
        let should_save = now.duration_since(last_save) >= self.save_interval;

        if should_save && self.storage.is_save_enabled() {
            self.last_save.store(now);
            // Snapshot all online players periodically across all worlds
            let mut snapshots = Vec::new();
            for world in server.worlds.load().iter() {
                for player in world.players.load().iter() {
                    let mut nbt = NbtCompound::new();
                    let stamp = self.save_order.stamp();
                    player.write_nbt(&mut nbt);
                    snapshots.push((player.gameprofile.id, stamp, nbt, Self::stats_json(player)));
                }
            }

            if snapshots.is_empty() {
                return;
            }

            let storage = self.storage.clone();
            let stats_dir = self.stats_dir.clone();
            let save_order = self.save_order.clone();
            // The tick runs on a simulation thread with no Tokio context, so use the
            // server's runtime handle instead of `tokio::task::spawn_blocking`.
            server.runtime.spawn_blocking(move || {
                for (uuid, stamp, nbt, stats) in snapshots {
                    save_order.write(uuid, stamp, || {
                        Self::write_stats_file(&stats_dir, &uuid, &stats);
                        if let Err(e) = storage.save_player_data(&uuid, nbt) {
                            error!("Failed to save player data for {uuid}: {e}");
                        }
                    });
                }
                debug!("Periodic player data save completed");
            });
        }
    }

    /// Saves all players' data immediately.
    ///
    /// This function immediately saves all online players' data to disk.
    /// Useful for server shutdown or backup operations.
    pub fn save_all_players(&self, server: &Server) -> Result<(), PlayerDataError> {
        let mut total_players = 0;

        // Save players from all worlds
        for world in server.worlds.load().iter() {
            for player in world.players.load().iter() {
                self.extract_data_and_save_player(player)?;
                total_players += 1;
            }
        }

        debug!("Saved data for {total_players} online players");
        Ok(())
    }

    /// Loads the saved data of a player. `Ok(None)` is a player without saved data, who starts with new data.
    ///
    /// An error means the player has data that could not be loaded. The caller must not let the player in: a new
    /// player in its place would be saved over that data.
    pub fn load_data(&self, uuid: &uuid::Uuid) -> Result<Option<NbtCompound>, PlayerDataError> {
        let result = self.storage.load_player_data(uuid);

        match result {
            Ok((should_load, data)) => {
                if !should_load {
                    // No data to load, continue with default data
                    return Ok(None);
                }
                let mut data = data;
                self.merge_stats_file(uuid, &mut data);
                Ok(Some(data))
            }
            Err(e) => {
                error!("Error loading player data for {uuid}: {e}");
                Err(e)
            }
        }
    }

    /// Puts the statistics of `players/stats/<uuid>.json` (when it exists) into `data` as the `Statistics` compound `Player` reads.
    fn merge_stats_file(&self, uuid: &uuid::Uuid, data: &mut NbtCompound) {
        let Ok(text) = std::fs::read_to_string(self.stats_dir.join(format!("{uuid}.json"))) else {
            return;
        };
        let mut stats = crate::entity::player::statistics::Statistics::default();
        stats.read_json(&text);
        stats.write_nbt(data);
    }

    /// Extracts and saves data from a player.
    ///
    /// This function extracts NBT data from a player and saves it to disk.
    ///
    /// # Arguments
    ///
    /// * `player` - The player to extract and save data for.
    ///
    /// # Returns
    ///
    /// A Result indicating success or the error that occurred.
    pub fn extract_data_and_save_player(&self, player: &Player) -> Result<(), PlayerDataError> {
        if !self.storage.is_save_enabled() {
            return Ok(());
        }

        let uuid = player.gameprofile.id;
        let mut nbt = NbtCompound::new();
        let stamp = self.save_order.stamp();
        player.write_nbt(&mut nbt);

        self.save_order
            .write(uuid, stamp, || {
                Self::write_stats_file(&self.stats_dir, &uuid, &Self::stats_json(player));
                self.storage.save_player_data(&uuid, nbt)
            })
            .unwrap_or(Ok(()))
    }
}

#[cfg(test)]
mod test {
    use crate::data::player_server::{SaveOrder, ServerPlayerData};
    use pumpkin_nbt::compound::NbtCompound;
    use pumpkin_world::data::player_data::PlayerDataStorage;
    use std::time::Duration;
    use std::time::Instant;
    use tempfile::tempdir;
    use uuid::Uuid;

    #[test]
    fn an_older_snapshot_is_not_written_over_a_newer_one() {
        let order = SaveOrder::default();
        let uuid = Uuid::new_v4();
        let (periodic, leaving) = (order.stamp(), order.stamp());

        assert_eq!(order.write(uuid, leaving, || ()), Some(()));
        assert_eq!(order.write(uuid, periodic, || ()), None);
        assert_eq!(order.write(uuid, order.stamp(), || ()), Some(()));
    }

    #[tokio::test]
    async fn player_data_storage_new() {
        // Create a temporary directory for testing
        let temp_dir = tempdir().unwrap();
        let path = temp_dir.path().to_path_buf();

        let storage = PlayerDataStorage::new(path.clone(), true);

        assert_eq!(storage.get_data_path().as_path(), path.as_path());
        // Note: save_enabled might be configured differently in your actual code
    }

    #[tokio::test]
    async fn player_data_storage_get_player_data_path() {
        let temp_dir = tempdir().unwrap();
        let path = temp_dir.path().to_path_buf();

        let storage = PlayerDataStorage::new(path.clone(), true);

        let uuid = Uuid::new_v4();
        let expected_path = path.join(format!("{uuid}.dat"));

        assert_eq!(storage.get_player_data_path(&uuid), expected_path);
    }

    #[tokio::test]
    async fn player_data_storage_save_and_load() {
        let temp_dir = tempdir().unwrap();
        let path = temp_dir.path().to_path_buf();

        let storage = PlayerDataStorage::new(path, true); // Ensure saving is enabled for this test

        let uuid = Uuid::new_v4();

        // Create test data
        let mut nbt = NbtCompound::new();
        nbt.put_string("TestKey", "TestValue".to_string());
        nbt.put_int("TestInt", 42);

        // Save the data
        storage.save_player_data(&uuid, nbt).unwrap();

        // Load the data
        let (load_success, loaded_nbt) = storage.load_player_data(&uuid).unwrap();

        assert!(load_success);
        assert_eq!(loaded_nbt.get_string("TestKey").unwrap(), "TestValue");
        assert_eq!(loaded_nbt.get_int("TestInt").unwrap(), 42);
    }

    #[tokio::test]
    async fn player_data_storage_load_nonexistent() {
        let temp_dir = tempdir().unwrap();
        let path = temp_dir.path().to_path_buf();

        let storage = PlayerDataStorage::new(path, true); // Ensure saving is enabled for this test

        let uuid = Uuid::new_v4();

        // Try to load non-existent data
        let (load_success, empty_nbt) = storage.load_player_data(&uuid).unwrap();

        assert!(!load_success);
        assert_eq!(empty_nbt.child_tags.len(), 0);
    }

    #[tokio::test]
    async fn player_data_storage_disabled() {
        let temp_dir = tempdir().unwrap();
        let path = temp_dir.path().to_path_buf();

        let storage = PlayerDataStorage::new(path, false);

        let uuid = Uuid::new_v4();
        let mut nbt = NbtCompound::new();
        nbt.put_string("TestKey", "TestValue".to_string());

        // Save should succeed but do nothing
        let save_result = storage.save_player_data(&uuid, nbt);
        assert!(save_result.is_ok());

        // Load should return empty data
        let (load_success, empty_nbt) = storage.load_player_data(&uuid).unwrap();
        assert!(!load_success);
        assert_eq!(empty_nbt.child_tags.len(), 0);
    }

    #[tokio::test]
    async fn server_player_data_new() {
        let temp_dir = tempdir().unwrap();
        let path = temp_dir.path().to_path_buf();
        let save_interval = Duration::from_mins(5);

        let player_data = ServerPlayerData::new(path, save_interval, true);

        assert_eq!(player_data.save_interval, save_interval);
        assert!(
            Instant::now().duration_since(player_data.last_save.load()) < Duration::from_secs(1)
        );
    }

    #[tokio::test]
    async fn player_data_file_structure() {
        let temp_dir = tempdir().unwrap();
        let path = temp_dir.path().to_path_buf();

        let uuid = Uuid::new_v4();
        let storage = PlayerDataStorage::new(path, true);

        // Create and save player data
        let mut nbt = NbtCompound::new();
        nbt.put_string("name", "TestPlayer".to_string());
        nbt.put_int("level", 42);
        storage.save_player_data(&uuid, nbt).unwrap();

        // Verify the file exists
        let player_data_path = storage.get_player_data_path(&uuid);
        assert!(player_data_path.exists());

        // Load it again and verify content
        let (success, loaded_data) = storage.load_player_data(&uuid).unwrap();
        assert!(success);
        assert_eq!(loaded_data.get_string("name").unwrap(), "TestPlayer");
        assert_eq!(loaded_data.get_int("level").unwrap(), 42);
    }

    #[test]
    fn saved_data_that_cannot_be_read_is_an_error_not_a_new_player() {
        let temp_dir = tempdir().unwrap();
        let data_dir = temp_dir.path().join("data");
        let players = ServerPlayerData::new(data_dir.clone(), Duration::from_secs(60), true);
        let uuid = Uuid::new_v4();
        assert!(matches!(players.load_data(&uuid), Ok(None)));

        std::fs::write(data_dir.join(format!("{uuid}.dat")), b"not a player").unwrap();
        assert!(players.load_data(&uuid).is_err());
        assert_eq!(
            std::fs::read(data_dir.join(format!("{uuid}.dat"))).unwrap(),
            b"not a player"
        );
    }
}
