use crate::command::argument_builder::{ArgumentBuilder, argument, command, literal};
use crate::command::argument_types::coordinates::Coordinates;
use crate::command::argument_types::coordinates::column_pos::ColumnPosArgumentType;
use crate::command::context::command_context::CommandContext;
use crate::command::errors::error_types::CommandErrorType;
use crate::command::node::dispatcher::CommandDispatcher;
use crate::command::node::{CommandExecutor, CommandExecutorResult};
use pumpkin_data::translation;
use pumpkin_util::PermissionLvl;
use pumpkin_util::math::vector2::Vector2;
use pumpkin_util::permission::{Permission, PermissionDefault, PermissionRegistry};
use pumpkin_util::text::TextComponent;

const DESCRIPTION: &str = "Constantly load chunks in the world.";
const PERMISSION: &str = "minecraft:command.forceload";

static ERROR_FAILED_ADD: CommandErrorType<0> = CommandErrorType::new(
    translation::java::COMMANDS_FORCELOAD_ADDED_FAILURE,
    translation::java::COMMANDS_FORCELOAD_ADDED_FAILURE,
);
static ERROR_FAILED_REMOVE: CommandErrorType<0> = CommandErrorType::new(
    translation::java::COMMANDS_FORCELOAD_REMOVED_FAILURE,
    translation::java::COMMANDS_FORCELOAD_REMOVED_FAILURE,
);
static ERROR_NOT_TICKING: CommandErrorType<2> = CommandErrorType::new(
    translation::java::COMMANDS_FORCELOAD_QUERY_FAILURE,
    translation::java::COMMANDS_FORCELOAD_QUERY_FAILURE,
);
static ERROR_TOO_MANY: CommandErrorType<2> = CommandErrorType::new(
    translation::java::COMMANDS_FORCELOAD_TOOBIG,
    translation::java::COMMANDS_FORCELOAD_TOOBIG,
);
static ERROR_OUT_OF_WORLD: CommandErrorType<0> = CommandErrorType::new(
    translation::java::ARGUMENT_POS_OUTOFWORLD,
    translation::java::ARGUMENT_POS_OUTOFWORLD,
);

/// `ForceLoadCommand.MAX_CHUNK_LIMIT`.
const MAX_CHUNK_LIMIT: i64 = 256;
/// Column positions outside +-30,000,000 are rejected (`ForceLoadCommand.changeForceLoad`).
const WORLD_COORD_LIMIT: i32 = 30_000_000;

fn chunk_text(pos: Vector2<i32>) -> TextComponent {
    TextComponent::text(format!("[{}, {}]", pos.x, pos.y))
}

/// `ChunkPos.pack`: vanilla lists forced chunks sorted by this key.
const fn pack_chunk_pos(pos: Vector2<i32>) -> i64 {
    (pos.x as u32 as i64) | ((pos.y as i64) << 32)
}

