#[allow(clippy::wildcard_imports)]
use super::*;
use crate::block::entities::beacon::BeaconBlockEntity;
use pumpkin_data::screen::WindowType;
use pumpkin_inventory::mount_screen_handler::MountScreenHandler;
use pumpkin_inventory::slot::Slot;
use pumpkin_inventory::{
    anvil::anvil_screen_handler::AnvilScreenHandler, beacon_screen_handler::BeaconScreenHandler,
    cartography_table_screen_handler::CartographyTableScreenHandler,
    crafting::crafting_screen_handler::CraftingTableScreenHandler,
    grindstone_screen_handler::GrindstoneScreenHandler, loom_screen_handler::LoomScreenHandler,
    player::player_screen_handler::PlayerScreenHandler,
    smithing_table_screen_handler::SmithingTableScreenHandler,
    stonecutter_screen_handler::StonecutterScreenHandler,
};
use pumpkin_protocol::bedrock::server::item_stack_request::ItemStackRequestSlotInfo;

/// What an item stack request needs from its sender besides the open screen.
pub(crate) trait RequestSender: InventoryPlayer + Sized {
    /// Shows a changed armor or offhand slot of the player screen to other players.
    fn sync_slot_equipment(&self, screen_slot: usize, stack: &ItemStack);

    /// Bedrock item id and aux value a stonecutter recipe network id produces.
    fn stonecutter_output(&self, recipe_id: u32) -> Option<(i16, u32)>;
}

impl RequestSender for Player {
    fn sync_slot_equipment(&self, screen_slot: usize, stack: &ItemStack) {
        self.sync_screen_slot_equipment(screen_slot, stack);
    }

    fn stonecutter_output(&self, recipe_id: u32) -> Option<(i16, u32)> {
        let server = self.world().server.upgrade();
        crate::net::bedrock::recipe::stonecutter_output_for_recipe_id(
            server.as_deref().map(|s| s.recipe_manager.as_ref()),
            recipe_id,
        )
    }
}

impl BedrockClient {
    pub fn handle_item_stack_request(
        &self,
        player: &Arc<Player>,
        packet: pumpkin_protocol::bedrock::server::item_stack_request::SItemStackRequest,
    ) {
        use pumpkin_protocol::bedrock::client::item_stack_response::CItemStackResponse;

        let (responses, inventory_updated) = {
            let current_screen_handler = player
                .current_screen_handler
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clone();
            let mut screen_handler = current_screen_handler
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);

            // a screen whose block or entity is gone or out of reach takes no requests
            let responses = if screen_handler.can_use(player.as_ref()) {
                process_item_stack_requests(&**player, &mut *screen_handler, packet.requests)
            } else {
                packet
                    .requests
                    .into_iter()
                    .map(|request| {
                        pumpkin_protocol::bedrock::client::item_stack_response::ItemStackResponseInfo {
                            result: 1,
                            client_request_id: request.request_id,
                            containers: Vec::new(),
                        }
                    })
                    .collect()
            };

            // Send updates to Java client
            screen_handler.send_content_updates();

            // Collect inventory updates if we modified player inventory; a refused request
            // leaves the client with a prediction to take back
            let mut inventory_updated = responses.iter().any(|response| response.result != 0);
            for response in &responses {
                if response.result == 0 {
                    for info in &response.containers {
                        if info.full_container_name.container_name == ContainerName::Inventory
                            || info.full_container_name.container_name
                                == ContainerName::CombinedHotBarAndInventory
                            || info.full_container_name.container_name == ContainerName::HotBar
                        {
                            inventory_updated = true;
                        }
                    }
                }
            }

            (responses, inventory_updated)
        };

        // Send Bedrock specific responses and updates
        self.try_enqueue_client_packet(&CItemStackResponse { responses });

        if inventory_updated {
            player.update_bedrock_shield_sneaking();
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
    }
}

