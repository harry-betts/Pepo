use crate::command::argument_types::client_parsed::{ClientParsed, EnumNameArgumentType};
use pepo_data::noise_settings::NoiseSettings;
use pepo_data::placed_feature::PlacedFeature as PlacedFeatureKey;
use pepo_data::structures::{Structure, StructureKeys, StructureType};
use pepo_data::translation;
use pepo_data::{Block, BlockStateId, Mirror, Rotation};
use pepo_util::identifier::Identifier;
use pepo_util::math::block_box::BlockBox;
use pepo_util::math::position::BlockPos;
use pepo_util::math::vector3::Vector3;
use pepo_util::random::hash_block_pos;
use pepo_util::text::TextComponent;
use pepo_world::generation::proto_chunk::ProtoChunk;
use pepo_world::world::{BlockAccessor, WorldPortalExt};

use crate::command::argument_builder::{ArgumentBuilder, argument, command, literal};
use crate::command::argument_types::argument_type::JavaClientArgumentType;
use crate::command::argument_types::coordinates::block_pos::BlockPosArgumentType;
use crate::command::argument_types::core::integer::IntegerArgumentType;
use crate::command::argument_types::identifier::IdentifierArgumentType;
use crate::command::argument_types::registry_id::RegistryIdArgumentType;
use crate::command::argument_types::template::TemplateNameArgumentType;
use crate::command::context::command_context::CommandContext;
use crate::command::errors::error_types::CommandErrorType;
use crate::command::node::dispatcher::CommandDispatcher;
use crate::command::node::{CommandExecutor, CommandExecutorResult};
use crate::world::block_placer::WorldBlockPlacer;
use pepo_world::generation::feature::configured_features::configured_feature;
use pepo_world::generation::structure::structures::StructureGeneratorContext;
use pepo_world::generation::structure::structures::jigsaw::{
    PoolElementStructurePiece, place_pool_element_templates, pool_element_template_entities,
};
use pepo_world::generation::structure::structures::jigsaw_placement::{
    DimensionPadding, JigsawPlacement, LiquidSettings, MaxDistance, PoolAliasLookup,
};
use pepo_world::generation::structure::template::BlockPlacer;

use pepo_util::PermissionLvl;
use pepo_util::permission::{Permission, PermissionDefault, PermissionRegistry};
use pepo_util::random::RandomGenerator;
use pepo_util::random::legacy_rand::LegacyRand;

const DESCRIPTION: &str = "Places a structure template in the world.";
const PERMISSION: &str = "minecraft:command.place";

static TEMPLATE_NOT_FOUND: CommandErrorType<1> = CommandErrorType::new(
    translation::java::COMMANDS_PLACE_TEMPLATE_INVALID,
    "commands.place.template.invalid",
);
static JIGSAW_INVALID: CommandErrorType<1> = CommandErrorType::new(
    translation::java::COMMANDS_PLACE_JIGSAW_INVALID,
    "commands.place.jigsaw.invalid",
);
static JIGSAW_FAILED: CommandErrorType<1> = CommandErrorType::new(
    translation::java::COMMANDS_PLACE_JIGSAW_FAILED,
    "commands.place.jigsaw.failed",
);
static STRUCTURE_INVALID: CommandErrorType<1> = CommandErrorType::new(
    translation::java::COMMANDS_PLACE_STRUCTURE_INVALID,
    "commands.place.structure.invalid",
);
static STRUCTURE_FAILED: CommandErrorType<0> = CommandErrorType::new(
    translation::java::COMMANDS_PLACE_STRUCTURE_FAILED,
    "commands.place.structure.failed",
);
static NOT_LOADED_ERROR: CommandErrorType<0> = CommandErrorType::new(
    translation::java::ARGUMENT_POS_UNLOADED,
    translation::java::ARGUMENT_POS_UNLOADED,
);
static FEATURE_INVALID: CommandErrorType<1> = CommandErrorType::new(
    translation::java::COMMANDS_PLACE_FEATURE_INVALID,
    "commands.place.feature.invalid",
);

static FEATURE_FAILED: CommandErrorType<1> = CommandErrorType::new(
    translation::java::COMMANDS_PLACE_FEATURE_FAILED,
    "commands.place.feature.failed",
);

/// The optional position argument (which has to be loaded), else the block of the source.
fn position_argument(
    context: &CommandContext,
    name: &str,
) -> Result<BlockPos, crate::command::errors::command_syntax_error::CommandSyntaxError> {
    if context.arguments.contains_key(name) {
        return BlockPosArgumentType::get_loaded_block_pos(context, name);
    }
    let p = context.source.position;
    Ok(BlockPos::new(
        p.x.floor() as i32,
        p.y.floor() as i32,
        p.z.floor() as i32,
    ))
}

const CHUNK_DIM: i32 = 16;

/// Clamps a world Y into valid chunk bounds, placing the surface one block below the target.
fn ground_y(block_y: i32, chunk_min_y: i32, chunk_height: i32) -> i32 {
    (block_y - 1).clamp(chunk_min_y, chunk_min_y + chunk_height - 1)
}

