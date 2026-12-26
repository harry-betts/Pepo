#![allow(
    clippy::too_many_lines,
    clippy::collapsible_if,
    clippy::unnecessary_wraps,
    clippy::significant_drop_in_scrutinee,
    clippy::nonminimal_bool,
    clippy::if_not_else,
    clippy::explicit_auto_deref,
    clippy::cast_possible_wrap,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::match_same_arms,
    clippy::struct_excessive_bools
)]

use crate::command::argument_builder::{
    ArgumentBuilder, RequiredArgumentBuilder, argument, command, literal,
};
use crate::command::argument_types::argument_type::JavaClientArgumentType;
use crate::command::argument_types::block_predicate::BlockPredicateArgumentType;
use crate::command::argument_types::client_parsed::{
    CheckedResourceOrIdArgumentType, ClientParsed, EnumNameArgumentType, IdStringArgumentType,
};
use crate::command::argument_types::coordinates::block_pos::BlockPosArgumentType;
use crate::command::argument_types::coordinates::rotation::RotationArgumentType;
use crate::command::argument_types::coordinates::swizzle::SwizzleArgumentType;
use crate::command::argument_types::coordinates::vec3::Vec3ArgumentType;
use crate::command::argument_types::entity::EntityArgumentType;
use crate::command::argument_types::entity_anchor::EntityAnchorArgumentType;
use crate::command::argument_types::function::FunctionArgumentType;
use crate::command::argument_types::identifier::IdentifierArgumentType;
use crate::command::argument_types::item_predicate::ItemPredicateArgumentType;
use crate::command::argument_types::nbt_path::{NbtPath, NbtPathArgumentType};
use crate::command::argument_types::objective::ObjectiveArgumentType;
use crate::command::argument_types::range::{FloatRangeArgumentType, IntRangeArgumentType};
use crate::command::argument_types::resource::{ENTITY_TYPE_ARGUMENT, ResourceArgument};
use crate::command::argument_types::resource_key::{
    BIOME_REGISTRY, DIMENSION_REGISTRY, ResourceKeyArgument,
};
use crate::command::argument_types::resource_or_tag::{ResourceOrTag, ResourceOrTagArgument};
use crate::command::argument_types::score_holder::ScoreHolderArgumentType;
use crate::command::argument_types::slot::SlotsArgumentType;
use crate::command::commands::data::{
    BlockDataAccessor, DataAccessor, EntityDataAccessor, StorageDataAccessor,
};
use crate::command::context::command_context::CommandContext;
use crate::command::errors::command_syntax_error::CommandSyntaxError;
use crate::command::errors::error_types::CommandErrorType;
use crate::command::node::attached::{CommandNodeId, NodeId};
use crate::command::node::dispatcher::CommandDispatcher;
use crate::command::node::tree::Tree;
use crate::command::node::{
    CommandExecutor, CommandExecutorResult, RedirectModifier, RedirectModifierResult, Redirection,
};
use crate::command::suggestion::provider::{SuggestionProvider, SuggestionProviderResult};
use crate::command::suggestion::suggestions::SuggestionsBuilder;
use crate::entity::EntityBase;
use crate::entity::r#type::from_type;
use crate::world::loot::{LootContextParameters, evaluate_predicate, evaluate_predicate_value};
use crate::world::scoreboard::Scoreboard;
use crate::world::stopwatches::Stopwatches;
use pepo_data::translation;
use pepo_inventory::Inventory;
use pepo_nbt::tag::NbtTag;
use pepo_util::PermissionLvl;
use pepo_util::identifier::Identifier;
use pepo_util::math::position::BlockPos;
use pepo_util::math::vector2::Vector2;
use pepo_util::permission::{Permission, PermissionDefault, PermissionRegistry};
use pepo_util::text::TextComponent;
use std::sync::Arc;
use uuid::Uuid;

const DESCRIPTION: &str = "Execute a command with a modified context.";
const PERMISSION: &str = "minecraft:command.execute";

static ERROR_INVALID_DIMENSION: CommandErrorType<1> =
    CommandErrorType::new("argument.dimension.invalid", "argument.dimension.invalid");

static ERROR_SLOTS_NOT_CONTAINER: CommandErrorType<3> = CommandErrorType::new(
    translation::java::COMMANDS_ITEM_SOURCE_NOT_A_CONTAINER,
    translation::java::COMMANDS_ITEM_SOURCE_NOT_A_CONTAINER,
);

const ERROR_CONDITIONAL_FAILED: CommandErrorType<0> = CommandErrorType::new(
    translation::java::COMMANDS_EXECUTE_CONDITIONAL_FAIL,
    translation::java::COMMANDS_EXECUTE_CONDITIONAL_FAIL,
);

const ERROR_CONDITIONAL_FAILED_COUNT: CommandErrorType<1> = CommandErrorType::new(
    translation::java::COMMANDS_EXECUTE_CONDITIONAL_FAIL_COUNT,
    translation::java::COMMANDS_EXECUTE_CONDITIONAL_FAIL_COUNT,
);

const ERROR_FUNCTION_CONDITION_INSTANTIATION: CommandErrorType<2> = CommandErrorType::new(
    translation::java::COMMANDS_EXECUTE_FUNCTION_INSTANTIATIONFAILURE,
    translation::java::COMMANDS_EXECUTE_FUNCTION_INSTANTIATIONFAILURE,
);

/// Vanilla `ExecuteCommand.MAX_TEST_AREA`.
static ERROR_NO_SUCH_PREDICATE: CommandErrorType<2> = CommandErrorType::new(
    translation::java::ARGUMENT_RESOURCE_OR_ID_NO_SUCH_ELEMENT,
    translation::java::ARGUMENT_RESOURCE_OR_ID_NO_SUCH_ELEMENT,
);

const MAX_TEST_AREA: i64 = 32768;

const ERROR_BLOCKS_TOO_BIG: CommandErrorType<2> = CommandErrorType::new(
    translation::java::COMMANDS_EXECUTE_BLOCKS_TOOBIG,
    translation::java::COMMANDS_EXECUTE_BLOCKS_TOOBIG,
);

fn execute_as_modifier(context: &CommandContext) -> crate::command::node::RedirectModifierResult {
    let targets = EntityArgumentType::get_optional_entities(context, "targets")?;
    let mut sources = Vec::new();
    for target in targets {
        let mut source = context.source.as_ref().clone();
        let display_name = target.get_display_name();
        let name = target.get_name().get_text();
        source.entity = Some(target.clone());
        source.name = name;
        source.display_name = display_name;
        sources.push(Arc::new(source));
    }
    Ok(sources)
}

fn execute_at_modifier(context: &CommandContext) -> crate::command::node::RedirectModifierResult {
    let targets = EntityArgumentType::get_optional_entities(context, "targets")?;
    let mut sources = Vec::new();
    for target in targets {
        let entity = target.get_entity();
        let mut source = context.source.as_ref().clone();
        source.position = entity.pos.load();
        source.rotation = Vector2::new(entity.pitch.load(), entity.yaw.load());
        source.world = Some(entity.world.load().clone());
        sources.push(Arc::new(source));
    }
    Ok(sources)
}

fn execute_in_modifier(context: &CommandContext) -> crate::command::node::RedirectModifierResult {
    let dimension_key = ResourceKeyArgument::get_registry_key(
        context,
        "dimension",
        &Identifier::vanilla_static("dimension"),
        &ERROR_INVALID_DIMENSION,
    )?;
    let dimension_name = dimension_key.identifier.to_string();
    let server = context.server();
    let worlds = server.worlds.load();
    let target_world = worlds
        .iter()
        .find(|w| w.dimension.minecraft_name == dimension_name);

    target_world.map_or_else(
        || Err(ERROR_INVALID_DIMENSION.create_without_context(TextComponent::text(dimension_name))),
        |target_world| {
            let mut source = context.source.as_ref().clone();
            source.world = Some(target_world.clone());
            Ok(vec![Arc::new(source)])
        },
    )
}

fn execute_positioned_modifier(
    context: &CommandContext,
) -> crate::command::node::RedirectModifierResult {
    let pos = Vec3ArgumentType::get_vector3(context, "pos")?;
    let mut source = context.source.as_ref().clone();
    source.position = pos;
    // vanilla `positioned <pos>`: `withPosition(pos).withAnchor(FEET)`
    source.entity_anchor = crate::command::argument_types::entity_anchor::EntityAnchor::Feet;
    Ok(vec![Arc::new(source)])
}

fn execute_positioned_as_modifier(
    context: &CommandContext,
) -> crate::command::node::RedirectModifierResult {
    let targets = EntityArgumentType::get_optional_entities(context, "targets")?;
    let mut sources = Vec::new();
    for target in targets {
        let mut source = context.source.as_ref().clone();
        source.position = target.get_entity().pos.load();
        sources.push(Arc::new(source));
    }
    Ok(sources)
}

fn execute_positioned_over_modifier(
    context: &CommandContext,
) -> crate::command::node::RedirectModifierResult {
    let mut source = context.source.as_ref().clone();
    let pos = source.position;
    let block_x = pos.x.floor() as i32;
    let block_z = pos.z.floor() as i32;

    if let Some(ref world) = source.world {
        let top_y = world.get_top_block(Vector2::new(block_x, block_z));
        source.position.y = (top_y + 1) as f64;
    }
    Ok(vec![Arc::new(source)])
}

fn execute_rotated_modifier(
    context: &CommandContext,
) -> crate::command::node::RedirectModifierResult {
    let rot_coords = RotationArgumentType::get(context, "rot")?;
    let rot = rot_coords.rotation(&context.source);
    let mut source = context.source.as_ref().clone();
    source.rotation = rot;
    Ok(vec![Arc::new(source)])
}

fn execute_rotated_as_modifier(
    context: &CommandContext,
) -> crate::command::node::RedirectModifierResult {
    let targets = EntityArgumentType::get_optional_entities(context, "targets")?;
    let mut sources = Vec::new();
    for target in targets {
        let entity = target.get_entity();
        let mut source = context.source.as_ref().clone();
        source.rotation = Vector2::new(entity.pitch.load(), entity.yaw.load());
        sources.push(Arc::new(source));
    }
    Ok(sources)
}

/// The number of matched entities, `None` when there is none.
fn count_entities(context: &CommandContext) -> Result<Option<i32>, CommandSyntaxError> {
    let targets = EntityArgumentType::get_optional_entities(context, "entities")?;
    Ok((!targets.is_empty()).then(|| i32::try_from(targets.len()).unwrap_or(i32::MAX)))
}

