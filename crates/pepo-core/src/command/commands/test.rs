use std::sync::Arc;

use pepo_data::poi_type::PoiType;
use pepo_data::translation::java;
use pepo_gametest::{
    GameTestBatchReport, GameTestReporter, GameTestRetryOptions, forget_failed_tests,
    last_failed_tests,
};
use pepo_protocol::java::client::play::SuggestionProviders;
use pepo_util::PermissionLvl;
use pepo_util::identifier::Identifier;
use pepo_util::math::position::BlockPos;
use pepo_util::math::vector3::Vector3;
use pepo_util::permission::{Permission, PermissionDefault, PermissionRegistry};
use pepo_util::text::TextComponent;
use pepo_util::text::click::ClickEvent;
use pepo_util::text::color::NamedColor;
use pepo_util::text::hover::HoverEvent;
use pepo_world::poi::Occupancy;
use tracing::info;

use crate::block::entities::BlockEntity;
use crate::block::entities::test_instance_block::{
    TestInstanceBlockBlockEntity, lookup_test_instance,
};

use crate::command::CommandSender;
use crate::command::CommandSource;
use crate::command::argument_builder::{
    ArgumentBuilder, LiteralArgumentBuilder, RequiredArgumentBuilder, argument, command, literal,
};
use crate::command::argument_types::argument_type::{ArgumentType, JavaClientArgumentType};
use crate::command::argument_types::core::bool::BoolArgumentType;
use crate::command::argument_types::core::integer::IntegerArgumentType;
use crate::command::argument_types::core::string::StringArgumentType;
use crate::command::argument_types::identifier::IdentifierArgumentType;
use crate::command::context::command_context::CommandContext;
use crate::command::errors::command_syntax_error::CommandSyntaxError;
use crate::command::errors::error_types::CommandErrorType;
use crate::command::node::dispatcher::CommandDispatcher;
use crate::command::node::{CommandExecutor, CommandExecutorResult};
use crate::command::string_reader::StringReader;
use crate::command::suggestion::suggestions::{Suggestions, SuggestionsBuilder};
use crate::server::server_test_manager::{GameTestQueueEntry, enqueue_game_test, stop_game_tests};
use crate::world::World;

const DESCRIPTION: &str = "Runs a GameTest test instance.";
const PERMISSION: &str = "minecraft:command.test";

const ARG_TESTS: &str = "tests";
const ARG_NUMBER_OF_TIMES: &str = "numberOfTimes";
const ARG_UNTIL_FAILED: &str = "untilFailed";
const ARG_ROTATION_STEPS: &str = "rotationSteps";
const ARG_TESTS_PER_ROW: &str = "testsPerRow";
const ARG_ID: &str = "id";
const ARG_WIDTH: &str = "width";
const ARG_HEIGHT: &str = "height";
const ARG_DEPTH: &str = "depth";
const ARG_AMOUNT: &str = "amount";
const ARG_ONLY_REQUIRED: &str = "onlyRequiredTests";
const ARG_VAR: &str = "var";
/// Vanilla `TestCommand.DEFAULT_{X,Y,Z}_SIZE` and the `/test create` size cap.
const DEFAULT_TEST_SIZE: i32 = 5;
const MAX_CREATE_SIZE: i32 = 48;

const TEST_POS_Z_OFFSET_FROM_PLAYER: i32 = 3;
const TEST_GRID_SPACING: i32 = 64;
const DEFAULT_TESTS_PER_ROW: i32 = 8;

const TEST_INSTANCE_REGISTRY: Identifier = Identifier::parse_static("minecraft:test_instance");

const ERROR_NO_TESTS_TO_RESET: CommandErrorType<0> = CommandErrorType::new(
    java::COMMANDS_TEST_RESET_ERROR_NO_TESTS,
    java::COMMANDS_TEST_RESET_ERROR_NO_TESTS,
);
const ERROR_TEST_INSTANCE_NOT_FOUND: CommandErrorType<0> = CommandErrorType::new(
    java::COMMANDS_TEST_ERROR_TEST_INSTANCE_NOT_FOUND,
    java::COMMANDS_TEST_ERROR_TEST_INSTANCE_NOT_FOUND,
);
const ERROR_NO_TEST_CONTAINING_POS: CommandErrorType<3> = CommandErrorType::new(
    java::COMMANDS_TEST_ERROR_NO_TEST_CONTAINING_POS,
    java::COMMANDS_TEST_ERROR_NO_TEST_CONTAINING_POS,
);

const TEST_NOT_FOUND_ERROR: CommandErrorType<2> = CommandErrorType::new(
    java::ARGUMENT_RESOURCE_SELECTOR_NOT_FOUND,
    java::ARGUMENT_RESOURCE_SELECTOR_NOT_FOUND,
);

struct CommandTestReporter {
    sender: CommandSender,
}

impl GameTestReporter for CommandTestReporter {
    fn send_message(&self, message: TextComponent) {
        self.sender.send_message(message);
    }
}

/// `GameTest` selectors are resource-location-like, but may also contain `*` and `?`.
/// Keep the Java client parser as `ResourceLocation` and ask the server for completions,
/// matching the behavior of the old command implementation.
struct TestInstanceArgumentType;

