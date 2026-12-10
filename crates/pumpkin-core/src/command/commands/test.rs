use std::sync::Arc;

use pumpkin_data::translation::java;
use pumpkin_gametest::{GameTestBatchReport, GameTestReporter, GameTestRetryOptions};
use pumpkin_protocol::java::client::play::SuggestionProviders;
use pumpkin_util::PermissionLvl;
use pumpkin_util::identifier::Identifier;
use pumpkin_util::permission::{Permission, PermissionDefault, PermissionRegistry};
use pumpkin_util::text::TextComponent;
use tracing::info;

use crate::command::CommandSender;
use crate::command::CommandSource;
use crate::command::argument_builder::{ArgumentBuilder, argument, command, literal};
use crate::command::argument_types::argument_type::{ArgumentType, JavaClientArgumentType};
use crate::command::argument_types::core::bool::BoolArgumentType;
use crate::command::argument_types::core::integer::IntegerArgumentType;
use crate::command::argument_types::identifier::IdentifierArgumentType;
use crate::command::context::command_context::CommandContext;
use crate::command::errors::command_syntax_error::CommandSyntaxError;
use crate::command::errors::error_types::CommandErrorType;
use crate::command::node::dispatcher::CommandDispatcher;
use crate::command::node::{CommandExecutor, CommandExecutorResult};
use crate::command::string_reader::StringReader;
use crate::command::suggestion::suggestions::{Suggestions, SuggestionsBuilder};
use crate::server::server_test_manager::{GameTestQueueEntry, enqueue_game_test, stop_game_tests};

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
/// Vanilla `TestCommand.DEFAULT_{X,Y,Z}_SIZE` and the `/test create` size cap.
const DEFAULT_TEST_SIZE: i32 = 5;
const MAX_CREATE_SIZE: i32 = 48;

const TEST_POS_Z_OFFSET_FROM_PLAYER: i32 = 3;
const TEST_GRID_SPACING: i32 = 64;
const DEFAULT_TESTS_PER_ROW: i32 = 8;

const TEST_INSTANCE_REGISTRY: Identifier = Identifier::parse_static("minecraft:test_instance");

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

    fn parse_with_source(
        &self,
        reader: &mut StringReader,
        source: &CommandSource,
    ) -> Result<Self::Item, CommandSyntaxError> {
        let selector = self.parse(reader)?;
        // Vanilla `ResourceSelectorArgument` resolves the selector against the registry at parse time.
        if let Some(server) = source.server.as_ref()
            && !server
                .datapack_manager
                .get_test_instance_names()
                .iter()
                .any(|name| resource_selector_matches(&selector, name))
        {
            return Err(TEST_NOT_FOUND_ERROR.create(
                reader,
                TextComponent::text(selector),
                TextComponent::text(TEST_INSTANCE_REGISTRY.to_string()),
            ));
        }
        Ok(selector)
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

        // Vanilla TestCommand::run always clears the current GameTestTicker first.
        // Without this, issuing another /test run with a different retry mode lets
        // two runners own the same controller/structure concurrently.
        stop_game_tests();

        let number_was_supplied = context.arguments.contains_key(ARG_NUMBER_OF_TIMES);
        let number_of_times = if number_was_supplied {
            IntegerArgumentType::get(context, ARG_NUMBER_OF_TIMES)?
        } else {
            1
        };

        let until_failed = if context.arguments.contains_key(ARG_UNTIL_FAILED) {
            BoolArgumentType::get(context, ARG_UNTIL_FAILED)?
        } else {
            // Vanilla RetryOptions.noRetries() is (1, true), while specifying
            // numberOfTimes without untilFailed defaults haltOnFailure to false.
            !number_was_supplied
        };

        let rotation_steps = if context.arguments.contains_key(ARG_ROTATION_STEPS) {
            IntegerArgumentType::get(context, ARG_ROTATION_STEPS)?
        } else {
            0
        };

        let tests_per_row = if context.arguments.contains_key(ARG_TESTS_PER_ROW) {
            IntegerArgumentType::get(context, ARG_TESTS_PER_ROW)?
        } else {
            DEFAULT_TESTS_PER_ROW
        }
        .max(1);

        let world = context.world().clone();
        let base_x = context.source.position.x.floor() as i32;
        let base_z = context.source.position.z.floor() as i32 + TEST_POS_Z_OFFSET_FROM_PLAYER;

        context
            .source
            .send_message(pumpkin_macros::translate_cross!(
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

        let retry_options = GameTestRetryOptions::new(number_of_times, until_failed);

        for (index, test_id) in selected.into_iter().enumerate() {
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
                retry_options,
                report.clone(),
            ));

            info!(
                target: "pumpkin::gametest",
                test = %test_id,
                test_x,
                test_z,
                number_of_times,
                until_failed,
                rotation_steps,
                "Queued GameTest request"
            );
        }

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
struct ClearAllExecutor;

const ARG_RADIUS: &str = "radius";
const DEFAULT_CLEAR_RADIUS: i32 = 250;
const MAX_CLEAR_RADIUS: i32 = 1024;

impl CommandExecutor for ClearAllExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        use crate::block::entities::test_instance_block::TestInstanceBlockBlockEntity;
        use pumpkin_data::Block;
        use pumpkin_data::poi_type::PoiType;
        use pumpkin_util::math::position::BlockPos;
        use pumpkin_world::poi::Occupancy;
        use pumpkin_world::world::BlockFlags;

        let radius = if context.arguments.contains_key(ARG_RADIUS) {
            IntegerArgumentType::get(context, ARG_RADIUS)?.clamp(0, MAX_CLEAR_RADIUS)
        } else {
            DEFAULT_CLEAR_RADIUS
        };
        stop_game_tests();
        let world = context.world().clone();
        let p = context.source.position;
        let center = BlockPos::new(p.x.floor() as i32, p.y.floor() as i32, p.z.floor() as i32);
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
        let mut cleared = 0;
        for record in records {
            let Some(entity) = world.get_block_entity(&record.pos) else {
                continue;
            };
            let Some(test) = entity
                .as_any()
                .downcast_ref::<TestInstanceBlockBlockEntity>()
            else {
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
            world.remove_block_entity(&record.pos);
            world.set_block_state(
                &record.pos,
                Block::AIR.default_state.id,
                BlockFlags::NOTIFY_ALL,
            );
            cleared += 1;
        }
        if cleared == 0 {
            return Err(ERROR_NO_TESTS_TO_CLEAR.create_without_context());
        }
        context.source.send_feedback(
            pumpkin_macros::translate_cross!(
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
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        use crate::block::entities::test_instance_block::{
            TestInstanceBlockBlockEntity, TestInstanceData, TestInstanceRotation,
            TestInstanceStatus, clear_non_player_entities_in_bounds,
        };
        use pumpkin_data::Block;
        use pumpkin_util::math::position::BlockPos;
        use pumpkin_world::world::BlockFlags;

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
        let surface_y = world.get_heightmap_height(
            pumpkin_world::chunk::ChunkHeightmapType::WorldSurface,
            x,
            z,
        );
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
            pumpkin_macros::translate_cross!(
                java::COMMANDS_TEST_CREATE_SUCCESS,
                java::COMMANDS_TEST_CREATE_SUCCESS,
                entity.test_name_component(),
            ),
            true,
        );
        Ok(1)
    }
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
            .then(
                literal("clearall").executes(ClearAllExecutor).then(
                    argument(ARG_RADIUS, IntegerArgumentType::any()).executes(ClearAllExecutor),
                ),
            ),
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
