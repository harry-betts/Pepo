use std::io::{Cursor, Write};

use pumpkin_data::{
    meta_data_type::MetaDataType,
    packet::clientbound::play::SET_ENTITY_DATA,
    tracked_data::{TrackedData, TrackedId},
};
use pumpkin_macros::java_packet;
use pumpkin_util::version::JavaMinecraftVersion;

use crate::{
    ClientPacket, VarInt,
    codec::var_long::VarLong,
    ser::{NetworkWriteExt, WritingError},
};

pub trait MetadataSerializer {
    fn write_metadata(
        &self,
        writer: &mut impl std::io::Write,
        version: &JavaMinecraftVersion,
    ) -> Result<(), WritingError>;
}

impl<T: MetadataSerializer + ?Sized> MetadataSerializer for &T {
    fn write_metadata(
        &self,
        writer: &mut impl std::io::Write,
        version: &JavaMinecraftVersion,
    ) -> Result<(), WritingError> {
        (*self).write_metadata(writer, version)
    }
}

/// Updates the "Data Tracker" values for an entity.
///
/// Entity Metadata (or `DataWatchers`) controls persistent visual states that
/// don't require a full packet to update, such as whether an entity is on fire,
/// crouching, glowing, or the custom name displayed above its head.
#[java_packet(SET_ENTITY_DATA)]
pub struct CSetEntityMetadata {
    /// The Entity ID of the entity whose metadata is being updated.
    pub entity_id: VarInt,
    /// A serialized collection of metadata entries.
    /// Ends with a terminal byte (0xFF).
    pub metadata: Box<[u8]>,
}

impl CSetEntityMetadata {
    #[must_use]
    pub const fn new(entity_id: VarInt, metadata: Box<[u8]>) -> Self {
        Self {
            entity_id,
            metadata,
        }
    }
}

impl ClientPacket for CSetEntityMetadata {
    fn write_packet_data(
        &self,
        mut write: impl Write,
        version: &JavaMinecraftVersion,
    ) -> Result<(), WritingError> {
        if *version < JavaMinecraftVersion::V_1_8 {
            write.write_i32_be(self.entity_id.0)?;
        } else {
            write.write_var_int(&self.entity_id)?;
        }

        write.write_slice(&self.metadata)
    }
}

impl<'a> crate::ServerPacket<'a> for CSetEntityMetadata {
    fn read(
        bytebuf: &mut &'a [u8],
        version: &JavaMinecraftVersion,
    ) -> Result<Self, crate::ser::ReadingError> {
        use crate::ser::{NetworkReadExt, NetworkReadSliceExt};
        let entity_id = if *version <= JavaMinecraftVersion::V_1_7_6 {
            VarInt(bytebuf.get_i32_be()?)
        } else {
            bytebuf.get_var_int()?
        };
        let metadata = bytebuf.read_remaining_slice_borrowed(usize::MAX)?;
        Ok(Self {
            entity_id,
            metadata: metadata.into(),
        })
    }
}

pub struct Metadata<T> {
    pub index: TrackedId,
    pub r#type: MetaDataType,
    pub value: T,
}

impl<T> Metadata<T> {
    pub const fn new(tracked: TrackedData, value: T) -> Self {
        Self {
            index: tracked.id,
            r#type: tracked.r#type,
            value,
        }
    }

    pub const fn new_raw(index: TrackedId, r#type: MetaDataType, value: T) -> Self {
        Self {
            index,
            r#type,
            value,
        }
    }

    pub fn write<W: std::io::Write>(
        &self,
        writer: W,
        version: &JavaMinecraftVersion,
    ) -> Result<(), WritingError>
    where
        T: MetadataSerializer,
    {
        self.write_for_entity(
            writer,
            version,
            crate::java::multiversion::UNKNOWN_ENTITY_TYPE,
        )
    }

