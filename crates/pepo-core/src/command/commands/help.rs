use crate::command::argument_builder::{ArgumentBuilder, argument, command};
use crate::command::argument_types::core::string::StringArgumentType;
use crate::command::context::command_context::CommandContext;
use crate::command::errors::error_types::{CommandErrorType, LiteralCommandErrorType};
use crate::command::node::dispatcher::CommandDispatcher;
use crate::command::node::{CommandExecutor, CommandExecutorResult};
use pepo_util::permission::{Permission, PermissionDefault, PermissionRegistry};
use pepo_util::text::TextComponent;
use pepo_util::text::click::ClickEvent;
use pepo_util::text::color::NamedColor;

const FAILED_ERROR_TYPE: CommandErrorType<0> =
    CommandErrorType::new("commands.help.failed", "commands.help.failed");
const PLUGIN_NOT_FOUND_ERROR_TYPE: LiteralCommandErrorType =
    LiteralCommandErrorType::new("Plugin not found or has no commands");

const DESCRIPTION: &str = "Print a help message.";
const PERMISSION: &str = "minecraft:command.help";

const ARG: &str = "command";

/// The order vanilla registers its root commands in: Brigadier's `/help` lists them like this (`LinkedHashMap` children).
const VANILLA_ROOT_ORDER: &[&str] = &[
    "advancement",
    "attribute",
    "execute",
    "bossbar",
    "clear",
    "clone",
    "compute",
    "damage",
    "data",
    "datapack",
    "debug",
    "defaultgamemode",
    "dialog",
    "difficulty",
    "effect",
    "me",
    "enchant",
    "experience",
    "xp",
    "fill",
    "fillbiome",
    "forceload",
    "function",
    "gamemode",
    "gamerule",
    "give",
    "help",
    "item",
    "kick",
    "kill",
    "list",
    "locate",
    "loot",
    "msg",
    "tell",
    "w",
    "swing",
    "particle",
    "place",
    "playsound",
    "posteffect",
    "random",
    "reload",
    "recipe",
    "fetchprofile",
    "return",
    "ride",
    "rotate",
    "say",
    "schedule",
    "scoreboard",
    "seed",
    "version",
    "setblock",
    "spawnpoint",
    "setworldspawn",
    "spectate",
    "spreadplayers",
    "stopsound",
    "stopwatch",
    "summon",
    "tag",
    "team",
    "teammsg",
    "tm",
    "teleport",
    "tp",
    "tellraw",
    "test",
    "tick",
    "time",
    "title",
    "trigger",
    "waypoint",
    "weather",
    "worldborder",
    "jfr",
    "ban-ip",
    "banlist",
    "ban",
    "deop",
    "op",
    "pardon",
    "pardon-ip",
    "perf",
    "save-all",
    "save-off",
    "save-on",
    "setidletimeout",
    "stop",
    "transfer",
    "whitelist",
];

/// Pepo-only built-in commands: registered and usable, but vanilla's `/help` has no such lines.
const NOT_LISTED_BY_HELP: &[&str] = &["pepo", "plugin", "plugins", "raid", "tps"];

