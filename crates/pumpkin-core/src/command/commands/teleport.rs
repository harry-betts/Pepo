use std::sync::Arc;

use pumpkin_data::translation;
use pumpkin_util::PermissionLvl;
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::math::vector3::Vector3;
use pumpkin_util::permission::{Permission, PermissionDefault, PermissionRegistry};
use pumpkin_util::text::TextComponent;

use crate::command::argument_builder::{ArgumentBuilder, argument, command, literal};
use crate::command::argument_types::coordinates::Coordinates;
use crate::command::argument_types::coordinates::rotation::RotationArgumentType;
use crate::command::argument_types::coordinates::vec3::Vec3ArgumentType;
use crate::command::argument_types::entity::EntityArgumentType;
use crate::command::argument_types::entity_anchor::{
    EntityAnchor, EntityAnchorArgumentType, EntityAnchorExt,
};
use crate::command::context::command_context::CommandContext;
use crate::command::errors::error_types::CommandErrorType;
use crate::command::node::dispatcher::CommandDispatcher;
use crate::command::node::{CommandExecutor, CommandExecutorResult};
use crate::entity::EntityBase;
use crate::world::World;

const DESCRIPTION: &str = "Teleports entities, including players.";
const PERMISSION: &str = "minecraft:command.teleport";

const ERROR_INVALID_POSITION: CommandErrorType<0> = CommandErrorType::new(
    translation::java::COMMANDS_TELEPORT_INVALIDPOSITION,
    translation::java::COMMANDS_TELEPORT_INVALIDPOSITION,
);

/// Vanilla `TeleportCommand.relatives`: the `Relative` flags a `/tp` to coordinates sends to a player (the position
/// offsets, the matching delta flags and, without a rotation argument, relative rotation).
fn relative_flags(
    location: &Coordinates,
    rotation: Option<&Coordinates>,
) -> Vec<pumpkin_protocol::PositionFlag> {
    use pumpkin_protocol::PositionFlag;
    let (rx, ry, rz) = match location {
        Coordinates::World(v) => (v.x.is_relative(), v.y.is_relative(), v.z.is_relative()),
        Coordinates::Local { .. } => (true, true, true),
    };
    let mut flags = Vec::new();
    for (rel, pos, delta) in [
        (rx, PositionFlag::X, PositionFlag::DeltaX),
        (ry, PositionFlag::Y, PositionFlag::DeltaY),
        (rz, PositionFlag::Z, PositionFlag::DeltaZ),
    ] {
        if rel {
            flags.push(pos);
            flags.push(delta);
        }
    }
    match rotation {
        None => {
            flags.push(PositionFlag::YRot);
            flags.push(PositionFlag::XRot);
        }
        Some(Coordinates::World(v)) => {
            if v.y.is_relative() {
                flags.push(PositionFlag::YRot);
            }
            if v.x.is_relative() {
                flags.push(PositionFlag::XRot);
            }
        }
        Some(Coordinates::Local { .. }) => {}
    }
    flags
}

/// Arms the relative flags for the next teleport packet of a player target.
fn arm_relatives(target: &Arc<dyn EntityBase>, flags: Vec<pumpkin_protocol::PositionFlag>) {
    if let Some(player) = target.get_player() {
        *player
            .pending_teleport_relatives
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(flags);
    }
}

/// Vanilla `Entity.teleportTo`: a passenger leaves its vehicle before the teleport (its passengers travel with it).
fn dismount_for_teleport(entity: &Arc<dyn EntityBase>) {
    if let Some(vehicle) = entity.get_entity().get_vehicle() {
        vehicle
            .get_entity()
            .remove_passenger_before_teleport(entity.get_entity().entity_id);
    }
}

/// Vanilla `TeleportCommand.performTeleport` (end): unless the entity is gliding its vertical velocity is zeroed and it counts as on the ground
/// (a teleported mob that is not moving by itself, e.g. under `NoAI`, still stands on the ground afterwards).
fn finish_teleport(entity: &Arc<dyn EntityBase>) {
    if entity.get_player().is_some() {
        return;
    }
    let living_gliding = entity
        .get_living_entity()
        .is_some_and(|living| living.entity.is_fall_flying());
    if !living_gliding {
        let base = entity.get_entity();
        let mut velocity = base.velocity.load();
        velocity.y = 0.0;
        base.velocity.store(velocity);
        base.on_ground
            .store(true, std::sync::atomic::Ordering::SeqCst);
    }
}