/// `ForceLoadCommand.changeForceLoad`: only chunks whose forced state changed are counted and reported.
fn change_force_load(context: &CommandContext, add: bool) -> CommandExecutorResult {
    let from_pos = ColumnPosArgumentType::get_column_pos(context, "from")?;
    let to_pos = if context.get_argument::<Coordinates>("to").is_ok() {
        ColumnPosArgumentType::get_column_pos(context, "to")?
    } else {
        from_pos
    };
    let failure = if add {
        &ERROR_FAILED_ADD
    } else {
        &ERROR_FAILED_REMOVE
    };
    let world = context
        .source
        .world
        .as_ref()
        .ok_or_else(|| failure.create_without_context())?;

    let min_block_x = from_pos.0.x.min(to_pos.0.x);
    let min_block_z = from_pos.0.y.min(to_pos.0.y);
    let max_block_x = from_pos.0.x.max(to_pos.0.x);
    let max_block_z = from_pos.0.y.max(to_pos.0.y);
    if min_block_x < -WORLD_COORD_LIMIT
        || min_block_z < -WORLD_COORD_LIMIT
        || max_block_x >= WORLD_COORD_LIMIT
        || max_block_z >= WORLD_COORD_LIMIT
    {
        return Err(ERROR_OUT_OF_WORLD.create_without_context());
    }
    let (min_x, min_z) = (min_block_x >> 4, min_block_z >> 4);
    let (max_x, max_z) = (max_block_x >> 4, max_block_z >> 4);

    let total_chunks = (i64::from(max_x - min_x) + 1) * (i64::from(max_z - min_z) + 1);
    if total_chunks > MAX_CHUNK_LIMIT {
        return Err(ERROR_TOO_MANY.create_without_context(
            TextComponent::text(MAX_CHUNK_LIMIT.to_string()),
            TextComponent::text(total_chunks.to_string()),
        ));
    }

    let mut changed = Vec::new();
    {
        let mut forced = world
            .forced_chunks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for x in min_x..=max_x {
            for z in min_z..=max_z {
                let pos = Vector2::new(x, z);
                let did_change = if add {
                    forced.insert(pos)
                } else {
                    forced.remove(&pos)
                };
                if did_change {
                    changed.push(pos);
                }
            }
        }
    }
    if changed.is_empty() {
        return Err(failure.create_without_context());
    }
    if add {
        update_force_tickets(world, &changed, &[]);
    } else {
        update_force_tickets(world, &[], &changed);
    }
    world.update_active_chunks();
    if add {
        world.spawn_forced_entity_chunks(changed.clone());
    }
    // an unforced chunk keeps its (no longer ticking) entities until the chunk is unloaded by the sweep: vanilla still finds an
    // item of a chunk whose ticket was removed 35 ticks earlier (`l2_world.world12_forceload_lifecycle`, Age frozen at 6)

    let dimension_name = TextComponent::text(world.dimension.minecraft_name.to_string());
    let text = if let [only] = changed.as_slice() {
        let key = if add {
            translation::java::COMMANDS_FORCELOAD_ADDED_SINGLE
        } else {
            translation::java::COMMANDS_FORCELOAD_REMOVED_SINGLE
        };
        TextComponent::translate_cross(key, key, [chunk_text(*only), dimension_name])
    } else {
        let key = if add {
            translation::java::COMMANDS_FORCELOAD_ADDED_MULTIPLE
        } else {
            translation::java::COMMANDS_FORCELOAD_REMOVED_MULTIPLE
        };
        TextComponent::translate_cross(
            key,
            key,
            [
                TextComponent::text(changed.len().to_string()),
                dimension_name,
                chunk_text(Vector2::new(min_x, min_z)),
                chunk_text(Vector2::new(max_x, max_z)),
            ],
        )
    };
    context.source.send_feedback(text, true);

    Ok(changed.len() as i32)
}

struct ForceloadAddExecutor;

impl CommandExecutor for ForceloadAddExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        change_force_load(context, true)
    }
}

struct ForceloadRemoveExecutor;

impl CommandExecutor for ForceloadRemoveExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        change_force_load(context, false)
    }
}

struct ForceloadRemoveAllExecutor;

impl CommandExecutor for ForceloadRemoveAllExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let world = context
            .source
            .world
            .as_ref()
            .ok_or_else(|| ERROR_FAILED_REMOVE.create_without_context())?;

        let unforced: Vec<_> = {
            let mut forced = world
                .forced_chunks
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let unforced: Vec<_> = forced.drain().collect();
            drop(forced);
            update_force_tickets(world, &[], &unforced);
            unforced
        };

        world.update_active_chunks();
        let _ = unforced;

        let dimension_name = world.dimension.minecraft_name.to_string();

        let text = TextComponent::translate_cross(
            translation::java::COMMANDS_FORCELOAD_REMOVED_ALL,
            translation::java::COMMANDS_FORCELOAD_REMOVED_ALL,
            [TextComponent::text(dimension_name)],
        );
        context.source.send_feedback(text, true);

        Ok(0)
    }
}

/// `ForceLoadCommand.queryForceLoad`.
struct ForceloadQueryExecutor;

impl CommandExecutor for ForceloadQueryExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let pos = ColumnPosArgumentType::get_column_pos(context, "pos")?;
        let chunk_pos = Vector2::new(pos.0.x >> 4, pos.0.y >> 4);
        let world = context
            .source
            .world
            .as_ref()
            .ok_or_else(|| ERROR_FAILED_ADD.create_without_context())?;
        let dimension_name = TextComponent::text(world.dimension.minecraft_name.to_string());

        let is_forced = world
            .forced_chunks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .contains(&chunk_pos);
        if !is_forced {
            return Err(
                ERROR_NOT_TICKING.create_without_context(chunk_text(chunk_pos), dimension_name)
            );
        }
        context.source.send_feedback(
            TextComponent::translate_cross(
                translation::java::COMMANDS_FORCELOAD_QUERY_SUCCESS,
                translation::java::COMMANDS_FORCELOAD_QUERY_SUCCESS,
                [chunk_text(chunk_pos), dimension_name],
            ),
            false,
        );
        Ok(1)
    }
}

