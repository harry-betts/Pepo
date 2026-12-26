use std::sync::Arc;

use pepo_data::command_registry::context_key_set;
use pepo_data::data_component_impl::EquipmentSlot;
use pepo_data::item_stack::ItemStack;
use pepo_data::translation;
use pepo_inventory::Inventory;
use pepo_util::PermissionLvl;
use pepo_util::permission::{Permission, PermissionDefault, PermissionRegistry};
use pepo_util::text::TextComponent;

use crate::command::argument_builder::{
    ArgumentBuilder, LiteralArgumentBuilder, RequiredArgumentBuilder, argument, command, literal,
};
use crate::command::argument_types::argument_type::JavaClientArgumentType;
use crate::command::argument_types::client_parsed::{
    CheckedResourceOrIdArgumentType, ClientParsed,
};
use crate::command::argument_types::coordinates::block_pos::BlockPosArgumentType;
use crate::command::argument_types::core::integer::IntegerArgumentType;
use crate::command::argument_types::core::string::StringArgumentType;
use crate::command::argument_types::entity::EntityArgumentType;
use crate::command::argument_types::item::ItemStackArgumentType;
use crate::command::argument_types::slot::SlotsArgumentType;
use crate::command::context::command_context::CommandContext;
use crate::command::errors::error_types::CommandErrorType;
use crate::command::node::dispatcher::CommandDispatcher;
use crate::command::node::{CommandExecutor, CommandExecutorResult};
use crate::command::suggestion::provider::{SuggestionProvider, SuggestionProviderResult};
use crate::command::suggestion::suggestions::SuggestionsBuilder;
use crate::entity::EntityBase;
use crate::world::loot::{DynamicLootFunction, LootContextParameters};

const DESCRIPTION: &str = "Modifies items in block or entity inventories.";
const PERMISSION: &str = "minecraft:command.item";

const ERROR_NOT_CONTAINER: CommandErrorType<3> = CommandErrorType::new(
    translation::java::COMMANDS_ITEM_TARGET_NOT_A_CONTAINER,
    translation::java::COMMANDS_ITEM_TARGET_NOT_A_CONTAINER,
);

const ERROR_NO_SUCH_SLOT: CommandErrorType<1> = CommandErrorType::new(
    translation::java::COMMANDS_ITEM_TARGET_NO_SUCH_SLOT,
    translation::java::COMMANDS_ITEM_TARGET_NO_SUCH_SLOT,
);

const ERROR_UNKNOWN_MODIFIER: CommandErrorType<1> = CommandErrorType::new(
    translation::java::ITEM_MODIFIER_UNKNOWN,
    translation::java::ITEM_MODIFIER_UNKNOWN,
);

const ERROR_SOURCE_NO_SLOTS: CommandErrorType<0> = CommandErrorType::new(
    translation::java::COMMANDS_ITEM_SOURCE_NO_SUCH_SLOT_UNNAMED,
    translation::java::COMMANDS_ITEM_SOURCE_NO_SUCH_SLOT_UNNAMED,
);

const ERROR_SOURCE_NOT_CONTAINER: CommandErrorType<3> = CommandErrorType::new(
    translation::java::COMMANDS_ITEM_SOURCE_NOT_A_CONTAINER,
    translation::java::COMMANDS_ITEM_SOURCE_NOT_A_CONTAINER,
);

const ERROR_TARGET_NO_CHANGES: CommandErrorType<0> = CommandErrorType::new(
    translation::java::COMMANDS_ITEM_TARGET_FAILED,
    translation::java::COMMANDS_ITEM_TARGET_FAILED,
);

const ERROR_TARGET_NO_CHANGES_KNOWN_ITEM: CommandErrorType<1> = CommandErrorType::new(
    translation::java::COMMANDS_ITEM_TARGET_FAILED_KNOWN_ITEM,
    translation::java::COMMANDS_ITEM_TARGET_FAILED_KNOWN_ITEM,
);

const ERROR_STACK_TOO_BIG: CommandErrorType<2> = CommandErrorType::new(
    translation::java::ARGUMENTS_ITEM_OVERSTACKED,
    translation::java::ARGUMENTS_ITEM_OVERSTACKED,
);

/// Vanilla `ItemInput.createItemStack(count, false)`: a count above the item's max stack size is an error.
fn check_stack_size(
    stack: &ItemStack,
    count: i32,
) -> Result<(), pepo_command::errors::command_syntax_error::CommandSyntaxError> {
    let max = i32::from(stack.get_max_stack_size());
    if count > max {
        return Err(ERROR_STACK_TOO_BIG.create_without_context(
            TextComponent::text(format!("minecraft:{}", stack.item.registry_key)),
            TextComponent::text(max.to_string()),
        ));
    }
    Ok(())
}

/// Vanilla `CommandResponseTracker` of `EntityItemAccessor`: changed slots in total, the number of
/// entities with a change, and the entity itself when there is only one.
#[derive(Default)]
struct EntityTracker<'a> {
    slots: i32,
    entities: i32,
    last: Option<&'a Arc<dyn EntityBase>>,
}

impl<'a> EntityTracker<'a> {
    fn track(&mut self, target: &'a Arc<dyn EntityBase>, slots: i32) {
        if slots > 0 {
            self.slots += slots;
            self.entities += 1;
            self.last = Some(target);
        }
    }