/// Vanilla `Entity.lookAt(anchor, target)`: `Mth.atan2` and the `57.2957763671875` degree factor.
#[expect(clippy::imprecise_flops, reason = "the rounding must match vanilla's")]
fn yaw_pitch_facing_position(
    looking_from: &Vector3<f64>,
    looking_towards: &Vector3<f64>,
) -> (f32, f32) {
    let dx = looking_towards.x - looking_from.x;
    let dy = looking_towards.y - looking_from.y;
    let dz = looking_towards.z - looking_from.z;
    let horizontal = (dx * dx + dz * dz).sqrt();
    let pitch = pumpkin_util::math::wrap_degrees(
        (-(pumpkin_util::math::atan2(dy, horizontal) * 57.295_776_367_187_5)) as f32,
    );
    let yaw = pumpkin_util::math::wrap_degrees(
        (pumpkin_util::math::atan2(dz, dx) * 57.295_776_367_187_5) as f32 - 90.0,
    );
    (yaw, pitch)
}

fn success_key_and_arg(
    targets: &[Arc<dyn EntityBase>],
    single_key: &'static str,
    multiple_key: &'static str,
) -> (&'static str, TextComponent) {
    if targets.len() == 1 {
        (single_key, targets[0].get_display_name())
    } else {
        (multiple_key, TextComponent::text(targets.len().to_string()))
    }
}

struct SelfToPosExecutor;

impl CommandExecutor for SelfToPosExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let entity = context.source.entity_or_err()?;

        let pos = Vec3ArgumentType::get_coordinates(context, "location")?.resolve(&context.source);
        if !World::is_valid(BlockPos(pos.floor_to_i32())) {
            return Err(ERROR_INVALID_POSITION.create_without_context());
        }

        let yaw = entity.get_entity().yaw.load();
        let pitch = entity.get_entity().pitch.load();
        let world = context.source.world();
        dismount_for_teleport(&entity);
        entity.teleport(
            pos,
            Some(pumpkin_util::math::wrap_degrees(yaw)),
            Some(pitch),
            world.clone(),
        );
        finish_teleport(&entity);

        context.source.send_feedback(
            TextComponent::translate_cross(
                translation::java::COMMANDS_TELEPORT_SUCCESS_LOCATION_SINGLE,
                translation::bedrock::COMMANDS_TP_SUCCESS_COORDINATES,
                [
                    entity.get_display_name(),
                    TextComponent::text(format!("{:.6}", pos.x)),
                    TextComponent::text(format!("{:.6}", pos.y)),
                    TextComponent::text(format!("{:.6}", pos.z)),
                ],
            ),
            true,
        );

        Ok(1)
    }
}

struct SelfToEntityExecutor;

impl CommandExecutor for SelfToEntityExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let entity = context.source.entity_or_err()?;

        let destination = EntityArgumentType::get_entity(context, "destination")?;
        let destination_entity = destination.get_entity();
        let pos = destination_entity.pos.load();
        let yaw = destination_entity.yaw.load();
        let pitch = destination_entity.pitch.load();
        let world = destination_entity.world.load_full();

        if !World::is_valid(BlockPos(pos.floor_to_i32())) {
            return Err(ERROR_INVALID_POSITION.create_without_context());
        }

        dismount_for_teleport(&entity);
        entity.teleport(
            pos,
            Some(pumpkin_util::math::wrap_degrees(yaw)),
            Some(pitch),
            world,
        );
        finish_teleport(&entity);

        context.source.send_feedback(
            TextComponent::translate_cross(
                translation::java::COMMANDS_TELEPORT_SUCCESS_ENTITY_SINGLE,
                translation::bedrock::COMMANDS_TP_SUCCESSVICTIM,
                [entity.get_display_name(), destination.get_display_name()],
            ),
            true,
        );

        Ok(1)
    }
}

struct EntitiesToEntityExecutor;

impl CommandExecutor for EntitiesToEntityExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let targets = EntityArgumentType::get_entities(context, "targets")?;
        let destination = EntityArgumentType::get_entity(context, "destination")?;
        let destination_entity = destination.get_entity();
        let pos = destination_entity.pos.load();
        let yaw = destination_entity.yaw.load();
        let pitch = destination_entity.pitch.load();
        let world = destination_entity.world.load_full();

        if !World::is_valid(BlockPos(pos.floor_to_i32())) {
            return Err(ERROR_INVALID_POSITION.create_without_context());
        }

        for target in &targets {
            dismount_for_teleport(target);
            target.teleport(
                pos,
                Some(pumpkin_util::math::wrap_degrees(yaw)),
                Some(pitch),
                world.clone(),
            );
            finish_teleport(target);
        }

        let (key, target_arg) = success_key_and_arg(
            &targets,
            translation::java::COMMANDS_TELEPORT_SUCCESS_ENTITY_SINGLE,
            translation::java::COMMANDS_TELEPORT_SUCCESS_ENTITY_MULTIPLE,
        );
        context.source.send_feedback(
            TextComponent::translate_cross(
                key,
                translation::bedrock::COMMANDS_TP_SUCCESSVICTIM,
                [target_arg, destination.get_display_name()],
            ),
            true,
        );

        Ok(targets.len() as i32)
    }
}

