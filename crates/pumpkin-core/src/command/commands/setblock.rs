use pumpkin_data::{Block, translation};
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_util::PermissionLvl;
use pumpkin_util::permission::{Permission, PermissionDefault, PermissionRegistry};
use pumpkin_util::text::TextComponent;
use pumpkin_world::world::BlockFlags;

use crate::command::argument_builder::{ArgumentBuilder, argument, command, literal};
use crate::command::argument_types::block::BlockStateArgumentType;
use crate::command::argument_types::coordinates::block_pos::BlockPosArgumentType;
use crate::command::context::command_context::CommandContext;
use crate::command::errors::error_types::CommandErrorType;
use crate::command::node::dispatcher::CommandDispatcher;
use crate::command::node::{CommandExecutor, CommandExecutorResult};

const DESCRIPTION: &str = "Place a block.";
const PERMISSION: &str = "minecraft:command.setblock";

const ERROR_FAILED: CommandErrorType<0> = CommandErrorType::new(
    translation::java::COMMANDS_SETBLOCK_FAILED,
    translation::java::COMMANDS_SETBLOCK_FAILED,
);

#[derive(Clone, Copy)]
enum Mode {
    /// with particles + item drops
    Destroy,

    /// only replaces air
    Keep,

    /// default; without particles
    Replace,

    /// places block without triggering updates around it
    Strict,
}

struct SetBlockExecutor(Mode);

