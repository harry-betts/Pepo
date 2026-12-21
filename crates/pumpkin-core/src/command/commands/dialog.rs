use std::sync::Arc;

use crate::command::argument_builder::{ArgumentBuilder, argument, command, literal};
use crate::command::argument_types::dialog::{DialogArg, DialogArgumentType};
use crate::command::argument_types::entity::EntityArgumentType;
use crate::command::context::command_context::CommandContext;
use crate::command::errors::error_types::LiteralCommandErrorType;
use crate::command::node::dispatcher::CommandDispatcher;
use crate::command::node::{CommandExecutor, CommandExecutorResult};
use crate::entity::EntityBase;
use crate::entity::player::Player;
use pumpkin_data::translation;
use pumpkin_protocol::IdOr;
use pumpkin_protocol::java::client::dialog::DialogNBT;
use pumpkin_protocol::java::client::play::{CPlayClearDialog, CPlayShowDialog};
use pumpkin_util::PermissionLvl;
use pumpkin_util::permission::{Permission, PermissionDefault, PermissionRegistry};
use pumpkin_util::text::TextComponent;

const DESCRIPTION: &str = "Manages player dialog screens.";
const PERMISSION: &str = "minecraft:command.dialog";

const ARG_TARGETS: &str = "targets";
const ARG_DIALOG: &str = "dialog";

/// Vanilla `DialogCommand` feedback (`CommandResponseTracker` over every target).
fn send_feedback(
    context: &CommandContext,
    targets: &[Arc<Player>],
    single_key: &'static str,
    multiple_key: &'static str,
) {
    let (key, subject) = match targets {
        [player] => (single_key, player.get_display_name()),
        _ => (multiple_key, TextComponent::text(targets.len().to_string())),
    };
    context
        .source
        .send_feedback(TextComponent::translate_cross(key, key, [subject]), true);
}

struct DialogClearExecutor;

impl CommandExecutor for DialogClearExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let targets = EntityArgumentType::get_players(context, ARG_TARGETS)?;

        let packet = CPlayClearDialog::new();
        for player in &targets {
            player.try_send_client_packet(&packet);
        }

        send_feedback(
            context,
            &targets,
            translation::java::COMMANDS_DIALOG_CLEAR_SINGLE,
            translation::java::COMMANDS_DIALOG_CLEAR_MULTIPLE,
        );

        Ok(targets.len() as i32)
    }
}

static REGISTRY_ERROR: LiteralCommandErrorType =
    LiteralCommandErrorType::new("The dialog is missing from the dialog registry");

fn tag_is(tag: &pumpkin_nbt::tag::NbtTag, value: f64) -> bool {
    use pumpkin_nbt::tag::NbtTag;
    match tag {
        NbtTag::Byte(v) => f64::from(*v) == value,
        NbtTag::Short(v) => f64::from(*v) == value,
        NbtTag::Int(v) => f64::from(*v) == value,
        NbtTag::Long(v) => *v as f64 == value,
        NbtTag::Float(v) => f64::from(*v) == value,
        NbtTag::Double(v) => *v == value,
        _ => false,
    }
}

/// Vanilla re-encodes a dialog through its codec before sending it, which drops every field that equals its default
/// (`columns` 2, input and message `width` 200, an item stack `count` of 1). Do the same so the bytes agree.
fn drop_default_fields(compound: &mut pumpkin_nbt::compound::NbtCompound) {
    drop_default_fields_in(compound, false);
}