    /// Writes the entry for an entity of the given type (`EntityType::id`). For an older natively supported
    /// version the index becomes the one that version uses on that type, and an entry the version has no field
    /// for is left out. For the current version, or an unknown type, this is [`Self::write`].
    #[expect(
        clippy::too_many_lines,
        reason = "one flat sequence that follows vanilla's source"
    )]
    pub fn write_for_entity<W: std::io::Write>(
        &self,
        mut writer: W,
        version: &JavaMinecraftVersion,
        entity_type: u16,
    ) -> Result<(), WritingError>
    where
        T: MetadataSerializer,
    {
        let current_index = self.index.get(version);

        if current_index == 255 {
            return Ok(());
        }
        let Some(resolved_index) =
            crate::java::multiversion::entity_data_index(*version, entity_type, current_index)
        else {
            return Ok(());
        };

        let remapped_type_id = crate::java::multiversion::registry(
            *version,
            "entity_data_serializer",
            self.r#type.id(*version),
        );
        if remapped_type_id < 0 {
            // Metadata type does not exist in this protocol version.
            return Ok(());
        }

        writer.write_u8(resolved_index)?;
        writer.write_var_int(&VarInt(remapped_type_id))?;

        if self.r#type == MetaDataType::BLOCK_STATE
            || self.r#type == MetaDataType::OPTIONAL_BLOCK_STATE
        {
            if *version >= JavaMinecraftVersion::V_1_9 {
                self.value.write_metadata(&mut writer, version)?;
            } else {
                let mut serialized_value = Vec::new();
                self.value.write_metadata(&mut serialized_value, version)?;

                let mut cursor = Cursor::new(serialized_value);
                let decoded_state = VarInt::decode(&mut cursor).map_err(|e| {
                    WritingError::Message(format!("Failed to decode block state metadata: {e}"))
                })?;
                writer.write_i32(decoded_state.0)?;
            }
            return Ok(());
        }

        if self.r#type == MetaDataType::ITEM_STACK {
            self.value.write_metadata(&mut writer, version)?;
            return Ok(());
        }

        if self.r#type == MetaDataType::PARTICLE {
            let mut serialized_value = Vec::new();
            self.value.write_metadata(&mut serialized_value, version)?;

            let mut cursor = Cursor::new(serialized_value);
            let particle_id = VarInt::decode(&mut cursor).map_err(|e| {
                WritingError::Message(format!("Failed to decode particle metadata: {e}"))
            })?;
            writer.write_var_int(&particle_id)?;

            let remainder_start = cursor.position() as usize;
            let inner = cursor.into_inner();
            writer.write_slice(&inner[remainder_start..])?;
            return Ok(());
        }

        if self.r#type == MetaDataType::PARTICLES {
            // The value serializes each effect particle as: particle id (current numbering), a flag byte, the ARGB colour of an
            // `entity_effect` particle when the flag is 1, then the effect's own ARGB colour. An effect with a particle of its own
            // (freezing, infested, ...) has no colour option; a client whose version has no such particle gets the coloured
            // `entity_effect` particle of that version's server instead.
            let mut serialized_value = Vec::new();
            self.value.write_metadata(&mut serialized_value, version)?;

            let truncated = || WritingError::Message("Truncated effect particle list".into());
            let mut cursor = Cursor::new(serialized_value);
            let count = VarInt::decode(&mut cursor).map_err(|e| {
                WritingError::Message(format!("Failed to decode effect particle count: {e}"))
            })?;
            let mut entries: Vec<(i32, Option<[u8; 4]>)> = Vec::new();
            for _ in 0..count.0 {
                let particle_id = VarInt::decode(&mut cursor).map_err(|e| {
                    WritingError::Message(format!("Failed to decode effect particle id: {e}"))
                })?;
                let position = cursor.position() as usize;
                let inner = cursor.get_ref();
                let flag = *inner.get(position).ok_or_else(truncated)?;
                let (colour, fallback_start) = if flag == 1 {
                    let colour: [u8; 4] = inner
                        .get(position + 1..position + 5)
                        .and_then(|bytes| bytes.try_into().ok())
                        .ok_or_else(truncated)?;
                    (Some(colour), position + 5)
                } else {
                    (None, position + 1)
                };
                let fallback: [u8; 4] = inner
                    .get(fallback_start..fallback_start + 4)
                    .and_then(|bytes| bytes.try_into().ok())
                    .ok_or_else(truncated)?;
                cursor.set_position((fallback_start + 4) as u64);
                let mapped =
                    crate::java::multiversion::registry(*version, "particle_type", particle_id.0);
                match colour {
                    Some(colour) => entries.push((mapped, Some(colour))),
                    None if mapped >= 0 => entries.push((mapped, None)),
                    None => {
                        // Not a particle of that version: its servers show the effect colour (`entity_effect`).
                        let entity_effect = crate::java::multiversion::registry(
                            *version,
                            "particle_type",
                            pumpkin_data::particle::Particle::EntityEffect as i32,
                        );
                        entries.push((entity_effect, Some(fallback)));
                    }
                }
            }
            writer.write_var_int(&VarInt(entries.len() as i32))?;
            for (id, colour) in entries {
                writer.write_var_int(&VarInt(id))?;
                if let Some(colour) = colour {
                    writer.write_slice(&colour)?;
                }
            }
            return Ok(());
        }

        self.value.write_metadata(&mut writer, version)?;

        Ok(())
    }
}