/// Runs `requests` against the open screen and returns one response each.
#[allow(clippy::too_many_lines)]
pub(crate) fn process_item_stack_requests<S: RequestSender>(
    player: &S,
    screen_handler: &mut dyn ScreenHandler,
    requests: Vec<pumpkin_protocol::bedrock::server::item_stack_request::ItemStackRequest>,
) -> Vec<pumpkin_protocol::bedrock::client::item_stack_response::ItemStackResponseInfo> {
    use pumpkin_protocol::bedrock::client::item_stack_response::{
        ItemStackResponseContainerInfo, ItemStackResponseInfo, ItemStackResponseSlotInfo,
    };
    use pumpkin_protocol::bedrock::server::item_stack_request::ItemStackRequestAction;

    let mut responses = Vec::with_capacity(requests.len());
    for mut request in requests {
        let mut created_item: Option<ItemStack> = None;
        let mut crafting_inputs_consumed = false;
        let mut updates = Vec::new();
        let mut result = 0u8; // 0 = Success, 1 = Error

        if request
            .actions
            .iter()
            .any(|action| names_missing_slot(&*screen_handler, action))
        {
            tracing::debug!("Item stack request names a slot the open screen does not have");
            result = 1;
            request.actions.clear();
        }

        for action in request.actions {
            match action {
                ItemStackRequestAction::CraftCreative {
                    creative_item_id,
                    repetitions: _,
                } => {
                    if !player.is_creative() {
                        tracing::debug!("Creative item requested outside creative mode");
                        result = 1;
                        break;
                    }
                    let index = (creative_item_id.0.saturating_sub(1)) as usize;
                    if index < pumpkin_data::bedrock_creative::CREATIVE_ENTRIES.len() {
                        let entry = pumpkin_data::bedrock_creative::CREATIVE_ENTRIES[index];
                        if let Some(mapping) =
                            pumpkin_data::item::JavaToBedrockItemMapping::from_bedrock(
                                entry.item_id,
                                entry.item_aux_value,
                            )
                        {
                            // One full stack; the following take says how much of it is kept
                            let max_stack = ItemStack::static_new_java(1, mapping.java_item)
                                .get_max_stack_size();
                            created_item = Some(ItemStack::new(max_stack, mapping.java_item));
                        } else {
                            tracing::debug!(
                                "Failed to map bedrock item id {} and data {} to Java item",
                                entry.item_id,
                                entry.item_aux_value
                            );
                            result = 1;
                            break;
                        }
                    } else {
                        tracing::debug!(
                            "Creative item index {} out of bounds (len: {})",
                            index,
                            pumpkin_data::bedrock_creative::CREATIVE_ENTRIES.len()
                        );
                        result = 1;
                        break;
                    }
                }
                ItemStackRequestAction::Take {
                    count,
                    source,
                    destination,
                }
                | ItemStackRequestAction::Place {
                    count,
                    source,
                    destination,
                } => {
                    let created = created_item.is_some();
                    let (Some(from), Some(to)) = (
                        slot_target(&*screen_handler, &source, created),
                        slot_target(&*screen_handler, &destination, created),
                    ) else {
                        result = 1;
                        break;
                    };
                    if from == to {
                        tracing::debug!("Take/Place names one slot as both ends");
                        result = 1;
                        break;
                    }
                    let mut source_stack =
                        get_slot_stack(&*screen_handler, &source, created_item.as_ref());
                    if source_stack.is_empty() {
                        tracing::debug!("Source stack is empty in Take/Place");
                        result = 1;
                        break;
                    }
                    let count = count.min(source_stack.item_count);
                    if count > 0 {
                        let mut dest_stack =
                            get_slot_stack(&*screen_handler, &destination, created_item.as_ref());
                        if dest_stack.is_empty() {
                            dest_stack = source_stack.copy_with_count(count);
                        } else if dest_stack.are_items_and_components_equal(&source_stack)
                            && let Some(merged) = dest_stack.item_count.checked_add(count)
                        {
                            dest_stack.item_count = merged;
                        } else {
                            tracing::debug!(
                                "Destination stack is not compatible with source stack"
                            );
                            result = 1;
                            break;
                        }

                        if !target_accepts(&*screen_handler, to, &dest_stack) {
                            tracing::debug!("Destination does not take the stack");
                            result = 1;
                            break;
                        }

                        let merchant_result = screen_handler.window_type()
                            == Some(pumpkin_data::screen::WindowType::Merchant)
                            && matches!(
                                source.container_name.container_name,
                                ContainerName::CreatedOutput
                                    | ContainerName::TradeResultPreview
                                    | ContainerName::Trade2ResultPreview
                            );
                        if merchant_result {
                            if count != source_stack.item_count {
                                result = 1;
                                break;
                            }
                            let Some(handler) = screen_handler
                                    .as_any_mut()
                                    .downcast_mut::<pumpkin_inventory::merchant::merchant_screen_handler::MerchantScreenHandler>()
                                else {
                                    result = 1;
                                    break;
                                };
                            if !handler.complete_bedrock_trade(player) {
                                result = 1;
                                break;
                            }

                            update_slot_stack(player, handler, &destination, dest_stack.clone());
                            for (container_name, slot_id, screen_slot) in [
                                (ContainerName::Trade2Ingredient1, 4, 0),
                                (ContainerName::Trade2Ingredient2, 5, 1),
                                (ContainerName::Trade2ResultPreview, 50, 2),
                            ] {
                                let stack = screen_stack(&*handler, screen_slot);
                                record_update(
                                    &mut updates,
                                    FullContainerName {
                                        container_name,
                                        dynamic_id: None,
                                    },
                                    slot_id,
                                    &stack,
                                );
                            }
                            record_update(
                                &mut updates,
                                source.container_name.clone(),
                                source.slot_id,
                                ItemStack::EMPTY,
                            );
                            record_update(
                                &mut updates,
                                destination.container_name.clone(),
                                destination.slot_id,
                                &dest_stack,
                            );
                            continue;
                        }

                        if from != SlotTarget::Created
                            && let Some(out_slot) =
                                get_output_screen_slot(&*screen_handler, &source)
                        {
                            let Some(slot) = screen_slot(&*screen_handler, out_slot) else {
                                result = 1;
                                break;
                            };
                            if !slot.can_take_items(player) {
                                result = 1;
                                break;
                            }
                            slot.on_take_item(player, &source_stack);
                            record_specialized_container_input_updates(
                                &*screen_handler,
                                &mut updates,
                            );
                        }

                        source_stack.decrement(count);
                        let source_stack = if source_stack.is_empty() {
                            ItemStack::EMPTY.clone()
                        } else {
                            source_stack
                        };

                        if from == SlotTarget::Created {
                            // What is left stays the product of this request, also when it is nothing
                            created_item = Some(source_stack.clone());
                        } else {
                            update_slot_stack(
                                player,
                                &mut *screen_handler,
                                &source,
                                source_stack.clone(),
                            );
                        }
                        update_slot_stack(
                            player,
                            &mut *screen_handler,
                            &destination,
                            dest_stack.clone(),
                        );

                        record_update(
                            &mut updates,
                            source.container_name.clone(),
                            source.slot_id,
                            &source_stack,
                        );
                        record_update(
                            &mut updates,
                            destination.container_name.clone(),
                            destination.slot_id,
                            &dest_stack,
                        );
                    }
                }
                ItemStackRequestAction::Swap { slot1, slot2 } => {
                    let created = created_item.is_some();
                    let (Some(target1), Some(target2)) = (
                        slot_target(&*screen_handler, &slot1, created),
                        slot_target(&*screen_handler, &slot2, created),
                    ) else {
                        result = 1;
                        break;
                    };
                    if target1 == target2
                        || get_output_screen_slot(&*screen_handler, &slot1).is_some()
                        || get_output_screen_slot(&*screen_handler, &slot2).is_some()
                    {
                        result = 1;
                        break;
                    }

                    let stack1 = get_slot_stack(&*screen_handler, &slot1, created_item.as_ref());
                    let stack2 = get_slot_stack(&*screen_handler, &slot2, created_item.as_ref());
                    let swappable = [(target1, &stack1, &stack2), (target2, &stack2, &stack1)]
                        .into_iter()
                        .all(|(target, leaving, arriving)| {
                            target_releases(&*screen_handler, player, target, leaving)
                                && target_accepts(&*screen_handler, target, arriving)
                        });
                    if !swappable {
                        result = 1;
                        break;
                    }

                    update_slot_stack(player, &mut *screen_handler, &slot1, stack2.clone());
                    update_slot_stack(player, &mut *screen_handler, &slot2, stack1.clone());

                    record_update(
                        &mut updates,
                        slot1.container_name.clone(),
                        slot1.slot_id,
                        &stack2,
                    );
                    record_update(
                        &mut updates,
                        slot2.container_name.clone(),
                        slot2.slot_id,
                        &stack1,
                    );
                }
                ItemStackRequestAction::Drop {
                    count,
                    source,
                    randomly: _,
                } => {
                    let Some(from) = slot_target(&*screen_handler, &source, created_item.is_some())
                    else {
                        result = 1;
                        break;
                    };
                    let mut source_stack =
                        get_slot_stack(&*screen_handler, &source, created_item.as_ref());
                    if source_stack.is_empty() {
                        result = 1;
                        break;
                    }
                    if from != SlotTarget::Created
                        && let Some(out_slot) = get_output_screen_slot(&*screen_handler, &source)
                    {
                        let Some(slot) = screen_slot(&*screen_handler, out_slot) else {
                            result = 1;
                            break;
                        };
                        if !slot.can_take_items(player) {
                            result = 1;
                            break;
                        }
                        slot.on_take_item(player, &source_stack);
                        record_specialized_container_input_updates(&*screen_handler, &mut updates);
                    }
                    let count = count.min(source_stack.item_count);
                    if count > 0 {
                        let dropped_stack = source_stack.copy_with_count(count);
                        player.drop_item(dropped_stack, false);

                        source_stack.decrement(count);
                        let source_stack = if source_stack.is_empty() {
                            ItemStack::EMPTY.clone()
                        } else {
                            source_stack
                        };

                        if from == SlotTarget::Created {
                            created_item = Some(source_stack.clone());
                        } else {
                            update_slot_stack(
                                player,
                                &mut *screen_handler,
                                &source,
                                source_stack.clone(),
                            );
                        }

                        record_update(
                            &mut updates,
                            source.container_name.clone(),
                            source.slot_id,
                            &source_stack,
                        );
                    }
                }
                ItemStackRequestAction::Destroy { count, source }
                | ItemStackRequestAction::Consume { count, source } => {
                    if screen_handler.window_type()
                        == Some(pumpkin_data::screen::WindowType::Merchant)
                        && matches!(
                            source.container_name.container_name,
                            ContainerName::TradeIngredient1
                                | ContainerName::TradeIngredient2
                                | ContainerName::Trade2Ingredient1
                                | ContainerName::Trade2Ingredient2
                        )
                    {
                        // MerchantScreenHandler consumes both payment slots atomically when
                        // Bedrock subsequently takes the CreatedOutput result.
                        continue;
                    }
                    if crafting_inputs_consumed
                        && source.container_name.container_name == ContainerName::CraftingInput
                    {
                        let source_stack =
                            get_slot_stack(&*screen_handler, &source, created_item.as_ref());
                        record_update(
                            &mut updates,
                            source.container_name.clone(),
                            source.slot_id,
                            &source_stack,
                        );
                        continue;
                    }

                    let Some(from) = slot_target(&*screen_handler, &source, created_item.is_some())
                    else {
                        result = 1;
                        break;
                    };
                    let mut source_stack =
                        get_slot_stack(&*screen_handler, &source, created_item.as_ref());
                    if source_stack.is_empty() {
                        result = 1;
                        break;
                    }
                    let count = count.min(source_stack.item_count);
                    if count > 0 {
                        source_stack.decrement(count);
                        let source_stack = if source_stack.is_empty() {
                            ItemStack::EMPTY.clone()
                        } else {
                            source_stack
                        };

                        if from == SlotTarget::Created {
                            created_item = Some(source_stack.clone());
                        } else {
                            update_slot_stack(
                                player,
                                &mut *screen_handler,
                                &source,
                                source_stack.clone(),
                            );
                        }

                        record_update(
                            &mut updates,
                            source.container_name.clone(),
                            source.slot_id,
                            &source_stack,
                        );
                    }
                }
                ItemStackRequestAction::CraftRecipe {
                    recipe_id,
                    repetitions,
                }
                | ItemStackRequestAction::CraftRecipeAuto {
                    recipe_id,
                    repetitions,
                } => {
                    if screen_handler.window_type()
                        == Some(pumpkin_data::screen::WindowType::Merchant)
                    {
                        let Some(handler) = screen_handler
                                .as_any_mut()
                                .downcast_mut::<pumpkin_inventory::merchant::merchant_screen_handler::MerchantScreenHandler>()
                            else {
                                result = 1;
                                break;
                            };
                        let trade = recipe_id.0.saturating_sub(1) as usize;
                        if trade >= handler.offer_count() {
                            result = 1;
                            break;
                        }
                        handler.set_selected_offer(trade);
                        for (container_name, slot_id, screen_slot) in [
                            (ContainerName::Trade2Ingredient1, 4, 0),
                            (ContainerName::Trade2Ingredient2, 5, 1),
                            (ContainerName::Trade2ResultPreview, 50, 2),
                        ] {
                            let stack = screen_stack(&*handler, screen_slot);
                            record_update(
                                &mut updates,
                                FullContainerName {
                                    container_name,
                                    dynamic_id: None,
                                },
                                slot_id,
                                &stack,
                            );
                        }
                        continue;
                    }

                    if screen_handler.window_type()
                        == Some(pumpkin_data::screen::WindowType::Stonecutter)
                    {
                        let Some(handler) = screen_handler
                            .as_any_mut()
                            .downcast_mut::<StonecutterScreenHandler>()
                        else {
                            result = 1;
                            break;
                        };
                        let input_stack = handler.input_inventory.get_stack(0);
                        if input_stack.is_empty() {
                            result = 1;
                            break;
                        }
                        let available = handler.get_available_recipes(&input_stack);
                        let recipe_idx = player
                                    .stonecutter_output(recipe_id.0)
                                    .and_then(|(out_id, out_aux)| {
                                        available.iter().position(|r| {
                                            let item_id = r
                                                .result_id
                                                .strip_prefix("minecraft:")
                                                .unwrap_or(&r.result_id);
                                            pumpkin_data::item::Item::from_registry_key(item_id)
                                                .and_then(|item| {
                                                    pumpkin_data::item::JavaToBedrockItemMapping::from_java_item_id(
                                                        item.id,
                                                    )
                                                })
                                                .is_some_and(|m| {
                                                    m.bedrock_item.id == out_id
                                                        && m.bedrock_data == out_aux
                                                })
                                        })
                                    })
                                    .or_else(|| {
                                        ((recipe_id.0 as usize) < available.len())
                                            .then_some(recipe_id.0 as usize)
                                    });

                        let Some(idx) = recipe_idx else {
                            result = 1;
                            break;
                        };

                        handler.set_selected_recipe(idx as u8);
                        handler.update_output();

                        let Some(output_slot) = screen_slot(&*handler, 1) else {
                            result = 1;
                            break;
                        };
                        let output_stack = output_slot.get_cloned_stack();
                        if output_stack.is_empty() {
                            result = 1;
                            break;
                        }

                        let reps = repetitions.max(1);
                        // Each cut uses one input item, and the product is one stack
                        let Some(total) = output_stack
                            .item_count
                            .checked_mul(reps)
                            .filter(|_| reps <= input_stack.item_count)
                        else {
                            result = 1;
                            break;
                        };
                        created_item = Some(output_stack.copy_with_count(total));

                        for _ in 0..reps {
                            output_slot.on_take_item(player, &output_stack);
                        }
                        crafting_inputs_consumed = true;

                        record_specialized_container_input_updates(&*screen_handler, &mut updates);
                        record_preview_update(
                            &mut updates,
                            ContainerName::StonecutterResultPreview,
                            1,
                            &output_stack,
                        );
                        continue;
                    }

                    if screen_handler.window_type()
                        == Some(pumpkin_data::screen::WindowType::Enchantment)
                    {
                        let button_id = if recipe_id.0 < 3 {
                            recipe_id.0 as i32
                        } else {
                            recipe_id.0.saturating_sub(1) as i32
                        };
                        if (0..3).contains(&button_id)
                            && screen_handler.on_button_click(player, button_id)
                        {
                            let enchanted_item = screen_stack(&*screen_handler, 0);
                            let lapis_item = screen_stack(&*screen_handler, 1);
                            record_update(
                                &mut updates,
                                FullContainerName {
                                    container_name: ContainerName::EnchantingInput,
                                    dynamic_id: None,
                                },
                                0,
                                &enchanted_item,
                            );
                            record_update(
                                &mut updates,
                                FullContainerName {
                                    container_name: ContainerName::EnchantingMaterial,
                                    dynamic_id: None,
                                },
                                1,
                                &lapis_item,
                            );
                        } else {
                            result = 1;
                            break;
                        }
                        continue;
                    }

                    if repetitions > 0 {
                        // Only the player's own 2x2 grid and the crafting table craft this way
                        let is_player = screen_handler.as_any().is::<PlayerScreenHandler>();
                        if !is_player && !screen_handler.as_any().is::<CraftingTableScreenHandler>()
                        {
                            tracing::debug!("Craft requested on a screen without a crafting grid");
                            result = 1;
                            break;
                        }
                        // One full update for the request, however many crafts it holds
                        if !crafting_inputs_consumed {
                            screen_handler.update_to_client();
                        }

                        let grid_size = if is_player { 4 } else { 9 };
                        let bedrock_grid_start = if is_player { 28 } else { 32 };

                        // The result slot and the whole grid behind it
                        let Some(output_slot) = screen_slot(&*screen_handler, 0)
                            .filter(|_| screen_slot(&*screen_handler, grid_size).is_some())
                        else {
                            result = 1;
                            break;
                        };
                        let output_stack = output_slot.get_cloned_stack();

                        if output_stack.is_empty() || repetitions > output_slot.get_max_item_count()
                        {
                            tracing::debug!("Client sent an invalid crafting request");
                            result = 1;
                            break;
                        }

                        // The product is one stack of at most 255 items; ingredients of crafts
                        // that do not fit stay in the grid
                        let repetitions = repetitions.min(u8::MAX / output_stack.item_count);
                        let mut crafted = 0;
                        for _ in 0..repetitions {
                            // The grid has to yield the same result for every craft counted
                            let current = output_slot.get_cloned_stack();
                            if current.item_count != output_stack.item_count
                                || !current.are_items_and_components_equal(&output_stack)
                            {
                                break;
                            }
                            output_slot.on_take_item(player, &output_stack);
                            crafted += output_stack.item_count;
                        }
                        created_item = Some(output_stack.copy_with_count(crafted));
                        crafting_inputs_consumed = true;

                        // Record updates for all grid slots so Bedrock client is notified of consumed ingredients!
                        for i in 0..grid_size {
                            let grid_slot_index = 1 + i;
                            let grid_stack = screen_stack(&*screen_handler, grid_slot_index);
                            record_update(
                                &mut updates,
                                FullContainerName {
                                    container_name: ContainerName::CraftingInput,
                                    dynamic_id: None,
                                },
                                (bedrock_grid_start + i) as u8,
                                &grid_stack,
                            );
                        }
                    }
                }
                ItemStackRequestAction::BeaconPayment {
                    primary_effect_id,
                    secondary_effect_id,
                } => {
                    let Some(beacon_handler) = screen_handler
                        .as_any_mut()
                        .downcast_mut::<BeaconScreenHandler>()
                    else {
                        result = 1;
                        break;
                    };
                    let Some(beacon_entity) = beacon_handler
                        .inventory
                        .as_any()
                        .downcast_ref::<BeaconBlockEntity>()
                    else {
                        result = 1;
                        break;
                    };
                    if beacon_entity
                        .payment
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .is_empty()
                    {
                        result = 1;
                        break;
                    }
                    let levels = beacon_entity.levels.load(Ordering::Relaxed);
                    // Bedrock effect ids are 1-based; the beacon stores registry ids (speed is 0)
                    let primary_id = (primary_effect_id.0 > 0).then_some(primary_effect_id.0 - 1);
                    let secondary_id =
                        (secondary_effect_id.0 > 0).then_some(secondary_effect_id.0 - 1);

                    if BeaconBlockEntity::validate_effects(primary_id, secondary_id, levels) {
                        beacon_entity
                            .primary_effect
                            .store(primary_id.unwrap_or(-1), Ordering::Relaxed);
                        beacon_entity
                            .secondary_effect
                            .store(secondary_id.unwrap_or(-1), Ordering::Relaxed);

                        beacon_entity.remove_stack_specific(0, 1);
                        beacon_entity.mark_dirty();
                        let payment_stack = beacon_entity.get_stack(0);
                        beacon_handler.sync_state();
                        record_update(
                            &mut updates,
                            FullContainerName {
                                container_name: ContainerName::BeaconPayment,
                                dynamic_id: None,
                            },
                            0,
                            &payment_stack,
                        );
                    } else {
                        result = 1;
                        break;
                    }
                }
                ItemStackRequestAction::MineBlock {
                    hotbar_slot,
                    predicted_durability: _,
                    stack_id: _,
                } => {
                    if (0..9).contains(&hotbar_slot.0)
                        && let Some(screen_slot) = map_bedrock_container_slot(
                            &*screen_handler,
                            ContainerName::HotBar,
                            hotbar_slot.0 as u8,
                        )
                    {
                        let current_stack = screen_stack(&*screen_handler, screen_slot);
                        record_update(
                            &mut updates,
                            FullContainerName {
                                container_name: ContainerName::HotBar,
                                dynamic_id: None,
                            },
                            hotbar_slot.0 as u8,
                            &current_stack,
                        );
                    }
                }
                ItemStackRequestAction::Optional {
                    recipe_id: _,
                    filter_string_index,
                } => {
                    if screen_handler.window_type() == Some(pumpkin_data::screen::WindowType::Anvil)
                        && let Some(anvil) = screen_handler
                            .as_any_mut()
                            .downcast_mut::<AnvilScreenHandler>()
                    {
                        let name = if filter_string_index >= 0
                            && (filter_string_index as usize) < request.filter_strings.len()
                        {
                            &request.filter_strings[filter_string_index as usize]
                        } else if let Some(first) = request.filter_strings.first() {
                            first
                        } else {
                            ""
                        };
                        anvil.set_item_name(name, player.has_infinite_materials());
                        let result_stack = anvil.inventory.get_stack(2);
                        record_preview_update(
                            &mut updates,
                            ContainerName::AnvilResultPreview,
                            2,
                            &result_stack,
                        );
                    }
                }
                ItemStackRequestAction::Grindstone {
                    recipe_id: _,
                    repair_cost: _,
                    repetitions: _,
                } => {
                    if screen_handler.window_type()
                        == Some(pumpkin_data::screen::WindowType::Grindstone)
                        && let Some(grindstone) = screen_handler
                            .as_any_mut()
                            .downcast_mut::<GrindstoneScreenHandler>()
                    {
                        grindstone.create_result();
                        let result_stack = grindstone.inventory.get_stack(2);
                        record_preview_update(
                            &mut updates,
                            ContainerName::GrindstoneResultPreview,
                            2,
                            &result_stack,
                        );
                    }
                }
                ItemStackRequestAction::Loom {
                    pattern_id,
                    repetitions: _,
                } => {
                    if screen_handler.window_type() == Some(pumpkin_data::screen::WindowType::Loom)
                        && let Some(loom) = screen_handler
                            .as_any_mut()
                            .downcast_mut::<LoomScreenHandler>()
                    {
                        loom.select_pattern(&pattern_id);
                        let result_stack = loom.output_inventory.get_stack(0);
                        record_preview_update(
                            &mut updates,
                            ContainerName::LoomResultPreview,
                            3,
                            &result_stack,
                        );
                    }
                }
                ItemStackRequestAction::CraftResultsDeprecated { .. }
                | ItemStackRequestAction::CraftReserved { .. }
                | ItemStackRequestAction::Create { .. }
                | ItemStackRequestAction::LabTableCombine
                | ItemStackRequestAction::CraftNonImplemented => {
                    // Successful no-ops to prevent client-side transaction rollbacks
                }
            }
        }

        if result == 0 {
            refresh_specialized_screen_results(
                player,
                &mut *screen_handler,
                &request.filter_strings,
                &mut updates,
            );
        }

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
                        full_container_name: update.container_name,
                        slots: vec![slot_info],
                    });
                }
            }
        }

        responses.push(ItemStackResponseInfo {
            result,
            client_request_id: request.request_id,
            containers: container_infos,
        });
    }

    responses
}

