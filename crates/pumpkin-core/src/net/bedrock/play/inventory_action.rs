#[allow(clippy::wildcard_imports)]
use super::*;
use crate::item::registry::should_try_block_placement;
use pumpkin_protocol::bedrock::server::inventory_transaction::HandSlot;

/// One change a checked inventory transaction makes to the player's own slots.
pub(super) enum InventoryChange {
    /// The stack is thrown into the world.
    Drop(ItemStack),
    /// The player screen slot now holds the stack.
    Set {
        screen_slot: usize,
        stack: ItemStack,
    },
}

/// The transaction asks for something the player's slots do not allow.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct TransactionRefused;

/// Turns the actions of a normal transaction into changes of the player's own slots.
/// `slot_stack` reads a player screen slot.
///
/// Item moves go through item stack requests, so the one transaction left is a drop: a slot
/// gives up part of its stack and the world receives exactly that. Stacks come from the slot,
/// never from the description in the packet.
pub(super) fn checked_inventory_changes(
    actions: &[pumpkin_protocol::bedrock::server::inventory_transaction::InventoryAction],
    slot_stack: impl Fn(usize) -> ItemStack,
) -> Result<Vec<InventoryChange>, TransactionRefused> {
    use pumpkin_protocol::bedrock::server::inventory_transaction::InventoryActionSource;

    let (slot_action, world_action) = match actions {
        [] => return Ok(Vec::new()),
        [first, second] => {
            let world = |action: &pumpkin_protocol::bedrock::server::inventory_transaction::InventoryAction| {
                InventoryActionSource::from(action.source_type) == InventoryActionSource::World
            };
            match (world(first), world(second)) {
                (false, true) => (first, second),
                (true, false) => (second, first),
                _ => return Err(TransactionRefused),
            }
        }
        _ => return Err(TransactionRefused),
    };
    let screen_slot = slot_action
        .window_id
        .filter(|_| {
            InventoryActionSource::from(slot_action.source_type) == InventoryActionSource::Container
        })
        .and_then(|window_id| {
            map_bedrock_slot_to_screen_handler(window_id, slot_action.inventory_slot)
        })
        .ok_or(TransactionRefused)?;

    let mut held = slot_stack(screen_slot);
    let before = descriptor_to_stack(&slot_action.old_item);
    let after = descriptor_to_stack(&slot_action.new_item);
    let dropped = descriptor_to_stack(&world_action.new_item);
    let same_item = |stack: &ItemStack| stack.item.id == held.item.id;
    let dropped_count = world_action.new_item.stack_size;
    let after_count = if after.is_empty() {
        0
    } else {
        slot_action.new_item.stack_size
    };

    let conserved = !held.is_empty()
        && descriptor_to_stack(&world_action.old_item).is_empty()
        && !dropped.is_empty()
        && same_item(&before)
        && same_item(&dropped)
        && (after.is_empty() || same_item(&after))
        && slot_action.old_item.stack_size == u16::from(held.item_count)
        && u32::from(dropped_count) + u32::from(after_count) == u32::from(held.item_count);
    if !conserved {
        return Err(TransactionRefused);
    }

    // `conserved` bounds the dropped count by the stack
    let thrown = held.split(dropped_count as u8);
    Ok(vec![
        InventoryChange::Set {
            screen_slot,
            stack: if held.is_empty() {
                ItemStack::EMPTY.clone()
            } else {
                held
            },
        },
        InventoryChange::Drop(thrown),
    ])
}

impl BedrockClient {
    fn correct_rejected_food_use(&self, player: &Player) {
        // Holding use can repeat rejected transactions. Limit prediction corrections
        // to every 20 ticks, without indefinitely trusting a previously sent snapshot.
        const CORRECTION_INTERVAL_TICKS: i32 = 20;
        let tick = player.tick_counter.load(Ordering::Relaxed);
        let recently_corrected = self.last_food_rejection_tick.load().is_some_and(|last| {
            tick >= last && tick.saturating_sub(last) < CORRECTION_INTERVAL_TICKS
        });
        let has_active_use = player
            .living_entity
            .item_in_use
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_some();
        if recently_corrected && !has_active_use {
            return;
        }
        if player.has_client_loaded() {
            self.last_food_rejection_tick.store(Some(tick));
        }
        player.living_entity.clear_active_hand();
        player.send_health();
    }

