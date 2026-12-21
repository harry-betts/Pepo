use pumpkin_data::effect::StatusEffect;
use pumpkin_data::potion::Effect;
use pumpkin_data::translation;
use pumpkin_util::PermissionLvl;
use pumpkin_util::permission::{Permission, PermissionDefault, PermissionRegistry};
use pumpkin_util::text::TextComponent;

use crate::command::argument_builder::{ArgumentBuilder, argument, command, literal};
use crate::command::argument_types::core::bool::BoolArgumentType;
use crate::command::argument_types::core::integer::IntegerArgumentType;
use crate::command::argument_types::entity::EntityArgumentType;
use crate::command::argument_types::resource_or_tag::{
    MOB_EFFECT_REGISTRY, ResourceOrTag, ResourceOrTagArgument,
};
use crate::command::context::command_context::CommandContext;
use crate::command::errors::command_syntax_error::CommandSyntaxError;
use crate::command::errors::error_types::CommandErrorType;
use crate::command::node::dispatcher::CommandDispatcher;
use crate::command::node::{CommandExecutor, CommandExecutorResult};
use crate::entity::EntityBase;
use std::sync::Arc;

const DESCRIPTION: &str = "Adds or removes the status effects of players and other entities.";
const PERMISSION: &str = "minecraft:command.effect";

const ERROR_NOT_PLAYER: CommandErrorType<0> = CommandErrorType::new(
    translation::java::PERMISSIONS_REQUIRES_PLAYER,
    translation::java::PERMISSIONS_REQUIRES_PLAYER,
);

const ERROR_NO_EFFECTS: CommandErrorType<0> = CommandErrorType::new(
    translation::java::COMMANDS_EFFECT_NO_EFFECTS,
    translation::java::COMMANDS_EFFECT_NO_EFFECTS,
);

const ERROR_GIVE_FAILED: CommandErrorType<2> = CommandErrorType::new(
    translation::java::COMMANDS_EFFECT_GIVE_FAILED_SINGLE,
    translation::java::COMMANDS_EFFECT_GIVE_FAILED_SINGLE,
);

const ERROR_GIVE_FAILED_MULTIPLE: CommandErrorType<2> = CommandErrorType::new(
    translation::java::COMMANDS_EFFECT_GIVE_FAILED_MULTIPLE,
    translation::java::COMMANDS_EFFECT_GIVE_FAILED_MULTIPLE,
);

fn get_mob_effect(
    context: &CommandContext,
) -> Result<&'static pumpkin_data::effect::StatusEffect, CommandSyntaxError> {
    let effect = context.get_argument::<ResourceOrTag>("effect")?;
    effect
        .mob_effect()
        .ok_or_else(|| ERROR_NO_EFFECTS.create_without_context())
}

const ERROR_CLEAR_EVERYTHING_FAILED: CommandErrorType<0> = CommandErrorType::new(
    translation::java::COMMANDS_EFFECT_CLEAR_EVERYTHING_FAILED,
    translation::java::COMMANDS_EFFECT_CLEAR_EVERYTHING_FAILED,
);

const ERROR_CLEAR_SPECIFIC_FAILED: CommandErrorType<1> = CommandErrorType::new(
    translation::java::COMMANDS_EFFECT_CLEAR_SPECIFIC_FAILED_SINGLE,
    translation::java::COMMANDS_EFFECT_CLEAR_SPECIFIC_FAILED_SINGLE,
);

const ERROR_CLEAR_SPECIFIC_FAILED_MULTIPLE: CommandErrorType<1> = CommandErrorType::new(
    translation::java::COMMANDS_EFFECT_CLEAR_SPECIFIC_FAILED_MULTIPLE,
    translation::java::COMMANDS_EFFECT_CLEAR_SPECIFIC_FAILED_MULTIPLE,
);

#[derive(Clone, Copy)]
enum Duration {
    Default,
    Specified,
    Infinite,
}

struct GiveExecutor {
    duration: Duration,
    has_amplifier: bool,
    has_hide_particles: bool,
}

