//! Vanilla `/version` (`VersionCommand`, as registered on a dedicated server). Pumpkin's own
//! build information is shown by `/pumpkin`.

use pumpkin_data::packet::CURRENT_MC_VERSION;
use pumpkin_data::translation;
use pumpkin_util::PermissionLvl;
use pumpkin_util::permission::{Permission, PermissionDefault, PermissionRegistry};
use pumpkin_util::text::TextComponent;

use crate::command::argument_builder::{ArgumentBuilder, command};
use crate::command::context::command_context::CommandContext;
use crate::command::node::dispatcher::CommandDispatcher;
use crate::command::node::{CommandExecutor, CommandExecutorResult};
use crate::data::datapack::pack_view::DATA_PACK_FORMAT;

const DESCRIPTION: &str = "Shows the game version of the server.";
const PERMISSION: &str = "minecraft:command.version";

/// The values of the 26.3 `version.json` that are not otherwise known to the server.
const SERIES: &str = "main";
/// `java.util.Date.toString()` of `build_time`, in UTC.
const BUILD_TIME: &str = "Tue Sep 15 11:20:48 UTC 2026";
const RESOURCE_PACK_FORMAT: (u32, u32) = (97, 1);

struct VersionExecutor;

impl CommandExecutor for VersionExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let send = |key: &'static str, args: Vec<TextComponent>| {
            context
                .source
                .send_message(TextComponent::translate_cross(key, key, args));
        };
        let text = |value: String| vec![TextComponent::text(value)];

        let version = CURRENT_MC_VERSION.to_string();
        let protocol = CURRENT_MC_VERSION.protocol_version();
        let (data_major, data_minor) = DATA_PACK_FORMAT;
        let (resource_major, resource_minor) = RESOURCE_PACK_FORMAT;

        send(translation::java::COMMANDS_VERSION_HEADER, Vec::new());
        send(
            translation::java::COMMANDS_VERSION_ID,
            text(version.clone()),
        );
        send(translation::java::COMMANDS_VERSION_NAME, text(version));
        send(
            translation::java::COMMANDS_VERSION_DATA,
            text(pumpkin_world::CURRENT_MC_DATA_VERSION.to_string()),
        );
        send(
            translation::java::COMMANDS_VERSION_SERIES,
            text(SERIES.to_string()),
        );
        send(
            translation::java::COMMANDS_VERSION_PROTOCOL,
            vec![
                TextComponent::text(protocol.to_string()),
                TextComponent::text(format!("0x{protocol:x}")),
            ],
        );
        send(
            translation::java::COMMANDS_VERSION_BUILD_TIME,
            text(BUILD_TIME.to_string()),
        );
        send(
            translation::java::COMMANDS_VERSION_PACK_RESOURCE,
            text(format!("{resource_major}.{resource_minor}")),
        );
        send(
            translation::java::COMMANDS_VERSION_PACK_DATA,
            text(format!("{data_major}.{data_minor}")),
        );
        send(translation::java::COMMANDS_VERSION_STABLE_YES, Vec::new());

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
        command("version", DESCRIPTION)
            .requires(PERMISSION)
            .executes(VersionExecutor),
    );
}
