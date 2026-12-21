use crate::command::argument_builder::{ArgumentBuilder, argument, command, literal};
use crate::command::argument_types::coordinates::block_pos::{
    BlockPosArgumentType, NOT_LOADED_ERROR_TYPE,
};
use crate::command::argument_types::resource_key::{BIOME_REGISTRY, ResourceKeyArgument};
use crate::command::argument_types::resource_or_tag::{ResourceOrTag, ResourceOrTagArgument};
use crate::command::context::command_context::CommandContext;
use crate::command::errors::error_types::CommandErrorType;
use crate::command::node::dispatcher::CommandDispatcher;
use crate::command::node::{CommandExecutor, CommandExecutorResult};
use crate::net::java::chunk_data::{CChunksBiomesData, section_biomes};
use pumpkin_data::translation;
use pumpkin_util::PermissionLvl;
use pumpkin_util::math::vector2::Vector2;
use pumpkin_util::permission::{Permission, PermissionDefault, PermissionRegistry};
use pumpkin_util::text::TextComponent;
use pumpkin_world::biome::cached_chunk_resolver::ensure_block_biomes;

const DESCRIPTION: &str = "Changes biomes of an area.";
const PERMISSION: &str = "minecraft:command.fillbiome";

static ERROR_TOOBIG: CommandErrorType<2> = CommandErrorType::new(
    translation::java::COMMANDS_FILLBIOME_TOOBIG,
    translation::java::COMMANDS_FILLBIOME_TOOBIG,
);

const ERROR_NO_CHANGES: CommandErrorType<0> = CommandErrorType::new(
    translation::java::COMMANDS_FILLBIOME_NO_CHANGES,
    translation::java::COMMANDS_FILLBIOME_NO_CHANGES,
);

struct FillBiomeExecutor {
    has_replace: bool,
}