    /// `single_key` takes the slot count and the entity, `multiple_key` the entity count; both
    /// take `item` as a further argument when it is known.
    fn send(
        &self,
        context: &CommandContext,
        single_key: &'static str,
        multiple_key: &'static str,
        item: Option<TextComponent>,
    ) {
        let (key, mut args) = match self.last {
            Some(target) if self.entities == 1 => (
                single_key,
                vec![
                    TextComponent::text(self.slots.to_string()),
                    target.get_display_name(),
                ],
            ),
            _ => (
                multiple_key,
                vec![TextComponent::text(self.entities.to_string())],
            ),
        };
        args.extend(item);
        context
            .source
            .send_feedback(TextComponent::translate_cross(key, key, args), true);
    }
}

struct BlockReplaceExecutor {
    has_count: bool,
}

impl CommandExecutor for BlockReplaceExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let world = context.source.world();
        let pos = BlockPosArgumentType::get_loaded_block_pos(context, "target")?;
        // `item replace` accepts a slot range such as `container.*` but (observed on 26.3) only the first slot of the
        // range is replaced
        let all_slots = SlotsArgumentType::get(context, "slots")?;
        let slots = &all_slots[..all_slots.len().min(1)];
        if slots.is_empty() {
            SlotsArgumentType::get_single(context, "slots")?;
        }
        let parsed_stack = ItemStackArgumentType::get(context, "item")?;
        super::give::check_item_argument(&parsed_stack)?;
        let count = if self.has_count {
            IntegerArgumentType::get(context, "count")?
        } else {
            1
        };
        check_stack_size(&parsed_stack, count)?;

        let block_entity = world.get_block_entity(&pos).ok_or_else(|| {
            ERROR_NOT_CONTAINER.create_without_context(
                TextComponent::text(pos.0.x.to_string()),
                TextComponent::text(pos.0.y.to_string()),
                TextComponent::text(pos.0.z.to_string()),
            )
        })?;
        block_entity.on_added_to_world(world);
        block_entity.unpack_loot_for_access(world);

        let inventory = block_entity.get_inventory().ok_or_else(|| {
            ERROR_NOT_CONTAINER.create_without_context(
                TextComponent::text(pos.0.x.to_string()),
                TextComponent::text(pos.0.y.to_string()),
                TextComponent::text(pos.0.z.to_string()),
            )
        })?;

        let mut changed = 0i32;
        for &slot in slots {
            if slot < inventory.size() {
                let mut item_stack = parsed_stack.clone();
                item_stack.item_count = count as u8;
                inventory.set_stack(slot, item_stack);
                changed += 1;
            }
        }
        if changed == 0 {
            return Err(
                ERROR_NO_SUCH_SLOT.create_without_context(TextComponent::text(
                    context
                        .argument_input("slots")
                        .unwrap_or_default()
                        .to_string(),
                )),
            );
        }

        let msg = TextComponent::translate_cross(
            translation::java::COMMANDS_ITEM_BLOCK_REPLACE_SUCCESS_KNOWN_ITEM,
            translation::java::COMMANDS_ITEM_BLOCK_REPLACE_SUCCESS_KNOWN_ITEM,
            [
                TextComponent::text(changed.to_string()),
                TextComponent::text(pos.0.x.to_string()),
                TextComponent::text(pos.0.y.to_string()),
                TextComponent::text(pos.0.z.to_string()),
                {
                    let mut shown = parsed_stack;
                    shown.item_count = count as u8;
                    item_hover_name(&shown)
                },
            ],
        );
        context.source.send_feedback(msg, true);

        Ok(changed)
    }
}

struct EntityReplaceExecutor {
    has_count: bool,
}

impl CommandExecutor for EntityReplaceExecutor {
    #[expect(clippy::too_many_lines)]
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let targets = EntityArgumentType::get_entities(context, "target")?;
        let mojang_slot = SlotsArgumentType::get_single(context, "slots")?;
        let parsed_stack = ItemStackArgumentType::get(context, "item")?;
        super::give::check_item_argument(&parsed_stack)?;
        let count = if self.has_count {
            IntegerArgumentType::get(context, "count")?
        } else {
            1
        };
        check_stack_size(&parsed_stack, count)?;

        let mut modified_count = 0;
        let mut item_stack = parsed_stack;
        item_stack.item_count = count as u8;

