use std::io::Write as _;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use pepo_data::translation;
use pepo_util::PermissionLvl;
use pepo_util::permission::{Permission, PermissionDefault, PermissionRegistry};
use pepo_util::text::TextComponent;

use crate::command::CommandSource;
use crate::command::argument_builder::{ArgumentBuilder, command, literal};
use crate::command::context::command_context::CommandContext;
use crate::command::errors::error_types::CommandErrorType;
use crate::command::node::dispatcher::CommandDispatcher;
use crate::command::node::{CommandExecutor, CommandExecutorResult};
use crate::server::Server;

const JFR_DESCRIPTION: &str = "Starts or stops a JFR profiling session.";
const JFR_PERMISSION: &str = "minecraft:command.jfr";
const PERF_DESCRIPTION: &str = "Starts or stops a performance profiling run.";
const PERF_PERMISSION: &str = "minecraft:command.perf";

/// Vanilla `JfrCommand` / `PerfCommand` state. Pepo has no JFR: the sessions only track state and messages.
static JFR_RUNNING: AtomicBool = AtomicBool::new(false);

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

/// Vanilla `ActiveMetricsRecorder.PROFILING_MAX_DURATION_SECONDS`: a `/perf` run ends by itself.
const PROFILING_MAX_DURATION: Duration = Duration::from_secs(10);

struct PerfSession {
    source: CommandSource,
    started_at: Instant,
    tick_times_nanos: Vec<i64>,
}

static PERF_SESSION: Mutex<Option<PerfSession>> = Mutex::new(None);

fn perf_session() -> std::sync::MutexGuard<'static, Option<PerfSession>> {
    PERF_SESSION
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Records one server tick of a running `/perf` session and ends the session after ten seconds.
pub fn perf_tick(server: &Server, tick_duration_nanos: i64) {
    let finished = {
        let mut session = perf_session();
        let Some(running) = session.as_mut() else {
            return;
        };
        running.tick_times_nanos.push(tick_duration_nanos);
        (running.started_at.elapsed() >= PROFILING_MAX_DURATION)
            .then(|| session.take())
            .flatten()
    };
    if let Some(finished) = finished {
        finish_perf(server, &finished);
    }
}

/// Vanilla `PerfCommand.whenStopped` and `saveResults`.
fn finish_perf(server: &Server, session: &PerfSession) {
    let seconds = session.started_at.elapsed().as_secs_f64();
    let ticks = session.tick_times_nanos.len();
    let tps = if seconds > 0.0 {
        ticks as f64 / seconds
    } else {
        0.0
    };
    session.source.send_feedback(
        TextComponent::translate_cross(
            translation::java::COMMANDS_PERF_STOPPED,
            translation::java::COMMANDS_PERF_STOPPED,
            [
                TextComponent::text(format!("{seconds:.2}")),
                TextComponent::text(ticks.to_string()),
                TextComponent::text(format!("{tps:.2}")),
            ],
        ),
        false,
    );

    let (key, argument) = match write_report(server, &session.tick_times_nanos) {
        Ok(path) => (translation::java::COMMANDS_PERF_REPORTSAVED, path),
        Err(error) => {
            tracing::warn!("Failed to save the profiling report: {error}");
            (translation::java::COMMANDS_PERF_REPORTFAILED, String::new())
        }
    };
    session.source.send_feedback(
        TextComponent::translate_cross(key, key, [TextComponent::text(argument)]),
        false,
    );
}

/// `debug/profiling/<time>-<level>-<version>.zip` with `system.txt` and the duration of every tick of the run.
fn write_report(server: &Server, tick_times_nanos: &[i64]) -> std::io::Result<String> {
    let format = time::macros::format_description!("[year]-[month]-[day]_[hour].[minute].[second]");
    let now = time::OffsetDateTime::now_local().unwrap_or_else(|_| time::OffsetDateTime::now_utc());
    let stamp = now.format(&format).map_err(std::io::Error::other)?;
    let level = server
        .basic_config
        .get_world_path()
        .file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
    let version = pepo_data::packet::CURRENT_MC_VERSION;
    let directory = std::path::Path::new("debug").join("profiling");
    std::fs::create_dir_all(&directory)?;
    let path = directory.join(format!("{stamp}-{level}-{version}.zip"));

    let mut zip = zip::ZipWriter::new(std::fs::File::create(&path)?);
    let options = zip::write::SimpleFileOptions::default();
    zip.start_file("system.txt", options)
        .map_err(std::io::Error::other)?;
    writeln!(zip, "Minecraft Version: {version}")?;
    writeln!(zip, "Pepo Version: {}", env!("CARGO_PKG_VERSION"))?;
    writeln!(
        zip,
        "Operating System: {} ({})",
        std::env::consts::OS,
        std::env::consts::ARCH
    )?;
    writeln!(
        zip,
        "CPUs: {}",
        std::thread::available_parallelism().map_or(1, std::num::NonZero::get)
    )?;
    zip.start_file("server/metrics/ticking.csv", options)
        .map_err(std::io::Error::other)?;
    writeln!(zip, "@tick,ticktime")?;
    for (tick, nanos) in tick_times_nanos.iter().enumerate() {
        writeln!(zip, "{tick},{:.3}", *nanos as f64 / 1_000_000.0)?;
    }
    zip.finish().map_err(std::io::Error::other)?;
    Ok(path.display().to_string())
}

struct PerfStart;
impl CommandExecutor for PerfStart {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let mut session = perf_session();
        if session.is_some() {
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
        *session = Some(PerfSession {
            source: context.source.as_ref().clone(),
            started_at: Instant::now(),
            tick_times_nanos: Vec::new(),
        });
        Ok(0)
    }
}

struct PerfStop;
impl CommandExecutor for PerfStop {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let Some(session) = perf_session().take() else {
            return Err(PERF_NOT_RUNNING.create_without_context());
        };
        finish_perf(context.server(), &session);
        Ok(0)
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
