use crate::command::argument_builder::{ArgumentBuilder, argument, command, literal};
use crate::command::argument_types::argument_type::JavaClientArgumentType;
use crate::command::argument_types::client_parsed::{CheckedWordArgumentType, ClientParsed};
use crate::command::argument_types::component::ComponentArgumentType;
use crate::command::argument_types::core::bool::BoolArgumentType;
use crate::command::argument_types::core::integer::IntegerArgumentType;
use crate::command::argument_types::core::string::StringArgumentType;
use crate::command::argument_types::nbt::NbtCompoundArgumentType;
use crate::command::argument_types::objective::ObjectiveArgumentType;
use crate::command::argument_types::operation::{OperationArgumentType, ScoreboardOperation};
use crate::command::argument_types::score_holder::{ResolvedScoreHolder, ScoreHolderArgumentType};
use crate::command::context::command_context::CommandContext;
use crate::command::errors::command_syntax_error::CommandSyntaxError;
use crate::command::errors::error_types::CommandErrorType;
use crate::command::node::dispatcher::CommandDispatcher;
use crate::command::node::{CommandExecutor, CommandExecutorResult};
use crate::command::suggestion::provider::{SuggestionProvider, SuggestionProviderResult};
use crate::command::suggestion::suggestions::SuggestionsBuilder;
use crate::world::scoreboard::{
    Scoreboard, ScoreboardObjective, ScoreboardScore, ScoreboardTarget,
};
use pumpkin_data::translation;
use pumpkin_nbt::tag::NbtTag;
use pumpkin_protocol::codec::var_int::VarInt;
use pumpkin_protocol::java::client::play::RenderType;
use pumpkin_util::PermissionLvl;
use pumpkin_util::permission::{Permission, PermissionDefault, PermissionRegistry};
use pumpkin_util::text::TextComponent;
use pumpkin_util::text::hover::HoverEvent;
use pumpkin_util::text::style::Style;
use serde_json::Value;

const DESCRIPTION: &str = "Manages scoreboard objectives and players.";
const PERMISSION: &str = "minecraft:command.scoreboard";

const ARG_OBJECTIVE: &str = "objective";
const ARG_CRITERION: &str = "criteria";
const ARG_DISPLAY_NAME: &str = "displayName";
const ARG_TARGETS: &str = "targets";
const ARG_TARGET: &str = "target";
const ARG_TARGET_OBJECTIVE: &str = "targetObjective";
const ARG_SCORE: &str = "score";
const ARG_OPERATION: &str = "operation";
const ARG_SOURCE_TARGETS: &str = "source";
const ARG_SOURCE_OBJECTIVE: &str = "sourceObjective";
const ARG_VALUE: &str = "value";

const NO_SCORE_ERROR: CommandErrorType<2> = CommandErrorType::new(
    translation::java::COMMANDS_SCOREBOARD_PLAYERS_GET_NULL,
    translation::java::COMMANDS_SCOREBOARD_PLAYERS_GET_NULL,
);

const DUPLICATE_OBJECTIVE_ERROR: CommandErrorType<0> = CommandErrorType::new(
    translation::java::COMMANDS_SCOREBOARD_OBJECTIVES_ADD_DUPLICATE,
    translation::java::COMMANDS_SCOREBOARD_OBJECTIVES_ADD_DUPLICATE,
);

const INVALID_ENABLE_ERROR: CommandErrorType<0> = CommandErrorType::new(
    translation::java::COMMANDS_SCOREBOARD_PLAYERS_ENABLE_INVALID,
    translation::java::COMMANDS_SCOREBOARD_PLAYERS_ENABLE_INVALID,
);

const FAILED_ENABLE_ERROR: CommandErrorType<0> = CommandErrorType::new(
    translation::java::COMMANDS_SCOREBOARD_PLAYERS_ENABLE_FAILED,
    translation::java::COMMANDS_SCOREBOARD_PLAYERS_ENABLE_FAILED,
);

const INVALID_STYLE_ERROR: CommandErrorType<1> = CommandErrorType::new(
    translation::java::ARGUMENT_STYLE_INVALID,
    translation::java::ARGUMENT_STYLE_INVALID,
);

fn nbt_to_json(tag: &NbtTag) -> Option<Value> {
    Some(match tag {
        NbtTag::Byte(value) => Value::Bool(*value != 0),
        NbtTag::Short(value) => Value::from(*value),
        NbtTag::Int(value) => Value::from(*value),
        NbtTag::Long(value) => Value::from(*value),
        NbtTag::Float(value) => Value::from(f64::from(*value)),
        NbtTag::Double(value) => Value::from(*value),
        NbtTag::String(value) => Value::String(value.to_string()),
        NbtTag::Compound(compound) => Value::Object(
            compound
                .child_tags
                .iter()
                .map(|(key, value)| Some((key.to_string(), nbt_to_json(value)?)))
                .collect::<Option<_>>()?,
        ),
        NbtTag::List(values) => {
            Value::Array(values.iter().map(nbt_to_json).collect::<Option<Vec<_>>>()?)
        }
        NbtTag::ByteArray(values) => {
            Value::Array(values.iter().map(|value| Value::from(*value)).collect())
        }
        NbtTag::IntArray(values) => {
            Value::Array(values.iter().map(|value| Value::from(*value)).collect())
        }
        NbtTag::LongArray(values) => {
            Value::Array(values.iter().map(|value| Value::from(*value)).collect())
        }
        NbtTag::End => return None,
    })
}

/// Vanilla `StyleArgument`: SNBT decoded with the style codec at parse time.
/// Vanilla `Objective.getFormattedDisplayName`: the display name in square brackets.
fn bracket(display_name: TextComponent) -> TextComponent {
    TextComponent::translate_cross(
        translation::java::CHAT_SQUARE_BRACKETS,
        translation::java::CHAT_SQUARE_BRACKETS,
        [display_name],
    )
}

/// Vanilla `Objective.getFormattedDisplayName`: the display name with a hover showing the objective name, in square brackets.
fn bracket_obj(objective: &crate::world::scoreboard::ScoreboardObjective) -> TextComponent {
    TextComponent::translate_cross(
        translation::java::CHAT_SQUARE_BRACKETS,
        translation::java::CHAT_SQUARE_BRACKETS,
        [objective.display_name.clone().hover_event(
            pumpkin_util::text::hover::HoverEvent::show_text(TextComponent::text(
                objective.name.clone(),
            )),
        )],
    )
}

struct StyleArgumentType;

impl crate::command::argument_types::argument_type::ArgumentType<crate::command::CommandSource>
    for StyleArgumentType
{
    type Item = pumpkin_nbt::compound::NbtCompound;

    fn parse(
        &self,
        reader: &mut crate::command::string_reader::StringReader,
    ) -> Result<Self::Item, CommandSyntaxError> {
        let start = reader.cursor();
        let tag = crate::command::snbt::SnbtParser::parse_for_commands(reader)?;
        let valid = match &tag {
            NbtTag::Compound(compound) => nbt_to_json(&tag)
                .is_some_and(|json| serde_json::from_value::<Style>(json).is_ok())
                .then(|| compound.clone()),
            _ => None,
        };
        valid.ok_or_else(|| {
            reader.set_cursor(start);
            INVALID_STYLE_ERROR.create(reader, TextComponent::text("invalid style"))
        })
    }

    fn client_side_parser(&self) -> JavaClientArgumentType {
        JavaClientArgumentType::Style
    }

    fn list_suggestions(
        &self,
        _context: &CommandContext,
        builder: SuggestionsBuilder,
    ) -> crate::command::suggestion::suggestions::Suggestions {
        // vanilla `StyleArgument` reads SNBT with the suggesting parser
        crate::command::snbt::SnbtParser::parse_for_suggestions(builder)
    }
}

fn style_argument(context: &CommandContext) -> Result<Style, CommandSyntaxError> {
    let compound = NbtCompoundArgumentType::get(context, "style")?;
    serde_json::from_value(nbt_to_json(&NbtTag::Compound(compound.clone())).unwrap_or_default())
        .map_err(|_| {
            INVALID_STYLE_ERROR.create_without_context(TextComponent::text(compound.to_string()))
        })
}

struct ObjectivesAddExecutor {
    has_display_name: bool,
}

impl CommandExecutor for ObjectivesAddExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let objective_name = StringArgumentType::get(context, ARG_OBJECTIVE)?;
        let criterion = StringArgumentType::get(context, ARG_CRITERION)?;

        let display_name = if self.has_display_name {
            ComponentArgumentType::get(context, ARG_DISPLAY_NAME)?
        } else {
            TextComponent::text(objective_name.to_string())
        };

        let world = context.world().clone();
        let objective_name_owned = objective_name.to_string();
        let criterion_owned = criterion.to_string();
        let display_name_clone = display_name;

        let mut scoreboard = world
            .scoreboard
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);

        if scoreboard
            .get_objectives()
            .contains_key(&objective_name_owned)
        {
            return Err(DUPLICATE_OBJECTIVE_ERROR.create_without_context());
        }

        let new_objective = ScoreboardObjective::new(
            &objective_name_owned,
            display_name_clone.clone(),
            // vanilla `ObjectiveCriteria.getDefaultRenderType`: only `health` defaults to hearts
            if criterion_owned == "health" {
                RenderType::Hearts
            } else {
                RenderType::Integer
            },
            None,
            &criterion_owned,
        );

        scoreboard.add_objective(&world, new_objective);

        context.source.send_feedback(
            TextComponent::translate_cross(
                translation::java::COMMANDS_SCOREBOARD_OBJECTIVES_ADD_SUCCESS,
                translation::java::COMMANDS_SCOREBOARD_OBJECTIVES_ADD_SUCCESS,
                [bracket(display_name_clone)],
            ),
            true,
        );

        Ok(1)
    }
}

