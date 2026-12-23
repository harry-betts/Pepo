use pumpkin_data::data_component_impl::Rarity;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::sound::{Sound, SoundCategory};
use pumpkin_util::PermissionLvl;
use pumpkin_util::permission::{Permission, PermissionDefault, PermissionRegistry};
use pumpkin_util::text::TextComponent;
use pumpkin_util::text::color::NamedColor;
use pumpkin_util::text::hover::HoverEvent;

use crate::command::argument_builder::{ArgumentBuilder, argument, command};
use crate::command::argument_types::core::integer::IntegerArgumentType;
use crate::command::argument_types::entity::EntityArgumentType;
use crate::command::argument_types::item::ItemStackArgumentType;
use crate::command::context::command_context::CommandContext;
use crate::command::errors::command_syntax_error::CommandSyntaxError;
use crate::command::errors::error_types::CommandErrorType;
use crate::command::node::dispatcher::CommandDispatcher;
use crate::command::node::{CommandExecutor, CommandExecutorResult};
use crate::entity::EntityBase;

const DESCRIPTION: &str = "Give items to player(s).";
const PERMISSION: &str = "minecraft:command.give";

const ERROR_TOO_MANY_ITEMS: CommandErrorType<2> = CommandErrorType::new(
    pumpkin_data::translation::java::COMMANDS_GIVE_FAILED_TOOMANYITEMS,
    pumpkin_data::translation::java::COMMANDS_GIVE_FAILED_TOOMANYITEMS,
);

const ERROR_MALFORMED_ITEM: CommandErrorType<1> = CommandErrorType::new(
    pumpkin_data::translation::java::ARGUMENTS_ITEM_MALFORMED,
    pumpkin_data::translation::java::ARGUMENTS_ITEM_MALFORMED,
);

/// Vanilla `ItemInput.createItemStack` -> `ItemStack.validateStrict`: an item that takes damage cannot also stack.
pub fn check_item_argument(stack: &ItemStack) -> Result<(), CommandSyntaxError> {
    if stack.get_max_damage().is_some() && stack.get_max_stack_size() > 1 {
        return Err(
            ERROR_MALFORMED_ITEM.create_without_context(TextComponent::text(
                "Item cannot be both damageable and stackable",
            )),
        );
    }
    Ok(())
}

/// Vanilla `ItemStack.getDisplayName`: `[name]` as `chat.square_brackets` in the rarity colour
/// with a `show_item` hover (`ItemStackTemplate`: `count` omitted when it is 1).
pub fn item_display_name(stack: &ItemStack) -> TextComponent {
    let rarity_color = match stack.get_rarity() {
        Rarity::Common => NamedColor::White,
        Rarity::Uncommon => NamedColor::Yellow,
        Rarity::Rare => NamedColor::Aqua,
        Rarity::Epic => NamedColor::LightPurple,
    };
    TextComponent::text("")
        .add_child(stack.item.translated_name())
        .wrap_in_square_brackets()
        .color_named(rarity_color)
        .hover_event(HoverEvent::ShowItem {
            id: format!("minecraft:{}", stack.item.registry_key).into(),
            count: (stack.item_count != 1).then(|| i32::from(stack.item_count)),
            components: None,
        })
}

struct GiveExecutor {
    has_count: bool,
}

impl CommandExecutor for GiveExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let targets = EntityArgumentType::get_players(context, "targets")?;
        let parsed_stack = ItemStackArgumentType::get(context, "item")?;
        check_item_argument(&parsed_stack)?;

        let item_count = if self.has_count {
            IntegerArgumentType::get(context, "count")?
        } else {
            1
        };

        // Vanilla `GiveCommand`: at most 100 stacks per player.
        let max_stack = i32::from(parsed_stack.get_max_stack_size());
        let max_count = max_stack * 100;
        if item_count > max_count {
            return Err(ERROR_TOO_MANY_ITEMS.create_without_context(
                TextComponent::text(max_count.to_string()),
                item_display_name(&parsed_stack),
            ));
        }

        for target in &targets {
            let mut remaining = item_count;

            while remaining > 0 {
                let take = remaining.min(max_stack);
                let mut stack = parsed_stack.clone();
                stack.item_count = take as u8;
                if target.inventory().insert_stack_anywhere(&mut stack) && stack.is_empty() {
                    let entity = target.get_entity();
                    entity.world.load().play_sound_fine(
                        Sound::EntityItemPickup,
                        SoundCategory::Players,
                        &entity.pos.load(),
                        0.2,
                        ((rand::random::<f32>() - rand::random::<f32>()) * 0.7 + 1.0) * 2.0,
                    );
                } else if !stack.is_empty() {
                    // The overflow can be picked up at once, only by its target, and does not
                    // count as a drop.
                    target
                        .throw_item(stack, 0)
                        .set_target(Some(target.gameprofile.id));
                }
                remaining -= take;
            }
        }

        let item_display_name = item_display_name(&parsed_stack);
        let msg = if targets.len() == 1 {
            TextComponent::translate_cross(
                pumpkin_data::translation::java::COMMANDS_GIVE_SUCCESS_SINGLE,
                pumpkin_data::translation::bedrock::COMMANDS_GIVE_SUCCESS,
                [
                    TextComponent::text(item_count.to_string()),
                    item_display_name,
                    targets[0].as_ref().get_display_name(),
                ],
            )
        } else {
            TextComponent::translate_cross(
                pumpkin_data::translation::java::COMMANDS_GIVE_SUCCESS_MULTIPLE,
                pumpkin_data::translation::bedrock::COMMANDS_GIVE_SUCCESS,
                [
                    TextComponent::text(item_count.to_string()),
                    item_display_name,
                    TextComponent::text(targets.len().to_string()),
                ],
            )
        };
        context.source.send_feedback(msg, true);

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
        command("give", DESCRIPTION).requires(PERMISSION).then(
            argument("targets", EntityArgumentType::Players).then(
                argument("item", ItemStackArgumentType)
                    .executes(GiveExecutor { has_count: false })
                    .then(
                        argument("count", IntegerArgumentType::with_min(1))
                            .executes(GiveExecutor { has_count: true }),
                    ),
            ),
        ),
    );
}
