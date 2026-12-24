use pumpkin_nbt::compound::NbtCompound;
use std::fs::{File, create_dir_all};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use tracing::{debug, error, warn};
use uuid::Uuid;

/// Manages the storage and retrieval of player data from disk and memory cache.
///
/// This struct provides functions to load and save player data to/from NBT files,
/// with a memory cache to handle player disconnections temporarily.
pub struct PlayerDataStorage {
    /// Path to the directory where player data is stored
    data_path: PathBuf,
    /// Whether player data saving is enabled
    save_enabled: bool,
    /// Held while the files of a player are read or replaced.
    files: std::sync::Mutex<()>,
}

/// What the file a save replaces is renamed to.
const BACKUP_SUFFIX: &str = ".dat_old";

/// The most bytes the data of one player may take before compression: what `read_gzip_compound_tag` reads.
pub const MAX_PLAYER_DATA_BYTES: usize = 64 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum PlayerDataError {
    #[error("IO error: {0}")]
    Io(#[from] io::Error),
    #[error("NBT error: {0}")]
    Nbt(String),
}

impl PlayerDataStorage {
    /// Creates a new `PlayerDataStorage` with the specified data path and cache expiration time.
    pub fn new(data_path: impl Into<PathBuf>, enabled: bool) -> Self {
        let path = data_path.into();
        if !path.exists()
            && let Err(e) = create_dir_all(&path)
        {
            error!(
                "Failed to create player data directory at {}: {e}",
                path.display()
            );
        }

        Self {
            data_path: path,
            save_enabled: enabled,
            files: std::sync::Mutex::new(()),
        }
    }

    #[must_use]
    pub const fn get_data_path(&self) -> &PathBuf {
        &self.data_path
    }

    #[must_use]
    pub const fn is_save_enabled(&self) -> bool {
        self.save_enabled
    }

    pub const fn set_save_enabled(&mut self, enabled: bool) {
        self.save_enabled = enabled;
    }

    /// Returns the path for a player's data file based on their UUID.
    #[must_use]
    pub fn get_player_data_path(&self, uuid: &Uuid) -> PathBuf {
        self.get_data_path().join(format!("{uuid}.dat"))
    }

    fn path_with(&self, uuid: &Uuid, suffix: &str) -> PathBuf {
        self.get_data_path().join(format!("{uuid}{suffix}"))
    }

    /// Reads one player file. `Ok(None)` when there is no such file.
    fn read_file(path: &Path) -> Result<Option<NbtCompound>, PlayerDataError> {
        let file = match File::open(path) {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(PlayerDataError::Io(e)),
        };
        pumpkin_nbt::nbt_compress::read_gzip_compound_tag(file)
            .map(Some)
            .map_err(|e| PlayerDataError::Nbt(e.to_string()))
    }

    /// Loads the data of a player, as vanilla's `PlayerDataStorage.load` does: `<uuid>.dat`, and when that file
    /// cannot be read, the file the save before it left as `<uuid>.dat_old`. The unreadable file is then kept as
    /// `<uuid>_corrupted_<time>.dat`.
    ///
    /// `Ok((false, _))` is a player without saved data. An error means there is data that could not be loaded: the
    /// files stay as they are and the player must not be given new data, which a save would put in their place.
    pub fn load_player_data(&self, uuid: &Uuid) -> Result<(bool, NbtCompound), PlayerDataError> {
        // If player data saving is disabled, return empty data
        if !self.is_save_enabled() {
            return Ok((false, NbtCompound::new()));
        }
        let _files = self
            .files
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);

        let path = self.get_player_data_path(uuid);
        let backup = self.path_with(uuid, BACKUP_SUFFIX);
        let nbt = match Self::read_file(&path) {
            Ok(Some(nbt)) => nbt,
            // a save that stopped between its two renames leaves only the file before it
            Ok(None) => match Self::read_file(&backup) {
                Ok(Some(nbt)) => {
                    warn!(
                        "The player data of {uuid} is missing; loading {}",
                        backup.display()
                    );
                    nbt
                }
                Ok(None) => {
                    debug!("No player data file found for {uuid}");
                    return Ok((false, NbtCompound::new()));
                }
                Err(e) => {
                    error!(
                        "Failed to read {}, the only player data of {uuid}: {e}. The file is left as it is.",
                        backup.display()
                    );
                    return Err(e);
                }
            },
            // the file may be fine: nothing is moved for a read that failed
            Err(PlayerDataError::Io(e)) => {
                error!("Failed to open player data file for {uuid}: {e}");
                return Err(PlayerDataError::Io(e));
            }
            Err(e) => {
                let Ok(Some(nbt)) = Self::read_file(&backup) else {
                    error!(
                        "Failed to read player data for {uuid}: {e}. There is no earlier file to load instead, so {} is left as it is: repair it, put a backup in its place, or remove it to let the player start again.",
                        path.display()
                    );
                    return Err(e);
                };
                let kept = self.path_with(
                    uuid,
                    &format!("_corrupted_{}.dat", crate::chunk::io::aside_stamp()),
                );
                // out of the way first, or the next save would make it the file before
                if kept.exists() || std::fs::rename(&path, &kept).is_err() {
                    error!(
                        "Failed to read player data for {uuid}: {e}. The file could not be renamed and is left as it is."
                    );
                    return Err(e);
                }
                error!(
                    "Failed to read player data for {uuid}: {e}. The file is kept as {} and the data of the save before it ({}) is loaded.",
                    kept.display(),
                    backup.display()
                );
                nbt
            }
        };
        Self::checked(uuid, nbt).map(|nbt| (true, nbt))
    }

    /// Refuses data of a version this server does not read and upgrades older data.
    fn checked(uuid: &Uuid, mut nbt: NbtCompound) -> Result<NbtCompound, PlayerDataError> {
        debug!("Loaded player data for {uuid} from disk");
        match nbt.get_int("DataVersion") {
            // newer data: refuse the player (nothing is written, the file stays as it is)
            Some(version) if version > crate::datafix::CURRENT_DATA_VERSION => {
                error!(
                    "Refusing to load the player data of {uuid}: it was saved by a NEWER version of the game (DataVersion {version}, this server supports up to {})",
                    crate::datafix::CURRENT_DATA_VERSION
                );
                return Err(PlayerDataError::Nbt(format!(
                    "player data has DataVersion {version}, newer than {}",
                    crate::datafix::CURRENT_DATA_VERSION
                )));
            }
            Some(version) if version < crate::datafix::MINIMUM_DATA_VERSION => {
                error!(
                    "Refusing to load the player data of {uuid}: it was saved by a version older than 1.18 (DataVersion {version}). Upgrade the world with the vanilla server first (java -jar server.jar --forceUpgrade)"
                );
                return Err(PlayerDataError::Nbt(format!(
                    "player data has DataVersion {version}, older than {}",
                    crate::datafix::MINIMUM_DATA_VERSION
                )));
            }
            version => {
                let version = version.unwrap_or(crate::datafix::CURRENT_DATA_VERSION);
                if version < crate::datafix::CURRENT_DATA_VERSION {
                    crate::datafix::warn_old_data(version, "player data");
                    crate::datafix::upgrade_player(&mut nbt, version);
                }
            }
        }
        Ok(nbt)
    }

    /// Saves the data of a player the way vanilla's `PlayerDataStorage.save` does: the data is written to
    /// `<uuid>.dat_tmp` and synced, the current file becomes `<uuid>.dat_old`, and the new one takes its place. A
    /// save that stops at any point leaves a whole file to load.
    ///
    /// Data that would not be read back (more than [`MAX_PLAYER_DATA_BYTES`]) is not written.
    pub fn save_player_data(&self, uuid: &Uuid, data: NbtCompound) -> Result<(), PlayerDataError> {
        // Skip saving if disabled in config
        if !self.is_save_enabled() {
            return Ok(());
        }

        let bytes = pumpkin_nbt::Nbt::new(String::new(), data).write();
        if bytes.len() > MAX_PLAYER_DATA_BYTES {
            error!(
                "The data of player {uuid} takes {} bytes, more than the {MAX_PLAYER_DATA_BYTES} that are read back. It is not saved; the last save stays.",
                bytes.len()
            );
            return Err(PlayerDataError::Nbt(format!(
                "player data of {} bytes is too large",
                bytes.len()
            )));
        }

        let _files = self
            .files
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let path = self.get_player_data_path(uuid);
        let temporary = self.path_with(uuid, ".dat_tmp");
        let written = (|| -> io::Result<()> {
            if let Some(parent) = path.parent() {
                create_dir_all(parent)?;
            }
            let mut encoder = flate2::write::GzEncoder::new(
                File::create(&temporary)?,
                flate2::Compression::default(),
            );
            encoder.write_all(&bytes)?;
            encoder.finish()?.sync_data()?;
            match std::fs::rename(&path, self.path_with(uuid, BACKUP_SUFFIX)) {
                Ok(()) => {}
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => return Err(e),
            }
            std::fs::rename(&temporary, &path)
        })();
        match written {
            Ok(()) => {
                debug!("Saved player data for {uuid} to disk");
                Ok(())
            }
            Err(e) => {
                error!("Failed to save player data for {uuid}: {e}");
                let _ = std::fs::remove_file(&temporary);
                Err(PlayerDataError::Io(e))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pumpkin_nbt::tag::NbtTag;

    fn player(mark: i32) -> NbtCompound {
        let mut nbt = NbtCompound::new();
        nbt.put_int("DataVersion", crate::datafix::CURRENT_DATA_VERSION);
        nbt.put_int("Mark", mark);
        nbt.put("Pos", NbtTag::List(vec![NbtTag::Double(1.5); 3]));
        nbt
    }

    fn storage() -> (tempfile::TempDir, PlayerDataStorage, Uuid) {
        let dir = tempfile::tempdir().unwrap();
        let storage = PlayerDataStorage::new(dir.path(), true);
        (dir, storage, Uuid::from_u128(7))
    }

    fn mark(storage: &PlayerDataStorage, uuid: &Uuid) -> Option<i32> {
        let (found, nbt) = storage.load_player_data(uuid).ok()?;
        found.then(|| nbt.get_int("Mark")).flatten()
    }

    fn files(dir: &tempfile::TempDir) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn a_save_keeps_the_file_before_it_as_dat_old() {
        let (dir, storage, uuid) = storage();
        storage.save_player_data(&uuid, player(1)).unwrap();
        assert_eq!(files(&dir), vec![format!("{uuid}.dat")]);
        storage.save_player_data(&uuid, player(2)).unwrap();
        assert_eq!(
            files(&dir),
            vec![format!("{uuid}.dat"), format!("{uuid}.dat_old")]
        );
        assert_eq!(mark(&storage, &uuid), Some(2));
        std::fs::remove_file(dir.path().join(format!("{uuid}.dat"))).unwrap();
        // a save that stopped between its two renames leaves only the file before it
        assert_eq!(mark(&storage, &uuid), Some(1));
    }

    #[test]
    fn a_file_that_cannot_be_read_is_kept_and_the_one_before_it_is_loaded() {
        let (dir, storage, uuid) = storage();
        storage.save_player_data(&uuid, player(1)).unwrap();
        storage.save_player_data(&uuid, player(2)).unwrap();
        let path = dir.path().join(format!("{uuid}.dat"));
        let cut = std::fs::read(&path).unwrap()[..20].to_vec();
        std::fs::write(&path, &cut).unwrap();

        assert_eq!(mark(&storage, &uuid), Some(1));
        let kept: Vec<String> = files(&dir)
            .into_iter()
            .filter(|name| name.starts_with(&format!("{uuid}_corrupted_")))
            .collect();
        assert_eq!(kept.len(), 1, "{:?}", files(&dir));
        assert_eq!(std::fs::read(dir.path().join(&kept[0])).unwrap(), cut);

        // the next save does not put anything over the file that was loaded until it has a newer one
        storage.save_player_data(&uuid, player(3)).unwrap();
        assert_eq!(mark(&storage, &uuid), Some(3));
        std::fs::remove_file(&path).unwrap();
        assert_eq!(mark(&storage, &uuid), Some(1));
    }

    #[test]
    fn a_file_that_cannot_be_read_and_has_no_file_before_it_is_an_error_and_stays() {
        let (dir, storage, uuid) = storage();
        let path = dir.path().join(format!("{uuid}.dat"));
        std::fs::write(&path, b"not a player").unwrap();
        for _ in 0..2 {
            assert!(storage.load_player_data(&uuid).is_err());
            assert_eq!(std::fs::read(&path).unwrap(), b"not a player");
        }
        assert_eq!(files(&dir), vec![format!("{uuid}.dat")]);
    }

    #[test]
    fn a_file_of_a_newer_version_is_an_error_and_stays() {
        let (dir, storage, uuid) = storage();
        storage.save_player_data(&uuid, player(1)).unwrap();
        let mut newer = player(2);
        newer.put_int("DataVersion", i32::MAX);
        storage.save_player_data(&uuid, newer).unwrap();
        let before = files(&dir);
        assert!(storage.load_player_data(&uuid).is_err());
        assert_eq!(files(&dir), before);
    }

    #[test]
    fn data_too_large_to_read_back_is_not_written() {
        let (_dir, storage, uuid) = storage();
        storage.save_player_data(&uuid, player(1)).unwrap();
        let mut large = player(2);
        large.put(
            "Padding",
            NbtTag::ByteArray(vec![0; 64 * 1024 * 1024].into()),
        );
        assert!(storage.save_player_data(&uuid, large).is_err());
        assert_eq!(mark(&storage, &uuid), Some(1));
    }

    #[test]
    fn damaged_files_load_as_an_error_or_as_data() {
        use std::io::Write;

        let (dir, storage, uuid) = storage();
        storage.save_player_data(&uuid, player(1)).unwrap();
        let path = dir.path().join(format!("{uuid}.dat"));
        let file = std::fs::read(&path).unwrap();
        let nbt = pumpkin_nbt::Nbt::new(String::new(), player(1)).write();
        let mut state = 0x9E37_79B9_7F4A_7C15u64;
        let mut next = move |limit: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % limit as u64) as usize
        };
        let mut copies: Vec<Vec<u8>> = (0..file.len()).map(|len| file[..len].to_vec()).collect();
        for round in 0..2000 {
            // damage to the file itself, and to the data inside an intact gzip stream
            let inside = round % 2 == 0;
            let mut copy = if inside { nbt.to_vec() } else { file.clone() };
            for _ in 0..=next(3) {
                let at = next(copy.len());
                copy[at] ^= 1 << next(8);
            }
            if inside {
                copy.truncate(copy.len() - next(4) * next(copy.len()) / 4);
                let mut encoder =
                    flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
                encoder.write_all(&copy).unwrap();
                copy = encoder.finish().unwrap();
            }
            copies.push(copy);
        }
        for copy in copies {
            for name in std::fs::read_dir(dir.path()).unwrap() {
                std::fs::remove_file(name.unwrap().path()).unwrap();
            }
            std::fs::write(&path, &copy).unwrap();
            let _ = storage.load_player_data(&uuid);
        }
    }
}
