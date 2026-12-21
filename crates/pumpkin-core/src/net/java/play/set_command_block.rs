#[allow(clippy::wildcard_imports)]
use super::*;

impl JavaClient {
    #[expect(
        clippy::too_many_lines,
        reason = "one flat sequence that follows vanilla's source"
    )]
    pub fn handle_set_command_block(&self, player: &Arc<Player>, command: &SSetCommandBlock<'_>) {
        // Vanilla `ServerPlayer.canUseGameMasterBlocks` (creative and game master permission), refused with a message.
        if !player.is_creative() || player.permission_lvl.load() < PermissionLvl::Two {
            player.send_system_message(&TextComponent::translate("advMode.notAllowed", []));
            return;
        }
        let pos = command.pos;
        let block_entity = player.world().get_block_entity(&pos);
        if let Some(block_entity) = block_entity {
            if block_entity.resource_location() != CommandBlockEntity::ID {
                warn!("Client tried to change Command block but not Command block entity found");
                return;
            }

            let Ok(command_block_mode) = CommandBlockMode::try_from(command.mode) else {
                self.try_kick(&TextComponent::text("Invalid Command block mode"));
                return;
            };

            let _block = player.world().get_block(&pos);
            let old_state_id = player.world().get_block_state_id(&pos);
            let mut props = CommandBlockLikeProperties::from_state_id(old_state_id);

            let block_type = match command_block_mode {
                CommandBlockMode::Chain => Block::CHAIN_COMMAND_BLOCK,
                CommandBlockMode::Repeating => Block::REPEATING_COMMAND_BLOCK,
                CommandBlockMode::Impulse => Block::COMMAND_BLOCK,
            };

            let Some(old_command_block) =
                block_entity.as_any().downcast_ref::<CommandBlockEntity>()
            else {
                return;
            };

            let was_auto = old_command_block.auto.load(Ordering::SeqCst);
            props.conditional = command.is_conditional();

            let new_state_id = props.to_state_id(&block_type);
            player.world().set_block_state(
                &command.pos,
                new_state_id,
                BlockFlags::NOTIFY_ALL | BlockFlags::SKIP_BLOCK_ADDED_CALLBACK,
            );

            let mut cmd = command.command;
            if cmd.starts_with('/') {
                cmd = &cmd[1..];
            }

            let command_block = CommandBlockEntity {
                position: pos,
                powered: old_command_block.powered.load(Ordering::SeqCst).into(),
                condition_met: old_command_block
                    .condition_met
                    .load(Ordering::SeqCst)
                    .into(),
                auto: command.is_automatic().into(),
                dirty: old_command_block.dirty.load(Ordering::SeqCst).into(),
                command: std::sync::Mutex::new(cmd.to_string()),
                // vanilla `if (!trackOutput) setLastOutput(null)`
                last_output: std::sync::Mutex::new(if command.track_output() {
                    old_command_block
                        .last_output
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .clone()
                } else {
                    String::new()
                }),
                track_output: command.track_output().into(),
                success_count: AtomicU32::new(0),
                custom_name: std::sync::Mutex::new(
                    old_command_block
                        .custom_name
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .clone(),
                ),
            };
            player.world().add_block_entity(Arc::new(command_block));

            // vanilla: `advMode.setCommand.success` with the command, only for a non-empty command
            if !command.command.is_empty() {
                let enabled = player
                    .world()
                    .level_info
                    .load()
                    .game_rules
                    .command_blocks_work;
                player.send_system_message(&TextComponent::translate(
                    if enabled {
                        "advMode.setCommand.success"
                    } else {
                        "advMode.setCommand.disabled"
                    },
                    [TextComponent::text(command.command.to_string())],
                ));
            }

            // vanilla `setAutomatic` (marks the condition and schedules for a newly automatic, unpowered impulse/repeating block)
            // followed by `onModeSwitch` (a repeating block that is powered or automatic schedules itself)
            let powered = old_command_block.powered.load(Ordering::SeqCst);
            let newly_auto = !was_auto && command.is_automatic() && !powered;
            crate::block::blocks::command::CommandBlock::auto_loaded(
                &player.world(),
                &pos,
                was_auto,
            );
            if block_type == Block::REPEATING_COMMAND_BLOCK
                && (powered || command.is_automatic())
                && !newly_auto
            {
                player.world().schedule_block_tick(
                    &block_type,
                    pos,
                    1,
                    pumpkin_world::tick::TickPriority::Normal,
                );
            }
        }
    }
}
