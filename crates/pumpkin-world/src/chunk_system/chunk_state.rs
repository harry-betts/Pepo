use crate::chunk::{
    ChunkData, ChunkHeightmapType, ChunkHeightmaps, ChunkLight, ChunkSections,
    palette::{BiomePalette, BlockPalette},
};
use crate::generation::biome_coords;
use crate::tick::scheduler::ChunkTickScheduler;
use pumpkin_config::lighting::LightingEngineConfig;
use pumpkin_data::BlockStateId;
use pumpkin_data::dimension::Dimension;
use rustc_hash::FxHashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64};

use crate::ProtoChunk;
use crate::level::SyncChunk;

use pumpkin_data::chunk::ChunkStatus;
use pumpkin_nbt::compound::NbtCompound;
use std::sync::Mutex;

#[repr(u8)]
#[derive(Debug, Copy, Clone, Eq, Ord, PartialEq, PartialOrd)]
pub enum StagedChunkEnum {
    None,
    /// Initial empty chunk, ready for biome population
    Empty = 1, // EMPTY STRUCTURE_STARTS STRUCTURE_REFERENCES
    /// Chunk with biomes populated, ready for noise generation
    Biomes,
    StructureStart,
    StructureReferences,
    /// Chunk with terrain noise generated, ready for surface building
    Noise,
    /// Chunk with surface built, ready for carvers
    Surface,
    /// Chunk with carvers applied, ready for features and structures
    Carvers,
    /// The features and structure pieces of the chunk were run against the carved (pre-decoration) 3x3 area and
    /// recorded as a [`Decoration`](crate::generation::decoration::Decoration); the chunk's own blocks are unchanged
    Decorate,
    /// The features were run a second time, now on the carved area plus the first-pass writes of the neighbours that
    /// come before the chunk in the fixed order (so a feature sees the trees and ore veins an earlier chunk placed, as
    /// in vanilla's sequential order); the chunk's own blocks are still unchanged
    Refine,
    /// Chunk with the decorations of the 3x3 area applied (features and structures), ready for lighting
    Features, // FEATURES
    /// Chunk with lighting calculated, ready for spawning
    Lighting, // INITIALIZE LIGHT
    /// Chunk with mobs spawned, ready for finalization
    Spawn, // SPAWN
    /// Fully generated chunk
    Full,
}

#[expect(clippy::fallible_impl_from)]
impl From<u8> for StagedChunkEnum {
    fn from(v: u8) -> Self {
        match v {
            1 => Self::Empty,
            2 => Self::Biomes,
            3 => Self::StructureStart,
            4 => Self::StructureReferences,
            5 => Self::Noise,
            6 => Self::Surface,
            7 => Self::Carvers,
            8 => Self::Decorate,
            9 => Self::Refine,
            10 => Self::Features,
            11 => Self::Lighting,
            12 => Self::Spawn,
            13 => Self::Full,
            _ => panic!(),
        }
    }
}

impl StagedChunkEnum {
    /// The stage a chunk file names for a chunk whose status is `terrain`: only the stages that are saved this way
    /// (see `Chunk::upgrade_to_level_chunk`) are taken from a file.
    #[must_use]
    pub const fn saved_terrain_stage(byte: i8) -> Option<Self> {
        match byte {
            7 => Some(Self::Carvers),
            8 => Some(Self::Decorate),
            9 => Some(Self::Refine),
            _ => None,
        }
    }
}

impl From<ChunkStatus> for StagedChunkEnum {
    fn from(status: ChunkStatus) -> Self {
        match status {
            ChunkStatus::Empty => Self::Empty,
            ChunkStatus::StructureStarts => Self::StructureStart,
            ChunkStatus::StructureReferences | ChunkStatus::NoiseBiomes => {
                Self::StructureReferences
            }
            ChunkStatus::Biomes => Self::Biomes,
            ChunkStatus::Terrain => Self::Noise,
            ChunkStatus::Features => Self::Features,
            ChunkStatus::InitializeLight | ChunkStatus::Light => Self::Lighting,
            ChunkStatus::Spawn => Self::Spawn,
            ChunkStatus::Full => Self::Full,
        }
    }
}

