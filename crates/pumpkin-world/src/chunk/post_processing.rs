//! Vanilla `ChunkAccess.postProcessing`: positions that generation marked (`markPosForPostprocessing`).
//!
//! And that `LevelChunk.postProcessGeneration` revisits once the chunk starts ticking (bubble columns above structure magma, mushrooms that cannot survive, fences / torches / ladders / bars of structure pieces).
//!
//! An entry is `section_index << 16 | packed`, where `packed` is vanilla `ProtoChunk.packOffsetCoordinates`
//! (`x | y << 4 | z << 8`, each 0..15): 4 bytes per mark, nothing at all for the (usual) chunk without marks.
//! A level chunk keeps its pending marks in its custom data (saved with it, so a chunk saved before it ever ticked
//! still gets its pass), written as vanilla's `PostProcessing` list in the anvil format.

use pumpkin_nbt::tag::NbtTag;
use pumpkin_util::math::position::BlockPos;

use super::ChunkData;

pub const NAMESPACE: &str = "pumpkin";
pub const KEY: &str = "post_processing";
/// Vanilla chunk NBT key (`SerializableChunkData`): one list of shorts per section.
pub const VANILLA_KEY: &str = "PostProcessing";

#[must_use]
pub const fn pack(section_index: i32, x: i32, y: i32, z: i32) -> u32 {
    ((section_index as u32) << 16) | ((x & 15) | ((y & 15) << 4) | ((z & 15) << 8)) as u32
}

/// The world position of `entry` in chunk `(chunk_x, chunk_z)` whose lowest block is `min_y`.
#[must_use]
pub const fn unpack(entry: u32, chunk_x: i32, chunk_z: i32, min_y: i32) -> BlockPos {
    let section_index = (entry >> 16) as i32;
    let packed = (entry & 0xFFFF) as i32;
    BlockPos::new(
        (chunk_x << 4) + (packed & 15),
        min_y + (section_index << 4) + ((packed >> 4) & 15),
        (chunk_z << 4) + ((packed >> 8) & 15),
    )
}

/// Vanilla `PostProcessing` list (one short list per section, `section_count` long) from `entries`.
#[must_use]
pub fn to_vanilla_nbt(entries: &[i32], section_count: usize) -> NbtTag {
    let mut sections: Vec<Vec<NbtTag>> = vec![Vec::new(); section_count];
    for &entry in entries {
        let entry = entry as u32;
        if let Some(list) = sections.get_mut((entry >> 16) as usize) {
            list.push(NbtTag::Short((entry & 0xFFFF) as u16 as i16));
        }
    }
    NbtTag::List(sections.into_iter().map(NbtTag::List).collect())
}

/// Entries from a vanilla `PostProcessing` list (empty when there are none).
#[must_use]
pub fn from_vanilla_nbt(tag: &NbtTag) -> Vec<i32> {
    let NbtTag::List(sections) = tag else {
        return Vec::new();
    };
    let mut entries = Vec::new();
    for (section_index, section) in sections.iter().enumerate() {
        if let NbtTag::List(shorts) = section {
            for short in shorts {
                if let NbtTag::Short(packed) = short {
                    entries.push(((section_index as u32) << 16 | u32::from(*packed as u16)) as i32);
                }
            }
        }
    }
    entries
}

impl ChunkData {
    /// Stores the marks of a freshly generated chunk (no-op without marks).
    pub fn set_post_processing(&self, entries: &[u32]) {
        if entries.is_empty() {
            return;
        }
        self.set_custom_data(
            NAMESPACE,
            KEY,
            NbtTag::IntArray(entries.iter().map(|&e| e as i32).collect()),
        );
    }

    /// Removes and returns the pending marks as world positions, in vanilla's order (section by section, each in
    /// marking order).
    pub fn take_post_processing(&self) -> Vec<BlockPos> {
        let Some(NbtTag::IntArray(entries)) = self.get_custom_data(NAMESPACE, KEY) else {
            return Vec::new();
        };
        self.remove_custom_data(NAMESPACE, KEY);
        let mut entries: Vec<u32> = entries.into_iter().map(|e| e as u32).collect();
        entries.sort_by_key(|e| e >> 16);
        let min_y = self.section.min_y;
        entries
            .into_iter()
            .map(|e| unpack(e, self.x, self.z, min_y))
            .collect()
    }

    #[must_use]
    pub fn has_post_processing(&self) -> bool {
        self.has_custom_data(NAMESPACE, KEY)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_roundtrip() {
        let e = pack(5, 3 + 32, 64 + 7, -16 + 9);
        let p = unpack(e, 2, -1, -64);
        // section 5 starts at -64 + 80 = 16
        assert_eq!(p, BlockPos::new(35, 16 + 7, -16 + 9));
        let nbt = to_vanilla_nbt(&[e as i32], 24);
        assert_eq!(from_vanilla_nbt(&nbt), vec![e as i32]);
    }
}
