use crate::command::argument_builder::{ArgumentBuilder, argument, command, literal};
use crate::command::argument_types::core::integer::IntegerArgumentType;
use crate::command::argument_types::objective::ObjectiveArgumentType;
use crate::command::context::command_context::CommandContext;
use crate::command::errors::error_types::CommandErrorType;
use crate::command::node::dispatcher::CommandDispatcher;
use crate::command::node::{CommandExecutor, CommandExecutorResult};
use crate::entity::EntityBase;
use pumpkin_data::translation;
use pumpkin_util::permission::{Permission, PermissionDefault, PermissionRegistry};
use pumpkin_util::text::TextComponent;

const DESCRIPTION: &str = "Modifies a trigger scoreboard objective.";
const PERMISSION: &str = "minecraft:command.trigger";

const ARG_OBJECTIVE: &str = "objective";
const ARG_VALUE: &str = "value";

const INVALID_TRIGGER_ERROR: CommandErrorType<0> = CommandErrorType::new(
    translation::java::COMMANDS_TRIGGER_FAILED_INVALID,
    translation::java::COMMANDS_TRIGGER_FAILED_INVALID,
);

const UNPRIMED_TRIGGER_ERROR: CommandErrorType<0> = CommandErrorType::new(
    translation::java::COMMANDS_TRIGGER_FAILED_UNPRIMED,
    translation::java::COMMANDS_TRIGGER_FAILED_UNPRIMED,
);

struct SimpleTriggerExecutor;

/// Vanilla `Objective.getFormattedDisplayName`: the display name with a hover showing the objective name, in square brackets.
fn formatted_objective_name(display_name: TextComponent, name: &str) -> TextComponent {
    TextComponent::translate_cross(
        translation::java::CHAT_SQUARE_BRACKETS,
        translation::java::CHAT_SQUARE_BRACKETS,
        [
            display_name.hover_event(pumpkin_util::text::hover::HoverEvent::show_text(
                TextComponent::text(name.to_string()),
            )),
        ],
    )
}

impl CommandExecutor for SimpleTriggerExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let player = context.source.player_or_err()?;
        let player_name = player.gameprofile.name.clone();
        // resolved before the scoreboard lock: the display name reads the player's team through the same mutex
        let player_display_name = player.get_display_name();
        let objective_name = ObjectiveArgumentType::get(context, ARG_OBJECTIVE)?.to_string();

        let world = context.world().clone();

        let mut scoreboard = world
            .scoreboard
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);

        let Some(objective) = scoreboard.get_objectives().get(&objective_name) else {
            return Err(INVALID_TRIGGER_ERROR.create_without_context());
        };

        if objective.criterion != "trigger" {
            return Err(INVALID_TRIGGER_ERROR.create_without_context());
        }

        let objective_display_name =
            formatted_objective_name(objective.display_name.clone(), &objective_name);

        let is_locked = scoreboard
            .get_scores()
            .get(&objective_name)
            .and_then(|m| m.get(&player_name))
            .is_none_or(|s| s.locked);

        if is_locked {
            return Err(UNPRIMED_TRIGGER_ERROR.create_without_context());
        }

        let current_value = scoreboard
            .get_scores()
            .get(&objective_name)
            .and_then(|m| m.get(&player_name))
            .map_or(0, |s| s.value.0);

        let new_value = current_value + 1;

        scoreboard.set_score_value_with_display_name_and_locked(
            &world,
            player_name,
            objective_name.clone(),
            new_value,
            Some(player_display_name),
            true,
        );

        context.source.send_feedback(
            TextComponent::translate_cross(
                translation::java::COMMANDS_TRIGGER_SIMPLE_SUCCESS,
                translation::java::COMMANDS_TRIGGER_SIMPLE_SUCCESS,
                [objective_display_name],
            ),
            true,
        );

        Ok(new_value)
    }
}

struct AddTriggerExecutor;