impl CommandExecutor for SetBlockExecutor {
    #[expect(
        clippy::too_many_lines,
        reason = "one flat sequence that follows vanilla's source"
    )]
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let input = BlockStateArgumentType::get(context, "block")?;
        let input_state_id = input.state_id;
        let mode = self.0;
        let world = context.source.world();
        let pos = BlockPosArgumentType::get_loaded_block_pos(context, "pos")?;
        // Vanilla `BlockInput.place`: the state first goes through the neighbours' shape updates (so a wire /
        // fence / pane / stairs set by command connects like a placed one); an air result keeps the input.
        let block_state_id = {
            // `strict` = flags 816 includes UPDATE_KNOWN_SHAPE (16): vanilla `BlockInput.place` then skips
            // `updateFromNeighbourShapes` entirely (no connection updates, no scheduled ticks of the placed state)
            let updated = if matches!(mode, Mode::Strict) {
                input_state_id
            } else {
                world.update_from_neighbor_shapes(input_state_id, &pos)
            };
            let base = if pumpkin_data::block_properties::is_air(updated) {
                input_state_id
            } else {
                updated
            };
            // Vanilla `BlockInput.overwriteWithDefinedProperties`: properties written in the command win over the
            // shape-updated values (`chest[type=left]`, `cobblestone_wall[up=false]` stay as written).
            if input.defined_mask != 0
                && Block::from_state_id(base) == input.block
                && let (Some(base_props), Some(in_props)) = (
                    input.block.properties(base),
                    input.block.properties(input_state_id),
                )
            {
                let mut props = base_props.to_props();
                let in_props = in_props.to_props();
                for i in 0..props.len().min(64) {
                    if input.defined_mask & (1u64 << i) != 0 {
                        props[i] = in_props[i];
                    }
                }
                input.block.from_properties(&props).to_state_id(input.block)
            } else {
                base
            }
        };

        // vanilla `BlockInput.place` fails (`Could not set the block`) when the state is already there:
        // `LevelChunk.setBlockState` returns null for an identical state, so no update of any kind runs
        let current_state_id = world.get_block_state_id(&pos);
        // ... and for an air-like state written into a section that holds only air (`cave_air` / `void_air` over `air`)
        let same_state = current_state_id == block_state_id
            || (pumpkin_data::block_properties::is_air(block_state_id)
                && pumpkin_data::block_properties::is_air(current_state_id)
                && world.section_has_only_air(&pos));
        // vanilla `BlockInput.place` still loads its NBT into the block entity that is already there and reports
        // success when that changed the entity, even though the block state is identical
        let same_state_nbt = same_state
            && input.nbt.is_some()
            && !matches!(mode, Mode::Destroy | Mode::Keep)
            && world.get_block_entity(&pos).is_some();
        if !matches!(mode, Mode::Destroy) && same_state && !same_state_nbt {
            return Err(ERROR_FAILED.create_without_context());
        }

        let nbt_changed = if same_state_nbt {
            let before = world.get_block_entity(&pos).map(|be| {
                let mut nbt = NbtCompound::new();
                be.write_internal(&mut nbt);
                nbt
            });
            if let Some(tag) = &input.nbt {
                apply_block_entity_nbt(world, &pos, tag);
            }
            let after = world.get_block_entity(&pos).map(|be| {
                let mut nbt = NbtCompound::new();
                be.write_internal(&mut nbt);
                nbt
            });
            before != after
        } else {
            false
        };
        if same_state_nbt && !nbt_changed {
            return Err(ERROR_FAILED.create_without_context());
        }
        let success = if same_state_nbt {
            true
        } else {
            match mode {
                Mode::Destroy => {
                    // vanilla `destroyBlock` leaves the fluid's legacy block behind (a liquid block stays as it is), and
                    // placing the state that is then already there fails
                    let old_block = Block::from_state_id(world.get_block_state_id(&pos));
                    if old_block.id != Block::WATER.id && old_block.id != Block::LAVA.id {
                        // vanilla `destroyBlock(pos, true)`: drops the loot and runs the block entity side effects
                        if world
                            .break_block(
                                &pos,
                                None,
                                BlockFlags::NOTIFY_ALL | BlockFlags::FORCE_STATE,
                            )
                            .is_some()
                        {
                            // vanilla `Level.destroyBlock`: BLOCK_DESTROY at the block centre, no source entity
                            world.emit_game_event_affecting_block(
                                pumpkin_data::game_event::GameEvent::BlockDestroy.name(),
                                pos.to_centered_f64(),
                                &crate::world::game_event::GameEventContext {
                                    source_entity: None,
                                },
                                old_block,
                            );
                        }
                    }
                    // vanilla: placing is skipped (and the command succeeds) when the target is air and the cell is air
                    // after `destroyBlock`; otherwise `BlockInput.place` fails on the state that is already there
                    if pumpkin_data::BlockState::from_id(block_state_id).is_air()
                        && world.get_block_state(&pos).is_air()
                    {
                        return {
                            context.source.send_feedback(
                                TextComponent::translate_cross(
                                    pumpkin_data::translation::java::COMMANDS_SETBLOCK_SUCCESS,
                                    pumpkin_data::translation::bedrock::COMMANDS_SETBLOCK_SUCCESS,
                                    [
                                        TextComponent::text(pos.0.x.to_string()),
                                        TextComponent::text(pos.0.y.to_string()),
                                        TextComponent::text(pos.0.z.to_string()),
                                    ],
                                ),
                                true,
                            );
                            Ok(1)
                        };
                    }
                    if world.get_block_state_id(&pos) == block_state_id {
                        return Err(ERROR_FAILED.create_without_context());
                    }
                    world.set_block_state(
                        &pos,
                        block_state_id,
                        BlockFlags::NOTIFY_ALL | BlockFlags::FORCE_STATE,
                    );
                    true
                }
                Mode::Replace => {
                    // vanilla places with `UPDATE_CLIENTS | UPDATE_SKIP_BLOCK_ENTITY_SIDEEFFECTS`: the replaced block entity
                    // does not drop its contents (jukebox record, container items)
                    // vanilla `SetBlockCommand` passes flag 2 only (no neighbour / shape update) and then calls
                    // `updateNeighboursOnBlockSet`; a lone door / bed / tall plant half does not create its partner
                    // (that is `setPlacedBy` of the item), which Pumpkin's `placed` callback does
                    let new_block = Block::from_state_id(block_state_id);
                    let old_state_id = world.get_block_state_id(&pos);
                    world.set_block_state(
                        &pos,
                        block_state_id,
                        BlockFlags::NOTIFY_LISTENERS
                            | BlockFlags::FORCE_STATE
                            | BlockFlags::SKIP_BLOCK_ENTITY_REPLACED_CALLBACK
                            | if creates_partner_on_placed(new_block) {
                                BlockFlags::SKIP_BLOCK_ADDED_CALLBACK
                            } else {
                                BlockFlags::empty()
                            },
                    );
                    world.update_neighbours_on_block_set(&pos, old_state_id);
                    true
                }
                Mode::Keep => {
                    let old_state = world.get_block_state(&pos);
                    if old_state.is_air() {
                        world.set_block_state(
                            &pos,
                            block_state_id,
                            BlockFlags::NOTIFY_ALL | BlockFlags::FORCE_STATE,
                        );
                        true
                    } else {
                        false
                    }
                }
                Mode::Strict => {
                    world.set_block_state(
                        &pos,
                        block_state_id,
                        BlockFlags::NOTIFY_LISTENERS
                        | BlockFlags::SKIP_BLOCK_ADDED_CALLBACK
                        | BlockFlags::SKIP_BLOCK_ENTITY_REPLACED_CALLBACK
                        // vanilla `SetBlockCommand` strict = `UPDATE_SKIP_ALL_SIDEEFFECTS` (816): includes
                        // UPDATE_KNOWN_SHAPE (no neighbour shape updates) and SUPPRESS_DROPS
                        | BlockFlags::UPDATE_KNOWN_SHAPE
                        | BlockFlags::SKIP_DROPS
                        | BlockFlags::FORCE_STATE,
                    );
                    true
                }
            }
        };

        if success {
            // vanilla `BlockInput.place`: the NBT of the argument is loaded into the block entity that placing created
            if !same_state_nbt && let Some(tag) = &input.nbt {
                apply_block_entity_nbt(world, &pos, tag);
            }
            // vanilla sends block changes at the end of the tick (ChunkHolder.broadcastChanges), not per command
            context.source.send_feedback(
                TextComponent::translate_cross(
                    pumpkin_data::translation::java::COMMANDS_SETBLOCK_SUCCESS,
                    pumpkin_data::translation::bedrock::COMMANDS_SETBLOCK_SUCCESS,
                    [
                        TextComponent::text(pos.0.x.to_string()),
                        TextComponent::text(pos.0.y.to_string()),
                        TextComponent::text(pos.0.z.to_string()),
                    ],
                ),
                true,
            );
            Ok(1)
        } else {
            Err(ERROR_FAILED.create_without_context())
        }
    }
}