impl ArgumentType<CommandSource> for TestInstanceArgumentType {
    type Item = String;

    fn parse(&self, reader: &mut StringReader) -> Result<Self::Item, CommandSyntaxError> {
        let start = reader.cursor();
        while let Some(character) = reader.peek() {
            if is_allowed_in_test_selector(character) {
                reader.skip();
            } else {
                break;
            }
        }

        Ok(reader.string()[start..reader.cursor()].to_string())
    }

    fn list_suggestions(
        &self,
        context: &CommandContext,
        mut builder: SuggestionsBuilder,
    ) -> Suggestions {
        let current = builder.remaining().to_string();

        for name in context.server().datapack_manager.get_test_instance_names() {
            if resource_suggestion_matches(&current, &name) {
                builder = builder.suggest(name);
            }
        }

        builder.build()
    }

    fn client_side_parser(&self) -> JavaClientArgumentType {
        JavaClientArgumentType::ResourceLocation
    }

    fn override_suggestion_providers(&self) -> Option<SuggestionProviders> {
        Some(SuggestionProviders::AskServer)
    }

    fn examples(&self) -> Vec<String> {
        vec![
            "minecraft:test".to_string(),
            "minecraft:*".to_string(),
            "*".to_string(),
        ]
    }
}

impl TestInstanceArgumentType {
    fn get<'a>(context: &'a CommandContext, name: &str) -> Result<&'a str, CommandSyntaxError> {
        Ok(context.get_argument::<String>(name)?.as_str())
    }
}

struct RunExecutor;

impl CommandExecutor for RunExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let selected = selected_tests(context)?;
        start_tests(context, selected)
    }
}

/// Vanilla `RetryOptions` of the command: none is (1, halt), a count without `untilFailed` does not halt.
fn retry_options(context: &CommandContext) -> Result<GameTestRetryOptions, CommandSyntaxError> {
    let number_was_supplied = context.arguments.contains_key(ARG_NUMBER_OF_TIMES);
    let number_of_times = if number_was_supplied {
        IntegerArgumentType::get(context, ARG_NUMBER_OF_TIMES)?
    } else {
        1
    };
    let until_failed = if context.arguments.contains_key(ARG_UNTIL_FAILED) {
        BoolArgumentType::get(context, ARG_UNTIL_FAILED)?
    } else {
        !number_was_supplied
    };
    Ok(GameTestRetryOptions::new(number_of_times, until_failed))
}

fn optional_integer(
    context: &CommandContext,
    name: &str,
    default: i32,
) -> Result<i32, CommandSyntaxError> {
    if context.arguments.contains_key(name) {
        IntegerArgumentType::get(context, name)
    } else {
        Ok(default)
    }
}

/// Places a grid of new test structures in front of the source and runs `selected` in them.
fn start_tests(context: &CommandContext, selected: Vec<String>) -> CommandExecutorResult {
    let rotation_steps = optional_integer(context, ARG_ROTATION_STEPS, 0)?;
    let selected = selected
        .into_iter()
        .map(|test| (test, rotation_steps))
        .collect();
    start_rotated_tests(context, selected, retry_options(context)?)
}

fn start_rotated_tests(
    context: &CommandContext,
    selected: Vec<(String, i32)>,
    retry: GameTestRetryOptions,
) -> CommandExecutorResult {
    // Vanilla TestCommand::run always clears the current GameTestTicker first.
    // Without this, issuing another /test run with a different retry mode lets
    // two runners own the same controller/structure concurrently.
    stop_game_tests();
    forget_failed_tests();

    let tests_per_row = optional_integer(context, ARG_TESTS_PER_ROW, DEFAULT_TESTS_PER_ROW)?.max(1);

    let world = context.world().clone();
    let base_x = context.source.position.x.floor() as i32;
    let base_z = context.source.position.z.floor() as i32 + TEST_POS_Z_OFFSET_FROM_PLAYER;

    context.source.send_message(pepo_macros::translate_cross!(
        java::COMMANDS_TEST_RUN_RUNNING,
        java::COMMANDS_TEST_RUN_RUNNING,
        TextComponent::text(selected.len().to_string()),
    ));

    let report = Arc::new(GameTestBatchReport::new(
        Arc::new(CommandTestReporter {
            sender: context.source.output.clone(),
        }),
        selected.len(),
    ));

    for (index, (test_id, rotation_steps)) in selected.into_iter().enumerate() {
        let index = index as i32;
        let column = index % tests_per_row;
        let row = index / tests_per_row;
        let test_x = base_x + column * TEST_GRID_SPACING;
        let test_z = base_z + row * TEST_GRID_SPACING;

        enqueue_game_test(GameTestQueueEntry::new(
            test_id.clone(),
            world.clone(),
            test_x,
            test_z,
            rotation_steps,
            retry,
            report.clone(),
        ));

        info!(
            target: "pepo::gametest",
            test = %test_id,
            test_x,
            test_z,
            rotation_steps,
            "Queued GameTest request"
        );
    }

    Ok(1)
}