struct PlayersEnableExecutor;

impl CommandExecutor for PlayersEnableExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let holders = ScoreHolderArgumentType::get_score_holders(context, ARG_TARGETS)?;
        let objective_name = ObjectiveArgumentType::get(context, ARG_OBJECTIVE)?;

        let world = context.world().clone();
        let objective_name_owned = objective_name.to_string();

        let mut scoreboard = world
            .scoreboard
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);

        let (enabled_count, msg) =
            Self::enable(&mut scoreboard, &world, &holders, &objective_name_owned)?;
        drop(scoreboard);
        context.source.send_feedback(msg, true);
        Ok(enabled_count)
    }
}

impl PlayersEnableExecutor {
    /// Unlocks only disabled trigger scores, preserving their values and formatting.
    fn enable(
        scoreboard: &mut Scoreboard,
        target: &impl ScoreboardTarget,
        holders: &[ResolvedScoreHolder],
        objective_name: &str,
    ) -> Result<(i32, TextComponent), CommandSyntaxError> {
        let objective = ObjectiveArgumentType::objective_or_error(scoreboard, objective_name)?;

        if objective.criterion != "trigger" {
            return Err(INVALID_ENABLE_ERROR.create_without_context());
        }

        let objective_display_name = bracket_obj(objective);
        let mut enabled_holders = Vec::new();
        for holder in holders {
            let player_name = &holder.name;
            let current_score = scoreboard.get_score(player_name, objective_name);

            let is_already_enabled = current_score.is_some_and(|s| !s.locked);

            if !is_already_enabled {
                let value = current_score.map_or(0, |s| s.value.0);
                let display_name = current_score.and_then(|s| s.display_name.clone());
                let number_format = current_score.and_then(|s| s.number_format.clone());

                let updated_score = ScoreboardScore {
                    entity_name: player_name.clone(),
                    objective_name: objective_name.to_string(),
                    value: VarInt(value),
                    display_name,
                    number_format,
                    locked: false,
                };

                scoreboard.update_score(target, updated_score);
                enabled_holders.push(holder);
            }
        }

        if enabled_holders.is_empty() {
            return Err(FAILED_ENABLE_ERROR.create_without_context());
        }

        let enabled_count = enabled_holders.len() as i32;
        let msg = if let [holder] = enabled_holders.as_slice() {
            TextComponent::translate_cross(
                translation::java::COMMANDS_SCOREBOARD_PLAYERS_ENABLE_SUCCESS_SINGLE,
                translation::java::COMMANDS_SCOREBOARD_PLAYERS_ENABLE_SUCCESS_SINGLE,
                [objective_display_name, holder.display_name.clone()],
            )
        } else {
            TextComponent::translate_cross(
                translation::java::COMMANDS_SCOREBOARD_PLAYERS_ENABLE_SUCCESS_MULTIPLE,
                translation::java::COMMANDS_SCOREBOARD_PLAYERS_ENABLE_SUCCESS_MULTIPLE,
                [
                    objective_display_name,
                    TextComponent::text(enabled_count.to_string()),
                ],
            )
        };

        Ok((enabled_count, msg))
    }
}

struct ObjectivesRemoveExecutor;

impl CommandExecutor for ObjectivesRemoveExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let objective_name = ObjectiveArgumentType::get(context, ARG_OBJECTIVE)?;

        let world = context.world().clone();
        let objective_name_owned = objective_name.to_string();

        let mut scoreboard = world
            .scoreboard
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);

        let display_name = bracket_obj(ObjectiveArgumentType::objective_or_error(
            &scoreboard,
            &objective_name_owned,
        )?);

        scoreboard.remove_objective(&world, &objective_name_owned);

        context.source.send_feedback(
            TextComponent::translate_cross(
                translation::java::COMMANDS_SCOREBOARD_OBJECTIVES_REMOVE_SUCCESS,
                translation::bedrock::COMMANDS_SCOREBOARD_OBJECTIVES_REMOVE_SUCCESS,
                [display_name],
            ),
            true,
        );

        Ok(1)
    }
}

/// Vanilla prints the holder name for a single target and a count otherwise.
fn holder_component(holders: &[ResolvedScoreHolder]) -> (TextComponent, bool) {
    if holders.len() == 1 {
        (holders[0].display_name.clone(), true)
    } else {
        (TextComponent::text(holders.len().to_string()), false)
    }
}

struct ObjectivesListExecutor;

impl CommandExecutor for ObjectivesListExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let world = context.world().clone();
        let scoreboard = world
            .scoreboard
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // vanilla lists `Scoreboard.getObjectives()`, the values of a fastutil open hash map keyed by name
        let mut names: Vec<&String> = scoreboard.get_objectives().keys().collect();
        crate::command::commands::data::fastutil_hash_map_order(&mut names);
        let count = names.len();
        if count == 0 {
            drop(scoreboard);
            context.source.send_feedback(
                TextComponent::translate_cross(
                    translation::java::COMMANDS_SCOREBOARD_OBJECTIVES_LIST_EMPTY,
                    translation::java::COMMANDS_SCOREBOARD_OBJECTIVES_LIST_EMPTY,
                    [] as [TextComponent; 0],
                ),
                false,
            );
            return Ok(0);
        }
        let mut list = TextComponent::text("");
        for (i, name) in names.iter().enumerate() {
            if i > 0 {
                list = list.add_child(TextComponent::text(", "));
            }
            list = list.add_child(bracket_obj(&scoreboard.get_objectives()[*name]));
        }
        drop(scoreboard);
        context.source.send_feedback(
            TextComponent::translate_cross(
                translation::java::COMMANDS_SCOREBOARD_OBJECTIVES_LIST_SUCCESS,
                translation::java::COMMANDS_SCOREBOARD_OBJECTIVES_LIST_SUCCESS,
                [TextComponent::text(count.to_string()), list],
            ),
            false,
        );
        Ok(count as i32)
    }
}

struct PlayersListExecutor {
    has_target: bool,
}

impl CommandExecutor for PlayersListExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let world = context.world().clone();
        if self.has_target {
            let holder = ScoreHolderArgumentType::get_score_holder(context, ARG_TARGET)?;
            let scoreboard = world
                .scoreboard
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let scores = scoreboard.get_scores_for_entity(&holder.name);
            let mut entries: Vec<(String, i32, TextComponent)> = scores
                .iter()
                .filter_map(|(objective, score)| {
                    scoreboard
                        .get_objective(objective)
                        .map(|o| (objective.clone(), score.value.0, bracket_obj(o)))
                })
                .collect();
            entries.sort_by(|a, b| a.0.cmp(&b.0));
            drop(scoreboard);
            if entries.is_empty() {
                context.source.send_feedback(
                    TextComponent::translate_cross(
                        translation::java::COMMANDS_SCOREBOARD_PLAYERS_LIST_ENTITY_EMPTY,
                        translation::java::COMMANDS_SCOREBOARD_PLAYERS_LIST_ENTITY_EMPTY,
                        [holder.display_name],
                    ),
                    false,
                );
                return Ok(0);
            }
            context.source.send_feedback(
                TextComponent::translate_cross(
                    translation::java::COMMANDS_SCOREBOARD_PLAYERS_LIST_ENTITY_SUCCESS,
                    translation::java::COMMANDS_SCOREBOARD_PLAYERS_LIST_ENTITY_SUCCESS,
                    [
                        holder.display_name,
                        TextComponent::text(entries.len().to_string()),
                    ],
                ),
                false,
            );
            let count = entries.len();
            for (_, value, display) in entries {
                context.source.send_feedback(
                    TextComponent::translate_cross(
                        translation::java::COMMANDS_SCOREBOARD_PLAYERS_LIST_ENTITY_ENTRY,
                        translation::java::COMMANDS_SCOREBOARD_PLAYERS_LIST_ENTITY_ENTRY,
                        [display, TextComponent::text(value.to_string())],
                    ),
                    false,
                );
            }
            Ok(count as i32)
        } else {
            let holders = world
                .scoreboard
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .get_tracked_holders();
            if holders.is_empty() {
                context.source.send_feedback(
                    TextComponent::translate_cross(
                        translation::java::COMMANDS_SCOREBOARD_PLAYERS_LIST_EMPTY,
                        translation::java::COMMANDS_SCOREBOARD_PLAYERS_LIST_EMPTY,
                        [] as [TextComponent; 0],
                    ),
                    false,
                );
                return Ok(0);
            }
            context.source.send_feedback(
                TextComponent::translate_cross(
                    translation::java::COMMANDS_SCOREBOARD_PLAYERS_LIST_SUCCESS,
                    translation::java::COMMANDS_SCOREBOARD_PLAYERS_LIST_SUCCESS,
                    [
                        TextComponent::text(holders.len().to_string()),
                        TextComponent::text(holders.join(", ")),
                    ],
                ),
                false,
            );
            Ok(holders.len() as i32)
        }
    }
}

