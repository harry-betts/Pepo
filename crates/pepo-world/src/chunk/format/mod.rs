use std::{
    path::PathBuf,
    str::FromStr,
    sync::{
        RwLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

use bytes::{Buf, BufMut, Bytes};
use pepo_data::{Block, BlockId, BlockStateId, chunk::ChunkStatus, fluid::Fluid};
use pepo_nbt::compound::NbtCompound;
use pepo_nbt::tag::NbtTag;
use pepo_util::resource_location::{FromResourceLocation, ResourceLocation, ToResourceLocation};
use rustc_hash::FxHashMap;

use crate::{
    chunk::{
        ChunkEntityData, ChunkReadingError, ChunkSerializingError,
        format::anvil::{SingleChunkDataSerializer, WORLD_DATA_VERSION},
        io::{Dirtiable, file_manager::PathFromLevelFolder},
    },
    generation::section_coords,
    level::LevelFolder,
    tick::{ScheduledTick, TickPriority, scheduler::ChunkTickScheduler},
};
use pepo_util::math::position::BlockPos;
use pepo_util::math::vector2::Vector2;

use super::{
    ChunkData, ChunkHeightmaps, ChunkLight, ChunkParsingError, ChunkSections,
    palette::{BiomePalette, BlockPalette, SectionBiomePalette},
};
pub mod anvil;
pub mod linear;
pub mod pump;
/// Vanilla `RetroGen` (`below_zero_retrogen` before 26.4): a chunk with all its blocks that waits for some generation
/// stages to run again. Its status says `empty` (a world from before 1.18) or `noise_biomes` (any chunk vanilla
/// converted from 26.3 or older and has not loaded since, e.g. after `--forceUpgrade`), its real status is
/// `target_status`. Those stages are not rerun here, and generating from the lower status would replace the chunk, so it
/// is read with the target status. A chunk that had not placed its features yet keeps the lower status.
fn retrogen_target(root: &NbtCompound) -> Option<&str> {
    let target = root
        .get_compound("retrogen")
        .or_else(|| root.get_compound("below_zero_retrogen"))?
        .get_string("target_status")?;
    matches!(
        target,
        "minecraft:features"
            | "minecraft:initialize_light"
            | "minecraft:light"
            | "minecraft:spawn"
            | "minecraft:full"
    )
    .then_some(target)
}

#[cfg(test)]
mod robustness_tests;

impl SingleChunkDataSerializer for ChunkData {
    #[inline]
    fn from_bytes(bytes: &Bytes, pos: Vector2<i32>) -> Result<Self, ChunkReadingError> {
        Self::internal_from_bytes(bytes, pos).map_err(ChunkReadingError::ParsingError)
    }

    #[inline]
    fn to_bytes(&self) -> Result<Bytes, ChunkSerializingError> {
        Ok(self.internal_to_bytes())
    }

    #[inline]
    fn to_pump_bytes(&self) -> Result<Bytes, ChunkSerializingError> {
        Ok(self.internal_to_pump_bytes())
    }

    #[inline]
    fn to_bytes_with(
        &self,
        ctx: Option<&dyn crate::chunk::save_context::ChunkSaveContext>,
    ) -> Result<Bytes, ChunkSerializingError> {
        Ok(self.internal_to_bytes_with(ctx))
    }

    #[inline]
    fn position(&self) -> (i32, i32) {
        (self.x, self.z)
    }
}

impl PathFromLevelFolder for ChunkData {
    #[inline]
    fn file_path(folder: &LevelFolder, file_name: &str) -> PathBuf {
        folder.region_folder.join(file_name)
    }
}

impl Dirtiable for ChunkData {
    #[inline]
    fn mark_dirty(&self, flag: bool) {
        self.dirty.store(flag, Ordering::Relaxed);
    }

    #[inline]
    fn is_dirty(&self) -> bool {
        self.dirty.load(Ordering::Relaxed)
    }
}

/// The section stores `Y` as a byte, short, int or long depending on who wrote
/// the file. The datafixer writes ints. Reading only bytes would map every int
/// section to `Y = 0`, and they would overwrite each other.
fn section_y(section: &NbtCompound) -> i32 {
    use pepo_nbt::tag::NbtTag;

    match section.get("Y") {
        Some(NbtTag::Byte(value)) => i32::from(*value),
        Some(NbtTag::Short(value)) => i32::from(*value),
        Some(NbtTag::Int(value)) => *value,
        Some(NbtTag::Long(value)) => i32::try_from(*value).unwrap_or(0),
        _ => 0,
    }
}

/// What vanilla does when `yPos` is missing, for example after it upgrades a
/// world in place: the lowest section that stores biomes, and never above 0.
/// That gives `-4` in the Overworld and `0` in the Nether and End, which are
/// the section minimums of those dimensions.
fn lowest_biome_section_y(root_tag: &NbtCompound) -> Option<i32> {
    let sections = root_tag.get_list("sections")?;
    sections
        .iter()
        .filter_map(|tag| match tag {
            pepo_nbt::tag::NbtTag::Compound(compound) if compound.has("biomes") => {
                Some(section_y(compound))
            }
            _ => None,
        })
        .min()
        .map(|y| y.min(0))
}

fn extract_u16_array(tag: &pepo_nbt::tag::NbtTag) -> Option<Box<[BlockStateId]>> {
    match tag {
        pepo_nbt::tag::NbtTag::IntArray(arr) => Some(
            arr.iter()
                .map(|&x| BlockStateId::new_or_air(x as u16))
                .collect(),
        ),
        pepo_nbt::tag::NbtTag::ByteArray(arr) => Some(
            arr.iter()
                .map(|&x| BlockStateId::new_or_air(x as u16))
                .collect(),
        ),
        pepo_nbt::tag::NbtTag::LongArray(arr) => Some(
            arr.iter()
                .map(|&x| BlockStateId::new_or_air(x as u16))
                .collect(),
        ),
        pepo_nbt::tag::NbtTag::List(list) => {
            let ids: Box<[BlockStateId]> = list
                .iter()
                .map(|t| match t {
                    pepo_nbt::tag::NbtTag::Int(x) => BlockStateId::new_or_air(*x as u16),
                    pepo_nbt::tag::NbtTag::Short(x) => BlockStateId::new_or_air(*x as u16),
                    pepo_nbt::tag::NbtTag::Byte(x) => BlockStateId::new_or_air(*x as u16),
                    pepo_nbt::tag::NbtTag::Long(x) => BlockStateId::new_or_air(*x as u16),
                    pepo_nbt::tag::NbtTag::String(s) => {
                        let entry =
                            crate::generation::structure::template::PaletteEntry::new(s.to_string());
                        if let Some(state) =
                            crate::generation::structure::template::BlockStateResolver::resolve_simple(
                                &entry,
                            )
                        {
                            return state.id;
                        }
                        BlockStateId::AIR
                    }
                    pepo_nbt::tag::NbtTag::Compound(compound) => {
                        if let Ok(entry) =
                            crate::generation::structure::template::PaletteEntry::from_nbt_compound(
                                compound,
                            )
                            && let Some(state) =
                                crate::generation::structure::template::BlockStateResolver::resolve_simple(
                                    &entry,
                                )
                        {
                            return state.id;
                        }
                        BlockStateId::AIR
                    }
                    _ => BlockStateId::AIR,
                })
                .collect();
            Some(ids)
        }
        _ => None,
    }
}

fn extract_u8_array(tag: &pepo_nbt::tag::NbtTag) -> Option<Box<[u8]>> {
    match tag {
        pepo_nbt::tag::NbtTag::ByteArray(arr) => Some(arr.iter().map(|&x| x as u8).collect()),
        pepo_nbt::tag::NbtTag::IntArray(arr) => Some(arr.iter().map(|&x| x as u8).collect()),
        pepo_nbt::tag::NbtTag::List(list) => {
            let bytes: Box<[u8]> = list
                .iter()
                .map(|t| match t {
                    pepo_nbt::tag::NbtTag::Byte(x) => *x as u8,
                    pepo_nbt::tag::NbtTag::Int(x) => *x as u8,
                    pepo_nbt::tag::NbtTag::Short(x) => *x as u8,
                    pepo_nbt::tag::NbtTag::String(s) => {
                        let name = s.strip_prefix("minecraft:").unwrap_or(s);
                        pepo_data::biome::Biome::from_name(name).map_or(0, |b| b.id)
                    }
                    _ => 0,
                })
                .collect();
            Some(bytes)
        }
        _ => None,
    }
}

fn parse_scheduled_tick<T>(nbt: &pepo_nbt::compound::NbtCompound) -> Option<ScheduledTick<T>>
where
    T: FromResourceLocation,
{
    let x = nbt.get_int("x")?;
    let y = nbt.get_int("y")?;
    let z = nbt.get_int("z")?;
    // Vanilla stores `triggerTick - gameTime`, which can be <= 0 for an overdue tick (fires next tick) or
    // exceed the scheduler horizon; clamp instead of wrapping (`as u8` turned -1 into 255).
    let delay = nbt.get_int("t")?.max(0) as u32;
    let priority = TickPriority::try_from(nbt.get_int("p")?).ok()?;
    let res_loc_str = nbt.get_string("i")?;
    let res_loc = ResourceLocation::from_str(res_loc_str).ok()?;
    let value = T::from_resource_location(&res_loc)?;
    Some(ScheduledTick {
        delay,
        priority,
        position: BlockPos::new(x, y, z),
        value,
    })
}

/// Sets `references = 1` on the starts a chunk read from disk saved as used (vanilla `StructureStart.references >= 1`),
/// so that re-saving the chunk keeps them (the side file of the level only knows the starts maps used since).
fn merge_referenced_starts(mut structures: NbtCompound, referenced: Vec<String>) -> NbtCompound {
    if referenced.is_empty() {
        return structures;
    }
    if let Some(NbtTag::Compound(starts)) = structures.child_tags.get_mut("starts") {
        for name in referenced {
            if let Some(NbtTag::Compound(start)) = starts.child_tags.get_mut(name.as_str()) {
                start.put_int("references", 1);
            }
        }
    }
    structures
}

impl ChunkData {
    /// The names (`minecraft:village_plains`) of the starts whose saved `references` were >= 1 when the chunk was read.
    fn referenced_start_names(&self) -> Vec<String> {
        match self.get_custom_data(
            crate::chunk::save_context::REFERENCED_NAMESPACE,
            crate::chunk::save_context::REFERENCED_KEY,
        ) {
            Some(NbtTag::List(list)) => list
                .iter()
                .filter_map(|tag| match tag {
                    NbtTag::String(name) => Some(name.to_string()),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        }
    }

    #[allow(clippy::too_many_lines)]
    pub fn internal_from_bytes(
        chunk_data: &[u8],
        position: Vector2<i32>,
    ) -> Result<Self, ChunkParsingError> {
        if chunk_data.starts_with(&pump::PUMP_CHUNK_MAGIC) {
            return Self::internal_from_pump_bytes(chunk_data, position);
        }

        let is_named = chunk_data.len() >= 3
            && chunk_data[0] == 0x0a
            && chunk_data[1] == 0x00
            && chunk_data[2] == 0x00;

        let mut cursor = std::io::Cursor::new(chunk_data);
        let mut reader = pepo_nbt::deserializer::NbtReadHelperJava::new(&mut cursor);
        let nbt = if is_named {
            pepo_nbt::Nbt::read(&mut reader)
        } else {
            pepo_nbt::Nbt::read_unnamed(&mut reader)
        }
        .map_err(|e| ChunkParsingError::ErrorDeserializingChunk(e.to_string()))?;

        let mut root_tag = nbt.root_tag;

        // DataVersion guard: refuse unsupported data, upgrade older chunks
        let check = crate::datafix::check_chunk_version(
            root_tag.get_int("DataVersion").unwrap_or(0),
            position.x,
            position.y,
            "a chunk",
        )
        .map_err(ChunkParsingError::UnsupportedDataVersion)?;
        if let crate::datafix::VersionCheck::Older(version) = check {
            crate::datafix::warn_old_data(version, "chunks");
            crate::datafix::upgrade_chunk(&mut root_tag, version);
        }

        let x_pos = root_tag.get_int("xPos").ok_or_else(|| {
            ChunkParsingError::ErrorDeserializingChunk("Missing xPos".to_string())
        })?;
        let z_pos = root_tag.get_int("zPos").ok_or_else(|| {
            ChunkParsingError::ErrorDeserializingChunk("Missing zPos".to_string())
        })?;

        if x_pos != position.x || z_pos != position.y {
            return Err(ChunkParsingError::ErrorDeserializingChunk(format!(
                "Expected data for chunk {},{} but got it for {},{}!",
                position.x, position.y, x_pos, z_pos,
            )));
        }

        // Vanilla omits yPos when it upgrades a world in place. It uses the
        // dimension minimum for such chunks, which is the lowest section that
        // stores biomes. Do the same instead of rejecting the chunk.
        let min_y_section = match root_tag.get_int("yPos") {
            Some(y_pos) => y_pos,
            None => lowest_biome_section_y(&root_tag).ok_or_else(|| {
                ChunkParsingError::ErrorDeserializingChunk("Missing yPos".to_string())
            })?,
        };

        // Section indices are bytes in this format, and the loops below already
        // treat them as such. Reject a yPos outside that range instead of
        // truncating it, because the untruncated value sizes the vectors below.
        let Ok(min_y_section) = i8::try_from(min_y_section) else {
            return Err(ChunkParsingError::ErrorDeserializingChunk(format!(
                "yPos {min_y_section} is outside the range of a section index"
            )));
        };

        let mut max_y_section = min_y_section;
        if let Some(sections_list) = root_tag.get_list("sections") {
            for section_tag in sections_list {
                if let pepo_nbt::tag::NbtTag::Compound(section_compound) = section_tag {
                    let y = section_y(section_compound) as i8;
                    if y > max_y_section {
                        max_y_section = y;
                    }
                }
            }
        }

        let section_count =
            (i32::from(max_y_section) - i32::from(min_y_section) + 1).max(0) as usize;
        let mut block_lights = vec![LightContainer::Empty(0); section_count];
        let mut sky_lights = vec![LightContainer::Empty(0); section_count];
        let mut block_palettes = vec![BlockPalette::default(); section_count];
        let mut biome_palettes = vec![BiomePalette::default(); section_count];
        let mut block_biome_palettes: Vec<Option<SectionBiomePalette>> = vec![None; section_count];

        if let Some(sections_list) = root_tag.get_list("sections") {
            for section_tag in sections_list {
                if let pepo_nbt::tag::NbtTag::Compound(section_compound) = section_tag {
                    let y = section_y(section_compound);
                    let Ok(index) = usize::try_from(y.saturating_sub(i32::from(min_y_section)))
                    else {
                        continue;
                    };
                    if index >= section_count {
                        continue;
                    }

                    let block_light = section_compound
                        .get("BlockLight")
                        .and_then(|tag| tag.extract_byte_array())
                        .map(|arr| -> Box<[u8]> {
                            // SAFETY: `arr` is an `i8` slice (`&[i8]`). `u8` and `i8` have identical memory layout, alignment (1 byte), and lifetime.
                            unsafe {
                                Box::from(std::slice::from_raw_parts(
                                    arr.as_ptr().cast::<u8>(),
                                    arr.len(),
                                ))
                            }
                        });

                    let sky_light = section_compound
                        .get("SkyLight")
                        .and_then(|tag| tag.extract_byte_array())
                        .map(|arr| -> Box<[u8]> {
                            // SAFETY: `arr` is an `i8` slice (`&[i8]`). `u8` and `i8` have identical memory layout, alignment (1 byte), and lifetime.
                            unsafe {
                                Box::from(std::slice::from_raw_parts(
                                    arr.as_ptr().cast::<u8>(),
                                    arr.len(),
                                ))
                            }
                        });

                    // `Full` skips the length check `LightContainer::new` makes,
                    // and every reader indexes it up to `ARRAY_SIZE`, so a
                    // short array from disk is dropped instead of stored.
                    block_lights[index] = block_light
                        .filter(|data| data.len() == LightContainer::ARRAY_SIZE)
                        .map_or(LightContainer::Empty(0), LightContainer::Full);
                    sky_lights[index] = sky_light
                        .filter(|data| data.len() == LightContainer::ARRAY_SIZE)
                        .map_or(LightContainer::Empty(0), LightContainer::Full);

                    if let Some(bs_compound) = section_compound.get_compound("block_states") {
                        let data = bs_compound
                            .get_long_array("data")
                            .map(|arr| arr.to_vec().into_boxed_slice());
                        let palette = bs_compound
                            .get("palette")
                            .and_then(extract_u16_array)
                            .unwrap_or_else(|| vec![BlockStateId::AIR].into_boxed_slice());

                        block_palettes[index] =
                            BlockPalette::from_disk_nbt(ChunkSectionBlockStates { data, palette });
                    } else {
                        block_palettes[index] = BlockPalette::default();
                    }

                    // 26.4 saves block resolution `biomes` (4096 cells) and, while generating, the 4x4x4
                    // `noise_biomes`; older worlds have 4x4x4 `biomes`.
                    let noise = section_compound.get_compound("noise_biomes");
                    let has_noise = noise.is_some();
                    // a finished chunk has both: the zoomed `biomes` and the exact cells they were zoomed from
                    if has_noise
                        && root_tag.get_string("status") == Some("minecraft:full")
                        && let Some(b_compound) = section_compound.get_compound("biomes")
                    {
                        let nbt = ChunkSectionBiomes {
                            data: b_compound
                                .get_long_array("data")
                                .map(|arr| arr.to_vec().into_boxed_slice()),
                            palette: b_compound
                                .get("palette")
                                .and_then(extract_u8_array)
                                .unwrap_or_else(|| vec![0].into_boxed_slice()),
                        };
                        let bits = usize::try_from(nbt.palette.len().saturating_sub(1).bit_width())
                            .unwrap_or(1)
                            .max(1);
                        if nbt
                            .data
                            .as_ref()
                            .is_some_and(|d| d.len() == 4096usize.div_ceil(64 / bits))
                        {
                            block_biome_palettes[index] =
                                Some(SectionBiomePalette::from_disk_nbt(&nbt));
                        }
                    }
                    if let Some(b_compound) =
                        noise.or_else(|| section_compound.get_compound("biomes"))
                    {
                        let data = b_compound
                            .get_long_array("data")
                            .map(|arr| arr.to_vec().into_boxed_slice());
                        let palette = b_compound
                            .get("palette")
                            .and_then(extract_u8_array)
                            .unwrap_or_else(|| vec![0].into_boxed_slice());

                        let nbt = ChunkSectionBiomes { data, palette };
                        let bits = usize::try_from(nbt.palette.len().saturating_sub(1).bit_width())
                            .unwrap_or(1)
                            .max(1);
                        let block_resolution = !has_noise
                            && nbt
                                .data
                                .as_ref()
                                .is_some_and(|d| d.len() == 4096usize.div_ceil(64 / bits));
                        biome_palettes[index] = if block_resolution {
                            let blocks = SectionBiomePalette::from_disk_nbt(&nbt);
                            let cells = blocks.downsample();
                            block_biome_palettes[index] = Some(blocks);
                            cells
                        } else {
                            BiomePalette::from_disk_nbt(nbt)
                        };
                    } else {
                        biome_palettes[index] = BiomePalette::default();
                    }
                }
            }
        }

        // Assemble the LightEngine
        let mut light_engine = ChunkLight {
            block_light: block_lights.into_boxed_slice(),
            sky_light: sky_lights.into_boxed_slice(),
        };
        light_engine.compact();

        // Assemble the ChunkSections
        let min_y = section_coords::section_to_block(i32::from(min_y_section));
        block_palettes.iter_mut().for_each(BlockPalette::compact);
        let (random_tick_sections, randomly_ticking_mask) =
            ChunkSections::build_random_tick_sections_cache(&block_palettes);
        // a section without block resolution biomes (written while generating) is its noise cells repeated
        let block_biomes = block_biome_palettes.iter().any(Option::is_some).then(|| {
            block_biome_palettes
                .iter()
                .zip(biome_palettes.iter())
                .map(|(blocks, cells)| {
                    let mut blocks = blocks
                        .clone()
                        .unwrap_or_else(|| SectionBiomePalette::upsample(cells));
                    blocks.compact();
                    blocks
                })
                .collect::<Vec<_>>()
                .into_boxed_slice()
        });
        let section = ChunkSections {
            count: block_palettes.len(),
            block_sections: RwLock::new(block_palettes.into_boxed_slice()),
            random_tick_sections: RwLock::new(random_tick_sections),
            randomly_ticking_mask: std::sync::atomic::AtomicU32::new(randomly_ticking_mask),
            biome_sections: RwLock::new(biome_palettes.into_boxed_slice()),
            block_biomes: RwLock::new(block_biomes),
            biome_halo: RwLock::new(None),
            min_y,
        };

        let heightmaps = root_tag.get_compound("Heightmaps").map_or(
            ChunkHeightmaps {
                world_surface: None,
                motion_blocking: None,
                motion_blocking_no_leaves: None,
            },
            // A heightmap of the wrong length is dropped rather than stored:
            // every reader indexes it by column and would run off the end.
            |h_compound| ChunkHeightmaps {
                world_surface: h_compound
                    .get_long_array("WORLD_SURFACE")
                    .filter(|a| a.len() == ChunkHeightmaps::LONGS)
                    .map(|a| a.to_vec().into_boxed_slice()),
                motion_blocking: h_compound
                    .get_long_array("MOTION_BLOCKING")
                    .filter(|a| a.len() == ChunkHeightmaps::LONGS)
                    .map(|a| a.to_vec().into_boxed_slice()),
                motion_blocking_no_leaves: h_compound
                    .get_long_array("MOTION_BLOCKING_NO_LEAVES")
                    .filter(|a| a.len() == ChunkHeightmaps::LONGS)
                    .map(|a| a.to_vec().into_boxed_slice()),
            },
        );
        let mut block_ticks = Vec::new();
        if let Some(list) = root_tag.get_list("block_ticks") {
            for tag in list {
                if let pepo_nbt::tag::NbtTag::Compound(compound) = tag
                    && let Some(tick) = parse_scheduled_tick::<&'static Block>(compound)
                {
                    block_ticks.push(tick);
                }
            }
        }

        let mut fluid_ticks = Vec::new();
        if let Some(list) = root_tag.get_list("fluid_ticks") {
            for tag in list {
                if let pepo_nbt::tag::NbtTag::Compound(compound) = tag
                    && let Some(tick) = parse_scheduled_tick::<&'static Fluid>(compound)
                {
                    fluid_ticks.push(tick);
                }
            }
        }

        let mut block_entities = FxHashMap::default();
        if let Some(list) = root_tag.get_list("block_entities") {
            for tag in list {
                if let pepo_nbt::tag::NbtTag::Compound(nbt) = tag
                    && let Some(x) = nbt.get_int("x")
                    && let Some(y) = nbt.get_int("y")
                    && let Some(z) = nbt.get_int("z")
                {
                    block_entities.insert(BlockPos::new(x, y, z), nbt.clone());
                }
            }
        }

        let light_correct = root_tag.get_bool("isLightOn").unwrap_or(false);

        let status_str = retrogen_target(&root_tag)
            .or_else(|| root_tag.get_string("status"))
            // worlds saved before 26.4
            .or_else(|| root_tag.get_string("Status"))
            .unwrap_or("minecraft:empty");
        let status = match status_str {
            "minecraft:structure_starts" => ChunkStatus::StructureStarts,
            "minecraft:structure_references" => ChunkStatus::StructureReferences,
            "minecraft:noise_biomes" => ChunkStatus::NoiseBiomes,
            "minecraft:biomes" => ChunkStatus::Biomes,
            "minecraft:terrain" | "minecraft:noise" | "minecraft:surface" | "minecraft:carvers" => {
                ChunkStatus::Terrain
            }
            "minecraft:features" => ChunkStatus::Features,
            "minecraft:initialize_light" => ChunkStatus::InitializeLight,
            "minecraft:light" => ChunkStatus::Light,
            "minecraft:spawn" => ChunkStatus::Spawn,
            "minecraft:full" => ChunkStatus::Full,
            _ => ChunkStatus::Empty,
        };

        let mut custom_data = root_tag
            .get_compound("PumpkinCustomData")
            .or_else(|| root_tag.get_compound("BukkitValues"))
            .cloned()
            .unwrap_or_default();
        // vanilla `PostProcessing` (marks of a chunk that has not ticked yet) -> custom data, see `post_processing`
        if let Some(tag) = root_tag.get(crate::chunk::post_processing::VANILLA_KEY) {
            let entries = crate::chunk::post_processing::from_vanilla_nbt(tag);
            if !entries.is_empty() {
                let mut namespace = custom_data
                    .child_tags
                    .remove(crate::chunk::post_processing::NAMESPACE)
                    .and_then(|tag| match tag {
                        NbtTag::Compound(compound) => Some(compound),
                        _ => None,
                    })
                    .unwrap_or_default();
                namespace.child_tags.insert(
                    crate::chunk::post_processing::KEY.into(),
                    NbtTag::IntArray(entries),
                );
                custom_data.child_tags.insert(
                    crate::chunk::post_processing::NAMESPACE.into(),
                    NbtTag::Compound(namespace),
                );
            }
        }

        // the pieces of the starts the chunk owns stay with the chunk (D45): the writer puts them back, the generator
        // never reads them
        if let Some(snapshots) = root_tag
            .get_compound("structures")
            .and_then(crate::generation::structure::piece_nbt::snapshots_from_saved)
        {
            let mut namespace = custom_data
                .child_tags
                .remove(crate::generation::structure::piece_nbt::NAMESPACE)
                .and_then(|tag| match tag {
                    NbtTag::Compound(compound) => Some(compound),
                    _ => None,
                })
                .unwrap_or_default();
            namespace.child_tags.insert(
                crate::generation::structure::piece_nbt::KEY.into(),
                snapshots,
            );
            custom_data.child_tags.insert(
                crate::generation::structure::piece_nbt::NAMESPACE.into(),
                NbtTag::Compound(namespace),
            );
        }

        // vanilla `structures.starts.<id>.references >= 1`: an explorer map already used that start (kept as custom data,
        // and only on the rare chunk that has one; the starts themselves are derived from the seed, see `save_context`)
        if let Some(starts) = root_tag
            .get_compound("structures")
            .and_then(|structures| structures.get_compound("starts"))
        {
            let used: Vec<NbtTag> = starts
                .child_tags
                .iter()
                .filter(|(_, start)| {
                    matches!(start, NbtTag::Compound(start) if start.get_int("references").unwrap_or(0) >= 1)
                })
                .map(|(name, _)| NbtTag::String(name.to_string().into()))
                .collect();
            if !used.is_empty() {
                let mut namespace = custom_data
                    .child_tags
                    .remove(crate::chunk::save_context::REFERENCED_NAMESPACE)
                    .and_then(|tag| match tag {
                        NbtTag::Compound(compound) => Some(compound),
                        _ => None,
                    })
                    .unwrap_or_default();
                namespace.child_tags.insert(
                    crate::chunk::save_context::REFERENCED_KEY.into(),
                    NbtTag::List(used),
                );
                custom_data.child_tags.insert(
                    crate::chunk::save_context::REFERENCED_NAMESPACE.into(),
                    NbtTag::Compound(namespace),
                );
            }
        }

        let chunk = Self {
            section,
            heightmap: std::sync::Mutex::new(heightmaps),
            x: position.x,
            z: position.y,
            // This chunk is read from disk, so it has not been modified
            dirty: AtomicBool::new(false),
            block_ticks: ChunkTickScheduler::from_iter(block_ticks),
            fluid_ticks: ChunkTickScheduler::from_iter(fluid_ticks),
            pending_block_entities: std::sync::Mutex::new(block_entities),
            light_engine: std::sync::Mutex::new(light_engine),
            light_populated: AtomicBool::new(light_correct),
            status,
            // `BlendingData.Packed` marks chunks of old terrain generation, see `generation::blender`
            blending_data: root_tag
                .get_compound("blending_data")
                .and_then(crate::generation::blender::blending_data::BlendingData::from_nbt),
            inhabited_time: AtomicU64::new(root_tag.get_long("InhabitedTime").unwrap_or(0) as u64),
            custom_data: std::sync::Mutex::new(custom_data),
        };
        chunk.prime_missing_heightmaps();
        Ok(chunk)
    }

    pub fn internal_to_bytes(&self) -> Bytes {
        self.internal_to_bytes_with(None)
    }

    #[allow(clippy::too_many_lines)]
    pub fn internal_to_bytes_with(
        &self,
        ctx: Option<&dyn crate::chunk::save_context::ChunkSaveContext>,
    ) -> Bytes {
        use pepo_nbt::tag::NbtTag;

        fn extract_light_ref(light: Option<&LightContainer>) -> Option<std::borrow::Cow<'_, [u8]>> {
            light.and_then(LightContainer::to_array)
        }

        let is_light_correct = self
            .light_populated
            .load(std::sync::atomic::Ordering::Relaxed);

        let block_entities_nbt = {
            let entities_guard = self
                .pending_block_entities
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            entities_guard.values().cloned().collect::<Vec<_>>()
        };

        let light_lock = self
            .light_engine
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let heightmap_lock = self
            .heightmap
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let block_lock = self
            .section
            .block_sections
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let biome_lock = self
            .section
            .biome_sections
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let block_biome_lock = self
            .section
            .block_biomes
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);

        let min_section_y = (self.section.min_y >> 4) as i8;

        let mut root_compound = NbtCompound::new();
        root_compound.put_int("DataVersion", WORLD_DATA_VERSION);
        root_compound.put_int("xPos", self.x);
        root_compound.put_int("zPos", self.z);
        root_compound.put_int("yPos", section_coords::block_to_section(self.section.min_y));

        let status_str = match self.status {
            ChunkStatus::Empty => "minecraft:empty",
            ChunkStatus::StructureStarts => "minecraft:structure_starts",
            ChunkStatus::StructureReferences => "minecraft:structure_references",
            ChunkStatus::NoiseBiomes => "minecraft:noise_biomes",
            ChunkStatus::Biomes => "minecraft:biomes",
            ChunkStatus::Terrain => "minecraft:terrain",
            ChunkStatus::Features => "minecraft:features",
            ChunkStatus::InitializeLight => "minecraft:initialize_light",
            ChunkStatus::Light => "minecraft:light",
            ChunkStatus::Spawn => "minecraft:spawn",
            ChunkStatus::Full => "minecraft:full",
        };
        root_compound.put_string("status", status_str.to_string());

        let mut heightmaps_compound = NbtCompound::new();
        if let Some(ref arr) = heightmap_lock.world_surface {
            heightmaps_compound.put("WORLD_SURFACE", NbtTag::LongArray(arr.to_vec()));
        }
        if let Some(ref arr) = heightmap_lock.motion_blocking {
            heightmaps_compound.put("MOTION_BLOCKING", NbtTag::LongArray(arr.to_vec()));
        }
        if let Some(ref arr) = heightmap_lock.motion_blocking_no_leaves {
            heightmaps_compound.put("MOTION_BLOCKING_NO_LEAVES", NbtTag::LongArray(arr.to_vec()));
        }
        root_compound.put_compound("Heightmaps", heightmaps_compound);

        // vanilla `structures` (starts and references) and `LastUpdate`: derived from the seed while writing (D45)
        let structures = ctx.map_or_else(
            || {
                let mut empty = NbtCompound::new();
                empty.put_compound("References", NbtCompound::new());
                empty.put_compound("starts", NbtCompound::new());
                empty
            },
            |ctx| ctx.structures(self.x, self.z, self.status),
        );
        let mut structures = structures;
        if let Some(snapshots) = self.get_custom_data(
            crate::generation::structure::piece_nbt::NAMESPACE,
            crate::generation::structure::piece_nbt::KEY,
        ) {
            // the pieces of the starts this chunk owns, as they were when it left generation / was read (D45)
            crate::generation::structure::piece_nbt::apply_snapshots(&mut structures, &snapshots);
        }
        let structures = merge_referenced_starts(structures, self.referenced_start_names());
        root_compound.put_compound("structures", structures);
        if let Some(ctx) = ctx {
            root_compound.put_long("LastUpdate", ctx.last_update());
        }

        let mut sections_list = Vec::new();
        for i in 0..self.section.count {
            let mut section_comp = NbtCompound::new();
            // the sum is a section number the chunk was read with, the parts alone need not fit a byte
            let y_val = (i as i32 + i32::from(min_section_y)) as i8;
            section_comp.put_byte("Y", y_val);

            // block_states
            let block_states_nbt = block_lock[i].to_disk_nbt();
            let mut bs_comp = NbtCompound::new();
            if let Some(ref data_arr) = block_states_nbt.data {
                bs_comp.put("data", NbtTag::LongArray(data_arr.to_vec()));
            }
            // 26.x palette layout: a state without properties is a plain string, one with properties
            // `{id, properties}`; a list mixing both is stored as compounds where the plain strings are
            // wrapped as `{"": name}` (heterogeneous list encoding). The reader accepts all forms and the
            // pre-26 `Name`/`Properties` keys.

            let palette_tags: Vec<NbtTag> = block_states_nbt
                .palette
                .iter()
                .map(|&id| {
                    let block = Block::from_state_id(id);
                    let name = if block.name.starts_with("minecraft:") {
                        block.name.to_string()
                    } else {
                        format!("minecraft:{}", block.name)
                    };
                    let mut props_comp = None;
                    // 26.x `BlockState` codec: the default state of a block is written as just its name (a bell with
                    // `attachment=floor,facing=north,powered=false`, a hopper facing down, ...).
                    if id != block.default_state.id
                        && let Some(props) = block.properties(id)
                    {
                        let prop_vec = props.to_props();
                        if !prop_vec.is_empty() {
                            let mut pc = NbtCompound::new();
                            for p in prop_vec {
                                pc.put_string(p.key_str(), p.value_str().to_string());
                            }
                            props_comp = Some(pc);
                        }
                    }
                    (name, props_comp)
                })
                .map(|(name, props)| match props {
                    Some(pc) => {
                        let mut comp = NbtCompound::new();
                        comp.put_string("id", name);
                        comp.put_compound("properties", pc);
                        NbtTag::Compound(comp)
                    }
                    // plain states stay strings: the NBT list writer wraps them as `{"": name}` itself when the list
                    // mixes strings and compounds (wrapping here too would write `{"": {"": name}}`)
                    None => NbtTag::String(name.into()),
                })
                .collect();
            bs_comp.put_list("palette", palette_tags);
            section_comp.put_compound("block_states", bs_comp);

            // `biomes` is what vanilla reads; `noise_biomes` keeps the exact 4x4x4 cells for reloading.
            let biome_compound = |nbt: &ChunkSectionBiomes| {
                let mut b_comp = NbtCompound::new();
                if let Some(ref data_arr) = nbt.data {
                    b_comp.put("data", NbtTag::LongArray(data_arr.to_vec()));
                }
                let biome_palette_tags: Vec<NbtTag> = nbt
                    .palette
                    .iter()
                    .map(|&val| {
                        let name = pepo_data::biome::Biome::from_id(val)
                            .map_or("plains", |b| b.registry_id);
                        let full_name = if name.starts_with("minecraft:") {
                            name.to_string()
                        } else {
                            format!("minecraft:{name}")
                        };
                        NbtTag::String(full_name.into())
                    })
                    .collect();
                b_comp.put_list("palette", biome_palette_tags);
                b_comp
            };
            let stored = block_biome_lock
                .as_ref()
                .and_then(|sections| sections.get(i));
            let blocks = stored.map_or_else(
                || SectionBiomePalette::upsample(&biome_lock[i]),
                Clone::clone,
            );
            section_comp.put_compound("biomes", biome_compound(&blocks.to_disk_nbt()));
            // vanilla keeps `noise_biomes` only on chunks that are still generating. A finished chunk keeps them too:
            // the cells cannot be rebuilt from the zoomed biomes (a few differ), and the biomes of the chunks that are
            // generated next to it are zoomed from these cells, so without them the same seed would give other block
            // biomes along a border depending on whether the neighbour had been unloaded in between.
            let cells_differ = || {
                let down = blocks.downsample();
                (0..4).any(|x| {
                    (0..4).any(|y| (0..4).any(|z| down.get(x, y, z) != biome_lock[i].get(x, y, z)))
                })
            };
            if matches!(blocks, SectionBiomePalette::Heterogeneous(_))
                && (self.status != ChunkStatus::Full || cells_differ())
            {
                section_comp
                    .put_compound("noise_biomes", biome_compound(&biome_lock[i].to_disk_nbt()));
            }

            // block_light
            if let Some(light_data) = extract_light_ref(light_lock.block_light.get(i)) {
                let bytes: Box<[i8]> = light_data.iter().map(|&x| x as i8).collect();
                section_comp.put("BlockLight", NbtTag::ByteArray(bytes));
            }

            // sky_light
            if let Some(light_data) = extract_light_ref(light_lock.sky_light.get(i)) {
                let bytes: Box<[i8]> = light_data.iter().map(|&x| x as i8).collect();
                section_comp.put("SkyLight", NbtTag::ByteArray(bytes));
            }

            sections_list.push(NbtTag::Compound(section_comp));
        }
        root_compound.put_list("sections", sections_list);

        let mut block_ticks_list = Vec::new();
        for tick in self.block_ticks.to_vec() {
            let mut tick_comp = NbtCompound::new();
            tick_comp.put_int("x", tick.position.0.x);
            tick_comp.put_int("y", tick.position.0.y);
            tick_comp.put_int("z", tick.position.0.z);
            tick_comp.put_int("t", i32::try_from(tick.delay).unwrap_or(i32::MAX));
            tick_comp.put_int("p", tick.priority as i32);
            tick_comp.put_string("i", tick.value.to_resource_location());
            block_ticks_list.push(NbtTag::Compound(tick_comp));
        }
        root_compound.put_list("block_ticks", block_ticks_list);

        let mut fluid_ticks_list = Vec::new();
        for tick in self.fluid_ticks.to_vec() {
            let mut tick_comp = NbtCompound::new();
            tick_comp.put_int("x", tick.position.0.x);
            tick_comp.put_int("y", tick.position.0.y);
            tick_comp.put_int("z", tick.position.0.z);
            tick_comp.put_int("t", i32::try_from(tick.delay).unwrap_or(i32::MAX));
            tick_comp.put_int("p", tick.priority as i32);
            tick_comp.put_string("i", tick.value.to_resource_location());
            fluid_ticks_list.push(NbtTag::Compound(tick_comp));
        }
        root_compound.put_list("fluid_ticks", fluid_ticks_list);

        let mut block_entities_list = Vec::new();
        for mut entity_comp in block_entities_nbt {
            // vanilla writes `keepPacked:0b` on every block entity it saves from a loaded chunk
            entity_comp.put_bool("keepPacked", false);
            block_entities_list.push(NbtTag::Compound(entity_comp));
        }
        root_compound.put_list("block_entities", block_entities_list);

        // vanilla `SerializableChunkData` writes `isLightOn` only when it is true
        if is_light_correct {
            root_compound.put_bool("isLightOn", true);
        }
        root_compound.put_long(
            "InhabitedTime",
            self.inhabited_time.load(Ordering::Relaxed) as i64,
        );

        if let Some(blending_data) = &self.blending_data {
            root_compound.put_compound("blending_data", blending_data.to_nbt());
        }

        let custom_data = self
            .custom_data
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let pending_post_processing = custom_data
            .get(crate::chunk::post_processing::NAMESPACE)
            .and_then(NbtTag::extract_compound)
            .and_then(|namespace| namespace.get(crate::chunk::post_processing::KEY));
        if let Some(NbtTag::IntArray(entries)) = pending_post_processing {
            // written as vanilla's `PostProcessing` list instead of Pepo custom data
            root_compound.put(
                crate::chunk::post_processing::VANILLA_KEY,
                crate::chunk::post_processing::to_vanilla_nbt(entries, self.section.count),
            );
        }
        // entries that have a vanilla form of their own are not written as Pepo custom data
        let mut custom_data = custom_data.clone();
        if let Some(NbtTag::Compound(namespace)) = custom_data
            .child_tags
            .get_mut(crate::chunk::post_processing::NAMESPACE)
        {
            namespace
                .child_tags
                .remove(crate::chunk::post_processing::KEY);
            namespace
                .child_tags
                .remove(crate::chunk::save_context::REFERENCED_KEY);
            namespace
                .child_tags
                .remove(crate::generation::structure::piece_nbt::KEY);
            if namespace.is_empty() {
                custom_data
                    .child_tags
                    .remove(crate::chunk::post_processing::NAMESPACE);
            }
        }
        if !custom_data.is_empty() {
            root_compound.put_compound("PumpkinCustomData", custom_data);
        }

        let nbt = pepo_nbt::Nbt::from(root_compound);
        nbt.write()
    }

    #[allow(clippy::too_many_lines)]
    pub fn internal_to_pump_bytes(&self) -> Bytes {
        // version 2: scheduled tick delays are `u32` (version 1 stored a `u8`)
        const PUMP_CHUNK_VERSION: u8 = 2;

        let is_light_correct = self.light_populated.load(Ordering::Relaxed);
        let block_entities_nbt = {
            let entities_guard = self
                .pending_block_entities
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            entities_guard.values().cloned().collect::<Vec<_>>()
        };

        let light_lock = self
            .light_engine
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let heightmap_lock = self
            .heightmap
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let block_lock = self
            .section
            .block_sections
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let biome_lock = self
            .section
            .biome_sections
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let custom_data = self
            .custom_data
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);

        let ws = heightmap_lock
            .world_surface
            .as_deref()
            .filter(|a| a.len() == ChunkHeightmaps::LONGS);
        let mb = heightmap_lock
            .motion_blocking
            .as_deref()
            .filter(|a| a.len() == ChunkHeightmaps::LONGS);
        let mbnl = heightmap_lock
            .motion_blocking_no_leaves
            .as_deref()
            .filter(|a| a.len() == ChunkHeightmaps::LONGS);
        let has_custom = !custom_data.is_empty();

        let mut flags = u8::from(is_light_correct);
        if ws.is_some() {
            flags |= 1 << 1;
        }
        if mb.is_some() {
            flags |= 1 << 2;
        }
        if mbnl.is_some() {
            flags |= 1 << 3;
        }
        if has_custom {
            flags |= 1 << 4;
        }
        let block_biome_lock = self
            .section
            .block_biomes
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if block_biome_lock.is_some() {
            flags |= 1 << 5;
        }

        let status_u8 = match self.status {
            ChunkStatus::Empty => 0,
            ChunkStatus::StructureStarts => 1,
            ChunkStatus::StructureReferences => 2,
            ChunkStatus::Biomes => 3,
            ChunkStatus::Terrain => 4,
            ChunkStatus::Features => 5,
            ChunkStatus::InitializeLight => 6,
            ChunkStatus::Light => 7,
            ChunkStatus::Spawn => 8,
            ChunkStatus::Full => 9,
            // Appended so existing files keep their ids.
            ChunkStatus::NoiseBiomes => 10,
        };

        let mut out = Vec::with_capacity(16 * 1024);
        out.extend_from_slice(&pump::PUMP_CHUNK_MAGIC);
        out.put_u8(PUMP_CHUNK_VERSION);
        out.put_i32(WORLD_DATA_VERSION);
        out.put_i32(self.x);
        out.put_i32(self.z);
        out.put_i32(self.section.min_y);
        out.put_u8(status_u8);
        out.put_u8(flags);
        out.put_u64(self.inhabited_time.load(Ordering::Relaxed));

        for hm in [ws, mb, mbnl].into_iter().flatten() {
            for &val in hm {
                out.put_i64(val);
            }
        }

        out.put_u16(self.section.count as u16);
        for i in 0..self.section.count {
            block_lock[i].write_pump_binary(&mut out);
            biome_lock[i].write_pump_binary(&mut out);

            let bl = light_lock
                .block_light
                .get(i)
                .and_then(LightContainer::to_array)
                .filter(|data| data.len() == LightContainer::ARRAY_SIZE);
            let sl = light_lock
                .sky_light
                .get(i)
                .and_then(LightContainer::to_array)
                .filter(|data| data.len() == LightContainer::ARRAY_SIZE);
            let mut light_flags = 0u8;
            if bl.is_some() {
                light_flags |= 1;
            }
            if sl.is_some() {
                light_flags |= 2;
            }
            out.put_u8(light_flags);
            if let Some(data) = bl {
                out.extend_from_slice(&data);
            }
            if let Some(data) = sl {
                out.extend_from_slice(&data);
            }
        }

        let block_ticks = self.block_ticks.to_vec();
        out.put_u32(block_ticks.len() as u32);
        for tick in block_ticks {
            out.put_i32(tick.position.0.x);
            out.put_i32(tick.position.0.y);
            out.put_i32(tick.position.0.z);
            out.put_u32(tick.delay);
            out.put_i8(tick.priority as i32 as i8);
            out.put_u16(tick.value.id.as_u16());
        }

        let fluid_ticks = self.fluid_ticks.to_vec();
        out.put_u32(fluid_ticks.len() as u32);
        for tick in fluid_ticks {
            out.put_i32(tick.position.0.x);
            out.put_i32(tick.position.0.y);
            out.put_i32(tick.position.0.z);
            out.put_u32(tick.delay);
            out.put_i8(tick.priority as i32 as i8);
            out.put_u16(tick.value.id);
        }

        out.put_u32(block_entities_nbt.len() as u32);
        for entity_comp in block_entities_nbt {
            let bytes = pepo_nbt::Nbt::new(String::new(), entity_comp).write_unnamed();
            out.put_u32(bytes.len() as u32);
            out.extend_from_slice(&bytes);
        }

        if has_custom {
            let bytes = pepo_nbt::Nbt::new(String::new(), custom_data.clone()).write_unnamed();
            out.put_u32(bytes.len() as u32);
            out.extend_from_slice(&bytes);
        }

        // block resolution biomes (26.4): per section one id, or the 4096 ids in y, z, x order
        if let Some(sections) = block_biome_lock.as_ref() {
            for section in sections {
                match section {
                    SectionBiomePalette::Homogeneous(id) => {
                        out.put_u8(0);
                        out.put_u8(*id);
                    }
                    SectionBiomePalette::Heterogeneous(_) => {
                        out.put_u8(1);
                        out.extend(section.iter());
                    }
                }
            }
        }

        out.into()
    }

    #[allow(clippy::too_many_lines)]
    pub fn internal_from_pump_bytes(
        chunk_data: &[u8],
        position: Vector2<i32>,
    ) -> Result<Self, ChunkParsingError> {
        const HEADER_MIN_LEN: usize = 4 + 1 + 4 + 4 + 4 + 4 + 1 + 1 + 8;
        const MAX_SECTIONS: usize = 256;

        if chunk_data.len() < HEADER_MIN_LEN || chunk_data[..4] != pump::PUMP_CHUNK_MAGIC {
            return Err(ChunkParsingError::ErrorDeserializingChunk(
                "Invalid pump chunk header".into(),
            ));
        }

        let mut buf = &chunk_data[4..];
        let version = buf.get_u8();
        if version != 1 && version != 2 {
            return Err(ChunkParsingError::ErrorDeserializingChunk(format!(
                "Unsupported pump chunk version {version}"
            )));
        }

        // scheduled tick record: 3 x i32 position, delay (u8 in version 1, u32 in version 2), i8 priority, u16 id
        let tick_record_len: usize = if version >= 2 { 19 } else { 16 };
        let data_version = buf.get_i32();
        if data_version > crate::datafix::CURRENT_DATA_VERSION {
            crate::datafix::check_chunk_version(data_version, position.x, position.y, "a chunk")
                .map_err(ChunkParsingError::UnsupportedDataVersion)?;
        }
        let x_pos = buf.get_i32();
        let z_pos = buf.get_i32();
        if x_pos != position.x || z_pos != position.y {
            return Err(ChunkParsingError::ErrorDeserializingChunk(format!(
                "Expected data for chunk {},{} but got it for {},{}!",
                position.x, position.y, x_pos, z_pos,
            )));
        }

        let min_y = buf.get_i32();
        let status_u8 = buf.get_u8();
        let flags = buf.get_u8();
        let inhabited_time = buf.get_u64();

        let status = match status_u8 {
            1 => ChunkStatus::StructureStarts,
            2 => ChunkStatus::StructureReferences,
            3 => ChunkStatus::Biomes,
            10 => ChunkStatus::NoiseBiomes,
            4 => ChunkStatus::Terrain,
            5 => ChunkStatus::Features,
            6 => ChunkStatus::InitializeLight,
            7 => ChunkStatus::Light,
            8 => ChunkStatus::Spawn,
            9 => ChunkStatus::Full,
            _ => ChunkStatus::Empty,
        };
        let light_correct = (flags & 1) != 0;

        let read_heightmap =
            |buf: &mut &[u8], present: bool| -> Result<Option<Box<[i64]>>, ChunkParsingError> {
                if !present {
                    return Ok(None);
                }
                if buf.remaining() < ChunkHeightmaps::LONGS * 8 {
                    return Err(ChunkParsingError::ErrorDeserializingChunk(
                        "Unexpected EOF reading heightmap".into(),
                    ));
                }
                let mut hm = Vec::with_capacity(ChunkHeightmaps::LONGS);
                for _ in 0..ChunkHeightmaps::LONGS {
                    hm.push(buf.get_i64());
                }
                Ok(Some(hm.into_boxed_slice()))
            };

        let heightmaps = ChunkHeightmaps {
            world_surface: read_heightmap(&mut buf, (flags & (1 << 1)) != 0)?,
            motion_blocking: read_heightmap(&mut buf, (flags & (1 << 2)) != 0)?,
            motion_blocking_no_leaves: read_heightmap(&mut buf, (flags & (1 << 3)) != 0)?,
        };

        if buf.remaining() < 2 {
            return Err(ChunkParsingError::ErrorDeserializingChunk(
                "Unexpected EOF reading section count".into(),
            ));
        }
        let section_count = buf.get_u16() as usize;
        if section_count > MAX_SECTIONS {
            return Err(ChunkParsingError::ErrorDeserializingChunk(format!(
                "Section count {section_count} exceeds maximum {MAX_SECTIONS}"
            )));
        }
        // the limits of a dimension type (`DimensionType.MIN_Y`, `Y_SIZE`); section numbers are saved as bytes
        let top_section = i64::from(min_y >> 4) + section_count as i64 - 1;
        if min_y % 16 != 0 || !(-2032..=2031).contains(&min_y) || top_section > i64::from(i8::MAX) {
            return Err(ChunkParsingError::ErrorDeserializingChunk(format!(
                "Invalid lowest height {min_y} for {section_count} sections"
            )));
        }

        let mut block_palettes = Vec::with_capacity(section_count);
        let mut biome_palettes = Vec::with_capacity(section_count);
        let mut block_lights = Vec::with_capacity(section_count);
        let mut sky_lights = Vec::with_capacity(section_count);

        for _ in 0..section_count {
            block_palettes.push(BlockPalette::read_pump_binary(&mut buf)?);
            biome_palettes.push(BiomePalette::read_pump_binary(&mut buf)?);

            if !buf.has_remaining() {
                return Err(ChunkParsingError::ErrorDeserializingChunk(
                    "Unexpected EOF reading section light flags".into(),
                ));
            }
            let light_flags = buf.get_u8();
            let block_light = if (light_flags & 1) != 0 {
                if buf.remaining() < LightContainer::ARRAY_SIZE {
                    return Err(ChunkParsingError::ErrorDeserializingChunk(
                        "Unexpected EOF reading block light".into(),
                    ));
                }
                let data: Box<[u8]> = buf[..LightContainer::ARRAY_SIZE].into();
                buf.advance(LightContainer::ARRAY_SIZE);
                LightContainer::Full(data)
            } else {
                LightContainer::Empty(0)
            };
            let sky_light = if (light_flags & 2) != 0 {
                if buf.remaining() < LightContainer::ARRAY_SIZE {
                    return Err(ChunkParsingError::ErrorDeserializingChunk(
                        "Unexpected EOF reading sky light".into(),
                    ));
                }
                let data: Box<[u8]> = buf[..LightContainer::ARRAY_SIZE].into();
                buf.advance(LightContainer::ARRAY_SIZE);
                LightContainer::Full(data)
            } else {
                LightContainer::Empty(0)
            };
            block_lights.push(block_light);
            sky_lights.push(sky_light);
        }

        block_palettes.iter_mut().for_each(BlockPalette::compact);
        let (random_tick_sections, randomly_ticking_mask) =
            ChunkSections::build_random_tick_sections_cache(&block_palettes);
        let section = ChunkSections {
            count: block_palettes.len(),
            block_sections: RwLock::new(block_palettes.into_boxed_slice()),
            random_tick_sections: RwLock::new(random_tick_sections),
            randomly_ticking_mask: std::sync::atomic::AtomicU32::new(randomly_ticking_mask),
            biome_sections: RwLock::new(biome_palettes.into_boxed_slice()),
            block_biomes: RwLock::new(None),
            biome_halo: RwLock::new(None),
            min_y,
        };
        let mut light_engine = ChunkLight {
            block_light: block_lights.into_boxed_slice(),
            sky_light: sky_lights.into_boxed_slice(),
        };
        light_engine.compact();

        if buf.remaining() < 4 {
            return Err(ChunkParsingError::ErrorDeserializingChunk(
                "Unexpected EOF reading block tick count".into(),
            ));
        }
        let block_tick_count = buf.get_u32() as usize;
        // the counts are only limited by the bytes that follow: the writer sets no other limit
        if buf.remaining() / tick_record_len < block_tick_count {
            return Err(ChunkParsingError::ErrorDeserializingChunk(
                "Invalid block tick count".into(),
            ));
        }
        let mut block_ticks = Vec::with_capacity(block_tick_count);
        for _ in 0..block_tick_count {
            let x = buf.get_i32();
            let y = buf.get_i32();
            let z = buf.get_i32();
            let delay = if version >= 2 {
                buf.get_u32()
            } else {
                u32::from(buf.get_u8())
            };
            let priority = i32::from(buf.get_i8());
            let raw_id = buf.get_u16();
            if let Ok(priority) = TickPriority::try_from(priority)
                && let Some(block_id) = BlockId::new(raw_id)
            {
                block_ticks.push(ScheduledTick {
                    delay,
                    priority,
                    position: BlockPos::new(x, y, z),
                    value: Block::from_id(block_id),
                });
            }
        }

        if buf.remaining() < 4 {
            return Err(ChunkParsingError::ErrorDeserializingChunk(
                "Unexpected EOF reading fluid tick count".into(),
            ));
        }
        let fluid_tick_count = buf.get_u32() as usize;
        if buf.remaining() / tick_record_len < fluid_tick_count {
            return Err(ChunkParsingError::ErrorDeserializingChunk(
                "Invalid fluid tick count".into(),
            ));
        }
        let mut fluid_ticks = Vec::with_capacity(fluid_tick_count);
        for _ in 0..fluid_tick_count {
            let x = buf.get_i32();
            let y = buf.get_i32();
            let z = buf.get_i32();
            let delay = if version >= 2 {
                buf.get_u32()
            } else {
                u32::from(buf.get_u8())
            };
            let priority = i32::from(buf.get_i8());
            let raw_id = buf.get_u16();
            if let Ok(priority) = TickPriority::try_from(priority)
                && let Some(fluid) = Fluid::from_id(raw_id)
            {
                fluid_ticks.push(ScheduledTick {
                    delay,
                    priority,
                    position: BlockPos::new(x, y, z),
                    value: fluid,
                });
            }
        }

        if buf.remaining() < 4 {
            return Err(ChunkParsingError::ErrorDeserializingChunk(
                "Unexpected EOF reading block entity count".into(),
            ));
        }
        let be_count = buf.get_u32() as usize;
        // every block entity has at least its length
        if buf.remaining() / 4 < be_count {
            return Err(ChunkParsingError::ErrorDeserializingChunk(
                "Invalid block entity count".into(),
            ));
        }
        let mut block_entities = FxHashMap::default();
        for _ in 0..be_count {
            if buf.remaining() < 4 {
                return Err(ChunkParsingError::ErrorDeserializingChunk(
                    "Unexpected EOF reading block entity length".into(),
                ));
            }
            let len = buf.get_u32() as usize;
            if buf.remaining() < len {
                return Err(ChunkParsingError::ErrorDeserializingChunk(
                    "Unexpected EOF reading block entity payload".into(),
                ));
            }
            let mut cursor = std::io::Cursor::new(&buf[..len]);
            let mut reader = pepo_nbt::deserializer::NbtReadHelperJava::new(&mut cursor);
            let nbt = pepo_nbt::Nbt::read_unnamed(&mut reader)
                .map_err(|e| ChunkParsingError::ErrorDeserializingChunk(e.to_string()))?
                .root_tag;
            buf.advance(len);
            let mut nbt = nbt;
            if data_version < crate::datafix::CURRENT_DATA_VERSION {
                crate::datafix::upgrade_block_entity(&mut nbt, data_version);
            }
            if let Some(x) = nbt.get_int("x")
                && let Some(y) = nbt.get_int("y")
                && let Some(z) = nbt.get_int("z")
            {
                block_entities.insert(BlockPos::new(x, y, z), nbt);
            }
        }

        let custom_data = if (flags & (1 << 4)) != 0 {
            if buf.remaining() < 4 {
                return Err(ChunkParsingError::ErrorDeserializingChunk(
                    "Unexpected EOF reading custom data length".into(),
                ));
            }
            let len = buf.get_u32() as usize;
            if buf.remaining() < len {
                return Err(ChunkParsingError::ErrorDeserializingChunk(
                    "Unexpected EOF reading custom data payload".into(),
                ));
            }
            let mut cursor = std::io::Cursor::new(&buf[..len]);
            let mut reader = pepo_nbt::deserializer::NbtReadHelperJava::new(&mut cursor);
            let nbt = pepo_nbt::Nbt::read_unnamed(&mut reader)
                .map_err(|e| ChunkParsingError::ErrorDeserializingChunk(e.to_string()))?
                .root_tag;
            buf.advance(len);
            nbt
        } else {
            NbtCompound::default()
        };

        if (flags & (1 << 5)) != 0 {
            let mut sections = Vec::with_capacity(section_count);
            for _ in 0..section_count {
                if !buf.has_remaining() {
                    return Err(ChunkParsingError::ErrorDeserializingChunk(
                        "Unexpected EOF reading block biomes".into(),
                    ));
                }
                match buf.get_u8() {
                    0 if buf.has_remaining() => {
                        sections.push(SectionBiomePalette::Homogeneous(buf.get_u8()));
                    }
                    1 if buf.remaining() >= 4096 => {
                        let cells = &buf[..4096];
                        sections.push(SectionBiomePalette::from_fn(|x, y, z| {
                            cells[(y * 16 + z) * 16 + x]
                        }));
                        buf.advance(4096);
                    }
                    _ => {
                        return Err(ChunkParsingError::ErrorDeserializingChunk(
                            "Invalid block biome section".into(),
                        ));
                    }
                }
            }
            section.set_block_biomes(sections.into_boxed_slice());
        }

        Ok(Self {
            section,
            heightmap: std::sync::Mutex::new(heightmaps),
            x: position.x,
            z: position.y,
            dirty: AtomicBool::new(false),
            block_ticks: ChunkTickScheduler::from_iter(block_ticks),
            fluid_ticks: ChunkTickScheduler::from_iter(fluid_ticks),
            pending_block_entities: std::sync::Mutex::new(block_entities),
            light_engine: std::sync::Mutex::new(light_engine),
            light_populated: AtomicBool::new(light_correct),
            status,
            blending_data: None,
            inhabited_time: AtomicU64::new(inhabited_time),
            custom_data: std::sync::Mutex::new(custom_data),
        })
    }

    /// Whether the start of `structure` in this chunk had `references >= 1` when the chunk was read from disk.
    #[must_use]
    pub fn has_referenced_start(&self, structure: pepo_data::structures::StructureKeys) -> bool {
        let name = format!("minecraft:{}", structure.to_name());
        self.get_custom_data(
            crate::chunk::save_context::REFERENCED_NAMESPACE,
            crate::chunk::save_context::REFERENCED_KEY,
        )
        .is_some_and(|tag| match tag {
            pepo_nbt::tag::NbtTag::List(list) => list.iter().any(
                |entry| matches!(entry, pepo_nbt::tag::NbtTag::String(s) if s.as_ref() == name),
            ),
            _ => false,
        })
    }

    pub fn set_custom_data(&self, namespace: &str, key: &str, value: pepo_nbt::tag::NbtTag) {
        let mut custom_data = self
            .custom_data
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);

        let mut namespace_data = custom_data
            .child_tags
            .remove(namespace)
            .and_then(|tag| match tag {
                pepo_nbt::tag::NbtTag::Compound(compound) => Some(compound),
                _ => None,
            })
            .unwrap_or_default();

        namespace_data.child_tags.insert(key.into(), value);
        custom_data.child_tags.insert(
            namespace.into(),
            pepo_nbt::tag::NbtTag::Compound(namespace_data),
        );
        self.dirty.store(true, Ordering::Relaxed);
    }

    pub fn get_custom_data(&self, namespace: &str, key: &str) -> Option<pepo_nbt::tag::NbtTag> {
        let custom_data = self
            .custom_data
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        custom_data
            .get(namespace)?
            .extract_compound()?
            .get(key)
            .cloned()
    }

    pub fn remove_custom_data(&self, namespace: &str, key: &str) {
        let mut custom_data = self
            .custom_data
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);

        let Some(pepo_nbt::tag::NbtTag::Compound(mut namespace_data)) =
            custom_data.child_tags.remove(namespace)
        else {
            return;
        };

        namespace_data.child_tags.remove(key);
        if !namespace_data.is_empty() {
            custom_data.child_tags.insert(
                namespace.into(),
                pepo_nbt::tag::NbtTag::Compound(namespace_data),
            );
        }
        self.dirty.store(true, Ordering::Relaxed);
    }

    pub fn has_custom_data(&self, namespace: &str, key: &str) -> bool {
        self.get_custom_data(namespace, key).is_some()
    }
}