impl MetadataSerializer for bool {
    fn write_metadata(
        &self,
        writer: &mut impl std::io::Write,
        _version: &JavaMinecraftVersion,
    ) -> Result<(), WritingError> {
        writer.write_bool(*self)
    }
}

impl MetadataSerializer for i8 {
    fn write_metadata(
        &self,
        writer: &mut impl std::io::Write,
        _version: &JavaMinecraftVersion,
    ) -> Result<(), WritingError> {
        writer.write_i8(*self)
    }
}

impl MetadataSerializer for u8 {
    fn write_metadata(
        &self,
        writer: &mut impl std::io::Write,
        _version: &JavaMinecraftVersion,
    ) -> Result<(), WritingError> {
        writer.write_u8(*self)
    }
}

impl MetadataSerializer for i16 {
    fn write_metadata(
        &self,
        writer: &mut impl std::io::Write,
        _version: &JavaMinecraftVersion,
    ) -> Result<(), WritingError> {
        writer.write_i16(*self)
    }
}

impl MetadataSerializer for u16 {
    fn write_metadata(
        &self,
        writer: &mut impl std::io::Write,
        _version: &JavaMinecraftVersion,
    ) -> Result<(), WritingError> {
        writer.write_u16(*self)
    }
}

impl MetadataSerializer for i32 {
    fn write_metadata(
        &self,
        writer: &mut impl std::io::Write,
        version: &JavaMinecraftVersion,
    ) -> Result<(), WritingError> {
        if *version >= JavaMinecraftVersion::V_1_9 {
            writer.write_var_int(&VarInt(*self))
        } else {
            writer.write_i32(*self)
        }
    }
}

impl MetadataSerializer for u32 {
    fn write_metadata(
        &self,
        writer: &mut impl std::io::Write,
        version: &JavaMinecraftVersion,
    ) -> Result<(), WritingError> {
        if *version >= JavaMinecraftVersion::V_1_9 {
            writer.write_var_int(&VarInt(*self as i32))
        } else {
            writer.write_u32(*self)
        }
    }
}

impl MetadataSerializer for i64 {
    fn write_metadata(
        &self,
        writer: &mut impl std::io::Write,
        version: &JavaMinecraftVersion,
    ) -> Result<(), WritingError> {
        if *version >= JavaMinecraftVersion::V_1_9 {
            writer.write_var_long(&VarLong(*self))
        } else {
            writer.write_i64_be(*self)
        }
    }
}

impl MetadataSerializer for u64 {
    fn write_metadata(
        &self,
        writer: &mut impl std::io::Write,
        version: &JavaMinecraftVersion,
    ) -> Result<(), WritingError> {
        if *version >= JavaMinecraftVersion::V_1_9 {
            writer.write_var_long(&VarLong(*self as i64))
        } else {
            writer.write_u64_be(*self)
        }
    }
}

impl MetadataSerializer for VarLong {
    fn write_metadata(
        &self,
        writer: &mut impl std::io::Write,
        version: &JavaMinecraftVersion,
    ) -> Result<(), WritingError> {
        if *version >= JavaMinecraftVersion::V_1_9 {
            writer.write_var_long(self)
        } else {
            writer.write_i64_be(self.0)
        }
    }
}

