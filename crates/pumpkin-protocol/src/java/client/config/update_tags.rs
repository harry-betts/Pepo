use std::io::Write;

use crate::{ClientPacket, WritingError, ser::NetworkWriteExt};

use crate::codec::var_int::VarInt;
use pumpkin_data::{
    packet::clientbound::config::UPDATE_TAGS,
    tag::{RegistryKey, get_registry_key_tags},
};
use pumpkin_macros::java_packet;
use pumpkin_util::version::JavaMinecraftVersion;

#[java_packet(UPDATE_TAGS)]
pub struct CUpdateTags<'a> {
    pub tags: &'a [pumpkin_data::tag::RegistryKey],
    /// A complete payload to send instead (an older version's own vanilla tags, captured from its official server).
    pub raw: Option<&'a [u8]>,
}

impl<'a> CUpdateTags<'a> {
    #[must_use]
    pub const fn new(tags: &'a [RegistryKey]) -> Self {
        Self { tags, raw: None }
    }

    #[must_use]
    pub const fn raw(payload: &'a [u8]) -> Self {
        Self {
            tags: &[],
            raw: Some(payload),
        }
    }
}

impl ClientPacket for CUpdateTags<'_> {
    fn write_packet_data(
        &self,
        mut write: impl Write,
        version: &JavaMinecraftVersion,
    ) -> Result<(), WritingError> {
        if let Some(raw) = self.raw {
            return write.write_all(raw).map_err(WritingError::IoError);
        }
        let old_tables = pumpkin_data::multiversion::tables(*version);
        let valid_keys: Vec<_> = self
            .tags
            .iter()
            .copied()
            .filter(|key| key.is_valid_for_version(*version))
            .filter(|key| {
                old_tables.is_none_or(|t| crate::java::multiversion::has_tag_registry(t, *key))
            })
            .collect();

        write.write_list(&valid_keys, |p, &registry_key| {
            p.write_string(&format!("minecraft:{}", registry_key.identifier_string()))?;

            let Some(values) = get_registry_key_tags(*version, registry_key) else {
                // no tags defined for that registry key in this version
                // write an empty list and continue
                p.write_var_int(&VarInt::from(0))?;
                return Ok(());
            };
            let extras = pumpkin_data::dynamic_tags::entries(registry_key as usize);
            // Pumpkin's own `c:` convention tags (used by block handlers) are not vanilla data: vanilla's
            // `ClientboundUpdateTagsPacket` carries only the `minecraft:` tags of the loaded data packs.
            let vanilla = values
                .entries()
                .filter(|(key, _)| key.starts_with("minecraft:"))
                .count();
            let total = vanilla + extras.len();
            p.write_var_int(&total.try_into().map_err(|_| {
                WritingError::Message(format!("{total} isn't representable as a VarInt"))
            })?)?;

            for (key, values) in values.entries() {
                if !key.starts_with("minecraft:") {
                    continue;
                }
                // This is technically a `ResourceLocation` but same thing
                p.write_string_bounded(key, u16::MAX as usize)?;
                if let Some(t) = old_tables {
                    let ids: Vec<u16> = values
                        .ids()
                        .iter()
                        .filter_map(|&id| crate::java::multiversion::tag_entry(t, registry_key, id))
                        .collect();
                    p.write_list(&ids, |p, &id| p.write_var_int(&VarInt::from(id)))?;
                } else {
                    let ids = crate::java::multiversion::current_tag_ids(
                        *version,
                        registry_key,
                        values.ids(),
                    );
                    p.write_list(&ids, |p, &id| p.write_var_int(&VarInt::from(id)))?;
                }
            }
            for (key, ids) in extras {
                p.write_string_bounded(key, u16::MAX as usize)?;
                if let Some(t) = old_tables {
                    let ids: Vec<u16> = ids
                        .iter()
                        .filter_map(|&id| crate::java::multiversion::tag_entry(t, registry_key, id))
                        .collect();
                    p.write_list(&ids, |p, &id| p.write_var_int(&VarInt::from(id)))?;
                } else {
                    let ids =
                        crate::java::multiversion::current_tag_ids(*version, registry_key, ids);
                    p.write_list(&ids, |p, &id| p.write_var_int(&VarInt::from(id)))?;
                }
            }

            Ok(())
        })
    }
}