/// Heightmap kinds a scratch chunk shares with its neighbours (index order of the lookup tables).
const SCRATCH_HEIGHT_MAPS: [pepo_util::HeightMap; 6] = [
    pepo_util::HeightMap::WorldSurfaceWg,
    pepo_util::HeightMap::WorldSurface,
    pepo_util::HeightMap::OceanFloorWg,
    pepo_util::HeightMap::OceanFloor,
    pepo_util::HeightMap::MotionBlocking,
    pepo_util::HeightMap::MotionBlockingNoLeaves,
];

/// Vanilla-style chunk-seed derivation used by structure pieces and feature generators.
const fn chunk_population_seed(cx: i32, cz: i32, world_seed: u64) -> u64 {
    (cx as i64)
        .wrapping_mul(341873128712)
        .wrapping_add((cz as i64).wrapping_mul(132897987541))
        .wrapping_add(world_seed as i64) as u64
}

/// Minimal `WorldPortalExt` implementation for synthetic chunk placement.
struct CommandBlockRegistry;

impl WorldPortalExt for CommandBlockRegistry {
    fn can_place_at(
        &self,
        block: &pepo_data::Block,
        state: &pepo_data::BlockState,
        block_accessor: &dyn BlockAccessor,
        block_pos: &BlockPos,
    ) -> bool {
        crate::block::registry::default_registry().can_place_at(
            None,
            None,
            block_accessor,
            None,
            block,
            state,
            block_pos,
            None,
            None,
        )
    }

    fn mirror(
        &self,
        block: &pepo_data::Block,
        state_id: BlockStateId,
        mirror: Mirror,
    ) -> &'static pepo_data::BlockState {
        block.mirror(state_id, mirror)
    }

    fn rotate(
        &self,
        block: &pepo_data::Block,
        state_id: BlockStateId,
        rotation: Rotation,
    ) -> &'static pepo_data::BlockState {
        block.rotate(state_id, rotation)
    }

    fn spawn_mobs_for_chunk_generation(
        &self,
        _cache: &mut dyn pepo_world::generation::proto_chunk::GenerationCache,
        _biome: &'static pepo_data::biome::Biome,
        _chunk_x: i32,
        _chunk_z: i32,
    ) {
    }
}

struct PlaceTemplateExecutor;

impl CommandExecutor for PlaceTemplateExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let template_name = context.get_argument::<String>("template")?.clone();

        let block_pos = position_argument(context, "pos")?;

        let display_name = if template_name.contains(':') {
            template_name.clone()
        } else {
            format!("minecraft:{template_name}")
        };
        let template_name = template_name
            .strip_prefix("minecraft:")
            .unwrap_or(&template_name)
            .to_string();
        let Some(template) =
            pepo_world::generation::structure::template::get_template(&template_name)
        else {
            return Err(
                TEMPLATE_NOT_FOUND.create_without_context(TextComponent::text(display_name))
            );
        };

        let rotation = match context
            .get_argument::<String>("rotation")
            .map(String::as_str)
        {
            Ok("clockwise_90") => Rotation::Clockwise90,
            Ok("180") => Rotation::Rotate180,
            Ok("counterclockwise_90") => Rotation::CounterClockwise90,
            _ => Rotation::None,
        };
        let mirror = match context.get_argument::<String>("mirror").map(String::as_str) {
            Ok("left_right") => Mirror::LeftRight,
            Ok("front_back") => Mirror::FrontBack,
            _ => Mirror::None,
        };
        let integrity = context
            .get_argument::<f32>("integrity")
            .copied()
            .unwrap_or(1.0)
            .clamp(0.0, 1.0);
        let seed = context.get_argument::<i32>("seed").copied().unwrap_or(0);
        // vanilla `StructureBlockEntity.createRandom(seed)`: seed 0 means a time based random
        let mut random = if seed == 0 {
            RandomGenerator::Legacy(LegacyRand::from_seed(
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_millis() as u64),
            ))
        } else {
            RandomGenerator::Legacy(LegacyRand::from_seed(i64::from(seed) as u64))
        };
        let mut placer = WorldBlockPlacer::new(context.world());
        pepo_world::generation::structure::template::place_template_at_pivot(
            &mut placer,
            &template,
            block_pos.0,
            rotation,
            mirror,
            integrity,
            &mut random,
        );

        // vanilla `/place template` places with flag 2 (clients only): no neighbour or shape updates
        placer.finalize();

        context.source.send_feedback(
            pepo_macros::translate_cross!(
                translation::java::COMMANDS_PLACE_TEMPLATE_SUCCESS,
                translation::bedrock::COMMANDS_PLACE_SUCCESS,
                TextComponent::text(display_name),
                TextComponent::text(block_pos.0.x.to_string()),
                TextComponent::text(block_pos.0.y.to_string()),
                TextComponent::text(block_pos.0.z.to_string())
            ),
            true,
        );

        Ok(1)
    }
}

struct PlaceJigsawExecutor;

