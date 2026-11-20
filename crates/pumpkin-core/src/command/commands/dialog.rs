use crate::command::argument_builder::{ArgumentBuilder, argument, command, literal};
use crate::command::argument_types::dialog::{DialogArg, DialogArgumentType};
use crate::command::argument_types::entity::EntityArgumentType;
use crate::command::context::command_context::CommandContext;
use crate::command::errors::error_types::LiteralCommandErrorType;
use crate::command::node::dispatcher::CommandDispatcher;
use crate::command::node::{CommandExecutor, CommandExecutorResult};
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

struct DialogClearExecutor;

impl CommandExecutor for DialogClearExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let targets = EntityArgumentType::get_players(context, ARG_TARGETS)?;

        let count = targets.len();
        let packet = CPlayClearDialog::new();
        for player in &targets {
            player.try_send_client_packet(&packet);
        }

        let msg = if count == 1 {
            TextComponent::text(format!(
                "Cleared dialog for {}",
                targets[0].gameprofile.name
            ))
        } else {
            TextComponent::text(format!("Cleared dialogs for {count} players"))
        };
        context.source.send_feedback(msg, true);

        Ok(count as i32)
    }
}

static REGISTRY_ERROR: LiteralCommandErrorType = LiteralCommandErrorType::new(
    "Registry-defined dialogs are not yet supported. Please specify the dialog inline using SNBT.",
);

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
    use pumpkin_nbt::tag::NbtTag;
    let kind = compound.get_string("type").map(str::to_owned);
    match kind.as_deref() {
        Some("minecraft:multi_action" | "minecraft:server_links" | "minecraft:dialog_list") => {
            if compound.get("columns").is_some_and(|t| tag_is(t, 2.0)) {
                compound.child_tags.remove("columns");
            }
        }
        Some(
            "minecraft:text" | "minecraft:number_range" | "minecraft:single_option"
            | "minecraft:plain_message",
        ) => {
            if compound.get("width").is_some_and(|t| tag_is(t, 200.0)) {
                compound.child_tags.remove("width");
            }
        }
        _ => {}
    }
    if compound.get_string("id").is_some() && compound.get("count").is_some_and(|t| tag_is(t, 1.0)) {
        compound.child_tags.remove("count");
    }
    for tag in compound.child_tags.values_mut() {
        match tag {
            NbtTag::Compound(c) => drop_default_fields(c),
            NbtTag::List(list) => {
                for item in list {
                    if let NbtTag::Compound(c) = item {
                        drop_default_fields(c);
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
                let count = targets.len();
                let mut compound = compound.clone();
                drop_default_fields(&mut compound);
                let dialog_nbt = DialogNBT::from_nbt(&compound);
                let packet = CPlayShowDialog::new(IdOr::Value(dialog_nbt));

                for player in &targets {
                    player.try_send_client_packet(&packet);
                }

                let msg = if count == 1 {
                    TextComponent::text(format!("Showed dialog to {}", targets[0].gameprofile.name))
                } else {
                    TextComponent::text(format!("Showed dialog to {count} players"))
                };
                context.source.send_feedback(msg, true);

                Ok(count as i32)
            }
            DialogArg::Id(_id) => Err(REGISTRY_ERROR.create_without_context()),
        }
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