pub const DISPLAY_SLOTS: [(&str, pumpkin_data::scoreboard::ScoreboardDisplaySlot); 19] = {
    use pumpkin_data::scoreboard::ScoreboardDisplaySlot as S;
    [
        ("list", S::List),
        ("sidebar", S::Sidebar),
        ("below_name", S::BelowName),
        ("sidebar.team.black", S::TeamBlack),
        ("sidebar.team.dark_blue", S::TeamDarkBlue),
        ("sidebar.team.dark_green", S::TeamDarkGreen),
        ("sidebar.team.dark_aqua", S::TeamDarkAqua),
        ("sidebar.team.dark_red", S::TeamDarkRed),
        ("sidebar.team.dark_purple", S::TeamDarkPurple),
        ("sidebar.team.gold", S::TeamGold),
        ("sidebar.team.gray", S::TeamGray),
        ("sidebar.team.dark_gray", S::TeamDarkGray),
        ("sidebar.team.blue", S::TeamBlue),
        ("sidebar.team.green", S::TeamGreen),
        ("sidebar.team.aqua", S::TeamAqua),
        ("sidebar.team.red", S::TeamRed),
        ("sidebar.team.light_purple", S::TeamLightPurple),
        ("sidebar.team.yellow", S::TeamYellow),
        ("sidebar.team.white", S::TeamWhite),
    ]
};

const ERROR_INVALID_CRITERIA: CommandErrorType<1> = CommandErrorType::new(
    translation::java::ARGUMENT_CRITERIA_INVALID,
    translation::java::ARGUMENT_CRITERIA_INVALID,
);
const ERROR_INVALID_DISPLAY_SLOT: CommandErrorType<1> = CommandErrorType::new(
    translation::java::ARGUMENT_SCOREBOARDDISPLAYSLOT_INVALID,
    translation::java::ARGUMENT_SCOREBOARDDISPLAYSLOT_INVALID,
);

const TEAM_COLORS: [&str; 16] = [
    "black",
    "dark_blue",
    "dark_green",
    "dark_aqua",
    "dark_red",
    "dark_purple",
    "gold",
    "gray",
    "dark_gray",
    "blue",
    "green",
    "aqua",
    "red",
    "light_purple",
    "yellow",
    "white",
];

/// Vanilla custom stat ids (`minecraft:custom_stat` registry).
const CUSTOM_STATS: [&str; 78] = [
    "animals_bred",
    "aviate_one_cm",
    "bell_ring",
    "boat_one_cm",
    "clean_armor",
    "clean_banner",
    "clean_shulker_box",
    "climb_one_cm",
    "crouch_one_cm",
    "damage_absorbed",
    "damage_blocked_by_shield",
    "damage_dealt",
    "damage_dealt_absorbed",
    "damage_dealt_resisted",
    "damage_resisted",
    "damage_taken",
    "deaths",
    "drop",
    "eat_cake_slice",
    "enchant_item",
    "fall_one_cm",
    "fill_cauldron",
    "fish_caught",
    "fly_one_cm",
    "happy_ghast_one_cm",
    "horse_one_cm",
    "inspect_dispenser",
    "inspect_dropper",
    "inspect_hopper",
    "interact_with_anvil",
    "interact_with_beacon",
    "interact_with_blast_furnace",
    "interact_with_brewingstand",
    "interact_with_campfire",
    "interact_with_cartography_table",
    "interact_with_crafting_table",
    "interact_with_furnace",
    "interact_with_grindstone",
    "interact_with_lectern",
    "interact_with_loom",
    "interact_with_smithing_table",
    "interact_with_smoker",
    "interact_with_stonecutter",
    "jump",
    "leave_game",
    "minecart_one_cm",
    "mob_kills",
    "nautilus_one_cm",
    "open_barrel",
    "open_chest",
    "open_enderchest",
    "open_shulker_box",
    "pig_one_cm",
    "play_noteblock",
    "play_record",
    "play_time",
    "player_kills",
    "pot_flower",
    "raid_trigger",
    "raid_win",
    "sleep_in_bed",
    "sleep_in_straw_bed",
    "sneak_time",
    "sprint_one_cm",
    "strider_one_cm",
    "swim_one_cm",
    "talked_to_villager",
    "target_hit",
    "time_since_death",
    "time_since_rest",
    "total_world_time",
    "traded_with_villager",
    "trigger_trapped_chest",
    "tune_noteblock",
    "use_cauldron",
    "walk_on_water_one_cm",
    "walk_one_cm",
    "walk_under_water_one_cm",
];

/// Vanilla `ObjectiveCriteria.byName`: simple criteria, team kill criteria and stat criteria.
fn criteria_is_valid(name: &str) -> bool {
    if matches!(
        name,
        "dummy"
            | "trigger"
            | "health"
            | "food"
            | "air"
            | "armor"
            | "level"
            | "deathCount"
            | "playerKillCount"
            | "totalKillCount"
            | "xp"
    ) {
        return true;
    }
    if let Some(color) = name
        .strip_prefix("teamkill.")
        .or_else(|| name.strip_prefix("killedByTeam."))
    {
        return TEAM_COLORS.contains(&color);
    }
    let Some((stat_type, value)) = name.split_once(':') else {
        return false;
    };
    let strip = |s: &str| {
        let s = s.replace('.', ":");
        s.strip_prefix("minecraft:")
            .map_or(s.clone(), str::to_owned)
    };
    let (stat_type, value) = (strip(stat_type), strip(value));
    if stat_type.contains(':') || value.contains(':') {
        return false;
    }
    match stat_type.as_str() {
        "broken" | "crafted" | "used" | "picked_up" | "dropped" => {
            pumpkin_data::item::Item::from_registry_key(&value).is_some()
        }
        "mined" => pumpkin_data::Block::from_name(&format!("minecraft:{value}")).is_some(),
        "killed" | "killed_by" => pumpkin_data::entity::EntityType::from_name(&value).is_some(),
        "custom" => CUSTOM_STATS.contains(&value.as_str()),
        _ => false,
    }
}

/// Vanilla `ObjectiveCriteria.getCustomCriteriaNames`: the simple criteria, the team kill criteria and one
/// `minecraft.<type>:minecraft.<id>` criterion per statistic of every stat type.
struct CriteriaSuggestionProvider;

impl SuggestionProvider for CriteriaSuggestionProvider {
    fn suggest(
        &self,
        _context: &CommandContext,
        builder: SuggestionsBuilder,
    ) -> SuggestionProviderResult {
        use crate::command::argument_types::registry_suggest::{block_ids, item_ids};
        let mut names: Vec<String> = [
            "dummy",
            "trigger",
            "health",
            "food",
            "air",
            "armor",
            "level",
            "deathCount",
            "playerKillCount",
            "totalKillCount",
            "xp",
        ]
        .iter()
        .map(|n| (*n).to_owned())
        .collect();
        for color in TEAM_COLORS {
            names.push(format!("teamkill.{color}"));
            names.push(format!("killedByTeam.{color}"));
        }
        let stat = |ty: &str, id: &str| {
            format!(
                "minecraft.{ty}:minecraft.{}",
                id.trim_start_matches("minecraft:").replace(':', ".")
            )
        };
        for ty in ["broken", "crafted", "used", "picked_up", "dropped"] {
            names.extend(item_ids().iter().map(|id| stat(ty, id)));
        }
        names.extend(block_ids().iter().map(|id| stat("mined", id)));
        for ty in ["killed", "killed_by"] {
            names.extend(
                pumpkin_data::entity::EntityType::ALL
                    .iter()
                    .map(|e| stat(ty, e.resource_name)),
            );
        }
        names.extend(CUSTOM_STATS.iter().map(|id| stat("custom", id)));
        builder.filter_and_suggest_iter(names).build()
    }
}

/// Vanilla `ScoreboardSlotArgument`: every display slot name.
struct DisplaySlotSuggestionProvider;

impl SuggestionProvider for DisplaySlotSuggestionProvider {
    fn suggest(
        &self,
        _context: &CommandContext,
        builder: SuggestionsBuilder,
    ) -> SuggestionProviderResult {
        builder
            .filter_and_suggest_iter(DISPLAY_SLOTS.iter().map(|(name, _)| (*name).to_owned()))
            .build()
    }
}

const DISPLAY_ALREADY_EMPTY: CommandErrorType<0> = CommandErrorType::new(
    translation::java::COMMANDS_SCOREBOARD_OBJECTIVES_DISPLAY_ALREADYEMPTY,
    translation::java::COMMANDS_SCOREBOARD_OBJECTIVES_DISPLAY_ALREADYEMPTY,
);
const DISPLAY_ALREADY_SET: CommandErrorType<0> = CommandErrorType::new(
    translation::java::COMMANDS_SCOREBOARD_OBJECTIVES_DISPLAY_ALREADYSET,
    translation::java::COMMANDS_SCOREBOARD_OBJECTIVES_DISPLAY_ALREADYSET,
);

struct ObjectivesSetDisplayExecutor {
    has_objective: bool,
}

