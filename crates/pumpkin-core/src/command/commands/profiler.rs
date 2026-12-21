use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};

use pumpkin_data::translation;
use pumpkin_util::PermissionLvl;
use pumpkin_util::permission::{Permission, PermissionDefault, PermissionRegistry};
use pumpkin_util::text::TextComponent;

use crate::command::argument_builder::{ArgumentBuilder, command, literal};
use crate::command::context::command_context::CommandContext;
use crate::command::errors::error_types::CommandErrorType;
use crate::command::node::dispatcher::CommandDispatcher;
use crate::command::node::{CommandExecutor, CommandExecutorResult};

const JFR_DESCRIPTION: &str = "Starts or stops a JFR profiling session.";
const JFR_PERMISSION: &str = "minecraft:command.jfr";
const PERF_DESCRIPTION: &str = "Starts or stops a performance profiling run.";
const PERF_PERMISSION: &str = "minecraft:command.perf";

/// Vanilla `JfrCommand` / `PerfCommand` state. Pumpkin has no JFR: the sessions only track state and messages.
static JFR_RUNNING: AtomicBool = AtomicBool::new(false);
static PERF_START_TICK: AtomicI32 = AtomicI32::new(-1);

const JFR_START_FAILED: CommandErrorType<0> = CommandErrorType::new(
    translation::java::COMMANDS_JFR_START_FAILED,
    translation::java::COMMANDS_JFR_START_FAILED,
);
const JFR_DUMP_FAILED: CommandErrorType<1> = CommandErrorType::new(
    translation::java::COMMANDS_JFR_DUMP_FAILED,
    translation::java::COMMANDS_JFR_DUMP_FAILED,
);
const PERF_ALREADY_RUNNING: CommandErrorType<0> = CommandErrorType::new(
    translation::java::COMMANDS_PERF_ALREADYRUNNING,
    translation::java::COMMANDS_PERF_ALREADYRUNNING,
);
const PERF_NOT_RUNNING: CommandErrorType<0> = CommandErrorType::new(
    translation::java::COMMANDS_PERF_NOTRUNNING,
    translation::java::COMMANDS_PERF_NOTRUNNING,
);

struct JfrStart;
impl CommandExecutor for JfrStart {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        if JFR_RUNNING.swap(true, Ordering::Relaxed) {
            return Err(JFR_START_FAILED.create_without_context());
        }
        context.source.send_feedback(
            TextComponent::translate_cross(
                translation::java::COMMANDS_JFR_STARTED,
                translation::java::COMMANDS_JFR_STARTED,
                [],
            ),
            false,
        );
        Ok(1)
    }
}

struct JfrStop;
impl CommandExecutor for JfrStop {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        if !JFR_RUNNING.swap(false, Ordering::Relaxed) {
            return Err(JFR_DUMP_FAILED
                .create_without_context(TextComponent::text("Not currently profiling")));
        }
        context.source.send_feedback(
            TextComponent::translate_cross(
                translation::java::COMMANDS_JFR_STOPPED,
                translation::java::COMMANDS_JFR_STOPPED,
                [TextComponent::text("jfr-profile.jfr")],
            ),
            false,
        );
        Ok(1)
    }
}

struct PerfStart;
impl CommandExecutor for PerfStart {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let tick = context.server().tick_count.load(Ordering::Relaxed);
        if PERF_START_TICK
            .compare_exchange(-1, tick, Ordering::Relaxed, Ordering::Relaxed)
            .is_err()
        {
            return Err(PERF_ALREADY_RUNNING.create_without_context());
        }
        context.source.send_feedback(
            TextComponent::translate_cross(
                translation::java::COMMANDS_PERF_STARTED,
                translation::java::COMMANDS_PERF_STARTED,
                [],
            ),
            false,
        );
        Ok(1)
    }
}

struct PerfStop;
impl CommandExecutor for PerfStop {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let started = PERF_START_TICK.swap(-1, Ordering::Relaxed);
        if started < 0 {
            return Err(PERF_NOT_RUNNING.create_without_context());
        }
        let ticks = context.server().tick_count.load(Ordering::Relaxed) - started;
        let seconds = f64::from(ticks) / 20.0;
        context.source.send_feedback(
            TextComponent::translate_cross(
                translation::java::COMMANDS_PERF_STOPPED,
                translation::java::COMMANDS_PERF_STOPPED,
                [
                    TextComponent::text(format!("{seconds:.2}")),
                    TextComponent::text(ticks.to_string()),
                    TextComponent::text(format!(
                        "{:.2}",
                        if seconds > 0.0 {
                            f64::from(ticks) / seconds
                        } else {
                            0.0
                        }
                    )),
                ],
            ),
            false,
        );
        Ok(1)
    }
}

pub fn register(dispatcher: &mut CommandDispatcher, registry: &PermissionRegistry) {
    registry.register_permission_or_panic(Permission::new(
        JFR_PERMISSION,
        JFR_DESCRIPTION,
        PermissionDefault::Op(PermissionLvl::Four),
    ));
    registry.register_permission_or_panic(Permission::new(
        PERF_PERMISSION,
        PERF_DESCRIPTION,
        PermissionDefault::Op(PermissionLvl::Four),
    ));
    dispatcher.register(
        command("jfr", JFR_DESCRIPTION)
            .requires(JFR_PERMISSION)
            .then(literal("start").executes(JfrStart))
            .then(literal("stop").executes(JfrStop)),
    );
    dispatcher.register(
        command("perf", PERF_DESCRIPTION)
            .requires(PERF_PERMISSION)
            .then(literal("start").executes(PerfStart))
            .then(literal("stop").executes(PerfStop)),
    );
}
