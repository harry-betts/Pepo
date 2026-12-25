pub mod light;
pub mod util;
pub mod v1_18;

pub use light::ChunkLightExt;

use pepo_data::packet::clientbound::play::LEVEL_CHUNK_WITH_LIGHT;
use pepo_protocol::ClientPacket;
use pepo_protocol::packet::MultiVersionJavaPacket;
use pepo_protocol::ser::WritingError;
use pepo_util::version::JavaMinecraftVersion;
use pepo_world::biome::cached_chunk_resolver::CachedChunkBiomeResolver;
use pepo_world::chunk::ChunkData;
use pepo_world::chunk::palette::SectionBiomePalette;
use pepo_world::level::Level;
use std::io::Write;

/// Sent by the server to provide the client with the full data for a chunk.
///
/// This includes heightmaps, the actual block and biome data (organized into sections),
/// block entities (like signs or chests), and the light level information for both
/// sky and block light.
pub struct CChunkData<'a> {
    pub chunk: &'a ChunkData,
    pub biomes: &'a [SectionBiomePalette],
}

impl MultiVersionJavaPacket for CChunkData<'_> {
    fn to_id(version: JavaMinecraftVersion) -> i32 {
        LEVEL_CHUNK_WITH_LIGHT.to_id(version)
    }
}

impl<'a> CChunkData<'a> {
    #[must_use]
    pub const fn new(chunk: &'a ChunkData, biomes: &'a [SectionBiomePalette]) -> Self {
        Self { chunk, biomes }
    }
}

/// `chunks_biomes` for one chunk: the biome sections after a runtime biome change (`/fillbiome`).
pub struct CChunksBiomesData<'a>(pub &'a ChunkData, pub &'a [SectionBiomePalette]);

impl MultiVersionJavaPacket for CChunksBiomesData<'_> {
    fn to_id(version: JavaMinecraftVersion) -> i32 {
        pepo_data::packet::clientbound::play::CHUNKS_BIOMES.to_id(version)
    }
}

impl ClientPacket for CChunksBiomesData<'_> {
    fn write_packet_data(
        &self,
        write: impl Write,
        version: &JavaMinecraftVersion,
    ) -> Result<(), WritingError> {
        v1_18::write_chunk_biomes(self.0, self.1, write, version)
    }
}

#[must_use]
pub fn section_biomes(chunk: &ChunkData, level: &Level) -> Box<[SectionBiomePalette]> {
    section_biomes_from(chunk, &level.loaded_chunks, level.biome_zoom_seed())
}

/// The block resolution biomes of a chunk: the stored ones, else the zoom of its noise cells.
#[must_use]
pub fn section_biomes_from(
    chunk: &ChunkData,
    loaded_chunks: &dashmap::DashMap<
        pepo_util::math::vector2::Vector2<i32>,
        pepo_world::level::SyncChunk,
        rustc_hash::FxBuildHasher,
    >,
    biome_zoom_seed: i64,
) -> Box<[SectionBiomePalette]> {
    if let Some(stored) = chunk
        .section
        .block_biomes
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_ref()
    {
        return stored.clone();
    }
    CachedChunkBiomeResolver::new(chunk, loaded_chunks, biome_zoom_seed).fill_sections()
}

impl ClientPacket for CChunkData<'_> {
    fn write_packet_data(
        &self,
        write: impl Write,
        version: &JavaMinecraftVersion,
    ) -> Result<(), WritingError> {
        v1_18::write_chunk_data(self.chunk, self.biomes, write, version)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pepo_world::chunk::ChunkData;

    fn test_biomes(chunk: &ChunkData) -> Box<[SectionBiomePalette]> {
        CachedChunkBiomeResolver::new(chunk, &dashmap::DashMap::default(), 0).fill_sections()
    }

    #[test]
    fn chunk_data_all_versions() {
        let chunk = ChunkData::empty(0, 0);
        let biomes = test_biomes(&chunk);
        let packet = CChunkData::new(&chunk, &biomes);

        let versions = [JavaMinecraftVersion::V_26_4];

        for version in versions {
            let mut buf = Vec::new();
            let id = CChunkData::to_id(version);
            assert_ne!(id, -1, "Packet ID for version {version:?} must be valid");
            assert!(
                packet.write_packet_data(&mut buf, &version).is_ok(),
                "Failed to serialize chunk data for version {version:?}"
            );
            assert!(
                !buf.is_empty(),
                "Serialized buffer must not be empty for version {version:?}"
            );
        }
    }

    #[test]
    fn populated_chunk_data_all_versions() {
        let chunk = ChunkData::empty(0, 0);
        chunk
            .section
            .set_block_absolute_y(0, 64, 0, pepo_data::Block::STONE.default_state.id);
        chunk
            .section
            .set_block_absolute_y(1, 64, 1, pepo_data::Block::DIRT.default_state.id);

        let mut nbt = pepo_nbt::compound::NbtCompound::new();
        nbt.put_string("id", "minecraft:chest".to_string());
        chunk.pending_block_entities.lock().unwrap().insert(
            pepo_util::math::position::BlockPos(pepo_util::math::vector3::Vector3::new(0, 64, 0)),
            nbt,
        );

        let biomes = test_biomes(&chunk);
        let packet = CChunkData::new(&chunk, &biomes);

        let versions = [JavaMinecraftVersion::V_26_4];

        for version in versions {
            let mut buf = Vec::new();
            let id = CChunkData::to_id(version);
            assert_ne!(id, -1, "Packet ID for version {version:?} must be valid");
            assert!(
                packet.write_packet_data(&mut buf, &version).is_ok(),
                "Failed to serialize populated chunk data for version {version:?}"
            );
            assert!(
                !buf.is_empty(),
                "Serialized buffer must not be empty for version {version:?}"
            );
        }
    }
}