impl MetadataSerializer for f32 {
    fn write_metadata(
        &self,
        writer: &mut impl std::io::Write,
        _version: &JavaMinecraftVersion,
    ) -> Result<(), WritingError> {
        writer.write_f32(*self)
    }
}

impl MetadataSerializer for VarInt {
    fn write_metadata(
        &self,
        writer: &mut impl std::io::Write,
        _version: &JavaMinecraftVersion,
    ) -> Result<(), WritingError> {
        writer.write_var_int(self)
    }
}

impl MetadataSerializer for String {
    fn write_metadata(
        &self,
        writer: &mut impl std::io::Write,
        _version: &JavaMinecraftVersion,
    ) -> Result<(), WritingError> {
        writer.write_string(self)
    }
}

impl MetadataSerializer for pumpkin_util::text::TextComponent {
    fn write_metadata(
        &self,
        writer: &mut impl std::io::Write,
        version: &JavaMinecraftVersion,
    ) -> Result<(), WritingError> {
        if *version < JavaMinecraftVersion::V_1_20_3 {
            let json = self.to_json_for_version(version);
            writer.write_string(&json)
        } else {
            writer.write_slice(&self.encode_for_version(version))
        }
    }
}

impl MetadataSerializer for Option<pumpkin_util::text::TextComponent> {
    fn write_metadata(
        &self,
        writer: &mut impl std::io::Write,
        version: &JavaMinecraftVersion,
    ) -> Result<(), WritingError> {
        if let Some(text) = self {
            writer.write_bool(true)?;
            text.write_metadata(writer, version)?;
        } else {
            writer.write_bool(false)?;
        }
        Ok(())
    }
}

impl MetadataSerializer for crate::codec::item_stack_seralizer::ItemStackSerializer<'_> {
    fn write_metadata(
        &self,
        writer: &mut impl std::io::Write,
        version: &JavaMinecraftVersion,
    ) -> Result<(), WritingError> {
        self.write_with_version(writer, version)
    }
}

impl MetadataSerializer for Option<String> {
    fn write_metadata(
        &self,
        writer: &mut impl std::io::Write,
        _version: &JavaMinecraftVersion,
    ) -> Result<(), WritingError> {
        if let Some(s) = self {
            writer.write_bool(true)?;
            writer.write_string(s)?;
        } else {
            writer.write_bool(false)?;
        }
        Ok(())
    }
}

impl MetadataSerializer for pumpkin_util::math::vector3::Vector3<f32> {
    fn write_metadata(
        &self,
        writer: &mut impl std::io::Write,
        _version: &JavaMinecraftVersion,
    ) -> Result<(), WritingError> {
        writer.write_f32(self.x)?;
        writer.write_f32(self.y)?;
        writer.write_f32(self.z)
    }
}

impl MetadataSerializer for [f32; 4] {
    fn write_metadata(
        &self,
        writer: &mut impl std::io::Write,
        _version: &JavaMinecraftVersion,
    ) -> Result<(), WritingError> {
        writer.write_f32(self[0])?;
        writer.write_f32(self[1])?;
        writer.write_f32(self[2])?;
        writer.write_f32(self[3])
    }
}

impl MetadataSerializer for pumpkin_util::math::position::BlockPos {
    fn write_metadata(
        &self,
        writer: &mut impl std::io::Write,
        version: &JavaMinecraftVersion,
    ) -> Result<(), WritingError> {
        if *version >= JavaMinecraftVersion::V_1_9 {
            writer.write_block_pos(self, version)
        } else {
            writer.write_i32(self.0.x)?;
            writer.write_i32(self.0.y)?;
            writer.write_i32(self.0.z)
        }
    }
}

impl MetadataSerializer for Option<pumpkin_util::math::position::BlockPos> {
    fn write_metadata(
        &self,
        writer: &mut impl std::io::Write,
        version: &JavaMinecraftVersion,
    ) -> Result<(), WritingError> {
        if let Some(pos) = self {
            writer.write_bool(true)?;
            pos.write_metadata(writer, version)?;
        } else {
            writer.write_bool(false)?;
        }
        Ok(())
    }
}

