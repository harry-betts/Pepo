use std::sync::Arc;

use pumpkin_util::PermissionLvl;
use pumpkin_util::permission::{Permission, PermissionDefault, PermissionRegistry};

use crate::command::argument_builder::{ArgumentBuilder, argument, command, literal};
use crate::command::argument_types::core::integer::IntegerArgumentType;
use crate::command::context::command_context::CommandContext;
use crate::command::context::command_source::{CommandSource, ReturnValue};
use crate::command::node::dispatcher::CommandDispatcher;
use crate::command::node::{
    CommandExecutor, CommandExecutorResult, RedirectModifier, RedirectModifierResult, Redirection,
};
use pumpkin_command::source::{ResultValueTaker, ReturnValueCallable};

const DESCRIPTION: &str = "Controls execution flow in functions and sets return values.";
const PERMISSION: &str = "minecraft:command.return";

struct ReturnValueExecutor;

impl CommandExecutor for ReturnValueExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let value = IntegerArgumentType::get(context, "value")?;
        context
            .source
            .set_function_return(ReturnValue::Success(value));
        Ok(value)
    }
}

struct ReturnFailExecutor;

impl CommandExecutor for ReturnFailExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        context.source.set_function_return(ReturnValue::Failure);
        // Vanilla reports failure to the command result callback as well as failing the
        // enclosing function frame. This matters for `/return run return fail` result capture.
        context
            .source
            .set_command_result_override(ReturnValue::Failure);
        Ok(0)
    }
}

struct FunctionReturnCallback(CommandSource);

impl ReturnValueCallable for FunctionReturnCallback {
    fn call(&self, value: ReturnValue) {
        self.0.set_function_return(value);
    }
}

#[expect(
    clippy::unnecessary_wraps,
    reason = "the signature matches its siblings"
)]
fn capture_nested_result(context: &CommandContext) -> RedirectModifierResult {
    let callback = Arc::new(FunctionReturnCallback(context.source.as_ref().clone()));
    let taker = ResultValueTaker(vec![callback]);
    let source = context
        .source
        .as_ref()
        .clone()
        .merge_command_result_taker(&taker);
    Ok(vec![Arc::new(source)])
}

pub fn register(dispatcher: &mut CommandDispatcher, registry: &PermissionRegistry) {
    registry.register_permission_or_panic(Permission::new(
        PERMISSION,
        DESCRIPTION,
        PermissionDefault::Op(PermissionLvl::Two),
    ));

    dispatcher.register(
        command("return", DESCRIPTION)
            .requires(PERMISSION)
            .then(argument("value", IntegerArgumentType::any()).executes(ReturnValueExecutor))
            .then(literal("fail").executes(ReturnFailExecutor))
            .then(literal("run").redirect_with_modifier(
                Redirection::Root,
                RedirectModifier::Custom(Arc::new(capture_nested_result)),
            )),
    );
}