        let mut tracker = EntityTracker::default();
        for target in &targets {
            let before = modified_count;
            if let Some(player) = target.get_player() {
                if let Some(player_arc) = player.world().get_player_by_uuid(player.gameprofile.id) {
                    if (200..=226).contains(&mojang_slot) {
                        let ender_slot = mojang_slot - 200;
                        if ender_slot < player.ender_chest_inventory.size() {
                            player_arc
                                .ender_chest_inventory
                                .set_stack(ender_slot, item_stack.clone());
                            modified_count += 1;
                        }
                    } else {
                        let inventory = player.inventory();
                        let mapped_slot = if mojang_slot == 98 {
                            Some(inventory.get_selected_slot() as usize)
                        } else if mojang_slot == 99 {
                            Some(40)
                        } else if mojang_slot == 100 {
                            Some(36)
                        } else if mojang_slot == 101 {
                            Some(37)
                        } else if mojang_slot == 102 {
                            Some(38)
                        } else if mojang_slot == 103 {
                            Some(39)
                        } else if mojang_slot <= 35 {
                            Some(mojang_slot)
                        } else {
                            None
                        };

                        if let Some(slot) = mapped_slot
                            && slot < inventory.size()
                        {
                            // The inventory menu's change sync sends the slot (vanilla `broadcastChanges`); a
                            // packet here used the inventory index as a menu slot (0 is the crafting result)
                            let old_stack = player_arc.inventory().get_stack(slot);
                            player_arc.inventory().set_stack(slot, item_stack.clone());

                            let eq_slot = if slot == 36 {
                                Some(EquipmentSlot::FEET)
                            } else if slot == 37 {
                                Some(EquipmentSlot::LEGS)
                            } else if slot == 38 {
                                Some(EquipmentSlot::CHEST)
                            } else if slot == 39 {
                                Some(EquipmentSlot::HEAD)
                            } else if slot == 40 {
                                Some(EquipmentSlot::OFF_HAND)
                            } else if slot == inventory.get_selected_slot() as usize {
                                Some(EquipmentSlot::MAIN_HAND)
                            } else {
                                None
                            };

                            if let Some(eq) = eq_slot {
                                play_equip_sound(player, &eq, &old_stack, &item_stack);
                                player
                                    .living_entity
                                    .send_equipment_changes(&[(eq, item_stack.clone())]);
                            }

                            modified_count += 1;
                            // vanilla `ItemCommands` calls `containerMenu.broadcastChanges()` after every replace
                            player_arc.sync_inventory_to_client();
                            // ... which fires `inventory_changed` in the same tick (game07: vanilla grants at the give tick)
                            player_arc
                                .inventory_changed
                                .store(true, std::sync::atomic::Ordering::Relaxed);
                            player_arc.check_inventory_advancements();
                        }
                    }
                }
            } else if let Some(living) = target.get_living_entity() {
                let mapped_eq = if mojang_slot == 98 {
                    Some(EquipmentSlot::MAIN_HAND)
                } else if mojang_slot == 99 {
                    Some(EquipmentSlot::OFF_HAND)
                } else if mojang_slot == 100 {
                    Some(EquipmentSlot::FEET)
                } else if mojang_slot == 101 {
                    Some(EquipmentSlot::LEGS)
                } else if mojang_slot == 102 {
                    Some(EquipmentSlot::CHEST)
                } else if mojang_slot == 103 {
                    Some(EquipmentSlot::HEAD)
                } else if mojang_slot == 105 {
                    Some(EquipmentSlot::BODY)
                } else if mojang_slot == 106 {
                    Some(EquipmentSlot::SADDLE)
                } else {
                    None
                };

                if let Some(eq) = mapped_eq {
                    living
                        .entity_equipment
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .put(&eq, item_stack.clone());
                    living.send_equipment_changes(&[(eq, item_stack.clone())]);
                    modified_count += 1;
                }
            }
            tracker.track(target, modified_count - before);
        }

        if modified_count == 0 {
            return Err(
                ERROR_NO_SUCH_SLOT.create_without_context(TextComponent::text(
                    context
                        .argument_input("slots")
                        .unwrap_or_default()
                        .to_string(),
                )),
            );
        }

        tracker.send(
            context,
            translation::java::COMMANDS_ITEM_ENTITY_REPLACE_SUCCESS_SINGLE_KNOWN_ITEM,
            translation::java::COMMANDS_ITEM_ENTITY_REPLACE_SUCCESS_MULTIPLE_KNOWN_ITEM,
            Some(item_hover_name(&item_stack)),
        );

        Ok(modified_count)
    }
}

struct ItemModifierSuggestions;

impl SuggestionProvider for ItemModifierSuggestions {
    fn suggest(
        &self,
        context: &CommandContext,
        builder: SuggestionsBuilder,
    ) -> SuggestionProviderResult {
        builder
            .filter_and_suggest_iter(context.server().datapack_manager.get_item_modifier_ids())
            .build()
    }
}

#[derive(Clone, Copy)]
enum InventorySource {
    Block,
    Entity,
}

struct ItemFromExecutor {
    destination_entity: bool,
    source_entity: bool,
}

struct ItemModifyExecutor {
    target_entity: bool,
}

#[derive(Clone, Copy)]
enum ItemSetMode {
    Fill,
    Override,
}

struct ItemSetExecutor {
    target_entity: bool,
    mode: ItemSetMode,
    has_count: bool,
    source_entity: Option<bool>,
}