impl HelpCommandExecutor {
    /// Vanilla `/help` without arguments: one plain chat line per command the source may use (its smart usage), in
    /// the order the commands were registered. Commands Pepo adds to the vanilla set stay out of the list.
    #[expect(
        clippy::unnecessary_wraps,
        reason = "the signature matches its siblings"
    )]
    fn all(context: &CommandContext) -> CommandExecutorResult {
        let server = context.server();

        let dispatcher = server.command_dispatcher.load();
        let mut commands: Vec<_> = dispatcher
            .get_all_permitted_commands_usage(&context.source)
            .into_iter()
            .filter(|(name, _)| !NOT_LISTED_BY_HELP.contains(name))
            .collect();
        // Vanilla commands first in vanilla's registration order, then plugin commands by name.
        commands.sort_by_key(|(name, _)| {
            VANILLA_ROOT_ORDER
                .iter()
                .position(|vanilla| vanilla == name)
                .unwrap_or(usize::MAX)
        });

        let commands_available = commands.len();
        for (_, (_, usage)) in commands {
            context
                .source
                .send_message(TextComponent::text(usage.into_string()));
        }

        Ok(commands_available as i32)
    }

    /// Vanilla `/help <command>`: the smart usage of the last node the input reaches. A plugin name that is no
    /// command lists that plugin's commands (Pepo's own).
    fn command(context: &CommandContext, input: &str) -> CommandExecutorResult {
        let dispatcher = context.server().command_dispatcher.load();
        let parsed = dispatcher.parse_input(input, &context.source);
        let Some(last) = parsed.context.nodes.last() else {
            drop(parsed);
            if dispatcher
                .get_all_permitted_commands_usage_by_plugin(&context.source, input)
                .is_empty()
            {
                return Err(FAILED_ERROR_TYPE.create_without_context());
            }
            return Self::plugin(context, input);
        };

        let usages = dispatcher.get_smart_usage(last.node, &context.source);
        for usage in &usages {
            context
                .source
                .send_message(TextComponent::text(format!("/{input} {usage}")));
        }
        Ok(usages.len() as i32)
    }

    fn plugin(context: &CommandContext, plugin_name: &str) -> CommandExecutorResult {
        let server = context.server();
        let dispatcher = server.command_dispatcher.load();
        let commands =
            dispatcher.get_all_permitted_commands_usage_by_plugin(&context.source, plugin_name);

        if commands.is_empty() {
            return Err(PLUGIN_NOT_FOUND_ERROR_TYPE.create_without_context());
        }

        let header_text = format!(" Help - Plugin: {plugin_name} ");
        let dashes = 52usize.saturating_sub(header_text.len() + 3) / 2;

        let mut message = TextComponent::empty()
            .add_child(
                TextComponent::text("-".repeat(dashes) + " ").color_named(NamedColor::Yellow),
            )
            .add_child(TextComponent::text(header_text))
            .add_child(
                TextComponent::text(" ".to_owned() + &"-".repeat(dashes) + "\n")
                    .color_named(NamedColor::Yellow),
            );

        let commands_len = commands.len();
        for (command, (description, usage)) in commands {
            let command_declaration = format!("/{command}");
            message = message.add_child(
                TextComponent::text(command_declaration.clone())
                    .color_named(NamedColor::Gold)
                    .add_child(TextComponent::text(" - ").color_named(NamedColor::Yellow))
                    .add_child(
                        TextComponent::text(description.to_owned() + "\n")
                            .color_named(NamedColor::White),
                    )
                    .add_child(TextComponent::text("    Usage: ").color_named(NamedColor::Yellow))
                    .add_child(
                        TextComponent::text(usage.into_string()).color_named(NamedColor::White),
                    )
                    .add_child(TextComponent::text("\n").color_named(NamedColor::White))
                    .click_event(ClickEvent::SuggestCommand {
                        command: command_declaration.into(),
                    }),
            );
        }

        message =
            message.add_child(TextComponent::text("-".repeat(52)).color_named(NamedColor::Yellow));

        context.source.send_message(message);
        Ok(commands_len as i32)
    }
}

struct HelpCommandExecutor;
impl CommandExecutor for HelpCommandExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        StringArgumentType::get(context, ARG).map_or_else(
            |_| Self::all(context),
            |input| Self::command(context, input),
        )
    }
}

pub fn register(dispatcher: &mut CommandDispatcher, registry: &PermissionRegistry) {
    registry.register_permission_or_panic(Permission::new(
        PERMISSION,
        DESCRIPTION,
        PermissionDefault::Allow,
    ));

    dispatcher.register(
        command("help", DESCRIPTION)
            .requires(PERMISSION)
            .then(argument(ARG, StringArgumentType::GreedyPhrase).executes(HelpCommandExecutor))
            .executes(HelpCommandExecutor),
    );
}
