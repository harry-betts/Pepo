use crate::command::argument_builder::{ArgumentBuilder, argument, command, literal};
use crate::command::argument_types::block_predicate::BlockPredicateArgumentType;
use crate::command::argument_types::coordinates::block_pos::BlockPosArgumentType;
use crate::command::argument_types::resource_key::{DIMENSION_REGISTRY, ResourceKeyArgument};
use crate::command::context::command_context::CommandContext;
use crate::command::errors::error_types::CommandErrorType;
use crate::command::node::dispatcher::CommandDispatcher;
use crate::command::node::{CommandExecutor, CommandExecutorResult};
use pumpkin_data::{BlockStateId, translation};
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_util::PermissionLvl;
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::math::vector2::Vector2;
use pumpkin_util::permission::{Permission, PermissionDefault, PermissionRegistry};
use pumpkin_util::resource::ResourceKey;
use pumpkin_util::text::TextComponent;
use pumpkin_world::world::BlockFlags;
use std::sync::Arc;

const DESCRIPTION: &str = "Clones blocks from one region to another.";
const PERMISSION: &str = "minecraft:command.clone";

const ARG_BEGIN: &str = "begin";
const ARG_END: &str = "end";
const ARG_DEST: &str = "destination";
const ARG_FILTER: &str = "filter";
const ARG_SOURCE_DIMENSION: &str = "sourceDimension";
const ARG_TARGET_DIMENSION: &str = "targetDimension";

const OVERLAP_ERROR: CommandErrorType<0> = CommandErrorType::new(
    translation::java::COMMANDS_CLONE_OVERLAP,
    translation::bedrock::COMMANDS_CLONE_NOOVERLAP,
);

const TOOBIG_ERROR: CommandErrorType<2> = CommandErrorType::new(
    translation::java::COMMANDS_CLONE_TOOBIG,
    translation::bedrock::COMMANDS_CLONE_TOOMANYBLOCKS,
);

const FAILED_ERROR: CommandErrorType<0> = CommandErrorType::new(
    translation::java::COMMANDS_CLONE_FAILED,
    translation::bedrock::COMMANDS_CLONE_FAILED,
);

const NOT_LOADED_ERROR: CommandErrorType<0> = CommandErrorType::new(
    translation::java::ARGUMENT_POS_UNLOADED,
    translation::java::ARGUMENT_POS_UNLOADED,
);

const OUT_OF_WORLD_ERROR: CommandErrorType<0> = CommandErrorType::new(
    translation::java::ARGUMENT_POS_OUTOFWORLD,
    translation::java::ARGUMENT_POS_OUTOFWORLD,
);

const INVALID_DIMENSION_ERROR: CommandErrorType<1> = CommandErrorType::new(
    translation::java::ARGUMENT_DIMENSION_INVALID,
    translation::java::ARGUMENT_DIMENSION_INVALID,
);

