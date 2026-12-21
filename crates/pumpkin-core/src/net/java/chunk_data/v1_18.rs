use super::util::write_compound_nbt;
use pumpkin_protocol::codec::bit_set::BitSet;
use pumpkin_protocol::codec::var_int::VarInt;
use pumpkin_protocol::ser::NetworkWriteExt;
use pumpkin_protocol::ser::WritingError;
use pumpkin_util::math::position::get_local_cord;
use pumpkin_util::version::JavaMinecraftVersion;
use pumpkin_world::chunk::ChunkData;
use pumpkin_world::chunk::format::LightContainer;
use pumpkin_world::chunk::palette::{NetworkPalette, NetworkSerialization, SectionBiomePalette};
use std::io::Write;

/// The biome containers of every section, as the `chunks_biomes` packet carries them per chunk (the biome part of
/// [`write_chunk_data`]).
pub fn write_chunk_biomes(
    chunk: &ChunkData,
    section_biomes: &[SectionBiomePalette],
    mut write: impl Write,
    version: &JavaMinecraftVersion,
) -> Result<(), WritingError> {
    let biome_sections = chunk
        .section
        .biome_sections
        .read()
        .map_err(|_| WritingError::Message("biome_sections read lock poisoned".into()))?;
    let old_tables = pumpkin_data::multiversion::tables(*version);
    let mut buf = Vec::new();
    for (section_index, biome_palette) in biome_sections.iter().enumerate() {
        let mut biome_network = match section_biomes.get(section_index) {
            Some(upscaled) if version >= &JavaMinecraftVersion::V_26_4 => {
                upscaled.convert_network()
            }
            _ => biome_palette.convert_network(),
        };
        if let Some(tables) = old_tables {
            remap_network(&mut biome_network, 64, tables.biome_bits, |id| {
                u8::try_from(tables.data_registry_id("worldgen/biome", i32::from(id))).unwrap_or(0)
            });
        }
        buf.write_u8(biome_network.bits_per_entry)?;
        match biome_network.palette {
            NetworkPalette::Single(registry_id) => buf.write_var_int(&registry_id.into())?,
            NetworkPalette::Indirect(palette) => {
                buf.write_var_int(&VarInt(palette.len() as i32))?;
                for registry_id in palette {
                    buf.write_var_int(&registry_id.into())?;
                }
            }
            NetworkPalette::Direct => {}
        }
        if version <= &JavaMinecraftVersion::V_1_21_4 {
            buf.write_list(&biome_network.packed_data, |b, &packed| {
                b.write_i64_be(packed)
            })?;
        } else {
            for packed in &biome_network.packed_data {
                buf.write_i64_be(*packed)?;
            }
        }
    }
    write.write_var_int(&VarInt(1))?;
    let packed_position = u64::from(chunk.x as u32) | (u64::from(chunk.z as u32) << 32);
    write.write_i64_be(packed_position as i64)?;
    write.write_var_int(&VarInt(buf.len() as i32))?;
    write.write_slice(&buf)?;
    Ok(())
}