impl CommandExecutor for ItemSetExecutor {
    #[expect(
        clippy::too_many_lines,
        reason = "one flat sequence that follows vanilla's source"
    )]
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let slots = SlotsArgumentType::get(context, "slots")?;
        let from_source = self.source_entity.is_some();
        let stacks = if let Some(source_entity) = self.source_entity {
            let source_kind = if source_entity {
                InventorySource::Entity
            } else {
                InventorySource::Block
            };
            let mut stacks = source_item_stacks(context, source_kind)?;
            if context.arguments.contains_key("modifier") {
                let modifier_id = StringArgumentType::get(context, "modifier")?;
                let modifier = context
                    .server()
                    .datapack_manager
                    .get_item_modifier(modifier_id)
                    .ok_or_else(|| {
                        ERROR_UNKNOWN_MODIFIER
                            .create_without_context(TextComponent::text(modifier_id.to_owned()))
                    })?;
                let functions = parse_item_modifier(&modifier, modifier_id)?;
                let command_entity = context.source.entity.as_deref();
                let params = LootContextParameters {
                    world: Some(context.world()),
                    position: Some(context.source.position),
                    this_entity: command_entity,
                    ..Default::default()
                };
                stacks = stacks
                    .into_iter()
                    .map(|stack| {
                        crate::world::loot::apply_dynamic_item_modifier(
                            stack, &functions, 0, &params,
                        )
                    })
                    .collect();
            }
            stacks
        } else {
            let mut stack = ItemStackArgumentType::get(context, "item")?;
            super::give::check_item_argument(&stack)?;
            stack.item_count = if self.has_count {
                IntegerArgumentType::get(context, "count")? as u8
            } else {
                1
            };
            vec![stack]
        };
        if stacks.is_empty() {
            return Err(ERROR_SOURCE_NO_SLOTS.create_without_context());
        }
        let mut changed = 0;

        if self.target_entity {
            let targets = EntityArgumentType::get_entities(context, "target")?;
            let mut tracker = EntityTracker::default();
            for target in &targets {
                let mut replaced = 0;
                for (index, &slot) in slots.iter().enumerate() {
                    let value = item_set_value(self.mode, index, &stacks);
                    replaced += put_entity_slot(target.as_ref(), slot, value);
                }
                changed += replaced;
                tracker.track(target, replaced);
            }
            // `with` knows the item, `from` does not
            let item = (!from_source).then(|| item_hover_name(&stacks[0]));
            if changed == 0 {
                return Err(item.map_or_else(
                    || ERROR_TARGET_NO_CHANGES.create_without_context(),
                    |item| ERROR_TARGET_NO_CHANGES_KNOWN_ITEM.create_without_context(item),
                ));
            }
            let (single_key, multiple_key) = if from_source {
                (
                    translation::java::COMMANDS_ITEM_ENTITY_REPLACE_SUCCESS_SINGLE,
                    translation::java::COMMANDS_ITEM_ENTITY_REPLACE_SUCCESS_MULTIPLE,
                )
            } else {
                (
                    translation::java::COMMANDS_ITEM_ENTITY_REPLACE_SUCCESS_SINGLE_KNOWN_ITEM,
                    translation::java::COMMANDS_ITEM_ENTITY_REPLACE_SUCCESS_MULTIPLE_KNOWN_ITEM,
                )
            };
            tracker.send(context, single_key, multiple_key, item);
            Ok(changed)
        } else {
            let position = BlockPosArgumentType::get_loaded_block_pos(context, "target")?;
            let block_entity = context.world().get_block_entity(&position).ok_or_else(|| {
                ERROR_NOT_CONTAINER.create_without_context(
                    TextComponent::text(position.0.x.to_string()),
                    TextComponent::text(position.0.y.to_string()),
                    TextComponent::text(position.0.z.to_string()),
                )
            })?;
            block_entity.on_added_to_world(context.world());
            block_entity.unpack_loot_for_access(context.world());
            let inventory = block_entity.get_inventory().ok_or_else(|| {
                ERROR_NOT_CONTAINER.create_without_context(
                    TextComponent::text(position.0.x.to_string()),
                    TextComponent::text(position.0.y.to_string()),
                    TextComponent::text(position.0.z.to_string()),
                )
            })?;
            for (index, &slot) in slots.iter().enumerate() {
                if slot >= inventory.size() {
                    continue;
                }
                inventory.set_stack(slot, item_set_value(self.mode, index, &stacks));
                changed += 1;
            }
            if changed == 0 {
                return Err(if from_source {
                    ERROR_TARGET_NO_CHANGES.create_without_context()
                } else {
                    ERROR_TARGET_NO_CHANGES_KNOWN_ITEM
                        .create_without_context(item_hover_name(&stacks[0]))
                });
            }
            let coords = [
                TextComponent::text(changed.to_string()),
                TextComponent::text(position.0.x.to_string()),
                TextComponent::text(position.0.y.to_string()),
                TextComponent::text(position.0.z.to_string()),
            ];
            let msg = if from_source {
                TextComponent::translate_cross(
                    translation::java::COMMANDS_ITEM_BLOCK_REPLACE_SUCCESS,
                    translation::java::COMMANDS_ITEM_BLOCK_REPLACE_SUCCESS,
                    coords,
                )
            } else {
                TextComponent::translate_cross(
                    translation::java::COMMANDS_ITEM_BLOCK_REPLACE_SUCCESS_KNOWN_ITEM,
                    translation::java::COMMANDS_ITEM_BLOCK_REPLACE_SUCCESS_KNOWN_ITEM,
                    [
                        coords[0].clone(),
                        coords[1].clone(),
                        coords[2].clone(),
                        coords[3].clone(),
                        item_hover_name(&stacks[0]),
                    ],
                )
            };
            context.source.send_feedback(msg, true);
            Ok(changed)
        }
    }
}

fn item_set_value(mode: ItemSetMode, index: usize, stacks: &[ItemStack]) -> ItemStack {
    match mode {
        ItemSetMode::Fill => stacks[index % stacks.len()].clone(),
        ItemSetMode::Override => stacks
            .get(index)
            .cloned()
            .unwrap_or_else(|| ItemStack::EMPTY.clone()),
    }
}