/// Whether `action` names a slot the open screen does not have.
/// Such requests are rejected whole, before any stack changes.
fn names_missing_slot(
    screen_handler: &dyn ScreenHandler,
    action: &pumpkin_protocol::bedrock::server::item_stack_request::ItemStackRequestAction,
) -> bool {
    use pumpkin_protocol::bedrock::server::item_stack_request::ItemStackRequestAction as A;
    let slots = match action {
        A::Take {
            source,
            destination,
            ..
        }
        | A::Place {
            source,
            destination,
            ..
        } => [Some(source), Some(destination)],
        A::Swap { slot1, slot2 } => [Some(slot1), Some(slot2)],
        A::Drop { source, .. } | A::Destroy { source, .. } | A::Consume { source, .. } => {
            [Some(source), None]
        }
        _ => [None, None],
    };
    slots.into_iter().flatten().any(|slot| {
        let name = slot.container_name.container_name;
        // The cursor and a freshly created stack live outside the screen's slots
        !matches!(name, ContainerName::Cursor | ContainerName::CreatedOutput)
            && map_bedrock_container_slot(screen_handler, name, slot.slot_id).is_none()
    })
}

/// Where a slot reference of a request points.
#[derive(Clone, Copy, PartialEq, Eq)]
enum SlotTarget {
    /// The stack a craft action of the same request produced.
    Created,
    Cursor,
    Screen(usize),
}