/// `ForceLoadCommand.listForceLoad`.
struct ForceloadListExecutor;

impl CommandExecutor for ForceloadListExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let world = context
            .source
            .world
            .as_ref()
            .ok_or_else(|| ERROR_FAILED_ADD.create_without_context())?;
        let dimension_name = world.dimension.minecraft_name.to_string();

        let mut all_forced: Vec<_> = world
            .forced_chunks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .copied()
            .collect();
        all_forced.sort_by_key(|pos| pack_chunk_pos(*pos));

        if all_forced.is_empty() {
            context.source.send_error(TextComponent::translate_cross(
                translation::java::COMMANDS_FORCELOAD_ADDED_NONE,
                translation::java::COMMANDS_FORCELOAD_ADDED_NONE,
                [TextComponent::text(dimension_name)],
            ));
            return Ok(0);
        }
        let list_str = all_forced
            .iter()
            .map(|pos| format!("[{}, {}]", pos.x, pos.y))
            .collect::<Vec<_>>()
            .join(", ");
        let text = if all_forced.len() == 1 {
            TextComponent::translate_cross(
                translation::java::COMMANDS_FORCELOAD_LIST_SINGLE,
                translation::java::COMMANDS_FORCELOAD_LIST_SINGLE,
                [
                    TextComponent::text(dimension_name),
                    TextComponent::text(list_str),
                ],
            )
        } else {
            TextComponent::translate_cross(
                translation::java::COMMANDS_FORCELOAD_LIST_MULTIPLE,
                translation::java::COMMANDS_FORCELOAD_LIST_MULTIPLE,
                [
                    TextComponent::text(all_forced.len().to_string()),
                    TextComponent::text(dimension_name),
                    TextComponent::text(list_str),
                ],
            )
        };
        context.source.send_feedback(text, false);
        Ok(all_forced.len() as i32)
    }
}

pub fn register(dispatcher: &mut CommandDispatcher, registry: &PermissionRegistry) {
    registry.register_permission_or_panic(Permission::new(
        PERMISSION,
        DESCRIPTION,
        PermissionDefault::Op(PermissionLvl::Two),
    ));

    let builder = command("forceload", DESCRIPTION)
        .requires(PERMISSION)
        .then(
            literal("add").then(
                argument("from", ColumnPosArgumentType)
                    .executes(ForceloadAddExecutor)
                    .then(argument("to", ColumnPosArgumentType).executes(ForceloadAddExecutor)),
            ),
        )
        .then(
            literal("remove")
                .then(literal("all").executes(ForceloadRemoveAllExecutor))
                .then(
                    argument("from", ColumnPosArgumentType)
                        .executes(ForceloadRemoveExecutor)
                        .then(
                            argument("to", ColumnPosArgumentType).executes(ForceloadRemoveExecutor),
                        ),
                ),
        )
        .then(
            literal("query")
                .executes(ForceloadListExecutor)
                .then(argument("pos", ColumnPosArgumentType).executes(ForceloadQueryExecutor)),
        );

    dispatcher.register(builder);
}

/// Vanilla `/forceload` holds a FORCED ticket: the chunk is loaded and stays loaded (and ticking)
/// until it is removed. Marking the chunk active alone lets the chunk system unload it, which
/// freezes or loses its scheduled ticks.
fn update_force_tickets(
    world: &crate::world::World,
    added: &[Vector2<i32>],
    removed: &[Vector2<i32>],
) {
    if added.is_empty() && removed.is_empty() {
        return;
    }
    let mut chunk_loading = world
        .level
        .chunk_loading
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    for pos in added {
        chunk_loading.add_force_ticket(*pos);
    }
    for pos in removed {
        chunk_loading.remove_force_ticket(*pos);
    }
    chunk_loading.send_change();
}