impl CommandExecutor for ObjectivesSetDisplayExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let slot_name = StringArgumentType::get(context, "slot")?.to_string();
        let Some((_, slot)) = DISPLAY_SLOTS.iter().find(|(n, _)| *n == slot_name) else {
            return Err(DISPLAY_ALREADY_EMPTY.create_without_context());
        };
        let world = context.world().clone();
        let mut scoreboard = world
            .scoreboard
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if self.has_objective {
            let name = ObjectiveArgumentType::get(context, ARG_OBJECTIVE)?.to_string();
            let display = ObjectiveArgumentType::objective_or_error(&scoreboard, &name)?
                .display_name
                .clone();
            if scoreboard.get_display_objective(*slot) == Some(name.as_str()) {
                return Err(DISPLAY_ALREADY_SET.create_without_context());
            }
            scoreboard.set_display_objective(&world, *slot, Some(&name));
            drop(scoreboard);
            context.source.send_feedback(
                TextComponent::translate_cross(
                    translation::java::COMMANDS_SCOREBOARD_OBJECTIVES_DISPLAY_SET,
                    translation::java::COMMANDS_SCOREBOARD_OBJECTIVES_DISPLAY_SET,
                    [TextComponent::text(slot_name), display],
                ),
                true,
            );
        } else {
            if scoreboard.get_display_objective(*slot).is_none() {
                return Err(DISPLAY_ALREADY_EMPTY.create_without_context());
            }
            scoreboard.clear_display_objective(&world, *slot);
            drop(scoreboard);
            context.source.send_feedback(
                TextComponent::translate_cross(
                    translation::java::COMMANDS_SCOREBOARD_OBJECTIVES_DISPLAY_CLEARED,
                    translation::java::COMMANDS_SCOREBOARD_OBJECTIVES_DISPLAY_CLEARED,
                    [TextComponent::text(slot_name)],
                ),
                true,
            );
        }
        Ok(0)
    }
}

#[derive(Clone)]
enum ModifyKind {
    DisplayName,
    DisplayAutoUpdate,
    RenderType(RenderType),
    NumberFormatClear,
    NumberFormatBlank,
    NumberFormatFixed,
    NumberFormatStyled,
}

struct ObjectivesModifyExecutor(ModifyKind);

impl CommandExecutor for ObjectivesModifyExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let name = ObjectiveArgumentType::get(context, ARG_OBJECTIVE)?.to_string();
        let world = context.world().clone();
        let mut scoreboard = world
            .scoreboard
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut objective = ObjectiveArgumentType::objective_or_error(&scoreboard, &name)?.clone();
        let feedback = match &self.0 {
            ModifyKind::DisplayName => {
                let display = ComponentArgumentType::get(context, ARG_DISPLAY_NAME)?;
                objective.display_name = display.clone();
                TextComponent::translate_cross(
                    translation::java::COMMANDS_SCOREBOARD_OBJECTIVES_MODIFY_DISPLAYNAME,
                    translation::java::COMMANDS_SCOREBOARD_OBJECTIVES_MODIFY_DISPLAYNAME,
                    [TextComponent::text(name), display],
                )
            }
            ModifyKind::DisplayAutoUpdate => {
                let enabled = BoolArgumentType::get(context, ARG_VALUE)?;
                if objective.display_auto_update == enabled {
                    return Ok(0);
                }
                objective.display_auto_update = enabled;
                let key = if enabled {
                    translation::java::COMMANDS_SCOREBOARD_OBJECTIVES_MODIFY_DISPLAYAUTOUPDATE_ENABLE
                } else {
                    translation::java::COMMANDS_SCOREBOARD_OBJECTIVES_MODIFY_DISPLAYAUTOUPDATE_DISABLE
                };
                TextComponent::translate_cross(
                    key,
                    key,
                    [
                        TextComponent::text(name.clone()),
                        TextComponent::translate_cross(
                            translation::java::CHAT_SQUARE_BRACKETS,
                            translation::java::CHAT_SQUARE_BRACKETS,
                            [objective
                                .display_name
                                .clone()
                                .hover_event(HoverEvent::show_text(TextComponent::text(name)))],
                        ),
                    ],
                )
            }
            ModifyKind::RenderType(render) => {
                // vanilla `ScoreboardCommand.setRenderType`: an unchanged render type sends nothing and reports nothing
                if objective.render_type == *render {
                    return Ok(0);
                }
                objective.render_type = *render;
                TextComponent::translate_cross(
                    translation::java::COMMANDS_SCOREBOARD_OBJECTIVES_MODIFY_RENDERTYPE,
                    translation::java::COMMANDS_SCOREBOARD_OBJECTIVES_MODIFY_RENDERTYPE,
                    [bracket_obj(&objective)],
                )
            }
            ModifyKind::NumberFormatClear => {
                objective.number_format = None;
                TextComponent::translate_cross(
                    translation::java::COMMANDS_SCOREBOARD_OBJECTIVES_MODIFY_OBJECTIVEFORMAT_CLEAR,
                    translation::java::COMMANDS_SCOREBOARD_OBJECTIVES_MODIFY_OBJECTIVEFORMAT_CLEAR,
                    [bracket_obj(&objective)],
                )
            }
            ModifyKind::NumberFormatBlank => {
                objective.number_format = Some(pumpkin_protocol::NumberFormat::Blank);
                TextComponent::translate_cross(
                    translation::java::COMMANDS_SCOREBOARD_OBJECTIVES_MODIFY_OBJECTIVEFORMAT_SET,
                    translation::java::COMMANDS_SCOREBOARD_OBJECTIVES_MODIFY_OBJECTIVEFORMAT_SET,
                    [bracket_obj(&objective)],
                )
            }
            ModifyKind::NumberFormatFixed => {
                let contents = ComponentArgumentType::get(context, "contents")?;
                objective.number_format = Some(pumpkin_protocol::NumberFormat::Fixed(contents));
                TextComponent::translate_cross(
                    translation::java::COMMANDS_SCOREBOARD_OBJECTIVES_MODIFY_OBJECTIVEFORMAT_SET,
                    translation::java::COMMANDS_SCOREBOARD_OBJECTIVES_MODIFY_OBJECTIVEFORMAT_SET,
                    [bracket_obj(&objective)],
                )
            }
            ModifyKind::NumberFormatStyled => {
                let style = style_argument(context)?;
                objective.number_format = Some(pumpkin_protocol::NumberFormat::Styled(style));
                TextComponent::translate_cross(
                    translation::java::COMMANDS_SCOREBOARD_OBJECTIVES_MODIFY_OBJECTIVEFORMAT_SET,
                    translation::java::COMMANDS_SCOREBOARD_OBJECTIVES_MODIFY_OBJECTIVEFORMAT_SET,
                    [bracket_obj(&objective)],
                )
            }
        };
        scoreboard.update_objective(&world, objective);
        drop(scoreboard);
        context.source.send_feedback(feedback, true);
        Ok(0)
    }
}

#[derive(Clone, Copy)]
enum DisplayKind {
    NameSet,
    NameClear,
    FormatClear,
    FormatBlank,
    FormatFixed,
    FormatStyled,
}

struct PlayersDisplayExecutor(DisplayKind);

impl CommandExecutor for PlayersDisplayExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let holders = ScoreHolderArgumentType::get_score_holders(context, ARG_TARGETS)?;
        let objective_name = ObjectiveArgumentType::get(context, ARG_OBJECTIVE)?.to_string();
        let world = context.world().clone();
        let new_name = match self.0 {
            DisplayKind::NameSet => Some(ComponentArgumentType::get(context, "name")?),
            _ => None,
        };
        let fixed = match self.0 {
            DisplayKind::FormatFixed => Some(ComponentArgumentType::get(context, "contents")?),
            _ => None,
        };
        let styled = if matches!(self.0, DisplayKind::FormatStyled) {
            Some(style_argument(context)?)
        } else {
            None
        };
        let mut scoreboard = world
            .scoreboard
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        ObjectiveArgumentType::objective_or_error(&scoreboard, &objective_name)?;
        for holder in &holders {
            let mut score = scoreboard
                .get_score(&holder.name, &objective_name)
                .cloned()
                .unwrap_or_else(|| {
                    ScoreboardScore::new(
                        holder.name.clone(),
                        objective_name.clone(),
                        VarInt(0),
                        None,
                        None,
                    )
                });
            match self.0 {
                DisplayKind::NameSet => score.display_name.clone_from(&new_name),
                DisplayKind::NameClear => score.display_name = None,
                DisplayKind::FormatClear => score.number_format = None,
                DisplayKind::FormatBlank => {
                    score.number_format = Some(pumpkin_protocol::NumberFormat::Blank);
                }
                DisplayKind::FormatFixed => {
                    score.number_format = fixed.clone().map(pumpkin_protocol::NumberFormat::Fixed);
                }
                DisplayKind::FormatStyled => {
                    score.number_format =
                        styled.clone().map(pumpkin_protocol::NumberFormat::Styled);
                }
            }
            scoreboard.update_score(&world, score);
        }
        drop(scoreboard);
        let (holder_text, single) = holder_component(&holders);
        let (single_key, multi_key, with_extra) = match self.0 {
            DisplayKind::NameSet => (
                translation::java::COMMANDS_SCOREBOARD_PLAYERS_DISPLAY_NAME_SET_SUCCESS_SINGLE,
                translation::java::COMMANDS_SCOREBOARD_PLAYERS_DISPLAY_NAME_SET_SUCCESS_MULTIPLE,
                true,
            ),
            DisplayKind::NameClear => (
                translation::java::COMMANDS_SCOREBOARD_PLAYERS_DISPLAY_NAME_CLEAR_SUCCESS_SINGLE,
                translation::java::COMMANDS_SCOREBOARD_PLAYERS_DISPLAY_NAME_CLEAR_SUCCESS_MULTIPLE,
                false,
            ),
            DisplayKind::FormatClear => (
                translation::java::COMMANDS_SCOREBOARD_PLAYERS_DISPLAY_NUMBERFORMAT_CLEAR_SUCCESS_SINGLE,
                translation::java::COMMANDS_SCOREBOARD_PLAYERS_DISPLAY_NUMBERFORMAT_CLEAR_SUCCESS_MULTIPLE,
                false,
            ),
            _ => (
                translation::java::COMMANDS_SCOREBOARD_PLAYERS_DISPLAY_NUMBERFORMAT_SET_SUCCESS_SINGLE,
                translation::java::COMMANDS_SCOREBOARD_PLAYERS_DISPLAY_NUMBERFORMAT_SET_SUCCESS_MULTIPLE,
                false,
            ),
        };
        let mut args = vec![holder_text];
        if with_extra && single {
            args.push(new_name.unwrap_or_else(TextComponent::empty));
        } else if with_extra {
            // `set` messages are `(holders/count, name)`
            args.push(new_name.unwrap_or_else(TextComponent::empty));
        }
        let key = if single { single_key } else { multi_key };
        context
            .source
            .send_feedback(TextComponent::translate_cross(key, key, args), true);
        Ok(holders.len() as i32)
    }
}

