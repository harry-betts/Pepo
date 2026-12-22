use pumpkin_data::block_properties::ObserverLikeProperties;
use pumpkin_data::translation;
use pumpkin_data::{Block, BlockStateId, FacingExt};
use pumpkin_util::PermissionLvl;
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::math::vector2::Vector2;
use pumpkin_util::math::vector3::Vector3;
use pumpkin_util::permission::{Permission, PermissionDefault, PermissionRegistry};
use pumpkin_util::text::TextComponent;
use pumpkin_world::world::BlockFlags;

use crate::command::argument_builder::{
    ArgumentBuilder, RequiredArgumentBuilder, argument, command, literal,
};
use crate::command::argument_types::block::BlockStateArgumentType;
use crate::command::argument_types::block_predicate::{BlockPredicate, BlockPredicateArgumentType};
use crate::command::argument_types::coordinates::block_pos::BlockPosArgumentType;
use crate::command::context::command_context::CommandContext;
use crate::command::context::command_source::CommandSource;
use crate::command::errors::command_syntax_error::CommandSyntaxError;
use crate::command::errors::error_types::CommandErrorType;
use crate::command::node::dispatcher::CommandDispatcher;
use crate::command::node::{CommandExecutor, CommandExecutorResult};

const DESCRIPTION: &str = "Fills all or parts of a region with a specific block.";
const PERMISSION: &str = "minecraft:command.fill";

const ERROR_AREA_TOO_LARGE: CommandErrorType<2> = CommandErrorType::new(
    translation::java::COMMANDS_FILL_TOOBIG,
    translation::java::COMMANDS_FILL_TOOBIG,
);

const ERROR_FAILED: CommandErrorType<0> = CommandErrorType::new(
    translation::java::COMMANDS_FILL_FAILED,
    translation::java::COMMANDS_FILL_FAILED,
);

#[derive(Clone, Copy, PartialEq, Eq)]
enum FillMode {
    Replace,
    Outline,
    Hollow,
    Destroy,
    Keep,
}

#[derive(Clone, Copy)]
enum FilterMode {
    None,
    WithFilter,
    KeepAir,
}

