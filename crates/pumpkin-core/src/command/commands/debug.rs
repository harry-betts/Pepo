use std::sync::atomic::Ordering;

use pumpkin_data::translation;
use pumpkin_util::PermissionLvl;
use pumpkin_util::permission::{Permission, PermissionDefault, PermissionRegistry};
use pumpkin_util::text::TextComponent;

use crate::command::CommandSender;
use crate::command::argument_builder::{ArgumentBuilder, argument, command, literal};
use crate::command::argument_types::function::FunctionArgumentType;
use crate::data::datapack::FunctionExecutionError;
use crate::command::context::command_context::CommandContext;
use crate::command::errors::error_types::CommandErrorType;
use crate::command::node::dispatcher::CommandDispatcher;
use crate::command::node::{CommandExecutor, CommandExecutorResult};
use crate::server::debug_profiler::{StartDebugProfileError, StopDebugProfileError};

const DESCRIPTION: &str = "Starts or stops a tick profiling session.";
const PERMISSION: &str = "minecraft:command.debug";

const ALREADY_RUNNING_ERROR_TYPE: CommandErrorType<0> = CommandErrorType::new(
    translation::java::COMMANDS_DEBUG_ALREADYRUNNING,
    translation::java::COMMANDS_DEBUG_ALREADYRUNNING,
);

const NOT_RUNNING_ERROR_TYPE: CommandErrorType<0> = CommandErrorType::new(
    translation::java::COMMANDS_DEBUG_NOTRUNNING,
    translation::bedrock::COMMANDS_DEBUG_NOTSTARTED,
);

struct DebugStartExecutor;

impl CommandExecutor for DebugStartExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let server = context.server();
        let current_tick = server.tick_count.load(Ordering::Relaxed);
        server.debug_profiler.start(current_tick).map_err(
            |StartDebugProfileError::AlreadyRunning| {
                ALREADY_RUNNING_ERROR_TYPE.create_without_context()
            },
        )?;

        context.source.send_feedback(
            TextComponent::translate_cross(
                translation::java::COMMANDS_DEBUG_STARTED,
                translation::bedrock::COMMANDS_DEBUG_START,
                [],
            ),
            true,
        );

        Ok(1)
    }
}

const ERROR_FUNCTION_UNKNOWN: CommandErrorType<1> = CommandErrorType::new(
    translation::java::ARGUMENTS_FUNCTION_UNKNOWN,
    translation::java::ARGUMENTS_FUNCTION_UNKNOWN,
);

const ERROR_FUNCTION_TRACE_FAILED: CommandErrorType<0> = CommandErrorType::new(
    translation::java::COMMANDS_DEBUG_FUNCTION_TRACEFAILED,
    translation::java::COMMANDS_DEBUG_FUNCTION_TRACEFAILED,
);

/// `debug function <name>`: runs the function(s) and reports the count.
/// KNOWN GAP: vanilla also writes a per-command trace file; only a header file is written here.
struct DebugFunctionExecutor;

impl CommandExecutor for DebugFunctionExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let name = FunctionArgumentType::get(context, "name")?;
        let server = context.server();
        let outcome = server
            .datapack_manager
            .execute_function_with_outcome(server, &context.source, name)
            .map_err(|error| match error {
                FunctionExecutionError::UnknownFunction(_) => {
                    ERROR_FUNCTION_UNKNOWN.create_without_context(TextComponent::text(name.to_string()))
                }
                _ => ERROR_FUNCTION_TRACE_FAILED.create_without_context(),
            })?;
        let count = outcome.executed_count;
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let file = format!("debug/functions/debug-trace-{stamp}.txt");
        if std::fs::create_dir_all("debug/functions").is_err()
            || std::fs::write(&file, format!("# trace of {name}: {count} command(s)\n")).is_err()
        {
            return Err(ERROR_FUNCTION_TRACE_FAILED.create_without_context());
        }
        let key = if name.starts_with('#') {
            translation::java::COMMANDS_DEBUG_FUNCTION_SUCCESS_MULTIPLE
        } else {
            translation::java::COMMANDS_DEBUG_FUNCTION_SUCCESS_SINGLE
        };
        let mut args = vec![TextComponent::text(count.to_string())];
        if name.starts_with('#') {
            args.push(TextComponent::text(name.to_string()));
        }
        args.push(TextComponent::text(file));
        context
            .source
            .send_feedback(TextComponent::translate_cross(key, key, args), true);
        Ok(count as i32)
    }
}

