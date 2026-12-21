use std::sync::Arc;

use pumpkin_data::dimension::Dimension;
use pumpkin_data::translation;
use pumpkin_util::PermissionLvl;
use pumpkin_util::permission::{Permission, PermissionDefault, PermissionRegistry};
use pumpkin_util::text::TextComponent;

use crate::command::argument_builder::{ArgumentBuilder, argument, command, literal};
use crate::command::argument_types::core::float::FloatArgumentType;
use crate::command::argument_types::identifier::IdentifierArgumentType;
use crate::command::argument_types::registry_id::RegistryIdArgumentType;
use crate::command::argument_types::time::TimeArgumentType;
use crate::command::context::command_context::CommandContext;
use crate::command::node::dispatcher::CommandDispatcher;
use crate::command::node::{CommandExecutor, CommandExecutorResult};
use crate::world::World;
use pumpkin_command::argument_types::FromStringReader;
use pumpkin_command::argument_types::argument_type::{ArgumentType, JavaClientArgumentType};
use pumpkin_command::errors::command_syntax_error::CommandSyntaxError;
use pumpkin_command::source::CommandSource;
use pumpkin_command::string_reader::StringReader;
use pumpkin_command::suggestion::suggestions::{Suggestions, SuggestionsBuilder};
use pumpkin_protocol::java::client::play::SuggestionProviders;
use pumpkin_util::identifier::Identifier;

const DESCRIPTION: &str = "Query or modify the world time and clocks.";
const PERMISSION: &str = "minecraft:command.time";

const DEFAULT_CLOCK: &str = "minecraft:overworld";

use crate::command::errors::error_types::CommandErrorType;
use pumpkin_util::math::clock_marker::ClockTimeMarker;

const ERROR_NO_TIME_MARKER: CommandErrorType<2> = CommandErrorType::new(
    translation::java::COMMANDS_TIME_NO_TIME_MARKER_FOUND,
    translation::java::COMMANDS_TIME_NO_TIME_MARKER_FOUND,
);
const ERROR_ALREADY_AT_MARKER: CommandErrorType<2> = CommandErrorType::new(
    translation::java::COMMANDS_TIME_SET_ALREADY_AT_TIME_MARKER,
    translation::java::COMMANDS_TIME_SET_ALREADY_AT_TIME_MARKER,
);
const ERROR_ALREADY_AT_TIME: CommandErrorType<2> = CommandErrorType::new(
    translation::java::COMMANDS_TIME_SET_ALREADY_AT_TIME,
    translation::java::COMMANDS_TIME_SET_ALREADY_AT_TIME,
);
const ERROR_ALREADY_PAUSED: CommandErrorType<1> = CommandErrorType::new(
    translation::java::COMMANDS_TIME_PAUSE_ALREADY_PAUSED,
    translation::java::COMMANDS_TIME_PAUSE_ALREADY_PAUSED,
);
const ERROR_ALREADY_RUNNING: CommandErrorType<1> = CommandErrorType::new(
    translation::java::COMMANDS_TIME_PAUSE_ALREADY_RUNNING,
    translation::java::COMMANDS_TIME_PAUSE_ALREADY_RUNNING,
);
const ERROR_SAME_RATE: CommandErrorType<2> = CommandErrorType::new(
    translation::java::COMMANDS_TIME_RATE_ALREADY_SAME,
    translation::java::COMMANDS_TIME_RATE_ALREADY_SAME,
);
const ERROR_WRONG_TIMELINE: CommandErrorType<2> = CommandErrorType::new(
    translation::java::COMMANDS_TIME_WRONG_TIMELINE_FOR_CLOCK,
    translation::java::COMMANDS_TIME_WRONG_TIMELINE_FOR_CLOCK,
);

const ERROR_NO_DEFAULT_CLOCK: CommandErrorType<1> = CommandErrorType::new(
    translation::java::COMMANDS_TIME_NO_DEFAULT_CLOCK,
    translation::java::COMMANDS_TIME_NO_DEFAULT_CLOCK,
);

const END_CLOCK: &str = "minecraft:the_end";