/// Resolves a slot reference; `created` is whether the request has crafted something.
/// `None` when the open screen has no such slot.
fn slot_target(
    screen_handler: &dyn ScreenHandler,
    slot: &ItemStackRequestSlotInfo,
    created: bool,
) -> Option<SlotTarget> {
    match slot.container_name.container_name {
        ContainerName::Cursor => Some(SlotTarget::Cursor),
        ContainerName::CreatedOutput if created => Some(SlotTarget::Created),
        name => {
            map_bedrock_container_slot(screen_handler, name, slot.slot_id).map(SlotTarget::Screen)
        }
    }
}

/// Whether `stack` as a whole may be put into `target`.
fn target_accepts(
    screen_handler: &dyn ScreenHandler,
    target: SlotTarget,
    stack: &ItemStack,
) -> bool {
    match target {
        SlotTarget::Created => false,
        SlotTarget::Cursor => stack.is_empty() || stack.item_count <= stack.get_max_stack_size(),
        SlotTarget::Screen(index) => screen_slot(screen_handler, index).is_some_and(|slot| {
            stack.is_empty()
                || (slot.can_insert(stack)
                    && stack.item_count <= slot.get_max_item_count_for_stack(stack))
        }),
    }
}

/// Whether the player may take `stack` out of `target`.
fn target_releases(
    screen_handler: &dyn ScreenHandler,
    player: &dyn InventoryPlayer,
    target: SlotTarget,
    stack: &ItemStack,
) -> bool {
    match target {
        SlotTarget::Created => false,
        SlotTarget::Cursor => true,
        SlotTarget::Screen(index) => screen_slot(screen_handler, index)
            .is_some_and(|slot| stack.is_empty() || slot.can_take_items(player)),
    }
}

/// The slot at `index` of the open screen.
fn screen_slot(screen_handler: &dyn ScreenHandler, index: usize) -> Option<Arc<dyn Slot>> {
    screen_handler.get_behaviour().slots.get(index).cloned()
}

/// The stack in slot `index` of the open screen, empty when the screen has no such slot.
fn screen_stack(screen_handler: &dyn ScreenHandler, index: usize) -> ItemStack {
    screen_slot(screen_handler, index)
        .map_or_else(|| ItemStack::EMPTY.clone(), |slot| slot.get_cloned_stack())
}

/// The screen slot a Bedrock container slot names, if the open screen has it.
pub(crate) fn map_bedrock_container_slot(
    screen_handler: &dyn ScreenHandler,
    container_name: ContainerName,
    slot_id: u8,
) -> Option<usize> {
    let index = bedrock_container_slot_index(screen_handler, container_name, slot_id)?;
    let slot = screen_slot(screen_handler, index)?;
    let names_player_inventory = matches!(
        container_name,
        ContainerName::HotBar
            | ContainerName::Inventory
            | ContainerName::CombinedHotBarAndInventory
    );
    // Not every screen ends in the player's 36 slots
    (!names_player_inventory || slot.get_inventory().as_any().is::<PlayerInventory>())
        .then_some(index)
}

#[allow(clippy::too_many_lines)]
fn bedrock_container_slot_index(
    screen_handler: &dyn ScreenHandler,
    container_name: ContainerName,
    slot_id: u8,
) -> Option<usize> {
    let mount_equip_slot = screen_handler
        .as_any()
        .downcast_ref::<MountScreenHandler>()
        .and_then(|mount| mount.bedrock_equip_slot);
    let is_player_screen = screen_handler.window_type().is_none() && mount_equip_slot.is_none();
    let container_slots = screen_handler
        .get_behaviour()
        .slots
        .len()
        .saturating_sub(PlayerInventory::MAIN_SIZE)
        // the crafter's result preview follows the player slots
        .saturating_sub(usize::from(
            screen_handler.window_type() == Some(WindowType::Crafter3x3),
        ));

    if let Some(equip_slot) = mount_equip_slot {
        match container_name {
            ContainerName::HorseEquip => return Some(equip_slot),
            ContainerName::LevelEntity => {
                let slot = slot_id as usize + 1;
                return (slot >= MountScreenHandler::SLOT_INVENTORY_START
                    && slot < container_slots)
                    .then_some(slot);
            }
            _ => {}
        }
    }

    match container_name {
        ContainerName::HotBar if slot_id >= 9 => None,
        ContainerName::HotBar
        | ContainerName::Inventory
        | ContainerName::CombinedHotBarAndInventory => {
            if slot_id < 9 {
                if is_player_screen {
                    Some(36 + slot_id as usize)
                } else {
                    Some(container_slots + 27 + slot_id as usize)
                }
            } else if slot_id < 36 {
                if is_player_screen {
                    Some(slot_id as usize)
                } else {
                    Some(container_slots + (slot_id - 9) as usize)
                }
            } else {
                None
            }
        }
        // Armor and offhand live only on the player's own screen.
        ContainerName::Armor => (is_player_screen && slot_id < 4).then(|| 5 + slot_id as usize),
        ContainerName::Offhand => {
            (is_player_screen && u32::from(slot_id) <= super::OFF_HAND_BEDROCK_SLOT).then_some(45)
        }
        ContainerName::Cursor => None,
        ContainerName::CraftingInput => {
            if is_player_screen {
                if slot_id < 4 {
                    Some(1 + slot_id as usize)
                } else if (28..32).contains(&slot_id) {
                    Some(1 + (slot_id - 28) as usize)
                } else {
                    None
                }
            } else if screen_handler.window_type()
                == Some(pumpkin_data::screen::WindowType::Crafting)
            {
                if slot_id < 9 {
                    Some(1 + slot_id as usize)
                } else if (32..41).contains(&slot_id) {
                    Some(1 + (slot_id - 32) as usize)
                } else {
                    None
                }
            } else {
                None
            }
        }
        ContainerName::CraftingOutputPreview | ContainerName::CreatedOutput => {
            if is_player_screen {
                Some(0)
            } else if let Some(window_type) = screen_handler.window_type() {
                match window_type {
                    pumpkin_data::screen::WindowType::Crafting => Some(0),
                    pumpkin_data::screen::WindowType::Stonecutter => Some(1),
                    pumpkin_data::screen::WindowType::Anvil
                    | pumpkin_data::screen::WindowType::Furnace
                    | pumpkin_data::screen::WindowType::BlastFurnace
                    | pumpkin_data::screen::WindowType::Smoker
                    | pumpkin_data::screen::WindowType::Grindstone
                    | pumpkin_data::screen::WindowType::Merchant
                    | pumpkin_data::screen::WindowType::CartographyTable => Some(2),
                    pumpkin_data::screen::WindowType::Loom
                    | pumpkin_data::screen::WindowType::Smithing => Some(3),
                    _ => None,
                }
            } else {
                None
            }
        }
        ContainerName::AnvilInput => matches!(
            screen_handler.window_type(),
            Some(pumpkin_data::screen::WindowType::Anvil)
        )
        .then_some(0),
        ContainerName::AnvilMaterial => matches!(
            screen_handler.window_type(),
            Some(pumpkin_data::screen::WindowType::Anvil)
        )
        .then_some(1),
        ContainerName::AnvilResultPreview => matches!(
            screen_handler.window_type(),
            Some(pumpkin_data::screen::WindowType::Anvil)
        )
        .then_some(2),
        ContainerName::BeaconPayment => matches!(
            screen_handler.window_type(),
            Some(pumpkin_data::screen::WindowType::Beacon)
        )
        .then_some(0),
        ContainerName::BrewingStandResult => (matches!(
            screen_handler.window_type(),
            Some(pumpkin_data::screen::WindowType::BrewingStand)
        ) && slot_id < 3)
            .then_some(slot_id as usize),
        ContainerName::BrewingStandInput => matches!(
            screen_handler.window_type(),
            Some(pumpkin_data::screen::WindowType::BrewingStand)
        )
        .then_some(3),
        ContainerName::BrewingStandFuel => matches!(
            screen_handler.window_type(),
            Some(pumpkin_data::screen::WindowType::BrewingStand)
        )
        .then_some(4),
        ContainerName::FurnaceIngredient
        | ContainerName::BlastFurnaceIngredient
        | ContainerName::SmokerIngredient => matches!(
            screen_handler.window_type(),
            Some(
                pumpkin_data::screen::WindowType::Furnace
                    | pumpkin_data::screen::WindowType::BlastFurnace
                    | pumpkin_data::screen::WindowType::Smoker
            )
        )
        .then_some(0),
        ContainerName::FurnaceFuel => matches!(
            screen_handler.window_type(),
            Some(
                pumpkin_data::screen::WindowType::Furnace
                    | pumpkin_data::screen::WindowType::BlastFurnace
                    | pumpkin_data::screen::WindowType::Smoker
            )
        )
        .then_some(1),
        ContainerName::FurnaceResult => matches!(
            screen_handler.window_type(),
            Some(
                pumpkin_data::screen::WindowType::Furnace
                    | pumpkin_data::screen::WindowType::BlastFurnace
                    | pumpkin_data::screen::WindowType::Smoker
            )
        )
        .then_some(2),
        ContainerName::EnchantingInput => matches!(
            screen_handler.window_type(),
            Some(pumpkin_data::screen::WindowType::Enchantment)
        )
        .then_some(0),
        ContainerName::EnchantingMaterial => matches!(
            screen_handler.window_type(),
            Some(pumpkin_data::screen::WindowType::Enchantment)
        )
        .then_some(1),
        ContainerName::GrindstoneInput => matches!(
            screen_handler.window_type(),
            Some(pumpkin_data::screen::WindowType::Grindstone)
        )
        .then_some(0),
        ContainerName::GrindstoneAdditional => matches!(
            screen_handler.window_type(),
            Some(pumpkin_data::screen::WindowType::Grindstone)
        )
        .then_some(1),
        ContainerName::GrindstoneResultPreview => matches!(
            screen_handler.window_type(),
            Some(pumpkin_data::screen::WindowType::Grindstone)
        )
        .then_some(2),
        ContainerName::LoomInput => matches!(
            screen_handler.window_type(),
            Some(pumpkin_data::screen::WindowType::Loom)
        )
        .then_some(0),
        ContainerName::LoomDye => matches!(
            screen_handler.window_type(),
            Some(pumpkin_data::screen::WindowType::Loom)
        )
        .then_some(1),
        ContainerName::LoomMaterial => matches!(
            screen_handler.window_type(),
            Some(pumpkin_data::screen::WindowType::Loom)
        )
        .then_some(2),
        ContainerName::LoomResultPreview => matches!(
            screen_handler.window_type(),
            Some(pumpkin_data::screen::WindowType::Loom)
        )
        .then_some(3),
        ContainerName::StonecutterInput => matches!(
            screen_handler.window_type(),
            Some(pumpkin_data::screen::WindowType::Stonecutter)
        )
        .then_some(0),
        ContainerName::StonecutterResultPreview => matches!(
            screen_handler.window_type(),
            Some(pumpkin_data::screen::WindowType::Stonecutter)
        )
        .then_some(1),
        ContainerName::CartographyInput => matches!(
            screen_handler.window_type(),
            Some(pumpkin_data::screen::WindowType::CartographyTable)
        )
        .then_some(0),
        ContainerName::CartographyAdditional => matches!(
            screen_handler.window_type(),
            Some(pumpkin_data::screen::WindowType::CartographyTable)
        )
        .then_some(1),
        ContainerName::CartographyResultPreview => matches!(
            screen_handler.window_type(),
            Some(pumpkin_data::screen::WindowType::CartographyTable)
        )
        .then_some(2),
        ContainerName::SmithingTableTemplate => matches!(
            screen_handler.window_type(),
            Some(pumpkin_data::screen::WindowType::Smithing)
        )
        .then_some(0),
        ContainerName::SmithingTableInput => matches!(
            screen_handler.window_type(),
            Some(pumpkin_data::screen::WindowType::Smithing)
        )
        .then_some(1),
        ContainerName::SmithingTableMaterial => matches!(
            screen_handler.window_type(),
            Some(pumpkin_data::screen::WindowType::Smithing)
        )
        .then_some(2),
        ContainerName::SmithingTableResultPreview => matches!(
            screen_handler.window_type(),
            Some(pumpkin_data::screen::WindowType::Smithing)
        )
        .then_some(3),
        ContainerName::TradeIngredient1 | ContainerName::Trade2Ingredient1 => matches!(
            screen_handler.window_type(),
            Some(pumpkin_data::screen::WindowType::Merchant)
        )
        .then_some(0),
        ContainerName::TradeIngredient2 | ContainerName::Trade2Ingredient2 => matches!(
            screen_handler.window_type(),
            Some(pumpkin_data::screen::WindowType::Merchant)
        )
        .then_some(1),
        ContainerName::TradeResultPreview | ContainerName::Trade2ResultPreview => matches!(
            screen_handler.window_type(),
            Some(pumpkin_data::screen::WindowType::Merchant)
        )
        .then_some(2),
        _ => ((slot_id as usize) < container_slots).then_some(slot_id as usize),
    }
}