impl MetadataSerializer for crate::codec::optional_int::OptionalInt {
    fn write_metadata(
        &self,
        writer: &mut impl std::io::Write,
        version: &JavaMinecraftVersion,
    ) -> Result<(), WritingError> {
        let val = self.0.map_or(0, |id| id + 1);
        if *version >= JavaMinecraftVersion::V_1_9 {
            writer.write_var_int(&VarInt(val))
        } else {
            writer.write_i32(val)
        }
    }
}

impl MetadataSerializer for uuid::Uuid {
    fn write_metadata(
        &self,
        writer: &mut impl std::io::Write,
        _version: &JavaMinecraftVersion,
    ) -> Result<(), WritingError> {
        writer.write_uuid(self)
    }
}

impl MetadataSerializer for Option<uuid::Uuid> {
    fn write_metadata(
        &self,
        writer: &mut impl std::io::Write,
        _version: &JavaMinecraftVersion,
    ) -> Result<(), WritingError> {
        if let Some(uuid) = self {
            writer.write_bool(true)?;
            writer.write_uuid(uuid)?;
        } else {
            writer.write_bool(false)?;
        }
        Ok(())
    }
}

impl MetadataSerializer for pumpkin_data::data_component_impl::ProfileImpl {
    fn write_metadata(
        &self,
        writer: &mut impl std::io::Write,
        _version: &JavaMinecraftVersion,
    ) -> Result<(), WritingError> {
        use crate::codec::data_component::DataComponentCodec;
        self.serialize(writer)
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Cursor, Read};

    use pumpkin_data::{meta_data_type::MetaDataType, particle::Particle};
    use pumpkin_util::version::JavaMinecraftVersion;

    use crate::{VarInt, ser::NetworkWriteExt};

    use super::{Metadata, MetadataSerializer};

    #[derive(Clone, Copy)]
    struct ParticleMetadata {
        particle_id: VarInt,
        data: [u8; 4],
    }

    impl MetadataSerializer for ParticleMetadata {
        fn write_metadata(
            &self,
            writer: &mut impl std::io::Write,
            _version: &JavaMinecraftVersion,
        ) -> Result<(), crate::WritingError> {
            writer.write_var_int(&self.particle_id)?;
            writer.write_slice(&self.data)
        }
    }

    fn encoded_particle(version: JavaMinecraftVersion) -> (VarInt, Vec<u8>) {
        let particle_data = [0x12, 0x34, 0x56, 0x78];
        let particle = ParticleMetadata {
            particle_id: VarInt(Particle::ExplosionEmitter as i32),
            data: particle_data,
        };
        let mut bytes = Vec::new();
        Metadata::new(
            pumpkin_data::tracked_data::area_effect_cloud::DATA_PARTICLE,
            particle,
        )
        .write(&mut bytes, &version)
        .unwrap();

        assert_eq!(
            bytes[0],
            pumpkin_data::tracked_data::area_effect_cloud::DATA_PARTICLE.get(&version)
        );
        assert_eq!(bytes[1], MetaDataType::PARTICLE.id(version) as u8);

        let mut cursor = Cursor::new(&bytes[2..]);
        let particle_id = VarInt::decode(&mut cursor).unwrap();
        let mut remainder = Vec::new();
        cursor.read_to_end(&mut remainder).unwrap();
        (particle_id, remainder)
    }

    #[test]
    fn particle_metadata_id_stays_latest_for_26_4() {
        let (particle_id, data) = encoded_particle(JavaMinecraftVersion::V_26_4);

        assert_eq!(particle_id, VarInt(29));
        assert_eq!(data, [0x12, 0x34, 0x56, 0x78]);
    }