impl CommandExecutor for GiveExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let targets = EntityArgumentType::get_entities(context, "targets")?;
        let effect = get_mob_effect(context)?;

        // Vanilla `computeDurationInTicks`: an instantaneous effect takes the given number as ticks (default 1).
        let instantaneous = effect == &StatusEffect::SATURATION
            || effect == &StatusEffect::INSTANT_HEALTH
            || effect == &StatusEffect::INSTANT_DAMAGE;
        let duration_ticks = match self.duration {
            Duration::Default if instantaneous => 1,
            Duration::Default => 30 * 20,
            Duration::Specified if instantaneous => IntegerArgumentType::get(context, "seconds")?,
            Duration::Specified => IntegerArgumentType::get(context, "seconds")? * 20,
            Duration::Infinite => -1,
        };

        let amplifier = if self.has_amplifier {
            IntegerArgumentType::get(context, "amplifier")? as u8
        } else {
            0
        };

        let hide_particles = if self.has_hide_particles {
            BoolArgumentType::get(context, "hideParticles")?
        } else {
            false
        };

        // Vanilla `CommandResponseTracker`: the feedback names the only successful target,
        // else counts the successful ones.
        let mut successes = 0;
        let mut succeeded = None;

        for target in &targets {
            let Some(living) = target.get_living_entity() else {
                continue;
            };
            // Vanilla `LivingEntity.addEffect` merges with an active effect (a longer duration or a higher
            // amplifier replaces it) and the command counts the targets whose effect changed.
            let snapshot = |l: &crate::entity::living::LivingEntity| {
                l.get_effect(effect).map(|e| {
                    (
                        e.duration,
                        e.amplifier,
                        e.show_particles,
                        e.show_icon,
                        e.ambient,
                    )
                })
            };
            let before = snapshot(living);
            let new_effect = Effect {
                effect_type: effect,
                duration: duration_ticks,
                amplifier,
                ambient: false,
                show_particles: !hide_particles,
                // vanilla `new MobEffectInstance(effect, duration, amplifier, false, visible)`: showIcon = visible
                show_icon: !hide_particles,
                blend: false,
            };
            if let Some(player) = target.get_player() {
                player.add_effect(new_effect);
            } else {
                living.add_effect(new_effect);
            }
            if instantaneous || before != snapshot(living) {
                successes += 1;
                succeeded = Some(target);
            }
        }

        let Some(succeeded) = succeeded else {
            let effect_count = TextComponent::text("1");
            return Err(if let [target] = targets.as_slice() {
                ERROR_GIVE_FAILED.create_without_context(effect_count, target.get_display_name())
            } else {
                ERROR_GIVE_FAILED_MULTIPLE.create_without_context(
                    effect_count,
                    TextComponent::text(targets.len().to_string()),
                )
            });
        };

        if successes == 1 {
            context.source.send_feedback(
                TextComponent::translate_cross(
                    translation::java::COMMANDS_EFFECT_GIVE_SUCCESS_SINGLE,
                    translation::java::COMMANDS_EFFECT_GIVE_SUCCESS_SINGLE,
                    [
                        TextComponent::text(successes.to_string()),
                        succeeded.get_display_name(),
                    ],
                ),
                true,
            );
        } else {
            context.source.send_feedback(
                TextComponent::translate_cross(
                    translation::java::COMMANDS_EFFECT_GIVE_SUCCESS_MULTIPLE,
                    translation::java::COMMANDS_EFFECT_GIVE_SUCCESS_MULTIPLE,
                    [
                        TextComponent::text(successes.to_string()),
                        TextComponent::text(successes.to_string()),
                    ],
                ),
                true,
            );
        }

        Ok(successes)
    }
}

enum ClearMode {
    SelfAll,
    TargetsAll,
    TargetsSpecific,
}

struct ClearExecutor(ClearMode);