/// The test instances matching the selector argument, or vanilla's "not found" error.
fn selected_tests(context: &CommandContext) -> Result<Vec<String>, CommandSyntaxError> {
    let selector = TestInstanceArgumentType::get(context, ARG_TESTS)?;
    let selected: Vec<_> = context
        .server()
        .datapack_manager
        .get_test_instance_names()
        .into_iter()
        .filter(|name| resource_selector_matches(selector, name))
        .collect();
    if selected.is_empty() {
        return Err(TEST_NOT_FOUND_ERROR.create_without_context(
            TextComponent::text(selector.to_string()),
            TextComponent::text(TEST_INSTANCE_REGISTRY.to_string()),
        ));
    }
    Ok(selected)
}

/// `runmultiple <tests> [amount]`: every selected test `amount` times, each in its own structure.
struct RunMultipleExecutor;

impl CommandExecutor for RunMultipleExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let amount =
            usize::try_from(optional_integer(context, ARG_AMOUNT, 1)?.clamp(0, 1000)).unwrap_or(0);
        let selected: Vec<_> = selected_tests(context)?
            .into_iter()
            .flat_map(|test| std::iter::repeat_n(test, amount))
            .collect();
        start_tests(context, selected)
    }
}

/// Vanilla `TestCommand.verify`: every selected test 100 times in each rotation, stopping at the first failure.
const VERIFY_ATTEMPTS: i32 = 100;

struct VerifyExecutor;

impl CommandExecutor for VerifyExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let selected = selected_tests(context)?
            .into_iter()
            .flat_map(|test| (0..4).map(move |rotation| (test.clone(), rotation)))
            .collect();
        start_rotated_tests(
            context,
            selected,
            GameTestRetryOptions::new(VERIFY_ATTEMPTS, true),
        )
    }
}

/// `runfailed`: the tests that failed in the last run, in new structures.
struct RunFailedExecutor;

impl CommandExecutor for RunFailedExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let only_required = context.arguments.contains_key(ARG_ONLY_REQUIRED)
            && BoolArgumentType::get(context, ARG_ONLY_REQUIRED)?;
        let failed: Vec<_> = last_failed_tests()
            .into_iter()
            .filter(|(_, required)| *required || !only_required)
            .map(|(id, _)| id)
            .collect();
        if failed.is_empty() {
            context.source.send_feedback(
                pepo_macros::translate_cross!(
                    java::COMMANDS_TEST_NO_TESTS,
                    java::COMMANDS_TEST_NO_TESTS,
                ),
                false,
            );
            return Ok(0);
        }
        start_tests(context, failed)
    }
}

/// Which test instance blocks a `...closest`, `...these`, `...that` or selector command works on (vanilla
/// `TestFinder.Builder`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Finder {
    /// `nearest`: the closest one within 15 blocks.
    Closest,
    /// `allNearby`: all within 250 blocks.
    Nearby,
    /// `lookedAt`: the first one the source looks at, within 250 blocks.
    LookedAt,
    /// `byResourceSelection`: those within 250 blocks that hold a selected test.
    Selected,
}

const NEAREST_TEST_RADIUS: i32 = 15;
const NEARBY_TEST_RADIUS: i32 = 250;
const POS_PICK_DISTANCE: f64 = 10.0;

fn source_block(context: &CommandContext) -> BlockPos {
    let p = context.source.position;
    BlockPos::new(p.x.floor() as i32, p.y.floor() as i32, p.z.floor() as i32)
}

/// Vanilla `StructureUtils.findTestBlocks`: the test instance block entities within `radius`, closest first.
fn find_test_blocks(world: &World, center: BlockPos, radius: i32) -> Vec<Arc<dyn BlockEntity>> {
    let records = world
        .portal_poi
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get_records_in_range(
            &|poi_type: PoiType| poi_type == PoiType::TestInstance,
            center,
            radius,
            Occupancy::Any,
        );
    let mut found: Vec<_> = records
        .into_iter()
        .filter_map(|record| world.get_block_entity(&record.pos))
        .filter(|entity| {
            entity
                .as_any()
                .downcast_ref::<TestInstanceBlockBlockEntity>()
                .is_some()
        })
        .collect();
    found.sort_by_key(|entity| {
        let d = entity.get_position().0.sub(&center.0);
        d.x * d.x + d.y * d.y + d.z * d.z
    });
    found
}

fn as_test(entity: &Arc<dyn BlockEntity>) -> Option<&TestInstanceBlockBlockEntity> {
    entity.as_any().downcast_ref()
}

/// The corners of the structure box of a test instance.
fn test_box(test: &TestInstanceBlockBlockEntity) -> (BlockPos, BlockPos) {
    let size = test.read_data().size;
    let start = test.structure_pos(0);
    (
        start,
        BlockPos::new(
            start.0.x + size[0].max(1) - 1,
            start.0.y + size[1].max(1) - 1,
            start.0.z + size[2].max(1) - 1,
        ),
    )
}

