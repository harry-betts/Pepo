use pumpkin_data::packet::clientbound::play::CHUNKS_BIOMES;
use pumpkin_macros::java_packet;

use crate::{ClientPacket, WritingError, codec::var_int::VarInt, ser::NetworkWriteExt};
use pumpkin_util::version::JavaMinecraftVersion;

pub struct ChunkBiomeEntry<'a> {
    pub chunk_x: i32,
    pub chunk_z: i32,
    pub data: &'a [u8],
}

#[java_packet(CHUNKS_BIOMES)]
pub struct CChunksBiomes<'a> {
    pub chunks: &'a [ChunkBiomeEntry<'a>],
}

impl<'a> CChunksBiomes<'a> {
    #[must_use]
    pub const fn new(chunks: &'a [ChunkBiomeEntry<'a>]) -> Self {
        Self { chunks }
    }
}

impl ClientPacket for CChunksBiomes<'_> {
    fn write_packet_data(
        &self,
        mut write: impl std::io::Write,
        _version: &JavaMinecraftVersion,
    ) -> Result<(), crate::ser::WritingError> {
        write.write_var_int(&VarInt(self.chunks.len() as i32))?;
        for chunk in self.chunks {
            // ChunkPos's StreamCodec writes pack(x, z): x in the low 32 bits,
            // z in the high 32 bits.
            let packed_position = u64::from(chunk.chunk_x as u32)
                | (u64::from(chunk.chunk_z as u32) << 32);
            write.write_i64_be(packed_position as i64)?;
            if chunk.data.len() > 2 * 1024 * 1024 {
                return Err(WritingError::Message(format!(
                    "chunk biome data exceeds 2097152 bytes: {}",
                    chunk.data.len()
                )));
            }
            write.write_var_int(&VarInt(chunk.data.len() as i32))?;
            write.write_slice(chunk.data)?;
        }
        Ok(())
    }
}