#[derive(Clone, Copy, PartialEq, Eq)]
enum MaskMode {
    Replace,
    Masked,
    Filtered,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CloneMode {
    Normal,
    Force,
    Move,
}

struct CloneExecutor {
    mask_mode: MaskMode,
    clone_mode: CloneMode,
    has_filter: bool,
    strict: bool,
    source_dimension_argument: Option<&'static str>,
    target_dimension_argument: Option<&'static str>,
}

const fn clone_executor(
    mask_mode: MaskMode,
    clone_mode: CloneMode,
    has_filter: bool,
    strict: bool,
    source_dimension_argument: Option<&'static str>,
    target_dimension_argument: Option<&'static str>,
) -> CloneExecutor {
    CloneExecutor {
        mask_mode,
        clone_mode,
        has_filter,
        strict,
        source_dimension_argument,
        target_dimension_argument,
    }
}

fn world_from_dimension_argument(
    context: &CommandContext,
    dimension_argument: Option<&str>,
) -> Result<
    std::sync::Arc<crate::world::World>,
    crate::command::errors::command_syntax_error::CommandSyntaxError,
> {
    let Some(dimension_argument) = dimension_argument else {
        return Ok(context.source.world().clone());
    };
    let key = context.get_argument::<ResourceKey>(dimension_argument)?;
    let dimension_name = key.identifier.to_string();
    context
        .source
        .server()
        .worlds
        .load()
        .iter()
        .find(|world| world.dimension.minecraft_name == dimension_name)
        .cloned()
        .ok_or_else(|| {
            INVALID_DIMENSION_ERROR.create_without_context(TextComponent::text(dimension_name))
        })
}

struct ClonedBlock {
    src_pos: BlockPos,
    dest_pos: BlockPos,
    state_id: BlockStateId,
    block_entity_nbt: Option<NbtCompound>,
}

impl CommandExecutor for CloneExecutor {
    #[expect(clippy::too_many_lines)]
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let begin = BlockPosArgumentType::get_block_pos(context, ARG_BEGIN)?;
        let end = BlockPosArgumentType::get_block_pos(context, ARG_END)?;
        let dest = BlockPosArgumentType::get_block_pos(context, ARG_DEST)?;
        let source_world = world_from_dimension_argument(context, self.source_dimension_argument)?;
        let destination_world =
            world_from_dimension_argument(context, self.target_dimension_argument)?;
        let same_world = Arc::ptr_eq(&source_world, &destination_world);

        let filter_block = if self.has_filter {
            Some(BlockPredicateArgumentType::get(context, ARG_FILTER)?)
        } else {
            None
        };

        let min_x = begin.0.x.min(end.0.x);
        let max_x = begin.0.x.max(end.0.x);
        let min_y = begin.0.y.min(end.0.y);
        let max_y = begin.0.y.max(end.0.y);
        let min_z = begin.0.z.min(end.0.z);
        let max_z = begin.0.z.max(end.0.z);

        let size_x = max_x - min_x + 1;
        let size_y = max_y - min_y + 1;
        let size_z = max_z - min_z + 1;

        let volume = i64::from(size_x) * i64::from(size_y) * i64::from(size_z);
        let max_block_modifications = context
            .source
            .world()
            .level_info
            .load()
            .game_rules
            .max_block_modifications;

        let dest_min_x = dest.0.x;
        let dest_min_y = dest.0.y;
        let dest_min_z = dest.0.z;
        let dest_max_x = dest_min_x + size_x - 1;
        let dest_max_y = dest_min_y + size_y - 1;
        let dest_max_z = dest_min_z + size_z - 1;

        let overlap = !(dest_max_x < min_x
            || dest_min_x > max_x
            || dest_max_y < min_y
            || dest_min_y > max_y
            || dest_max_z < min_z
            || dest_min_z > max_z);

        // vanilla `CloneCommands.Mode`: FORCE and MOVE may overlap, NORMAL may not
        if same_world && overlap && !matches!(self.clone_mode, CloneMode::Force | CloneMode::Move) {
            return Err(OVERLAP_ERROR.create_without_context());
        }

        // vanilla checks the overlap before the area size
        if volume > max_block_modifications {
            return Err(TOOBIG_ERROR.create_without_context_args_slice(&[
                TextComponent::text(max_block_modifications.to_string()),
                TextComponent::text(volume.to_string()),
            ]));
        }

        let limit_check_pos_1 = BlockPos::new(min_x, min_y, min_z);
        let limit_check_pos_2 = BlockPos::new(max_x, max_y, max_z);
        let limit_check_pos_3 = BlockPos::new(dest_min_x, dest_min_y, dest_min_z);
        let limit_check_pos_4 = BlockPos::new(dest_max_x, dest_max_y, dest_max_z);

        if !source_world.is_in_build_limit(limit_check_pos_1)
            || !source_world.is_in_build_limit(limit_check_pos_2)
            || !destination_world.is_in_build_limit(limit_check_pos_3)
            || !destination_world.is_in_build_limit(limit_check_pos_4)
        {
            return Err(OUT_OF_WORLD_ERROR.create_without_context());
        }