#[expect(clippy::fallible_impl_from)]
impl From<StagedChunkEnum> for ChunkStatus {
    fn from(status: StagedChunkEnum) -> Self {
        match status {
            StagedChunkEnum::Empty => Self::Empty,
            StagedChunkEnum::StructureStart => Self::StructureStarts,
            StagedChunkEnum::StructureReferences => Self::StructureReferences,
            StagedChunkEnum::Biomes => Self::Biomes,
            StagedChunkEnum::Noise
            | StagedChunkEnum::Surface
            | StagedChunkEnum::Carvers
            | StagedChunkEnum::Decorate
            | StagedChunkEnum::Refine => Self::Terrain,
            StagedChunkEnum::Features => Self::Features,
            StagedChunkEnum::Lighting => Self::Light,
            StagedChunkEnum::Spawn => Self::Spawn,
            StagedChunkEnum::Full => Self::Full,
            StagedChunkEnum::None => panic!(),
        }
    }
}

impl StagedChunkEnum {
    #[must_use]
    pub const fn level_to_stage(level: i8) -> Self {
        if level <= 43 {
            Self::Full
        } else if level <= 44 {
            Self::Spawn
        } else if level <= 45 {
            Self::Lighting
        } else if level <= 46 {
            Self::Features
        } else if level <= 47 {
            Self::Refine
        } else if level <= 48 {
            Self::Decorate
        } else if level <= 49 {
            Self::Carvers
        } else if level <= 50 {
            Self::Surface
        } else {
            Self::None
        }
    }

    /// Total number of state values (0 = None … 11 = Full).
    pub const COUNT: usize = Self::Full as usize + 1;
    pub const FULL_DEPENDENCIES: &'static [Self] = &[
        Self::Full,
        Self::Spawn,
        Self::Lighting,
        Self::Features,
        Self::Refine,
        Self::Decorate,
        Self::Carvers,
        Self::Biomes,
    ];
    pub const FULL_RADIUS: i32 = 7;
    #[must_use]
    pub const fn get_direct_radius(self) -> i32 {
        // self exclude
        match self {
            Self::Surface
            | Self::Decorate
            | Self::Refine
            | Self::Features
            | Self::Lighting
            | Self::Spawn
            | Self::Full => 1,
            _ => 0,
        }
    }
    #[must_use]
    pub const fn get_read_radius(self) -> i32 {
        match self {
            Self::Surface | Self::Decorate | Self::Refine | Self::Full => 1,
            _ => self.get_write_radius(),
        }
    }
    #[must_use]
    pub const fn get_write_radius(self) -> i32 {
        // self exclude
        match self {
            Self::Lighting | Self::Spawn => 1,
            _ => 0,
        }
    }
    #[must_use]
    pub const fn get_direct_dependencies(self) -> &'static [Self] {
        match self {
            // In vanilla StructureStart is first, but since it needs the biome in Vanilla it gets computed in StructureStart and
            // the Biome Step, this should be more efficient
            Self::Biomes => &[Self::Empty],
            Self::StructureStart => &[Self::Biomes],
            Self::StructureReferences => &[
                Self::StructureStart,
                Self::StructureStart,
                Self::StructureStart,
                Self::StructureStart,
                Self::StructureStart,
                Self::StructureStart,
                Self::StructureStart,
                Self::StructureStart,
                Self::StructureStart,
            ],
            Self::Noise => &[Self::StructureReferences],
            Self::Surface => &[Self::Noise, Self::Biomes],
            Self::Carvers => &[Self::Surface],
            Self::Decorate => &[Self::Carvers, Self::Carvers],
            Self::Refine => &[Self::Decorate, Self::Decorate],
            Self::Features => &[Self::Refine, Self::Refine],
            Self::Lighting => &[Self::Features, Self::Features],
            Self::Spawn => &[Self::Lighting, Self::Lighting],
            Self::Full => &[Self::Spawn, Self::Spawn],
            _ => panic!(),
        }
    }
}

pub enum Chunk {
    Level(SyncChunk),
    Proto(Box<ProtoChunk>),
}

impl Chunk {
    #[must_use]
    pub fn get_stage_id(&self) -> u8 {
        match self {
            Self::Proto(data) => data.stage_id(),
            Self::Level(_) => StagedChunkEnum::Full as u8,
        }
    }
    pub fn get_proto_chunk_mut(&mut self) -> &mut ProtoChunk {
        match self {
            Self::Level(_) => panic!("chunk isn't a ProtoChunk"),
            Self::Proto(chunk) => chunk,
        }
    }
    #[must_use]
    pub fn get_proto_chunk(&self) -> &ProtoChunk {
        match self {
            Self::Level(_) => panic!("chunk isn't a ProtoChunk"),
            Self::Proto(chunk) => chunk,
        }
    }

