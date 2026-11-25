use pumpkin_data::translation;
use pumpkin_util::PermissionLvl;
use pumpkin_util::permission::{Permission, PermissionDefault, PermissionRegistry};
use pumpkin_util::text::TextComponent;
use pumpkin_util::text::click::ClickEvent;
use pumpkin_util::text::hover::HoverEvent;
use std::borrow::Cow;
use crate::entity::EntityBase;

use crate::command::argument_builder::{ArgumentBuilder, argument, command, literal};
use crate::command::argument_types::entity::EntityArgumentType;
use crate::command::argument_types::hex_color::HexColorArgumentType;
use crate::command::argument_types::identifier::IdentifierArgumentType;
use crate::command::argument_types::team_color::TeamColorArgumentType;
use crate::command::context::command_context::CommandContext;
use crate::command::node::dispatcher::CommandDispatcher;
use crate::command::node::{CommandExecutor, CommandExecutorResult};

const DESCRIPTION: &str = "List or modify waypoints.";
const PERMISSION: &str = "minecraft:command.waypoint";

struct ListExecutor;

impl CommandExecutor for ListExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let world = context.source.world();
        let dimension = world.dimension.minecraft_name.to_string();
        let players = world.players.load();
        let transmitters: Vec<_> = players
            .iter()
            .filter(|p| crate::world::waypoint::is_transmitting(p))
            .collect();

        if transmitters.is_empty() {
            context.source.send_feedback(
                pumpkin_macros::translate_cross!(
                    translation::java::COMMANDS_WAYPOINT_LIST_EMPTY,
                    translation::java::COMMANDS_WAYPOINT_LIST_EMPTY,
                    TextComponent::text(dimension)
                ),
                false,
            );
            return Ok(0);
        }

        // vanilla `listWaypoints`: each transmitter's feedback name, with a click-to-suggest teleport and its icon colour
        let names: Vec<TextComponent> = transmitters
            .iter()
            .map(|p| {
                let pos = p.living_entity.entity.block_pos.load();
                let rgb = crate::world::waypoint::icon_color(p.gameprofile.id);
                p.get_display_name()
                    .click_event(ClickEvent::SuggestCommand {
                        command: Cow::from(format!(
                            "/execute in {dimension} run tp @s {} {} {}",
                            pos.0.x, pos.0.y, pos.0.z
                        )),
                    })
                    .hover_event(HoverEvent::show_text(TextComponent::translate_cross(
                        translation::java::CHAT_COORDINATES_TOOLTIP,
                        translation::java::CHAT_COORDINATES_TOOLTIP,
                        [],
                    )))
                    .color_rgb(pumpkin_util::text::color::RGBColor::new(
                        ((rgb >> 16) & 0xFF) as u8,
                        ((rgb >> 8) & 0xFF) as u8,
                        (rgb & 0xFF) as u8,
                    ))
            })
            .collect();
        let count = i32::try_from(names.len()).unwrap_or(i32::MAX);
        context.source.send_feedback(
            pumpkin_macros::translate_cross!(
                translation::java::COMMANDS_WAYPOINT_LIST_SUCCESS,
                translation::java::COMMANDS_WAYPOINT_LIST_SUCCESS,
                TextComponent::text(count.to_string()),
                TextComponent::text(dimension),
                TextComponent::join_with_comma(names)
            ),
            false,
        );
        Ok(count)
    }
}

enum ColorAction {
    Named,
    Hex,
    Reset,
}

struct ColorExecutor(ColorAction);