        for cx in (min_x >> 4)..=(max_x >> 4) {
            for cz in (min_z >> 4)..=(max_z >> 4) {
                let chunk_pos = Vector2::new(cx, cz);
                if source_world
                    .level
                    .read_chunk_sync(&chunk_pos, |_| ())
                    .is_none()
                {
                    return Err(NOT_LOADED_ERROR.create_without_context());
                }
            }
        }

        for cx in (dest_min_x >> 4)..=(dest_max_x >> 4) {
            for cz in (dest_min_z >> 4)..=(dest_max_z >> 4) {
                let chunk_pos = Vector2::new(cx, cz);
                if destination_world
                    .level
                    .read_chunk_sync(&chunk_pos, |_| ())
                    .is_none()
                {
                    return Err(NOT_LOADED_ERROR.create_without_context());
                }
            }
        }

        let mut blocks_to_clone = Vec::new();

        for x in 0..size_x {
            for y in 0..size_y {
                for z in 0..size_z {
                    let src_pos = BlockPos::new(min_x + x, min_y + y, min_z + z);
                    let dest_pos = BlockPos::new(dest_min_x + x, dest_min_y + y, dest_min_z + z);

                    let state_id = source_world.get_block_state_id(&src_pos);

                    let should_clone = match self.mask_mode {
                        MaskMode::Replace => true,
                        MaskMode::Masked => !pumpkin_data::block_properties::is_air(state_id),
                        MaskMode::Filtered => filter_block.as_ref().is_some_and(|f| {
                            f.test(state_id, || source_world.get_block_entity_nbt(&src_pos))
                        }),
                    };

                    if should_clone {
                        let block_entity_nbt = source_world.get_block_entity(&src_pos).map(|be| {
                            let mut nbt = NbtCompound::new();
                            be.write_internal(&mut nbt);
                            nbt
                        });

                        blocks_to_clone.push(ClonedBlock {
                            src_pos,
                            dest_pos,
                            state_id,
                            block_entity_nbt,
                        });
                    }
                }
            }
        }

        let mut count = 0;
        let block_flags = if self.strict {
            BlockFlags::NOTIFY_LISTENERS
                | BlockFlags::SKIP_DROPS
                | BlockFlags::SKIP_BLOCK_ENTITY_REPLACED_CALLBACK
                | BlockFlags::SKIP_BLOCK_ADDED_CALLBACK
                | BlockFlags::UPDATE_KNOWN_SHAPE
        } else {
            BlockFlags::NOTIFY_ALL
        };
        for block in &blocks_to_clone {
            destination_world.set_block_state(&block.dest_pos, block.state_id, block_flags);

            if let Some(nbt) = &block.block_entity_nbt {
                let mut new_nbt = nbt.clone();
                new_nbt.put_int("x", block.dest_pos.0.x);
                new_nbt.put_int("y", block.dest_pos.0.y);
                new_nbt.put_int("z", block.dest_pos.0.z);

                if let Some(be) = crate::block::entities::block_entity_from_nbt(&new_nbt) {
                    destination_world.add_block_entity(be);
                }
            }

            count += 1;
        }

        if count == 0 {
            return Err(FAILED_ERROR.create_without_context());
        }

        // vanilla clears every source position first and then places the destinations: only a source that some
        // placement wrote to keeps its new block (not merely a source inside the destination box)
        let written: std::collections::HashSet<BlockPos> =
            blocks_to_clone.iter().map(|b| b.dest_pos).collect();
        let is_dest_pos = |pos: &BlockPos| written.contains(pos);

        if self.clone_mode == CloneMode::Move {
            for block in &blocks_to_clone {
                if !same_world || !is_dest_pos(&block.src_pos) {
                    source_world.set_block_state(&block.src_pos, BlockStateId::AIR, block_flags);
                }
            }
        }

        // block changes are sent at the end of the tick, not per command

        context.source.send_feedback(
            TextComponent::translate_cross(
                translation::java::COMMANDS_CLONE_SUCCESS,
                translation::bedrock::COMMANDS_CLONE_SUCCESS,
                [TextComponent::text(count.to_string())],
            ),
            true,
        );

        Ok(count)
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