/// The clock a command works on (the `of <clock>` argument, else the default clock of the source's
/// dimension type; the nether has none) and the world that keeps that clock.
fn selected_clock(
    context: &CommandContext,
    has_clock: bool,
) -> Result<(String, Arc<World>), CommandSyntaxError> {
    let source_world = context.source.world();
    let source_dimension = source_world.dimension.minecraft_name;
    let clock_name = if has_clock {
        IdentifierArgumentType::get(context, "clock")
            .map_or_else(|_| DEFAULT_CLOCK.to_string(), |id| id.to_string())
    } else if source_world.dimension.same_type_as(&Dimension::THE_NETHER) {
        return Err(
            ERROR_NO_DEFAULT_CLOCK.create_without_context(TextComponent::text(source_dimension))
        );
    } else if source_world.dimension.same_type_as(&Dimension::THE_END) {
        END_CLOCK.to_string()
    } else {
        DEFAULT_CLOCK.to_string()
    };

    let dimension = if clock_name == END_CLOCK {
        &Dimension::THE_END
    } else {
        &Dimension::OVERWORLD
    };
    let world = if source_dimension == dimension.minecraft_name {
        source_world.clone()
    } else {
        context.server().get_world_from_dimension(dimension)
    };
    Ok((clock_name, world))
}

/// Time markers of the `minecraft:day` timeline (repeating every 24000 ticks) of the overworld clock.
const TIME_MARKERS: [(&str, i32); 6] = [
    ("minecraft:day", 1000),
    ("minecraft:midnight", 18000),
    ("minecraft:night", 13000),
    ("minecraft:noon", 6000),
    ("minecraft:roll_village_siege", 18000),
    ("minecraft:wake_up_from_sleep", 0),
];

/// Markers with `show_in_commands` (`ClockTimeMarker.showInCommands`) of the overworld clock.
const SHOWN_TIME_MARKERS: [&str; 4] = [
    "minecraft:day",
    "minecraft:midnight",
    "minecraft:night",
    "minecraft:noon",
];

/// Timelines driven by the overworld clock: name and period (None = does not repeat).
const TIMELINES: [(&str, Option<i32>); 4] = [
    ("minecraft:day", Some(24000)),
    ("minecraft:early_game", None),
    ("minecraft:moon", Some(192_000)),
    ("minecraft:villager_schedule", Some(24000)),
];

/// Whether `clock` is the clock the built-in timelines and their markers belong to (the vanilla `overworld`
/// world clock); the `the_end` clock has no timelines and no markers.
fn is_overworld_clock(clock: &Identifier) -> bool {
    clock.to_string() == DEFAULT_CLOCK
}

/// Which clock-scoped resource an [`ClockScopedArgumentType`] offers.
#[derive(Clone, Copy)]
enum ClockScoped {
    /// `TimeCommand.suggestTimeMarkers`: `ServerClockManager.commandTimeMarkersForClock` (markers with
    /// `show_in_commands`, so not `roll_village_siege` / `wake_up_from_sleep`).
    Marker,
    /// `TimeCommand.suggestTimelines`: timelines whose clock is the selected one.
    Timeline,
}

/// `argument("timemarker", IdentifierArgument.id())` / the `timeline` `ResourceArgument` of vanilla's
/// `TimeCommand`, whose `suggests(...)` provider reads the clock of the command so far (the `of <clock>`
/// argument, else the default clock) and the client asks the server for the suggestions.
struct ClockScopedArgumentType {
    kind: ClockScoped,
}

impl ClockScopedArgumentType {
    fn selected_clock<S: CommandSource>(
        context: &pumpkin_command::context::command_context::CommandContext<S>,
    ) -> Identifier {
        context
            .get_argument::<Identifier>("clock")
            .cloned()
            .unwrap_or_else(|_| Identifier::vanilla_static("overworld"))
    }
}

impl<S: CommandSource> ArgumentType<S> for ClockScopedArgumentType {
    type Item = Identifier;

    fn parse(&self, reader: &mut StringReader) -> Result<Self::Item, CommandSyntaxError> {
        match self.kind {
            ClockScoped::Marker => Identifier::from_reader(reader),
            ClockScoped::Timeline => {
                // `ResourceArgument` over the timeline registry: unknown ids fail while parsing.
                <RegistryIdArgumentType as ArgumentType<S>>::parse(&timeline_argument(), reader)
            }
        }
    }

    fn list_suggestions(
        &self,
        context: &pumpkin_command::context::command_context::CommandContext<S>,
        builder: SuggestionsBuilder,
    ) -> Suggestions {
        if !is_overworld_clock(&Self::selected_clock(context)) {
            return Suggestions::empty();
        }
        match self.kind {
            ClockScoped::Marker => builder
                .filter_and_suggest_iter(SHOWN_TIME_MARKERS.iter().map(|m| (*m).to_owned()))
                .build(),
            ClockScoped::Timeline => builder
                .filter_and_suggest_iter(TIMELINES.iter().map(|(n, _)| (*n).to_owned()))
                .build(),
        }
    }