#[expect(clippy::too_many_lines)]
#[expect(
    clippy::too_many_arguments,
    reason = "the arguments are the ones the vanilla method takes"
)]
fn fill_blocks(
    source: &CommandSource,
    from: BlockPos,
    to: BlockPos,
    target_block: &'static Block,
    target_state: Option<pumpkin_data::BlockStateId>,
    mode: FillMode,
    filter: Option<&BlockPredicate>,
    strict: bool,
) -> Result<i32, CommandSyntaxError> {
    let min_x = from.0.x.min(to.0.x);
    let min_y = from.0.y.min(to.0.y);
    let min_z = from.0.z.min(to.0.z);
    let max_x = from.0.x.max(to.0.x);
    let max_y = from.0.y.max(to.0.y);
    let max_z = from.0.z.max(to.0.z);

    let x_span = i64::from(max_x - min_x + 1);
    let y_span = i64::from(max_y - min_y + 1);
    let z_span = i64::from(max_z - min_z + 1);
    let area = x_span * y_span * z_span;

    let world = source.world().clone();
    let max_block_modifications = {
        let level_info = world.level_info.load();
        level_info.game_rules.max_block_modifications
    };

    if area > max_block_modifications {
        return Err(ERROR_AREA_TOO_LARGE.create_without_context(
            TextComponent::text(max_block_modifications.to_string()),
            TextComponent::text(area.to_string()),
        ));
    }

    let target_state_id = target_state.unwrap_or(target_block.default_state.id);
    let mut changed_positions = Vec::new();
    let mut deferred_portal_cells: Vec<(BlockPos, BlockStateId)> = Vec::new();

    // vanilla `destroyBlock` runs for every position before it is placed over. It must happen here: the chunk closure
    // below holds the section read lock, and breaking a block there needs the write lock (deadlock).
    let mut destroyed_unplaced = 0i32;
    if matches!(mode, FillMode::Destroy) {
        for y in min_y..=max_y {
            for z in min_z..=max_z {
                for x in min_x..=max_x {
                    let pos = BlockPos(Vector3::new(x, y, z));
                    let old_id = world.get_block_state_id(&pos);
                    let old_block = Block::from_state_id(old_id);
                    if !old_block.is_air()
                        && old_block.id != Block::WATER.id
                        && old_block.id != Block::LAVA.id
                    {
                        world.break_block(
                            &pos,
                            None,
                            // vanilla `destroyBlock(pos, true)`: the destroyed block drops its loot
                            BlockFlags::NOTIFY_ALL | BlockFlags::FORCE_STATE,
                        );
                        // placing air on the air that is now there changes nothing, but the destroyed block still counts
                        if target_state_id == BlockStateId::AIR {
                            destroyed_unplaced += 1;
                        }
                    }
                }
            }
        }
    }

    // Vanilla places position by position (`BlockPos.betweenClosed`: x fastest, then y, then z) and every `setBlock` (flags 2|256,
    // no UPDATE_KNOWN_SHAPE) runs the shape updates of its neighbours at once. A neighbour inside the box that the loop has not
    // reached yet (east, up, south) still holds its old block then, so a block losing its support (a pressure plate, torch or
    // flower on a floor being removed) pops with its drops before the loop overwrites it. The batch below writes every position
    // before any shape update runs, so the positions with such a neighbour are placed one by one here, in vanilla order.
    let planned_state = |pos: &BlockPos, current: BlockStateId| -> Option<BlockStateId> {
        let is_edge = pos.0.x == min_x
            || pos.0.x == max_x
            || pos.0.y == min_y
            || pos.0.y == max_y
            || pos.0.z == min_z
            || pos.0.z == max_z;
        let state_id = match mode {
            FillMode::Keep => Block::from_state_id(current)
                .is_air()
                .then_some(target_state_id)?,
            FillMode::Outline => is_edge.then_some(target_state_id)?,
            FillMode::Hollow if !is_edge => BlockStateId::AIR,
            _ => target_state_id,
        };
        if mode != FillMode::Keep
            && let Some(f) = filter
            && !f.test(current, || world.get_block_entity_nbt(pos))
        {
            return None;
        }
        (state_id != current).then_some(state_id)
    };
    // whether a neighbour the vanilla loop reaches later (east, up, south) reacts to this cell being replaced
    let loses_later_neighbour = |x: i32, y: i32, z: i32| -> bool {
        [(1, 0, 0), (0, 1, 0), (0, 0, 1)]
            .iter()
            .any(|&(dx, dy, dz)| {
                let n = BlockPos(Vector3::new(x + dx, y + dy, z + dz));
                if n.0.x > max_x || n.0.y > max_y || n.0.z > max_z {
                    return false;
                }
                let n_state = world.get_block_state(&n);
                // an observer the loop has not reached yet watches this cell: vanilla's shape update
                // reaches it while it is still there, so it schedules its pulse before it is replaced
                // (the tick survives the replacement and fires for an observer placed back there)
                let observes_pos = Block::from_state_id(n_state.id) == &Block::OBSERVER && {
                    let props = ObserverLikeProperties::from_state_id(n_state.id);
                    let o = props.facing.to_block_direction().to_offset();
                    !props.powered && (o.x, o.y, o.z) == (-dx, -dy, -dz)
                };
                !n_state.is_air()
                    && (!n_state.is_full_cube() || observes_pos)
                    && planned_state(&n, n_state.id).is_some()
            })
    };
    let mut placed_in_order: Vec<(BlockPos, BlockStateId)> = Vec::new();
    if !strict && mode != FillMode::Destroy {
        for z in min_z..=max_z {
            for y in min_y..=max_y {
                for x in min_x..=max_x {
                    let pos = BlockPos(Vector3::new(x, y, z));
                    // a block that is placed here ahead of the batch updates its neighbours at once, also the ones the loop
                    // passed without placing them: a cell that reacts to shape updates (not a full cube) and comes before
                    // such a cell is placed here as well, as vanilla has replaced it by then (a stalactite under a block
                    // with water on top: the block went first, the stalactite scheduled its fall and the tick fired for
                    // the stalactite a later `setblock` put back)
                    let loses_neighbour = loses_later_neighbour(x, y, z) || {
                        let own = world.get_block_state(&pos);
                        !own.is_air()
                            && !own.is_full_cube()
                            && planned_state(&pos, own.id).is_some()
                            && [(1, 0, 0), (0, 1, 0), (0, 0, 1)]
                                .iter()
                                .any(|&(dx, dy, dz)| {
                                    let (nx, ny, nz) = (x + dx, y + dy, z + dz);
                                    nx <= max_x
                                        && ny <= max_y
                                        && nz <= max_z
                                        && {
                                            let n = BlockPos(Vector3::new(nx, ny, nz));
                                            planned_state(&n, world.get_block_state_id(&n))
                                                .is_some()
                                        }
                                        && loses_later_neighbour(nx, ny, nz)
                                })
                    };
                    if !loses_neighbour {
                        continue;
                    }
                    let current = world.get_block_state_id(&pos);
                    if Block::from_state_id(current).id == Block::NETHER_PORTAL.id {
                        continue;
                    }
                    let Some(state_id) = planned_state(&pos, current) else {
                        continue;
                    };
                    // vanilla `BlockInput.place` with `UPDATE_SKIP_BLOCK_ENTITY_SIDEEFFECTS` (256): a replaced container
                    // keeps its contents to itself (no item drops), like the batch write below
                    world.set_block_state(
                        &pos,
                        state_id,
                        BlockFlags::NOTIFY_LISTENERS
                            | BlockFlags::SKIP_BLOCK_ENTITY_REPLACED_CALLBACK,
                    );
                    placed_in_order.push((pos, current));
                }
            }
        }
    }

    let min_chunk_x = min_x >> 4;
    let max_chunk_x = max_x >> 4;
    let min_chunk_z = min_z >> 4;
    let max_chunk_z = max_z >> 4;

    for chunk_x in min_chunk_x..=max_chunk_x {
        for chunk_z in min_chunk_z..=max_chunk_z {
            let chunk_pos = Vector2::new(chunk_x, chunk_z);
            let local_start_x = (min_x - (chunk_x << 4)).clamp(0, 15) as usize;
            let local_end_x = (max_x - (chunk_x << 4)).clamp(0, 15) as usize;
            let local_start_z = (min_z - (chunk_z << 4)).clamp(0, 15) as usize;
            let local_end_z = (max_z - (chunk_z << 4)).clamp(0, 15) as usize;

            let result = world.level.read_chunk_sync(&chunk_pos, |chunk| {
                let mut updates_for_chunk = Vec::new();
                let mut block_entities_to_remove = Vec::new();
                let mut portal_cells = Vec::new();
                let min_y_chunk = chunk.section.min_y;

                {
                    let block_sections = chunk
                        .section
                        .block_sections
                        .read()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);

                    for y in min_y..=max_y {
                        let y_rel = y - min_y_chunk;
                        if y_rel < 0 {
                            continue;
                        }
                        let rel_y = y_rel as usize;
                        let section_index = rel_y / pumpkin_world::chunk::CHUNK_WIDTH;
                        let sub_y = rel_y % pumpkin_world::chunk::CHUNK_WIDTH;

                        let Some(section) = block_sections.get(section_index) else {
                            continue;
                        };

                        for rel_z in local_start_z..=local_end_z {
                            for rel_x in local_start_x..=local_end_x {
                                let global_x = (chunk_x << 4) + rel_x as i32;
                                let global_z = (chunk_z << 4) + rel_z as i32;
                                let pos = BlockPos(Vector3::new(global_x, y, global_z));

                                let current_state_id = section.get(rel_x, sub_y, rel_z);
                                let current_block = Block::from_state_id(current_state_id);

                                match mode {
                                    FillMode::Keep => {
                                        if !current_block.is_air() {
                                            continue;
                                        }
                                    }
                                    _ => {
                                        if let Some(f) = filter
                                            && !f.test(current_state_id, || {
                                                world.get_block_entity_nbt_in_chunk(chunk, &pos)
                                            })
                                        {
                                            continue;
                                        }
                                    }
                                }

                                let is_edge = global_x == min_x
                                    || global_x == max_x
                                    || y == min_y
                                    || y == max_y
                                    || global_z == min_z
                                    || global_z == max_z;

                                let block_to_place = match mode {
                                    FillMode::Outline => is_edge.then_some(target_state_id),
                                    FillMode::Hollow => {
                                        if is_edge {
                                            Some(target_state_id)
                                        } else {
                                            Some(BlockStateId::AIR)
                                        }
                                    }
                                    FillMode::Replace | FillMode::Keep | FillMode::Destroy => {
                                        Some(target_state_id)
                                    }
                                };

                                // vanilla `LevelChunk.setBlockState` ignores an air-like state written into a section
                                // that holds only air (`cave_air` / `void_air` over `air`): not placed, not counted
                                if let Some(state_id) = block_to_place
                                    && state_id != current_state_id
                                    && pumpkin_data::block_properties::is_air(state_id)
                                    && pumpkin_data::block_properties::is_air(current_state_id)
                                    && section.non_air_block_count() == 0
                                {
                                    continue;
                                }
                                if let Some(state_id) = block_to_place {
                                    // a nether portal block that is replaced makes its neighbours remove themselves (shape update)
                                    // before the loop reaches them, so these cells are placed one by one after the batch
                                    if current_block.id == Block::NETHER_PORTAL.id
                                        && Block::from_state_id(state_id).id
                                            != Block::NETHER_PORTAL.id
                                    {
                                        portal_cells.push((pos, state_id));
                                        continue;
                                    }
                                    // vanilla `LevelChunk.setBlockState` keeps the block entity when the block stays the same
                                    // block (and returns early, changing nothing, for an identical state)
                                    if current_block.default_state.block_entity_type != u16::MAX
                                        && current_block.id != Block::from_state_id(state_id).id
                                    {
                                        block_entities_to_remove.push(pos);
                                    }
                                    updates_for_chunk.push((rel_x, y, rel_z, state_id, pos));
                                }
                            }
                        }
                    }
                }

                if updates_for_chunk.is_empty() {
                    return (Vec::new(), block_entities_to_remove, portal_cells);
                }

                let batch_inputs = updates_for_chunk
                    .iter()
                    .map(|&(rx, y, rz, sid, _)| (rx, y, rz, sid));
                // One result per input, since every queued position is inside an existing section.
                let replaced = chunk.set_blocks_batch(batch_inputs);

                let chunk_changed = updates_for_chunk
                    .into_iter()
                    .zip(replaced)
                    .map(|((_, _, _, new_id, pos), (_, _, _, old_id))| (pos, old_id, new_id))
                    // vanilla only counts (and updates) the positions whose state really changed
                    .filter(|&(_, old_id, new_id)| old_id != new_id)
                    .collect::<Vec<_>>();

                (chunk_changed, block_entities_to_remove, portal_cells)
            });

            if let Some((chunk_changed, be_to_remove, portal_cells)) = result {
                deferred_portal_cells.extend(portal_cells);
                for pos in be_to_remove {
                    world.remove_block_entity(&pos);
                }
                changed_positions.extend(chunk_changed);
            }
        }
    }

    // vanilla `BlockPos.betweenClosed` order: x fastest, then y, then z
    deferred_portal_cells.sort_by_key(|(pos, _)| (pos.0.z, pos.0.y, pos.0.x));
    let mut portal_placed = 0i32;
    for (pos, state_id) in deferred_portal_cells {
        // vanilla tests the filter when the loop reaches the position: a portal block that a neighbour's shape update already
        // removed is placed over only when the fill would replace what is there now
        let current = world.get_block_state_id(&pos);
        if current != state_id && Block::from_state_id(current) != &Block::NETHER_PORTAL {
            let applies = match mode {
                FillMode::Keep => Block::from_state_id(current).is_air(),
                _ => filter.is_none_or(|f| f.test(current, || None)),
            };
            if !applies {
                continue;
            }
        }
        if current == state_id {
            continue;
        }
        // `on_state_replaced` (portal POI removal) needs the neighbour flag
        world.set_block_state(&pos, state_id, BlockFlags::NOTIFY_ALL);
        portal_placed += 1;
    }
    let count = changed_positions.len() as i32
        + placed_in_order.len() as i32
        + destroyed_unplaced
        + portal_placed;
    if count == 0 {
        return Err(ERROR_FAILED.create_without_context());
    }

    // The batch write bypasses `World::set_block_state`, so the light engine must be told about every change
    // (otherwise a filled roof never darkens the sky light below it and removed light sources keep glowing).
    for &(pos, old_id, new_id) in &changed_positions {
        let (old_state, new_state) = (old_id.to_state(), new_id.to_state());
        if pumpkin_world::lighting::LightEngine::has_different_light_properties(
            old_state, new_state,
        ) {
            world
                .level
                .light_engine
                .defer_lighting_at(pos, old_state, new_state);
        }
    }

    // The batch write bypasses `World::set_block_state`, so the points of interest (portals, beds, workstations, ...) of every
    // changed block are updated here
    for &(pos, old_id, new_id) in &changed_positions {
        world.update_poi(&pos, old_id, new_id);
    }

    // Queued before the callbacks so blocks they change, such as a golem clearing its
    // pattern, reach clients in their final state.
    let client_updates = changed_positions
        .iter()
        .map(|&(pos, _, new_id)| (pos, new_id))
        .collect::<Vec<_>>();
    world.queue_block_updates(&client_updates);

    // The batch write bypasses `World::set_block_state`, so defer the lighting update of every changed block here (torches
    // placed by `/fill` must emit light, opaque blocks must shadow).
    for &(pos, old_id, new_id) in &changed_positions {
        let (old_state, new_state) = (old_id.to_state(), new_id.to_state());
        if pumpkin_world::lighting::LightEngine::has_different_light_properties(
            old_state, new_state,
        ) {
            world
                .level
                .light_engine
                .defer_lighting_at(pos, old_state, new_state);
        }
    }

    // Vanilla runs onPlace for every placed block unless strict sets UPDATE_SKIP_ON_PLACE.
    if !strict {
        // the positions placed one by one (in vanilla order) are part of the final neighbour update pass as well
        let mut neighbour_updates = placed_in_order;
        neighbour_updates.extend(
            changed_positions
                .iter()
                .map(|&(pos, old_id, _)| (pos, old_id)),
        );
        neighbour_updates.sort_by_key(|(pos, _)| (pos.0.z, pos.0.y, pos.0.x));
        // The batch above collects chunk by chunk, layer by layer. Vanilla places in `betweenClosed` order (x fastest, then
        // y, then z), and that order decides which scheduled ticks run first (water refilling around a sponge).
        changed_positions.sort_by_key(|(pos, _, _)| (pos.0.z, pos.0.y, pos.0.x));
        for (pos, old_id, new_id) in changed_positions {
            let new_block = Block::from_state_id(new_id);
            if Block::from_state_id(old_id) != new_block
                && world.get_block(&pos) == new_block
                && !super::setblock::creates_partner_on_placed(new_block)
            {
                world.on_block_placed(&pos, new_block, new_id, old_id, false);
            }
            // vanilla `BlockInput.place` (flags 2|256, no UPDATE_KNOWN_SHAPE) first runs `Block.updateFromNeighbourShapes` on the
            // placed state: it connects fences / panes and lets blocks schedule their ticks (a dry coral block, a fluid-sensitive
            // plant). A state written with explicit properties keeps them (`overwriteWithDefinedProperties`), so it is only
            // run for its side effects.
            let mut new_id = new_id;
            if world.get_block_state_id(&pos) == new_id {
                let updated = world.update_from_neighbor_shapes(new_id, &pos);
                if target_state.is_none()
                    && updated != new_id
                    && !pumpkin_data::block_properties::is_air(updated)
                    && world.get_block_state_id(&pos) == new_id
                {
                    world.set_block_state(
                        &pos,
                        updated,
                        BlockFlags::NOTIFY_LISTENERS | BlockFlags::FORCE_STATE,
                    );
                    new_id = updated;
                }
            }
            // vanilla `fill` places with flags 2|256 (no UPDATE_KNOWN_SHAPE): every placed block runs the shape updates of
            // `Level.setBlock` (neighbours such as portals, torches or fences re-validate themselves)
            if old_id != new_id && world.get_block_state_id(&pos) == new_id {
                world.update_shapes_after_set(
                    &pos,
                    Block::from_state_id(old_id),
                    old_id,
                    new_block,
                    new_id,
                    BlockFlags::NOTIFY_LISTENERS,
                );
            }
        }
        // vanilla `FillCommand`: once every position is placed, `updateNeighboursOnBlockSet` runs for each changed one
        for (pos, old_id) in neighbour_updates {
            world.update_neighbours_on_block_set(&pos, old_id);
        }
    }
    // block changes are sent at the end of the tick (batched per section), not per command

    source.send_feedback(
        TextComponent::translate_cross(
            translation::java::COMMANDS_FILL_SUCCESS,
            translation::java::COMMANDS_FILL_SUCCESS,
            [TextComponent::text(count.to_string())],
        ),
        true,
    );

    Ok(count)
}