/// `option_entry`: an entry of a `single_option` input's `options`, whose `id` is a plain string (`SingleOptionInput.Entry`),
/// not a registry key: the codec keeps it as written.
fn drop_default_fields_in(compound: &mut pumpkin_nbt::compound::NbtCompound, option_entry: bool) {
    use pumpkin_nbt::tag::NbtTag;
    // The codec writes every registry key (`type`, an item or action `id`) with its namespace, so a bare `run_command` becomes
    // `minecraft:run_command` on the wire.
    let keys: &[&str] = if option_entry {
        &["type"]
    } else {
        &["type", "id"]
    };
    for &key in keys {
        if let Some(value) = compound.get_string(key)
            && !value.is_empty()
            && !value.contains(':')
            && value.bytes().all(|b| {
                b.is_ascii_lowercase()
                    || b.is_ascii_digit()
                    || matches!(b, b'_' | b'-' | b'.' | b'/')
            })
        {
            let namespaced = format!("minecraft:{value}");
            compound.put_string(key, namespaced);
        }
    }
    let kind = compound.get_string("type").map(str::to_owned);
    match kind.as_deref() {
        Some("minecraft:multi_action" | "minecraft:server_links" | "minecraft:dialog_list") => {
            if compound.get("columns").is_some_and(|t| tag_is(t, 2.0)) {
                compound.child_tags.remove("columns");
            }
        }
        Some(
            "minecraft:text"
            | "minecraft:number_range"
            | "minecraft:single_option"
            | "minecraft:plain_message",
        ) if compound.get("width").is_some_and(|t| tag_is(t, 200.0)) => {
            compound.child_tags.remove("width");
        }
        _ => {}
    }
    if compound.get_string("id").is_some() && compound.get("count").is_some_and(|t| tag_is(t, 1.0))
    {
        compound.child_tags.remove("count");
    }
    let single_option = kind.as_deref() == Some("minecraft:single_option");
    for (key, tag) in &mut compound.child_tags {
        match tag {
            NbtTag::Compound(c) => drop_default_fields_in(c, false),
            NbtTag::List(list) => {
                let entries = single_option && &**key == "options";
                for item in list {
                    if let NbtTag::Compound(c) = item {
                        drop_default_fields_in(c, entries);
                    }
                }
            }
            _ => {}
        }
    }
}

struct DialogShowExecutor;

impl CommandExecutor for DialogShowExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let targets = EntityArgumentType::get_players(context, ARG_TARGETS)?;
        let dialog_arg = DialogArgumentType::get(context, ARG_DIALOG)?;

        match dialog_arg {
            DialogArg::Nbt(compound) => {
                let mut compound = compound.clone();
                drop_default_fields(&mut compound);
                let dialog_nbt = DialogNBT::from_nbt(&compound);
                let packet = CPlayShowDialog::new(IdOr::Value(dialog_nbt));

                for player in &targets {
                    player.try_send_client_packet(&packet);
                }
            }
            DialogArg::Id(id) => {
                // A registry dialog is sent as a holder reference to its synced registry entry.
                let raw_id = context
                    .source
                    .server
                    .as_ref()
                    .and_then(|server| {
                        server
                            .datapack_manager
                            .dynamic_registry_manager
                            .get_raw_id("minecraft:dialog", &id.to_string())
                    })
                    .and_then(|raw_id| u16::try_from(raw_id).ok())
                    .ok_or_else(|| REGISTRY_ERROR.create_without_context())?;
                let packet = CPlayShowDialog::new(IdOr::Id(raw_id));

                for player in &targets {
                    player.try_send_client_packet(&packet);
                }
            }
        }

        send_feedback(
            context,
            &targets,
            translation::java::COMMANDS_DIALOG_SHOW_SINGLE,
            translation::java::COMMANDS_DIALOG_SHOW_MULTIPLE,
        );

        Ok(targets.len() as i32)
    }
}

pub fn register(dispatcher: &mut CommandDispatcher, registry: &PermissionRegistry) {
    registry.register_permission_or_panic(Permission::new(
        PERMISSION,
        DESCRIPTION,
        PermissionDefault::Op(PermissionLvl::Two),
    ));

    dispatcher.register(
        command("dialog", DESCRIPTION)
            .requires(PERMISSION)
            .then(literal("clear").then(
                argument(ARG_TARGETS, EntityArgumentType::Players).executes(DialogClearExecutor),
            ))
            .then(
                literal("show").then(
                    argument(ARG_TARGETS, EntityArgumentType::Players).then(
                        argument(ARG_DIALOG, DialogArgumentType).executes(DialogShowExecutor),
                    ),
                ),
            ),
    );
}