impl CommandExecutor for AddTriggerExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let player = context.source.player_or_err()?;
        let player_name = player.gameprofile.name.clone();
        // resolved before the scoreboard lock: the display name reads the player's team through the same mutex
        let player_display_name = player.get_display_name();
        let objective_name = ObjectiveArgumentType::get(context, ARG_OBJECTIVE)?.to_string();
        let value = IntegerArgumentType::get(context, ARG_VALUE)?;

        let world = context.world().clone();

        let mut scoreboard = world
            .scoreboard
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);

        let Some(objective) = scoreboard.get_objectives().get(&objective_name) else {
            return Err(INVALID_TRIGGER_ERROR.create_without_context());
        };

        if objective.criterion != "trigger" {
            return Err(INVALID_TRIGGER_ERROR.create_without_context());
        }

        let objective_display_name =
            formatted_objective_name(objective.display_name.clone(), &objective_name);

        let is_locked = scoreboard
            .get_scores()
            .get(&objective_name)
            .and_then(|m| m.get(&player_name))
            .is_none_or(|s| s.locked);

        if is_locked {
            return Err(UNPRIMED_TRIGGER_ERROR.create_without_context());
        }

        let current_value = scoreboard
            .get_scores()
            .get(&objective_name)
            .and_then(|m| m.get(&player_name))
            .map_or(0, |s| s.value.0);

        let new_value = current_value + value;

        scoreboard.set_score_value_with_display_name_and_locked(
            &world,
            player_name,
            objective_name.clone(),
            new_value,
            Some(player_display_name),
            true,
        );

        context.source.send_feedback(
            TextComponent::translate_cross(
                translation::java::COMMANDS_TRIGGER_ADD_SUCCESS,
                translation::java::COMMANDS_TRIGGER_ADD_SUCCESS,
                [
                    objective_display_name,
                    TextComponent::text(value.to_string()),
                ],
            ),
            true,
        );

        Ok(new_value)
    }
}

struct SetTriggerExecutor;

impl CommandExecutor for SetTriggerExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let player = context.source.player_or_err()?;
        let player_name = player.gameprofile.name.clone();
        // resolved before the scoreboard lock: the display name reads the player's team through the same mutex
        let player_display_name = player.get_display_name();
        let objective_name = ObjectiveArgumentType::get(context, ARG_OBJECTIVE)?.to_string();
        let value = IntegerArgumentType::get(context, ARG_VALUE)?;

        let world = context.world().clone();

        let mut scoreboard = world
            .scoreboard
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);

        let Some(objective) = scoreboard.get_objectives().get(&objective_name) else {
            return Err(INVALID_TRIGGER_ERROR.create_without_context());
        };

        if objective.criterion != "trigger" {
            return Err(INVALID_TRIGGER_ERROR.create_without_context());
        }

        let objective_display_name =
            formatted_objective_name(objective.display_name.clone(), &objective_name);

        let is_locked = scoreboard
            .get_scores()
            .get(&objective_name)
            .and_then(|m| m.get(&player_name))
            .is_none_or(|s| s.locked);

        if is_locked {
            return Err(UNPRIMED_TRIGGER_ERROR.create_without_context());
        }

        scoreboard.set_score_value_with_display_name_and_locked(
            &world,
            player_name,
            objective_name.clone(),
            value,
            Some(player_display_name),
            true,
        );

        context.source.send_feedback(
            TextComponent::translate_cross(
                translation::java::COMMANDS_TRIGGER_SET_SUCCESS,
                translation::java::COMMANDS_TRIGGER_SET_SUCCESS,
                [
                    objective_display_name,
                    TextComponent::text(value.to_string()),
                ],
            ),
            true,
        );

        Ok(value)
    }
}

pub fn register(dispatcher: &mut CommandDispatcher, registry: &PermissionRegistry) {
    registry.register_permission_or_panic(Permission::new(
        PERMISSION,
        DESCRIPTION,
        PermissionDefault::Allow,
    ));

    dispatcher.register(
        command("trigger", DESCRIPTION).requires(PERMISSION).then(
            argument(ARG_OBJECTIVE, ObjectiveArgumentType)
                .executes(SimpleTriggerExecutor)
                .then(literal("add").then(
                    argument(ARG_VALUE, IntegerArgumentType::any()).executes(AddTriggerExecutor),
                ))
                .then(literal("set").then(
                    argument(ARG_VALUE, IntegerArgumentType::any()).executes(SetTriggerExecutor),
                )),
        ),
    );
}