    fn client_side_parser(&'_ self) -> JavaClientArgumentType {
        match self.kind {
            ClockScoped::Marker => JavaClientArgumentType::ResourceLocation,
            ClockScoped::Timeline => JavaClientArgumentType::Resource {
                identifier: Identifier::vanilla_static("timeline"),
            },
        }
    }

    fn override_suggestion_providers(&self) -> Option<SuggestionProviders> {
        Some(SuggestionProviders::AskServer)
    }

    fn examples(&self) -> Vec<String> {
        vec!["foo".to_string(), "foo:bar".to_string()]
    }
}

const fn timeline_argument() -> RegistryIdArgumentType {
    RegistryIdArgumentType::resource(Identifier::vanilla_static("timeline")).known_ids(
        "minecraft:timeline",
        &[
            "minecraft:day",
            "minecraft:early_game",
            "minecraft:moon",
            "minecraft:villager_schedule",
        ],
    )
}

fn normalize(name: &str) -> String {
    if name.contains(':') {
        name.to_string()
    } else {
        format!("minecraft:{name}")
    }
}

#[derive(Clone, Copy)]
enum Action {
    Set,
    SetMarker,
    Add,
    Pause,
    Resume,
    Rate,
}

#[derive(Clone, Copy)]
enum QueryMode {
    Time,
    GameTime,
    Timeline,
    TimelineRepetition,
}

const fn wrap_time(ticks: i64) -> i32 {
    (ticks % 2_147_483_647) as i32
}

struct QueryExecutor {
    mode: QueryMode,
    has_clock: bool,
}

impl CommandExecutor for QueryExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        // `query gametime` does not involve a clock
        let (clock_name, world) = if matches!(self.mode, QueryMode::GameTime) {
            (String::new(), context.source.world().clone())
        } else {
            selected_clock(context, self.has_clock)?
        };
        let level_time = world
            .level_time
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();

        match self.mode {
            QueryMode::GameTime => {
                let game_time = level_time.query_gametime();
                context.source.send_feedback(
                    pumpkin_macros::translate_cross!(
                        translation::java::COMMANDS_TIME_QUERY_GAMETIME,
                        translation::bedrock::COMMANDS_TIME_QUERY_GAMETIME,
                        TextComponent::text(game_time.to_string())
                    ),
                    false,
                );
                Ok(wrap_time(game_time))
            }
            QueryMode::Time => {
                let total_ticks = level_time.time_of_day;
                context.source.send_feedback(
                    pumpkin_macros::translate_cross!(
                        translation::java::COMMANDS_TIME_QUERY_ABSOLUTE,
                        translation::bedrock::COMMANDS_TIME_QUERY_DAYTIME,
                        TextComponent::text(clock_name),
                        TextComponent::text(total_ticks.to_string())
                    ),
                    false,
                );
                Ok(wrap_time(total_ticks))
            }
            QueryMode::Timeline | QueryMode::TimelineRepetition => {
                let timeline = normalize(
                    context
                        .get_argument::<pumpkin_util::identifier::Identifier>("timeline")?
                        .to_string()
                        .as_str(),
                );
                let Some((_, period)) = TIMELINES.iter().find(|(n, _)| *n == timeline) else {
                    return Err(ERROR_WRONG_TIMELINE.create_without_context(
                        TextComponent::text(timeline),
                        TextComponent::text(clock_name),
                    ));
                };
                if clock_name != DEFAULT_CLOCK {
                    return Err(ERROR_WRONG_TIMELINE.create_without_context(
                        TextComponent::text(timeline),
                        TextComponent::text(clock_name),
                    ));
                }
                let total = level_time.time_of_day;
                if matches!(self.mode, QueryMode::Timeline) {
                    let ticks = period.map_or(total, |p| total.wrapping_rem(i64::from(p)));
                    context.source.send_feedback(
                        TextComponent::translate_cross(
                            translation::java::COMMANDS_TIME_QUERY_TIMELINE,
                            translation::java::COMMANDS_TIME_QUERY_TIMELINE,
                            [
                                TextComponent::text(timeline),
                                TextComponent::text(ticks.to_string()),
                            ],
                        ),
                        false,
                    );
                    Ok(wrap_time(ticks))
                } else {
                    let count = period.map_or(0, |p| total.wrapping_div(i64::from(p)) as i32);
                    context.source.send_feedback(
                        TextComponent::translate_cross(
                            translation::java::COMMANDS_TIME_QUERY_TIMELINE_REPETITIONS,
                            translation::java::COMMANDS_TIME_QUERY_TIMELINE_REPETITIONS,
                            [
                                TextComponent::text(timeline),
                                TextComponent::text(count.to_string()),
                            ],
                        ),
                        false,
                    );
                    Ok(count)
                }
            }
        }
    }
}

