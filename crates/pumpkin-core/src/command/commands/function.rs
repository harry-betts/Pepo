use pumpkin_data::translation;
use pumpkin_util::PermissionLvl;
use pumpkin_util::permission::{Permission, PermissionDefault, PermissionRegistry};
use pumpkin_util::text::TextComponent;

use crate::command::argument_builder::{ArgumentBuilder, argument, command, literal};
use crate::command::argument_types::coordinates::block_pos::BlockPosArgumentType;
use crate::command::argument_types::entity::EntityArgumentType;
use crate::command::argument_types::function::FunctionArgumentType;
use crate::command::argument_types::identifier::IdentifierArgumentType;
use crate::command::argument_types::nbt::NbtCompoundArgumentType;
use crate::command::argument_types::nbt_path::{NbtPath, NbtPathArgumentType};
use crate::command::commands::data::{TargetKind, get_single_tag};
use crate::command::context::command_context::CommandContext;
use crate::command::errors::error_types::CommandErrorType;
use crate::command::node::dispatcher::CommandDispatcher;
use crate::command::node::{CommandExecutor, CommandExecutorResult};
use crate::command::suggestion::provider::{SuggestionProvider, SuggestionProviderResult};
use crate::command::suggestion::suggestions::SuggestionsBuilder;
use crate::data::datapack::FunctionExecutionError;
use pumpkin_nbt::tag::NbtTag;

const DESCRIPTION: &str = "Runs commands found in the corresponding function files.";
const PERMISSION: &str = "minecraft:command.function";

static ERROR_UNKNOWN_FUNCTION: CommandErrorType<1> = CommandErrorType::new(
    translation::java::ARGUMENTS_FUNCTION_UNKNOWN,
    translation::java::ARGUMENTS_FUNCTION_UNKNOWN,
);
static ERROR_UNKNOWN_FUNCTION_TAG: CommandErrorType<1> = CommandErrorType::new(
    translation::java::ARGUMENTS_FUNCTION_TAG_UNKNOWN,
    translation::java::ARGUMENTS_FUNCTION_TAG_UNKNOWN,
);
static ERROR_NO_FUNCTIONS: CommandErrorType<1> = CommandErrorType::new(
    translation::java::COMMANDS_FUNCTION_SCHEDULED_NO_FUNCTIONS,
    translation::java::COMMANDS_FUNCTION_SCHEDULED_NO_FUNCTIONS,
);
static ERROR_FUNCTION_INSTANTIATION_FAILURE: CommandErrorType<2> = CommandErrorType::new(
    translation::java::COMMANDS_FUNCTION_INSTANTIATIONFAILURE,
    translation::java::COMMANDS_FUNCTION_INSTANTIATIONFAILURE,
);
static ERROR_ARGUMENT_NOT_COMPOUND: CommandErrorType<1> = CommandErrorType::new(
    translation::java::COMMANDS_FUNCTION_ERROR_ARGUMENT_NOT_COMPOUND,
    translation::java::COMMANDS_FUNCTION_ERROR_ARGUMENT_NOT_COMPOUND,
);

const fn nbt_tag_type_name(tag: &NbtTag) -> &'static str {
    match tag.get_type_id() {
        0 => "END",
        1 => "BYTE",
        2 => "SHORT",
        3 => "INT",
        4 => "LONG",
        5 => "FLOAT",
        6 => "DOUBLE",
        7 => "BYTE[]",
        8 => "STRING",
        9 => "LIST",
        10 => "COMPOUND",
        11 => "INT[]",
        12 => "LONG[]",
        _ => "unknown",
    }
}

pub(super) struct FunctionSuggestionProvider;

impl SuggestionProvider for FunctionSuggestionProvider {
    fn suggest(
        &self,
        context: &CommandContext,
        mut builder: SuggestionsBuilder,
    ) -> SuggestionProviderResult {
        let server = context.server();
        let function_names = server.datapack_manager.get_function_names();
        for name in function_names {
            builder = builder.suggest(name);
        }
        builder.build()
    }
}

#[derive(Clone, Copy)]
enum FunctionArgs {
    None,
    Inline,
    With { kind: TargetKind, has_path: bool },
}

struct FunctionExecutor(FunctionArgs);