impl PathFromLevelFolder for ChunkEntityData {
    #[inline]
    fn file_path(folder: &LevelFolder, file_name: &str) -> PathBuf {
        folder.entities_folder.join(file_name)
    }
}

impl Dirtiable for ChunkEntityData {
    #[inline]
    fn mark_dirty(&self, flag: bool) {
        self.dirty.store(flag, Ordering::Relaxed);
    }

    #[inline]
    fn is_dirty(&self) -> bool {
        self.dirty.load(Ordering::Relaxed)
    }
}

impl SingleChunkDataSerializer for ChunkEntityData {
    #[inline]
    fn from_bytes(bytes: &Bytes, pos: Vector2<i32>) -> Result<Self, ChunkReadingError> {
        Self::internal_from_bytes(bytes, pos).map_err(ChunkReadingError::ParsingError)
    }

    #[inline]
    fn to_bytes(&self) -> Result<Bytes, ChunkSerializingError> {
        Ok(self.internal_to_bytes())
    }

    #[inline]
    fn position(&self) -> (i32, i32) {
        (self.x, self.z)
    }
}

impl ChunkEntityData {
    fn internal_from_bytes(
        chunk_data: &[u8],
        position: Vector2<i32>,
    ) -> Result<Self, ChunkParsingError> {
        let is_named = chunk_data.len() >= 3
            && chunk_data[0] == 0x0a
            && chunk_data[1] == 0x00
            && chunk_data[2] == 0x00;
        let mut cursor = std::io::Cursor::new(chunk_data);
        let mut reader = pepo_nbt::deserializer::NbtReadHelperJava::new(
            pepo_nbt::deserializer::NbtStreamReader(&mut cursor),
        );
        let nbt = if is_named {
            pepo_nbt::Nbt::read(&mut reader)
        } else {
            pepo_nbt::Nbt::read_unnamed(&mut reader)
        }
        .map_err(|e| ChunkParsingError::ErrorDeserializingChunk(e.to_string()))?;

        let check = crate::datafix::check_chunk_version(
            nbt.get_int("DataVersion").unwrap_or(0),
            position.x,
            position.y,
            "an entity chunk",
        )
        .map_err(ChunkParsingError::UnsupportedDataVersion)?;
        let data_version = match check {
            crate::datafix::VersionCheck::Older(version) => {
                crate::datafix::warn_old_data(version, "entity chunks");
                Some(version)
            }
            crate::datafix::VersionCheck::Current => None,
        };

        let pos_array = match (nbt.get_int("Position-X"), nbt.get_int("Position-Z")) {
            (Some(x), Some(z)) => [x, z],
            _ => {
                if let Some(pepo_nbt::tag::NbtTag::IntArray(pos)) = nbt.get("Position") {
                    if pos.len() >= 2 {
                        [pos[0], pos[1]]
                    } else {
                        [0, 0]
                    }
                } else {
                    [0, 0]
                }
            }
        };

        if pos_array[0] != position.x || pos_array[1] != position.y {
            return Err(ChunkParsingError::ErrorDeserializingChunk(format!(
                "Expected data for entity chunk {},{} but got it for {},{}!",
                position.x, position.y, pos_array[0], pos_array[1],
            )));
        }

        let entities = match nbt.get("Entities") {
            Some(pepo_nbt::tag::NbtTag::List(list)) => list
                .iter()
                .filter_map(|t| match t {
                    pepo_nbt::tag::NbtTag::Compound(c) => {
                        let mut c = c.clone();
                        if let Some(version) = data_version {
                            crate::datafix::upgrade_entity(&mut c, version);
                        }
                        Some(c)
                    }
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        };

        Ok(Self {
            x: position.x,
            z: position.y,
            data: std::sync::Mutex::new(entities),
            live: AtomicBool::new(false),
            dirty: AtomicBool::new(false),
        })
    }

    fn internal_to_bytes(&self) -> Bytes {
        let mut root = NbtCompound::new();
        root.put_int("DataVersion", WORLD_DATA_VERSION);
        root.put(
            "Position",
            pepo_nbt::tag::NbtTag::IntArray(vec![self.x, self.z]),
        );
        let entities_tag: Vec<pepo_nbt::tag::NbtTag> = self
            .data
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .map(|c| pepo_nbt::tag::NbtTag::Compound(c.clone()))
            .collect();
        root.put_list("Entities", entities_tag);

        let nbt = pepo_nbt::Nbt::from(root);
        nbt.write()
    }
}

#[derive(Clone)]
pub struct ChunkSectionBiomes {
    pub(crate) data: Option<Box<[i64]>>,
    pub(crate) palette: Box<[u8]>,
}

#[derive(Clone)]
pub struct ChunkSectionBlockStates {
    pub(crate) data: Option<Box<[i64]>>,
    pub(crate) palette: Box<[BlockStateId]>,
}

#[derive(Debug, Clone)]
pub enum LightContainer {
    Empty(u8),
    Full(Box<[u8]>),
}

impl LightContainer {
    pub const DIM: usize = 16;
    pub const ARRAY_SIZE: usize = Self::DIM * Self::DIM * Self::DIM / 2;

    #[must_use]
    pub fn new_empty(default: u8) -> Self {
        assert!(default <= 15, "Default value must be between 0 and 15");
        Self::Empty(default)
    }

    #[must_use]
    pub fn new(data: Box<[u8]>) -> Self {
        assert!(
            data.len() == Self::ARRAY_SIZE,
            "Data length must be {}",
            Self::ARRAY_SIZE
        );
        Self::Full(data)
    }

    #[must_use]
    pub fn new_filled(default: u8) -> Self {
        assert!(default <= 15, "Default value must be between 0 and 15");
        let value = default << 4 | default;
        Self::Full([value; Self::ARRAY_SIZE].into())
    }

    #[must_use]
    pub const fn is_empty(&self) -> bool {
        matches!(self, Self::Empty(_))
    }

    #[inline]
    const fn index(x: usize, y: usize, z: usize) -> usize {
        y * 16 * 16 + z * 16 + x
    }

    #[inline]
    #[must_use]
    pub fn get(&self, x: usize, y: usize, z: usize) -> u8 {
        match self {
            Self::Full(data) => {
                let index = Self::index(x, y, z);
                (data[index >> 1] >> (4 * (index & 1))) & 0x0F
            }
            Self::Empty(default) => *default,
        }
    }

    #[inline]
    pub fn set(&mut self, x: usize, y: usize, z: usize, value: u8) {
        match self {
            Self::Full(data) => {
                let index = Self::index(x, y, z);
                let shift = 4 * (index & 1);
                let mask = 0x0F << shift;
                data[index >> 1] = (data[index >> 1] & !mask) | (value << shift);
            }
            Self::Empty(default) => {
                if value != *default {
                    *self = Self::new_filled(*default);
                    self.set(x, y, z, value);
                }
            }
        }
    }

    #[inline]
    pub fn set_column_y_range(
        &mut self,
        x: usize,
        z: usize,
        y_start: usize,
        y_end: usize,
        value: u8,
    ) {
        if y_start >= y_end {
            return;
        }
        match self {
            Self::Full(data) => {
                let shift = 4 * (x & 1);
                let mask = 0x0F << shift;
                let val = (value & 0x0F) << shift;
                let mut byte_idx = (y_start * 256 + z * 16 + x) >> 1;
                for _ in y_start..y_end {
                    data[byte_idx] = (data[byte_idx] & !mask) | val;
                    byte_idx += 128;
                }
            }
            Self::Empty(default) => {
                if value != *default {
                    *self = Self::new_filled(*default);
                    self.set_column_y_range(x, z, y_start, y_end, value);
                }
            }
        }
    }

    #[inline]
    pub fn fill(&mut self, value: u8) {
        *self = Self::new_filled(value);
    }

    /// Collapses a uniform array (every nibble equal) into `Empty(value)`, freeing its 2 KiB.
    pub fn compact(&mut self) {
        if let Self::Full(data) = self {
            let first = data[0];
            if (first & 0x0F) == (first >> 4) && data.iter().all(|b| *b == first) {
                *self = Self::Empty(first & 0x0F);
            }
        }
    }

    /// The packed nibble array as stored on disk / sent to clients; `None` when the whole section is 0.
    #[must_use]
    pub fn to_array(&self) -> Option<std::borrow::Cow<'_, [u8]>> {
        match self {
            Self::Full(data) => Some(std::borrow::Cow::Borrowed(data)),
            Self::Empty(0) => None,
            Self::Empty(v) => Some(std::borrow::Cow::Owned(vec![v << 4 | v; Self::ARRAY_SIZE])),
        }
    }
}

impl ChunkLight {
    /// Collapses uniform sections so a loaded chunk does not hold a 2 KiB array for every section of open sky.
    pub fn compact(&mut self) {
        for c in self.sky_light.iter_mut().chain(self.block_light.iter_mut()) {
            c.compact();
        }
    }
}

impl Default for LightContainer {
    fn default() -> Self {
        Self::new_empty(15)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pepo_data::Block;
    use pepo_nbt::compound::NbtCompound;
    use pepo_nbt::tag::NbtTag;

    fn test_section(y: i32, block: &str, with_biomes: bool) -> NbtCompound {
        let mut block_states = NbtCompound::new();
        let mut air = NbtCompound::new();
        air.put_string("Name", "minecraft:air".to_string());
        let mut solid = NbtCompound::new();
        solid.put_string("Name", block.to_string());
        block_states.put(
            "palette",
            NbtTag::List(vec![NbtTag::Compound(air), NbtTag::Compound(solid)]),
        );
        block_states.put("data", NbtTag::LongArray(vec![1; 256]));

        let mut section = NbtCompound::new();
        section.put_int("Y", y);
        section.put("block_states", NbtTag::Compound(block_states));
        if with_biomes {
            let mut biomes = NbtCompound::new();
            biomes.put(
                "palette",
                NbtTag::List(vec![NbtTag::String("minecraft:plains".into())]),
            );
            section.put("biomes", NbtTag::Compound(biomes));
        }
        section
    }

    fn test_chunk(sections: Vec<NbtCompound>) -> pepo_nbt::Nbt {
        let mut root = NbtCompound::new();
        root.put_int("DataVersion", 5023);
        root.put_int("xPos", 0);
        root.put_int("zPos", 0);
        root.put_string("Status", "minecraft:full".to_string());
        root.put(
            "sections",
            NbtTag::List(sections.into_iter().map(NbtTag::Compound).collect()),
        );
        pepo_nbt::Nbt::new(String::new(), root)
    }

    #[test]
    fn references_of_a_start_read_from_disk_survive_a_re_save() {
        use pepo_nbt::tag::NbtTag;
        // a chunk saved by vanilla with a used start (`references: 1`), loaded and written again with a context that
        // derives the same start with `references: 0` (the side file of this level does not know it)
        let mut start = NbtCompound::new();
        start.put_int("ChunkX", 4);
        start.put_int("ChunkZ", 5);
        start.put_int("references", 0);
        let mut starts = NbtCompound::new();
        starts.put_compound("minecraft:village_plains", start.clone());
        starts.put_compound("minecraft:mineshaft", start);
        let mut structures = NbtCompound::new();
        structures.put_compound("starts", starts);
        let merged =
            merge_referenced_starts(structures, vec!["minecraft:village_plains".to_owned()]);
        let starts = merged.get_compound("starts").unwrap();
        let references = |name: &str| starts.get_compound(name).unwrap().get_int("references");
        assert_eq!(references("minecraft:village_plains"), Some(1));
        assert_eq!(references("minecraft:mineshaft"), Some(0));
        let _ = NbtTag::End;
    }

    #[test]
    fn a_chunk_waiting_for_retrogen_is_read_as_finished() {
        use crate::chunk::ChunkData;
        use pepo_util::math::vector2::Vector2;

        for (key, status, target, expected) in [
            ("retrogen", "noise_biomes", "full", ChunkStatus::Full),
            ("below_zero_retrogen", "empty", "full", ChunkStatus::Full),
            (
                "retrogen",
                "noise_biomes",
                "terrain",
                ChunkStatus::NoiseBiomes,
            ),
        ] {
            let mut retrogen = NbtCompound::new();
            retrogen.put_string("target_status", format!("minecraft:{target}"));
            let mut chunk = test_chunk(vec![test_section(0, "minecraft:stone", true)]);
            chunk
                .root_tag
                .put_string("Status", format!("minecraft:{status}"));
            chunk.root_tag.put_compound(key, retrogen);
            let chunk = ChunkData::from_bytes(&chunk.write(), Vector2::new(0, 0)).expect("parses");
            assert_eq!(chunk.status, expected, "{key} {status} {target}");
        }
    }

    #[test]
    fn chunk_without_y_pos_uses_the_lowest_biome_section() {
        use crate::chunk::ChunkData;
        use pepo_util::math::vector2::Vector2;

        // The datafixer writes Y as an int, so the test must too.
        let bytes = test_chunk(vec![test_section(-4, "minecraft:stone", true)]).write();
        let chunk =
            ChunkData::from_bytes(&bytes, Vector2::new(0, 0)).expect("chunk without yPos parses");
        assert_eq!(
            chunk.section.get_block_absolute_y(0, -64, 0),
            Some(Block::STONE.default_state.id)
        );
    }

    #[test]
    fn chunk_with_int_y_sections_keeps_every_section() {
        use crate::chunk::ChunkData;
        use pepo_util::math::vector2::Vector2;

        let bytes = test_chunk(vec![
            test_section(-4, "minecraft:stone", true),
            test_section(0, "minecraft:dirt", true),
        ])
        .write();
        let chunk = ChunkData::from_bytes(&bytes, Vector2::new(0, 0)).expect("int Y chunk parses");
        assert_eq!(
            chunk.section.get_block_absolute_y(0, -64, 0),
            Some(Block::STONE.default_state.id)
        );
        assert_eq!(
            chunk.section.get_block_absolute_y(0, 0, 0),
            Some(Block::DIRT.default_state.id)
        );
    }

    #[test]
    fn chunk_with_mixed_numeric_y_tags_keeps_sections() {
        use crate::chunk::ChunkData;
        use pepo_util::math::vector2::Vector2;

        // What a real upgraded chunk looks like: the map's own sections store Y
        // as a byte, the datafixer writes ints. The int section must still land
        // at its own height instead of collapsing to Y = 0.
        let mut byte_section = test_section(-4, "minecraft:air", true);
        byte_section.put_byte("Y", -4);

        let bytes = test_chunk(vec![
            byte_section,
            test_section(0, "minecraft:stone", true),
            test_section(4, "minecraft:dirt", true),
        ])
        .write();
        let chunk =
            ChunkData::from_bytes(&bytes, Vector2::new(0, 0)).expect("mixed Y chunk parses");
        assert_eq!(
            chunk.section.get_block_absolute_y(0, 0, 0),
            Some(Block::STONE.default_state.id)
        );
        assert_eq!(
            chunk.section.get_block_absolute_y(0, 64, 0),
            Some(Block::DIRT.default_state.id)
        );
    }

    #[test]
    fn fallback_ignores_light_only_sections_below_zero() {
        use crate::chunk::ChunkData;
        use pepo_util::math::vector2::Vector2;

        // Old worlds keep a light grid at Y = -1 after the upgrade. It has no
        // biomes and must not decide where the chunk starts.
        let mut light_section = NbtCompound::new();
        light_section.put_byte("Y", -1);
        light_section.put(
            "BlockLight",
            NbtTag::ByteArray(vec![0x0Fi8; 2048].into_boxed_slice()),
        );

        let bytes = test_chunk(vec![
            light_section,
            test_section(0, "minecraft:stone", true),
        ])
        .write();
        let chunk =
            ChunkData::from_bytes(&bytes, Vector2::new(0, 0)).expect("light section ignored");
        assert_eq!(
            chunk.section.get_block_absolute_y(0, 0, 0),
            Some(Block::STONE.default_state.id)
        );
        assert_eq!(chunk.section.get_block_absolute_y(0, -1, 0), None);
    }

    #[test]
    fn fallback_never_goes_above_zero() {
        use crate::chunk::ChunkData;
        use pepo_util::math::vector2::Vector2;

        let bytes = test_chunk(vec![test_section(1, "minecraft:stone", true)]).write();
        let chunk = ChunkData::from_bytes(&bytes, Vector2::new(0, 0)).expect("caps at zero");
        // The only section sits at Y=1, so the cap has to bring the chunk down
        // to Y=0. Without the cap the chunk would start at Y=1 and a block at
        // Y=0 would be out of range.
        assert_eq!(
            chunk.section.get_block_absolute_y(0, 0, 0),
            Some(Block::AIR.default_state.id)
        );
        assert_eq!(
            chunk.section.get_block_absolute_y(0, 16, 0),
            Some(Block::STONE.default_state.id)
        );
    }

    #[test]
    fn chunk_without_y_pos_or_biomes_still_fails() {
        use crate::chunk::ChunkData;
        use pepo_util::math::vector2::Vector2;

        let mut light_section = NbtCompound::new();
        light_section.put_byte("Y", -1);
        light_section.put(
            "BlockLight",
            NbtTag::ByteArray(vec![0x0Fi8; 2048].into_boxed_slice()),
        );

        let bytes = test_chunk(vec![light_section]).write();
        let Err(error) = ChunkData::from_bytes(&bytes, Vector2::new(0, 0)) else {
            panic!("chunk without yPos and without biomes must fail");
        };
        assert!(format!("{error:?}").contains("Missing yPos"));
    }

    #[test]
    fn extract_u16_array_from_vanilla_compound_palette() {
        let mut entry1 = NbtCompound::new();
        entry1.put_string("Name", "minecraft:stone".to_string());

        let mut entry2 = NbtCompound::new();
        entry2.put_string("Name", "minecraft:repeater".to_string());
        let mut props = NbtCompound::new();
        props.put_string("facing", "north".to_string());
        props.put_string("delay", "2".to_string());
        props.put_string("locked", "false".to_string());
        props.put_string("powered", "false".to_string());
        entry2.put_compound("Properties", props);

        let list_tag = NbtTag::List(vec![NbtTag::Compound(entry1), NbtTag::Compound(entry2)]);
        let result = extract_u16_array(&list_tag).expect("should extract palette");

        assert_eq!(result.len(), 2);
        assert_eq!(result[0], Block::STONE.default_state.id);

        let repeater_state = Block::REPEATER
            .from_properties(&[
                pepo_data::Property::Facing(pepo_data::block_properties::Facing::North),
                pepo_data::Property::Delay(2),
                pepo_data::Property::Locked(false),
                pepo_data::Property::Powered(false),
            ])
            .to_state_id(&Block::REPEATER);
        assert_eq!(result[1], repeater_state);
    }

    #[test]
    fn extract_u8_array_from_vanilla_string_palette() {
        let list_tag = NbtTag::List(vec![
            NbtTag::String("minecraft:plains".to_string().into()),
            NbtTag::String("minecraft:the_void".to_string().into()),
        ]);
        let result = extract_u8_array(&list_tag).expect("should extract biome palette");

        assert_eq!(result.len(), 2);
        assert_eq!(
            result[0],
            pepo_data::biome::Biome::from_name("plains").unwrap().id
        );
        assert_eq!(
            result[1],
            pepo_data::biome::Biome::from_name("the_void").unwrap().id
        );
    }

    fn chunk_with_ticks() -> crate::chunk::ChunkData {
        use crate::chunk::ChunkData;
        use crate::tick::{ScheduledTick, TickPriority};

        let bytes = test_chunk(vec![test_section(0, "minecraft:stone", true)]).write();
        let chunk = ChunkData::from_bytes(&bytes, Vector2::new(0, 0)).expect("chunk parses");
        for (delay, x) in [(5u32, 1), (4000, 2)] {
            chunk.block_ticks.schedule_tick(
                &ScheduledTick {
                    delay,
                    priority: TickPriority::Normal,
                    position: BlockPos::new(x, 3, 4),
                    value: &Block::STONE,
                },
                0,
            );
        }
        chunk.fluid_ticks.schedule_tick(
            &ScheduledTick {
                delay: 70_000,
                priority: TickPriority::High,
                position: BlockPos::new(5, 6, 7),
                value: &Fluid::WATER,
            },
            0,
        );
        chunk
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "the signature matches its siblings"
    )]
    fn tick_summary<T: std::hash::Hash + Eq>(
        ticks: Vec<crate::tick::ScheduledTick<&T>>,
    ) -> Vec<(u32, i32, i32, i32)> {
        ticks
            .iter()
            .map(|t| (t.delay, t.position.0.x, t.position.0.y, t.position.0.z))
            .collect()
    }