impl CommandExecutor for FillBiomeExecutor {
    #[expect(
        clippy::too_many_lines,
        reason = "one flat sequence that follows vanilla's source"
    )]
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let from_pos = BlockPosArgumentType::get_loaded_block_pos(context, "from")?;
        let to_pos = BlockPosArgumentType::get_loaded_block_pos(context, "to")?;

        // 26.4 `FillBiomeCommand` works on blocks: the box is the two corners as given
        let min_x = from_pos.0.x.min(to_pos.0.x);
        let max_x = from_pos.0.x.max(to_pos.0.x);
        let min_y = from_pos.0.y.min(to_pos.0.y);
        let max_y = from_pos.0.y.max(to_pos.0.y);
        let min_z = from_pos.0.z.min(to_pos.0.z);
        let max_z = from_pos.0.z.max(to_pos.0.z);

        let world = context.world();
        let volume = (i64::from(max_x) - i64::from(min_x) + 1)
            * (i64::from(max_y) - i64::from(min_y) + 1)
            * (i64::from(max_z) - i64::from(min_z) + 1);
        let max_block_modifications = world.level_info.load().game_rules.max_block_modifications;
        if volume > max_block_modifications {
            return Err(ERROR_TOOBIG.create_without_context_args_slice(&[
                TextComponent::text(max_block_modifications.to_string()),
                TextComponent::text(volume.to_string()),
            ]));
        }

        // every chunk of the box has to be loaded before anything is changed
        for chunk_z in (min_z >> 4)..=(max_z >> 4) {
            for chunk_x in (min_x >> 4)..=(max_x >> 4) {
                if world
                    .level
                    .read_chunk_sync(&Vector2::new(chunk_x, chunk_z), |_| ())
                    .is_none()
                {
                    return Err(NOT_LOADED_ERROR_TYPE.create_without_context());
                }
            }
        }

        let target_biome = ResourceKeyArgument::get_biome(context, "biome")?;

        let replace_biomes = if self.has_replace {
            Some(context.get_argument::<ResourceOrTag>("filter")?.biome_ids())
        } else {
            None
        };

        let target_biome_id = target_biome.id;
        let world = context.world().clone();
        let zoom_seed = world.level.biome_zoom_seed();

        let mut changed_count = 0;
        for chunk_z in (min_z >> 4)..=(max_z >> 4) {
            for chunk_x in (min_x >> 4)..=(max_x >> 4) {
                let chunk_pos = Vector2::new(chunk_x, chunk_z);
                // the map guard is dropped before the resolver reads the neighbours out of the same map
                let loaded = world
                    .level
                    .loaded_chunks
                    .get(&chunk_pos)
                    .map(|c| c.value().clone());
                // a chunk that has no block resolution biomes yet is derived from its neighbours' noise cells, which a fill
                // changes: give the neighbours theirs first so the result does not depend on the order of the fills
                for neighbour_z in (chunk_z - 1)..=(chunk_z + 1) {
                    for neighbour_x in (chunk_x - 1)..=(chunk_x + 1) {
                        let neighbour = world
                            .level
                            .loaded_chunks
                            .get(&Vector2::new(neighbour_x, neighbour_z))
                            .map(|c| c.value().clone());
                        if let Some(neighbour) = neighbour {
                            ensure_block_biomes(&neighbour, &world.level.loaded_chunks, zoom_seed);
                        }
                    }
                }
                let result = loaded.as_ref().map(|chunk| {
                    let chunk_min_y = chunk.section.min_y;
                    let chunk_max_y = chunk_min_y + (chunk.section.count as i32) * 16 - 1;
                    let (x0, x1) = (min_x.max(chunk_x << 4), max_x.min((chunk_x << 4) + 15));
                    let (z0, z1) = (min_z.max(chunk_z << 4), max_z.min((chunk_z << 4) + 15));
                    let (y0, y1) = (min_y.max(chunk_min_y), max_y.min(chunk_max_y));
                    // same lock order as the saver: noise cells, then block biomes
                    let mut noise = chunk
                        .section
                        .biome_sections
                        .write()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    let mut blocks = chunk
                        .section
                        .block_biomes
                        .write()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    let Some(sections) = blocks.as_mut() else {
                        return (0, false);
                    };
                    let mut local_count = 0;
                    let mut touched = vec![false; sections.len()];
                    for y in y0..=y1 {
                        let rel_y = (y - chunk_min_y) as usize;
                        let section_index = rel_y >> 4;
                        for z in z0..=z1 {
                            for x in x0..=x1 {
                                let section = &mut sections[section_index];
                                let (lx, ly, lz) =
                                    ((x & 15) as usize, rel_y & 15, (z & 15) as usize);
                                let current_id = section.get(lx, ly, lz);
                                // vanilla `makeResolver` counts (and the chunk is resent) only for blocks whose biome
                                // actually changes: repeating a fill is a `no_changes` failure
                                if current_id != target_biome_id
                                    && replace_biomes
                                        .as_ref()
                                        .is_none_or(|replace| replace.contains(&current_id))
                                {
                                    section.set(lx, ly, lz, target_biome_id);
                                    touched[section_index] = true;
                                    local_count += 1;
                                }
                            }
                        }
                    }
                    for (index, touched) in touched.iter().enumerate() {
                        if *touched {
                            noise[index] = sections[index].downsample();
                        }
                    }
                    if local_count > 0 {
                        chunk
                            .dirty
                            .store(true, std::sync::atomic::Ordering::Relaxed);
                    }
                    (local_count, local_count > 0)
                });

                if let (Some((count, true)), Some(chunk)) = (result, loaded) {
                    changed_count += count;
                    let biomes = section_biomes(&chunk, &world.level);
                    world.broadcast_to_chunk_except(
                        chunk_pos,
                        &[],
                        &CChunksBiomesData(&chunk, &biomes),
                    );
                }
            }
        }

        if changed_count == 0 {
            return Err(ERROR_NO_CHANGES.create_without_context());
        }

        let msg = TextComponent::translate_cross(
            translation::java::COMMANDS_FILLBIOME_SUCCESS_COUNT,
            translation::java::COMMANDS_FILLBIOME_SUCCESS_COUNT,
            [
                TextComponent::text(changed_count.to_string()),
                TextComponent::text(min_x.to_string()),
                TextComponent::text(min_y.to_string()),
                TextComponent::text(min_z.to_string()),
                TextComponent::text(max_x.to_string()),
                TextComponent::text(max_y.to_string()),
                TextComponent::text(max_z.to_string()),
            ],
        );
        context.source.send_feedback(msg, true);

        Ok(changed_count)
    }
}

pub fn register(dispatcher: &mut CommandDispatcher, registry: &PermissionRegistry) {
    registry.register_permission_or_panic(Permission::new(
        PERMISSION,
        DESCRIPTION,
        PermissionDefault::Op(PermissionLvl::Two),
    ));

    let builder = command("fillbiome", DESCRIPTION).requires(PERMISSION).then(
        argument("from", BlockPosArgumentType).then(
            argument("to", BlockPosArgumentType).then(
                argument("biome", ResourceKeyArgument(BIOME_REGISTRY))
                    .executes(FillBiomeExecutor { has_replace: false })
                    .then(
                        literal("replace").then(
                            argument("filter", ResourceOrTagArgument(BIOME_REGISTRY.clone()))
                                .executes(FillBiomeExecutor { has_replace: true }),
                        ),
                    ),
            ),
        ),
    );

    dispatcher.register(builder);
}