impl CommandExecutor for ColorExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let waypoint_entity = EntityArgumentType::get_entity(context, "waypoint")?;
        let entity = waypoint_entity.get_entity();
        let uuid = entity.entity_uuid;

        let color_val = match self.0 {
            ColorAction::Named => {
                let color = TeamColorArgumentType::get(context, "color")?;
                let rgb = color.to_rgb();
                Some(i32::from_be_bytes([0, rgb.red, rgb.green, rgb.blue]))
            }
            ColorAction::Hex => {
                let rgb = HexColorArgumentType::get(context, "color")?;
                Some(i32::from_be_bytes([0, rgb.red, rgb.green, rgb.blue]))
            }
            ColorAction::Reset => None,
        };

        crate::world::waypoint::set_icon(uuid, None, Some(color_val));
        entity.world.load().remake_waypoint_connections(uuid);

        match self.0 {
            ColorAction::Named => {
                let color = TeamColorArgumentType::get(context, "color")?;
                context.source.send_feedback(
                    pumpkin_macros::translate_cross!(
                        translation::java::COMMANDS_WAYPOINT_MODIFY_COLOR,
                        translation::java::COMMANDS_WAYPOINT_MODIFY_COLOR,
                        TextComponent::text(color.name()).color_named(color)
                    ),
                    true,
                );
            }
            ColorAction::Hex => {
                let rgb = HexColorArgumentType::get(context, "color")?;
                let hex_str = format!("{:02X}{:02X}{:02X}", rgb.red, rgb.green, rgb.blue);
                context.source.send_feedback(
                    pumpkin_macros::translate_cross!(
                        translation::java::COMMANDS_WAYPOINT_MODIFY_COLOR,
                        translation::java::COMMANDS_WAYPOINT_MODIFY_COLOR,
                        TextComponent::text(hex_str)
                    ),
                    true,
                );
            }
            ColorAction::Reset => {
                context.source.send_feedback(
                    pumpkin_macros::translate_cross!(
                        translation::java::COMMANDS_WAYPOINT_MODIFY_COLOR_RESET,
                        translation::java::COMMANDS_WAYPOINT_MODIFY_COLOR_RESET
                    ),
                    true,
                );
            }
        }

        Ok(0)
    }
}

enum StyleAction {
    Set,
    Reset,
}

struct StyleExecutor(StyleAction);

impl CommandExecutor for StyleExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let waypoint_entity = EntityArgumentType::get_entity(context, "waypoint")?;
        let entity = waypoint_entity.get_entity();
        let uuid = entity.entity_uuid;

        let style_owned = match self.0 {
            StyleAction::Set => {
                let style = IdentifierArgumentType::get(context, "style")?;
                Some(style.to_string())
            }
            StyleAction::Reset => None,
        };

        crate::world::waypoint::set_icon(uuid, Some(style_owned), None);
        entity.world.load().remake_waypoint_connections(uuid);

        context.source.send_feedback(
            pumpkin_macros::translate_cross!(
                translation::java::COMMANDS_WAYPOINT_MODIFY_STYLE,
                translation::java::COMMANDS_WAYPOINT_MODIFY_STYLE
            ),
            true,
        );

        Ok(0)
    }
}

pub fn register(dispatcher: &mut CommandDispatcher, registry: &PermissionRegistry) {
    registry.register_permission_or_panic(Permission::new(
        PERMISSION,
        DESCRIPTION,
        PermissionDefault::Op(PermissionLvl::Two),
    ));

    let color_node = literal("color")
        .then(argument("color", TeamColorArgumentType).executes(ColorExecutor(ColorAction::Named)))
        .then(literal("hex").then(
            argument("color", HexColorArgumentType).executes(ColorExecutor(ColorAction::Hex)),
        ))
        .then(literal("reset").executes(ColorExecutor(ColorAction::Reset)));

    let style_node = literal("style")
        .then(literal("reset").executes(StyleExecutor(StyleAction::Reset)))
        .then(literal("set").then(
            argument("style", IdentifierArgumentType).executes(StyleExecutor(StyleAction::Set)),
        ));

    let modify_node = literal("modify").then(
        argument("waypoint", EntityArgumentType::Entity)
            .then(color_node)
            .then(style_node),
    );

    dispatcher.register(
        command("waypoint", DESCRIPTION)
            .requires(PERMISSION)
            .then(literal("list").executes(ListExecutor))
            .then(modify_node),
    );
}