    let mode_branch =
        |name: &'static str, mask_mode, strict, source_dimension, target_dimension| {
            literal(name)
                .executes(clone_executor(
                    mask_mode,
                    CloneMode::Normal,
                    false,
                    strict,
                    source_dimension,
                    target_dimension,
                ))
                .then(literal("force").executes(clone_executor(
                    mask_mode,
                    CloneMode::Force,
                    false,
                    strict,
                    source_dimension,
                    target_dimension,
                )))
                .then(literal("move").executes(clone_executor(
                    mask_mode,
                    CloneMode::Move,
                    false,
                    strict,
                    source_dimension,
                    target_dimension,
                )))
                .then(literal("normal").executes(clone_executor(
                    mask_mode,
                    CloneMode::Normal,
                    false,
                    strict,
                    source_dimension,
                    target_dimension,
                )))
        };
    let filtered_branch = |strict, source_dimension, target_dimension| {
        literal("filtered").then(
            argument(ARG_FILTER, BlockPredicateArgumentType)
                .executes(clone_executor(
                    MaskMode::Filtered,
                    CloneMode::Normal,
                    true,
                    strict,
                    source_dimension,
                    target_dimension,
                ))
                .then(literal("force").executes(clone_executor(
                    MaskMode::Filtered,
                    CloneMode::Force,
                    true,
                    strict,
                    source_dimension,
                    target_dimension,
                )))
                .then(literal("move").executes(clone_executor(
                    MaskMode::Filtered,
                    CloneMode::Move,
                    true,
                    strict,
                    source_dimension,
                    target_dimension,
                )))
                .then(literal("normal").executes(clone_executor(
                    MaskMode::Filtered,
                    CloneMode::Normal,
                    true,
                    strict,
                    source_dimension,
                    target_dimension,
                ))),
        )
    };

    let destination_branch = |source_dimension, target_dimension| {
        let strict = literal("strict")
            .executes(clone_executor(
                MaskMode::Replace,
                CloneMode::Normal,
                false,
                true,
                source_dimension,
                target_dimension,
            ))
            .then(mode_branch(
                "replace",
                MaskMode::Replace,
                true,
                source_dimension,
                target_dimension,
            ))
            .then(mode_branch(
                "masked",
                MaskMode::Masked,
                true,
                source_dimension,
                target_dimension,
            ))
            .then(filtered_branch(true, source_dimension, target_dimension));

        argument(ARG_DEST, BlockPosArgumentType)
            .executes(clone_executor(
                MaskMode::Replace,
                CloneMode::Normal,
                false,
                false,
                source_dimension,
                target_dimension,
            ))
            .then(mode_branch(
                "replace",
                MaskMode::Replace,
                false,
                source_dimension,
                target_dimension,
            ))
            .then(mode_branch(
                "masked",
                MaskMode::Masked,
                false,
                source_dimension,
                target_dimension,
            ))
            .then(filtered_branch(false, source_dimension, target_dimension))
            .then(strict)
    };

    let target_dimension_branch = |source_dimension| {
        literal("to").then(
            argument(
                ARG_TARGET_DIMENSION,
                ResourceKeyArgument(DIMENSION_REGISTRY),
            )
            .then(destination_branch(
                source_dimension,
                Some(ARG_TARGET_DIMENSION),
            )),
        )
    };
    let begin_end_branch = |source_dimension| {
        argument(ARG_BEGIN, BlockPosArgumentType).then(
            argument(ARG_END, BlockPosArgumentType)
                .then(destination_branch(source_dimension, None))
                .then(target_dimension_branch(source_dimension)),
        )
    };

    dispatcher.register(
        command("clone", DESCRIPTION)
            .requires(PERMISSION)
            .then(begin_end_branch(None))
            .then(
                literal("from").then(
                    argument(
                        ARG_SOURCE_DIMENSION,
                        ResourceKeyArgument(DIMENSION_REGISTRY),
                    )
                    .then(begin_end_branch(Some(ARG_SOURCE_DIMENSION))),
                ),
            ),
    );
}