impl CommandExecutor for PlaceJigsawExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let pool = context.get_argument::<Identifier>("pool")?.to_string();
        let pool_known = pepo_world::generation::structure::template::all_pool_names()
            .iter()
            .any(|name| {
                if name.contains(':') {
                    *name == pool
                } else {
                    format!("minecraft:{name}") == pool
                }
            });
        if !pool_known {
            return Err(JIGSAW_INVALID.create_without_context(TextComponent::text(pool)));
        }
        let target = context.get_argument::<Identifier>("target")?.to_string();
        let max_depth = *context.get_argument::<i32>("max_depth")?;

        let block_pos = position_argument(context, "position")?;

        // vanilla `StructureTemplate.placeEntities`: the pool templates' entities (villagers, golems, cats)
        let mut entities = Vec::new();
        let (_piece_count, placer) = {
            let seed = hash_block_pos(block_pos.0.x, block_pos.0.y, block_pos.0.z) as u64;
            let random = RandomGenerator::Legacy(LegacyRand::from_seed(seed));
            let world_gen = context.world().level.world_gen();
            let settings = NoiseSettings::from_dimension(world_gen.dimension());
            let mut structure_context = StructureGeneratorContext {
                seed: seed as i64,
                chunk_x: 0,
                chunk_z: 0,
                random,
                sea_level: settings.sea_level,
                min_y: (settings.shape.min_y as i32).max(world_gen.dimension().min_y),
                height: settings
                    .shape
                    .height
                    .min(world_gen.dimension().height as u16),
                height_sampler: None,
                structure_key: None,
            };

            let position = JigsawPlacement::add_pieces(
                &mut structure_context,
                &pool,
                Some(&target),
                max_depth,
                block_pos,
                false,
                false,
                &MaxDistance::new(128),
                DimensionPadding::ZERO,
                LiquidSettings::ApplyWaterlog,
                &PoolAliasLookup::default(),
            )
            .ok_or_else(|| {
                JIGSAW_FAILED.create_without_context(TextComponent::text(pool.clone()))
            })?;

            let collector = position
                .collector
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let piece_count = collector.pieces.len();

            let mut placer = WorldBlockPlacer::new(context.world());
            for piece in &collector.pieces {
                if let Some(jigsaw_piece) =
                    piece.as_any().downcast_ref::<PoolElementStructurePiece>()
                {
                    place_pool_element_templates(jigsaw_piece, &mut placer, None, false);
                    entities.extend(pool_element_template_entities(jigsaw_piece));
                }
            }

            (piece_count, placer)
        };

        placer.finalize();
        context
            .world()
            .queue_block_updates(&placer.changed_positions);
        context.world().flush_block_updates();
        spawn_template_entities(context.world(), entities);

        context.source.send_feedback(
            pepo_macros::translate_cross!(
                translation::java::COMMANDS_PLACE_JIGSAW_SUCCESS,
                translation::bedrock::COMMANDS_PLACE_SUCCESS,
                TextComponent::text(block_pos.0.x.to_string()),
                TextComponent::text(block_pos.0.y.to_string()),
                TextComponent::text(block_pos.0.z.to_string())
            ),
            true,
        );

        Ok(1)
    }
}

/// Vanilla `StructureTemplate.placeEntities` with `finalizeMobs` (pool elements): every template entity is created at its
/// position and a mob is finalized (`EntitySpawnReason.STRUCTURE`).
fn spawn_template_entities(
    world: &std::sync::Arc<crate::world::World>,
    entities: Vec<pepo_nbt::compound::NbtCompound>,
) {
    for nbt in entities {
        if let Some(entity) =
            crate::entity::r#type::load_static_entity_from_nbt(&nbt, Vector3::default(), world)
        {
            if let Some(mob) = entity.get_mob() {
                let pos = entity.get_entity().block_pos.load();
                mob.finalize_spawn_in_biome(world.get_biome(&pos));
            }
            world.spawn_entity(entity);
        }
    }
}

struct PlaceStructureExecutor;

#[allow(clippy::too_many_lines)]
impl CommandExecutor for PlaceStructureExecutor {
    #[expect(clippy::type_complexity, reason = "a one-off tuple of this algorithm")]
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let structure_id = context.get_argument::<Identifier>("structure")?;
        let structure_name = structure_id.to_string();

        let key = StructureKeys::from_name(&structure_name).ok_or_else(|| {
            STRUCTURE_INVALID.create_without_context(TextComponent::text(structure_name.clone()))
        })?;

        let structure = Structure::get(&key);

        let block_pos = position_argument(context, "pos")?;

        // vanilla `PlaceCommand` builds the start with the level seed and the chunk's large-feature seed
        let seed = match &*context.world().level.world_gen() {
            pepo_world::generation::generator::WorldGenerator::Noise(noise_gen) => {
                noise_gen.random_config.seed
            }
            pepo_world::generation::generator::WorldGenerator::Flat(flat_gen) => flat_gen.seed,
            pepo_world::generation::generator::WorldGenerator::Custom(_) => {
                hash_block_pos(block_pos.0.x, block_pos.0.y, block_pos.0.z) as u64
            }
        };
        let start_random = || {
            pepo_world::generation::structure::structures::create_chunk_random(
                seed as i64,
                block_pos.0.x >> 4,
                block_pos.0.z >> 4,
            )
        };