impl CommandExecutor for ItemModifyExecutor {
    #[expect(
        clippy::too_many_lines,
        reason = "one flat sequence that follows vanilla's source"
    )]
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let modifier_id = StringArgumentType::get(context, "modifier")?;
        let modifier = context
            .server()
            .datapack_manager
            .get_item_modifier(modifier_id)
            .ok_or_else(|| {
                ERROR_UNKNOWN_MODIFIER
                    .create_without_context(TextComponent::text(modifier_id.to_owned()))
            })?;
        let functions = parse_item_modifier(&modifier, modifier_id)?;
        let slots = SlotsArgumentType::get(context, "slots")?;
        let command_entity = context.source.entity.as_deref();
        let params = LootContextParameters {
            world: Some(context.world()),
            position: Some(context.source.position),
            this_entity: command_entity,
            ..Default::default()
        };

        if self.target_entity {
            let targets = EntityArgumentType::get_entities(context, "target")?;
            let mut changed = 0;
            let mut selected = false;
            let mut tracker = EntityTracker::default();
            for target in &targets {
                let mut modified_slots = 0;
                for &slot in slots {
                    let Some(stack) = entity_item_slot(target.as_ref(), slot) else {
                        continue;
                    };
                    if stack.is_empty() {
                        continue;
                    }
                    selected = true;
                    let modified = crate::world::loot::apply_dynamic_item_modifier(
                        stack, &functions, 0, &params,
                    );
                    modified_slots += put_entity_slot(target.as_ref(), slot, modified);
                }
                changed += modified_slots;
                tracker.track(target, modified_slots);
            }
            // only non-empty slots count as existing for `modify`
            if !selected {
                return Err(no_such_slot(context));
            }
            if changed == 0 {
                return Err(ERROR_TARGET_NO_CHANGES.create_without_context());
            }
            tracker.send(
                context,
                translation::java::COMMANDS_ITEM_ENTITY_MODIFY_SUCCESS_SINGLE,
                translation::java::COMMANDS_ITEM_ENTITY_MODIFY_SUCCESS_MULTIPLE,
                None,
            );
            Ok(changed)
        } else {
            let position = BlockPosArgumentType::get_loaded_block_pos(context, "target")?;
            let block_entity = context.world().get_block_entity(&position).ok_or_else(|| {
                ERROR_NOT_CONTAINER.create_without_context(
                    TextComponent::text(position.0.x.to_string()),
                    TextComponent::text(position.0.y.to_string()),
                    TextComponent::text(position.0.z.to_string()),
                )
            })?;
            block_entity.on_added_to_world(context.world());
            block_entity.unpack_loot_for_access(context.world());
            let inventory = block_entity.get_inventory().ok_or_else(|| {
                ERROR_NOT_CONTAINER.create_without_context(
                    TextComponent::text(position.0.x.to_string()),
                    TextComponent::text(position.0.y.to_string()),
                    TextComponent::text(position.0.z.to_string()),
                )
            })?;
            let mut changed = 0;
            for &slot in slots {
                if slot >= inventory.size() {
                    continue;
                }
                let stack = inventory.get_stack(slot);
                if stack.is_empty() {
                    continue;
                }
                inventory.set_stack(
                    slot,
                    crate::world::loot::apply_dynamic_item_modifier(stack, &functions, 0, &params),
                );
                changed += 1;
            }
            if changed == 0 {
                return Err(no_such_slot(context));
            }
            context.source.send_feedback(
                TextComponent::translate_cross(
                    translation::java::COMMANDS_ITEM_BLOCK_MODIFY_SUCCESS,
                    translation::java::COMMANDS_ITEM_BLOCK_MODIFY_SUCCESS,
                    [
                        TextComponent::text(changed.to_string()),
                        TextComponent::text(position.0.x.to_string()),
                        TextComponent::text(position.0.y.to_string()),
                        TextComponent::text(position.0.z.to_string()),
                    ],
                ),
                true,
            );
            Ok(changed)
        }
    }
}

impl CommandExecutor for ItemFromExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let source_kind = if self.source_entity {
            InventorySource::Entity
        } else {
            InventorySource::Block
        };
        let source_stacks = source_item_stacks(context, source_kind)?;
        let functions = if context.arguments.contains_key("modifier") {
            let modifier_id = StringArgumentType::get(context, "modifier")?;
            let modifier = context
                .server()
                .datapack_manager
                .get_item_modifier(modifier_id)
                .ok_or_else(|| {
                    ERROR_UNKNOWN_MODIFIER
                        .create_without_context(TextComponent::text(modifier_id.to_owned()))
                })?;
            parse_item_modifier(&modifier, modifier_id)?
        } else {
            Vec::new()
        };
        let command_entity = context.source.entity.as_deref();
        let params = LootContextParameters {
            world: Some(context.world()),
            position: Some(context.source.position),
            this_entity: command_entity,
            ..Default::default()
        };
        let stack = source_stacks
            .into_iter()
            .map(|stack| {
                crate::world::loot::apply_dynamic_item_modifier(stack, &functions, 0, &params)
            })
            .find(|stack| !stack.is_empty())
            .ok_or_else(|| ERROR_SOURCE_NO_SLOTS.create_without_context())?;

        if self.destination_entity {
            let targets = EntityArgumentType::get_entities(context, "target")?;
            let destination_slot = SlotsArgumentType::get_single(context, "slots")?;
            let mut modified = 0;
            let mut tracker = EntityTracker::default();
            for target in &targets {
                let replaced = put_entity_slot(target.as_ref(), destination_slot, stack.clone());
                modified += replaced;
                tracker.track(target, replaced);
            }
            if modified == 0 {
                return Err(no_such_slot(context));
            }
            tracker.send(
                context,
                translation::java::COMMANDS_ITEM_ENTITY_REPLACE_SUCCESS_SINGLE,
                translation::java::COMMANDS_ITEM_ENTITY_REPLACE_SUCCESS_MULTIPLE,
                None,
            );
            Ok(modified)
        } else {
            let position = BlockPosArgumentType::get_loaded_block_pos(context, "target")?;
            let destination_slot = SlotsArgumentType::get_single(context, "slots")?;
            let block_entity = context.world().get_block_entity(&position).ok_or_else(|| {
                ERROR_NOT_CONTAINER.create_without_context(
                    TextComponent::text(position.0.x.to_string()),
                    TextComponent::text(position.0.y.to_string()),
                    TextComponent::text(position.0.z.to_string()),
                )
            })?;
            block_entity.on_added_to_world(context.world());
            block_entity.unpack_loot_for_access(context.world());
            let inventory = block_entity.get_inventory().ok_or_else(|| {
                ERROR_NOT_CONTAINER.create_without_context(
                    TextComponent::text(position.0.x.to_string()),
                    TextComponent::text(position.0.y.to_string()),
                    TextComponent::text(position.0.z.to_string()),
                )
            })?;
            if destination_slot >= inventory.size() {
                return Err(
                    ERROR_NO_SUCH_SLOT.create_without_context(TextComponent::text(
                        context
                            .argument_input("slots")
                            .unwrap_or_default()
                            .to_string(),
                    )),
                );
            }
            inventory.set_stack(destination_slot, stack);
            context.source.send_feedback(
                TextComponent::translate_cross(
                    translation::java::COMMANDS_ITEM_BLOCK_REPLACE_SUCCESS,
                    translation::java::COMMANDS_ITEM_BLOCK_REPLACE_SUCCESS,
                    [
                        TextComponent::text("1"),
                        TextComponent::text(position.0.x.to_string()),
                        TextComponent::text(position.0.y.to_string()),
                        TextComponent::text(position.0.z.to_string()),
                    ],
                ),
                true,
            );
            Ok(1)
        }
    }
}