pub fn register(dispatcher: &mut CommandDispatcher, registry: &PermissionRegistry) {
    registry.register_permission_or_panic(Permission::new(
        PERMISSION,
        DESCRIPTION,
        PermissionDefault::Op(PermissionLvl::Two),
    ));

    dispatcher.register(
        command("setblock", DESCRIPTION).requires(PERMISSION).then(
            argument("pos", BlockPosArgumentType).then(
                argument("block", BlockStateArgumentType)
                    .executes(SetBlockExecutor(Mode::Replace))
                    .then(literal("destroy").executes(SetBlockExecutor(Mode::Destroy)))
                    .then(literal("keep").executes(SetBlockExecutor(Mode::Keep)))
                    .then(literal("replace").executes(SetBlockExecutor(Mode::Replace)))
                    .then(literal("strict").executes(SetBlockExecutor(Mode::Strict))),
            ),
        ),
    );
}

/// Loads `tag` into the block entity at `pos` (vanilla `BlockEntity.loadWithComponents`): keys absent from `tag` take the
/// entity's own load defaults, they are not kept from its previous state (e.g. a brewing stand's `total_brew_time` becomes 400).
fn apply_block_entity_nbt(
    world: &crate::world::World,
    pos: &pumpkin_util::math::position::BlockPos,
    tag: &NbtCompound,
) {
    if let Some(block_entity) = world.get_block_entity(pos) {
        let mut saved = NbtCompound::new();
        block_entity.write_internal(&mut saved);
        let mut full = NbtCompound::new();
        for key in ["id", "x", "y", "z"] {
            if let Some(value) = saved.child_tags.get(key) {
                full.put(key, value.clone());
            }
        }
        let was_auto = saved.get_bool("auto") == Some(true);
        for (key, value) in &tag.child_tags {
            if !matches!(&**key, "id" | "x" | "y" | "z") {
                full.put(key, value.clone());
            }
        }
        if let Some(new_entity) = crate::block::entities::block_entity_from_nbt(&full) {
            world.add_block_entity(new_entity);
            crate::block::blocks::command::CommandBlock::auto_loaded(world, pos, was_auto);
        }
    }
}

/// Blocks whose Pumpkin `placed` callback creates the other half (vanilla does that in `setPlacedBy`, not in `onPlace`).
pub(super) fn creates_partner_on_placed(block: &Block) -> bool {
    block.name.ends_with("_door")
        || block.name.ends_with("_bed")
        || matches!(
            block.name,
            "tall_grass"
                | "large_fern"
                | "tall_seagrass"
                | "sunflower"
                | "lilac"
                | "rose_bush"
                | "peony"
                | "pitcher_plant"
                | "small_dripleaf"
        )
}