struct EntitiesToPosExecutor;

impl CommandExecutor for EntitiesToPosExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let targets = EntityArgumentType::get_entities(context, "targets")?;
        let location = Vec3ArgumentType::get_coordinates(context, "location")?;
        let pos = location.resolve(&context.source);

        if !World::is_valid(BlockPos(pos.floor_to_i32())) {
            return Err(ERROR_INVALID_POSITION.create_without_context());
        }

        let world = context.source.world();
        for target in &targets {
            let yaw = target.get_entity().yaw.load();
            let pitch = target.get_entity().pitch.load();
            arm_relatives(target, relative_flags(&location, None));
            dismount_for_teleport(target);
            target.teleport(
                pos,
                Some(pumpkin_util::math::wrap_degrees(yaw)),
                Some(pitch),
                world.clone(),
            );
            finish_teleport(target);
        }

        let (key, target_arg) = success_key_and_arg(
            &targets,
            translation::java::COMMANDS_TELEPORT_SUCCESS_LOCATION_SINGLE,
            translation::java::COMMANDS_TELEPORT_SUCCESS_LOCATION_MULTIPLE,
        );
        context.source.send_feedback(
            TextComponent::translate_cross(
                key,
                translation::bedrock::COMMANDS_TP_SUCCESS_COORDINATES,
                [
                    target_arg,
                    TextComponent::text(format!("{:.6}", pos.x)),
                    TextComponent::text(format!("{:.6}", pos.y)),
                    TextComponent::text(format!("{:.6}", pos.z)),
                ],
            ),
            true,
        );

        Ok(targets.len() as i32)
    }
}

struct EntitiesToPosWithRotationExecutor;

impl CommandExecutor for EntitiesToPosWithRotationExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let targets = EntityArgumentType::get_entities(context, "targets")?;
        let location = Vec3ArgumentType::get_coordinates(context, "location")?;
        let pos = location.resolve(&context.source);

        if !World::is_valid(BlockPos(pos.floor_to_i32())) {
            return Err(ERROR_INVALID_POSITION.create_without_context());
        }

        let rotation = RotationArgumentType::get(context, "rotation")?;
        let rot = rotation.rotation(&context.source);
        let yaw = rot.y;
        let pitch = rot.x;
        let world = context.source.world();

        for target in &targets {
            arm_relatives(target, relative_flags(&location, Some(&rotation)));
            dismount_for_teleport(target);
            target.teleport(
                pos,
                Some(pumpkin_util::math::wrap_degrees(yaw)),
                Some(pitch),
                world.clone(),
            );
            finish_teleport(target);
        }

        let (key, target_arg) = success_key_and_arg(
            &targets,
            translation::java::COMMANDS_TELEPORT_SUCCESS_LOCATION_SINGLE,
            translation::java::COMMANDS_TELEPORT_SUCCESS_LOCATION_MULTIPLE,
        );
        context.source.send_feedback(
            TextComponent::translate_cross(
                key,
                translation::bedrock::COMMANDS_TP_SUCCESS_COORDINATES,
                [
                    target_arg,
                    TextComponent::text(format!("{:.6}", pos.x)),
                    TextComponent::text(format!("{:.6}", pos.y)),
                    TextComponent::text(format!("{:.6}", pos.z)),
                ],
            ),
            true,
        );

        Ok(targets.len() as i32)
    }
}

struct EntitiesToPosFacingPosExecutor;

impl CommandExecutor for EntitiesToPosFacingPosExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let targets = EntityArgumentType::get_entities(context, "targets")?;
        let location = Vec3ArgumentType::get_coordinates(context, "location")?;
        let pos = location.resolve(&context.source);

        if !World::is_valid(BlockPos(pos.floor_to_i32())) {
            return Err(ERROR_INVALID_POSITION.create_without_context());
        }

        let facing_pos =
            Vec3ArgumentType::get_coordinates(context, "facingLocation")?.resolve(&context.source);
        let world = context.source.world();

        for target in &targets {
            let eye_offset = match context.source.entity_anchor {
                EntityAnchor::Feet => 0.0,
                EntityAnchor::Eyes => target.get_entity().get_eye_height(),
            };
            let looking_from = Vector3::new(pos.x, pos.y + eye_offset, pos.z);
            let (yaw, pitch) = yaw_pitch_facing_position(&looking_from, &facing_pos);
            arm_relatives(target, relative_flags(&location, None));
            dismount_for_teleport(target);
            target.teleport(
                pos,
                Some(pumpkin_util::math::wrap_degrees(yaw)),
                Some(pitch),
                world.clone(),
            );
            finish_teleport(target);
        }

        let (key, target_arg) = success_key_and_arg(
            &targets,
            translation::java::COMMANDS_TELEPORT_SUCCESS_LOCATION_SINGLE,
            translation::java::COMMANDS_TELEPORT_SUCCESS_LOCATION_MULTIPLE,
        );
        context.source.send_feedback(
            TextComponent::translate_cross(
                key,
                translation::bedrock::COMMANDS_TP_SUCCESS_COORDINATES,
                [
                    target_arg,
                    TextComponent::text(format!("{:.6}", pos.x)),
                    TextComponent::text(format!("{:.6}", pos.y)),
                    TextComponent::text(format!("{:.6}", pos.z)),
                ],
            ),
            true,
        );

        Ok(targets.len() as i32)
    }
}