fn no_such_slot(
    context: &CommandContext,
) -> pepo_command::errors::command_syntax_error::CommandSyntaxError {
    ERROR_NO_SUCH_SLOT.create_without_context(TextComponent::text(
        context
            .argument_input("slots")
            .unwrap_or_default()
            .to_string(),
    ))
}

fn item_hover_name(stack: &ItemStack) -> TextComponent {
    super::give::item_display_name(stack)
}

fn source_item_stacks(
    context: &CommandContext,
    source: InventorySource,
) -> Result<Vec<ItemStack>, pepo_command::errors::command_syntax_error::CommandSyntaxError> {
    let slots = SlotsArgumentType::get(context, "sourceSlots")?;
    let stacks: Vec<ItemStack> = match source {
        InventorySource::Block => {
            let position = BlockPosArgumentType::get_loaded_block_pos(context, "source")?;
            let block_entity = context.world().get_block_entity(&position).ok_or_else(|| {
                ERROR_SOURCE_NOT_CONTAINER.create_without_context(
                    TextComponent::text(position.0.x.to_string()),
                    TextComponent::text(position.0.y.to_string()),
                    TextComponent::text(position.0.z.to_string()),
                )
            })?;
            block_entity.on_added_to_world(context.world());
            block_entity.unpack_loot_for_access(context.world());
            let inventory = block_entity.get_inventory().ok_or_else(|| {
                ERROR_SOURCE_NOT_CONTAINER.create_without_context(
                    TextComponent::text(position.0.x.to_string()),
                    TextComponent::text(position.0.y.to_string()),
                    TextComponent::text(position.0.z.to_string()),
                )
            })?;
            slots
                .iter()
                .filter(|&&slot| slot < inventory.size())
                .map(|&slot| inventory.get_stack(slot))
                .collect()
        }
        InventorySource::Entity => {
            let source = EntityArgumentType::get_entity(context, "source")?;
            slots
                .iter()
                .filter_map(|&slot| entity_item_slot(source.as_ref(), slot))
                .collect()
        }
    };
    if stacks.is_empty() {
        return Err(ERROR_SOURCE_NO_SLOTS.create_without_context());
    }
    Ok(stacks)
}

fn player_inventory_slot(player: &crate::entity::player::Player, slot: usize) -> Option<usize> {
    match slot {
        0..=35 => Some(slot),
        98 => Some(player.inventory().get_selected_slot() as usize),
        99 => Some(40),
        100 => Some(36),
        101 => Some(37),
        102 => Some(38),
        103 => Some(39),
        _ => None,
    }
}

fn entity_item_slot(target: &dyn EntityBase, slot: usize) -> Option<ItemStack> {
    if let Some(player) = target.get_player() {
        if (200..=226).contains(&slot) {
            let ender_slot = slot - 200;
            return (ender_slot < player.ender_chest_inventory.size())
                .then(|| player.ender_chest_inventory.get_stack(ender_slot));
        }
        let mapped = player_inventory_slot(player, slot)?;
        return (mapped < player.inventory().size()).then(|| player.inventory().get_stack(mapped));
    }
    let living = target.get_living_entity()?;
    let equipment_slot = entity_equipment_slot(slot)?;
    Some(
        living
            .entity_equipment
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(&equipment_slot),
    )
}

const fn entity_equipment_slot(slot: usize) -> Option<EquipmentSlot> {
    match slot {
        98 => Some(EquipmentSlot::MAIN_HAND),
        99 => Some(EquipmentSlot::OFF_HAND),
        100 => Some(EquipmentSlot::FEET),
        101 => Some(EquipmentSlot::LEGS),
        102 => Some(EquipmentSlot::CHEST),
        103 => Some(EquipmentSlot::HEAD),
        105 => Some(EquipmentSlot::BODY),
        106 => Some(EquipmentSlot::SADDLE),
        _ => None,
    }
}