    /// Sends the main inventory as the server has it.
    fn send_inventory_content(&self, player: &Player) {
        let slots = player
            .inventory()
            .main_inventory
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .map(NetworkItemStackDescriptor::from)
            .collect();
        self.try_enqueue_client_packet(&CInventoryContent {
            container_id: VarUInt(0),
            slots,
            full_container_name: FullContainerName {
                container_name: ContainerName::Inventory,
                dynamic_id: None,
            },
            storage_item: NetworkItemStackDescriptor::default(),
        });
    }

    #[allow(clippy::too_many_lines, clippy::collapsible_if, clippy::unreachable)]
    pub fn handle_inventory_action(&self, player: &Arc<Player>, packet: SInventoryTransaction) {
        tracing::debug!("handle_inventory_action: packet={:?}", packet);
        let mut inventory_updated = false;
        let mut updates = Vec::new();
        let result = 0u8;

        if packet.actions.is_empty() && packet.legacy_request_id.0 != 0 {
            let mut player_screen_handler = player
                .player_screen_handler
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            for legacy_slot in &packet.legacy_set_item_slots {
                // Legacy slots may name the container instead of its id
                let mapped_window_id = match i32::from(legacy_slot.container_id) {
                    28 | 29 => WINDOW_ID_INVENTORY, // HotBar or Inventory
                    6 | WINDOW_ID_ARMOUR => WINDOW_ID_ARMOUR,
                    34 | WINDOW_ID_OFF_HAND => WINDOW_ID_OFF_HAND,
                    other => other,
                };
                for &slot_id in &legacy_slot.slots {
                    if let Some(screen_slot) =
                        map_bedrock_slot_to_screen_handler(mapped_window_id, slot_id as u32)
                    {
                        let current_stack = player_screen_handler
                            .get_slot(screen_slot)
                            .get_cloned_stack();
                        if !current_stack.is_empty() {
                            player.drop_item(current_stack);

                            player_screen_handler
                                .get_slot(screen_slot)
                                .set_stack(ItemStack::EMPTY.clone());
                            player_screen_handler
                                .set_received_stack(screen_slot, ItemStack::EMPTY.clone());

                            record_update(
                                &mut updates,
                                FullContainerName {
                                    container_name: match legacy_slot.container_id {
                                        28 => ContainerName::HotBar,
                                        _ => ContainerName::Inventory,
                                    },
                                    dynamic_id: None,
                                },
                                slot_id,
                                ItemStack::EMPTY,
                            );
                            inventory_updated = true;
                        }
                    }
                }
            }
            player_screen_handler.send_content_updates();
            drop(player_screen_handler);
        }

        // Only a normal transaction changes slots through its actions. For item use the actions
        // are the client's prediction; the outcome comes from the server's own slots below.
        let changes = match packet.transaction_data {
            TransactionData::Normal(_) => {
                let player_screen_handler = player
                    .player_screen_handler
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                checked_inventory_changes(&packet.actions, |screen_slot| {
                    player_screen_handler
                        .get_slot(screen_slot)
                        .get_cloned_stack()
                })
            }
            // The client reports that its inventory disagrees with the server's
            TransactionData::Mismatch(_) => Err(TransactionRefused),
            _ => Ok(Vec::new()),
        };
        let changes = changes.unwrap_or_else(|TransactionRefused| {
            tracing::debug!("Inventory transaction does not match the player's slots");
            // Show the slots the transaction named as the server has them
            inventory_updated = true;
            let player_screen_handler = player
                .player_screen_handler
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            for action in &packet.actions {
                if let Some(window_id) = action.window_id.filter(|id| *id != WINDOW_ID_INVENTORY)
                    && let Some(screen_slot) =
                        map_bedrock_slot_to_screen_handler(window_id, action.inventory_slot)
                    && let Some(bedrock_slot) = bedrock_inventory_slot(screen_slot as i16)
                {
                    let stack = player_screen_handler
                        .get_slot(screen_slot)
                        .get_cloned_stack();
                    send_bedrock_inventory_slot(self, bedrock_slot, &stack);
                }
            }
            Vec::new()
        });
        for change in changes {
            match change {
                InventoryChange::Drop(stack) => player.drop_item(stack),
                InventoryChange::Set {
                    screen_slot,
                    stack: item_stack,
                } => {
                    let mut player_screen_handler = player
                        .player_screen_handler
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);

                    let is_armor_equipped = player_screen_handler
                        .get_slot(screen_slot)
                        .get_stack()
                        .are_equal(&item_stack);

                    if !is_armor_equipped {
                        player.sync_screen_slot_equipment(screen_slot, &item_stack);
                    }

                    player_screen_handler
                        .get_slot(screen_slot)
                        .set_stack(item_stack.clone());
                    player_screen_handler.set_received_stack(screen_slot, item_stack);
                    player_screen_handler.send_content_updates();
                    drop(player_screen_handler);

                    inventory_updated = true;
                }
            }
        }