fn execute_if_entity_modifier(
    context: &CommandContext,
) -> crate::command::node::RedirectModifierResult {
    if count_entities(context)?.is_some() {
        Ok(vec![context.source.clone()])
    } else {
        Ok(vec![])
    }
}

/// SNBT -> JSON for an inline predicate (bytes `0b`/`1b` become booleans, like vanilla's codec leniency).
pub fn inline_predicate_json(tag: &NbtTag) -> Option<serde_json::Value> {
    use serde_json::Value;
    Some(match tag {
        NbtTag::Byte(v) => Value::Bool(*v != 0),
        NbtTag::Short(v) => Value::from(*v),
        NbtTag::Int(v) => Value::from(*v),
        NbtTag::Long(v) => Value::from(*v),
        NbtTag::Float(v) => Value::from(f64::from(*v)),
        NbtTag::Double(v) => Value::from(*v),
        NbtTag::String(v) => Value::String(v.to_string()),
        NbtTag::Compound(c) => Value::Object(
            c.child_tags
                .iter()
                .map(|(k, v)| Some((k.to_string(), inline_predicate_json(v)?)))
                .collect::<Option<_>>()?,
        ),
        NbtTag::List(v) => Value::Array(
            v.iter()
                .map(inline_predicate_json)
                .collect::<Option<Vec<_>>>()?,
        ),
        _ => return None,
    })
}

fn execute_if_predicate_modifier(context: &CommandContext) -> RedirectModifierResult {
    let predicate = IdStringArgumentType::get(context, "predicate")?.to_string();
    let world = context.source.world.as_deref();
    let params = LootContextParameters {
        world,
        this_entity: context.source.entity.as_deref(),
        position: Some(context.source.position),
        world_time: world.map_or(0, |world| world.get_time_of_day().max(0) as u64),
        ..LootContextParameters::default()
    };
    let matched = if predicate.starts_with('{') {
        // Inline predicate (vanilla `ResourceOrIdArgument` accepts SNBT): decode to JSON and evaluate directly.
        let mut reader = crate::command::string_reader::StringReader::new(predicate.as_str());
        crate::command::snbt::SnbtParser::parse_for_commands(&mut reader)
            .ok()
            .and_then(|tag| inline_predicate_json(&tag))
            .is_some_and(|value| evaluate_predicate_value(&value, &params))
    } else {
        // vanilla `ResourceOrIdArgument`: an id the predicate registry does not hold fails the command, with the input up to
        // the end of the argument as context
        if let Some(world) = world
            && let Some(server) = world.server.upgrade()
            && server.datapack_manager.get_predicate(&predicate).is_none()
        {
            let cursor = context
                .arguments
                .get("predicate")
                .map_or(context.input.len(), |argument| argument.range.end);
            let error_context =
                crate::command::errors::command_syntax_error::CommandSyntaxErrorContext {
                    input: context.input.clone(),
                    cursor,
                };
            let id = if predicate.contains(':') {
                predicate
            } else {
                format!("minecraft:{predicate}")
            };
            return Err(ERROR_NO_SUCH_PREDICATE.create(
                &error_context,
                TextComponent::text(id),
                TextComponent::text("minecraft:predicate"),
            ));
        }
        evaluate_predicate(&predicate, &params)
    };
    if matched {
        Ok(vec![context.source.clone()])
    } else {
        Ok(vec![])
    }
}

fn execute_unless_predicate_modifier(context: &CommandContext) -> RedirectModifierResult {
    if execute_if_predicate_modifier(context)?.is_empty() {
        Ok(vec![context.source.clone()])
    } else {
        Ok(vec![])
    }
}

fn execute_function_condition(context: &CommandContext, expected: bool) -> RedirectModifierResult {
    let function = FunctionArgumentType::get(context, "name")?;
    let server = context.server();
    let outcome = server
        .datapack_manager
        .execute_function_with_outcome(server, context.source.as_ref(), function)
        .map_err(|error| {
            ERROR_FUNCTION_CONDITION_INSTANTIATION.create_without_context(
                TextComponent::text(error.function_name().to_owned()),
                error.message_component(),
            )
        })?;
    // Only functions that ran `return` yield a result; every result that passes the condition continues the chain.
    Ok(outcome
        .functions
        .iter()
        .filter_map(|(_, returned)| *returned)
        .filter(|result| (result.result_value() != 0) == expected)
        .map(|_| context.source.clone())
        .collect())
}

fn execute_if_function_modifier(context: &CommandContext) -> RedirectModifierResult {
    execute_function_condition(context, true)
}

fn execute_unless_function_modifier(context: &CommandContext) -> RedirectModifierResult {
    execute_function_condition(context, false)
}

struct ExecutePredicateSuggestionProvider;

impl SuggestionProvider for ExecutePredicateSuggestionProvider {
    fn suggest(
        &self,
        context: &CommandContext,
        mut builder: SuggestionsBuilder,
    ) -> SuggestionProviderResult {
        let mut names: Vec<String> = pepo_data::loot_table::LOOT_PREDICATE_IDS
            .iter()
            .map(|id| (*id).to_owned())
            .collect();
        if let Some(server) = &context.source.server {
            for predicate in server.datapack_manager.get_predicate_ids() {
                if !names.contains(&predicate) {
                    names.push(predicate);
                }
            }
        }
        builder = builder.filter_and_suggest_iter(names);
        builder.build()
    }
}

fn execute_unless_entity_modifier(
    context: &CommandContext,
) -> crate::command::node::RedirectModifierResult {
    if count_entities(context)?.is_none() {
        Ok(vec![context.source.clone()])
    } else {
        Ok(vec![])
    }
}

fn execute_align_modifier(
    context: &CommandContext,
) -> crate::command::node::RedirectModifierResult {
    let swizzle = SwizzleArgumentType::get(context, "axes")?;
    let mut source = context.source.as_ref().clone();

    source.position = swizzle.align(source.position);

    Ok(vec![Arc::new(source)])
}

fn execute_anchored_modifier(
    context: &CommandContext,
) -> crate::command::node::RedirectModifierResult {
    let anchor = EntityAnchorArgumentType::get(context, "anchor")?;
    let mut source = context.source.as_ref().clone();
    source.entity_anchor = anchor;
    Ok(vec![Arc::new(source)])
}

fn execute_facing_modifier(
    context: &CommandContext,
) -> crate::command::node::RedirectModifierResult {
    let pos = Vec3ArgumentType::get_vector3(context, "pos")?;
    // vanilla `CommandSourceStack.facing`: from the source's anchor, rotation is (pitch, yaw)
    let source = context.source.as_ref().clone().with_looking_at_pos(pos);
    Ok(vec![Arc::new(source)])
}

fn execute_facing_entity_modifier(
    context: &CommandContext,
) -> crate::command::node::RedirectModifierResult {
    let targets = EntityArgumentType::get_optional_entities(context, "targets")?;
    let anchor = EntityAnchorArgumentType::get(context, "anchor")?;
    Ok(targets
        .iter()
        .map(|target| {
            Arc::new(
                context
                    .source
                    .as_ref()
                    .clone()
                    .with_looking_at_entity(target, anchor),
            )
        })
        .collect())
}

fn execute_if_block_modifier(
    context: &CommandContext,
) -> crate::command::node::RedirectModifierResult {
    let pos = BlockPosArgumentType::get_loaded_block_pos(context, "pos")?;
    let expected = BlockPredicateArgumentType::get(context, "block")?;

    if let Some(ref world) = context.source.world {
        let state_id = world.get_block_state_id(&pos);
        if expected.test(state_id, || world.get_block_entity_nbt(&pos)) {
            return Ok(vec![context.source.clone()]);
        }
    }
    Ok(vec![])
}

fn execute_unless_block_modifier(
    context: &CommandContext,
) -> crate::command::node::RedirectModifierResult {
    let pos = BlockPosArgumentType::get_loaded_block_pos(context, "pos")?;
    let expected = BlockPredicateArgumentType::get(context, "block")?;

    if let Some(ref world) = context.source.world {
        let state_id = world.get_block_state_id(&pos);
        if !expected.test(state_id, || world.get_block_entity_nbt(&pos)) {
            return Ok(vec![context.source.clone()]);
        }
    } else {
        return Ok(vec![context.source.clone()]);
    }
    Ok(vec![])
}

fn execute_if_loaded_modifier(
    context: &CommandContext,
) -> crate::command::node::RedirectModifierResult {
    let pos = BlockPosArgumentType::get_block_pos(context, "pos")?;

    // 26.4 `ExecuteCommand.isChunkLoaded`: the chunk is loaded, `ENTITY_TICKING` and its entities are loaded (forced or within a player's
    // simulation distance, not the rings of loaded border chunks), the height does not matter
    if let Some(ref world) = context.source.world
        && world.is_position_entity_ticking(&BlockPos::new(pos.0.x, 0, pos.0.z))
    {
        return Ok(vec![context.source.clone()]);
    }
    Ok(vec![])
}

fn execute_unless_loaded_modifier(
    context: &CommandContext,
) -> crate::command::node::RedirectModifierResult {
    let pos = BlockPosArgumentType::get_block_pos(context, "pos")?;

    if let Some(ref world) = context.source.world {
        if !world.is_position_entity_ticking(&BlockPos::new(pos.0.x, 0, pos.0.z)) {
            return Ok(vec![context.source.clone()]);
        }
    } else {
        return Ok(vec![context.source.clone()]);
    }
    Ok(vec![])
}

fn execute_if_dimension_modifier(
    context: &CommandContext,
) -> crate::command::node::RedirectModifierResult {
    let dimension_key = ResourceKeyArgument::get_registry_key(
        context,
        "dimension",
        &Identifier::vanilla_static("dimension"),
        &ERROR_INVALID_DIMENSION,
    )?;
    let dimension_name = dimension_key.identifier.to_string();

    if let Some(ref world) = context.source.world
        && world.dimension.minecraft_name == dimension_name
    {
        return Ok(vec![context.source.clone()]);
    }
    Ok(vec![])
}

fn execute_unless_dimension_modifier(
    context: &CommandContext,
) -> crate::command::node::RedirectModifierResult {
    let dimension_key = ResourceKeyArgument::get_registry_key(
        context,
        "dimension",
        &Identifier::vanilla_static("dimension"),
        &ERROR_INVALID_DIMENSION,
    )?;
    let dimension_name = dimension_key.identifier.to_string();

    if let Some(ref world) = context.source.world {
        if world.dimension.minecraft_name != dimension_name {
            return Ok(vec![context.source.clone()]);
        }
    } else {
        return Ok(vec![context.source.clone()]);
    }
    Ok(vec![])
}