    #[test]
    fn pump_chunk_v2_round_trips_long_tick_delays() {
        use crate::chunk::ChunkData;

        let chunk = chunk_with_ticks();
        let bytes = chunk.internal_to_pump_bytes();
        assert_eq!(bytes[4], 2, "writer emits pump chunk version 2");
        let loaded = ChunkData::internal_from_pump_bytes(&bytes, Vector2::new(0, 0))
            .expect("v2 pump chunk loads");
        assert_eq!(
            tick_summary(loaded.block_ticks.to_vec()),
            vec![(5, 1, 3, 4), (4000, 2, 3, 4)]
        );
        assert_eq!(
            tick_summary(loaded.fluid_ticks.to_vec()),
            vec![(70_000, 5, 6, 7)]
        );
    }

    #[test]
    fn pump_chunk_v1_with_u8_tick_delays_still_loads() {
        use crate::chunk::ChunkData;

        // a v1 chunk only differs in the tick records (u8 delay), so rewrite the v2 records of a short-delay chunk
        let bytes = test_chunk(vec![test_section(0, "minecraft:stone", true)]).write();
        let chunk = ChunkData::from_bytes(&bytes, Vector2::new(0, 0)).expect("chunk parses");
        chunk.block_ticks.schedule_tick(
            &crate::tick::ScheduledTick {
                delay: 7,
                priority: crate::tick::TickPriority::Normal,
                position: BlockPos::new(1, 2, 3),
                value: &Block::STONE,
            },
            0,
        );
        let v2 = chunk.internal_to_pump_bytes().to_vec();
        // block tick count (1) + position (1, 2, 3) + delay u32 (7)
        let mut needle = Vec::new();
        for v in [1u32, 1, 2, 3, 7] {
            needle.extend_from_slice(&v.to_be_bytes());
        }
        let at = v2
            .windows(needle.len())
            .position(|w| w == needle.as_slice())
            .expect("tick record found");
        let delay_at = at + 16;
        let mut v1 = v2[..delay_at].to_vec();
        v1.push(7);
        v1.extend_from_slice(&v2[delay_at + 4..]);
        v1[4] = 1;
        let loaded = ChunkData::internal_from_pump_bytes(&v1, Vector2::new(0, 0))
            .expect("v1 pump chunk loads");
        assert_eq!(
            tick_summary(loaded.block_ticks.to_vec()),
            vec![(7, 1, 2, 3)]
        );
        assert_eq!(
            loaded.section.get_block_absolute_y(0, 0, 0),
            Some(Block::STONE.default_state.id)
        );
    }