/// Distance along the segment `from`..`to` at which it enters the box, in segment lengths.
fn segment_enters_box(
    from: Vector3<f64>,
    to: Vector3<f64>,
    min: Vector3<f64>,
    max: Vector3<f64>,
) -> Option<f64> {
    let (mut near, mut far) = (0.0f64, 1.0f64);
    for (start, end, low, high) in [
        (from.x, to.x, min.x, max.x),
        (from.y, to.y, min.y, max.y),
        (from.z, to.z, min.z, max.z),
    ] {
        let step = end - start;
        if step.abs() < 1.0e-9 {
            if start < low || start > high {
                return None;
            }
            continue;
        }
        let (a, b) = ((low - start) / step, (high - start) / step);
        near = near.max(a.min(b));
        far = far.min(a.max(b));
    }
    (near <= far).then_some(near)
}

fn view_segment(context: &CommandContext, length: f64) -> (Vector3<f64>, Vector3<f64>) {
    let rotation = context.source.rotation;
    let (pitch, yaw) = (
        f64::from(rotation.x).to_radians(),
        f64::from(rotation.y).to_radians(),
    );
    let eye = context
        .source
        .entity
        .as_ref()
        .map_or(context.source.position, |entity| {
            entity.get_entity().get_eye_pos()
        });
    let direction = Vector3::new(
        -yaw.sin() * pitch.cos(),
        -pitch.sin(),
        yaw.cos() * pitch.cos(),
    );
    (
        eye,
        Vector3::new(
            eye.x + direction.x * length,
            eye.y + direction.y * length,
            eye.z + direction.z * length,
        ),
    )
}

fn find_tests(
    context: &CommandContext,
    finder: Finder,
) -> Result<Vec<Arc<dyn BlockEntity>>, CommandSyntaxError> {
    let world = context.world().clone();
    let center = source_block(context);
    let mut found = match finder {
        Finder::Closest => find_test_blocks(&world, center, NEAREST_TEST_RADIUS),
        _ => find_test_blocks(&world, center, NEARBY_TEST_RADIUS),
    };
    match finder {
        Finder::Closest => found.truncate(1),
        Finder::Nearby => {}
        Finder::LookedAt => {
            let (from, to) = view_segment(context, f64::from(NEARBY_TEST_RADIUS));
            found = found
                .into_iter()
                .filter_map(|entity| {
                    let (min, max) = test_box(as_test(&entity)?);
                    let entry = segment_enters_box(
                        from,
                        to,
                        min.0.to_f64(),
                        max.0.add(&Vector3::new(1, 1, 1)).to_f64(),
                    )?;
                    Some((entry, entity))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .map(|(_, entity)| entity)
                .into_iter()
                .collect();
        }
        Finder::Selected => {
            let selected = selected_tests(context)?;
            found.retain(|entity| {
                as_test(entity)
                    .and_then(|test| test.read_data().test)
                    .is_some_and(|test| selected.contains(&test))
            });
        }
    }
    Ok(found)
}

/// Runs tests in the structures that are already there.
struct RunExistingExecutor(Finder);

impl CommandExecutor for RunExistingExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        stop_game_tests();
        forget_failed_tests();
        let server = context.server();
        let tests: Vec<_> = find_tests(context, self.0)?
            .into_iter()
            .filter_map(|entity| {
                let data = as_test(&entity)?.read_data();
                let test = data.test?;
                lookup_test_instance(server, &test)?;
                Some((test, entity.get_position(), data.rotation.rotation_steps()))
            })
            .collect();
        if tests.is_empty() {
            context.source.send_feedback(
                pepo_macros::translate_cross!(
                    java::COMMANDS_TEST_NO_TESTS,
                    java::COMMANDS_TEST_NO_TESTS,
                ),
                false,
            );
            return Ok(0);
        }
        context.source.send_message(pepo_macros::translate_cross!(
            java::COMMANDS_TEST_RUN_RUNNING,
            java::COMMANDS_TEST_RUN_RUNNING,
            TextComponent::text(tests.len().to_string()),
        ));
        let retry = retry_options(context)?;
        let report = Arc::new(GameTestBatchReport::new(
            Arc::new(CommandTestReporter {
                sender: context.source.output.clone(),
            }),
            tests.len(),
        ));
        let count = tests.len() as i32;
        for (test, position, rotation) in tests {
            enqueue_game_test(
                GameTestQueueEntry::new(
                    test,
                    context.world().clone(),
                    position.0.x,
                    position.0.z,
                    rotation,
                    retry,
                    report.clone(),
                )
                .with_y(position.0.y),
            );
        }
        Ok(count)
    }
}

struct ResetExecutor(Finder);

impl CommandExecutor for ResetExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        stop_game_tests();
        let world = context.world().clone();
        // only blocks whose test is registered can be reset (vanilla `createGameTestInfo`)
        let server = context.server();
        let mut found = find_tests(context, self.0)?;
        found.retain(|entity| {
            as_test(entity)
                .and_then(|test| test.read_data().test)
                .is_some_and(|test| lookup_test_instance(server, &test).is_some())
        });
        if found.is_empty() {
            return Err(ERROR_NO_TESTS_TO_RESET.create_without_context());
        }
        for entity in &found {
            if let Some(test) = as_test(entity) {
                test.reset_test(&world);
            }
        }
        context.source.send_feedback(
            pepo_macros::translate_cross!(
                java::COMMANDS_TEST_RESET_SUCCESS,
                java::COMMANDS_TEST_RESET_SUCCESS,
                TextComponent::text(found.len().to_string()),
            ),
            true,
        );
        Ok(found.len() as i32)
    }
}