    fn build_level_sections(proto_chunk: &ProtoChunk, dimension: &Dimension) -> ChunkSections {
        let total_sections = dimension.height as usize / BlockPalette::SIZE;
        let biome_min_y = biome_coords::from_block(dimension.min_y);
        let block_sections = (0..total_sections)
            .map(|section_index| {
                if section_index * BlockPalette::VOLUME
                    >= proto_chunk.flat_block_map.populated_len()
                {
                    return BlockPalette::Homogeneous(BlockStateId::AIR);
                }
                BlockPalette::from_fn(|x, y, z| {
                    let y = section_index * BlockPalette::SIZE + y;
                    proto_chunk.get_block_state_raw(x as i32, y as i32, z as i32)
                })
            })
            .collect::<Vec<_>>()
            .into_boxed_slice();
        let biome_sections = (0..total_sections)
            .map(|section_index| {
                BiomePalette::from_fn_xyz_insertion(|x, y, z| {
                    let y = section_index * BiomePalette::SIZE + y;
                    proto_chunk.get_biome_id(x as i32, biome_min_y + y as i32, z as i32)
                })
            })
            .collect::<Vec<_>>()
            .into_boxed_slice();

        ChunkSections::from_palettes(block_sections, biome_sections, dimension.min_y)
    }