struct PlayersSetExecutor;

impl CommandExecutor for PlayersSetExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let holders = ScoreHolderArgumentType::get_score_holders(context, ARG_TARGETS)?;
        let objective_name = ObjectiveArgumentType::get(context, ARG_OBJECTIVE)?.to_string();
        let value = IntegerArgumentType::get(context, ARG_SCORE)?;

        let world = context.world().clone();
        let mut scoreboard = world
            .scoreboard
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);

        let display_name = bracket_obj(ObjectiveArgumentType::writable_objective_or_error(
            &scoreboard,
            &objective_name,
        )?);
        for holder in &holders {
            scoreboard.set_score_value_with_display_name(
                &world,
                holder.name.clone(),
                objective_name.clone(),
                value,
                holder.score_display_name.clone(),
            );
        }
        drop(scoreboard);

        // Java 26.3 uses the nonzero result count for `players set` feedback.
        let (holder_text, single) = holder_component(if value == 0 { &[] } else { &holders });
        let value_component = TextComponent::text(value.to_string());
        context.source.send_feedback(
            if single {
                TextComponent::translate_cross(
                    translation::java::COMMANDS_SCOREBOARD_PLAYERS_SET_SUCCESS_SINGLE,
                    translation::java::COMMANDS_SCOREBOARD_PLAYERS_SET_SUCCESS_SINGLE,
                    [display_name, holder_text, value_component],
                )
            } else {
                TextComponent::translate_cross(
                    translation::java::COMMANDS_SCOREBOARD_PLAYERS_SET_SUCCESS_MULTIPLE,
                    translation::java::COMMANDS_SCOREBOARD_PLAYERS_SET_SUCCESS_MULTIPLE,
                    [display_name, holder_text, value_component],
                )
            },
            true,
        );

        Ok((holders.len() as i32).wrapping_mul(value))
    }
}

struct PlayersGetExecutor;

impl CommandExecutor for PlayersGetExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let holder = ScoreHolderArgumentType::get_score_holder(context, ARG_TARGET)?;
        let objective_name = ObjectiveArgumentType::get(context, ARG_OBJECTIVE)?.to_string();

        let world = context.world().clone();
        let scoreboard = world
            .scoreboard
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);

        let (value, feedback) = Self::get(&scoreboard, holder, &objective_name)?;
        drop(scoreboard);
        context.source.send_feedback(feedback, false);
        Ok(value)
    }
}

impl PlayersGetExecutor {
    /// Reads an existing score and builds the non-broadcast query feedback.
    fn get(
        scoreboard: &Scoreboard,
        holder: ResolvedScoreHolder,
        objective_name: &str,
    ) -> Result<(i32, TextComponent), CommandSyntaxError> {
        let objective = ObjectiveArgumentType::objective_or_error(scoreboard, objective_name)?;
        let Some(value) = scoreboard.get_score_value(&holder.name, objective_name) else {
            return Err(NO_SCORE_ERROR.create_without_context(
                TextComponent::text(objective_name.to_string()),
                holder.display_name,
            ));
        };

        Ok((
            value,
            TextComponent::translate_cross(
                translation::java::COMMANDS_SCOREBOARD_PLAYERS_GET_SUCCESS,
                translation::java::COMMANDS_SCOREBOARD_PLAYERS_GET_SUCCESS,
                [
                    holder.display_name,
                    TextComponent::text(value.to_string()),
                    bracket_obj(objective),
                ],
            ),
        ))
    }
}

struct PlayersAddRemoveExecutor {
    remove: bool,
}

impl CommandExecutor for PlayersAddRemoveExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let holders = ScoreHolderArgumentType::get_score_holders(context, ARG_TARGETS)?;
        let objective_name = ObjectiveArgumentType::get(context, ARG_OBJECTIVE)?.to_string();
        let value = IntegerArgumentType::get(context, ARG_SCORE)?;
        let delta = if self.remove {
            value.wrapping_neg()
        } else {
            value
        };

        let world = context.world().clone();
        let mut scoreboard = world
            .scoreboard
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);

        let display_name = bracket_obj(ObjectiveArgumentType::writable_objective_or_error(
            &scoreboard,
            &objective_name,
        )?);
        let mut result: i32 = 0;
        for holder in &holders {
            result = result.wrapping_add(scoreboard.add_score_with_display_name(
                &world,
                holder.name.clone(),
                objective_name.clone(),
                delta,
                holder.score_display_name.clone(),
            ));
        }
        drop(scoreboard);

        let (single_key, multiple_key) = if self.remove {
            (
                translation::java::COMMANDS_SCOREBOARD_PLAYERS_REMOVE_SUCCESS_SINGLE,
                translation::java::COMMANDS_SCOREBOARD_PLAYERS_REMOVE_SUCCESS_MULTIPLE,
            )
        } else {
            (
                translation::java::COMMANDS_SCOREBOARD_PLAYERS_ADD_SUCCESS_SINGLE,
                translation::java::COMMANDS_SCOREBOARD_PLAYERS_ADD_SUCCESS_MULTIPLE,
            )
        };

        let (holder_text, single) = holder_component(&holders);
        let value_component = TextComponent::text(value.to_string());
        context.source.send_feedback(
            if single {
                TextComponent::translate_cross(
                    single_key,
                    single_key,
                    [
                        value_component,
                        display_name,
                        holder_text,
                        TextComponent::text(result.to_string()),
                    ],
                )
            } else {
                TextComponent::translate_cross(
                    multiple_key,
                    multiple_key,
                    [value_component, display_name, holder_text],
                )
            },
            true,
        );

        Ok(result)
    }
}

struct PlayersResetExecutor {
    has_objective: bool,
}

impl CommandExecutor for PlayersResetExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let holders = ScoreHolderArgumentType::get_score_holders(context, ARG_TARGETS)?;
        let world = context.world().clone();
        let mut scoreboard = world
            .scoreboard
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);

        if self.has_objective {
            let objective_name = ObjectiveArgumentType::get(context, ARG_OBJECTIVE)?.to_string();
            let display_name = bracket_obj(ObjectiveArgumentType::objective_or_error(
                &scoreboard,
                &objective_name,
            )?);
            for holder in &holders {
                scoreboard.remove_score(&world, &holder.name, &objective_name);
            }
            drop(scoreboard);
            let (holder_text, single) = holder_component(&holders);
            context.source.send_feedback(
                if single {
                    TextComponent::translate_cross(
                        translation::java::COMMANDS_SCOREBOARD_PLAYERS_RESET_SPECIFIC_SINGLE,
                        translation::java::COMMANDS_SCOREBOARD_PLAYERS_RESET_SPECIFIC_SINGLE,
                        [display_name, holder_text],
                    )
                } else {
                    TextComponent::translate_cross(
                        translation::java::COMMANDS_SCOREBOARD_PLAYERS_RESET_SPECIFIC_MULTIPLE,
                        translation::java::COMMANDS_SCOREBOARD_PLAYERS_RESET_SPECIFIC_MULTIPLE,
                        [display_name, holder_text],
                    )
                },
                true,
            );
        } else {
            for holder in &holders {
                scoreboard.reset_scores_for_entity(&world, &holder.name);
            }
            drop(scoreboard);
            let (holder_text, single) = holder_component(&holders);
            context.source.send_feedback(
                if single {
                    TextComponent::translate_cross(
                        translation::java::COMMANDS_SCOREBOARD_PLAYERS_RESET_ALL_SINGLE,
                        translation::java::COMMANDS_SCOREBOARD_PLAYERS_RESET_ALL_SINGLE,
                        [holder_text],
                    )
                } else {
                    TextComponent::translate_cross(
                        translation::java::COMMANDS_SCOREBOARD_PLAYERS_RESET_ALL_MULTIPLE,
                        translation::java::COMMANDS_SCOREBOARD_PLAYERS_RESET_ALL_MULTIPLE,
                        [holder_text],
                    )
                },
                true,
            );
        }

        Ok(holders.len() as i32)
    }
}

