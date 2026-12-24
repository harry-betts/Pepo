//! Readers of stored data get whatever is on the disk: damaged copies of valid chunks and region files must come
//! back as an error or as a chunk, never as a panic.

use bytes::Bytes;
use pumpkin_config::chunk::AnvilChunkConfig;
use pumpkin_nbt::{Nbt, compound::NbtCompound, tag::NbtTag};
use pumpkin_util::math::vector2::Vector2;

use super::{anvil::AnvilRegion, linear::LinearV2File, pump::PumpFile};
use crate::chunk::{
    ChunkData, ChunkEntityData,
    format::anvil::{SingleChunkDataSerializer, WORLD_DATA_VERSION},
    io::RegionFile,
};

/// xorshift64: the same damage on every run.
struct Random(u64);

impl Random {
    const fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    const fn below(&mut self, limit: usize) -> usize {
        (self.next() % limit as u64) as usize
    }
}

/// `valid` cut short at many lengths, and with one to four bits or one whole byte changed, `flips` times.
fn damaged_copies(valid: &[u8], flips: usize, seed: u64) -> Vec<Vec<u8>> {
    // `CHUNK_DAMAGE_ROUNDS=20` runs twenty times as many damaged copies, with other damage
    let rounds = std::env::var("CHUNK_DAMAGE_ROUNDS")
        .ok()
        .and_then(|rounds| rounds.parse::<usize>().ok())
        .unwrap_or(1);
    let flips = flips * rounds;
    let mut random = Random((seed + rounds as u64 * 1000) | 1);
    let mut copies = Vec::new();
    let step = (valid.len() / 512).max(1);
    for len in (0..valid.len()).step_by(step) {
        copies.push(valid[..len].to_vec());
    }
    for len in 0..valid.len().min(64) {
        copies.push(valid[..len].to_vec());
    }
    for round in 0..flips {
        let mut copy = valid.to_vec();
        if round % 4 == 0 {
            let at = random.below(copy.len());
            copy[at] = random.next() as u8;
        } else {
            for _ in 0..=random.below(4) {
                let at = random.below(copy.len());
                copy[at] ^= 1 << random.below(8);
            }
        }
        // the first bytes hold the lengths and versions: damage there reaches the most code
        if round % 3 == 0 {
            let at = random.below(copy.len().min(96));
            copy[at] ^= 1 << random.below(8);
        }
        copies.push(copy);
    }
    copies
}

fn section(y: i32) -> NbtCompound {
    let mut air = NbtCompound::new();
    air.put_string("Name", "minecraft:air".to_string());
    let mut stone = NbtCompound::new();
    stone.put_string("Name", "minecraft:stone".to_string());
    let mut block_states = NbtCompound::new();
    block_states.put(
        "palette",
        NbtTag::List(vec![NbtTag::Compound(air), NbtTag::Compound(stone)]),
    );
    block_states.put("data", NbtTag::LongArray(vec![0x1111; 256]));
    let mut biomes = NbtCompound::new();
    biomes.put(
        "palette",
        NbtTag::List(vec![
            NbtTag::String("minecraft:plains".into()),
            NbtTag::String("minecraft:desert".into()),
        ]),
    );
    biomes.put("data", NbtTag::LongArray(vec![0x5555]));
    let mut section = NbtCompound::new();
    section.put_int("Y", y);
    section.put("block_states", NbtTag::Compound(block_states));
    section.put("biomes", NbtTag::Compound(biomes));
    section.put("BlockLight", NbtTag::ByteArray(vec![3; 2048].into()));
    section.put("SkyLight", NbtTag::ByteArray(vec![15; 2048].into()));
    section
}

fn tick(id: &str) -> NbtTag {
    let mut tick = NbtCompound::new();
    tick.put_string("i", id.to_string());
    tick.put_int("x", 1);
    tick.put_int("y", 2);
    tick.put_int("z", 3);
    tick.put_int("t", 5);
    tick.put_int("p", 0);
    NbtTag::Compound(tick)
}