fn execute_if_biome_modifier(
    context: &CommandContext,
) -> crate::command::node::RedirectModifierResult {
    let pos = BlockPosArgumentType::get_loaded_block_pos(context, "pos")?;
    let biome_arg = context.get_argument::<ResourceOrTag>("biome")?.clone();

    if let Some(ref world) = context.source.world {
        let biome = world.get_biome(&pos);
        let targets = biome_arg.biome_ids();

        if targets.contains(&biome.id) {
            return Ok(vec![context.source.clone()]);
        }
    }
    Ok(vec![])
}

fn execute_unless_biome_modifier(
    context: &CommandContext,
) -> crate::command::node::RedirectModifierResult {
    let pos = BlockPosArgumentType::get_loaded_block_pos(context, "pos")?;
    let biome_arg = context.get_argument::<ResourceOrTag>("biome")?.clone();

    if let Some(ref world) = context.source.world {
        let biome = world.get_biome(&pos);
        let targets = biome_arg.biome_ids();

        if !targets.contains(&biome.id) {
            return Ok(vec![context.source.clone()]);
        }
    } else {
        return Ok(vec![context.source.clone()]);
    }
    Ok(vec![])
}

fn get_score_value(
    scoreboard: &Scoreboard,
    target: &str,
    objective: &str,
) -> Result<Option<i32>, CommandSyntaxError> {
    ObjectiveArgumentType::objective_or_error(scoreboard, objective)?;
    Ok(scoreboard
        .get_score(target, objective)
        .map(|score| score.value.0))
}

fn get_score(
    context: &CommandContext,
    target: &str,
    objective: &str,
) -> Result<Option<i32>, CommandSyntaxError> {
    let Some(world) = context.source.world.as_ref() else {
        return Ok(None);
    };
    let scoreboard = world
        .scoreboard
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    get_score_value(&scoreboard, target, objective)
}

struct ConditionalExecutor(fn(&CommandContext) -> RedirectModifierResult);

impl CommandExecutor for ConditionalExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        if (self.0)(context)?.is_empty() {
            return Err(ERROR_CONDITIONAL_FAILED.create_without_context());
        }
        context.source.send_feedback(
            TextComponent::translate_cross(
                translation::java::COMMANDS_EXECUTE_CONDITIONAL_PASS,
                translation::java::COMMANDS_EXECUTE_CONDITIONAL_PASS,
                [],
            ),
            false,
        );
        Ok(1)
    }
}

/// A terminal `if`/`unless` that reports how many things matched, like vanilla's numeric handler.
/// The count is `None` when the test did not match.
struct NumericConditionalExecutor {
    expected: bool,
    count: fn(&CommandContext) -> Result<Option<i32>, CommandSyntaxError>,
}

impl CommandExecutor for NumericConditionalExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let count = (self.count)(context)?;
        match (self.expected, count) {
            (true, Some(count)) => {
                context.source.send_feedback(
                    TextComponent::translate_cross(
                        translation::java::COMMANDS_EXECUTE_CONDITIONAL_PASS_COUNT,
                        translation::java::COMMANDS_EXECUTE_CONDITIONAL_PASS_COUNT,
                        [TextComponent::text(count.to_string())],
                    ),
                    false,
                );
                Ok(count)
            }
            (false, None) => {
                context.source.send_feedback(
                    TextComponent::translate_cross(
                        translation::java::COMMANDS_EXECUTE_CONDITIONAL_PASS,
                        translation::java::COMMANDS_EXECUTE_CONDITIONAL_PASS,
                        [],
                    ),
                    false,
                );
                Ok(1)
            }
            (false, Some(count)) => Err(ERROR_CONDITIONAL_FAILED_COUNT
                .create_without_context(TextComponent::text(count.to_string()))),
            (true, None) => Err(ERROR_CONDITIONAL_FAILED.create_without_context()),
        }
    }
}

fn add_conditional(
    builder: RequiredArgumentBuilder,
    modifier: fn(&CommandContext) -> RedirectModifierResult,
) -> RequiredArgumentBuilder {
    builder
        .fork(
            Redirection::Root,
            RedirectModifier::Custom(Arc::new(modifier)),
        )
        .executes(ConditionalExecutor(modifier))
}

fn entity_slot_exists(entity: &dyn EntityBase, slot: usize) -> bool {
    if let Some(player) = entity.get_player() {
        return match slot {
            0..=40 | 98..=103 | 105..=106 => true,
            200..=226 => slot - 200 < player.ender_chest_inventory.size(),
            _ => false,
        };
    }
    if entity
        .get_slot_inventory()
        .is_some_and(|(base, inventory)| slot >= base && slot - base < inventory.size())
    {
        return true;
    }
    entity.get_living_entity().is_some() && matches!(slot, 98..=103 | 105..=106)
}

fn count_entity_slots(context: &CommandContext) -> Result<i32, CommandSyntaxError> {
    let entities = EntityArgumentType::get_optional_entities(context, "source")?;
    let slots = SlotsArgumentType::get(context, "slots")?;
    Ok(entities
        .iter()
        .flat_map(|entity| slots.iter().map(move |slot| (entity, slot)))
        .filter(|(entity, slot)| entity_slot_exists(entity.as_ref(), **slot))
        .count() as i32)
}

fn count_block_slots(context: &CommandContext) -> Result<i32, CommandSyntaxError> {
    let position = BlockPosArgumentType::get_loaded_block_pos(context, "source")?;
    let slots = SlotsArgumentType::get(context, "slots")?;
    let world = context.source.world();
    let inventory = world
        .get_block_entity(&position)
        .and_then(crate::block::entities::BlockEntity::get_inventory)
        .ok_or_else(|| {
            ERROR_SLOTS_NOT_CONTAINER.create_without_context(
                TextComponent::text(position.0.x.to_string()),
                TextComponent::text(position.0.y.to_string()),
                TextComponent::text(position.0.z.to_string()),
            )
        })?;
    Ok(slots
        .iter()
        .filter(|slot| **slot < inventory.size())
        .count() as i32)
}

const fn equipment_slot_for_source(
    slot: usize,
) -> Option<pepo_data::data_component_impl::EquipmentSlot> {
    use pepo_data::data_component_impl::EquipmentSlot;
    match slot {
        98 => Some(EquipmentSlot::MAIN_HAND),
        99 => Some(EquipmentSlot::OFF_HAND),
        100 => Some(EquipmentSlot::FEET),
        101 => Some(EquipmentSlot::LEGS),
        102 => Some(EquipmentSlot::CHEST),
        103 => Some(EquipmentSlot::HEAD),
        105 => Some(EquipmentSlot::BODY),
        106 => Some(EquipmentSlot::SADDLE),
        _ => None,
    }
}

pub fn entity_slot_stack(
    entity: &dyn EntityBase,
    slot: usize,
) -> Option<pepo_data::item_stack::ItemStack> {
    if let Some(player) = entity.get_player() {
        return match slot {
            0..=40 => Some(player.inventory.get_stack(slot)),
            98 => Some(player.inventory.held_item()),
            99 => Some(player.inventory.get_stack(40)),
            100..=103 => Some(player.inventory.get_stack(36 + slot - 100)),
            105..=106 => equipment_slot_for_source(slot).map(|equipment_slot| {
                player
                    .living_entity
                    .entity_equipment
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .get(&equipment_slot)
            }),
            200..=226 => Some(player.ender_chest_inventory.get_stack(slot - 200)),
            _ => None,
        };
    }
    if let Some((base, inventory)) = entity.get_slot_inventory()
        && slot >= base
        && slot - base < inventory.size()
    {
        return Some(inventory.get_stack(slot - base));
    }
    let living = entity.get_living_entity()?;
    let equipment_slot = equipment_slot_for_source(slot)?;
    Some(
        living
            .entity_equipment
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(&equipment_slot),
    )
}

fn count_entity_item_matches(context: &CommandContext) -> Result<i32, CommandSyntaxError> {
    let entities = EntityArgumentType::get_optional_entities(context, "source")?;
    let slots = SlotsArgumentType::get(context, "slots")?;
    let predicate = ItemPredicateArgumentType::get(context, "item_predicate")?;
    Ok(entities
        .iter()
        .flat_map(|entity| slots.iter().map(move |slot| (entity, slot)))
        .filter_map(|(entity, slot)| entity_slot_stack(entity.as_ref(), *slot))
        .filter(|stack| predicate.test(stack))
        .map(|stack| i32::from(stack.item_count))
        .sum())
}

fn count_block_item_matches(context: &CommandContext) -> Result<i32, CommandSyntaxError> {
    let position = BlockPosArgumentType::get_loaded_block_pos(context, "source")?;
    let slots = SlotsArgumentType::get(context, "slots")?;
    let predicate = ItemPredicateArgumentType::get(context, "item_predicate")?;
    let world = context.source.world();
    let block_entity = world.get_block_entity(&position);
    if let Some(block_entity) = &block_entity {
        block_entity.unpack_loot_for_access(world);
    }
    let inventory = block_entity
        .and_then(crate::block::entities::BlockEntity::get_inventory)
        .ok_or_else(|| {
            ERROR_SLOTS_NOT_CONTAINER.create_without_context(
                TextComponent::text(position.0.x.to_string()),
                TextComponent::text(position.0.y.to_string()),
                TextComponent::text(position.0.z.to_string()),
            )
        })?;
    Ok(slots
        .iter()
        .filter(|slot| **slot < inventory.size())
        .map(|slot| inventory.get_stack(*slot))
        .filter(|stack| predicate.test(stack))
        .map(|stack| i32::from(stack.item_count))
        .sum())
}

fn slots_modifier(
    context: &CommandContext,
    expected: bool,
    count_slots: fn(&CommandContext) -> Result<i32, CommandSyntaxError>,
) -> RedirectModifierResult {
    let count = count_slots(context)?;
    if (count > 0) == expected {
        Ok(vec![context.source.clone()])
    } else {
        Ok(Vec::new())
    }
}

fn execute_if_slots_modifier(context: &CommandContext) -> RedirectModifierResult {
    slots_modifier(context, true, count_entity_slots)
}

fn execute_unless_slots_modifier(context: &CommandContext) -> RedirectModifierResult {
    slots_modifier(context, false, count_entity_slots)
}

fn execute_if_block_slots_modifier(context: &CommandContext) -> RedirectModifierResult {
    slots_modifier(context, true, count_block_slots)
}

