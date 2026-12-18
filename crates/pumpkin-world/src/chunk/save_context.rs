//! What a chunk needs from its level when it is written as vanilla NBT (D45).
//!
//! Vanilla stores the structure starts a chunk owns (`structures.starts`), the references to starts that reach into it
//! (`structures.References`) and `LastUpdate` in every chunk. Pumpkin does not keep any of that in memory: a start is a
//! pure function of the seed and the chunk, so the serialiser asks this context to derive it (through the bounded start
//! memo) while the chunk is being written, and drops the result again.
//!
//! The one piece of state that is not derivable is vanilla's `StructureStart.references` counter: a start handed to an
//! explorer map (`skip_existing_chunks`) gets `references = 1` and is never handed out again. [`ReferencedStarts`] keeps
//! those (a few entries per map ever made) in a small file next to the dimension data.

use std::{
    collections::HashSet,
    path::PathBuf,
    sync::{Mutex, PoisonError},
};

use pumpkin_data::{chunk::ChunkStatus, structures::StructureKeys};
use pumpkin_nbt::compound::NbtCompound;

/// Chunk custom data (namespace, key): the structure names (`minecraft:village_plains`) whose saved start had
/// `references >= 1` when the chunk was read from disk. Only present on such chunks, never written back as custom data.
pub const REFERENCED_NAMESPACE: &str = "pumpkin";
pub const REFERENCED_KEY: &str = "referenced_starts";

/// Supplies the level-dependent parts of a chunk written as vanilla NBT.
pub trait ChunkSaveContext: Send + Sync {
    /// The vanilla `structures` compound of chunk `(x, z)` saved at `status` (`starts` and `References`).
    fn structures(&self, x: i32, z: i32, status: ChunkStatus) -> NbtCompound;

    /// Vanilla `LastUpdate`: the game time of this save.
    fn last_update(&self) -> i64;
}

/// The starts explorer maps have used (vanilla `StructureStart.references >= 1`), persisted one per line as
/// `<structure> <chunk x> <chunk z>`.
pub struct ReferencedStarts {
    starts: Mutex<HashSet<(StructureKeys, i32, i32)>>,
    file: Option<PathBuf>,
}

impl ReferencedStarts {
    /// Reads the saved set from `file` (a missing file is an empty set). `None` keeps the set in memory only.
    #[must_use]
    pub fn load(file: Option<PathBuf>) -> Self {
        let mut starts = HashSet::new();
        if let Some(text) = file
            .as_ref()
            .and_then(|path| std::fs::read_to_string(path).ok())
        {
            for line in text.lines() {
                let mut parts = line.split_whitespace();
                let (Some(name), Some(x), Some(z)) = (parts.next(), parts.next(), parts.next())
                else {
                    continue;
                };
                if let (Some(key), Ok(x), Ok(z)) = (
                    StructureKeys::from_name(name.strip_prefix("minecraft:").unwrap_or(name)),
                    x.parse(),
                    z.parse(),
                ) {
                    starts.insert((key, x, z));
                }
            }
        }
        Self {
            starts: Mutex::new(starts),
            file,
        }
    }

    #[must_use]
    pub fn contains(&self, structure: StructureKeys, x: i32, z: i32) -> bool {
        self.starts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(&(structure, x, z))
    }

    /// Vanilla `StructureStart.addReference` for a start a map pointed at. Returns `false` when it was already used
    /// (vanilla `canBeReferenced`: `references < 1`).
    pub fn add(&self, structure: StructureKeys, x: i32, z: i32) -> bool {
        let mut starts = self.starts.lock().unwrap_or_else(PoisonError::into_inner);
        if !starts.insert((structure, x, z)) {
            return false;
        }
        if let Some(path) = &self.file {
            use std::io::Write;
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            if let Ok(mut file) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
            {
                let _ = writeln!(file, "minecraft:{} {x} {z}", structure.to_name());
            }
        }
        true
    }
}

/// Parses a structure name as vanilla writes it (`minecraft:village_plains`).
#[must_use]
pub fn structure_from_registry_name(name: &str) -> Option<StructureKeys> {
    StructureKeys::from_name(name.strip_prefix("minecraft:").unwrap_or(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_start_is_handed_out_once_and_survives_a_restart() {
        let dir = tempfile::TempDir::new().unwrap();
        let file = dir.path().join("data").join("refs.txt");
        let starts = ReferencedStarts::load(Some(file.clone()));
        assert!(!starts.contains(StructureKeys::BuriedTreasure, 3, -4));
        assert!(starts.add(StructureKeys::BuriedTreasure, 3, -4));
        assert!(!starts.add(StructureKeys::BuriedTreasure, 3, -4));
        assert!(starts.contains(StructureKeys::BuriedTreasure, 3, -4));
        assert!(!starts.contains(StructureKeys::BuriedTreasure, 3, 4));

        let again = ReferencedStarts::load(Some(file));
        assert!(again.contains(StructureKeys::BuriedTreasure, 3, -4));
        assert!(!again.add(StructureKeys::BuriedTreasure, 3, -4));
    }
}