        // vanilla `StructureTemplate.placeEntities`: the pool templates' entities (villagers, golems, cats)
        let mut entities = Vec::new();
        let (_piece_count, placer) = {
            let world_gen = context.world().level.world_gen();
            let settings = NoiseSettings::from_dimension(world_gen.dimension());

            if structure.structure_type == StructureType::Jigsaw {
                let pool = structure.start_pool.ok_or_else(|| {
                    STRUCTURE_INVALID
                        .create_without_context(TextComponent::text(structure_name.clone()))
                })?;
                let size = structure.size.ok_or_else(|| {
                    STRUCTURE_INVALID
                        .create_without_context(TextComponent::text(structure_name.clone()))
                })?;

                let mut random = start_random();
                let pool_alias_lookup =
                    PoolAliasLookup::from_bindings(structure.pool_aliases, &mut random);

                let position = JigsawPlacement::add_pieces(
                    &mut StructureGeneratorContext {
                        seed: seed as i64,
                        chunk_x: block_pos.0.x >> 4,
                        chunk_z: block_pos.0.z >> 4,
                        random,
                        sea_level: settings.sea_level,
                        min_y: (settings.shape.min_y as i32).max(world_gen.dimension().min_y),
                        height: settings
                            .shape
                            .height
                            .min(world_gen.dimension().height as u16),
                        height_sampler: None,
                        structure_key: Some(key),
                    },
                    pool,
                    structure.start_jigsaw_name,
                    size,
                    block_pos,
                    structure.use_expansion_hack.unwrap_or(false),
                    structure.project_start_to_heightmap.is_some(),
                    &MaxDistance::new(structure.max_distance_from_center.unwrap_or(128)),
                    DimensionPadding::ZERO,
                    LiquidSettings::ApplyWaterlog,
                    &pool_alias_lookup,
                )
                .ok_or_else(|| STRUCTURE_FAILED.create_without_context())?;

                let collector = position
                    .collector
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                let piece_count = collector.pieces.len();

                let mut placer = WorldBlockPlacer::new(context.world());
                for piece in &collector.pieces {
                    if let Some(jigsaw_piece) =
                        piece.as_any().downcast_ref::<PoolElementStructurePiece>()
                    {
                        place_pool_element_templates(jigsaw_piece, &mut placer, None, false);
                        entities.extend(pool_element_template_entities(jigsaw_piece));
                    }
                }

                (piece_count, placer)
            } else {
                let random = start_random();
                // vanilla `PlaceCommand` generates the start with the real terrain: a desert pyramid / monument whose
                // footprint corners lie below sea level is refused (`single_piece_too_low`, stru12 `lp40`/`lp41`: vanilla
                // 0, Pepo placed it because no height sampler was given)
                let mut height_sampler = match &*world_gen {
                    pepo_world::generation::generator::WorldGenerator::Noise(noise_gen) => Some(
                        pepo_world::generation::structure::height_sampler::NoiseHeightSampler::new(
                            noise_gen,
                        ),
                    ),
                    _ => None,
                };
                // vanilla `OceanMonumentStructure.findGenerationPoint` keeps the surrounding-biome check under `/place`
                // (stru12 `lp40`: vanilla refuses the candidate monument chunk, Pepo placed it)
                if key == StructureKeys::Monument
                    && let pepo_world::generation::generator::WorldGenerator::Noise(noise_gen) = &*world_gen
                    && !pepo_world::generation::structure::structures::ocean_monument::place_surrounding_biomes_valid(
                        noise_gen,
                        block_pos.0.x >> 4,
                        block_pos.0.z >> 4,
                    )
                {
                    return Err(STRUCTURE_FAILED.create_without_context());
                }

                let position = pepo_world::generation::structure::generate_structure_position(
                    &key,
                    structure,
                    StructureGeneratorContext {
                        seed: seed as i64,
                        chunk_x: block_pos.0.x >> 4,
                        chunk_z: block_pos.0.z >> 4,
                        random,
                        sea_level: settings.sea_level,
                        min_y: (settings.shape.min_y as i32).max(world_gen.dimension().min_y),
                        height: settings
                            .shape
                            .height
                            .min(world_gen.dimension().height as u16),
                        height_sampler: height_sampler
                            .as_mut()
                            .map(|h| h as &mut dyn pepo_world::generation::structure::structures::HeightSampler),
                        structure_key: Some(key),
                    },
                )
                .ok_or_else(|| STRUCTURE_FAILED.create_without_context())?;

                let mut collector = position
                    .collector
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                let piece_count = collector.pieces.len();

                // vanilla `PlaceCommand.checkLoaded`: every chunk of the start's bounding box must be loaded
                // (stru12 `lp40`: the far monument chunk is not, vanilla fails with `argument.pos.unloaded`)
                if let Some((first, rest)) = collector.pieces.split_first() {
                    let mut bb = first.bounding_box();
                    for piece in rest {
                        bb.encompass(&piece.bounding_box());
                    }
                    let world = context.world();
                    for cx in (bb.min.x >> 4)..=(bb.max.x >> 4) {
                        for cz in (bb.min.z >> 4)..=(bb.max.z >> 4) {
                            if !world
                                .level
                                .is_chunk_loaded(&pepo_util::math::vector2::Vector2::new(cx, cz))
                            {
                                return Err(NOT_LOADED_ERROR.create_without_context());
                            }
                        }
                    }
                }

                let mut placer = WorldBlockPlacer::new(context.world());

                for piece in &collector.pieces {
                    if let Some(jigsaw_piece) =
                        piece.as_any().downcast_ref::<PoolElementStructurePiece>()
                    {
                        place_pool_element_templates(jigsaw_piece, &mut placer, None, false);
                        entities.extend(pool_element_template_entities(jigsaw_piece));
                    }
                }

                let has_non_jigsaw = collector.pieces.iter().any(|p| {
                    p.as_any()
                        .downcast_ref::<PoolElementStructurePiece>()
                        .is_none()
                });

                if has_non_jigsaw {
                    let reg = CommandBlockRegistry;

                    let mut min_x = i32::MAX;
                    let mut min_z = i32::MAX;
                    let mut max_x = i32::MIN;
                    let mut max_z = i32::MIN;

                    for piece in &collector.pieces {
                        if piece
                            .as_any()
                            .downcast_ref::<PoolElementStructurePiece>()
                            .is_none()
                        {
                            let bb = piece.bounding_box();
                            min_x = min_x.min(bb.min.x);
                            min_z = min_z.min(bb.min.z);
                            max_x = max_x.max(bb.max.x);
                            max_z = max_z.max(bb.max.z);
                        }
                    }

                    // one ring of chunks around the pieces: netherrack spreading, trees and vines reach past the box
                    let start_cx = (min_x >> 4) - 1;
                    let end_cx = (max_x >> 4) + 1;
                    let start_cz = (min_z >> 4) - 1;
                    let end_cz = (max_z >> 4) + 1;

                    let mut scratch = Vec::new();
                    for cx in start_cx..=end_cx {
                        for cz in start_cz..=end_cz {
                            let mut chunk = ProtoChunk::new(cx, cz, &world_gen);
                            let chunk_min_y = chunk.bottom_y() as i32;
                            let chunk_height = chunk.height() as i32;

                            // vanilla `PlaceCommand` places the start into the real level (`StructureStart.placeInChunk`), so the
                            // pieces see the real terrain and its heightmaps: copy the live chunk into the scratch chunk, rebuild
                            // its heightmaps (the `*_WG` ones are the same surface before decoration) and apply only the delta back
                            for x in 0..CHUNK_DIM {
                                for z in 0..CHUNK_DIM {
                                    for y in chunk_min_y..chunk_min_y + chunk_height {
                                        let state = context.world().get_block_state(
                                            &BlockPos::new((cx << 4) + x, y, (cz << 4) + z),
                                        );
                                        if !state.is_air() {
                                            chunk.set_block_state(x, y, z, state);
                                        }
                                    }
                                }
                            }
                            chunk.prime_heightmaps();
                            chunk.snapshot_wg_heightmaps();
                            scratch.push(chunk);
                        }
                    }
                    let (chunk_min_y, chunk_height) = {
                        let first = &scratch[0];
                        (first.bottom_y() as i32, first.height() as i32)
                    };
                    let snapshots: Vec<Vec<BlockStateId>> = scratch
                        .iter()
                        .map(|chunk| {
                            snapshot_blocks(chunk, chunk.x, chunk.z, chunk_min_y, chunk_height)
                        })
                        .collect();

                    // pieces read the heightmaps of neighbouring chunks too (vanilla reads the level): the original
                    // heights of every scratch chunk are shared with the single-chunk `place` fallback
                    let heights: std::sync::Arc<
                        std::collections::HashMap<(i32, i32), Vec<[i32; 256]>>,
                    > = std::sync::Arc::new(
                        scratch
                            .iter()
                            .map(|chunk| {
                                let maps = SCRATCH_HEIGHT_MAPS
                                    .iter()
                                    .map(|hm| {
                                        let mut column = [0i32; 256];
                                        for lx in 0..16 {
                                            for lz in 0..16 {
                                                column[(lz * 16 + lx) as usize] = chunk.get_top_y(
                                                    hm,
                                                    (chunk.x << 4) + lx,
                                                    (chunk.z << 4) + lz,
                                                );
                                            }
                                        }
                                        column
                                    })
                                    .collect();
                                ((chunk.x, chunk.z), maps)
                            })
                            .collect(),
                    );
                    for chunk in &mut scratch {
                        let heights = heights.clone();
                        chunk.neighbour_heights = Some(std::sync::Arc::new(move |hm, x, z| {
                            let index = SCRATCH_HEIGHT_MAPS
                                .iter()
                                .position(|m| m == hm)
                                .unwrap_or(0);
                            heights.get(&(x >> 4, z >> 4)).map_or(i32::MIN, |maps| {
                                maps[index][(((z & 15) * 16) + (x & 15)) as usize]
                            })
                        }));
                    }

                    let mut region = pepo_world::generation::scratch_region::ScratchRegion::new(
                        start_cx,
                        start_cz,
                        end_cx - start_cx + 1,
                        end_cz - start_cz + 1,
                        scratch,
                    );
                    for cx in (start_cx + 1)..end_cx {
                        for cz in (start_cz + 1)..end_cz {
                            let chunk_box = BlockBox::new(
                                cx << 4,
                                chunk_min_y,
                                cz << 4,
                                (cx << 4) + CHUNK_DIM - 1,
                                chunk_min_y + chunk_height - 1,
                                (cz << 4) + CHUNK_DIM - 1,
                            );
                            let mut rng = RandomGenerator::Legacy(LegacyRand::from_seed(
                                chunk_population_seed(cx, cz, seed),
                            ));
                            region.set_center(cx, cz);
                            for piece in &mut collector.pieces {
                                if piece.bounding_box().intersects(&chunk_box)
                                    && !piece.place_in_region(
                                        &mut region,
                                        &reg,
                                        &mut rng,
                                        seed as i64,
                                        &chunk_box,
                                    )
                                {
                                    piece.place(
                                        pepo_world::generation::proto_chunk::GenerationCache::get_center_chunk_mut(
                                            &mut region,
                                        ),
                                        &reg,
                                        &mut rng,
                                        seed as i64,
                                        &chunk_box,
                                    );
                                }
                            }
                        }
                    }

                    for (mut chunk, snapshot) in region.into_chunks().into_iter().zip(snapshots) {
                        apply_delta(
                            &chunk,
                            &snapshot,
                            chunk.x,
                            chunk.z,
                            chunk_min_y,
                            chunk_height,
                            &mut placer,
                        );
                        for nbt in chunk.pending_block_entities.drain(..) {
                            placer.block_entity_nbts.push(nbt);
                        }
                    }
                }

                (piece_count, placer)
            }
        };