fn execute_unless_block_slots_modifier(context: &CommandContext) -> RedirectModifierResult {
    slots_modifier(context, false, count_block_slots)
}

fn count_entity_slots_conditional(
    context: &CommandContext,
) -> Result<Option<i32>, CommandSyntaxError> {
    let count = count_entity_slots(context)?;
    Ok((count > 0).then_some(count))
}

fn count_block_slots_conditional(
    context: &CommandContext,
) -> Result<Option<i32>, CommandSyntaxError> {
    let count = count_block_slots(context)?;
    Ok((count > 0).then_some(count))
}

fn count_entity_items_conditional(
    context: &CommandContext,
) -> Result<Option<i32>, CommandSyntaxError> {
    let count = count_entity_item_matches(context)?;
    Ok((count > 0).then_some(count))
}

fn count_block_items_conditional(
    context: &CommandContext,
) -> Result<Option<i32>, CommandSyntaxError> {
    let count = count_block_item_matches(context)?;
    Ok((count > 0).then_some(count))
}

fn execute_if_entity_items_modifier(context: &CommandContext) -> RedirectModifierResult {
    let count = count_entity_item_matches(context)?;
    Ok((count > 0)
        .then(|| context.source.clone())
        .into_iter()
        .collect())
}

fn execute_unless_entity_items_modifier(context: &CommandContext) -> RedirectModifierResult {
    let count = count_entity_item_matches(context)?;
    Ok((count == 0)
        .then(|| context.source.clone())
        .into_iter()
        .collect())
}

fn execute_if_block_items_modifier(context: &CommandContext) -> RedirectModifierResult {
    let count = count_block_item_matches(context)?;
    Ok((count > 0)
        .then(|| context.source.clone())
        .into_iter()
        .collect())
}

fn execute_unless_block_items_modifier(context: &CommandContext) -> RedirectModifierResult {
    let count = count_block_item_matches(context)?;
    Ok((count == 0)
        .then(|| context.source.clone())
        .into_iter()
        .collect())
}

fn execute_if_score_matches_modifier(
    context: &CommandContext,
) -> crate::command::node::RedirectModifierResult {
    let target = ScoreHolderArgumentType::get_score_holder(context, "target")?.name;
    let target_obj = ObjectiveArgumentType::get(context, "targetObjective")?;
    let range = IntRangeArgumentType::get(context, "range")?;

    if let Some(score) = get_score(context, &target, target_obj)? {
        if range.matches(score) {
            return Ok(vec![context.source.clone()]);
        }
    }
    Ok(vec![])
}

fn execute_unless_score_matches_modifier(
    context: &CommandContext,
) -> crate::command::node::RedirectModifierResult {
    let target = ScoreHolderArgumentType::get_score_holder(context, "target")?.name;
    let target_obj = ObjectiveArgumentType::get(context, "targetObjective")?;
    let range = IntRangeArgumentType::get(context, "range")?;

    if let Some(score) = get_score(context, &target, target_obj)? {
        if !range.matches(score) {
            return Ok(vec![context.source.clone()]);
        }
    } else {
        return Ok(vec![context.source.clone()]);
    }
    Ok(vec![])
}

fn execute_if_score_eq_modifier(
    context: &CommandContext,
) -> crate::command::node::RedirectModifierResult {
    let target = ScoreHolderArgumentType::get_score_holder(context, "target")?.name;
    let target_obj = ObjectiveArgumentType::get(context, "targetObjective")?;
    let target_score = get_score(context, &target, target_obj)?;
    let source = ScoreHolderArgumentType::get_score_holder(context, "source")?.name;
    let source_obj = ObjectiveArgumentType::get(context, "sourceObjective")?;

    if let (Some(a), Some(b)) = (target_score, get_score(context, &source, source_obj)?) {
        if a == b {
            return Ok(vec![context.source.clone()]);
        }
    }
    Ok(vec![])
}

fn execute_if_score_lt_modifier(
    context: &CommandContext,
) -> crate::command::node::RedirectModifierResult {
    let target = ScoreHolderArgumentType::get_score_holder(context, "target")?.name;
    let target_obj = ObjectiveArgumentType::get(context, "targetObjective")?;
    let target_score = get_score(context, &target, target_obj)?;
    let source = ScoreHolderArgumentType::get_score_holder(context, "source")?.name;
    let source_obj = ObjectiveArgumentType::get(context, "sourceObjective")?;

    if let (Some(a), Some(b)) = (target_score, get_score(context, &source, source_obj)?) {
        if a < b {
            return Ok(vec![context.source.clone()]);
        }
    }
    Ok(vec![])
}

fn execute_if_score_le_modifier(
    context: &CommandContext,
) -> crate::command::node::RedirectModifierResult {
    let target = ScoreHolderArgumentType::get_score_holder(context, "target")?.name;
    let target_obj = ObjectiveArgumentType::get(context, "targetObjective")?;
    let target_score = get_score(context, &target, target_obj)?;
    let source = ScoreHolderArgumentType::get_score_holder(context, "source")?.name;
    let source_obj = ObjectiveArgumentType::get(context, "sourceObjective")?;

    if let (Some(a), Some(b)) = (target_score, get_score(context, &source, source_obj)?) {
        if a <= b {
            return Ok(vec![context.source.clone()]);
        }
    }
    Ok(vec![])
}

fn execute_if_score_gt_modifier(
    context: &CommandContext,
) -> crate::command::node::RedirectModifierResult {
    let target = ScoreHolderArgumentType::get_score_holder(context, "target")?.name;
    let target_obj = ObjectiveArgumentType::get(context, "targetObjective")?;
    let target_score = get_score(context, &target, target_obj)?;
    let source = ScoreHolderArgumentType::get_score_holder(context, "source")?.name;
    let source_obj = ObjectiveArgumentType::get(context, "sourceObjective")?;

    if let (Some(a), Some(b)) = (target_score, get_score(context, &source, source_obj)?) {
        if a > b {
            return Ok(vec![context.source.clone()]);
        }
    }
    Ok(vec![])
}

fn execute_if_score_ge_modifier(
    context: &CommandContext,
) -> crate::command::node::RedirectModifierResult {
    let target = ScoreHolderArgumentType::get_score_holder(context, "target")?.name;
    let target_obj = ObjectiveArgumentType::get(context, "targetObjective")?;
    let target_score = get_score(context, &target, target_obj)?;
    let source = ScoreHolderArgumentType::get_score_holder(context, "source")?.name;
    let source_obj = ObjectiveArgumentType::get(context, "sourceObjective")?;

    if let (Some(a), Some(b)) = (target_score, get_score(context, &source, source_obj)?) {
        if a >= b {
            return Ok(vec![context.source.clone()]);
        }
    }
    Ok(vec![])
}

fn execute_unless_score_eq_modifier(
    context: &CommandContext,
) -> crate::command::node::RedirectModifierResult {
    let target = ScoreHolderArgumentType::get_score_holder(context, "target")?.name;
    let target_obj = ObjectiveArgumentType::get(context, "targetObjective")?;
    let target_score = get_score(context, &target, target_obj)?;
    let source = ScoreHolderArgumentType::get_score_holder(context, "source")?.name;
    let source_obj = ObjectiveArgumentType::get(context, "sourceObjective")?;

    if let (Some(a), Some(b)) = (target_score, get_score(context, &source, source_obj)?) {
        if a != b {
            return Ok(vec![context.source.clone()]);
        }
    } else {
        return Ok(vec![context.source.clone()]);
    }
    Ok(vec![])
}

fn execute_unless_score_lt_modifier(
    context: &CommandContext,
) -> crate::command::node::RedirectModifierResult {
    let target = ScoreHolderArgumentType::get_score_holder(context, "target")?.name;
    let target_obj = ObjectiveArgumentType::get(context, "targetObjective")?;
    let target_score = get_score(context, &target, target_obj)?;
    let source = ScoreHolderArgumentType::get_score_holder(context, "source")?.name;
    let source_obj = ObjectiveArgumentType::get(context, "sourceObjective")?;

    if let (Some(a), Some(b)) = (target_score, get_score(context, &source, source_obj)?) {
        if a >= b {
            return Ok(vec![context.source.clone()]);
        }
    } else {
        return Ok(vec![context.source.clone()]);
    }
    Ok(vec![])
}

fn execute_unless_score_le_modifier(
    context: &CommandContext,
) -> crate::command::node::RedirectModifierResult {
    let target = ScoreHolderArgumentType::get_score_holder(context, "target")?.name;
    let target_obj = ObjectiveArgumentType::get(context, "targetObjective")?;
    let target_score = get_score(context, &target, target_obj)?;
    let source = ScoreHolderArgumentType::get_score_holder(context, "source")?.name;
    let source_obj = ObjectiveArgumentType::get(context, "sourceObjective")?;

    if let (Some(a), Some(b)) = (target_score, get_score(context, &source, source_obj)?) {
        if a > b {
            return Ok(vec![context.source.clone()]);
        }
    } else {
        return Ok(vec![context.source.clone()]);
    }
    Ok(vec![])
}

fn execute_unless_score_gt_modifier(
    context: &CommandContext,
) -> crate::command::node::RedirectModifierResult {
    let target = ScoreHolderArgumentType::get_score_holder(context, "target")?.name;
    let target_obj = ObjectiveArgumentType::get(context, "targetObjective")?;
    let target_score = get_score(context, &target, target_obj)?;
    let source = ScoreHolderArgumentType::get_score_holder(context, "source")?.name;
    let source_obj = ObjectiveArgumentType::get(context, "sourceObjective")?;

    if let (Some(a), Some(b)) = (target_score, get_score(context, &source, source_obj)?) {
        if a <= b {
            return Ok(vec![context.source.clone()]);
        }
    } else {
        return Ok(vec![context.source.clone()]);
    }
    Ok(vec![])
}

fn execute_unless_score_ge_modifier(
    context: &CommandContext,
) -> crate::command::node::RedirectModifierResult {
    let target = ScoreHolderArgumentType::get_score_holder(context, "target")?.name;
    let target_obj = ObjectiveArgumentType::get(context, "targetObjective")?;
    let target_score = get_score(context, &target, target_obj)?;
    let source = ScoreHolderArgumentType::get_score_holder(context, "source")?.name;
    let source_obj = ObjectiveArgumentType::get(context, "sourceObjective")?;

    if let (Some(a), Some(b)) = (target_score, get_score(context, &source, source_obj)?) {
        if a < b {
            return Ok(vec![context.source.clone()]);
        }
    } else {
        return Ok(vec![context.source.clone()]);
    }
    Ok(vec![])
}