struct DebugStopExecutor;

impl CommandExecutor for DebugStopExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let server = context.server();
        let current_tick = server.tick_count.load(Ordering::Relaxed);
        let result = server.debug_profiler.stop(current_tick).map_err(
            |StopDebugProfileError::NotRunning| NOT_RUNNING_ERROR_TYPE.create_without_context(),
        )?;

        let seconds = result.duration.as_secs_f64();
        let tps = result.ticks_per_second();
        let arguments = [
            TextComponent::text(format!("{seconds:.2}")),
            TextComponent::text(result.ticks.to_string()),
            TextComponent::text(format!("{tps:.2}")),
        ];
        let feedback = if matches!(context.source.output, CommandSender::Player(_)) {
            TextComponent::translate_cross(
                translation::java::COMMANDS_DEBUG_STOPPED,
                translation::bedrock::COMMANDS_DEBUG_STOP,
                arguments,
            )
        } else {
            // Bedrock's debug-stop translation uses printf-style placeholders that the
            // server-side console renderer cannot resolve. Non-player command sources need
            // an already-rendered message; players still receive their native translation.
            TextComponent::text(format!(
                "Stopped tick profiling after {seconds:.2} second(s) and {} tick(s) ({tps:.2} tick(s) per second)",
                result.ticks
            ))
        };
        context.source.send_feedback(feedback, true);

        Ok(result.command_result())
    }
}

/// Placeholder execution for the `jfr` / `perf` commands (Java Flight Recorder and the JVM
/// performance profiler have no counterpart here). Parse-only parity; documented stub.
struct ProfilerStubExecutor(&'static str);

impl CommandExecutor for ProfilerStubExecutor {
    fn execute(&self, _context: &CommandContext) -> CommandExecutorResult {
        Err(
            crate::command::errors::error_types::DISPATCHER_PARSE_EXCEPTION.create_without_context(
                TextComponent::text(format!("/{} is not yet implemented", self.0)),
            ),
        )
    }
}

const JFR_PERMISSION: &str = "minecraft:command.jfr";
const PERF_PERMISSION: &str = "minecraft:command.perf";

pub fn register(dispatcher: &mut CommandDispatcher, registry: &PermissionRegistry) {
    for (perm, description) in [
        (JFR_PERMISSION, "Starts or stops a Java Flight Recorder profiling session."),
        (PERF_PERMISSION, "Starts or stops a performance profiling session."),
    ] {
        registry.register_permission_or_panic(Permission::new(
            perm,
            description,
            PermissionDefault::Op(PermissionLvl::Four),
        ));
    }
    dispatcher.register(
        command("jfr", "Starts or stops a Java Flight Recorder profiling session.")
            .requires(JFR_PERMISSION)
            .then(literal("start").executes(ProfilerStubExecutor("jfr start")))
            .then(literal("stop").executes(ProfilerStubExecutor("jfr stop"))),
    );
    dispatcher.register(
        command("perf", "Starts or stops a performance profiling session.")
            .requires(PERF_PERMISSION)
            .then(literal("start").executes(ProfilerStubExecutor("perf start")))
            .then(literal("stop").executes(ProfilerStubExecutor("perf stop"))),
    );

    registry.register_permission_or_panic(Permission::new(
        PERMISSION,
        DESCRIPTION,
        PermissionDefault::Op(PermissionLvl::Three),
    ));

    dispatcher.register(
        command("debug", DESCRIPTION)
            .requires(PERMISSION)
            .then(literal("start").executes(DebugStartExecutor))
            .then(literal("stop").executes(DebugStopExecutor))
            .then(
                literal("function").then(
                    argument("name", FunctionArgumentType)
                        .suggests(super::function::FunctionSuggestionProvider)
                        .executes(DebugFunctionExecutor),
                ),
            ),
    );
}