impl CommandExecutor for FunctionExecutor {
    #[expect(
        clippy::too_many_lines,
        reason = "one flat sequence that follows vanilla's source"
    )]
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let name_str = FunctionArgumentType::get(context, "name")?;
        let server = context.server();

        // 26.4: an unknown function tag is its own error; only an empty tag is `scheduled.no_functions`
        let ids = match server.datapack_manager.resolve_function_ids(name_str) {
            Ok(ids) => ids,
            Err(_) if name_str.starts_with('#') => {
                let id = name_str.trim_start_matches('#');
                let id = if id.contains(':') {
                    id.to_string()
                } else {
                    format!("minecraft:{id}")
                };
                return Err(
                    ERROR_UNKNOWN_FUNCTION_TAG.create_without_context(TextComponent::text(id))
                );
            }
            Err(_) => {
                return Err(ERROR_UNKNOWN_FUNCTION
                    .create_without_context(TextComponent::text(name_str.to_string())));
            }
        };
        if ids.is_empty() {
            return Err(
                ERROR_NO_FUNCTIONS.create_without_context(TextComponent::text(
                    name_str.trim_start_matches('#').to_string(),
                )),
            );
        }
        // vanilla evaluates the macro arguments first, then announces the scheduled functions, then instantiates and
        // runs them
        let arguments = match self.0 {
            FunctionArgs::None => None,
            FunctionArgs::Inline => {
                Some(NbtCompoundArgumentType::get(context, "arguments")?.clone())
            }
            FunctionArgs::With { kind, has_path } => {
                let accessor = kind.access(context, "source")?;
                let tag = if has_path {
                    let path = context.get_argument::<NbtPath>("path")?;
                    get_single_tag(path, accessor.as_ref())?
                } else {
                    NbtTag::Compound(accessor.get_data()?)
                };
                let NbtTag::Compound(args) = tag else {
                    return Err(ERROR_ARGUMENT_NOT_COMPOUND
                        .create_without_context(TextComponent::text(nbt_tag_type_name(&tag))));
                };
                Some(args)
            }
        };
        let scheduled = if let [only] = ids.as_slice() {
            TextComponent::translate_cross(
                translation::java::COMMANDS_FUNCTION_SCHEDULED_SINGLE,
                translation::java::COMMANDS_FUNCTION_SCHEDULED_SINGLE,
                [TextComponent::text(only.clone())],
            )
        } else {
            TextComponent::translate_cross(
                translation::java::COMMANDS_FUNCTION_SCHEDULED_MULTIPLE,
                translation::java::COMMANDS_FUNCTION_SCHEDULED_MULTIPLE,
                [TextComponent::text(ids.join(", "))],
            )
        };
        context.source.send_feedback(scheduled, true);

        let result = arguments.as_ref().map_or_else(
            || {
                server.datapack_manager.execute_function_with_outcome(
                    server,
                    &context.source,
                    name_str,
                )
            },
            |args| {
                server
                    .datapack_manager
                    .execute_function_with_arguments_outcome(
                        server,
                        &context.source,
                        name_str,
                        args,
                    )
            },
        );
        let outcome = result.map_err(|error| match error {
            FunctionExecutionError::UnknownFunction(_) => ERROR_UNKNOWN_FUNCTION
                .create_without_context(TextComponent::text(name_str.to_string())),
            error => ERROR_FUNCTION_INSTANTIATION_FAILURE.create_without_context(
                TextComponent::text(error.function_name().to_owned()),
                error.message_component(),
            ),
        })?;
        // A function that never ran `return` leaves the result consumers untouched (nothing is stored);
        // one that did reports its value and, like vanilla, `Function <id> returned <value>`.
        for (id, returned) in &outcome.functions {
            if let Some(value) = returned {
                context.source.send_feedback(
                    TextComponent::translate_cross(
                        translation::java::COMMANDS_FUNCTION_RESULT,
                        translation::java::COMMANDS_FUNCTION_RESULT,
                        [
                            TextComponent::text(id.clone()),
                            TextComponent::text(value.result_value().to_string()),
                        ],
                    ),
                    true,
                );
            }
        }
        outcome.return_value.map_or_else(
            || {
                context.source.suppress_command_result();
                Ok(0)
            },
            |value| {
                context.source.set_command_result_override(value);
                Ok(value.result_value())
            },
        )
    }
}

pub fn register(dispatcher: &mut CommandDispatcher, registry: &PermissionRegistry) {
    registry.register_permission_or_panic(Permission::new(
        PERMISSION,
        DESCRIPTION,
        PermissionDefault::Op(PermissionLvl::Two),
    ));

    let with_node = literal("with")
        .then(
            literal("block").then(
                argument("source", BlockPosArgumentType)
                    .executes(FunctionExecutor(FunctionArgs::With {
                        kind: TargetKind::Block,
                        has_path: false,
                    }))
                    .then(
                        argument("path", NbtPathArgumentType).executes(FunctionExecutor(
                            FunctionArgs::With {
                                kind: TargetKind::Block,
                                has_path: true,
                            },
                        )),
                    ),
            ),
        )
        .then(
            literal("entity").then(
                argument("source", EntityArgumentType::Entity)
                    .executes(FunctionExecutor(FunctionArgs::With {
                        kind: TargetKind::Entity,
                        has_path: false,
                    }))
                    .then(
                        argument("path", NbtPathArgumentType).executes(FunctionExecutor(
                            FunctionArgs::With {
                                kind: TargetKind::Entity,
                                has_path: true,
                            },
                        )),
                    ),
            ),
        )
        .then(
            literal("storage").then(
                argument("source", IdentifierArgumentType)
                    .executes(FunctionExecutor(FunctionArgs::With {
                        kind: TargetKind::Storage,
                        has_path: false,
                    }))
                    .then(
                        argument("path", NbtPathArgumentType).executes(FunctionExecutor(
                            FunctionArgs::With {
                                kind: TargetKind::Storage,
                                has_path: true,
                            },
                        )),
                    ),
            ),
        );
    dispatcher.register(
        command("function", DESCRIPTION).requires(PERMISSION).then(
            argument("name", FunctionArgumentType)
                .suggests(FunctionSuggestionProvider)
                .executes(FunctionExecutor(FunctionArgs::None))
                .then(
                    argument("arguments", NbtCompoundArgumentType)
                        .executes(FunctionExecutor(FunctionArgs::Inline)),
                )
                .then(with_node),
        ),
    );
}