/// The number of compared blocks, `None` when the regions differ (vanilla
/// `ExecuteCommand.checkRegions`: block states and block entity data must be equal).
fn count_blocks_match(
    context: &CommandContext,
    masked: bool,
) -> Result<Option<i32>, CommandSyntaxError> {
    let start = BlockPosArgumentType::get_loaded_block_pos(context, "start")?;
    let end = BlockPosArgumentType::get_loaded_block_pos(context, "end")?;
    let destination = BlockPosArgumentType::get_loaded_block_pos(context, "destination")?;

    let Some(ref world) = context.source.world else {
        return Ok(None);
    };
    let min = BlockPos::new(
        start.0.x.min(end.0.x),
        start.0.y.min(end.0.y),
        start.0.z.min(end.0.z),
    );
    let max = BlockPos::new(
        start.0.x.max(end.0.x),
        start.0.y.max(end.0.y),
        start.0.z.max(end.0.z),
    );
    let area = (i64::from(max.0.x - min.0.x) + 1)
        .saturating_mul(i64::from(max.0.y - min.0.y) + 1)
        .saturating_mul(i64::from(max.0.z - min.0.z) + 1);
    if area > MAX_TEST_AREA {
        return Err(ERROR_BLOCKS_TOO_BIG.create_without_context(
            TextComponent::text(MAX_TEST_AREA.to_string()),
            TextComponent::text(area.to_string()),
        ));
    }

    let dx = destination.0.x - min.0.x;
    let dy = destination.0.y - min.0.y;
    let dz = destination.0.z - min.0.z;

    let mut count = 0i32;
    for z in min.0.z..=max.0.z {
        for y in min.0.y..=max.0.y {
            for x in min.0.x..=max.0.x {
                let src_pos = BlockPos::new(x, y, z);
                let dst_pos = BlockPos::new(x + dx, y + dy, z + dz);
                let src_state = world.get_block_state_id(&src_pos);

                // `masked` skips plain air only, not cave or void air
                if masked && src_state == pepo_data::Block::AIR.default_state.id {
                    continue;
                }
                if src_state != world.get_block_state_id(&dst_pos) {
                    return Ok(None);
                }
                if let Some(source_entity) = world.get_block_entity(&src_pos) {
                    let Some(destination_entity) = world.get_block_entity(&dst_pos) else {
                        return Ok(None);
                    };
                    if source_entity.resource_location() != destination_entity.resource_location() {
                        return Ok(None);
                    }
                    let mut source_nbt = pepo_nbt::compound::NbtCompound::new();
                    source_entity.write_nbt(&mut source_nbt);
                    let mut destination_nbt = pepo_nbt::compound::NbtCompound::new();
                    destination_entity.write_nbt(&mut destination_nbt);
                    if source_nbt != destination_nbt {
                        return Ok(None);
                    }
                }
                count += 1;
            }
        }
    }
    Ok(Some(count))
}

fn execute_if_blocks_all_modifier(
    context: &CommandContext,
) -> crate::command::node::RedirectModifierResult {
    if count_blocks_match(context, false)?.is_some() {
        Ok(vec![context.source.clone()])
    } else {
        Ok(vec![])
    }
}

fn execute_if_blocks_masked_modifier(
    context: &CommandContext,
) -> crate::command::node::RedirectModifierResult {
    if count_blocks_match(context, true)?.is_some() {
        Ok(vec![context.source.clone()])
    } else {
        Ok(vec![])
    }
}

fn execute_unless_blocks_all_modifier(
    context: &CommandContext,
) -> crate::command::node::RedirectModifierResult {
    if count_blocks_match(context, false)?.is_none() {
        Ok(vec![context.source.clone()])
    } else {
        Ok(vec![])
    }
}

fn execute_unless_blocks_masked_modifier(
    context: &CommandContext,
) -> crate::command::node::RedirectModifierResult {
    if count_blocks_match(context, true)?.is_none() {
        Ok(vec![context.source.clone()])
    } else {
        Ok(vec![])
    }
}

fn check_data_matches(
    context: &CommandContext,
    is_block: bool,
    is_entity: bool,
) -> Result<bool, CommandSyntaxError> {
    let path = context.get_argument::<NbtPath>("path")?;
    // vanilla `ExecuteCommand.checkMatchingData` is `path.countMatching(tag)`: an absent path is 0 matches (the
    // condition is false and `unless` passes), not the `get` error that fails the command
    let matches = if is_block {
        let pos = BlockPosArgumentType::get_loaded_block_pos(context, "source")?;
        let world = context.source.world().clone();
        let accessor = BlockDataAccessor::new(pos, world)?;
        let data = accessor.get_data()?;
        path.count_matching(&NbtTag::Compound(data))
    } else if is_entity {
        let entity = EntityArgumentType::get_entity(context, "source")?;
        let accessor = EntityDataAccessor::new(entity);
        let data = accessor.get_data()?;
        path.count_matching(&NbtTag::Compound(data))
    } else {
        let id = context.get_argument::<Identifier>("source")?;
        let server = context.server().clone();
        let accessor = StorageDataAccessor::new(id.to_string(), server);
        let data = accessor.get_data()?;
        path.count_matching(&NbtTag::Compound(data))
    };
    Ok(matches > 0)
}

fn execute_if_data_block_modifier(
    context: &CommandContext,
) -> crate::command::node::RedirectModifierResult {
    if check_data_matches(context, true, false)? {
        Ok(vec![context.source.clone()])
    } else {
        Ok(vec![])
    }
}

fn execute_if_data_entity_modifier(
    context: &CommandContext,
) -> crate::command::node::RedirectModifierResult {
    if check_data_matches(context, false, true)? {
        Ok(vec![context.source.clone()])
    } else {
        Ok(vec![])
    }
}

fn execute_if_data_storage_modifier(
    context: &CommandContext,
) -> crate::command::node::RedirectModifierResult {
    if check_data_matches(context, false, false)? {
        Ok(vec![context.source.clone()])
    } else {
        Ok(vec![])
    }
}

fn execute_unless_data_block_modifier(
    context: &CommandContext,
) -> crate::command::node::RedirectModifierResult {
    if !check_data_matches(context, true, false)? {
        Ok(vec![context.source.clone()])
    } else {
        Ok(vec![])
    }
}

fn execute_unless_data_entity_modifier(
    context: &CommandContext,
) -> crate::command::node::RedirectModifierResult {
    if !check_data_matches(context, false, true)? {
        Ok(vec![context.source.clone()])
    } else {
        Ok(vec![])
    }
}

fn execute_unless_data_storage_modifier(
    context: &CommandContext,
) -> crate::command::node::RedirectModifierResult {
    if !check_data_matches(context, false, false)? {
        Ok(vec![context.source.clone()])
    } else {
        Ok(vec![])
    }
}

fn check_stopwatch_matches(context: &CommandContext) -> Result<bool, CommandSyntaxError> {
    let id = context.get_argument::<Identifier>("id")?;
    let range = FloatRangeArgumentType::get(context, "range")?;
    let stopwatches = context
        .server()
        .stopwatches
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let id_str = id.to_string();
    let Some(stopwatch) = stopwatches.get(&id_str) else {
        return Err(crate::command::commands::stopwatch::ERROR_DOES_NOT_EXIST
            .create_without_context(TextComponent::text(id_str)));
    };
    let now = Stopwatches::current_time();
    let elapsed = stopwatch.elapsed_seconds(now);
    Ok(range.matches(elapsed))
}

fn execute_if_stopwatch_modifier(
    context: &CommandContext,
) -> crate::command::node::RedirectModifierResult {
    if check_stopwatch_matches(context)? {
        Ok(vec![context.source.clone()])
    } else {
        Ok(vec![])
    }
}

fn execute_unless_stopwatch_modifier(
    context: &CommandContext,
) -> crate::command::node::RedirectModifierResult {
    if !check_stopwatch_matches(context)? {
        Ok(vec![context.source.clone()])
    } else {
        Ok(vec![])
    }
}

fn execute_summon_modifier(
    context: &CommandContext,
) -> crate::command::node::RedirectModifierResult {
    let entity_type = ResourceArgument::get_summonable_entity_type(context, "entity")?;
    // vanilla `SummonCommand.createEntity`, which `execute summon` shares with `/summon`
    if !crate::world::World::is_valid(BlockPos::floored_v(context.source.position)) {
        return Err(super::summon::INVALID_POSITION.create_without_context());
    }
    let entity = from_type(
        entity_type,
        context.source.position,
        context.source.world(),
        Uuid::new_v4(),
    );
    context.source.world().spawn_entity(entity.clone());
    let mut source = context.source.as_ref().clone();
    source.entity = Some(entity);
    Ok(vec![Arc::new(source)])
}

fn execute_on_owner_modifier(
    context: &CommandContext,
) -> crate::command::node::RedirectModifierResult {
    let mut sources = Vec::new();
    if let Some(ref entity) = context.source.entity {
        let world = context.source.world();
        if let Some(mob) = entity.get_mob() {
            if let Some(owner_uuid) = mob.get_owner_uuid() {
                if let Some(owner) = world.get_entity_by_uuid(owner_uuid).or_else(|| {
                    world
                        .get_player_by_uuid(owner_uuid)
                        .map(|player| player as Arc<dyn crate::entity::EntityBase>)
                }) {
                    let mut source = context.source.as_ref().clone();
                    let name = owner.get_name().get_text();
                    let display_name = owner.get_display_name();
                    source.entity = Some(owner);
                    source.name = name;
                    source.display_name = display_name;
                    sources.push(Arc::new(source));
                }
            }
        }
    }
    Ok(sources)
}

fn execute_on_leasher_modifier(
    context: &CommandContext,
) -> crate::command::node::RedirectModifierResult {
    let mut sources = Vec::new();
    if let Some(ref entity) = context.source.entity {
        if let Some(leasher) = entity.get_entity().get_leash_holder() {
            let mut source = context.source.as_ref().clone();
            let name = leasher.get_name().get_text();
            let display_name = leasher.get_display_name();
            source.entity = Some(leasher);
            source.name = name;
            source.display_name = display_name;
            sources.push(Arc::new(source));
        }
    }
    Ok(sources)
}