pub(crate) struct SlotUpdate {
    pub(crate) container_name: FullContainerName,
    pub(crate) slot_id: u8,
    pub(crate) count: u8,
    pub(crate) stack_id: VarInt,
}

pub(crate) fn record_update(
    updates: &mut Vec<SlotUpdate>,
    container_name: FullContainerName,
    slot_id: u8,
    stack: &ItemStack,
) {
    let count = stack.item_count;
    let stack_id = if stack.is_empty() {
        VarInt(0)
    } else {
        VarInt(stack.uid.get())
    };
    if let Some(existing) = updates
        .iter_mut()
        .find(|u| u.container_name == container_name && u.slot_id == slot_id)
    {
        existing.count = count;
        existing.stack_id = stack_id;
    } else {
        updates.push(SlotUpdate {
            container_name,
            slot_id,
            count,
            stack_id,
        });
    }
}

fn get_slot_stack(
    screen_handler: &dyn ScreenHandler,
    slot_info: &pumpkin_protocol::bedrock::server::item_stack_request::ItemStackRequestSlotInfo,
    created_item: Option<&ItemStack>,
) -> ItemStack {
    if let (ContainerName::CreatedOutput, Some(stack)) =
        (slot_info.container_name.container_name, created_item)
    {
        return stack.clone();
    }
    if slot_info.container_name.container_name == ContainerName::Cursor {
        return screen_handler
            .get_behaviour()
            .cursor_stack
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
    }
    map_bedrock_container_slot(
        screen_handler,
        slot_info.container_name.container_name,
        slot_info.slot_id,
    )
    .map_or_else(
        || ItemStack::EMPTY.clone(),
        |index| screen_stack(screen_handler, index),
    )
}

#[allow(clippy::unreachable)]
fn update_slot_stack<S: RequestSender>(
    player: &S,
    screen_handler: &mut dyn ScreenHandler,
    slot_info: &pumpkin_protocol::bedrock::server::item_stack_request::ItemStackRequestSlotInfo,
    new_stack: ItemStack,
) {
    if slot_info.container_name.container_name == ContainerName::Cursor {
        let mut cursor_lock = screen_handler
            .get_behaviour()
            .cursor_stack
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *cursor_lock = new_stack;
        return;
    }
    if let Some(index) = map_bedrock_container_slot(
        screen_handler,
        slot_info.container_name.container_name,
        slot_info.slot_id,
    ) && let Some(slot) = screen_slot(screen_handler, index)
    {
        let is_player_screen = screen_handler.window_type().is_none();
        if is_player_screen
            && !slot
                .get_cloned_stack()
                .are_items_and_components_equal(&new_stack)
        {
            player.sync_slot_equipment(index, &new_stack);
        }

        slot.set_stack(new_stack.clone());
        screen_handler.set_received_stack(index, new_stack);
    }
}

fn get_output_screen_slot(
    screen_handler: &dyn ScreenHandler,
    source: &ItemStackRequestSlotInfo,
) -> Option<usize> {
    match source.container_name.container_name {
        ContainerName::CreatedOutput | ContainerName::CraftingOutputPreview => {
            map_bedrock_container_slot(
                screen_handler,
                source.container_name.container_name,
                source.slot_id,
            )
        }
        ContainerName::AnvilResultPreview => {
            (screen_handler.window_type() == Some(WindowType::Anvil)).then_some(2)
        }
        ContainerName::GrindstoneResultPreview => {
            (screen_handler.window_type() == Some(WindowType::Grindstone)).then_some(2)
        }
        ContainerName::StonecutterResultPreview => {
            (screen_handler.window_type() == Some(WindowType::Stonecutter)).then_some(1)
        }
        ContainerName::LoomResultPreview => {
            (screen_handler.window_type() == Some(WindowType::Loom)).then_some(3)
        }
        ContainerName::SmithingTableResultPreview => {
            (screen_handler.window_type() == Some(WindowType::Smithing)).then_some(3)
        }
        ContainerName::CartographyResultPreview => {
            (screen_handler.window_type() == Some(WindowType::CartographyTable)).then_some(2)
        }
        ContainerName::FurnaceResult => matches!(
            screen_handler.window_type(),
            Some(WindowType::Furnace | WindowType::BlastFurnace | WindowType::Smoker)
        )
        .then_some(2),
        ContainerName::TradeResultPreview | ContainerName::Trade2ResultPreview => {
            (screen_handler.window_type() == Some(WindowType::Merchant)).then_some(2)
        }
        ContainerName::BrewingStandResult => {
            (matches!(screen_handler.window_type(), Some(WindowType::BrewingStand))
                && source.slot_id < 3)
                .then_some(source.slot_id as usize)
        }
        _ => None,
    }
}

fn record_preview_update(
    updates: &mut Vec<SlotUpdate>,
    container_name: ContainerName,
    screen_slot: u8,
    stack: &ItemStack,
) {
    for slot_id in [0, screen_slot, 50] {
        record_update(
            updates,
            FullContainerName {
                container_name,
                dynamic_id: None,
            },
            slot_id,
            stack,
        );
    }
}