        placer.finalize();
        context
            .world()
            .queue_block_updates(&placer.changed_positions);
        context.world().flush_block_updates();
        spawn_template_entities(context.world(), entities);

        context.source.send_feedback(
            pepo_macros::translate_cross!(
                translation::java::COMMANDS_PLACE_STRUCTURE_SUCCESS,
                translation::bedrock::COMMANDS_PLACE_SUCCESS,
                TextComponent::text(structure_name),
                TextComponent::text(block_pos.0.x.to_string()),
                TextComponent::text(block_pos.0.y.to_string()),
                TextComponent::text(block_pos.0.z.to_string())
            ),
            true,
        );

        Ok(1)
    }
}

/// `SculkLevel` over the live world (reads and writes loaded chunks, neighbours included).
struct WorldSculkLevel(std::sync::Arc<crate::world::World>);

impl pepo_world::generation::feature::features::sculk::SculkLevel for WorldSculkLevel {
    fn sculk_get(&self, pos: BlockPos) -> Option<BlockStateId> {
        Some(self.0.get_block_state(&pos).id)
    }

    fn sculk_set(&mut self, pos: BlockPos, state: &'static pepo_data::BlockState) {
        self.0
            .set_block_state(&pos, state.id, pepo_world::world::BlockFlags::NOTIFY_ALL);
    }