struct EntitiesToPosFacingEntityExecutor {
    has_anchor: bool,
}

impl CommandExecutor for EntitiesToPosFacingEntityExecutor {
    fn execute(&self, context: &CommandContext) -> CommandExecutorResult {
        let targets = EntityArgumentType::get_entities(context, "targets")?;
        let location = Vec3ArgumentType::get_coordinates(context, "location")?;
        let pos = location.resolve(&context.source);

        if !World::is_valid(BlockPos(pos.floor_to_i32())) {
            return Err(ERROR_INVALID_POSITION.create_without_context());
        }

        let facing_entity = EntityArgumentType::get_entity(context, "facingEntity")?;
        let anchor = if self.has_anchor {
            EntityAnchorArgumentType::get(context, "facingAnchor")?
        } else {
            EntityAnchor::Feet
        };

        let facing_pos = anchor.position_at_entity(facing_entity.get_entity());
        let world = context.source.world();

        for target in &targets {
            let eye_offset = match context.source.entity_anchor {
                EntityAnchor::Feet => 0.0,
                EntityAnchor::Eyes => target.get_entity().get_eye_height(),
            };
            let looking_from = Vector3::new(pos.x, pos.y + eye_offset, pos.z);
            let (yaw, pitch) = yaw_pitch_facing_position(&looking_from, &facing_pos);
            arm_relatives(target, relative_flags(&location, None));
            dismount_for_teleport(target);
            target.teleport(
                pos,
                Some(pumpkin_util::math::wrap_degrees(yaw)),
                Some(pitch),
                world.clone(),
            );
            finish_teleport(target);
        }

        let (key, target_arg) = success_key_and_arg(
            &targets,
            translation::java::COMMANDS_TELEPORT_SUCCESS_LOCATION_SINGLE,
            translation::java::COMMANDS_TELEPORT_SUCCESS_LOCATION_MULTIPLE,
        );
        context.source.send_feedback(
            TextComponent::translate_cross(
                key,
                translation::bedrock::COMMANDS_TP_SUCCESS_COORDINATES,
                [
                    target_arg,
                    TextComponent::text(format!("{:.6}", pos.x)),
                    TextComponent::text(format!("{:.6}", pos.y)),
                    TextComponent::text(format!("{:.6}", pos.z)),
                ],
            ),
            true,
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

    let cmd = command("teleport", DESCRIPTION)
        .requires(PERMISSION)
        .then(argument("location", Vec3ArgumentType::Default).executes(SelfToPosExecutor))
        .then(argument("destination", EntityArgumentType::Entity).executes(SelfToEntityExecutor))
        .then(
            argument("targets", EntityArgumentType::Entities)
                .then(
                    argument("location", Vec3ArgumentType::Default)
                        .executes(EntitiesToPosExecutor)
                        .then(
                            argument("rotation", RotationArgumentType)
                                .executes(EntitiesToPosWithRotationExecutor),
                        )
                        .then(
                            literal("facing")
                                .then(
                                    literal("entity").then(
                                        argument("facingEntity", EntityArgumentType::Entity)
                                            .executes(EntitiesToPosFacingEntityExecutor {
                                                has_anchor: false,
                                            })
                                            .then(
                                                argument("facingAnchor", EntityAnchorArgumentType)
                                                    .executes(EntitiesToPosFacingEntityExecutor {
                                                        has_anchor: true,
                                                    }),
                                            ),
                                    ),
                                )
                                .then(
                                    argument("facingLocation", Vec3ArgumentType::Default)
                                        .executes(EntitiesToPosFacingPosExecutor),
                                ),
                        ),
                )
                .then(
                    argument("destination", EntityArgumentType::Entity)
                        .executes(EntitiesToEntityExecutor),
                ),
        );

    dispatcher.register_with_aliases(cmd, &["tp"]);
}