fn execute_on_target_modifier(
    context: &CommandContext,
) -> crate::command::node::RedirectModifierResult {
    let mut sources = Vec::new();
    if let Some(ref entity) = context.source.entity {
        if let Some(mob) = entity.get_mob() {
            if let Some(target) = mob.get_mob_entity().get_target() {
                let mut source = context.source.as_ref().clone();
                let name = target.get_name().get_text();
                let display_name = target.get_display_name();
                source.entity = Some(target);
                source.name = name;
                source.display_name = display_name;
                sources.push(Arc::new(source));
            }
        }
    }
    Ok(sources)
}

fn execute_on_attacker_modifier(
    context: &CommandContext,
) -> crate::command::node::RedirectModifierResult {
    let mut sources = Vec::new();
    if let Some(ref entity) = context.source.entity {
        if let Some(living) = entity.get_living_entity()
            && let Some(attacker) = living.get_last_hurt_by_mob()
        {
            let mut source = context.source.as_ref().clone();
            let name = attacker.get_name().get_text();
            let display_name = attacker.get_display_name();
            source.entity = Some(attacker);
            source.name = name;
            source.display_name = display_name;
            sources.push(Arc::new(source));
        }
    }
    Ok(sources)
}

fn execute_on_vehicle_modifier(
    context: &CommandContext,
) -> crate::command::node::RedirectModifierResult {
    let mut sources = Vec::new();
    if let Some(ref entity) = context.source.entity {
        if let Some(vehicle) = entity.get_entity().get_vehicle() {
            let mut source = context.source.as_ref().clone();
            let name = vehicle.get_name().get_text();
            let display_name = vehicle.get_display_name();
            source.entity = Some(vehicle);
            source.name = name;
            source.display_name = display_name;
            sources.push(Arc::new(source));
        }
    }
    Ok(sources)
}

fn execute_on_controller_modifier(
    context: &CommandContext,
) -> crate::command::node::RedirectModifierResult {
    let mut sources = Vec::new();
    if let Some(ref entity) = context.source.entity {
        if let Some(controller) = entity
            .get_entity()
            .passengers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .first()
            .cloned()
        {
            let mut source = context.source.as_ref().clone();
            let name = controller.get_name().get_text();
            let display_name = controller.get_display_name();
            source.entity = Some(controller);
            source.name = name;
            source.display_name = display_name;
            sources.push(Arc::new(source));
        }
    }
    Ok(sources)
}

/// Vanilla `Relation.ORIGIN`: the owner of a `TraceableEntity` (projectiles here), not of a tamed animal.
fn execute_on_origin_modifier(
    context: &CommandContext,
) -> crate::command::node::RedirectModifierResult {
    let mut sources = Vec::new();
    if let Some(ref entity) = context.source.entity
        && let Some(origin) = entity.get_owner_entity()
    {
        let mut source = context.source.as_ref().clone();
        source.name = origin.get_name().get_text();
        source.display_name = origin.get_display_name();
        source.entity = Some(origin);
        sources.push(Arc::new(source));
    }
    Ok(sources)
}

fn execute_on_passengers_modifier(
    context: &CommandContext,
) -> crate::command::node::RedirectModifierResult {
    let mut sources = Vec::new();
    if let Some(ref entity) = context.source.entity {
        let passengers = entity
            .get_entity()
            .passengers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        for passenger in passengers {
            let mut source = context.source.as_ref().clone();
            let name = passenger.get_name().get_text();
            let display_name = passenger.get_display_name();
            source.entity = Some(passenger);
            source.name = name;
            source.display_name = display_name;
            sources.push(Arc::new(source));
        }
    }
    Ok(sources)
}