/// A chunk with every part a stored chunk can have, saved with `data_version`.
fn chunk_nbt(data_version: i32, status: &str) -> Bytes {
    let mut root = NbtCompound::new();
    root.put_int("DataVersion", data_version);
    root.put_int("xPos", 0);
    root.put_int("zPos", 0);
    root.put_int("yPos", -4);
    root.put_string("Status", status.to_string());
    root.put_long("InhabitedTime", 77);
    root.put_byte("isLightOn", 1);
    root.put(
        "sections",
        NbtTag::List(vec![
            NbtTag::Compound(section(-4)),
            NbtTag::Compound(section(0)),
        ]),
    );
    let mut heightmaps = NbtCompound::new();
    for name in [
        "WORLD_SURFACE",
        "MOTION_BLOCKING",
        "MOTION_BLOCKING_NO_LEAVES",
    ] {
        heightmaps.put(name, NbtTag::LongArray(vec![0x0101; 37]));
    }
    root.put("Heightmaps", NbtTag::Compound(heightmaps));
    let mut item = NbtCompound::new();
    item.put_string("id", "minecraft:stone".to_string());
    item.put_int("count", 3);
    item.put_byte("Slot", 0);
    let mut chest = NbtCompound::new();
    chest.put_string("id", "minecraft:chest".to_string());
    chest.put_int("x", 1);
    chest.put_int("y", 2);
    chest.put_int("z", 3);
    chest.put("Items", NbtTag::List(vec![NbtTag::Compound(item)]));
    root.put(
        "block_entities",
        NbtTag::List(vec![NbtTag::Compound(chest)]),
    );
    root.put("block_ticks", NbtTag::List(vec![tick("minecraft:stone")]));
    root.put("fluid_ticks", NbtTag::List(vec![tick("minecraft:water")]));
    let mut pumpkin = NbtCompound::new();
    pumpkin.put_byte("terrain_stage", 8);
    let mut custom = NbtCompound::new();
    custom.put("pumpkin", NbtTag::Compound(pumpkin));
    root.put("PumpkinCustomData", NbtTag::Compound(custom));
    Nbt::new(String::new(), root).write()
}

fn entity_chunk_nbt(data_version: i32) -> Bytes {
    let mut entity = NbtCompound::new();
    entity.put_string("id", "minecraft:item".to_string());
    entity.put("Pos", NbtTag::List(vec![NbtTag::Double(1.0); 3]));
    entity.put_short("Age", 12);
    let mut item = NbtCompound::new();
    item.put_string("id", "minecraft:stone".to_string());
    item.put_int("count", 3);
    entity.put("Item", NbtTag::Compound(item));
    let mut root = NbtCompound::new();
    root.put_int("DataVersion", data_version);
    root.put("Position", NbtTag::IntArray(vec![0, 0]));
    root.put("Entities", NbtTag::List(vec![NbtTag::Compound(entity)]));
    Nbt::new(String::new(), root).write()
}

/// Reads a chunk and, when it is one, writes it again in both forms: what a damaged file loads as must be saveable.
fn read_chunk(bytes: &[u8]) {
    let bytes = Bytes::copy_from_slice(bytes);
    if let Ok(chunk) = ChunkData::from_bytes(&bytes, Vector2::new(0, 0)) {
        let _ = chunk.internal_to_pump_bytes();
        let _ = chunk.internal_to_bytes();
    }
}

fn read_entity_chunk(bytes: &[u8]) {
    let bytes = Bytes::copy_from_slice(bytes);
    if let Ok(chunk) = ChunkEntityData::from_bytes(&bytes, Vector2::new(0, 0)) {
        let _ = chunk.to_bytes();
    }
}