struct PlayersOperationExecutor;

impl CommandExecutor for PlayersOperationExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let holders = ScoreHolderArgumentType::get_score_holders(context, ARG_TARGETS)?;
        let objective_name = ObjectiveArgumentType::get(context, ARG_TARGET_OBJECTIVE)?.to_string();
        let operation = *context.get_argument::<ScoreboardOperation>(ARG_OPERATION)?;
        let sources = ScoreHolderArgumentType::get_score_holders(context, ARG_SOURCE_TARGETS)?;
        let source_objective =
            ObjectiveArgumentType::get(context, ARG_SOURCE_OBJECTIVE)?.to_string();

        let world = context.world().clone();
        let mut scoreboard = world
            .scoreboard
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);

        let display_name = bracket_obj(ObjectiveArgumentType::writable_objective_or_error(
            &scoreboard,
            &objective_name,
        )?);
        ObjectiveArgumentType::objective_or_error(&scoreboard, &source_objective)?;

        let result = Self::apply(
            &mut scoreboard,
            &world,
            &holders,
            &objective_name,
            operation,
            &sources,
            &source_objective,
        )?;
        drop(scoreboard);

        let (holder_text, single) = holder_component(&holders);
        let result_component = TextComponent::text(result.to_string());
        context.source.send_feedback(
            if single {
                TextComponent::translate_cross(
                    translation::java::COMMANDS_SCOREBOARD_PLAYERS_OPERATION_SUCCESS_SINGLE,
                    translation::java::COMMANDS_SCOREBOARD_PLAYERS_OPERATION_SUCCESS_SINGLE,
                    [display_name, holder_text, result_component],
                )
            } else {
                TextComponent::translate_cross(
                    translation::java::COMMANDS_SCOREBOARD_PLAYERS_OPERATION_SUCCESS_MULTIPLE,
                    translation::java::COMMANDS_SCOREBOARD_PLAYERS_OPERATION_SUCCESS_MULTIPLE,
                    [display_name, holder_text],
                )
            },
            true,
        );

        Ok(result)
    }
}