/// Serializes chunk data for Minecraft 1.18+ through 26.2+.
#[expect(clippy::too_many_lines)]
pub fn write_chunk_data(
    chunk: &ChunkData,
    section_biomes: &[SectionBiomePalette],
    mut write: impl Write,
    version: &JavaMinecraftVersion,
) -> Result<(), WritingError> {
    write.write_i32_be(chunk.x)?;
    write.write_i32_be(chunk.z)?;

    let heightmaps = chunk
        .heightmap
        .lock()
        .map_err(|_| WritingError::Message("heightmap lock poisoned".into()))?;
    if version >= &JavaMinecraftVersion::V_1_21_5 {
        write.write_var_int(&VarInt(3))?; // Map size

        let mut write_heightmap = |index: i32, data: &[i64]| -> Result<(), WritingError> {
            write.write_var_int(&VarInt(index))?;
            write.write_var_int(&VarInt(data.len() as i32))?;
            for val in data {
                write.write_i64_be(*val)?;
            }
            Ok(())
        };

        write_heightmap(1, heightmaps.world_surface.as_deref().unwrap_or(&[0; 37]))?;
        write_heightmap(4, heightmaps.motion_blocking.as_deref().unwrap_or(&[0; 37]))?;
        write_heightmap(
            5,
            heightmaps
                .motion_blocking_no_leaves
                .as_deref()
                .unwrap_or(&[0; 37]),
        )?;
    } else {
        let mut comp = pumpkin_nbt::compound::NbtCompound::new();
        if let Some(ref ws) = heightmaps.world_surface {
            comp.put(
                "WORLD_SURFACE",
                pumpkin_nbt::tag::NbtTag::LongArray(ws.to_vec()),
            );
        }
        if let Some(ref mb) = heightmaps.motion_blocking {
            comp.put(
                "MOTION_BLOCKING",
                pumpkin_nbt::tag::NbtTag::LongArray(mb.to_vec()),
            );
        }
        if let Some(ref mbnl) = heightmaps.motion_blocking_no_leaves {
            comp.put(
                "MOTION_BLOCKING_NO_LEAVES",
                pumpkin_nbt::tag::NbtTag::LongArray(mbnl.to_vec()),
            );
        }
        write_compound_nbt(&mut write, &comp, *version)?;
    }
    drop(heightmaps);

    {
        let mut blocks_and_biomes_buf = Vec::new();
        let block_sections = chunk
            .section
            .block_sections
            .read()
            .map_err(|_| WritingError::Message("block_sections read lock poisoned".into()))?;
        let biome_sections = chunk
            .section
            .biome_sections
            .read()
            .map_err(|_| WritingError::Message("biome_sections read lock poisoned".into()))?;

        let mut zero_bytes_count = 0;
        let old_tables = pumpkin_data::multiversion::tables(*version);

        for (section_index, (block_palette, biome_palette)) in
            block_sections.iter().zip(biome_sections.iter()).enumerate()
        {
            let non_empty_block_count = block_palette.non_air_block_count() as i16;
            blocks_and_biomes_buf.write_i16_be(non_empty_block_count)?;
            if version >= &JavaMinecraftVersion::V_26_1 {
                // New in 26.1, fluid count
                let liquid_count = block_palette.liquid_block_count() as i16;
                blocks_and_biomes_buf.write_i16_be(liquid_count)?;
            }

            let mut block_network = block_palette.convert_network();
            if let Some(tables) = old_tables {
                remap_network(&mut block_network, 4096, tables.block_state_bits, |id| {
                    tables
                        .block_states
                        .get(usize::from(id))
                        .copied()
                        .unwrap_or(0)
                });
            }
            blocks_and_biomes_buf.write_u8(block_network.bits_per_entry)?;

            match block_network.palette {
                NetworkPalette::Single(registry_id) => {
                    blocks_and_biomes_buf.write_var_int(&registry_id.into())?;
                }
                NetworkPalette::Indirect(palette) => {
                    blocks_and_biomes_buf.write_var_int(&palette.len().try_into().map_err(
                        |_| {
                            WritingError::Message(format!(
                                "{} is not representable as a VarInt!",
                                palette.len()
                            ))
                        },
                    )?)?;
                    for registry_id in palette {
                        blocks_and_biomes_buf.write_var_int(&registry_id.into())?;
                    }
                }
                NetworkPalette::Direct => {}
            }

            if version <= &JavaMinecraftVersion::V_1_21_4 {
                blocks_and_biomes_buf.write_list(&block_network.packed_data, |buf, &packed| {
                    buf.write_i64_be(packed)
                })?;
            } else {
                for packed in &block_network.packed_data {
                    blocks_and_biomes_buf.write_i64_be(*packed)?;
                }
            }

            let mut biome_network = if version >= &JavaMinecraftVersion::V_26_4 {
                section_biomes
                    .get(section_index)
                    .ok_or_else(|| {
                        WritingError::Message(format!(
                            "no upscaled biomes for section {section_index}"
                        ))
                    })?
                    .convert_network()
            } else {
                biome_palette.convert_network()
            };
            if let Some(tables) = old_tables {
                remap_network(&mut biome_network, 64, tables.biome_bits, |id| {
                    u8::try_from(tables.data_registry_id("worldgen/biome", i32::from(id)))
                        .unwrap_or(0)
                });
            }
            blocks_and_biomes_buf.write_u8(biome_network.bits_per_entry)?;

            match biome_network.palette {
                NetworkPalette::Single(registry_id) => {
                    blocks_and_biomes_buf.write_var_int(&registry_id.into())?;
                }
                NetworkPalette::Indirect(palette) => {
                    blocks_and_biomes_buf.write_var_int(&palette.len().try_into().map_err(
                        |_| {
                            WritingError::Message(format!(
                                "{} is not representable as a VarInt!",
                                palette.len()
                            ))
                        },
                    )?)?;
                    for registry_id in palette {
                        blocks_and_biomes_buf.write_var_int(&registry_id.into())?;
                    }
                }
                NetworkPalette::Direct => {}
            }

            if version <= &JavaMinecraftVersion::V_1_21_4 {
                blocks_and_biomes_buf.write_list(&biome_network.packed_data, |buf, &packed| {
                    buf.write_i64_be(packed)
                })?;
            } else {
                for packed in &biome_network.packed_data {
                    blocks_and_biomes_buf.write_i64_be(*packed)?;
                }
            }

            if version == &JavaMinecraftVersion::V_1_21_5 {
                let block_storage_len = block_network.packed_data.len() as i32;
                let biome_storage_len = biome_network.packed_data.len() as i32;
                zero_bytes_count += VarInt(block_storage_len).written_size()
                    + VarInt(biome_storage_len).written_size();
            }
        }

        if version == &JavaMinecraftVersion::V_1_21_5 && zero_bytes_count > 0 {
            blocks_and_biomes_buf.resize(blocks_and_biomes_buf.len() + zero_bytes_count, 0);
        }

        write.write_var_int(&blocks_and_biomes_buf.len().try_into().map_err(|_| {
            WritingError::Message(format!(
                "{} is not representable as a VarInt!",
                blocks_and_biomes_buf.len()
            ))
        })?)?;
        write.write_slice(&blocks_and_biomes_buf)?;
    };

    let block_entities = chunk
        .pending_block_entities
        .lock()
        .map_err(|_| WritingError::Message("block_entities lock poisoned".into()))?;
    write.write_var_int(&VarInt(block_entities.len() as i32))?;
    for (pos, nbt) in block_entities.iter() {
        let local_xz = ((get_local_cord(pos.0.x) & 0xF) << 4) | (get_local_cord(pos.0.z) & 0xF);

        write.write_u8(local_xz as u8)?;
        write.write_i16_be(pos.0.y as i16)?;

        let id = nbt.get_string("id").map_or(0, |id_str| {
            let name = id_str.split(':').next_back().unwrap_or(id_str);
            pumpkin_data::block_properties::BLOCK_ENTITY_TYPES
                .iter()
                .position(|&n| n == name)
                .unwrap_or(0)
        });
        let id = pumpkin_protocol::java::multiversion::registry(
            *version,
            "block_entity_type",
            id as i32,
        );
        write.write_var_int(&VarInt(id))?;

        // Vanilla `BlockEntityInfo`: `getUpdateTag()`, or no tag at all when that is empty. Only the types with client
        // sync data get one; a container or machine is listed with no tag, its saved NBT (items) never leaves the server.
        if !nbt
            .get_string("id")
            .is_some_and(crate::world::World::has_java_update_tag)
        {
            write.write_compound_nbt_with_version(None, version)?;
            continue;
        }
        let mut client_nbt = nbt.clone();
        client_nbt.child_tags.remove("id");
        client_nbt.child_tags.remove("x");
        client_nbt.child_tags.remove("y");
        client_nbt.child_tags.remove("z");
        client_nbt.child_tags.remove("LootTable");
        client_nbt.child_tags.remove("LootTableSeed");
        client_nbt.child_tags.remove("PumpkinCustomData");
        client_nbt.child_tags.remove("BukkitValues");
        if client_nbt.child_tags.is_empty() {
            write.write_compound_nbt_with_version(None, version)?;
        } else {
            write_compound_nbt(&mut write, &client_nbt, *version)?;
        }
    }

    {
        // Light masks include sections from -1 (below world) to num_sections (above world)
        // This means we need to account for 2 extra sections in the bitset
        let light_engine = chunk
            .light_engine
            .lock()
            .map_err(|_| WritingError::Message("light_engine lock poisoned".into()))?;
        let num_sections = light_engine.sky_light.len();

        let mut sky_light_empty_mask = 0u64;
        let mut block_light_empty_mask = 0u64;
        let mut sky_light_mask = 0u64;
        let mut block_light_mask = 0u64;

        // Bit 0 represents the section below the world (always empty)
        sky_light_empty_mask |= 1 << 0;
        block_light_empty_mask |= 1 << 0;

        // Bits 1..=num_sections represent the actual world sections
        for section_index in 0..num_sections {
            let bit_index = section_index + 1; // Offset by 1 for the below-world section

            if light_engine.sky_light[section_index].to_array().is_some() {
                sky_light_mask |= 1 << bit_index;
            } else {
                sky_light_empty_mask |= 1 << bit_index;
            }

            if light_engine.block_light[section_index].to_array().is_some() {
                block_light_mask |= 1 << bit_index;
            } else {
                block_light_empty_mask |= 1 << bit_index;
            }
        }

        // Bit num_sections+1 represents the section above the world (always empty)
        sky_light_empty_mask |= 1 << (num_sections + 1);
        block_light_empty_mask |= 1 << (num_sections + 1);

        // Trust edges (1.18 - 1.19.4; removed in 1.20)
        if version < &JavaMinecraftVersion::V_1_20 {
            write.write_bool(true)?;
        }

        // Write Sky Light Mask
        BitSet(Box::new([sky_light_mask as i64])).encode_with_version(&mut write, version)?;
        // Write Block Light Mask
        BitSet(Box::new([block_light_mask as i64])).encode_with_version(&mut write, version)?;
        // Write Empty Sky Light Mask
        BitSet(Box::new([sky_light_empty_mask as i64])).encode_with_version(&mut write, version)?;
        // Write Empty Block Light Mask
        BitSet(Box::new([block_light_empty_mask as i64]))
            .encode_with_version(&mut write, version)?;

        let light_data_size: VarInt = VarInt(LightContainer::ARRAY_SIZE as i32);

        // Write Sky Light arrays
        write.write_var_int(&VarInt(sky_light_mask.count_ones() as i32))?;
        for section_index in 0..num_sections {
            if let Some(data) = light_engine.sky_light[section_index].to_array() {
                write.write_var_int(&light_data_size)?;
                write.write_slice(&data)?;
            }
        }

        // Write Block Light arrays
        write.write_var_int(&VarInt(block_light_mask.count_ones() as i32))?;
        for section_index in 0..num_sections {
            if let Some(data) = light_engine.block_light[section_index].to_array() {
                write.write_var_int(&light_data_size)?;
                write.write_slice(&data)?;
            }
        }
    }

    Ok(())
}