    fn build_level_heightmaps(proto_chunk: &ProtoChunk, min_y: i32) -> ChunkHeightmaps {
        let mut heightmaps = ChunkHeightmaps::default();
        for x in 0..16 {
            for z in 0..16 {
                let source_index = x * 16 + z;
                for (heightmap_type, height) in [
                    (
                        ChunkHeightmapType::WorldSurface,
                        proto_chunk.flat_surface_height_map[source_index],
                    ),
                    (
                        ChunkHeightmapType::MotionBlocking,
                        proto_chunk.flat_motion_blocking_height_map[source_index],
                    ),
                    (
                        ChunkHeightmapType::MotionBlockingNoLeaves,
                        proto_chunk.flat_motion_blocking_no_leaves_height_map[source_index],
                    ),
                ] {
                    heightmaps.set(heightmap_type, x as i32, z as i32, i32::from(height), min_y);
                }
            }
        }
        heightmaps
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one flat sequence that follows vanilla's source"
    )]
    pub fn upgrade_to_level_chunk(
        &mut self,
        dimension: &Dimension,
        lighting_config: &LightingEngineConfig,
    ) {
        // Take ownership of the ProtoChunk by temporarily replacing with a dummy value
        // This allows us to move the light data instead of cloning it
        let proto_chunk_box = match std::mem::replace(
            self,
            Self::Level(Arc::new(ChunkData {
                section: ChunkSections::new(0, 0),
                heightmap: Mutex::default(),
                x: 0,
                z: 0,
                block_ticks: ChunkTickScheduler::default(),
                fluid_ticks: ChunkTickScheduler::default(),
                pending_block_entities: Mutex::default(),
                light_engine: Mutex::new(ChunkLight::default()),
                light_populated: AtomicBool::new(false),
                status: ChunkStatus::Empty,
                blending_data: None,
                dirty: AtomicBool::new(false),
                inhabited_time: AtomicU64::new(0),
                custom_data: Mutex::new(NbtCompound::new()),
            })),
        ) {
            Self::Proto(proto) => proto,
            Self::Level(_) => panic!("Cannot upgrade a Level chunk"),
        };

        let mut proto_chunk = *proto_chunk_box;

        if let Some(chunk) = proto_chunk.relight_of.take() {
            if proto_chunk.stage >= StagedChunkEnum::Lighting
                && *lighting_config == LightingEngineConfig::Default
            {
                let mut light = proto_chunk.light;
                light.compact();
                *chunk
                    .light_engine
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = light;
                chunk
                    .light_populated
                    .store(true, std::sync::atomic::Ordering::Relaxed);
                chunk
                    .dirty
                    .store(true, std::sync::atomic::Ordering::Relaxed);
            }
            *self = Self::Level(chunk);
            return;
        }
        let spawn_structures =
            crate::generation::structure::spawn_overrides::collect_spawn_structures(&proto_chunk);
        let start_snapshots =
            crate::generation::structure::piece_nbt::collect_start_snapshots(&proto_chunk);
        let sections = Self::build_level_sections(&proto_chunk, dimension);
        let heightmaps = Self::build_level_heightmaps(&proto_chunk, dimension.min_y);

        // Convert pending block entities from structure generation to actual block entities. Vanilla
        // `LevelChunk.setBlockState` removes a block entity when its block is replaced by one that holds none, so
        // an entity whose block a later feature overwrote is not saved (vanilla logs "Invalid block entity" for it).
        let mut pending_block_entities = FxHashMap::default();
        for nbt in std::mem::take(&mut proto_chunk.pending_block_entities) {
            if let Some(x) = nbt.get_int("x")
                && let Some(y) = nbt.get_int("y")
                && let Some(z) = nbt.get_int("z")
            {
                let state = proto_chunk
                    .get_block_state(&pumpkin_util::math::vector3::Vector3::new(x, y, z));
                if pumpkin_data::BlockState::from_id(state).block_entity_type == u16::MAX {
                    continue;
                }
                pending_block_entities
                    .insert(pumpkin_util::math::position::BlockPos::new(x, y, z), nbt);
            }
        }

        // Move the light data instead of cloning it
        // By taking ownership of proto_chunk, we can move the light data directly
        // This prevents keeping duplicate lighting data in memory
        let mut light_data = proto_chunk.light;
        light_data.compact();

        // Only mark lit if past the lighting stage, and the lighting config is "default" ("full" and "dark" modes skip proper lighting)
        let is_lit = proto_chunk.stage >= StagedChunkEnum::Lighting
            && *lighting_config == LightingEngineConfig::Default;

        let chunk = ChunkData {
            light_engine: Mutex::new(light_data),
            light_populated: AtomicBool::new(is_lit),
            section: sections,
            heightmap: Mutex::new(heightmaps),
            x: proto_chunk.x,
            z: proto_chunk.z,
            dirty: AtomicBool::new(true),
            block_ticks: ChunkTickScheduler::from_iter(proto_chunk.block_ticks),
            fluid_ticks: ChunkTickScheduler::from_iter(proto_chunk.fluid_ticks),
            pending_block_entities: Mutex::new(pending_block_entities),
            status: proto_chunk.stage.into(),
            blending_data: proto_chunk.blending_data,
            inhabited_time: AtomicU64::new(0),
            custom_data: Mutex::new(NbtCompound::new()),
        };
        chunk.set_post_processing(&proto_chunk.post_processing);
        if proto_chunk.pending_mob_spawn {
            chunk.set_custom_data(
                crate::chunk::PENDING_MOB_SPAWN_NAMESPACE,
                crate::chunk::PENDING_MOB_SPAWN_KEY,
                pumpkin_nbt::tag::NbtTag::Byte(1),
            );
        }
        if matches!(
            proto_chunk.stage,
            StagedChunkEnum::Carvers | StagedChunkEnum::Decorate | StagedChunkEnum::Refine
        ) {
            // the file status only says `terrain`: which of the stages that share it the chunk was at
            chunk.set_custom_data(
                crate::generation::decoration::SAVE_NAMESPACE,
                crate::generation::decoration::TERRAIN_STAGE_KEY,
                pumpkin_nbt::tag::NbtTag::Byte(proto_chunk.stage as u8 as i8),
            );
        }
        if let Some(decoration) = &proto_chunk.decoration_spill {
            let saved = decoration.to_nbt();
            chunk.set_custom_data(
                crate::generation::decoration::SAVE_NAMESPACE,
                crate::generation::decoration::SAVE_KEY,
                pumpkin_nbt::tag::NbtTag::Compound(saved),
            );
        }
        if let Some(tag) = start_snapshots {
            chunk.set_custom_data(
                crate::generation::structure::piece_nbt::NAMESPACE,
                crate::generation::structure::piece_nbt::KEY,
                tag,
            );
        }
        if let Some(tag) = spawn_structures {
            chunk.set_custom_data(
                crate::generation::structure::spawn_overrides::NAMESPACE,
                crate::generation::structure::spawn_overrides::KEY,
                tag,
            );
        }

        *self = Self::Level(Arc::new(chunk));
    }
}

#[cfg(test)]
mod tests {
    use super::StagedChunkEnum;