struct ActionExecutor {
    action: Action,
    has_clock: bool,
}

impl CommandExecutor for ActionExecutor {
    #[allow(clippy::too_many_lines)]
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let (clock_name, world) = selected_clock(context, self.has_clock)?;
        let world = &world;

        match self.action {
            Action::Set => {
                let time_count = TimeArgumentType::get(context, "time")?;
                let level_time = {
                    let mut guard = world
                        .level_time
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    if guard.time_of_day == i64::from(time_count) {
                        return Err(ERROR_ALREADY_AT_TIME.create_without_context(
                            TextComponent::text(clock_name),
                            TextComponent::text(time_count.to_string()),
                        ));
                    }
                    guard.set_time(time_count.into());
                    guard.clone()
                };
                level_time.send_time(world);
                context.source.send_feedback(
                    pumpkin_macros::translate_cross!(
                        translation::java::COMMANDS_TIME_SET_ABSOLUTE,
                        translation::bedrock::COMMANDS_TIME_SET,
                        TextComponent::text(clock_name),
                        TextComponent::text(time_count.to_string())
                    ),
                    true,
                );
                Ok(time_count)
            }
            Action::SetMarker => {
                let marker = normalize(
                    context
                        .get_argument::<pumpkin_util::identifier::Identifier>("timemarker")?
                        .to_string()
                        .as_str(),
                );
                let Some((_, ticks)) = TIME_MARKERS
                    .iter()
                    .find(|(n, _)| *n == marker && clock_name == DEFAULT_CLOCK)
                else {
                    return Err(ERROR_NO_TIME_MARKER.create_without_context(
                        TextComponent::text(marker),
                        TextComponent::text(clock_name),
                    ));
                };
                let m = ClockTimeMarker {
                    ticks: *ticks,
                    period: Some(24000),
                };
                let (level_time, target) = {
                    let mut guard = world
                        .level_time
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    if m.occurs_at(guard.time_of_day) {
                        return Err(ERROR_ALREADY_AT_MARKER.create_without_context(
                            TextComponent::text(clock_name),
                            TextComponent::text(marker),
                        ));
                    }
                    let target = m.resolve_time_to_move_to(guard.time_of_day);
                    guard.set_time(target);
                    (guard.clone(), target)
                };
                level_time.send_time(world);
                context.source.send_feedback(
                    pumpkin_macros::translate_cross!(
                        translation::java::COMMANDS_TIME_SET_TIME_MARKER,
                        translation::bedrock::COMMANDS_TIME_SET,
                        TextComponent::text(clock_name),
                        TextComponent::text(marker)
                    ),
                    true,
                );
                Ok(wrap_time(target))
            }
            Action::Add => {
                let time_count = TimeArgumentType::get(context, "time")?;
                let (level_time, total_ticks) = {
                    let mut guard = world
                        .level_time
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    guard.add_time(time_count.into());
                    let total_ticks = guard.time_of_day;
                    (guard.clone(), total_ticks)
                };
                level_time.send_time(world);
                context.source.send_feedback(
                    pumpkin_macros::translate_cross!(
                        translation::java::COMMANDS_TIME_SET_ABSOLUTE,
                        translation::bedrock::COMMANDS_TIME_ADDED,
                        TextComponent::text(clock_name),
                        TextComponent::text(total_ticks.to_string())
                    ),
                    true,
                );
                Ok(wrap_time(total_ticks))
            }
            Action::Pause => {
                let level_time = {
                    let mut guard = world
                        .level_time
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    if guard.paused {
                        return Err(ERROR_ALREADY_PAUSED
                            .create_without_context(TextComponent::text(clock_name)));
                    }
                    guard.set_paused(true);
                    guard.clone()
                };
                level_time.send_time(world);
                context.source.send_feedback(
                    pumpkin_macros::translate_cross!(
                        translation::java::COMMANDS_TIME_PAUSE,
                        translation::bedrock::COMMANDS_TIME_STOP,
                        TextComponent::text(clock_name)
                    ),
                    true,
                );
                Ok(1)
            }
            Action::Resume => {
                let level_time = {
                    let mut guard = world
                        .level_time
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    if !guard.paused {
                        return Err(ERROR_ALREADY_RUNNING
                            .create_without_context(TextComponent::text(clock_name)));
                    }
                    guard.set_paused(false);
                    guard.clone()
                };
                level_time.send_time(world);
                context.source.send_feedback(
                    pumpkin_macros::translate_cross!(
                        translation::java::COMMANDS_TIME_RESUME,
                        translation::bedrock::COMMANDS_TIME_SET,
                        TextComponent::text(clock_name)
                    ),
                    true,
                );
                Ok(1)
            }
            Action::Rate => {
                let rate = FloatArgumentType::get(context, "rate")?;
                let level_time = {
                    let mut guard = world
                        .level_time
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    if (guard.rate - rate).abs() == 0.0 {
                        return Err(ERROR_SAME_RATE.create_without_context(
                            TextComponent::text(clock_name),
                            TextComponent::text(rate.to_string()),
                        ));
                    }
                    guard.set_rate(rate);
                    guard.clone()
                };
                level_time.send_time(world);
                context.source.send_feedback(
                    pumpkin_macros::translate_cross!(
                        translation::java::COMMANDS_TIME_RATE,
                        translation::bedrock::COMMANDS_TIME_SET,
                        TextComponent::text(clock_name),
                        TextComponent::text(rate.to_string())
                    ),
                    true,
                );
                Ok(1)
            }
        }
    }
}