    #[test]
    fn chunk_of_an_unsupported_version_is_an_error() {
        use crate::chunk::{ChunkData, ChunkEntityData};
        use pepo_util::math::vector2::Vector2;

        for version in [None, Some(100), Some(i32::MAX)] {
            let mut nbt = test_chunk(vec![test_section(-4, "minecraft:stone", true)]);
            let mut entities = NbtCompound::new();
            entities.put("Position", NbtTag::IntArray(vec![0, 0]));
            match version {
                Some(version) => {
                    nbt.root_tag.put_int("DataVersion", version);
                    entities.put_int("DataVersion", version);
                }
                None => {
                    nbt.root_tag.child_tags.remove("DataVersion");
                }
            }
            assert!(ChunkData::from_bytes(&nbt.write(), Vector2::new(0, 0)).is_err());
            let entities = pepo_nbt::Nbt::new(String::new(), entities).write();
            assert!(ChunkEntityData::from_bytes(&entities, Vector2::new(0, 0)).is_err());
        }
    }

    #[test]
    fn pump_chunk_with_a_block_entity_at_every_position_round_trips() {
        use crate::chunk::ChunkData;

        let bytes = test_chunk(vec![test_section(0, "minecraft:stone", true)]).write();
        let chunk = ChunkData::from_bytes(&bytes, Vector2::new(0, 0)).expect("chunk parses");
        {
            let mut block_entities = chunk.pending_block_entities.lock().unwrap();
            for y in -64..320 {
                for z in 0..16 {
                    for x in 0..16 {
                        let mut nbt = NbtCompound::new();
                        nbt.put_string("id", "minecraft:chest".to_string());
                        nbt.put_int("x", x);
                        nbt.put_int("y", y);
                        nbt.put_int("z", z);
                        block_entities.insert(BlockPos::new(x, y, z), nbt);
                    }
                }
            }
        }
        let saved = chunk.internal_to_pump_bytes();
        let loaded = ChunkData::internal_from_pump_bytes(&saved, Vector2::new(0, 0))
            .expect("every chunk that is written loads");
        assert_eq!(
            loaded.pending_block_entities.lock().unwrap().len(),
            384 * 256
        );
    }
}