#[allow(clippy::too_many_lines)]
fn record_specialized_container_input_updates(
    screen_handler: &dyn ScreenHandler,
    updates: &mut Vec<SlotUpdate>,
) {
    let Some(window_type) = screen_handler.window_type() else {
        return;
    };
    match window_type {
        WindowType::Anvil => {
            let slot0 = screen_stack(screen_handler, 0);
            let slot1 = screen_stack(screen_handler, 1);
            for slot_id in [0, 1] {
                record_update(
                    updates,
                    FullContainerName {
                        container_name: ContainerName::AnvilInput,
                        dynamic_id: None,
                    },
                    slot_id,
                    &slot0,
                );
                record_update(
                    updates,
                    FullContainerName {
                        container_name: ContainerName::AnvilMaterial,
                        dynamic_id: None,
                    },
                    slot_id,
                    &slot1,
                );
            }
        }
        WindowType::Grindstone => {
            let slot0 = screen_stack(screen_handler, 0);
            let slot1 = screen_stack(screen_handler, 1);
            for slot_id in [0, 1] {
                record_update(
                    updates,
                    FullContainerName {
                        container_name: ContainerName::GrindstoneInput,
                        dynamic_id: None,
                    },
                    slot_id,
                    &slot0,
                );
                record_update(
                    updates,
                    FullContainerName {
                        container_name: ContainerName::GrindstoneAdditional,
                        dynamic_id: None,
                    },
                    slot_id,
                    &slot1,
                );
            }
        }
        WindowType::Stonecutter => {
            let slot0 = screen_stack(screen_handler, 0);
            record_update(
                updates,
                FullContainerName {
                    container_name: ContainerName::StonecutterInput,
                    dynamic_id: None,
                },
                0,
                &slot0,
            );
        }
        WindowType::Loom => {
            let slot0 = screen_stack(screen_handler, 0);
            let slot1 = screen_stack(screen_handler, 1);
            let slot2 = screen_stack(screen_handler, 2);
            for slot_id in [0, 1, 2] {
                record_update(
                    updates,
                    FullContainerName {
                        container_name: ContainerName::LoomInput,
                        dynamic_id: None,
                    },
                    slot_id,
                    &slot0,
                );
                record_update(
                    updates,
                    FullContainerName {
                        container_name: ContainerName::LoomDye,
                        dynamic_id: None,
                    },
                    slot_id,
                    &slot1,
                );
                record_update(
                    updates,
                    FullContainerName {
                        container_name: ContainerName::LoomMaterial,
                        dynamic_id: None,
                    },
                    slot_id,
                    &slot2,
                );
            }
        }
        WindowType::Smithing => {
            let slot0 = screen_stack(screen_handler, 0);
            let slot1 = screen_stack(screen_handler, 1);
            let slot2 = screen_stack(screen_handler, 2);
            for slot_id in [0, 1, 2] {
                record_update(
                    updates,
                    FullContainerName {
                        container_name: ContainerName::SmithingTableTemplate,
                        dynamic_id: None,
                    },
                    slot_id,
                    &slot0,
                );
                record_update(
                    updates,
                    FullContainerName {
                        container_name: ContainerName::SmithingTableInput,
                        dynamic_id: None,
                    },
                    slot_id,
                    &slot1,
                );
                record_update(
                    updates,
                    FullContainerName {
                        container_name: ContainerName::SmithingTableMaterial,
                        dynamic_id: None,
                    },
                    slot_id,
                    &slot2,
                );
            }
        }
        WindowType::CartographyTable => {
            let slot0 = screen_stack(screen_handler, 0);
            let slot1 = screen_stack(screen_handler, 1);
            for slot_id in [0, 1] {
                record_update(
                    updates,
                    FullContainerName {
                        container_name: ContainerName::CartographyInput,
                        dynamic_id: None,
                    },
                    slot_id,
                    &slot0,
                );
                record_update(
                    updates,
                    FullContainerName {
                        container_name: ContainerName::CartographyAdditional,
                        dynamic_id: None,
                    },
                    slot_id,
                    &slot1,
                );
            }
        }
        WindowType::Merchant => {
            let slot0 = screen_stack(screen_handler, 0);
            let slot1 = screen_stack(screen_handler, 1);
            record_update(
                updates,
                FullContainerName {
                    container_name: ContainerName::Trade2Ingredient1,
                    dynamic_id: None,
                },
                4,
                &slot0,
            );
            record_update(
                updates,
                FullContainerName {
                    container_name: ContainerName::Trade2Ingredient2,
                    dynamic_id: None,
                },
                5,
                &slot1,
            );
        }
        _ => {}
    }
}