macro_rules! build_branches {
    ($builder:expr, $has_clock:expr) => {{
        // The time argument must come first: a bare number such as `6000` is also a valid identifier, and
        // the dispatcher takes the first child that parses, so the marker branch would swallow `time set 6000`.
        let set_node = literal("set")
            .then(
                argument("time", TimeArgumentType::new(0)).executes(ActionExecutor {
                    action: Action::Set,
                    has_clock: $has_clock,
                }),
            )
            .then(
                argument(
                    "timemarker",
                    ClockScopedArgumentType {
                        kind: ClockScoped::Marker,
                    },
                )
                .executes(ActionExecutor {
                    action: Action::SetMarker,
                    has_clock: $has_clock,
                }),
            );

        let add_node = literal("add").then(
            argument("time", TimeArgumentType::new(i32::MIN)).executes(ActionExecutor {
                action: Action::Add,
                has_clock: $has_clock,
            }),
        );

        let pause_node = literal("pause").executes(ActionExecutor {
            action: Action::Pause,
            has_clock: $has_clock,
        });
        let resume_node = literal("resume").executes(ActionExecutor {
            action: Action::Resume,
            has_clock: $has_clock,
        });

        let rate_node = literal("rate").then(
            argument("rate", FloatArgumentType::new(1.0e-5, 1000.0)).executes(ActionExecutor {
                action: Action::Rate,
                has_clock: $has_clock,
            }),
        );

        let query_node = literal("query")
            .then(literal("time").executes(QueryExecutor {
                mode: QueryMode::Time,
                has_clock: $has_clock,
            }))
            .then(
                argument(
                    "timeline",
                    ClockScopedArgumentType {
                        kind: ClockScoped::Timeline,
                    },
                )
                    .executes(QueryExecutor {
                        mode: QueryMode::Timeline,
                        has_clock: $has_clock,
                    })
                    .then(literal("repetition").executes(QueryExecutor {
                        mode: QueryMode::TimelineRepetition,
                        has_clock: $has_clock,
                    })),
            );

        let query_node = if $has_clock {
            query_node
        } else {
            query_node.then(literal("gametime").executes(QueryExecutor {
                mode: QueryMode::GameTime,
                has_clock: $has_clock,
            }))
        };

        $builder
            .then(set_node)
            .then(add_node)
            .then(pause_node)
            .then(resume_node)
            .then(rate_node)
            .then(query_node)
    }};
}

pub fn register(dispatcher: &mut CommandDispatcher, registry: &PermissionRegistry) {
    registry.register_permission_or_panic(Permission::new(
        PERMISSION,
        DESCRIPTION,
        PermissionDefault::Op(PermissionLvl::Two),
    ));

    let of_clock_node = literal("of").then(build_branches!(
        argument(
            "clock",
            RegistryIdArgumentType::resource(Identifier::vanilla_static("world_clock")).known_ids(
                "minecraft:world_clock",
                &["minecraft:overworld", "minecraft:the_end"]
            )
        ),
        true
    ));

    let time_cmd = build_branches!(command("time", DESCRIPTION).requires(PERMISSION), false)
        .then(of_clock_node);

    dispatcher.register(time_cmd);
}