/// Vanilla `LivingEntity.onEquipItem`: a changed equipment slot holding an equippable item plays its equip sound.
fn play_equip_sound(
    player: &crate::entity::player::Player,
    slot: &EquipmentSlot,
    old: &ItemStack,
    new: &ItemStack,
) {
    // vanilla `LivingEntity.onEquipItem`
    if player.is_spectator() || old.are_items_and_components_equal(new) {
        return;
    }
    let equippable = new.get_data_component::<pepo_data::data_component_impl::EquippableImpl>();
    if let Some(equippable) = equippable
        && equippable.slot == slot
        && let Some(equip_sound) = &equippable.equip_sound
    {
        player.world().play_sound_event(
            equip_sound,
            pepo_data::sound::SoundCategory::Players,
            &player.position(),
        );
    }
    player.emit_equip_event(slot, equippable.is_some());
}

fn put_entity_slot(target: &dyn EntityBase, slot: usize, stack: ItemStack) -> i32 {
    if let Some(player) = target.get_player() {
        if let Some(player_arc) = player.world().get_player_by_uuid(player.gameprofile.id) {
            if (200..=226).contains(&slot) {
                let ender_slot = slot - 200;
                if ender_slot < player.ender_chest_inventory.size() {
                    player_arc
                        .ender_chest_inventory
                        .set_stack(ender_slot, stack);
                    return 1;
                }
            } else if let Some(mapped) = player_inventory_slot(player, slot)
                && mapped < player.inventory().size()
            {
                // the inventory menu's change sync sends the slot with its menu index
                let old_stack = player_arc.inventory().get_stack(mapped);
                player_arc.inventory().set_stack(mapped, stack.clone());
                let equipment_slot = match mapped {
                    36 => Some(EquipmentSlot::FEET),
                    37 => Some(EquipmentSlot::LEGS),
                    38 => Some(EquipmentSlot::CHEST),
                    39 => Some(EquipmentSlot::HEAD),
                    40 => Some(EquipmentSlot::OFF_HAND),
                    value if value == player.inventory().get_selected_slot() as usize => {
                        Some(EquipmentSlot::MAIN_HAND)
                    }
                    _ => None,
                };
                if let Some(equipment_slot) = equipment_slot {
                    play_equip_sound(player, &equipment_slot, &old_stack, &stack);
                    player
                        .living_entity
                        .send_equipment_changes(&[(equipment_slot, stack)]);
                }
                player_arc
                    .inventory_changed
                    .store(true, std::sync::atomic::Ordering::Relaxed);
                player_arc.check_inventory_advancements();
                return 1;
            }
        }
    } else if let Some(living) = target.get_living_entity()
        && let Some(equipment_slot) = entity_equipment_slot(slot)
    {
        living
            .entity_equipment
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .put(&equipment_slot, stack.clone());
        living.send_equipment_changes(&[(equipment_slot, stack)]);
        return 1;
    }
    0
}

fn parse_item_modifier(
    modifier: &serde_json::Value,
    modifier_id: &str,
) -> Result<Vec<DynamicLootFunction>, pepo_command::errors::command_syntax_error::CommandSyntaxError>
{
    let wrapped = serde_json::json!({
        "pools": [{
            "rolls": 1,
            "entries": [{
                "type": "minecraft:item",
                "name": "minecraft:air",
                "functions": modifier
            }]
        }]
    });
    let table = crate::data::datapack::loot_table_loader::parse_loot_table(&wrapped.to_string())
        .ok_or_else(|| {
            ERROR_UNKNOWN_MODIFIER
                .create_without_context(TextComponent::text(modifier_id.to_owned()))
        })?;
    Ok(table
        .pools
        .first()
        .and_then(|pool| pool.entries.first())
        .map_or_else(Vec::new, |entry| entry.functions.clone()))
}

fn item_from_node(destination_entity: bool, source_entity: bool) -> RequiredArgumentBuilder {
    argument(
        "sourceSlots",
        ClientParsed::new(
            SlotsArgumentType,
            JavaClientArgumentType::SlotSource {
                context: context_key_set::COMMAND_SLOT_SOURCE,
            },
        ),
    )
    .executes(ItemFromExecutor {
        destination_entity,
        source_entity,
    })
    .then(
        argument(
            "modifier",
            ClientParsed::new(
                CheckedResourceOrIdArgumentType("item_modifier"),
                JavaClientArgumentType::LootModifier {
                    context: context_key_set::COMMAND_MODIFIER,
                },
            ),
        )
        .suggests(ItemModifierSuggestions)
        .executes(ItemFromExecutor {
            destination_entity,
            source_entity,
        }),
    )
}

fn item_from_sources(destination_entity: bool) -> LiteralArgumentBuilder {
    literal("from")
        .then(
            literal("block").then(
                argument("source", BlockPosArgumentType)
                    .then(item_from_node(destination_entity, false)),
            ),
        )
        .then(
            literal("entity").then(
                argument("source", EntityArgumentType::Entity)
                    .then(item_from_node(destination_entity, true)),
            ),
        )
}

fn item_modifier_argument(target_entity: bool) -> RequiredArgumentBuilder {
    argument(
        "modifier",
        ClientParsed::new(
            CheckedResourceOrIdArgumentType("item_modifier"),
            JavaClientArgumentType::LootModifier {
                context: context_key_set::COMMAND_MODIFIER,
            },
        ),
    )
    .suggests(ItemModifierSuggestions)
    .executes(ItemModifyExecutor { target_entity })
}