#[allow(clippy::too_many_lines)]
pub fn register(dispatcher: &mut CommandDispatcher, registry: &PermissionRegistry) {
    registry.register_permission_or_panic(Permission::new(
        PERMISSION,
        DESCRIPTION,
        PermissionDefault::Op(PermissionLvl::Two),
    ));

    let builder = command("execute", DESCRIPTION)
        .requires(PERMISSION)
        .then(literal("run").redirect(Redirection::Root))
        .then(super::execute_store::store_node())
        .then(
            literal("as").then(argument("targets", EntityArgumentType::Entities).fork(
                Redirection::Root,
                RedirectModifier::Custom(Arc::new(execute_as_modifier)),
            )),
        )
        .then(
            literal("at").then(argument("targets", EntityArgumentType::Entities).fork(
                Redirection::Root,
                RedirectModifier::Custom(Arc::new(execute_at_modifier)),
            )),
        )
        .then(literal("in").then(
            argument("dimension", ResourceKeyArgument(DIMENSION_REGISTRY)).redirect_with_modifier(
                Redirection::Root,
                RedirectModifier::Custom(Arc::new(execute_in_modifier)),
            ),
        ))
        .then(
            literal("positioned")
                .then(
                    literal("as").then(argument("targets", EntityArgumentType::Entities).fork(
                        Redirection::Root,
                        RedirectModifier::Custom(Arc::new(execute_positioned_as_modifier)),
                    )),
                )
                .then(
                    literal("over").then(
                        argument(
                            "heightmap",
                            ClientParsed::new(
                                EnumNameArgumentType(&[
                                    "world_surface",
                                    "ocean_floor",
                                    "motion_blocking",
                                    "motion_blocking_no_leaves",
                                ]),
                                JavaClientArgumentType::Heightmap,
                            ),
                        )
                        .redirect_with_modifier(
                            Redirection::Root,
                            RedirectModifier::Custom(Arc::new(execute_positioned_over_modifier)),
                        ),
                    ),
                )
                .then(
                    argument("pos", Vec3ArgumentType::Default).redirect_with_modifier(
                        Redirection::Root,
                        RedirectModifier::Custom(Arc::new(execute_positioned_modifier)),
                    ),
                ),
        )
        .then(
            literal("rotated")
                .then(
                    literal("as").then(argument("targets", EntityArgumentType::Entities).fork(
                        Redirection::Root,
                        RedirectModifier::Custom(Arc::new(execute_rotated_as_modifier)),
                    )),
                )
                .then(
                    argument("rot", RotationArgumentType).redirect_with_modifier(
                        Redirection::Root,
                        RedirectModifier::Custom(Arc::new(execute_rotated_modifier)),
                    ),
                ),
        )
        .then(literal("align").then(
            argument("axes", SwizzleArgumentType).redirect_with_modifier(
                Redirection::Root,
                RedirectModifier::Custom(Arc::new(execute_align_modifier)),
            ),
        ))
        .then(literal("anchored").then(
            argument("anchor", EntityAnchorArgumentType).redirect_with_modifier(
                Redirection::Root,
                RedirectModifier::Custom(Arc::new(execute_anchored_modifier)),
            ),
        ))
        .then(
            literal("facing")
                .then(literal("entity").then(
                    argument("targets", EntityArgumentType::Entities).then(
                        argument("anchor", EntityAnchorArgumentType).fork(
                            Redirection::Root,
                            RedirectModifier::Custom(Arc::new(execute_facing_entity_modifier)),
                        ),
                    ),
                ))
                .then(
                    argument("pos", Vec3ArgumentType::Default).redirect_with_modifier(
                        Redirection::Root,
                        RedirectModifier::Custom(Arc::new(execute_facing_modifier)),
                    ),
                ),
        )
        .then(literal("summon").then(
            argument("entity", ENTITY_TYPE_ARGUMENT.clone()).redirect_with_modifier(
                Redirection::Root,
                RedirectModifier::Custom(Arc::new(execute_summon_modifier)),
            ),
        ))
        .then(
            literal("on")
                .then(literal("owner").fork(
                    Redirection::Root,
                    RedirectModifier::Custom(Arc::new(execute_on_owner_modifier)),
                ))
                .then(literal("leasher").fork(
                    Redirection::Root,
                    RedirectModifier::Custom(Arc::new(execute_on_leasher_modifier)),
                ))
                .then(literal("target").fork(
                    Redirection::Root,
                    RedirectModifier::Custom(Arc::new(execute_on_target_modifier)),
                ))
                .then(literal("attacker").fork(
                    Redirection::Root,
                    RedirectModifier::Custom(Arc::new(execute_on_attacker_modifier)),
                ))
                .then(literal("vehicle").fork(
                    Redirection::Root,
                    RedirectModifier::Custom(Arc::new(execute_on_vehicle_modifier)),
                ))
                .then(literal("controller").fork(
                    Redirection::Root,
                    RedirectModifier::Custom(Arc::new(execute_on_controller_modifier)),
                ))
                .then(literal("origin").fork(
                    Redirection::Root,
                    RedirectModifier::Custom(Arc::new(execute_on_origin_modifier)),
                ))
                .then(literal("passengers").fork(
                    Redirection::Root,
                    RedirectModifier::Custom(Arc::new(execute_on_passengers_modifier)),
                )),
        )
        .then(
            literal("if")
                .then(
                    literal("function").then(
                        argument("name", FunctionArgumentType)
                            .suggests(super::function::FunctionSuggestionProvider)
                            .fork(
                                Redirection::Root,
                                RedirectModifier::Custom(Arc::new(execute_if_function_modifier)),
                            ),
                    ),
                )
                .then(
                    literal("predicate").then(
                        argument(
                            "predicate",
                            ClientParsed::new(
                                CheckedResourceOrIdArgumentType("predicate"),
                                JavaClientArgumentType::LootPredicate {
                                    context: pepo_data::command_registry::context_key_set::COMMAND_PREDICATE,
                                },
                            ),
                        )
                        .suggests(ExecutePredicateSuggestionProvider)
                        .fork(
                            Redirection::Root,
                            RedirectModifier::Custom(Arc::new(execute_if_predicate_modifier)),
                        )
                        .executes(ConditionalExecutor(execute_if_predicate_modifier)),
                    ),
                )
                .then(
                    literal("entity").then(
                        argument("entities", EntityArgumentType::Entities)
                            .fork(
                                Redirection::Root,
                                RedirectModifier::Custom(Arc::new(execute_if_entity_modifier)),
                            )
                            .executes(NumericConditionalExecutor {
                                expected: true,
                                count: count_entities,
                            }),
                    ),
                )
                .then(
                    literal("block").then(
                        argument("pos", BlockPosArgumentType).then(
                            argument("block", BlockPredicateArgumentType)
                                .fork(
                                    Redirection::Root,
                                    RedirectModifier::Custom(Arc::new(execute_if_block_modifier)),
                                )
                                .executes(ConditionalExecutor(execute_if_block_modifier)),
                        ),
                    ),
                )
                .then(
                    literal("loaded").then(
                        argument("pos", BlockPosArgumentType)
                            .fork(
                                Redirection::Root,
                                RedirectModifier::Custom(Arc::new(execute_if_loaded_modifier)),
                            )
                            .executes(ConditionalExecutor(execute_if_loaded_modifier)),
                    ),
                )
                .then(
                    literal("dimension").then(
                        argument("dimension", ResourceKeyArgument(DIMENSION_REGISTRY))
                            .fork(
                                Redirection::Root,
                                RedirectModifier::Custom(Arc::new(execute_if_dimension_modifier)),
                            )
                            .executes(ConditionalExecutor(execute_if_dimension_modifier)),
                    ),
                )
                .then(
                    literal("biome").then(
                        argument("pos", BlockPosArgumentType).then(
                            argument("biome", ResourceOrTagArgument(BIOME_REGISTRY.clone()))
                                .fork(
                                    Redirection::Root,
                                    RedirectModifier::Custom(Arc::new(execute_if_biome_modifier)),
                                )
                                .executes(ConditionalExecutor(execute_if_biome_modifier)),
                        ),
                    ),
                )
                .then(
                    literal("blocks").then(
                        argument("start", BlockPosArgumentType).then(
                            argument("end", BlockPosArgumentType).then(
                                argument("destination", BlockPosArgumentType)
                                    .then(
                                        literal("all")
                                            .fork(
                                                Redirection::Root,
                                                RedirectModifier::Custom(Arc::new(
                                                    execute_if_blocks_all_modifier,
                                                )),
                                            )
                                            .executes(NumericConditionalExecutor {
                                                expected: true,
                                                count: |context| count_blocks_match(context, false),
                                            }),
                                    )
                                    .then(
                                        literal("masked")
                                            .fork(
                                                Redirection::Root,
                                                RedirectModifier::Custom(Arc::new(
                                                    execute_if_blocks_masked_modifier,
                                                )),
                                            )
                                            .executes(NumericConditionalExecutor {
                                                expected: true,
                                                count: |context| count_blocks_match(context, true),
                                            }),
                                    ),
                            ),
                        ),
                    ),
                )
                .then(
                    literal("items")
                        .then(
                            literal("entity").then(
                                argument("source", EntityArgumentType::Entities).then(
                                    argument("slots", SlotsArgumentType).then(
                                        argument("item_predicate", ItemPredicateArgumentType)
                                            .fork(
                                                Redirection::Root,
                                                RedirectModifier::Custom(Arc::new(
                                                    execute_if_entity_items_modifier,
                                                )),
                                            )
                                            .executes(NumericConditionalExecutor {
                                                expected: true,
                                                count: count_entity_items_conditional,
                                            }),
                                    ),
                                ),
                            ),
                        )
                        .then(
                            literal("block").then(
                                argument("source", BlockPosArgumentType).then(
                                    argument("slots", SlotsArgumentType).then(
                                        argument("item_predicate", ItemPredicateArgumentType)
                                            .fork(
                                                Redirection::Root,
                                                RedirectModifier::Custom(Arc::new(
                                                    execute_if_block_items_modifier,
                                                )),
                                            )
                                            .executes(NumericConditionalExecutor {
                                                expected: true,
                                                count: count_block_items_conditional,
                                            }),
                                    ),
                                ),
                            ),
                        ),
                )
                .then(
                    literal("slots")
                        .then(
                            literal("entity").then(
                                argument("source", EntityArgumentType::Entities).then(
                                    argument("slots", SlotsArgumentType)
                                        .fork(
                                            Redirection::Root,
                                            RedirectModifier::Custom(Arc::new(
                                                execute_if_slots_modifier,
                                            )),
                                        )
                                        .executes(NumericConditionalExecutor {
                                            expected: true,
                                            count: count_entity_slots_conditional,
                                        }),
                                ),
                            ),
                        )
                        .then(
                            literal("block").then(
                                argument("source", BlockPosArgumentType).then(
                                    argument("slots", SlotsArgumentType)
                                        .fork(
                                            Redirection::Root,
                                            RedirectModifier::Custom(Arc::new(
                                                execute_if_block_slots_modifier,
                                            )),
                                        )
                                        .executes(NumericConditionalExecutor {
                                            expected: true,
                                            count: count_block_slots_conditional,
                                        }),
                                ),
                            ),
                        ),
                )
                .then(
                    literal("score").then(
                        argument("target", ScoreHolderArgumentType::Single).then(
                            argument("targetObjective", ObjectiveArgumentType)
                                .then(literal("matches").then(add_conditional(
                                    argument("range", IntRangeArgumentType),
                                    execute_if_score_matches_modifier,
                                )))
                                .then(literal("=").then(
                                    argument("source", ScoreHolderArgumentType::Single).then(
                                        add_conditional(
                                            argument("sourceObjective", ObjectiveArgumentType),
                                            execute_if_score_eq_modifier,
                                        ),
                                    ),
                                ))
                                .then(literal("<").then(
                                    argument("source", ScoreHolderArgumentType::Single).then(
                                        add_conditional(
                                            argument("sourceObjective", ObjectiveArgumentType),
                                            execute_if_score_lt_modifier,
                                        ),
                                    ),
                                ))
                                .then(literal("<=").then(
                                    argument("source", ScoreHolderArgumentType::Single).then(
                                        add_conditional(
                                            argument("sourceObjective", ObjectiveArgumentType),
                                            execute_if_score_le_modifier,
                                        ),
                                    ),
                                ))
                                .then(literal(">").then(
                                    argument("source", ScoreHolderArgumentType::Single).then(
                                        add_conditional(
                                            argument("sourceObjective", ObjectiveArgumentType),
                                            execute_if_score_gt_modifier,
                                        ),
                                    ),
                                ))
                                .then(literal(">=").then(
                                    argument("source", ScoreHolderArgumentType::Single).then(
                                        add_conditional(
                                            argument("sourceObjective", ObjectiveArgumentType),
                                            execute_if_score_ge_modifier,
                                        ),
                                    ),
                                )),
                        ),
                    ),
                )
                .then(
                    literal("data")
                        .then(
                            literal("block").then(
                                argument("source", BlockPosArgumentType).then(
                                    argument("path", NbtPathArgumentType)
                                        .fork(
                                            Redirection::Root,
                                            RedirectModifier::Custom(Arc::new(
                                                execute_if_data_block_modifier,
                                            )),
                                        )
                                        .executes(ConditionalExecutor(
                                            execute_if_data_block_modifier,
                                        )),
                                ),
                            ),
                        )
                        .then(
                            literal("entity").then(
                                argument("source", EntityArgumentType::Entity).then(
                                    argument("path", NbtPathArgumentType)
                                        .fork(
                                            Redirection::Root,
                                            RedirectModifier::Custom(Arc::new(
                                                execute_if_data_entity_modifier,
                                            )),
                                        )
                                        .executes(ConditionalExecutor(
                                            execute_if_data_entity_modifier,
                                        )),
                                ),
                            ),
                        )
                        .then(
                            literal("storage").then(
                                argument("source", IdentifierArgumentType).then(
                                    argument("path", NbtPathArgumentType)
                                        .fork(
                                            Redirection::Root,
                                            RedirectModifier::Custom(Arc::new(
                                                execute_if_data_storage_modifier,
                                            )),
                                        )
                                        .executes(ConditionalExecutor(
                                            execute_if_data_storage_modifier,
                                        )),
                                ),
                            ),
                        ),
                )
                .then(
                    literal("stopwatch").then(
                        argument("id", IdentifierArgumentType).then(
                            argument("range", FloatRangeArgumentType)
                                .fork(
                                    Redirection::Root,
                                    RedirectModifier::Custom(Arc::new(
                                        execute_if_stopwatch_modifier,
                                    )),
                                )
                                .executes(ConditionalExecutor(execute_if_stopwatch_modifier)),
                        ),
                    ),
                ),
        )
        .then(
            literal("unless")
                .then(
                    literal("function").then(
                        argument("name", FunctionArgumentType)
                            .suggests(super::function::FunctionSuggestionProvider)
                            .fork(
                                Redirection::Root,
                                RedirectModifier::Custom(Arc::new(
                                    execute_unless_function_modifier,
                                )),
                            ),
                    ),
                )
                .then(
                    literal("predicate").then(
                        argument(
                            "predicate",
                            ClientParsed::new(
                                CheckedResourceOrIdArgumentType("predicate"),
                                JavaClientArgumentType::LootPredicate {
                                    context: pepo_data::command_registry::context_key_set::COMMAND_PREDICATE,
                                },
                            ),
                        )
                        .suggests(ExecutePredicateSuggestionProvider)
                        .fork(
                            Redirection::Root,
                            RedirectModifier::Custom(Arc::new(execute_unless_predicate_modifier)),
                        )
                        .executes(ConditionalExecutor(execute_unless_predicate_modifier)),
                    ),
                )
                .then(
                    literal("entity").then(
                        argument("entities", EntityArgumentType::Entities)
                            .fork(
                                Redirection::Root,
                                RedirectModifier::Custom(Arc::new(execute_unless_entity_modifier)),
                            )
                            .executes(NumericConditionalExecutor {
                                expected: false,
                                count: count_entities,
                            }),
                    ),
                )
                .then(
                    literal("block").then(
                        argument("pos", BlockPosArgumentType).then(
                            argument("block", BlockPredicateArgumentType)
                                .fork(
                                    Redirection::Root,
                                    RedirectModifier::Custom(Arc::new(
                                        execute_unless_block_modifier,
                                    )),
                                )
                                .executes(ConditionalExecutor(execute_unless_block_modifier)),
                        ),
                    ),
                )
                .then(
                    literal("loaded").then(
                        argument("pos", BlockPosArgumentType)
                            .fork(
                                Redirection::Root,
                                RedirectModifier::Custom(Arc::new(execute_unless_loaded_modifier)),
                            )
                            .executes(ConditionalExecutor(execute_unless_loaded_modifier)),
                    ),
                )
                .then(
                    literal("dimension").then(
                        argument("dimension", ResourceKeyArgument(DIMENSION_REGISTRY))
                            .fork(
                                Redirection::Root,
                                RedirectModifier::Custom(Arc::new(
                                    execute_unless_dimension_modifier,
                                )),
                            )
                            .executes(ConditionalExecutor(execute_unless_dimension_modifier)),
                    ),
                )
                .then(
                    literal("biome").then(
                        argument("pos", BlockPosArgumentType).then(
                            argument("biome", ResourceOrTagArgument(BIOME_REGISTRY.clone()))
                                .fork(
                                    Redirection::Root,
                                    RedirectModifier::Custom(Arc::new(
                                        execute_unless_biome_modifier,
                                    )),
                                )
                                .executes(ConditionalExecutor(execute_unless_biome_modifier)),
                        ),
                    ),
                )
                .then(
                    literal("blocks").then(
                        argument("start", BlockPosArgumentType).then(
                            argument("end", BlockPosArgumentType).then(
                                argument("destination", BlockPosArgumentType)
                                    .then(
                                        literal("all")
                                            .fork(
                                                Redirection::Root,
                                                RedirectModifier::Custom(Arc::new(
                                                    execute_unless_blocks_all_modifier,
                                                )),
                                            )
                                            .executes(NumericConditionalExecutor {
                                                expected: false,
                                                count: |context| count_blocks_match(context, false),
                                            }),
                                    )
                                    .then(
                                        literal("masked")
                                            .fork(
                                                Redirection::Root,
                                                RedirectModifier::Custom(Arc::new(
                                                    execute_unless_blocks_masked_modifier,
                                                )),
                                            )
                                            .executes(NumericConditionalExecutor {
                                                expected: false,
                                                count: |context| count_blocks_match(context, true),
                                            }),
                                    ),
                            ),
                        ),
                    ),
                )
                .then(
                    literal("items")
                        .then(
                            literal("entity").then(
                                argument("source", EntityArgumentType::Entities).then(
                                    argument("slots", SlotsArgumentType).then(
                                        argument("item_predicate", ItemPredicateArgumentType)
                                            .fork(
                                                Redirection::Root,
                                                RedirectModifier::Custom(Arc::new(
                                                    execute_unless_entity_items_modifier,
                                                )),
                                            )
                                            .executes(NumericConditionalExecutor {
                                                expected: false,
                                                count: count_entity_items_conditional,
                                            }),
                                    ),
                                ),
                            ),
                        )
                        .then(
                            literal("block").then(
                                argument("source", BlockPosArgumentType).then(
                                    argument("slots", SlotsArgumentType).then(
                                        argument("item_predicate", ItemPredicateArgumentType)
                                            .fork(
                                                Redirection::Root,
                                                RedirectModifier::Custom(Arc::new(
                                                    execute_unless_block_items_modifier,
                                                )),
                                            )
                                            .executes(NumericConditionalExecutor {
                                                expected: false,
                                                count: count_block_items_conditional,
                                            }),
                                    ),
                                ),
                            ),
                        ),
                )
                .then(
                    literal("slots")
                        .then(
                            literal("entity").then(
                                argument("source", EntityArgumentType::Entities).then(
                                    argument("slots", SlotsArgumentType)
                                        .fork(
                                            Redirection::Root,
                                            RedirectModifier::Custom(Arc::new(
                                                execute_unless_slots_modifier,
                                            )),
                                        )
                                        .executes(NumericConditionalExecutor {
                                            expected: false,
                                            count: count_entity_slots_conditional,
                                        }),
                                ),
                            ),
                        )
                        .then(
                            literal("block").then(
                                argument("source", BlockPosArgumentType).then(
                                    argument("slots", SlotsArgumentType)
                                        .fork(
                                            Redirection::Root,
                                            RedirectModifier::Custom(Arc::new(
                                                execute_unless_block_slots_modifier,
                                            )),
                                        )
                                        .executes(NumericConditionalExecutor {
                                            expected: false,
                                            count: count_block_slots_conditional,
                                        }),
                                ),
                            ),
                        ),
                )
                .then(
                    literal("score").then(
                        argument("target", ScoreHolderArgumentType::Single).then(
                            argument("targetObjective", ObjectiveArgumentType)
                                .then(literal("matches").then(add_conditional(
                                    argument("range", IntRangeArgumentType),
                                    execute_unless_score_matches_modifier,
                                )))
                                .then(literal("=").then(
                                    argument("source", ScoreHolderArgumentType::Single).then(
                                        add_conditional(
                                            argument("sourceObjective", ObjectiveArgumentType),
                                            execute_unless_score_eq_modifier,
                                        ),
                                    ),
                                ))
                                .then(literal("<").then(
                                    argument("source", ScoreHolderArgumentType::Single).then(
                                        add_conditional(
                                            argument("sourceObjective", ObjectiveArgumentType),
                                            execute_unless_score_lt_modifier,
                                        ),
                                    ),
                                ))
                                .then(literal("<=").then(
                                    argument("source", ScoreHolderArgumentType::Single).then(
                                        add_conditional(
                                            argument("sourceObjective", ObjectiveArgumentType),
                                            execute_unless_score_le_modifier,
                                        ),
                                    ),
                                ))
                                .then(literal(">").then(
                                    argument("source", ScoreHolderArgumentType::Single).then(
                                        add_conditional(
                                            argument("sourceObjective", ObjectiveArgumentType),
                                            execute_unless_score_gt_modifier,
                                        ),
                                    ),
                                ))
                                .then(literal(">=").then(
                                    argument("source", ScoreHolderArgumentType::Single).then(
                                        add_conditional(
                                            argument("sourceObjective", ObjectiveArgumentType),
                                            execute_unless_score_ge_modifier,
                                        ),
                                    ),
                                )),
                        ),
                    ),
                )
                .then(
                    literal("data")
                        .then(
                            literal("block").then(
                                argument("source", BlockPosArgumentType).then(
                                    argument("path", NbtPathArgumentType)
                                        .fork(
                                            Redirection::Root,
                                            RedirectModifier::Custom(Arc::new(
                                                execute_unless_data_block_modifier,
                                            )),
                                        )
                                        .executes(ConditionalExecutor(
                                            execute_unless_data_block_modifier,
                                        )),
                                ),
                            ),
                        )
                        .then(
                            literal("entity").then(
                                argument("source", EntityArgumentType::Entity).then(
                                    argument("path", NbtPathArgumentType)
                                        .fork(
                                            Redirection::Root,
                                            RedirectModifier::Custom(Arc::new(
                                                execute_unless_data_entity_modifier,
                                            )),
                                        )
                                        .executes(ConditionalExecutor(
                                            execute_unless_data_entity_modifier,
                                        )),
                                ),
                            ),
                        )
                        .then(
                            literal("storage").then(
                                argument("source", IdentifierArgumentType).then(
                                    argument("path", NbtPathArgumentType)
                                        .fork(
                                            Redirection::Root,
                                            RedirectModifier::Custom(Arc::new(
                                                execute_unless_data_storage_modifier,
                                            )),
                                        )
                                        .executes(ConditionalExecutor(
                                            execute_unless_data_storage_modifier,
                                        )),
                                ),
                            ),
                        ),
                )
                .then(
                    literal("stopwatch").then(
                        argument("id", IdentifierArgumentType).then(
                            argument("range", FloatRangeArgumentType)
                                .fork(
                                    Redirection::Root,
                                    RedirectModifier::Custom(Arc::new(
                                        execute_unless_stopwatch_modifier,
                                    )),
                                )
                                .executes(ConditionalExecutor(execute_unless_stopwatch_modifier)),
                        ),
                    ),
                ),
        );

    let execute_node_id = dispatcher.register(builder);

    set_redirects_to_execute(
        &mut dispatcher.tree,
        NodeId::from(execute_node_id),
        execute_node_id,
    );
}