/// The coordinates component vanilla offers to copy.
fn coordinates(position: BlockPos, copy: String) -> TextComponent {
    pepo_macros::translate_cross!(
        java::COMMANDS_TEST_COORDINATES,
        java::COMMANDS_TEST_COORDINATES,
        TextComponent::text(position.0.x.to_string()),
        TextComponent::text(position.0.y.to_string()),
        TextComponent::text(position.0.z.to_string()),
    )
    .bold()
    .color_named(NamedColor::Green)
    .hover_event(HoverEvent::show_text(pepo_macros::translate_cross!(
        java::COMMANDS_TEST_COORDINATES_COPY,
        java::COMMANDS_TEST_COORDINATES_COPY,
    )))
    .click_event(ClickEvent::CopyToClipboard { value: copy.into() })
}

struct LocateExecutor;

impl CommandExecutor for LocateExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        context.source.send_message(pepo_macros::translate_cross!(
            java::COMMANDS_TEST_LOCATE_STARTED,
            java::COMMANDS_TEST_LOCATE_STARTED,
        ));
        let found = find_tests(context, Finder::Selected)?;
        if found.is_empty() {
            return Err(ERROR_TEST_INSTANCE_NOT_FOUND.create_without_context());
        }
        let origin = source_block(context);
        for entity in &found {
            let position = entity.get_position();
            let d = position.0.sub(&origin.0).to_f64();
            let distance = d.length().floor() as i32;
            context.source.send_message(pepo_macros::translate_cross!(
                java::COMMANDS_TEST_LOCATE_FOUND,
                java::COMMANDS_TEST_LOCATE_FOUND,
                coordinates(
                    position,
                    format!("{} {} {}", position.0.x, position.0.y, position.0.z)
                ),
                TextComponent::text(distance.to_string()),
            ));
        }
        context.source.send_feedback(
            pepo_macros::translate_cross!(
                java::COMMANDS_TEST_LOCATE_DONE,
                java::COMMANDS_TEST_LOCATE_DONE,
                TextComponent::text(found.len().to_string()),
            ),
            false,
        );
        Ok(found.len() as i32)
    }
}

/// `pos [var]`: the looked-at block relative to the test that contains it.
struct PosExecutor;

impl CommandExecutor for PosExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let player = context.source.player_or_err()?;
        let world = context.world().clone();
        let (from, to) = view_segment(context, POS_PICK_DISTANCE);
        let target = world
            .raycast(from, to, |pos, world| !world.get_block_state(pos).is_air())
            .map_or_else(
                || {
                    BlockPos::new(
                        to.x.floor() as i32,
                        to.y.floor() as i32,
                        to.z.floor() as i32,
                    )
                },
                |(pos, _)| pos,
            );
        let contains = |entity: &Arc<dyn BlockEntity>| {
            as_test(entity).is_some_and(|test| {
                let (min, max) = test_box(test);
                (min.0.x..=max.0.x).contains(&target.0.x)
                    && (min.0.y..=max.0.y).contains(&target.0.y)
                    && (min.0.z..=max.0.z).contains(&target.0.z)
            })
        };
        let found = find_test_blocks(&world, target, NEARBY_TEST_RADIUS)
            .into_iter()
            .find(contains);
        let Some(entity) = found else {
            return Err(ERROR_NO_TEST_CONTAINING_POS.create_without_context(
                TextComponent::text(target.0.x.to_string()),
                TextComponent::text(target.0.y.to_string()),
                TextComponent::text(target.0.z.to_string()),
            ));
        };
        let Some(test) = as_test(&entity) else {
            return Err(ERROR_TEST_INSTANCE_NOT_FOUND.create_without_context());
        };
        let relative = BlockPos(target.0.sub(&test.structure_pos(0).0));
        let variable = context
            .get_argument::<String>(ARG_VAR)
            .map_or_else(|_| "pos".to_string(), Clone::clone);
        let copy = format!(
            "final BlockPos {variable} = new BlockPos({}, {}, {});",
            relative.0.x, relative.0.y, relative.0.z
        );
        player.send_system_message(&pepo_macros::translate_cross!(
            java::COMMANDS_TEST_RELATIVE_POSITION,
            java::COMMANDS_TEST_RELATIVE_POSITION,
            test.test_name_component(),
            coordinates(relative, copy),
        ));
        Ok(1)
    }
}

struct StopExecutor;

impl CommandExecutor for StopExecutor {
    fn execute(&self, _context: &CommandContext) -> CommandExecutorResult {
        stop_game_tests();
        Ok(1)
    }
}

const ERROR_NO_TESTS_TO_CLEAR: CommandErrorType<0> = CommandErrorType::new(
    java::COMMANDS_TEST_CLEAR_ERROR_NO_TESTS,
    java::COMMANDS_TEST_CLEAR_ERROR_NO_TESTS,
);

