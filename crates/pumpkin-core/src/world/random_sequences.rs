//! Vanilla `RandomSequences` / `RandomSequence`: named Xoroshiro streams keyed by world seed and sequence id (loot tables,
//! `/random`), owned by the server and saved in `data/minecraft/random_sequences.dat`.

use std::collections::HashMap;
use std::path::Path;

use pumpkin_nbt::compound::NbtCompound;
use pumpkin_nbt::tag::NbtTag;
use pumpkin_util::random::RandomGenerator;
use pumpkin_util::random::xoroshiro128::Xoroshiro;

/// Vanilla `RandomSequence`: one Xoroshiro stream.
pub struct RandomSequence {
    source: Xoroshiro,
}

impl RandomSequence {
    /// Vanilla `RandomSequence(long seed, Optional<Identifier> key)`: the unmixed 128-bit seed, xor the MD5 of the id
    /// when present, then mixed.
    #[must_use]
    pub fn new(seed: i64, key: Option<&str>) -> Self {
        let (mut lo, mut hi) = Xoroshiro::upgrade_seed_to_128bit_unmixed(seed as u64);
        if let Some(key) = key {
            let (klo, khi) = Xoroshiro::seed_from_hash_of(key);
            lo ^= klo;
            hi ^= khi;
        }
        Self {
            source: Xoroshiro::from_unmixed_seed128(lo, hi),
        }
    }

    pub const fn random(&mut self) -> &mut Xoroshiro {
        &mut self.source
    }
}

/// Vanilla `RandomSequences` (saved data `random_sequences`).
pub struct RandomSequences {
    salt: i32,
    include_world_seed: bool,
    include_sequence_id: bool,
    sequences: HashMap<String, RandomSequence>,
    dirty: bool,
}

impl Default for RandomSequences {
    fn default() -> Self {
        Self::new()
    }
}

/// Namespaced form of a sequence id (`Identifier.toString`).
fn sequence_key(sequence: &str) -> String {
    if sequence.contains(':') {
        sequence.to_string()
    } else {
        format!("minecraft:{sequence}")
    }
}

impl RandomSequences {
    #[must_use]
    pub fn new() -> Self {
        Self {
            salt: 0,
            include_world_seed: true,
            include_sequence_id: true,
            sequences: HashMap::new(),
            dirty: false,
        }
    }

    /// Vanilla `createSequence(id, seed, salt, includeWorldSeed, includeSequenceId)`.
    fn create_sequence(
        key: &str,
        world_seed: i64,
        salt: i32,
        include_world_seed: bool,
        include_sequence_id: bool,
    ) -> RandomSequence {
        let seed = (if include_world_seed { world_seed } else { 0 }) ^ i64::from(salt);
        RandomSequence::new(seed, include_sequence_id.then_some(key))
    }

    /// Vanilla `RandomSequences.get(id, worldSeed)`: the sequence, created on first use with the current defaults. Creating
    /// it does not mark the data dirty (vanilla's `DirtyMarkingRandomSource` does that on a draw: use [`Self::mark_dirty`]).
    pub fn get(&mut self, sequence: &str, world_seed: i64) -> &mut Xoroshiro {
        let key = sequence_key(sequence);
        let (salt, include_world_seed, include_sequence_id) =
            (self.salt, self.include_world_seed, self.include_sequence_id);
        self.sequences
            .entry(key)
            .or_insert_with_key(|key| {
                Self::create_sequence(
                    key,
                    world_seed,
                    salt,
                    include_world_seed,
                    include_sequence_id,
                )
            })
            .random()
    }

    /// Runs `f` with the sequence's stream as a `RandomGenerator` (the stream advances by what `f` draws).
    pub fn with_sequence<R>(
        &mut self,
        sequence: &str,
        world_seed: i64,
        f: impl FnOnce(&mut RandomGenerator) -> R,
    ) -> R {
        let source = self.get(sequence, world_seed);
        let before = source.state();
        let mut generator =
            RandomGenerator::Xoroshiro(std::mem::replace(source, Xoroshiro::from_state(0, 0)));
        let result = f(&mut generator);
        let mut drew = false;
        if let RandomGenerator::Xoroshiro(x) = generator {
            drew = x.state() != before;
            *source = x;
        }
        if drew {
            self.dirty = true;
        }
        result
    }

    /// Vanilla `SavedData.setDirty` (a draw from a sequence).
    pub const fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    /// Vanilla `reset(id, worldSeed)`.
    pub fn reset(&mut self, sequence: &str, world_seed: i64) {
        let (salt, ws, sid) = (self.salt, self.include_world_seed, self.include_sequence_id);
        self.reset_with_options(sequence, world_seed, salt, ws, sid);
    }