fn set_redirects_to_execute(tree: &mut Tree, parent: NodeId, execute_id: CommandNodeId) {
    for child_id in tree.get_children(parent) {
        if let Some(redirect) = tree[child_id].redirect()
            && matches!(redirect, Redirection::Root)
            && tree[child_id].name() != "run"
        {
            tree[child_id].set_redirect(Some(Redirection::Local(NodeId::from(execute_id))));
        }
        set_redirects_to_execute(tree, child_id, execute_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::CommandSource;
    use crate::world::scoreboard::{NoTarget, ScoreboardObjective};
    use pepo_protocol::java::client::play::RenderType;

    #[test]
    fn score_lookup_distinguishes_missing_objectives_and_scores() {
        let mut scoreboard = Scoreboard::new();
        let error = get_score_value(&scoreboard, "#target", "missing").unwrap_err();
        let message = serde_json::to_value(error.message).unwrap();
        assert_eq!(
            message["translate"],
            translation::java::ARGUMENTS_OBJECTIVE_NOTFOUND
        );
        let first = &message["with"][0];
        // Plain text components serialise as bare strings.
        assert_eq!(first.get("text").unwrap_or(first), "missing");

        for criterion in ["dummy", "health"] {
            scoreboard.add_objective(
                &NoTarget,
                ScoreboardObjective::new(
                    criterion,
                    TextComponent::text(criterion),
                    RenderType::Integer,
                    None,
                    criterion,
                ),
            );
            assert_eq!(
                get_score_value(&scoreboard, "#target", criterion).unwrap(),
                None
            );
            assert!(scoreboard.get_score("#target", criterion).is_none());
            for value in [0, -7, i32::MAX] {
                scoreboard.set_score_value(&NoTarget, "#target", criterion, value);
                assert_eq!(
                    get_score_value(&scoreboard, "#target", criterion).unwrap(),
                    Some(value)
                );
            }
        }
    }

    #[test]
    fn add_conditionals_accept_single_score_holders() {
        let mut dispatcher = CommandDispatcher::new();
        register(&mut dispatcher, &PermissionRegistry::default());
        let source = Arc::new(CommandSource::dummy());
        for condition in ["if", "unless"] {
            for holder in ["Fake", "#temp", "$x", "@s", "@e[limit=1]"] {
                for comparison in [
                    "matches 1..",
                    "= @s other",
                    "< @e[limit=1] other",
                    "<= $reference other",
                    "> #reference other",
                    ">= Fake other",
                ] {
                    let input = format!("execute {condition} score {holder} test {comparison}");
                    let result = dispatcher.parse_input(&input, &source);
                    assert!(result.errors.is_empty(), "{input}: {:?}", result.errors);
                    assert_eq!(result.reader.remaining_length(), 0, "{input}");
                    assert!(result.context.build(&input).command.is_some(), "{input}");
                }
            }
        }
    }

    #[test]
    fn add_conditionals_reject_multiple_holder_selectors() {
        let mut dispatcher = CommandDispatcher::new();
        register(&mut dispatcher, &PermissionRegistry::default());
        let source = Arc::new(CommandSource::dummy());
        for condition in ["if", "unless"] {
            for arguments in [
                "@a test matches 1",
                "@e test matches 1",
                "Fake test = @a other",
                "@s test >= @e other",
            ] {
                let input = format!("execute {condition} score {arguments}");
                let result = dispatcher.parse_input(&input, &source);
                assert!(!result.errors.is_empty(), "{input}");
            }
        }
    }
}