/// Maps every id of a network palette to an older version's ids. Single and indirect palettes keep
/// their packed data; a direct palette is re-packed to the older global bit width.
fn remap_network<V: Copy + Into<u64> + TryFrom<u64>>(
    network: &mut NetworkSerialization<V>,
    entries: usize,
    direct_bits: u8,
    map: impl Fn(V) -> V,
) {
    match &mut network.palette {
        NetworkPalette::Single(id) => *id = map(*id),
        NetworkPalette::Indirect(palette) => {
            for id in palette.iter_mut() {
                *id = map(*id);
            }
        }
        NetworkPalette::Direct => {
            let bits = u32::from(network.bits_per_entry);
            if bits == 0 || direct_bits == 0 {
                return;
            }
            let per_long = 64 / bits;
            let mask = (1u64 << bits) - 1;
            let new_bits = u32::from(direct_bits);
            let new_per_long = 64 / new_bits;
            let mut out = Vec::with_capacity(entries.div_ceil(new_per_long as usize));
            let mut acc = 0u64;
            let mut filled = 0;
            let mut remaining = entries;
            for &long in &network.packed_data {
                for i in 0..per_long {
                    if remaining == 0 {
                        break;
                    }
                    remaining -= 1;
                    let raw = ((long as u64) >> (i * bits)) & mask;
                    let mapped = V::try_from(raw).map_or(0, |v| map(v).into());
                    acc |= mapped << (filled * new_bits);
                    filled += 1;
                    if filled == new_per_long {
                        out.push(acc as i64);
                        acc = 0;
                        filled = 0;
                    }
                }
            }
            if filled > 0 {
                out.push(acc as i64);
            }
            network.bits_per_entry = direct_bits;
            network.packed_data = out.into_boxed_slice();
        }
    }
}