/// `test clearall [radius]` (vanilla `TestCommand.clear` with `TestFinder.allNearby`): every test instance block (point of
/// interest `test_instance`) within the radius (default 250, at most 1024) of the source: its test box is cleared to air,
/// its barriers removed and the block destroyed; fails with `no_tests` when there is none.
struct ClearExecutor(Option<Finder>);

const ARG_RADIUS: &str = "radius";
const DEFAULT_CLEAR_RADIUS: i32 = 250;
const MAX_CLEAR_RADIUS: i32 = 1024;

impl CommandExecutor for ClearExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        use pepo_data::Block;
        use pepo_world::world::BlockFlags;

        let radius = if context.arguments.contains_key(ARG_RADIUS) {
            IntegerArgumentType::get(context, ARG_RADIUS)?.clamp(0, MAX_CLEAR_RADIUS)
        } else {
            DEFAULT_CLEAR_RADIUS
        };
        stop_game_tests();
        let world = context.world().clone();
        let found = match self.0 {
            Some(finder) => find_tests(context, finder)?,
            None => find_test_blocks(&world, source_block(context), radius),
        };
        let mut cleared = 0;
        for entity in found {
            let position = entity.get_position();
            let Some(test) = as_test(&entity) else {
                continue;
            };
            let size = test.read_data().size;
            let start = test.structure_pos(0);
            let (lo, hi) = (
                BlockPos::new(start.0.x, start.0.y, start.0.z),
                BlockPos::new(
                    start.0.x + size[0].max(1) - 1,
                    start.0.y + size[1].max(1) - 1,
                    start.0.z + size[2].max(1) - 1,
                ),
            );
            for x in lo.0.x..=hi.0.x {
                for y in lo.0.y..=hi.0.y {
                    for z in lo.0.z..=hi.0.z {
                        world.set_block_state(
                            &BlockPos::new(x, y, z),
                            Block::AIR.default_state.id,
                            BlockFlags::NOTIFY_ALL,
                        );
                    }
                }
            }
            test.remove_barriers(&world);
            world.remove_block_entity(&position);
            world.set_block_state(
                &position,
                Block::AIR.default_state.id,
                BlockFlags::NOTIFY_ALL,
            );
            cleared += 1;
        }
        if cleared == 0 {
            return Err(ERROR_NO_TESTS_TO_CLEAR.create_without_context());
        }
        context.source.send_feedback(
            pepo_macros::translate_cross!(
                java::COMMANDS_TEST_CLEAR_SUCCESS,
                java::COMMANDS_TEST_CLEAR_SUCCESS,
                TextComponent::text(cleared.to_string()),
            ),
            true,
        );
        Ok(cleared)
    }
}

const ERROR_TOO_LARGE: CommandErrorType<1> = CommandErrorType::new(
    java::COMMANDS_TEST_ERROR_TOO_LARGE,
    java::COMMANDS_TEST_ERROR_TOO_LARGE,
);

/// `test create <id> [width [height depth]]` (vanilla `TestCommand.createNewStructure`): an empty test of the given size at
/// the source (the player when there is one) x, the world-surface height there, z + 3: the structure box is cleared to air
/// (non-player entities removed), a test instance block is placed with the new id, size and status `cleared`, and the
/// bottom layer of the box becomes bedrock.
struct CreateExecutor;