struct FillExecutor {
    mode: FillMode,
    filter_mode: FilterMode,
    strict: bool,
}

impl CommandExecutor for FillExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let from = BlockPosArgumentType::get_loaded_block_pos(context, "from")?;
        let to = BlockPosArgumentType::get_loaded_block_pos(context, "to")?;
        let input = BlockStateArgumentType::get(context, "block")?;
        let block = input.block;

        let filter = if matches!(self.filter_mode, FilterMode::WithFilter) {
            Some(BlockPredicateArgumentType::get(context, "filter")?)
        } else {
            None
        };

        fill_blocks(
            &context.source,
            from,
            to,
            block,
            Some(input.state_id),
            self.mode,
            filter.as_ref(),
            self.strict,
        )
    }
}

fn wrap_with_mode(builder: RequiredArgumentBuilder, has_filter: bool) -> RequiredArgumentBuilder {
    let filter_mode = if has_filter {
        FilterMode::WithFilter
    } else {
        FilterMode::None
    };

    builder
        .executes(FillExecutor {
            mode: FillMode::Replace,
            filter_mode,
            strict: false,
        })
        .then(literal("outline").executes(FillExecutor {
            mode: FillMode::Outline,
            filter_mode,
            strict: false,
        }))
        .then(literal("hollow").executes(FillExecutor {
            mode: FillMode::Hollow,
            filter_mode,
            strict: false,
        }))
        .then(literal("destroy").executes(FillExecutor {
            mode: FillMode::Destroy,
            filter_mode,
            strict: false,
        }))
        .then(literal("strict").executes(FillExecutor {
            mode: FillMode::Replace,
            filter_mode,
            strict: true,
        }))
}

pub fn register(dispatcher: &mut CommandDispatcher, registry: &PermissionRegistry) {
    registry.register_permission_or_panic(Permission::new(
        PERMISSION,
        DESCRIPTION,
        PermissionDefault::Op(PermissionLvl::Two),
    ));

    let filter_arg = wrap_with_mode(argument("filter", BlockPredicateArgumentType), true);

    let replace_literal = literal("replace")
        .executes(FillExecutor {
            mode: FillMode::Replace,
            filter_mode: FilterMode::None,
            strict: false,
        })
        .then(filter_arg);

    let keep_literal = literal("keep").executes(FillExecutor {
        mode: FillMode::Keep,
        filter_mode: FilterMode::KeepAir,
        strict: false,
    });

    let block_arg = wrap_with_mode(argument("block", BlockStateArgumentType), false)
        .then(replace_literal)
        .then(keep_literal);

    dispatcher.register(
        command("fill", DESCRIPTION).requires(PERMISSION).then(
            argument("from", BlockPosArgumentType)
                .then(argument("to", BlockPosArgumentType).then(block_arg)),
        ),
    );
}