impl CommandExecutor for ClearExecutor {
    #[expect(
        clippy::too_many_lines,
        reason = "one flat sequence that follows vanilla's source"
    )]
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let targets = match self.0 {
            ClearMode::SelfAll => {
                let player = context
                    .source
                    .output
                    .as_player()
                    .ok_or_else(|| ERROR_NOT_PLAYER.create_without_context())?;
                vec![player as Arc<dyn EntityBase>]
            }
            ClearMode::TargetsAll | ClearMode::TargetsSpecific => {
                EntityArgumentType::get_entities(context, "targets")?
            }
        };

        match self.0 {
            ClearMode::SelfAll | ClearMode::TargetsAll => {
                let mut succeeded_clears = 0;
                let mut succeeded = None;
                for target in &targets {
                    let Some(living) = target.get_living_entity() else {
                        continue;
                    };
                    let has_effects = !living
                        .active_effects
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .is_empty();
                    if has_effects {
                        if let Some(player) = target.get_player() {
                            player.remove_all_effects();
                        } else {
                            let all: Vec<_> = living
                                .active_effects
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner)
                                .keys()
                                .copied()
                                .collect();
                            for e in all {
                                living.remove_effect(e);
                            }
                        }
                        succeeded_clears += 1;
                        succeeded = Some(target);
                    }
                }

                let Some(succeeded) = succeeded else {
                    return Err(ERROR_CLEAR_EVERYTHING_FAILED.create_without_context());
                };

                if succeeded_clears == 1 {
                    context.source.send_feedback(
                        TextComponent::translate_cross(
                            translation::java::COMMANDS_EFFECT_CLEAR_EVERYTHING_SUCCESS_SINGLE,
                            translation::java::COMMANDS_EFFECT_CLEAR_EVERYTHING_SUCCESS_SINGLE,
                            [succeeded.get_display_name()],
                        ),
                        true,
                    );
                } else {
                    context.source.send_feedback(
                        TextComponent::translate_cross(
                            translation::java::COMMANDS_EFFECT_CLEAR_EVERYTHING_SUCCESS_MULTIPLE,
                            translation::java::COMMANDS_EFFECT_CLEAR_EVERYTHING_SUCCESS_MULTIPLE,
                            [TextComponent::text(succeeded_clears.to_string())],
                        ),
                        true,
                    );
                }
                Ok(succeeded_clears)
            }
            ClearMode::TargetsSpecific => {
                let effect = get_mob_effect(context)?;
                let mut succeeded_clears = 0;
                let mut succeeded = None;
                for target in &targets {
                    let Some(living) = target.get_living_entity() else {
                        continue;
                    };
                    if living.has_effect(effect) {
                        if let Some(player) = target.get_player() {
                            player.remove_effect(effect);
                        } else {
                            living.remove_effect(effect);
                        }
                        succeeded_clears += 1;
                        succeeded = Some(target);
                    }
                }

                let Some(succeeded) = succeeded else {
                    return Err(if let [target] = targets.as_slice() {
                        ERROR_CLEAR_SPECIFIC_FAILED
                            .create_without_context(target.get_display_name())
                    } else {
                        ERROR_CLEAR_SPECIFIC_FAILED_MULTIPLE
                            .create_without_context(TextComponent::text(targets.len().to_string()))
                    });
                };

                if succeeded_clears == 1 {
                    context.source.send_feedback(
                        TextComponent::translate_cross(
                            translation::java::COMMANDS_EFFECT_CLEAR_SPECIFIC_SUCCESS_SINGLE,
                            translation::java::COMMANDS_EFFECT_CLEAR_SPECIFIC_SUCCESS_SINGLE,
                            [
                                TextComponent::text(succeeded_clears.to_string()),
                                succeeded.get_display_name(),
                            ],
                        ),
                        true,
                    );
                } else {
                    context.source.send_feedback(
                        TextComponent::translate_cross(
                            translation::java::COMMANDS_EFFECT_CLEAR_SPECIFIC_SUCCESS_MULTIPLE,
                            translation::java::COMMANDS_EFFECT_CLEAR_SPECIFIC_SUCCESS_MULTIPLE,
                            [
                                TextComponent::text(succeeded_clears.to_string()),
                                TextComponent::text(succeeded_clears.to_string()),
                            ],
                        ),
                        true,
                    );
                }
                Ok(succeeded_clears)
            }
        }
    }
}

pub fn register(dispatcher: &mut CommandDispatcher, registry: &PermissionRegistry) {
    registry.register_permission_or_panic(Permission::new(
        PERMISSION,
        DESCRIPTION,
        PermissionDefault::Op(PermissionLvl::Two),
    ));

    let seconds_node = argument("seconds", IntegerArgumentType::new(1, 1_000_000))
        .executes(GiveExecutor {
            duration: Duration::Specified,
            has_amplifier: false,
            has_hide_particles: false,
        })
        .then(
            argument("amplifier", IntegerArgumentType::new(0, 255))
                .executes(GiveExecutor {
                    duration: Duration::Specified,
                    has_amplifier: true,
                    has_hide_particles: false,
                })
                .then(
                    argument("hideParticles", BoolArgumentType).executes(GiveExecutor {
                        duration: Duration::Specified,
                        has_amplifier: true,
                        has_hide_particles: true,
                    }),
                ),
        );

    let infinite_node = literal("infinite")
        .executes(GiveExecutor {
            duration: Duration::Infinite,
            has_amplifier: false,
            has_hide_particles: false,
        })
        .then(
            argument("amplifier", IntegerArgumentType::new(0, 255))
                .executes(GiveExecutor {
                    duration: Duration::Infinite,
                    has_amplifier: true,
                    has_hide_particles: false,
                })
                .then(
                    argument("hideParticles", BoolArgumentType).executes(GiveExecutor {
                        duration: Duration::Infinite,
                        has_amplifier: true,
                        has_hide_particles: true,
                    }),
                ),
        );

    let give_node = literal("give").then(
        argument("targets", EntityArgumentType::Entities).then(
            argument("effect", ResourceOrTagArgument(MOB_EFFECT_REGISTRY.clone()))
                .executes(GiveExecutor {
                    duration: Duration::Default,
                    has_amplifier: false,
                    has_hide_particles: false,
                })
                .then(seconds_node)
                .then(infinite_node),
        ),
    );

    let clear_node = literal("clear")
        .executes(ClearExecutor(ClearMode::SelfAll))
        .then(
            argument("targets", EntityArgumentType::Entities)
                .executes(ClearExecutor(ClearMode::TargetsAll))
                .then(
                    argument("effect", ResourceOrTagArgument(MOB_EFFECT_REGISTRY.clone()))
                        .executes(ClearExecutor(ClearMode::TargetsSpecific)),
                ),
        );

    dispatcher.register(
        command("effect", DESCRIPTION)
            .requires(PERMISSION)
            .then(clear_node)
            .then(give_node),
    );
}