    #[test]
    fn entity_data_index_follows_the_clients_version() {
        use crate::java::multiversion::{UNKNOWN_ENTITY_TYPE, entity_data_index};
        use pumpkin_data::entity::EntityType;

        // The slime size moved from 16 (26.1) to 18 (26.2 and later).
        let slime = EntityType::SLIME.id;
        assert_eq!(
            entity_data_index(JavaMinecraftVersion::V_26_3, slime, 18),
            Some(18)
        );
        assert_eq!(
            entity_data_index(JavaMinecraftVersion::V_26_1, slime, 18),
            Some(16)
        );
        // The client has no baby slime fields.
        assert_eq!(
            entity_data_index(JavaMinecraftVersion::V_26_1, slime, 16),
            None
        );
        // 1.21.11 has no `age_locked`, so everything after it moves down by one.
        let pig = EntityType::PIG.id;
        assert_eq!(
            entity_data_index(JavaMinecraftVersion::V_1_21_11, pig, 16),
            Some(16)
        );
        assert_eq!(
            entity_data_index(JavaMinecraftVersion::V_1_21_11, pig, 17),
            None
        );
        assert_eq!(
            entity_data_index(JavaMinecraftVersion::V_1_21_11, pig, 18),
            Some(17)
        );
        // Shared entity flags and unknown types are untouched.
        assert_eq!(
            entity_data_index(JavaMinecraftVersion::V_1_21_11, pig, 0),
            Some(0)
        );
        assert_eq!(
            entity_data_index(JavaMinecraftVersion::V_1_21_11, UNKNOWN_ENTITY_TYPE, 18),
            Some(18)
        );
    }

    #[test]
    fn missing_entity_types_show_a_stand_in() {
        use crate::java::multiversion::entity_type_for_spawn;
        use pumpkin_data::entity::EntityType;

        let sulfur_cube = i32::from(EntityType::SULFUR_CUBE.id);
        assert_eq!(
            entity_type_for_spawn(JavaMinecraftVersion::V_26_4, sulfur_cube),
            sulfur_cube
        );
        assert_eq!(
            entity_type_for_spawn(JavaMinecraftVersion::V_26_3, sulfur_cube),
            crate::java::multiversion::registry(
                JavaMinecraftVersion::V_26_3,
                "entity_type",
                sulfur_cube
            )
        );
        assert_eq!(
            entity_type_for_spawn(JavaMinecraftVersion::V_26_1, sulfur_cube),
            crate::java::multiversion::registry(
                JavaMinecraftVersion::V_26_1,
                "entity_type",
                i32::from(EntityType::SLIME.id)
            )
        );
        assert!(
            entity_type_for_spawn(
                JavaMinecraftVersion::V_26_1,
                i32::from(EntityType::CUSHION.id)
            ) < 0
        );
    }

    #[test]
    fn int_metadata_encodes_varint_for_1_9_plus_and_i32_for_legacy() {
        let mut buf_modern = Vec::new();
        (-1i32)
            .write_metadata(&mut buf_modern, &JavaMinecraftVersion::V_1_21)
            .unwrap();
        // -1 as VarInt is 5 bytes: 0xFF, 0xFF, 0xFF, 0xFF, 0x0F
        assert_eq!(buf_modern, vec![0xFF, 0xFF, 0xFF, 0xFF, 0x0F]);

        let mut buf_legacy = Vec::new();
        (-1i32)
            .write_metadata(&mut buf_legacy, &JavaMinecraftVersion::V_1_8)
            .unwrap();
        // -1 as i32 BE is 4 bytes: 0xFF, 0xFF, 0xFF, 0xFF
        assert_eq!(buf_legacy, vec![0xFF, 0xFF, 0xFF, 0xFF]);
    }

    #[test]
    fn block_pos_metadata_encodes_packed_for_1_9_plus_and_three_ints_for_legacy() {
        let pos = pumpkin_util::math::position::BlockPos(
            pumpkin_util::math::vector3::Vector3::new(10, 20, 30),
        );

        let mut buf_modern = Vec::new();
        pos.write_metadata(&mut buf_modern, &JavaMinecraftVersion::V_1_21)
            .unwrap();
        assert_eq!(buf_modern.len(), 8); // packed i64

        let mut buf_legacy = Vec::new();
        pos.write_metadata(&mut buf_legacy, &JavaMinecraftVersion::V_1_8)
            .unwrap();
        assert_eq!(buf_legacy.len(), 12); // 3 * i32 (12 bytes)
    }
}