    /// Vanilla `reset(id, worldSeed, salt, includeWorldSeed, includeSequenceId)`.
    pub fn reset_with_options(
        &mut self,
        sequence: &str,
        world_seed: i64,
        salt: i32,
        include_world_seed: bool,
        include_sequence_id: bool,
    ) {
        let key = sequence_key(sequence);
        let created = Self::create_sequence(
            &key,
            world_seed,
            salt,
            include_world_seed,
            include_sequence_id,
        );
        self.sequences.insert(key, created);
    }

    /// Vanilla `clear()`: removes every sequence, returns how many there were.
    pub fn clear(&mut self) -> usize {
        let count = self.sequences.len();
        self.sequences.clear();
        count
    }

    /// Vanilla `setSeedDefaults(salt, includeWorldSeed, includeSequenceId)`.
    pub const fn set_seed_defaults(
        &mut self,
        salt: i32,
        include_world_seed: bool,
        include_sequence_id: bool,
    ) {
        self.salt = salt;
        self.include_world_seed = include_world_seed;
        self.include_sequence_id = include_sequence_id;
    }

    #[must_use]
    pub fn get_sequence_keys(&self) -> Vec<String> {
        self.sequences.keys().cloned().collect()
    }

    /// Vanilla `RandomSequences.CODEC` (`include_*` are optional fields that default to true and are omitted when true).
    #[must_use]
    pub fn to_nbt(&self) -> NbtCompound {
        let mut sequences = NbtCompound::new();
        let mut keys: Vec<&String> = self.sequences.keys().collect();
        keys.sort();
        for key in keys {
            let (lo, hi) = self.sequences[key].source.state();
            let mut entry = NbtCompound::new();
            entry.put("source", NbtTag::LongArray(vec![lo as i64, hi as i64]));
            sequences.put_compound(key, entry);
        }
        let mut data = NbtCompound::new();
        data.put_int("salt", self.salt);
        if !self.include_world_seed {
            data.put_bool("include_world_seed", false);
        }
        if !self.include_sequence_id {
            data.put_bool("include_sequence_id", false);
        }
        data.put_compound("sequences", sequences);
        data
    }

    /// Decodes the `data` compound of `random_sequences.dat`; `None` when `salt` or `sequences` is missing.
    #[must_use]
    pub fn from_nbt(data: &NbtCompound) -> Option<Self> {
        let salt = data.get_int("salt")?;
        let include_world_seed = data.get_bool("include_world_seed").unwrap_or(true);
        let include_sequence_id = data.get_bool("include_sequence_id").unwrap_or(true);
        let mut sequences = HashMap::new();
        for (key, tag) in &data.get_compound("sequences")?.child_tags {
            let NbtTag::Compound(entry) = tag else {
                continue;
            };
            let state: Vec<i64> = match entry.get("source") {
                Some(NbtTag::LongArray(values)) => values.clone(),
                Some(NbtTag::List(values)) => values
                    .iter()
                    .filter_map(|v| match v {
                        NbtTag::Long(l) => Some(*l),
                        _ => None,
                    })
                    .collect(),
                _ => continue,
            };
            // `Util.fixedSize(stream, 2)`: other lengths fail to decode the entry
            let [lo, hi] = state[..] else {
                continue;
            };
            sequences.insert(
                sequence_key(key),
                RandomSequence {
                    source: Xoroshiro::from_state(lo as u64, hi as u64),
                },
            );
        }
        Some(Self {
            salt,
            include_world_seed,
            include_sequence_id,
            sequences,
            dirty: false,
        })
    }

    /// Loads `data/minecraft/random_sequences.dat` of a world (a fresh instance if missing or unreadable).
    #[must_use]
    pub fn load(level_folder: &Path) -> Self {
        let path = pumpkin_world::world_info::data_files::minecraft_data_dir(level_folder)
            .join("random_sequences.dat");
        let Ok(file) = std::fs::File::open(&path) else {
            return Self::new();
        };
        match pumpkin_nbt::nbt_compress::read_gzip_compound_tag(file) {
            Ok(root) => root
                .get_compound("data")
                .and_then(Self::from_nbt)
                .unwrap_or_else(|| {
                    tracing::error!("Malformed {}", path.display());
                    Self::new()
                }),
            Err(e) => {
                tracing::error!("Failed to read {}: {e}", path.display());
                Self::new()
            }
        }
    }

    /// Writes `data/minecraft/random_sequences.dat` when something changed since the last save.
    pub fn save(&mut self, level_folder: &Path, data_version: i32) -> std::io::Result<()> {
        if !self.dirty {
            return Ok(());
        }
        let dir = pumpkin_world::world_info::data_files::minecraft_data_dir(level_folder);
        std::fs::create_dir_all(&dir)?;
        let mut root = NbtCompound::new();
        root.put_int("DataVersion", data_version);
        root.put_compound("data", self.to_nbt());
        let file = std::fs::File::create(dir.join("random_sequences.dat"))?;
        pumpkin_nbt::nbt_compress::write_gzip_compound_tag(root, std::io::BufWriter::new(file))
            .map_err(|e| std::io::Error::other(e.to_string()))?;
        self.dirty = false;
        Ok(())
    }
}