impl CommandExecutor for CreateExecutor {
    #[expect(
        clippy::too_many_lines,
        reason = "one flat sequence that follows vanilla's source"
    )]
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        use crate::block::entities::test_instance_block::{
            TestInstanceBlockBlockEntity, TestInstanceData, TestInstanceRotation,
            TestInstanceStatus, clear_non_player_entities_in_bounds,
        };
        use pepo_data::Block;
        use pepo_util::math::position::BlockPos;
        use pepo_world::world::BlockFlags;

        let id = IdentifierArgumentType::get(context, ARG_ID)?.to_string();
        let (width, height, depth) = if context.arguments.contains_key(ARG_DEPTH) {
            (
                IntegerArgumentType::get(context, ARG_WIDTH)?,
                IntegerArgumentType::get(context, ARG_HEIGHT)?,
                IntegerArgumentType::get(context, ARG_DEPTH)?,
            )
        } else if context.arguments.contains_key(ARG_WIDTH) {
            let w = IntegerArgumentType::get(context, ARG_WIDTH)?;
            (w, w, w)
        } else {
            (DEFAULT_TEST_SIZE, DEFAULT_TEST_SIZE, DEFAULT_TEST_SIZE)
        };
        if width > MAX_CREATE_SIZE || height > MAX_CREATE_SIZE || depth > MAX_CREATE_SIZE {
            return Err(ERROR_TOO_LARGE
                .create_without_context(TextComponent::text(MAX_CREATE_SIZE.to_string())));
        }

        let world = context.world().clone();
        let origin = context
            .source
            .entity
            .as_ref()
            .and_then(|entity| {
                entity
                    .get_player()
                    .map(|p| crate::entity::EntityBase::get_entity(p).pos.load())
            })
            .unwrap_or(context.source.position);
        let x = origin.x.floor() as i32;
        let z = origin.z.floor() as i32;
        // vanilla `Level.getHeightmapPos`: the first free block above the surface
        let surface_y =
            world.get_heightmap_height(pepo_world::chunk::ChunkHeightmapType::WorldSurface, x, z)
                + 1;
        let pos = BlockPos::new(x, surface_y, z + TEST_POS_Z_OFFSET_FROM_PLAYER);
        let entity = TestInstanceBlockBlockEntity::new(pos);
        let start = entity.structure_pos(0);
        let end = BlockPos::new(
            start.0.x + width - 1,
            start.0.y + height - 1,
            start.0.z + depth - 1,
        );

        // `StructureUtils.clearSpaceForStructure`: every cell of the box is above its ground level, so all become air
        for bx in start.0.x.min(end.0.x)..=start.0.x.max(end.0.x) {
            for by in start.0.y.min(end.0.y)..=start.0.y.max(end.0.y) {
                for bz in start.0.z.min(end.0.z)..=start.0.z.max(end.0.z) {
                    world.set_block_state(
                        &BlockPos::new(bx, by, bz),
                        Block::AIR.default_state.id,
                        BlockFlags::NOTIFY_ALL,
                    );
                }
            }
        }
        clear_non_player_entities_in_bounds(
            &world,
            BlockPos::new(
                start.0.x.min(end.0.x),
                start.0.y.min(end.0.y),
                start.0.z.min(end.0.z),
            ),
            BlockPos::new(
                start.0.x.max(end.0.x) + 1,
                start.0.y.max(end.0.y) + 1,
                start.0.z.max(end.0.z) + 1,
            ),
        );

        world.set_block_state(
            &pos,
            Block::TEST_INSTANCE_BLOCK.default_state.id,
            BlockFlags::NOTIFY_ALL,
        );
        let entity = Arc::new(entity);
        entity.set_data(&TestInstanceData {
            test: Some(id),
            size: [width, height, depth],
            rotation: TestInstanceRotation::None,
            ignore_entities: false,
            status: TestInstanceStatus::Cleared,
            error_message: None,
        });
        world.add_block_entity(entity.clone());

        for bx in start.0.x.min(start.0.x + width - 1)..=start.0.x.max(start.0.x + width - 1) {
            for bz in start.0.z.min(start.0.z + depth - 1)..=start.0.z.max(start.0.z + depth - 1) {
                world.set_block_state(
                    &BlockPos::new(bx, start.0.y, bz),
                    Block::BEDROCK.default_state.id,
                    BlockFlags::NOTIFY_ALL,
                );
            }
        }

        context.source.send_feedback(
            pepo_macros::translate_cross!(
                java::COMMANDS_TEST_CREATE_SUCCESS,
                java::COMMANDS_TEST_CREATE_SUCCESS,
                entity.test_name_component(),
            ),
            true,
        );
        Ok(1)
    }
}

/// A run subcommand with the optional `numberOfTimes [untilFailed]`.
fn retried<E: CommandExecutor + 'static>(
    name: &'static str,
    executor: impl Fn() -> E,
) -> LiteralArgumentBuilder {
    literal(name).executes(executor()).then(
        argument(ARG_NUMBER_OF_TIMES, IntegerArgumentType::with_min(0))
            .executes(executor())
            .then(argument(ARG_UNTIL_FAILED, BoolArgumentType).executes(executor())),
    )
}

/// `numberOfTimes [untilFailed [rotationSteps [testsPerRow]]]` of `runfailed`.
fn failed_retry_arguments() -> RequiredArgumentBuilder {
    let tests_per_row =
        argument(ARG_TESTS_PER_ROW, IntegerArgumentType::any()).executes(RunFailedExecutor);
    let rotation_steps = argument(ARG_ROTATION_STEPS, IntegerArgumentType::any())
        .executes(RunFailedExecutor)
        .then(tests_per_row);
    let until_failed = argument(ARG_UNTIL_FAILED, BoolArgumentType)
        .executes(RunFailedExecutor)
        .then(rotation_steps);
    argument(ARG_NUMBER_OF_TIMES, IntegerArgumentType::with_min(0))
        .executes(RunFailedExecutor)
        .then(until_failed)
}

