use std::sync::Arc;

use pumpkin_data::translation;
use pumpkin_util::PermissionLvl;
use pumpkin_util::permission::{Permission, PermissionDefault, PermissionRegistry};
use pumpkin_util::text::TextComponent;

use crate::command::argument_builder::{ArgumentBuilder, command};
use crate::command::context::command_context::CommandContext;
use crate::command::context::command_source::CommandSource;
use crate::command::node::dispatcher::CommandDispatcher;
use crate::command::node::{CommandExecutor, CommandExecutorResult};
use crate::server::Server;

const DESCRIPTION: &str = "Reloads the server's datapacks.";
const PERMISSION: &str = "minecraft:command.reload";

struct ReloadExecutor;

impl CommandExecutor for ReloadExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let server = context.server().clone();
        // vanilla discovers new packs (logging the folder entries that are no pack) before announcing the reload
        let selected = server.discover_new_packs();
        let disabled = server.level_info.load().data_packs.disabled.clone();
        // Vanilla announces the reload before doing it, so the feedback
        // arrives even though reloading takes a moment.
        context.source.send_feedback(
            TextComponent::translate_cross(
                translation::java::COMMANDS_RELOAD_SUCCESS,
                translation::java::COMMANDS_RELOAD_SUCCESS,
                [],
            ),
            true,
        );
        reload_packs(&context.source, &server, selected, disabled);

        Ok(0)
    }
}

/// vanilla `ReloadCommand.reloadPacks`: reloads with the given pack selection; a failed reload keeps the old data
/// and selection and tells the source so.
pub fn reload_packs(
    source: &CommandSource,
    server: &Arc<Server>,
    enabled: Vec<String>,
    disabled: Vec<String>,
) {
    if server.reload_resources(server, enabled, disabled).is_err() {
        tracing::warn!("Failed to execute reload");
        source.send_error(TextComponent::translate_cross(
            translation::java::COMMANDS_RELOAD_FAILURE,
            translation::java::COMMANDS_RELOAD_FAILURE,
            [],
        ));
    }
}

pub fn register(dispatcher: &mut CommandDispatcher, registry: &PermissionRegistry) {
    registry.register_permission_or_panic(Permission::new(
        PERMISSION,
        DESCRIPTION,
        PermissionDefault::Op(PermissionLvl::Two),
    ));

    dispatcher.register(
        command("reload", DESCRIPTION)
            .requires(PERMISSION)
            .executes(ReloadExecutor),
    );
}