#[allow(clippy::too_many_lines)]
fn refresh_specialized_screen_results(
    player: &dyn InventoryPlayer,
    screen_handler: &mut dyn ScreenHandler,
    filter_strings: &[String],
    updates: &mut Vec<SlotUpdate>,
) {
    let Some(window_type) = screen_handler.window_type() else {
        return;
    };
    match window_type {
        WindowType::Anvil => {
            if let Some(anvil) = screen_handler
                .as_any_mut()
                .downcast_mut::<AnvilScreenHandler>()
            {
                let has_infinite = player.has_infinite_materials();
                if let Some(name) = filter_strings.first() {
                    anvil.set_item_name(name, has_infinite);
                } else {
                    anvil.create_result(has_infinite);
                }
                let result_stack = anvil.inventory.get_stack(2);
                record_preview_update(updates, ContainerName::AnvilResultPreview, 2, &result_stack);
            }
        }
        WindowType::Grindstone => {
            if let Some(grindstone) = screen_handler
                .as_any_mut()
                .downcast_mut::<GrindstoneScreenHandler>()
            {
                grindstone.create_result();
                let result_stack = grindstone.inventory.get_stack(2);
                record_preview_update(
                    updates,
                    ContainerName::GrindstoneResultPreview,
                    2,
                    &result_stack,
                );
            }
        }
        WindowType::Stonecutter => {
            if let Some(stonecutter) = screen_handler
                .as_any_mut()
                .downcast_mut::<StonecutterScreenHandler>()
            {
                stonecutter.update_output();
                let result_stack = stonecutter.output_inventory.get_stack(0);
                record_preview_update(
                    updates,
                    ContainerName::StonecutterResultPreview,
                    1,
                    &result_stack,
                );
            }
        }
        WindowType::Loom => {
            if let Some(loom) = screen_handler
                .as_any_mut()
                .downcast_mut::<LoomScreenHandler>()
            {
                loom.slots_changed();
                let result_stack = loom.output_inventory.get_stack(0);
                record_preview_update(updates, ContainerName::LoomResultPreview, 3, &result_stack);
            }
        }
        WindowType::Smithing => {
            if let Some(smithing) = screen_handler
                .as_any_mut()
                .downcast_mut::<SmithingTableScreenHandler>()
            {
                smithing.update_output();
                let result_stack = smithing.output_inventory.get_stack(0);
                record_preview_update(
                    updates,
                    ContainerName::SmithingTableResultPreview,
                    3,
                    &result_stack,
                );
            }
        }
        WindowType::CartographyTable => {
            if let Some(cartography) = screen_handler
                .as_any_mut()
                .downcast_mut::<CartographyTableScreenHandler>()
            {
                cartography.slots_changed();
                let result_stack = cartography.output_inventory.get_stack(0);
                record_preview_update(
                    updates,
                    ContainerName::CartographyResultPreview,
                    2,
                    &result_stack,
                );
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pumpkin_data::{item::Item, sound::Sound, statistic::StatisticCategory};
    use pumpkin_inventory::{
        SimpleInventory, build_equipment_slots,
        entity_equipment::EntityEquipment,
        generic_container_screen_handler::{GenericContainerScreenHandler, create_generic_9x3},
        lectern_screen_handler::{LecternController, LecternScreenHandler},
    };
    use pumpkin_protocol::bedrock::server::item_stack_request::{
        ItemStackRequest, ItemStackRequestAction as Action,
    };
    use pumpkin_protocol::java::client::play::{
        CSetContainerContent, CSetContainerProperty, CSetContainerSlot, CSetCursorItem,
        CSetPlayerInventory, CSetSelectedSlot,
    };
    use std::sync::Mutex;

    struct TestSender {
        inventory: Arc<PlayerInventory>,
        creative: bool,
        dropped: Mutex<Vec<ItemStack>>,
    }

    impl TestSender {
        fn new(creative: bool) -> Self {
            Self {
                inventory: Arc::new(PlayerInventory::new(
                    Arc::new(Mutex::new(EntityEquipment::new())),
                    Arc::new(build_equipment_slots()),
                )),
                creative,
                dropped: Mutex::new(Vec::new()),
            }
        }

        fn dropped_count(&self) -> u32 {
            self.dropped
                .lock()
                .unwrap()
                .iter()
                .map(|stack| u32::from(stack.item_count))
                .sum()
        }
    }

    impl InventoryPlayer for TestSender {
        fn as_any(&self) -> &dyn std::any::Any {
            self
        }
        fn drop_item(&self, item: ItemStack, _retain_ownership: bool) {
            self.dropped.lock().unwrap().push(item);
        }
        fn get_inventory(&self) -> Arc<PlayerInventory> {
            self.inventory.clone()
        }
        fn has_infinite_materials(&self) -> bool {
            self.creative
        }
        fn is_creative(&self) -> bool {
            self.creative
        }
        fn experience_level(&self) -> i32 {
            0
        }
        fn add_experience_levels(&self, _levels: i32) {}
        fn enchantment_seed(&self) -> i32 {
            0
        }
        fn set_enchantment_seed(&self, _seed: i32) {}
        fn enqueue_inventory_packet(
            &self,
            _packet: &CSetContainerContent,
            _window_type: Option<WindowType>,
        ) {
        }
        fn enqueue_slot_packet(
            &self,
            _packet: &CSetContainerSlot,
            _window_type: Option<WindowType>,
            _total_slots: usize,
        ) {
        }
        fn enqueue_cursor_packet(&self, _packet: &CSetCursorItem) {}
        fn enqueue_property_packet(
            &self,
            _packet: &CSetContainerProperty,
            _window_type: Option<WindowType>,
        ) {
        }
        fn enqueue_slot_set_packet(&self, _packet: &CSetPlayerInventory) {}
        fn enqueue_set_held_item_packet(&self, _packet: &CSetSelectedSlot) {}
        fn enqueue_equipment_change(&self, _slot: &EquipmentSlot, _stack: &ItemStack) {}
        fn award_experience(&self, _amount: i32) {}
        fn increment_stat(&self, _category: StatisticCategory, _stat_id: i32, _amount: i32) {}
        fn play_block_sound(&self, _sound: Sound, _pitch: f32) {}
    }

    impl RequestSender for TestSender {
        fn sync_slot_equipment(&self, _screen_slot: usize, _stack: &ItemStack) {}
        fn stonecutter_output(&self, _recipe_id: u32) -> Option<(i16, u32)> {
            None
        }
    }

    fn slot(container_name: ContainerName, slot_id: u8) -> ItemStackRequestSlotInfo {
        ItemStackRequestSlotInfo {
            container_name: FullContainerName {
                container_name,
                dynamic_id: None,
            },
            slot_id,
            stack_id: 0,
        }
    }

    /// Runs one request of `actions` and returns its result code: 0 accepted, 1 refused.
    fn run(sender: &TestSender, handler: &mut dyn ScreenHandler, actions: Vec<Action>) -> u8 {
        let responses = process_item_stack_requests(
            sender,
            handler,
            vec![ItemStackRequest {
                request_id: VarInt(1),
                actions,
                filter_strings: Vec::new(),
                filter_cause: 0,
            }],
        );
        responses[0].result
    }

    fn player_screen(sender: &TestSender) -> PlayerScreenHandler {
        PlayerScreenHandler::new(&sender.inventory, None, 0, None)
    }

    fn chest_screen(sender: &TestSender) -> (Arc<SimpleInventory>, GenericContainerScreenHandler) {
        let chest = Arc::new(SimpleInventory::new(27));
        let handler = create_generic_9x3(1, &sender.inventory, chest.clone(), sender);
        (chest, handler)
    }

    struct NoPages;

    impl LecternController for NoPages {
        fn current_page(&self) -> i32 {
            0
        }
        fn set_page(&self, _page: i32) {}
        fn on_book_taken(&self) {}
    }

    #[test]
    fn slot_past_the_end_of_the_hotbar_is_refused() {
        let sender = TestSender::new(false);
        let mut handler = player_screen(&sender);
        sender
            .inventory
            .set_stack(0, ItemStack::new(8, &Item::STONE));

        for slot_id in [200, 10, 255, 9] {
            assert_eq!(
                map_bedrock_container_slot(&handler, ContainerName::HotBar, slot_id),
                None
            );
            let take = Action::Take {
                count: 1,
                source: slot(ContainerName::HotBar, slot_id),
                destination: slot(ContainerName::Cursor, 0),
            };
            assert_eq!(run(&sender, &mut handler, vec![take]), 1);
            let place = Action::Place {
                count: 1,
                source: slot(ContainerName::HotBar, 0),
                destination: slot(ContainerName::HotBar, slot_id),
            };
            assert_eq!(run(&sender, &mut handler, vec![place]), 1);
        }
        assert_eq!(sender.inventory.get_stack(0).item_count, 8);
    }

    #[test]
    fn screen_without_player_slots_has_no_inventory_to_address() {
        let sender = TestSender::new(false);
        let book = Arc::new(SimpleInventory::new(1));
        book.set_stack(0, ItemStack::new(1, &Item::WRITTEN_BOOK));
        let mut handler = LecternScreenHandler::new(1, book.clone(), Arc::new(NoPages));

        for (name, slot_id) in [
            (ContainerName::Inventory, 0),
            (ContainerName::Inventory, 9),
            (ContainerName::Inventory, 35),
            (ContainerName::CombinedHotBarAndInventory, 9),
            (ContainerName::HotBar, 0),
        ] {
            assert_eq!(map_bedrock_container_slot(&handler, name, slot_id), None);
            let take = Action::Take {
                count: 1,
                source: slot(name, slot_id),
                destination: slot(ContainerName::Cursor, 0),
            };
            assert_eq!(run(&sender, &mut handler, vec![take]), 1);
        }
        let craft = Action::CraftRecipe {
            recipe_id: VarUInt(1),
            repetitions: 1,
        };
        assert_eq!(run(&sender, &mut handler, vec![craft]), 1);
        assert_eq!(book.get_stack(0).item_count, 1);
    }

    #[test]
    fn move_to_a_slot_the_screen_lacks_keeps_the_items() {
        let sender = TestSender::new(false);
        let (_chest, mut handler) = chest_screen(&sender);
        sender
            .inventory
            .set_stack(0, ItemStack::new(8, &Item::STONE));

        let place = Action::Place {
            count: 8,
            source: slot(ContainerName::HotBar, 0),
            destination: slot(ContainerName::AnvilInput, 0),
        };
        assert_eq!(run(&sender, &mut handler, vec![place]), 1);
        assert_eq!(sender.inventory.get_stack(0).item_count, 8);
    }

    #[test]
    fn creative_crafting_is_for_creative_mode() {
        let take = || {
            vec![
                Action::CraftCreative {
                    creative_item_id: VarUInt(1),
                    repetitions: 4,
                },
                Action::Take {
                    count: 255,
                    source: slot(ContainerName::CreatedOutput, 50),
                    destination: slot(ContainerName::HotBar, 0),
                },
            ]
        };

        let survival = TestSender::new(false);
        let mut handler = player_screen(&survival);
        assert_eq!(run(&survival, &mut handler, take()), 1);
        assert!(survival.inventory.get_stack(0).is_empty());

        let drop = vec![
            Action::CraftCreative {
                creative_item_id: VarUInt(1),
                repetitions: 1,
            },
            Action::Drop {
                count: 64,
                source: slot(ContainerName::CreatedOutput, 50),
                randomly: false,
            },
        ];
        assert_eq!(run(&survival, &mut handler, drop), 1);
        assert_eq!(survival.dropped_count(), 0);

        let creative = TestSender::new(true);
        let mut handler = player_screen(&creative);
        assert_eq!(run(&creative, &mut handler, take()), 0);
        let stack = creative.inventory.get_stack(0);
        assert!(!stack.is_empty());
        assert!(stack.item_count <= stack.get_max_stack_size());
    }

    #[test]
    fn stack_moved_onto_its_own_slot_is_refused() {
        let sender = TestSender::new(false);
        let mut handler = player_screen(&sender);
        sender
            .inventory
            .set_stack(0, ItemStack::new(32, &Item::STONE));

        // The three names address the same hotbar slot
        for (from, to) in [
            (ContainerName::HotBar, ContainerName::HotBar),
            (ContainerName::HotBar, ContainerName::Inventory),
            (
                ContainerName::CombinedHotBarAndInventory,
                ContainerName::HotBar,
            ),
        ] {
            let place = Action::Place {
                count: 32,
                source: slot(from, 0),
                destination: slot(to, 0),
            };
            assert_eq!(run(&sender, &mut handler, vec![place]), 1);
            assert_eq!(sender.inventory.get_stack(0).item_count, 32);
            let swap = Action::Swap {
                slot1: slot(from, 0),
                slot2: slot(to, 0),
            };
            assert_eq!(run(&sender, &mut handler, vec![swap]), 1);
        }

        *handler.get_behaviour().cursor_stack.lock().unwrap() = ItemStack::new(16, &Item::STONE);
        let take = Action::Take {
            count: 16,
            source: slot(ContainerName::Cursor, 0),
            destination: slot(ContainerName::Cursor, 0),
        };
        assert_eq!(run(&sender, &mut handler, vec![take]), 1);
        assert_eq!(
            handler
                .get_behaviour()
                .cursor_stack
                .lock()
                .unwrap()
                .item_count,
            16
        );
    }

    #[test]
    fn merged_stack_stays_within_the_stack_limit() {
        let sender = TestSender::new(false);
        let mut handler = player_screen(&sender);
        sender
            .inventory
            .set_stack(0, ItemStack::new(40, &Item::STONE));
        sender
            .inventory
            .set_stack(1, ItemStack::new(40, &Item::STONE));
        sender
            .inventory
            .set_stack(2, ItemStack::new(1, &Item::TOTEM_OF_UNDYING));
        sender
            .inventory
            .set_stack(3, ItemStack::new(1, &Item::TOTEM_OF_UNDYING));

        let place = |from, to, count| Action::Place {
            count,
            source: slot(ContainerName::HotBar, from),
            destination: slot(ContainerName::HotBar, to),
        };
        assert_eq!(run(&sender, &mut handler, vec![place(0, 1, 40)]), 1);
        assert_eq!(sender.inventory.get_stack(0).item_count, 40);
        assert_eq!(sender.inventory.get_stack(1).item_count, 40);
        assert_eq!(run(&sender, &mut handler, vec![place(2, 3, 1)]), 1);
        assert_eq!(sender.inventory.get_stack(3).item_count, 1);

        assert_eq!(run(&sender, &mut handler, vec![place(0, 1, 24)]), 0);
        assert_eq!(sender.inventory.get_stack(0).item_count, 16);
        assert_eq!(sender.inventory.get_stack(1).item_count, 64);
    }

    #[test]
    fn crafting_needs_a_crafting_grid() {
        let sender = TestSender::new(false);
        let (chest, mut handler) = chest_screen(&sender);
        chest.set_stack(0, ItemStack::new(16, &Item::DIAMOND));

        let actions = vec![
            Action::CraftRecipe {
                recipe_id: VarUInt(1),
                repetitions: 3,
            },
            Action::Take {
                count: 48,
                source: slot(ContainerName::CreatedOutput, 50),
                destination: slot(ContainerName::HotBar, 0),
            },
        ];
        assert_eq!(run(&sender, &mut handler, actions), 1);
        assert!(sender.inventory.get_stack(0).is_empty());
        assert_eq!(chest.get_stack(0).item_count, 16);
    }

    #[test]
    fn crafted_stack_is_handed_out_once() {
        let sender = TestSender::new(false);
        let mut handler = CraftingTableScreenHandler::new(1, &sender.inventory, None);
        handler.get_behaviour().slots[1].set_stack(ItemStack::new(1, &Item::OAK_LOG));
        let planks = handler.get_behaviour().slots[0].get_cloned_stack();
        assert_eq!(planks.item_count, 4);

        let drop = || Action::Drop {
            count: 4,
            source: slot(ContainerName::CreatedOutput, 50),
            randomly: false,
        };
        let actions = vec![
            Action::CraftRecipe {
                recipe_id: VarUInt(1),
                repetitions: 1,
            },
            drop(),
            drop(),
            drop(),
        ];
        assert_eq!(run(&sender, &mut handler, actions), 1);
        assert_eq!(sender.dropped_count(), 4);
        assert!(
            handler.get_behaviour().slots[1]
                .get_cloned_stack()
                .is_empty()
        );
    }

    #[test]
    fn craft_repetitions_are_limited_by_the_grid() {
        let sender = TestSender::new(false);
        let mut handler = CraftingTableScreenHandler::new(1, &sender.inventory, None);
        handler.get_behaviour().slots[1].set_stack(ItemStack::new(2, &Item::OAK_LOG));

        let craft = |repetitions| {
            vec![
                Action::CraftRecipe {
                    recipe_id: VarUInt(1),
                    repetitions,
                },
                Action::Take {
                    count: 64,
                    source: slot(ContainerName::CreatedOutput, 50),
                    destination: slot(ContainerName::HotBar, 0),
                },
            ]
        };
        assert_eq!(run(&sender, &mut handler, craft(3)), 1);
        assert!(sender.inventory.get_stack(0).is_empty());
        assert_eq!(
            handler.get_behaviour().slots[1]
                .get_cloned_stack()
                .item_count,
            2
        );

        assert_eq!(run(&sender, &mut handler, craft(2)), 0);
        assert_eq!(sender.inventory.get_stack(0).item_count, 8);
        assert!(
            handler.get_behaviour().slots[1]
                .get_cloned_stack()
                .is_empty()
        );
    }

    #[test]
    fn swap_respects_what_a_slot_accepts() {
        let sender = TestSender::new(false);
        let mut handler = player_screen(&sender);
        sender
            .inventory
            .set_stack(0, ItemStack::new(8, &Item::STONE));

        let swap = Action::Swap {
            slot1: slot(ContainerName::HotBar, 0),
            slot2: slot(ContainerName::Armor, 0),
        };
        assert_eq!(run(&sender, &mut handler, vec![swap]), 1);
        assert_eq!(sender.inventory.get_stack(0).item_count, 8);
        assert!(
            handler.get_behaviour().slots[5]
                .get_cloned_stack()
                .is_empty()
        );

        sender
            .inventory
            .set_stack(1, ItemStack::new(3, &Item::DIRT));
        let swap = Action::Swap {
            slot1: slot(ContainerName::HotBar, 0),
            slot2: slot(ContainerName::HotBar, 1),
        };
        assert_eq!(run(&sender, &mut handler, vec![swap]), 0);
        assert_eq!(sender.inventory.get_stack(0).item_count, 3);
        assert_eq!(sender.inventory.get_stack(1).item_count, 8);
    }

    #[test]
    fn result_of_the_next_craft_is_not_taken_with_the_first() {
        let sender = TestSender::new(false);
        let mut handler = CraftingTableScreenHandler::new(1, &sender.inventory, None);
        handler.get_behaviour().slots[1].set_stack(ItemStack::new(2, &Item::OAK_LOG));

        let take = |to| Action::Take {
            count: 4,
            source: slot(ContainerName::CreatedOutput, 50),
            destination: slot(ContainerName::HotBar, to),
        };
        let actions = vec![
            Action::CraftRecipe {
                recipe_id: VarUInt(1),
                repetitions: 1,
            },
            take(0),
            take(1),
        ];
        assert_eq!(run(&sender, &mut handler, actions), 1);
        assert_eq!(sender.inventory.get_stack(0).item_count, 4);
        assert!(sender.inventory.get_stack(1).is_empty());
        assert_eq!(
            handler.get_behaviour().slots[1]
                .get_cloned_stack()
                .item_count,
            1
        );
    }

    #[test]
    fn stonecutter_cuts_no_more_than_its_input() {
        let sender = TestSender::new(false);
        let mut handler = StonecutterScreenHandler::new(1, &sender.inventory, None);
        handler.get_behaviour().slots[0].set_stack(ItemStack::new(1, &Item::STONE));

        let cut = |repetitions| {
            vec![
                Action::CraftRecipe {
                    recipe_id: VarUInt(0),
                    repetitions,
                },
                Action::Take {
                    count: 64,
                    source: slot(ContainerName::CreatedOutput, 50),
                    destination: slot(ContainerName::HotBar, 0),
                },
            ]
        };
        assert_eq!(run(&sender, &mut handler, cut(5)), 1);
        assert!(sender.inventory.get_stack(0).is_empty());
        assert_eq!(
            handler.get_behaviour().slots[0]
                .get_cloned_stack()
                .item_count,
            1
        );

        assert_eq!(run(&sender, &mut handler, cut(1)), 0);
        assert!(!sender.inventory.get_stack(0).is_empty());
        assert!(
            handler.get_behaviour().slots[0]
                .get_cloned_stack()
                .is_empty()
        );
    }

    #[tokio::test]
    async fn crafting_table_maps_bedrock_player_inventory_after_its_ten_slots() {
        let inventory = Arc::new(PlayerInventory::new(
            Arc::new(Mutex::new(EntityEquipment::new())),
            Arc::new(build_equipment_slots()),
        ));
        let handler = CraftingTableScreenHandler::new(1, &inventory, None);

        assert_eq!(
            map_bedrock_container_slot(&handler, ContainerName::Inventory, 26),
            Some(27)
        );
        assert_eq!(
            map_bedrock_container_slot(&handler, ContainerName::HotBar, 0),
            Some(37)
        );
        assert_eq!(
            map_bedrock_container_slot(&handler, ContainerName::CraftingInput, 32),
            Some(1)
        );
        assert_eq!(
            map_bedrock_container_slot(&handler, ContainerName::CraftingInput, 40),
            Some(9)
        );
    }

    #[test]
    fn item_stack_response_uses_the_authoritative_stack_id() {
        let stack = ItemStack::new(3, &Item::SPRUCE_DOOR);
        let container = FullContainerName {
            container_name: ContainerName::Cursor,
            dynamic_id: None,
        };
        let mut updates = Vec::new();

        record_update(&mut updates, container.clone(), 0, &stack);
        assert_eq!(updates[0].count, 3);
        assert_eq!(updates[0].stack_id, VarInt(stack.uid.get()));

        record_update(&mut updates, container, 0, ItemStack::EMPTY);
        assert_eq!(updates[0].count, 0);
        assert_eq!(updates[0].stack_id, VarInt(0));
    }

    #[tokio::test]
    async fn specialized_containers_map_output_slots_correctly() {
        let inventory = Arc::new(PlayerInventory::new(
            Arc::new(Mutex::new(EntityEquipment::new())),
            Arc::new(build_equipment_slots()),
        ));

        let make_slot = |container_name: ContainerName, slot_id: u8| ItemStackRequestSlotInfo {
            container_name: FullContainerName {
                container_name,
                dynamic_id: None,
            },
            slot_id,
            stack_id: 0,
        };

        // Stonecutter
        let stonecutter = StonecutterScreenHandler::new(1, &inventory, None);
        assert_eq!(
            get_output_screen_slot(
                &stonecutter,
                &make_slot(ContainerName::StonecutterResultPreview, 0)
            ),
            Some(1)
        );
        assert_eq!(
            get_output_screen_slot(&stonecutter, &make_slot(ContainerName::CreatedOutput, 0)),
            Some(1)
        );
        assert_eq!(
            get_output_screen_slot(&stonecutter, &make_slot(ContainerName::StonecutterInput, 0)),
            None
        );

        // Anvil
        let anvil_inv = Arc::new(SimpleInventory::new(3));
        let anvil = AnvilScreenHandler::new(1, &inventory, anvil_inv);
        assert_eq!(
            get_output_screen_slot(&anvil, &make_slot(ContainerName::AnvilResultPreview, 0)),
            Some(2)
        );
        assert_eq!(
            get_output_screen_slot(&anvil, &make_slot(ContainerName::CreatedOutput, 0)),
            Some(2)
        );
        assert_eq!(
            get_output_screen_slot(&anvil, &make_slot(ContainerName::AnvilInput, 0)),
            None
        );

        // Grindstone
        let grindstone_inv = Arc::new(SimpleInventory::new(3));
        let grindstone = GrindstoneScreenHandler::new(1, &inventory, grindstone_inv);
        assert_eq!(
            get_output_screen_slot(
                &grindstone,
                &make_slot(ContainerName::GrindstoneResultPreview, 0)
            ),
            Some(2)
        );
        assert_eq!(
            get_output_screen_slot(&grindstone, &make_slot(ContainerName::CreatedOutput, 0)),
            Some(2)
        );

        // Loom
        let loom = LoomScreenHandler::new(1, &inventory);
        assert_eq!(
            get_output_screen_slot(&loom, &make_slot(ContainerName::LoomResultPreview, 0)),
            Some(3)
        );
        assert_eq!(
            get_output_screen_slot(&loom, &make_slot(ContainerName::CreatedOutput, 0)),
            Some(3)
        );

        // Smithing Table
        let smithing = SmithingTableScreenHandler::new(1, &inventory, None);
        assert_eq!(
            get_output_screen_slot(
                &smithing,
                &make_slot(ContainerName::SmithingTableResultPreview, 0)
            ),
            Some(3)
        );
        assert_eq!(
            get_output_screen_slot(&smithing, &make_slot(ContainerName::CreatedOutput, 0)),
            Some(3)
        );

        // Cartography Table
        let cartography = CartographyTableScreenHandler::new(1, &inventory);
        assert_eq!(
            get_output_screen_slot(
                &cartography,
                &make_slot(ContainerName::CartographyResultPreview, 0)
            ),
            Some(2)
        );
        assert_eq!(
            get_output_screen_slot(&cartography, &make_slot(ContainerName::CreatedOutput, 0)),
            Some(2)
        );
    }
}