        if inventory_updated {
            self.send_inventory_content(player);
        }

        match packet.transaction_data {
            TransactionData::Normal(_) | TransactionData::Mismatch(_) => {
                // Handled with the actions above.
            }
            TransactionData::UseItem(data) => {
                let face = match data.block_face {
                    0 => BlockDirection::Down,
                    2 => BlockDirection::North,
                    3 => BlockDirection::South,
                    4 => BlockDirection::West,
                    5 => BlockDirection::East,
                    _ => BlockDirection::Up,
                };
                let world = player.world();
                let block = world.get_block(&data.block_position);
                let Some(server) = world.server.upgrade() else {
                    return;
                };

                // Clicking air (action 1) names no block
                let block_in_reach = data.action_type.0 != 1
                    && player.can_interact_with_block_at(&data.block_position, 1.0);

                if player.gamemode.load() == GameMode::Spectator {
                    if block_in_reach
                        && let Some(factory) = server.block_registry.get_screen_handler_factory(
                            block,
                            player,
                            &data.block_position,
                            &server,
                            &world,
                        )
                    {
                        player.open_handled_screen(factory.as_ref(), Some(data.block_position));
                    }
                    return;
                }

                if data.action_type.0 == 0 {
                    // Click block
                    if !block_in_reach {
                        self.send_inventory_content(player);
                        return;
                    }
                    let mut held_item = player.inventory().held_item();

                    let result = server.block_registry.use_with_item(
                        block,
                        player,
                        &data.block_position,
                        &BlockHitResult {
                            face: &face,
                            cursor_pos: &data.click_position,
                        },
                        &mut held_item,
                        &EquipmentSlot::MAIN_HAND,
                        &server,
                        &world,
                    );

                    if result.consumes_action() {
                        return;
                    }

                    if matches!(result, BlockActionResult::PassToDefaultBlockAction) {
                        let result = server.block_registry.on_use(
                            block,
                            player,
                            &data.block_position,
                            &BlockHitResult {
                                face: &face,
                                cursor_pos: &data.click_position,
                            },
                            &server,
                            &world,
                        );

                        if result.consumes_action() {
                            return;
                        }
                    }

                    let mut stack = held_item;
                    if !stack.is_empty() {
                        let item_id = stack.item.id;
                        let before = stack.clone();
                        player.increment_stat(
                            pumpkin_data::statistic::StatisticCategory::Used,
                            item_id as i32,
                            1,
                        );
                        let item_result = server.item_registry.use_on_block(
                            &mut stack,
                            player,
                            data.block_position,
                            face,
                            data.click_position,
                            block,
                            &server,
                        );

                        if should_try_block_placement(&item_result) {
                            let item_id = stack.item.id;
                            if let Some(placed_block) = pumpkin_data::Block::from_item_id(item_id) {
                                let dummy_use_item_on =
                                    pumpkin_protocol::java::server::play::SUseItemOn {
                                        hand: VarInt(0),
                                        position: data.block_position,
                                        face: VarInt(i32::from(data.block_face)),
                                        cursor_pos: data.click_position,
                                        inside_block: false,
                                        is_against_world_border: false,
                                        sequence: VarInt(0),
                                    };

                                if let Ok(Some(_)) = server.block_registry.place_block(
                                    player,
                                    placed_block,
                                    &server,
                                    &dummy_use_item_on,
                                    data.block_position,
                                    face,
                                ) && player.gamemode.load() != GameMode::Creative
                                {
                                    stack.decrement(1);
                                }
                            }
                        }
                        if before.is_damageable() && stack.is_empty() {
                            player.increment_stat(
                                pumpkin_data::statistic::StatisticCategory::Broken,
                                item_id as i32,
                                1,
                            );
                            player.world().send_entity_status(
                                player.get_entity(),
                                crate::entity::equipment_break_status(&EquipmentSlot::MAIN_HAND),
                                ActorEventID::None,
                            );
                        }
                        player.inventory().set_held_item(stack);
                    }
                } else if data.action_type.0 == 1 {
                    // Click air / Use item
                    let hand = match data.hand {
                        HandSlot::Mainhand => Hand::Right,
                        HandSlot::Offhand => Hand::Left,
                    };
                    let mut held = player.inventory().get_stack_in_hand(hand);
                    if !held.is_empty() {
                        player.increment_stat(
                            pumpkin_data::statistic::StatisticCategory::Used,
                            held.item.id as i32,
                            1,
                        );
                    }

                    let event = PlayerInteractEvent::new(
                        player,
                        InteractAction::RightClickAir,
                        &pumpkin_data::Block::AIR,
                        None,
                    );

                    let stack_for_use = held.clone();

                    {
                        let mut cooldown_active = false;
                        if let Some(cooldown) = held.get_use_cooldown() {
                            let group = cooldown
                                .cooldown_group
                                .clone()
                                .unwrap_or_else(|| held.item.registry_key.to_string());
                            if player.is_on_cooldown(&group) {
                                cooldown_active = true;
                            }
                        }

                        if !cooldown_active {
                            // Bedrock can repeat click-air while using an item. Do not
                            // restart its server-side use timer on these timed inputs.
                            let already_using =
                                player.living_entity.item_use_time.load(Ordering::Relaxed) > 0
                                    && player
                                        .living_entity
                                        .item_in_use
                                        .lock()
                                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                                        .as_ref()
                                        .is_some_and(|item| {
                                            item.are_items_and_components_equal(&held)
                                        });
                            if !already_using
                                && held.get_data_component::<ConsumableImpl>().is_some()
                            {
                                if held
                                    .get_data_component::<FoodImpl>()
                                    .is_none_or(|food| player.can_eat(food.can_always_eat))
                                {
                                    player.living_entity.set_active_hand(
                                        hand,
                                        held.clone(),
                                        held.get_max_use_time(),
                                    );
                                } else {
                                    // Correct predicted eating when the server's food
                                    // level is already full, even if it has not changed.
                                    self.correct_rejected_food_use(player);
                                }
                            }
                            if let Some(equippable) = held.get_data_component::<EquippableImpl>() {
                                let should_change = {
                                    let inventory = player.inventory();
                                    let equipment_guard = inventory
                                        .entity_equipment
                                        .lock()
                                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                                    let current_equipped = equipment_guard.get(equippable.slot);
                                    !current_equipped.are_items_and_components_equal(&held)
                                };
                                if should_change {
                                    player.enqueue_equipment_change(equippable.slot, &held);

                                    let inventory = player.inventory();
                                    let mut equipment_guard = inventory
                                        .entity_equipment
                                        .lock()
                                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                                    let equip_item = equipment_guard
                                        .equipment
                                        .entry(equippable.slot.clone())
                                        .or_insert_with(|| ItemStack::EMPTY.clone());
                                    if equip_item.is_empty() {
                                        *equip_item = held.clone();
                                        held.decrement_unless_creative(player.gamemode.load(), 1);
                                    } else {
                                        let old_held = held.clone();
                                        held = equip_item.clone();
                                        *equip_item = old_held;
                                    }
                                    drop(equipment_guard);
                                    player.inventory().set_stack_in_hand(hand, held.clone());
                                }
                            }
                        }
                    }

                    send_cancellable_blocking! {{
                        &server;
                        event;
                        'after: {
                            server.item_registry.on_use(&stack_for_use, player, hand);
                        }
                    }}
                }
            }
            TransactionData::UseItemOnEntity(data) => {
                let action = match data.action_type.0 {
                    // Bedrock does not distinguish an entity hit position here. ItemInteract is
                    // therefore exposed as the general Interact action rather than InteractAt.
                    0 | 2 => ActionType::Interact,
                    1 => ActionType::Attack,
                    action => {
                        tracing::warn!("invalid UseItemOnEntity action type {action}");
                        return;
                    }
                };
                let Ok(target_runtime_id) = i32::try_from(data.target_entity_runtime_id.0) else {
                    tracing::warn!(
                        "invalid UseItemOnEntity target runtime ID {}",
                        data.target_entity_runtime_id.0
                    );
                    return;
                };

                // spectators and the dead do not act on entities
                if player.is_spectator() || player.living_entity.is_dead_or_dying() {
                    return;
                }

                let world = player.world();
                let Some(target) = world.get_entity_by_id(target_runtime_id) else {
                    return;
                };
                if !player.can_interact_with_entity(target.as_ref(), 3.0) {
                    return;
                }
                let Some(server) = world.server.upgrade() else {
                    return;
                };

                let mut event = PlayerInteractEntityEvent::new(
                    player,
                    target.clone(),
                    action,
                    None,
                    player.get_entity().is_sneaking(),
                );
                server.plugin_manager.fire_blocking(&server, &mut event);
                if event.cancelled {
                    return;
                }

                match event.action {
                    ActionType::Interact | ActionType::InteractAt => {
                        let mut stack = player.inventory().held_item();
                        let item_id = stack.item.id;
                        let before = stack.clone();
                        let native_interaction = event.target.interact_with_hand(
                            player,
                            &mut stack,
                            pumpkin_util::Hand::Right,
                        );
                        if !native_interaction
                            .unwrap_or_else(|| event.target.interact(player, &mut stack))
                        {
                            server
                                .item_registry
                                .use_on_entity(&mut stack, player, event.target);
                        }
                        if native_interaction.is_none() && !stack.are_equal(&before) {
                            player.increment_stat(
                                pumpkin_data::statistic::StatisticCategory::Used,
                                item_id as i32,
                                1,
                            );
                            if before.is_damageable() && stack.is_empty() {
                                player.increment_stat(
                                    pumpkin_data::statistic::StatisticCategory::Broken,
                                    item_id as i32,
                                    1,
                                );
                                player.world().send_entity_status(
                                    player.get_entity(),
                                    crate::entity::equipment_break_status(
                                        &EquipmentSlot::MAIN_HAND,
                                    ),
                                    ActorEventID::None,
                                );
                            }
                        }
                        player.inventory().set_held_item(stack);
                    }
                    ActionType::Attack => {
                        if crate::net::java::play::attack::check_attack(
                            player,
                            &server,
                            event.target.as_ref(),
                            true,
                        ) == crate::net::java::play::attack::AttackCheck::Allow
                        {
                            player.attack(&event.target);
                        }
                    }
                }
            }
            TransactionData::ReleaseItem(_data) => {
                let item_in_use = player.living_entity.refresh_item_in_use(player.as_ref());
                if let Some(stack) = item_in_use {
                    let Some(server) = player.world().server.upgrade() else {
                        return;
                    };
                    server.item_registry.on_stopped_using(&stack, player);
                }
                player.living_entity.clear_active_hand();
            }
        }

        if packet.legacy_request_id.0 != 0 {
            use pumpkin_protocol::bedrock::client::item_stack_response::{
                CItemStackResponse, ItemStackResponseContainerInfo, ItemStackResponseInfo,
                ItemStackResponseSlotInfo,
            };

            let mut container_infos = Vec::new();
            if result == 0 {
                for update in updates {
                    let container_info = container_infos.iter_mut().find(
                        |info: &&mut ItemStackResponseContainerInfo| {
                            info.full_container_name == update.container_name
                        },
                    );

                    let slot_info = ItemStackResponseSlotInfo {
                        requested_slot: update.slot_id,
                        slot: update.slot_id,
                        amount: update.count,
                        item_stack_net_id: update.stack_id,
                        custom_name: String::new(),
                        filtered_custom_name: String::new(),
                        durability_correction: VarInt(0),
                    };

                    if let Some(info) = container_info {
                        info.slots.push(slot_info);
                    } else {
                        container_infos.push(ItemStackResponseContainerInfo {
                            full_container_name: update.container_name.clone(),
                            slots: vec![slot_info],
                        });
                    }
                }
            }

            self.try_enqueue_client_packet(&CItemStackResponse {
                responses: vec![ItemStackResponseInfo {
                    result,
                    client_request_id: packet.legacy_request_id,
                    containers: container_infos,
                }],
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pumpkin_data::item::Item;
    use pumpkin_protocol::bedrock::server::inventory_transaction::InventoryAction;

    const CONTAINER: u32 = 0;
    const WORLD: u32 = 2;
    /// Player screen slot of the first hotbar slot
    const HOTBAR_0: usize = 36;

    fn action(source_type: u32, slot: u32, old: &ItemStack, new: &ItemStack) -> InventoryAction {
        InventoryAction {
            source_type,
            window_id: (source_type == CONTAINER).then_some(WINDOW_ID_INVENTORY),
            source_flags: (source_type == WORLD).then_some(0),
            inventory_slot: slot,
            old_item: NetworkItemDescriptor::from(old),
            new_item: NetworkItemDescriptor::from(new),
        }
    }

    fn stone(count: u8) -> ItemStack {
        if count == 0 {
            ItemStack::EMPTY.clone()
        } else {
            ItemStack::new(count, &Item::STONE)
        }
    }

    /// The first hotbar slot holds `held`, every other slot is empty.
    fn slots(held: &ItemStack) -> impl Fn(usize) -> ItemStack + '_ {
        move |screen_slot| {
            if screen_slot == HOTBAR_0 {
                held.clone()
            } else {
                ItemStack::EMPTY.clone()
            }
        }
    }

    #[test]
    fn drop_out_of_a_matching_slot_is_taken_from_that_slot() {
        let held = stone(10);
        let changes = checked_inventory_changes(
            &[
                action(CONTAINER, 0, &stone(10), &stone(7)),
                action(WORLD, 0, &stone(0), &stone(3)),
            ],
            slots(&held),
        )
        .unwrap();

        let mut dropped = 0;
        let mut left = None;
        for change in changes {
            match change {
                InventoryChange::Drop(stack) => dropped += stack.item_count,
                InventoryChange::Set { screen_slot, stack } => {
                    assert_eq!(screen_slot, HOTBAR_0);
                    left = Some(stack.item_count);
                }
            }
        }
        assert_eq!((dropped, left), (3, Some(7)));
    }

    #[test]
    fn drop_without_a_slot_that_gives_the_items_is_refused() {
        let empty = stone(0);
        let diamonds = ItemStack::new(64, &Item::DIAMOND);
        assert_eq!(
            checked_inventory_changes(&[action(WORLD, 0, &stone(0), &diamonds)], slots(&empty))
                .err(),
            Some(TransactionRefused)
        );
        // The slot claimed as the source is empty on the server
        assert!(
            checked_inventory_changes(
                &[
                    action(CONTAINER, 0, &diamonds, &stone(0)),
                    action(WORLD, 0, &stone(0), &diamonds),
                ],
                slots(&empty)
            )
            .is_err()
        );
    }

    #[test]
    fn slot_is_never_filled_from_the_client_description() {
        let empty = stone(0);
        let diamonds = ItemStack::new(64, &Item::DIAMOND);
        assert!(
            checked_inventory_changes(&[action(CONTAINER, 0, &stone(0), &diamonds)], slots(&empty))
                .is_err()
        );
        let held = stone(1);
        assert!(
            checked_inventory_changes(&[action(CONTAINER, 0, &stone(1), &diamonds)], slots(&held))
                .is_err()
        );
    }

    #[test]
    fn drop_of_more_than_the_slot_gives_up_is_refused() {
        let held = stone(10);
        for (left, dropped) in [(9, 5), (10, 1), (7, 64), (11, 1)] {
            assert!(
                checked_inventory_changes(
                    &[
                        action(CONTAINER, 0, &stone(10), &stone(left)),
                        action(WORLD, 0, &stone(0), &stone(dropped)),
                    ],
                    slots(&held)
                )
                .is_err(),
                "{left} left, {dropped} dropped"
            );
        }
        // A different item comes out than went in
        assert!(
            checked_inventory_changes(
                &[
                    action(CONTAINER, 0, &stone(10), &stone(9)),
                    action(WORLD, 0, &stone(0), &ItemStack::new(1, &Item::DIAMOND)),
                ],
                slots(&held)
            )
            .is_err()
        );
    }

    #[test]
    fn empty_transaction_changes_nothing() {
        let held = stone(10);
        assert!(
            checked_inventory_changes(&[], slots(&held))
                .unwrap()
                .is_empty()
        );
    }
}