impl PlayersOperationExecutor {
    /// Applies each source sequentially and returns the sum of final target scores.
    fn apply(
        scoreboard: &mut Scoreboard,
        target: &impl ScoreboardTarget,
        holders: &[ResolvedScoreHolder],
        objective_name: &str,
        operation: ScoreboardOperation,
        sources: &[ResolvedScoreHolder],
        source_objective: &str,
    ) -> CommandExecutorResult {
        let mut result: i32 = 0;
        for holder in holders {
            if scoreboard
                .get_score_value(&holder.name, objective_name)
                .is_none()
            {
                scoreboard.set_score_value_with_display_name(
                    target,
                    holder.name.clone(),
                    objective_name,
                    0,
                    None,
                );
            }
            for source in sources {
                let source_value = scoreboard
                    .get_score_value(&source.name, source_objective)
                    .unwrap_or_else(|| {
                        scoreboard.set_score_value_with_display_name(
                            target,
                            source.name.clone(),
                            source_objective,
                            0,
                            None,
                        );
                        0
                    });
                let target_value = scoreboard
                    .get_score_value(&holder.name, objective_name)
                    .unwrap_or(0);
                if operation == ScoreboardOperation::Swap {
                    scoreboard.set_score_value_with_display_name(
                        target,
                        holder.name.clone(),
                        objective_name,
                        source_value,
                        holder.score_display_name.clone(),
                    );
                    scoreboard.set_score_value_with_display_name(
                        target,
                        source.name.clone(),
                        source_objective,
                        target_value,
                        source.score_display_name.clone(),
                    );
                } else {
                    let new_value = operation.apply(target_value, source_value)?;
                    scoreboard.set_score_value_with_display_name(
                        target,
                        holder.name.clone(),
                        objective_name,
                        new_value,
                        holder.score_display_name.clone(),
                    );
                }
            }
            // Vanilla counts each holder once, with the score left after all of
            // its source operations.
            result = result.wrapping_add(
                scoreboard
                    .get_score_value(&holder.name, objective_name)
                    .unwrap_or(0),
            );
        }
        Ok(result)
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "the scoreboard command tree mirrors the vanilla structure"
)]
pub fn register(dispatcher: &mut CommandDispatcher, registry: &PermissionRegistry) {
    registry.register_permission_or_panic(Permission::new(
        PERMISSION,
        DESCRIPTION,
        PermissionDefault::Op(PermissionLvl::Two),
    ));

    dispatcher.register(
        command("scoreboard", DESCRIPTION)
            .requires(PERMISSION)
            .then(
                literal("objectives")
                    .then(
                        literal("add").then(
                            argument(ARG_OBJECTIVE, StringArgumentType::SingleWord).then(
                                argument(
                                    ARG_CRITERION,
                                    ClientParsed::new(
                                        CheckedWordArgumentType {
                                            valid: criteria_is_valid,
                                            error: &ERROR_INVALID_CRITERIA,
                                            cursor_at_start: true,
                                        },
                                        JavaClientArgumentType::ObjectiveCriteria,
                                    ),
                                )
                                .suggests(CriteriaSuggestionProvider)
                                .executes(ObjectivesAddExecutor {
                                    has_display_name: false,
                                })
                                .then(
                                    argument(ARG_DISPLAY_NAME, ComponentArgumentType).executes(
                                        ObjectivesAddExecutor {
                                            has_display_name: true,
                                        },
                                    ),
                                ),
                            ),
                        ),
                    )
                    .then(
                        literal("remove").then(
                            argument(ARG_OBJECTIVE, ObjectiveArgumentType)
                                .executes(ObjectivesRemoveExecutor),
                        ),
                    )
                    .then(literal("list").executes(ObjectivesListExecutor))
                    .then(
                        literal("modify").then(
                            argument(ARG_OBJECTIVE, ObjectiveArgumentType)
                                .then(literal("displayname").then(
                                    argument(ARG_DISPLAY_NAME, ComponentArgumentType).executes(
                                        ObjectivesModifyExecutor(ModifyKind::DisplayName),
                                    ),
                                ))
                                .then(
                                    literal("rendertype")
                                        .then(literal("integer").executes(
                                            ObjectivesModifyExecutor(ModifyKind::RenderType(
                                                RenderType::Integer,
                                            )),
                                        ))
                                        .then(literal("hearts").executes(
                                            ObjectivesModifyExecutor(ModifyKind::RenderType(
                                                RenderType::Hearts,
                                            )),
                                        )),
                                )
                                .then(literal("displayautoupdate").then(
                                    argument(ARG_VALUE, BoolArgumentType).executes(
                                        ObjectivesModifyExecutor(ModifyKind::DisplayAutoUpdate),
                                    ),
                                ))
                                .then(
                                    literal("numberformat")
                                        .executes(ObjectivesModifyExecutor(
                                            ModifyKind::NumberFormatClear,
                                        ))
                                        .then(literal("blank").executes(ObjectivesModifyExecutor(
                                            ModifyKind::NumberFormatBlank,
                                        )))
                                        .then(literal("fixed").then(
                                            argument("contents", ComponentArgumentType).executes(
                                                ObjectivesModifyExecutor(
                                                    ModifyKind::NumberFormatFixed,
                                                ),
                                            ),
                                        ))
                                        .then(literal("styled").then(
                                            argument("style", StyleArgumentType).executes(
                                                ObjectivesModifyExecutor(
                                                    ModifyKind::NumberFormatStyled,
                                                ),
                                            ),
                                        )),
                                ),
                        ),
                    )
                    .then(
                        literal("setdisplay").then(
                            argument(
                                "slot",
                                ClientParsed::new(
                                    CheckedWordArgumentType {
                                        valid: |name| {
                                            DISPLAY_SLOTS.iter().any(|(slot, _)| *slot == name)
                                        },
                                        error: &ERROR_INVALID_DISPLAY_SLOT,
                                        cursor_at_start: false,
                                    },
                                    JavaClientArgumentType::ScoreboardSlot,
                                ),
                            )
                            .suggests(DisplaySlotSuggestionProvider)
                            .executes(ObjectivesSetDisplayExecutor {
                                has_objective: false,
                            })
                            .then(
                                argument(ARG_OBJECTIVE, ObjectiveArgumentType).executes(
                                    ObjectivesSetDisplayExecutor {
                                        has_objective: true,
                                    },
                                ),
                            ),
                        ),
                    ),
            )
            .then(
                literal("players")
                    .then(
                        literal("display")
                            .then(
                                literal("name").then(
                                    argument(ARG_TARGETS, ScoreHolderArgumentType::Multiple).then(
                                        argument(ARG_OBJECTIVE, ObjectiveArgumentType)
                                            .executes(PlayersDisplayExecutor(
                                                DisplayKind::NameClear,
                                            ))
                                            .then(
                                                argument("name", ComponentArgumentType).executes(
                                                    PlayersDisplayExecutor(DisplayKind::NameSet),
                                                ),
                                            ),
                                    ),
                                ),
                            )
                            .then(
                                literal("numberformat").then(
                                    argument(ARG_TARGETS, ScoreHolderArgumentType::Multiple).then(
                                        argument(ARG_OBJECTIVE, ObjectiveArgumentType)
                                            .executes(PlayersDisplayExecutor(
                                                DisplayKind::FormatClear,
                                            ))
                                            .then(literal("blank").executes(
                                                PlayersDisplayExecutor(DisplayKind::FormatBlank),
                                            ))
                                            .then(
                                                literal("fixed").then(
                                                    argument("contents", ComponentArgumentType)
                                                        .executes(PlayersDisplayExecutor(
                                                            DisplayKind::FormatFixed,
                                                        )),
                                                ),
                                            )
                                            .then(literal("styled").then(
                                                argument("style", StyleArgumentType).executes(
                                                    PlayersDisplayExecutor(
                                                        DisplayKind::FormatStyled,
                                                    ),
                                                ),
                                            )),
                                    ),
                                ),
                            ),
                    )
                    .then(
                        literal("list")
                            .executes(PlayersListExecutor { has_target: false })
                            .then(
                                argument(ARG_TARGET, ScoreHolderArgumentType::Single)
                                    .executes(PlayersListExecutor { has_target: true }),
                            ),
                    )
                    .then(
                        literal("set").then(
                            argument(ARG_TARGETS, ScoreHolderArgumentType::Multiple).then(
                                argument(ARG_OBJECTIVE, ObjectiveArgumentType).then(
                                    argument(ARG_SCORE, IntegerArgumentType::any())
                                        .executes(PlayersSetExecutor),
                                ),
                            ),
                        ),
                    )
                    .then(
                        literal("get").then(
                            argument(ARG_TARGET, ScoreHolderArgumentType::Single).then(
                                argument(ARG_OBJECTIVE, ObjectiveArgumentType)
                                    .executes(PlayersGetExecutor),
                            ),
                        ),
                    )
                    .then(
                        literal("add").then(
                            argument(ARG_TARGETS, ScoreHolderArgumentType::Multiple).then(
                                argument(ARG_OBJECTIVE, ObjectiveArgumentType).then(
                                    argument(ARG_SCORE, IntegerArgumentType::with_min(0))
                                        .executes(PlayersAddRemoveExecutor { remove: false }),
                                ),
                            ),
                        ),
                    )
                    .then(
                        literal("remove").then(
                            argument(ARG_TARGETS, ScoreHolderArgumentType::Multiple).then(
                                argument(ARG_OBJECTIVE, ObjectiveArgumentType).then(
                                    argument(ARG_SCORE, IntegerArgumentType::with_min(0))
                                        .executes(PlayersAddRemoveExecutor { remove: true }),
                                ),
                            ),
                        ),
                    )
                    .then(
                        literal("reset").then(
                            argument(ARG_TARGETS, ScoreHolderArgumentType::Multiple)
                                .executes(PlayersResetExecutor {
                                    has_objective: false,
                                })
                                .then(argument(ARG_OBJECTIVE, ObjectiveArgumentType).executes(
                                    PlayersResetExecutor {
                                        has_objective: true,
                                    },
                                )),
                        ),
                    )
                    .then(
                        literal("operation").then(
                            argument(ARG_TARGETS, ScoreHolderArgumentType::Multiple).then(
                                argument(ARG_TARGET_OBJECTIVE, ObjectiveArgumentType).then(
                                    argument(ARG_OPERATION, OperationArgumentType).then(
                                        argument(
                                            ARG_SOURCE_TARGETS,
                                            ScoreHolderArgumentType::Multiple,
                                        )
                                        .then(
                                            argument(ARG_SOURCE_OBJECTIVE, ObjectiveArgumentType)
                                                .executes(PlayersOperationExecutor),
                                        ),
                                    ),
                                ),
                            ),
                        ),
                    )
                    .then(
                        literal("enable").then(
                            argument(ARG_TARGETS, ScoreHolderArgumentType::Multiple).then(
                                argument(ARG_OBJECTIVE, ObjectiveArgumentType)
                                    .executes(PlayersEnableExecutor),
                            ),
                        ),
                    ),
            ),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::argument_types::objective::{
        OBJECTIVE_NOT_FOUND_ERROR, OBJECTIVE_READ_ONLY_ERROR,
    };
    use crate::world::scoreboard::NoTarget;

    #[test]
    fn single_holder_does_not_expand_wildcards() {
        use crate::command::CommandSource;
        use std::sync::Arc;

        let mut dispatcher = CommandDispatcher::new();
        register(&mut dispatcher, &PermissionRegistry::default());
        let source = Arc::new(CommandSource::dummy());
        let input = "scoreboard players get * test";
        let parsed = dispatcher.parse_input(input, &source);
        let context = parsed.context.build(input);
        let error = PlayersGetExecutor.execute(&context).unwrap_err();
        assert_eq!(
            serde_json::to_value(error.message).unwrap()["translate"],
            translation::java::ARGUMENT_SCOREHOLDER_EMPTY
        );
    }

    /// Plain text components serialise as bare strings, styled ones as objects.
    fn text_of(value: &serde_json::Value) -> &str {
        value
            .get("text")
            .and_then(serde_json::Value::as_str)
            .or_else(|| value.as_str())
            .unwrap_or_default()
    }

    fn holder(name: &str) -> ResolvedScoreHolder {
        ResolvedScoreHolder {
            name: name.to_string(),
            display_name: TextComponent::text(name.to_string()),
            score_display_name: None,
        }
    }

    fn scoreboard_with_objective(criterion: &str) -> Scoreboard {
        let mut scoreboard = Scoreboard::new();
        scoreboard.add_objective(
            &NoTarget,
            ScoreboardObjective::new(
                "test",
                TextComponent::text("Test"),
                RenderType::Integer,
                None,
                criterion,
            ),
        );
        scoreboard
    }

    #[test]
    fn get_returns_the_score_and_orders_feedback_arguments() {
        let mut scoreboard = scoreboard_with_objective("dummy");
        scoreboard.set_score_value(&NoTarget, "entity-uuid", "test", 7);
        let entity = || ResolvedScoreHolder {
            name: "entity-uuid".to_string(),
            display_name: TextComponent::text("Named Pig"),
            score_display_name: Some(TextComponent::text("Named Pig")),
        };

        let (value, feedback) = PlayersGetExecutor::get(&scoreboard, entity(), "test").unwrap();
        assert_eq!(value, 7);
        let feedback = serde_json::to_value(feedback).unwrap();
        assert_eq!(
            feedback["translate"],
            translation::java::COMMANDS_SCOREBOARD_PLAYERS_GET_SUCCESS
        );
        let with = feedback["with"].as_array().unwrap();
        assert_eq!(with.len(), 3);
        assert_eq!(text_of(&with[0]), "Named Pig");
        assert_eq!(text_of(&with[1]), "7");
        assert_eq!(with[2]["translate"], "chat.square_brackets");
        assert_eq!(text_of(&with[2]["with"][0]), "Test");

        scoreboard.remove_score(&NoTarget, "entity-uuid", "test");
        let error = PlayersGetExecutor::get(&scoreboard, entity(), "test").unwrap_err();
        assert!(error.is(&NO_SCORE_ERROR));
        let with = serde_json::to_value(error.message).unwrap()["with"].clone();
        assert_eq!(text_of(&with[0]), "test");
        assert_eq!(text_of(&with[1]), "Named Pig");
    }

    #[test]
    fn enable_counts_only_newly_unlocked_scores_and_preserves_values() {
        let mut scoreboard = scoreboard_with_objective("trigger");
        let mut enabled = ScoreboardScore::new("enabled", "test", VarInt(7), None, None);
        enabled.locked = false;
        scoreboard.update_score(&NoTarget, enabled);
        scoreboard.set_score_value(&NoTarget, "locked", "test", 5);
        let holders = [holder("enabled"), holder("locked"), holder("new")];

        let (count, feedback) =
            PlayersEnableExecutor::enable(&mut scoreboard, &NoTarget, &holders, "test").unwrap();
        assert_eq!(count, 2);
        let feedback = serde_json::to_value(feedback).unwrap();
        assert_eq!(
            feedback["translate"],
            translation::java::COMMANDS_SCOREBOARD_PLAYERS_ENABLE_SUCCESS_MULTIPLE
        );
        assert_eq!(text_of(&feedback["with"][1]), "2");
        for (name, value) in [("enabled", 7), ("locked", 5), ("new", 0)] {
            let score = scoreboard.get_score(name, "test").unwrap();
            assert_eq!(score.value.0, value);
            assert!(!score.locked);
        }
        let error = PlayersEnableExecutor::enable(&mut scoreboard, &NoTarget, &holders, "test")
            .unwrap_err();
        assert!(error.is(&FAILED_ENABLE_ERROR));

        scoreboard.set_score_value(&NoTarget, "only_new", "test", 9);
        let holders = [holder("enabled"), holder("locked"), holder("only_new")];
        let (count, feedback) =
            PlayersEnableExecutor::enable(&mut scoreboard, &NoTarget, &holders, "test").unwrap();
        assert_eq!(count, 1);
        let feedback = serde_json::to_value(feedback).unwrap();
        assert_eq!(
            feedback["translate"],
            translation::java::COMMANDS_SCOREBOARD_PLAYERS_ENABLE_SUCCESS_SINGLE
        );
        assert_eq!(text_of(&feedback["with"][1]), "only_new");
    }

    #[test]
    fn operations_track_missing_sources_and_propagate_zero_divisor_errors() {
        for operation in [
            ScoreboardOperation::Assign,
            ScoreboardOperation::Divide,
            ScoreboardOperation::Modulo,
        ] {
            let mut scoreboard = scoreboard_with_objective("dummy");
            scoreboard.set_score_value(&NoTarget, "target", "test", 7);
            let result = PlayersOperationExecutor::apply(
                &mut scoreboard,
                &NoTarget,
                &[holder("target")],
                "test",
                operation,
                &[holder("source")],
                "test",
            );
            assert_eq!(scoreboard.get_score_value("source", "test"), Some(0));
            if operation == ScoreboardOperation::Assign {
                assert_eq!(result.unwrap(), 0);
                assert_eq!(scoreboard.get_score_value("target", "test"), Some(0));
            } else {
                let error = result.unwrap_err();
                assert_eq!(
                    serde_json::to_value(error.message).unwrap()["translate"],
                    translation::java::ARGUMENTS_OPERATION_DIV0
                );
                assert_eq!(scoreboard.get_score_value("target", "test"), Some(7));
            }
        }
    }

    #[test]
    fn operation_reads_do_not_apply_auto_display_until_a_score_is_set() {
        let holder_with_display = |name: &str| ResolvedScoreHolder {
            name: name.to_string(),
            display_name: TextComponent::text(name.to_owned()),
            score_display_name: Some(TextComponent::text(format!("Display {name}"))),
        };

        let mut scoreboard = scoreboard_with_objective("dummy");
        let mut objective = scoreboard.get_objective("test").unwrap().clone();
        objective.display_auto_update = true;
        scoreboard.update_objective(&NoTarget, objective);
        PlayersOperationExecutor::apply(
            &mut scoreboard,
            &NoTarget,
            &[holder_with_display("target")],
            "test",
            ScoreboardOperation::Assign,
            &[holder_with_display("source")],
            "test",
        )
        .unwrap();
        assert_eq!(
            scoreboard.get_score("source", "test").unwrap().display_name,
            None
        );
        assert_eq!(
            scoreboard.get_score("target", "test").unwrap().display_name,
            Some(TextComponent::text("Display target"))
        );

        let mut scoreboard = scoreboard_with_objective("dummy");
        let mut objective = scoreboard.get_objective("test").unwrap().clone();
        objective.display_auto_update = true;
        scoreboard.update_objective(&NoTarget, objective);
        let error = PlayersOperationExecutor::apply(
            &mut scoreboard,
            &NoTarget,
            &[holder_with_display("target")],
            "test",
            ScoreboardOperation::Divide,
            &[holder_with_display("zero")],
            "test",
        )
        .unwrap_err();
        assert_eq!(
            serde_json::to_value(error.message).unwrap()["translate"],
            translation::java::ARGUMENTS_OPERATION_DIV0
        );
        assert_eq!(
            scoreboard.get_score("target", "test").unwrap().display_name,
            None
        );
        assert_eq!(
            scoreboard.get_score("zero", "test").unwrap().display_name,
            None
        );
    }

    #[test]
    fn operations_sum_only_final_target_values_and_swap_sequentially() {
        let mut scoreboard = scoreboard_with_objective("dummy");
        for (name, value) in [("a", 1), ("b", 4), ("source1", 2), ("source2", 3)] {
            scoreboard.set_score_value(&NoTarget, name, "test", value);
        }
        let targets = [holder("a"), holder("b")];
        let result = PlayersOperationExecutor::apply(
            &mut scoreboard,
            &NoTarget,
            &targets,
            "test",
            ScoreboardOperation::Plus,
            &[holder("source1"), holder("source2")],
            "test",
        )
        .unwrap();
        assert_eq!(result, 15);
        assert_eq!(scoreboard.get_score_value("a", "test"), Some(6));
        assert_eq!(scoreboard.get_score_value("b", "test"), Some(9));

        let result = PlayersOperationExecutor::apply(
            &mut scoreboard,
            &NoTarget,
            &targets,
            "test",
            ScoreboardOperation::Swap,
            &[holder("source1")],
            "test",
        )
        .unwrap();
        assert_eq!(result, 8);
        assert_eq!(scoreboard.get_score_value("a", "test"), Some(2));
        assert_eq!(scoreboard.get_score_value("b", "test"), Some(6));
        assert_eq!(scoreboard.get_score_value("source1", "test"), Some(9));
    }

    #[test]
    fn holder_component_uses_the_name_for_one_and_a_count_for_many() {
        let one = vec![ResolvedScoreHolder {
            name: "entity-uuid".to_string(),
            display_name: TextComponent::text("Named Pig"),
            score_display_name: Some(TextComponent::text("Named Pig")),
        }];
        let (holder_text, single) = holder_component(&one);
        assert!(single);
        assert_eq!(holder_text.to_pretty_console(), "Named Pig");

        let mut many = one;
        many.push(ResolvedScoreHolder {
            name: "Coal".to_string(),
            display_name: TextComponent::text("Coal"),
            score_display_name: None,
        });
        let (holder_text, single) = holder_component(&many);
        assert!(!single);
        assert!(holder_text.to_pretty_console().contains('2'));
    }

    #[test]
    fn only_live_attribute_criteria_are_read_only() {
        let mut scoreboard = Scoreboard::new();
        for (criterion, writable) in [
            ("dummy", true),
            ("trigger", true),
            ("deathCount", true),
            ("playerKillCount", true),
            ("totalKillCount", true),
            ("teamkill.red", true),
            ("killedByTeam.blue", true),
            ("minecraft.mined:minecraft.stone", true),
            ("minecraft.custom:minecraft.jump", true),
            ("health", false),
            ("food", false),
            ("air", false),
            ("armor", false),
            ("xp", false),
            ("level", false),
        ] {
            scoreboard.add_objective(
                &NoTarget,
                ScoreboardObjective::new(
                    "test",
                    TextComponent::text("Test"),
                    RenderType::Integer,
                    None,
                    criterion,
                ),
            );
            let result = ObjectiveArgumentType::writable_objective_or_error(&scoreboard, "test");
            assert_eq!(result.is_ok(), writable, "{criterion}");
            if let Err(error) = result {
                assert!(error.is(&OBJECTIVE_READ_ONLY_ERROR));
                assert_eq!(
                    error.message.to_pretty_console(),
                    "Scoreboard objective 'test' is read-only"
                );
            }
            scoreboard.remove_objective(&NoTarget, "test");
        }
        let error = ObjectiveArgumentType::objective_or_error(&scoreboard, "missing").unwrap_err();
        assert!(error.is(&OBJECTIVE_NOT_FOUND_ERROR));
        assert_eq!(
            serde_json::to_value(&error.message).unwrap()["translate"],
            translation::java::ARGUMENTS_OBJECTIVE_NOTFOUND
        );
    }

    #[test]
    fn get_requires_a_single_holder_in_the_command_tree() {
        use crate::command::CommandSource;
        use std::sync::Arc;

        let mut dispatcher = CommandDispatcher::new();
        register(&mut dispatcher, &PermissionRegistry::default());
        let source = Arc::new(CommandSource::dummy());
        for input in [
            "scoreboard players get #temp test",
            "scoreboard players get @s test",
            "scoreboard players get @e[limit=1] test",
            "scoreboard players set $x test 4",
            "scoreboard players set @a test 4",
        ] {
            let result = dispatcher.parse_input(input, &source);
            assert!(result.errors.is_empty(), "{input}: {:?}", result.errors);
            assert_eq!(result.reader.remaining_length(), 0, "{input}");
        }
        for input in [
            "scoreboard players get @a test",
            "scoreboard players get @e test",
        ] {
            let result = dispatcher.parse_input(input, &source);
            assert!(!result.errors.is_empty(), "{input}");
        }
    }

    #[test]
    fn holder_suggestions_include_selectors_and_selector_options() {
        use crate::command::CommandSource;
        use std::sync::Arc;

        let mut dispatcher = CommandDispatcher::new();
        register(&mut dispatcher, &PermissionRegistry::default());
        let source = Arc::new(CommandSource::dummy());
        for (input, expected) in [
            ("scoreboard players set @", "@a"),
            ("scoreboard players set @", "@s"),
            ("scoreboard players set @e[", "type="),
        ] {
            let parsed = dispatcher.parse_input(input, &source);
            let suggestions = dispatcher.get_completion_suggestions_at_end(parsed);
            assert!(
                suggestions
                    .suggestions
                    .iter()
                    .any(|suggestion| { suggestion.text.cached_text() == expected }),
                "{input}: {suggestions:?}"
            );
        }
    }
}