fn item_modify_node(target_entity: bool) -> LiteralArgumentBuilder {
    let slots = argument(
        "slots",
        ClientParsed::new(
            SlotsArgumentType,
            JavaClientArgumentType::SlotSource {
                context: context_key_set::COMMAND_SLOT_SOURCE,
            },
        ),
    )
    .then(item_modifier_argument(target_entity));
    if target_entity {
        literal("entity").then(argument("target", EntityArgumentType::Entities).then(slots))
    } else {
        literal("block").then(argument("target", BlockPosArgumentType).then(slots))
    }
}

fn item_set_with_node(target_entity: bool, mode: ItemSetMode) -> RequiredArgumentBuilder {
    argument("item", ItemStackArgumentType)
        .executes(ItemSetExecutor {
            target_entity,
            mode,
            has_count: false,
            source_entity: None,
        })
        .then(
            argument("count", IntegerArgumentType::new(1, 99)).executes(ItemSetExecutor {
                target_entity,
                mode,
                has_count: true,
                source_entity: None,
            }),
        )
}

fn item_set_from_node(
    target_entity: bool,
    source_entity: bool,
    mode: ItemSetMode,
) -> RequiredArgumentBuilder {
    argument(
        "sourceSlots",
        ClientParsed::new(
            SlotsArgumentType,
            JavaClientArgumentType::SlotSource {
                context: context_key_set::COMMAND_SLOT_SOURCE,
            },
        ),
    )
    .executes(ItemSetExecutor {
        target_entity,
        mode,
        has_count: false,
        source_entity: Some(source_entity),
    })
    .then(
        argument(
            "modifier",
            ClientParsed::new(
                CheckedResourceOrIdArgumentType("item_modifier"),
                JavaClientArgumentType::LootModifier {
                    context: context_key_set::COMMAND_MODIFIER,
                },
            ),
        )
        .suggests(ItemModifierSuggestions)
        .executes(ItemSetExecutor {
            target_entity,
            mode,
            has_count: false,
            source_entity: Some(source_entity),
        }),
    )
}

fn item_set_from_sources(target_entity: bool, mode: ItemSetMode) -> LiteralArgumentBuilder {
    literal("from")
        .then(literal("block").then(
            argument("source", BlockPosArgumentType).then(item_set_from_node(
                target_entity,
                false,
                mode,
            )),
        ))
        .then(literal("entity").then(
            argument("source", EntityArgumentType::Entity).then(item_set_from_node(
                target_entity,
                true,
                mode,
            )),
        ))
}

fn item_set_target_node(target_entity: bool, mode: ItemSetMode) -> LiteralArgumentBuilder {
    let slots = argument(
        "slots",
        ClientParsed::new(
            SlotsArgumentType,
            JavaClientArgumentType::SlotSource {
                context: context_key_set::COMMAND_SLOT_SOURCE,
            },
        ),
    )
    .then(item_set_from_sources(target_entity, mode))
    .then(literal("with").then(item_set_with_node(target_entity, mode)));
    if target_entity {
        literal("entity").then(argument("target", EntityArgumentType::Entities).then(slots))
    } else {
        literal("block").then(argument("target", BlockPosArgumentType).then(slots))
    }
}

fn block_item_node() -> RequiredArgumentBuilder {
    argument("item", ItemStackArgumentType)
        .executes(BlockReplaceExecutor { has_count: false })
        .then(
            argument("count", IntegerArgumentType::new(1, 99))
                .executes(BlockReplaceExecutor { has_count: true }),
        )
}

fn entity_item_node() -> RequiredArgumentBuilder {
    argument("item", ItemStackArgumentType)
        .executes(EntityReplaceExecutor { has_count: false })
        .then(
            argument("count", IntegerArgumentType::new(1, 99))
                .executes(EntityReplaceExecutor { has_count: true }),
        )
}

pub fn register(dispatcher: &mut CommandDispatcher, registry: &PermissionRegistry) {
    registry.register_permission_or_panic(Permission::new(
        PERMISSION,
        DESCRIPTION,
        PermissionDefault::Op(PermissionLvl::Two),
    ));

    let block_node = literal("block").then(
        argument("target", BlockPosArgumentType).then(
            argument(
                "slots",
                ClientParsed::new(
                    SlotsArgumentType,
                    JavaClientArgumentType::SlotSource {
                        context: context_key_set::COMMAND_SLOT_SOURCE,
                    },
                ),
            )
            .then(item_from_sources(false))
            .then(literal("with").then(block_item_node())),
        ),
    );

    let entity_node = literal("entity").then(
        argument("target", EntityArgumentType::Entities).then(
            argument(
                "slots",
                ClientParsed::new(
                    SlotsArgumentType,
                    JavaClientArgumentType::SlotSource {
                        context: context_key_set::COMMAND_SLOT_SOURCE,
                    },
                ),
            )
            .then(item_from_sources(true))
            .then(literal("with").then(entity_item_node())),
        ),
    );

    dispatcher.register(
        command("item", DESCRIPTION)
            .requires(PERMISSION)
            .then(literal("replace").then(block_node).then(entity_node))
            .then(
                literal("modify")
                    .then(item_modify_node(false))
                    .then(item_modify_node(true)),
            )
            .then(
                literal("fill")
                    .then(item_set_target_node(false, ItemSetMode::Fill))
                    .then(item_set_target_node(true, ItemSetMode::Fill)),
            )
            .then(
                literal("override")
                    .then(item_set_target_node(false, ItemSetMode::Override))
                    .then(item_set_target_node(true, ItemSetMode::Override)),
            ),
    );
}