    fn sculk_is_air(&self, pos: BlockPos) -> bool {
        self.0.get_block_state(&pos).is_air()
    }

    fn sculk_is_water_source(&self, pos: BlockPos) -> bool {
        let (fluid, state) = self.0.get_fluid_and_fluid_state(&pos);
        fluid.id == pepo_data::fluid::Fluid::WATER.id && state.is_source
    }

    fn sculk_is_water(&self, pos: BlockPos) -> bool {
        self.0.get_fluid(&pos).id == pepo_data::fluid::Fluid::WATER.id
    }

    fn sculk_is_face_sturdy(&self, pos: BlockPos, face: pepo_data::BlockDirection) -> bool {
        self.0.get_block_state(&pos).is_side_solid(face)
    }

    fn sculk_is_full_cube(&self, pos: BlockPos) -> bool {
        self.0.get_block_state(&pos).is_full_cube()
    }
}

struct PlaceFeatureExecutor;

impl CommandExecutor for PlaceFeatureExecutor {
    #[expect(
        clippy::too_many_lines,
        reason = "one flat sequence that follows vanilla's source"
    )]
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let feature_id = context.get_argument::<Identifier>("feature")?;
        let feature_name = feature_id.to_string();

        let configured_key = pepo_data::configured_feature::ConfiguredFeature::from_name(
            &feature_name,
        )
        .ok_or_else(|| {
            FEATURE_INVALID.create_without_context(TextComponent::text(feature_name.clone()))
        })?;
        let configured = configured_feature(configured_key).ok_or_else(|| {
            FEATURE_INVALID.create_without_context(TextComponent::text(feature_name.clone()))
        })?;
        // The placed-feature key only seeds position-dependent decorators; use the same-named
        // placed feature when there is one.
        let key = PlacedFeatureKey::from_name(&feature_name)
            .or_else(|| PlacedFeatureKey::from_name("acacia"))
            .ok_or_else(|| {
                FEATURE_INVALID.create_without_context(TextComponent::text(feature_name.clone()))
            })?;

        let block_pos = position_argument(context, "pos")?;

        // Live-world mode (vanilla `/place feature` places in the real chunks): a sculk patch sequence runs its patch
        // over the loaded world, neighbouring chunks included.
        if let pepo_world::generation::feature::configured_features::ConfiguredFeature::Sequence(seq) = configured
            && let Some(pepo_world::generation::feature::placed_features::PlacedFeatureWrapper::Direct(first)) = seq.features.first()
            && let pepo_world::generation::feature::placed_features::Feature::Inlined(inner) = &first.feature
            && let pepo_world::generation::feature::configured_features::ConfiguredFeature::SculkPatch(patch) = &**inner
        {
            let mut level = WorldSculkLevel(context.world().clone());
            let seed = hash_block_pos(block_pos.0.x, block_pos.0.y, block_pos.0.z) as u64
                ^ rand::random::<u64>();
            let mut random = RandomGenerator::Legacy(LegacyRand::from_seed(seed));
            let placed = patch.generate_dyn(&mut level, &mut random, block_pos);
            if !placed {
                return Err(FEATURE_FAILED.create_without_context(TextComponent::text(feature_name)));
            }
            context.source.send_feedback(
                pepo_macros::translate_cross!(
                    translation::java::COMMANDS_PLACE_FEATURE_SUCCESS,
                    translation::bedrock::COMMANDS_PLACE_SUCCESS,
                    TextComponent::text(feature_name),
                    TextComponent::text(block_pos.0.x.to_string()),
                    TextComponent::text(block_pos.0.y.to_string()),
                    TextComponent::text(block_pos.0.z.to_string())
                ),
                true,
            );
            return Ok(1);
        }

        // Live-world mode for the huge fungi: `HugeFungusFeature` needs its nylium under the origin (else it fails), which the
        // synthetic terrain below does not have; the stem and hat replace only replaceable live blocks.
        if let pepo_world::generation::feature::configured_features::ConfiguredFeature::HugeFungus(
            _,
        ) = configured
            && let Some(portal) = context.world().level.world_portal.load_full().as_ref()
        {
            use pepo_world::generation::height_limit::HeightLimitView;
            let mut cache = crate::world::generation_cache::WorldGenerationCache::new(
                context.world().clone(),
                &block_pos,
            );
            let seed = hash_block_pos(block_pos.0.x, block_pos.0.y, block_pos.0.z) as u64
                ^ rand::random::<u64>();
            let mut random = RandomGenerator::Legacy(LegacyRand::from_seed(seed));
            let (min_y, height) = (cache.bottom_y(), cache.height());
            if !configured.generate(
                &mut cache,
                &**portal,
                min_y,
                height,
                key,
                &mut random,
                block_pos,
            ) {
                return Err(
                    FEATURE_FAILED.create_without_context(TextComponent::text(feature_name))
                );
            }
            cache.apply();
            context.source.send_feedback(
                pepo_macros::translate_cross!(
                    translation::java::COMMANDS_PLACE_FEATURE_SUCCESS,
                    translation::bedrock::COMMANDS_PLACE_SUCCESS,
                    TextComponent::text(feature_name),
                    TextComponent::text(block_pos.0.x.to_string()),
                    TextComponent::text(block_pos.0.y.to_string()),
                    TextComponent::text(block_pos.0.z.to_string())
                ),
                true,
            );
            return Ok(1);
        }

        let world_gen = context.world().level.world_gen();
        let cx = block_pos.0.x >> 4;
        let cz = block_pos.0.z >> 4;
        let mut chunk = ProtoChunk::new(cx, cz, &world_gen);
        let generation_bottom_y = chunk.generation_bottom_y();
        let generation_height = chunk.generation_height();
        let chunk_min_y = chunk.bottom_y() as i32;
        let chunk_height = chunk.height() as i32;
        let surface_y = ground_y(block_pos.0.y, chunk_min_y, chunk_height);

        let ground = surface_y as i16;
        chunk.flat_surface_height_map = [ground; 256];
        chunk.flat_ocean_floor_height_map = [ground; 256];
        chunk.flat_motion_blocking_height_map = [ground; 256];
        chunk.flat_motion_blocking_no_leaves_height_map = [ground; 256];

        // Feature generation runs against a synthetic solid terrain, not the
        // live chunk. Features that depend on existing air, caves, or fluids
        // may therefore differ from normal world generation.
        for x in 0..CHUNK_DIM {
            for z in 0..CHUNK_DIM {
                for y in chunk_min_y..surface_y {
                    chunk.set_block_state(x, y, z, Block::STONE.default_state);
                }
                chunk.set_block_state(x, surface_y, z, Block::GRASS_BLOCK.default_state);
            }
        }

        let snapshot = snapshot_blocks(&chunk, cx, cz, chunk_min_y, chunk_height);

        let reg = CommandBlockRegistry;
        let seed = hash_block_pos(block_pos.0.x, block_pos.0.y, block_pos.0.z) as u64;
        let mut random = RandomGenerator::Legacy(LegacyRand::from_seed(seed));

        configured.generate(
            &mut chunk,
            &reg,
            generation_bottom_y,
            generation_height,
            key,
            &mut random,
            block_pos,
        );

        let mut placer = WorldBlockPlacer::new(context.world());
        apply_delta(
            &chunk,
            &snapshot,
            cx,
            cz,
            chunk_min_y,
            chunk_height,
            &mut placer,
        );

        for nbt in chunk.pending_block_entities.drain(..) {
            placer.block_entity_nbts.push(nbt);
        }

        placer.finalize();
        context
            .world()
            .queue_block_updates(&placer.changed_positions);
        context.world().flush_block_updates();

        context.source.send_feedback(
            pepo_macros::translate_cross!(
                translation::java::COMMANDS_PLACE_FEATURE_SUCCESS,
                translation::bedrock::COMMANDS_PLACE_SUCCESS,
                TextComponent::text(feature_name),
                TextComponent::text(block_pos.0.x.to_string()),
                TextComponent::text(block_pos.0.y.to_string()),
                TextComponent::text(block_pos.0.z.to_string())
            ),
            true,
        );

        Ok(1)
    }
}