#[test]
fn damaged_chunk_nbt_is_an_error_or_a_chunk() {
    for (seed, version, status) in [
        (1, WORLD_DATA_VERSION, "minecraft:full"),
        (2, WORLD_DATA_VERSION, "minecraft:carvers"),
        (3, crate::datafix::MINIMUM_DATA_VERSION, "minecraft:full"),
    ] {
        let valid = chunk_nbt(version, status);
        assert!(
            ChunkData::from_bytes(&valid, Vector2::new(0, 0)).is_ok(),
            "the undamaged chunk loads"
        );
        for copy in damaged_copies(&valid, 3000, seed) {
            read_chunk(&copy);
        }
    }
}

#[test]
fn damaged_pump_chunk_is_an_error_or_a_chunk() {
    let chunk = ChunkData::from_bytes(
        &chunk_nbt(WORLD_DATA_VERSION, "minecraft:full"),
        Vector2::new(0, 0),
    )
    .unwrap();
    let valid = chunk.internal_to_pump_bytes();
    assert!(ChunkData::internal_from_pump_bytes(&valid, Vector2::new(0, 0)).is_ok());
    for copy in damaged_copies(&valid, 6000, 4) {
        read_chunk(&copy);
    }
}

#[test]
fn damaged_entity_chunk_is_an_error_or_a_chunk() {
    for (seed, version) in [
        (5, WORLD_DATA_VERSION),
        (6, crate::datafix::MINIMUM_DATA_VERSION),
    ] {
        let valid = entity_chunk_nbt(version);
        assert!(ChunkEntityData::from_bytes(&valid, Vector2::new(0, 0)).is_ok());
        for copy in damaged_copies(&valid, 3000, seed) {
            read_entity_chunk(&copy);
        }
    }
}

/// Writes three chunks to a region file of format `R`, then opens damaged copies of the file and reads every
/// chunk of them.
fn damaged_region<R: RegionFile>(config: &R::Config, pump_payload: bool, seed: u64) {
    let dir = tempfile::TempDir::new().unwrap();
    let region_pos = Vector2::new(0, 0);
    let path = dir.path().join(R::file_name(region_pos));
    let nbt = chunk_nbt(WORLD_DATA_VERSION, "minecraft:full");
    let payload = if pump_payload {
        ChunkData::from_bytes(&nbt, region_pos)
            .unwrap()
            .internal_to_pump_bytes()
    } else {
        nbt
    };
    let mut region = R::open(&path, region_pos).unwrap();
    for index in [0, 1, 1023] {
        region.stage_chunk(index, R::encode_chunk(payload.clone(), config).unwrap());
    }
    region.flush(true).unwrap();
    drop(region);
    let valid = std::fs::read(&path).unwrap();
    let chunk_at = |region: &R, index: usize| {
        let raw = region.read_chunk(index).ok().flatten()?;
        R::decode_chunk(raw).ok()
    };
    let region = R::open(&path, region_pos).unwrap();
    assert_eq!(
        chunk_at(&region, 0),
        Some(payload),
        "the undamaged region reads"
    );
    drop(region);

    for copy in damaged_copies(&valid, 400, seed) {
        std::fs::write(&path, &copy).unwrap();
        let Ok(mut region) = R::open(&path, region_pos) else {
            continue;
        };
        for index in 0..crate::chunk::format::anvil::CHUNK_COUNT {
            let _ = region.has_chunk(index);
            if let Some(chunk) = chunk_at(&region, index) {
                read_chunk(&chunk);
            }
        }
        // a region that opened takes new chunks and gives old ones up
        region.stage_chunk(
            5,
            R::encode_chunk(Bytes::from_static(b"\n\0\0\0"), config).unwrap(),
        );
        let _ = region.flush(false);
        let _ = region.delete_chunk(0);
        let _ = region.delete_chunk(1023);
    }
}

#[test]
fn damaged_anvil_region_is_an_error_or_its_chunks() {
    damaged_region::<AnvilRegion>(&AnvilChunkConfig::default(), false, 7);
}

#[test]
fn damaged_pump_region_is_an_error_or_its_chunks() {
    damaged_region::<PumpFile>(&(), true, 8);
}

#[test]
fn damaged_linear_region_is_an_error_or_its_chunks() {
    damaged_region::<LinearV2File>(&(), false, 9);
}