    /// A finished chunk keeps its exact noise cells through the chunk file: the zoomed block biomes it also holds
    /// cannot give them back.
    #[test]
    fn a_finished_chunk_keeps_its_noise_cells_in_the_file() {
        use super::Chunk;
        use crate::chunk::palette::SectionBiomePalette;
        use crate::generation::get_world_gen;
        use pumpkin_config::lighting::LightingEngineConfig;
        use pumpkin_data::dimension::Dimension;
        use pumpkin_util::math::vector2::Vector2;
        use pumpkin_util::world_seed::Seed;

        let world_gen = get_world_gen(
            Seed(1),
            Dimension::OVERWORLD,
            false,
            Vec::new(),
            String::new(),
        );
        let mut proto = crate::ProtoChunk::new(3, 4, &world_gen);
        let mut state = 0x9E37_79B9_7F4A_7C15u64;
        for cell in &mut proto.flat_biome_map {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            *cell = if state.is_multiple_of(5) {
                (state >> 9) as u8 % 7
            } else {
                1
            };
        }
        let expected = proto.flat_biome_map.clone();
        let height_quarts = usize::from(proto.height()) >> 2;
        let bottom_quart = i32::from(proto.bottom_y()) >> 2;
        proto.stage = StagedChunkEnum::Full;
        let mut chunk = Chunk::Proto(Box::new(proto));
        chunk.upgrade_to_level_chunk(&Dimension::OVERWORLD, &LightingEngineConfig::Default);
        let Chunk::Level(data) = chunk else {
            unreachable!()
        };
        // block resolution biomes that are not just the cells repeated
        let sections: Vec<SectionBiomePalette> = data
            .section
            .biome_sections
            .read()
            .unwrap()
            .iter()
            .enumerate()
            .map(|(i, cells)| {
                let mut zoomed = SectionBiomePalette::upsample(cells);
                zoomed.set(1, 1 + i % 3, 2, 9);
                zoomed
            })
            .collect();
        data.section.set_block_biomes(sections.into_boxed_slice());

        let bytes = data.internal_to_bytes();
        let loaded = crate::chunk::ChunkData::internal_from_bytes(&bytes, Vector2::new(3, 4))
            .expect("chunk reads back");
        for x in 0..4 {
            for y in 0..height_quarts {
                for z in 0..4 {
                    let got = loaded
                        .section
                        .get_rough_biome_absolute_y(x << 2, (bottom_quart + y as i32) << 2, z << 2)
                        .unwrap();
                    assert_eq!(
                        got,
                        expected[height_quarts * 4 * x + 4 * y + z],
                        "cell {x} {y} {z}"
                    );
                }
            }
        }
        assert!(
            loaded.section.has_block_biomes(),
            "the zoomed biomes are read back too"
        );
        assert_eq!(
            loaded
                .section
                .get_block_biome_absolute_y(1, i32::from(data.section.min_y as i16), 2),
            data.section
                .get_block_biome_absolute_y(1, i32::from(data.section.min_y as i16), 2)
        );
    }

    /// The noise cells of a finished chunk are those of the chunk it was made from, whatever the biome mix.
    #[test]
    fn upgrading_keeps_every_noise_cell() {
        use super::Chunk;
        use crate::generation::get_world_gen;
        use pumpkin_config::lighting::LightingEngineConfig;
        use pumpkin_data::dimension::Dimension;
        use pumpkin_util::world_seed::Seed;

        let world_gen = get_world_gen(
            Seed(1),
            Dimension::OVERWORLD,
            false,
            Vec::new(),
            String::new(),
        );
        let mut state = 0x2545_F491_4F6C_DD1Du64;
        for trial in 0..60 {
            let mut proto = crate::ProtoChunk::new(trial, -trial, &world_gen);
            let distinct = 2 + (trial as u64 % 9);
            for cell in &mut proto.flat_biome_map {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                // mostly runs of one biome with a few others mixed in, like real terrain
                *cell = if state.is_multiple_of(11) {
                    (state >> 8) as u8 % distinct as u8
                } else {
                    (trial % 5) as u8
                };
            }
            let expected = proto.flat_biome_map.clone();
            let bottom_quart = i32::from(proto.bottom_y()) >> 2;
            let height_quarts = usize::from(proto.height()) >> 2;
            let mut chunk = Chunk::Proto(Box::new(proto));
            chunk.upgrade_to_level_chunk(&Dimension::OVERWORLD, &LightingEngineConfig::Default);
            let Chunk::Level(data) = chunk else {
                unreachable!()
            };
            for x in 0..4 {
                for y in 0..height_quarts {
                    for z in 0..4 {
                        let got = data
                            .section
                            .get_rough_biome_absolute_y(
                                x << 2,
                                (bottom_quart + y as i32) << 2,
                                z << 2,
                            )
                            .unwrap();
                        assert_eq!(
                            got,
                            expected[height_quarts * 4 * x + 4 * y + z],
                            "trial {trial} cell {x} {y} {z}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn surface_reads_neighbor_biomes_without_owning_neighbors() {
        assert_eq!(StagedChunkEnum::Surface.get_direct_radius(), 1);
        assert_eq!(StagedChunkEnum::Surface.get_read_radius(), 1);
        assert_eq!(StagedChunkEnum::Surface.get_write_radius(), 0);
        assert_eq!(
            StagedChunkEnum::Surface.get_direct_dependencies(),
            &[StagedChunkEnum::Noise, StagedChunkEnum::Biomes]
        );
    }
}