fn snapshot_blocks(
    chunk: &ProtoChunk,
    cx: i32,
    cz: i32,
    min_y: i32,
    height: i32,
) -> Vec<BlockStateId> {
    let mut snap = Vec::with_capacity((CHUNK_DIM * height * CHUNK_DIM) as usize);
    for x in 0..CHUNK_DIM {
        for y in min_y..min_y + height {
            for z in 0..CHUNK_DIM {
                snap.push(chunk.get_block_state(&Vector3::new((cx << 4) + x, y, (cz << 4) + z)));
            }
        }
    }
    snap
}

fn apply_delta(
    chunk: &ProtoChunk,
    snapshot: &[BlockStateId],
    cx: i32,
    cz: i32,
    min_y: i32,
    height: i32,
    placer: &mut WorldBlockPlacer<'_>,
) {
    // The synthetic chunk is seeded with terrain so structure pieces can carve
    // against it. Applying the delta therefore intentionally propagates air
    // changes too, which can replace real terrain where a piece carved that
    // synthetic stone.
    let mut idx = 0usize;
    for x in 0..CHUNK_DIM {
        for y in min_y..min_y + height {
            for z in 0..CHUNK_DIM {
                let pos = Vector3::new((cx << 4) + x, y, (cz << 4) + z);
                let new_id = chunk.get_block_state(&pos);
                if new_id != snapshot[idx] {
                    placer.set_block_state(&pos, new_id.to_state());
                }
                idx += 1;
            }
        }
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "one flat sequence that follows vanilla's source"
)]
pub fn register(dispatcher: &mut CommandDispatcher, registry: &PermissionRegistry) {
    registry.register_permission_or_panic(Permission::new(
        PERMISSION,
        DESCRIPTION,
        PermissionDefault::Op(PermissionLvl::Two),
    ));

    dispatcher.register(
        command("place", DESCRIPTION)
            .requires(PERMISSION)
            .then(
                literal("template").then(
                    argument("template", TemplateNameArgumentType)
                        .executes(PlaceTemplateExecutor)
                        .then(
                            argument("pos", BlockPosArgumentType)
                                .executes(PlaceTemplateExecutor)
                                .then(
                                    argument(
                                        "rotation",
                                        ClientParsed::new(
                                            EnumNameArgumentType(&[
                                                "none",
                                                "clockwise_90",
                                                "180",
                                                "counterclockwise_90",
                                            ]),
                                            JavaClientArgumentType::TemplateRotation,
                                        ),
                                    )
                                    .executes(PlaceTemplateExecutor)
                                    .then(
                                        argument(
                                            "mirror",
                                            ClientParsed::new(
                                                EnumNameArgumentType(&[
                                                    "none",
                                                    "left_right",
                                                    "front_back",
                                                ]),
                                                JavaClientArgumentType::TemplateMirror,
                                            ),
                                        )
                                        .executes(PlaceTemplateExecutor)
                                        .then(
                                            argument(
                                                "integrity",
                                                crate::command::argument_types::core::float::FloatArgumentType::new(0.0, 1.0),
                                            )
                                            .executes(PlaceTemplateExecutor)
                                            .then(
                                                argument("seed", IntegerArgumentType::any())
                                                    .executes(PlaceTemplateExecutor)
                                                    .then(
                                                        literal("strict")
                                                            .executes(PlaceTemplateExecutor),
                                                    ),
                                            ),
                                        ),
                                    ),
                                ),
                        ),
                ),
            )
            .then(
                literal("jigsaw").then(
                    argument(
                        "pool",
                        RegistryIdArgumentType::with_names(
                            JavaClientArgumentType::ResourceKey {
                                identifier: Identifier::vanilla_static("worldgen/template_pool"),
                            },
                            || {
                                pepo_world::generation::structure::template::all_pool_names()
                                    .iter()
                                    .map(|name| {
                                        if name.contains(':') {
                                            (*name).to_owned()
                                        } else {
                                            format!("minecraft:{name}")
                                        }
                                    })
                                    .collect()
                            },
                            &["minecraft:village/plains/houses"],
                        )
                        .checked("worldgen/template_pool", false),
                    )
                    .then(
                        argument("target", IdentifierArgumentType).then(
                            argument("max_depth", IntegerArgumentType::new(1, 20))
                                .executes(PlaceJigsawExecutor)
                                .then(
                                    argument("position", BlockPosArgumentType)
                                        .executes(PlaceJigsawExecutor),
                                ),
                        ),
                    ),
                ),
            )
            .then(
                literal("structure").then(
                    argument("structure", RegistryIdArgumentType::structure())
                        .executes(PlaceStructureExecutor)
                        .then(
                            argument("pos", BlockPosArgumentType).executes(PlaceStructureExecutor),
                        ),
                ),
            )
            .then(
                literal("feature").then(
                    argument("feature", RegistryIdArgumentType::placed_feature())
                        .executes(PlaceFeatureExecutor)
                        .then(argument("pos", BlockPosArgumentType).executes(PlaceFeatureExecutor)),
                ),
            ),
    );
}