pub fn register(dispatcher: &mut CommandDispatcher, registry: &PermissionRegistry) {
    registry.register_permission_or_panic(Permission::new(
        PERMISSION,
        DESCRIPTION,
        PermissionDefault::Op(PermissionLvl::Two),
    ));

    let tests_per_row =
        argument(ARG_TESTS_PER_ROW, IntegerArgumentType::any()).executes(RunExecutor);

    let rotation_steps = argument(ARG_ROTATION_STEPS, IntegerArgumentType::any())
        .executes(RunExecutor)
        .then(tests_per_row);

    let until_failed = argument(ARG_UNTIL_FAILED, BoolArgumentType)
        .executes(RunExecutor)
        .then(rotation_steps);

    let number_of_times = argument(ARG_NUMBER_OF_TIMES, IntegerArgumentType::with_min(0))
        .executes(RunExecutor)
        .then(until_failed);

    let tests = argument(ARG_TESTS, TestInstanceArgumentType)
        .executes(RunExecutor)
        .then(number_of_times);

    dispatcher.register(
        command("test", DESCRIPTION)
            .requires(PERMISSION)
            .then(literal("run").then(tests))
            .then(
                literal("runmultiple").then(
                    argument(ARG_TESTS, TestInstanceArgumentType)
                        .executes(RunMultipleExecutor)
                        .then(
                            argument(ARG_AMOUNT, IntegerArgumentType::any())
                                .executes(RunMultipleExecutor),
                        ),
                ),
            )
            .then(retried("runthese", || RunExistingExecutor(Finder::Nearby)))
            .then(retried("runclosest", || {
                RunExistingExecutor(Finder::Closest)
            }))
            .then(retried("runthat", || RunExistingExecutor(Finder::LookedAt)))
            .then(
                literal("runfailed")
                    .executes(RunFailedExecutor)
                    .then(failed_retry_arguments())
                    .then(
                        argument(ARG_ONLY_REQUIRED, BoolArgumentType)
                            .executes(RunFailedExecutor)
                            .then(failed_retry_arguments()),
                    ),
            )
            .then(
                literal("verify")
                    .then(argument(ARG_TESTS, TestInstanceArgumentType).executes(VerifyExecutor)),
            )
            .then(
                literal("locate")
                    .then(argument(ARG_TESTS, TestInstanceArgumentType).executes(LocateExecutor)),
            )
            .then(literal("resetclosest").executes(ResetExecutor(Finder::Closest)))
            .then(literal("resetthese").executes(ResetExecutor(Finder::Nearby)))
            .then(literal("resetthat").executes(ResetExecutor(Finder::LookedAt)))
            .then(literal("clearthat").executes(ClearExecutor(Some(Finder::LookedAt))))
            .then(literal("clearthese").executes(ClearExecutor(Some(Finder::Nearby))))
            .then(
                literal("pos")
                    .executes(PosExecutor)
                    .then(argument(ARG_VAR, StringArgumentType::SingleWord).executes(PosExecutor)),
            )
            .then(literal("stop").executes(StopExecutor))
            .then(
                literal("create").then(
                    argument(ARG_ID, IdentifierArgumentType)
                        .executes(CreateExecutor)
                        .then(
                            argument(ARG_WIDTH, IntegerArgumentType::any())
                                .executes(CreateExecutor)
                                .then(
                                    argument(ARG_HEIGHT, IntegerArgumentType::any()).then(
                                        argument(ARG_DEPTH, IntegerArgumentType::any())
                                            .executes(CreateExecutor),
                                    ),
                                ),
                        ),
                ),
            )
            .then(literal("clearall").executes(ClearExecutor(None)).then(
                argument(ARG_RADIUS, IntegerArgumentType::any()).executes(ClearExecutor(None)),
            )),
    );
}

const fn is_allowed_in_test_selector(character: char) -> bool {
    matches!(
        character,
        '0'..='9' | 'a'..='z' | '_' | '-' | '.' | '/' | ':' | '*' | '?'
    )
}

fn resource_suggestion_matches(input: &str, candidate: &str) -> bool {
    if input.is_empty() {
        return true;
    }

    let input = input.to_ascii_lowercase();
    let candidate = candidate.to_ascii_lowercase();

    if input.contains(':') {
        matches_suggestion_substring(&input, &candidate)
    } else if let Some((namespace, path)) = candidate.split_once(':') {
        matches_suggestion_substring(&input, namespace)
            || matches_suggestion_substring(&input, path)
    } else {
        matches_suggestion_substring(&input, &candidate)
    }
}

fn matches_suggestion_substring(pattern: &str, input: &str) -> bool {
    if input.starts_with(pattern) {
        return true;
    }

    input.char_indices().any(|(index, character)| {
        matches!(character, '.' | '_' | '/')
            && input[index + character.len_utf8()..].starts_with(pattern)
    })
}

fn resource_selector_matches(selector: &str, name: &str) -> bool {
    let selector = if selector.contains(':') {
        selector.to_string()
    } else {
        format!("minecraft:{selector}")
    };

    wildcard_match(selector.as_bytes(), name.as_bytes())
}

const fn wildcard_match(pattern: &[u8], value: &[u8]) -> bool {
    let (mut p, mut v) = (0usize, 0usize);
    let mut star = None;
    let mut retry_v = 0usize;

    while v < value.len() {
        if p < pattern.len() && (pattern[p] == b'?' || pattern[p] == value[v]) {
            p += 1;
            v += 1;
        } else if p < pattern.len() && pattern[p] == b'*' {
            star = Some(p);
            p += 1;
            retry_v = v;
        } else if let Some(star_index) = star {
            p = star_index + 1;
            retry_v += 1;
            v = retry_v;
        } else {
            return false;
        }
    }

    while p < pattern.len() && pattern[p] == b'*' {
        p += 1;
    }

    p == pattern.len()
}
