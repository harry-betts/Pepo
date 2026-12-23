use pumpkin_data::world::SAY_COMMAND;
use pumpkin_util::text::TextComponent;

use crate::command::argument_builder::{ArgumentBuilder, argument, command};
use crate::command::argument_types::message::MessageArgumentType;
use crate::command::context::command_context::CommandContext;
use crate::command::node::dispatcher::CommandDispatcher;
use crate::command::node::{CommandExecutor, CommandExecutorResult};
use pumpkin_util::PermissionLvl;
use pumpkin_util::permission::{Permission, PermissionDefault, PermissionRegistry};

const NAME: &str = "say";

const DESCRIPTION: &str = "Broadcast a message to all Players.";
const PERMISSION: &str = "minecraft:command.say";
const ARG_MESSAGE: &str = "message";

struct Executor;

impl CommandExecutor for Executor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let msg = context.get_argument::<String>(ARG_MESSAGE)?;
        let signed = crate::net::chat::signed_command_message(context, ARG_MESSAGE);
        // Vanilla echoes the broadcast to the server log (`[Server] text`), marked when it carries no signature.
        let tag = if signed.is_some() {
            ""
        } else {
            "[Not Secure] "
        };
        tracing::info!(
            "{tag}[{}] {msg}",
            context.source.display_name.clone().get_text()
        );

        if let Some((player, message)) = signed {
            context.server().broadcast_chat_message(
                &message,
                crate::entity::player::Player::is_text_filtering_enabled,
                Some(&player),
                (SAY_COMMAND + 1).into(),
                &context.source.display_name,
                None,
            );
            return Ok(1);
        }

        context.server().broadcast_message(
            &TextComponent::text(msg.clone()),
            &context.source.display_name,
            SAY_COMMAND,
            None,
        );

        Ok(1)
    }
}

pub fn register(dispatcher: &mut CommandDispatcher, registry: &PermissionRegistry) {
    registry.register_permission_or_panic(Permission::new(
        PERMISSION,
        DESCRIPTION,
        PermissionDefault::Op(PermissionLvl::Two),
    ));
    dispatcher.register(
        command(NAME, DESCRIPTION)
            .requires(PERMISSION)
            .then(argument(ARG_MESSAGE, MessageArgumentType).executes(Executor)),
    );
}
