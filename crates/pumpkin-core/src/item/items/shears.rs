use std::any::Any;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use crate::block::registry::BlockActionResult;
use crate::entity::item::ItemEntity;
use crate::entity::mob::skeleton::bogged::BoggedSkeletonEntity;
use crate::entity::mob::sulfur_cube::SulfurCubeEntity;
use crate::entity::passive::copper_golem::CopperGolemEntity;
use crate::entity::passive::mooshroom::MooshroomEntity;
use crate::entity::passive::sheep::SheepEntity;
use crate::entity::passive::snow_golem::SnowGolemEntity;
use crate::entity::player::Player;
use crate::entity::{Entity, EntityBase};
use crate::item::{ItemBehaviour, ItemMetadata};
use crate::server::Server;
use pumpkin_data::BlockId;
use pumpkin_data::block_properties::BeeNestLikeProperties;
use pumpkin_data::block_properties::BlockProperties;
use pumpkin_data::block_properties::CaveVinesLikeProperties;
use pumpkin_data::block_properties::KelpLikeProperties;
use pumpkin_data::entity::EntityType;
use pumpkin_data::game_event::GameEvent;
use pumpkin_data::item::Item;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::sound::{Sound, SoundCategory};
use pumpkin_data::{Block, BlockDirection, BlockStateId};
use pumpkin_util::math::boundingbox::{BoundingBox, EntityDimensions};
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::math::vector3::Vector3;
use pumpkin_world::world::BlockFlags;

pub struct ShearsItem;

/// Vanilla `Entity.shearOffAllLeashConnections`: drops the leash of the entity and of everything leashed to it.
#[expect(
    clippy::useless_let_if_seq,
    reason = "the branches follow vanilla's statements"
)]
pub(crate) fn shear_off_all_leashes(target: &dyn EntityBase, category: SoundCategory) -> bool {
    let entity = target.get_entity();
    let world = entity.world.load_full();
    let pos = entity.pos.load();
    let holder_of = |leashed: &Entity| {
        leashed
            .leashed_to
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
            .and_then(std::sync::Weak::upgrade)
    };
    let drop_leash = |leashed: &Entity| {
        leashed.unleash();
        leashed.spawn_at_location(ItemStack::new(1, &Item::LEAD));
    };

    let mut sheared = false;
    if holder_of(entity).is_some() {
        drop_leash(entity);
        sheared = true;
    }
    let search = BoundingBox::new_from_pos(
        pos.x,
        pos.y - 16.0,
        pos.z,
        &EntityDimensions {
            width: 32.0,
            height: 32.0,
            eye_height: 16.0,
        },
    );
    for other in world.get_entities_at_box(&search) {
        let leashed = other.get_entity();
        if leashed.entity_id != entity.entity_id
            && holder_of(leashed).is_some_and(|h| h.get_entity().entity_id == entity.entity_id)
        {
            drop_leash(leashed);
            sheared = true;
        }
    }

    if sheared {
        world.play_sound(Sound::ItemShearsSnip, category, &pos);
        world.emit_game_event(GameEvent::Shear.name(), pos);
    }
    sheared
}

/// Vanilla `Shearable` entities as the dispenser sees them: shears the target when it is ready.
pub(crate) fn shear_shearable(
    target: &dyn EntityBase,
    category: SoundCategory,
    tool: &ItemStack,
) -> bool {
    let entity = target.get_entity();
    if !entity.is_alive() {
        return false;
    }
    let is_baby = entity.age.load(Ordering::Relaxed) < 0;
    let any = target.cast_any();
    if let Some(sheep) = any.downcast_ref::<SheepEntity>() {
        if !sheep.ready_for_shearing() {
            return false;
        }
        sheep.shear(category, tool);
    } else if let Some(mooshroom) = any.downcast_ref::<MooshroomEntity>() {
        if is_baby {
            return false;
        }
        mooshroom.shear(category, tool);
    } else if let Some(bogged) = any.downcast_ref::<BoggedSkeletonEntity>() {
        if !bogged.ready_for_shearing() {
            return false;
        }
        bogged.shear(category, tool);
    } else if let Some(golem) = any.downcast_ref::<SnowGolemEntity>() {
        if !golem.has_pumpkin() {
            return false;
        }
        golem.shear(category, tool);
    } else if let Some(golem) = any.downcast_ref::<CopperGolemEntity>() {
        if !golem.ready_for_shearing() {
            return false;
        }
        golem.shear(category);
    } else if let Some(cube) = any.downcast_ref::<SulfurCubeEntity>() {
        // Vanilla `SulfurCube.readyForShearing`: a body item and not primed.
        if !cube.has_body_item() || cube.is_primed() {
            return false;
        }
        cube.shear();
    } else {
        return false;
    }
    true
}

impl ItemMetadata for ShearsItem {
    fn ids() -> Box<[u16]> {
        Box::new([Item::SHEARS.id])
    }
}

impl ItemBehaviour for ShearsItem {
    fn use_on_block(
        &self,
        item: &mut ItemStack,
        player: &Player,
        location: BlockPos,
        face: BlockDirection,
        _cursor_pos: Vector3<f32>,
        block: &Block,
        _server: &Server,
    ) -> BlockActionResult {
        let world = player.world();
        let state_id = world.get_block_state_id(&location);

        if handle_growing_plant(item, player, &location, block, state_id) {
            return BlockActionResult::Success;
        }

        if handle_beehive(item, player, &location, block, state_id) {
            return BlockActionResult::Success;
        }

        if handle_pumpkin(item, player, &location, face, block) {
            BlockActionResult::Success
        } else {
            BlockActionResult::Pass
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

fn handle_growing_plant(
    item: &mut ItemStack,
    player: &Player,
    location: &BlockPos,
    block: &Block,
    state_id: BlockStateId,
) -> bool {
    let new_state_id = if KelpLikeProperties::handles_block_id(block.id) {
        let mut props = KelpLikeProperties::from_state_id(state_id);
        if props.age >= 25 {
            return false;
        }
        props.age = 25;
        props.to_state_id(block)
    } else if CaveVinesLikeProperties::handles_block_id(block.id) {
        let mut props = CaveVinesLikeProperties::from_state_id(state_id);
        if props.age >= 25 {
            return false;
        }
        props.age = 25;
        props.to_state_id(block)
    } else {
        return false;
    };

    let world = player.world();
    world.set_block_state(location, new_state_id, BlockFlags::NOTIFY_ALL);
    world.emit_game_event(GameEvent::BlockChange.name(), location.to_centered_f64());
    world.play_sound(
        Sound::BlockGrowingPlantCrop,
        SoundCategory::Blocks,
        &location.to_centered_f64(),
    );
    if player.gamemode.load() != pumpkin_util::GameMode::Creative {
        let _ = item.damage_item(1);
    }
    true
}

fn handle_beehive(
    item: &mut ItemStack,
    player: &Player,
    location: &BlockPos,
    block: &Block,
    state_id: BlockStateId,
) -> bool {
    if !BeeNestLikeProperties::handles_block_id(block.id) {
        return false;
    }

    let mut props = BeeNestLikeProperties::from_state_id(state_id);

    if props.honey_level != 5 {
        return false;
    }

    let world = player.world();
    let drop_pos = location.to_centered_f64();
    let mut drops = world
        .get_loot_table("minecraft:harvest/beehive")
        .map_or_else(
            || vec![ItemStack::new(3, &Item::HONEYCOMB)],
            |handle| {
                let params = crate::world::loot::LootContextParameters {
                    world: Some(&world),
                    position: Some(drop_pos),
                    block_state: Some(pumpkin_data::BlockState::from_id(state_id)),
                    this_entity: Some(player as &dyn crate::entity::EntityBase),
                    tool: Some(item.clone()),
                    ..Default::default()
                };
                crate::world::loot::generate_loot_from_handle(&handle, 0, &params)
            },
        );
    if let Some(player_arc) = world.get_player_by_uuid(player.gameprofile.id)
        && let Some(server) = world.server.upgrade()
    {
        let mut event =
            crate::plugin::api::events::player::player_harvest_block::PlayerHarvestBlockEvent {
                player: player_arc,
                block_pos: *location,
                harvested_items: drops.clone(),
                cancelled: false,
            };
        server.plugin_manager.fire_blocking(&server, &mut event);
        if event.cancelled {
            return false;
        }
        drops = event.harvested_items;
    }

    crate::block::blocks::beehive::disturb_for_harvest(&world, location, player);
    props.honey_level = 0;
    let new_state_id = props.to_state_id(block);

    world.set_block_state(location, new_state_id, BlockFlags::NOTIFY_ALL);
    world.play_sound(
        Sound::BlockBeehiveShear,
        SoundCategory::Blocks,
        &location.to_centered_f64(),
    );

    for drop_item in drops {
        let item_entity = Arc::new(ItemEntity::new(
            Entity::new(world.clone(), drop_pos, &EntityType::ITEM),
            drop_item,
        ));
        world.spawn_entity(item_entity);
    }
    if player.gamemode.load() != pumpkin_util::GameMode::Creative {
        let _ = item.damage_item(1);
    }
    true
}

fn handle_pumpkin(
    item: &mut ItemStack,
    player: &Player,
    location: &BlockPos,
    face: BlockDirection,
    block: &Block,
) -> bool {
    if block.id == BlockId::PUMPKIN {
        let world = player.world();
        let mut props = pumpkin_data::block_properties::WallTorchLikeProperties::default(
            &Block::CARVED_PUMPKIN,
        );
        props.facing = face.to_horizontal_facing().unwrap_or_else(|| {
            player
                .living_entity
                .entity
                .get_horizontal_facing()
                .opposite()
        });
        world.set_block_state(
            location,
            props.to_state_id(&Block::CARVED_PUMPKIN),
            BlockFlags::NOTIFY_ALL,
        );
        world.play_sound(
            Sound::BlockPumpkinCarve,
            SoundCategory::Blocks,
            &location.to_centered_f64(),
        );

        let drop_pos = location.to_centered_f64();
        let drops = world.get_loot_table("minecraft:carve/pumpkin").map_or_else(
            || vec![ItemStack::new(4, &Item::PUMPKIN_SEEDS)],
            |handle| {
                let params = crate::world::loot::LootContextParameters {
                    world: Some(&world),
                    position: Some(drop_pos),
                    this_entity: Some(player as &dyn crate::entity::EntityBase),
                    tool: Some(item.clone()),
                    ..Default::default()
                };
                crate::world::loot::generate_loot_from_handle(&handle, 0, &params)
            },
        );
        // Vanilla `Block.popResourceFromFace`: the seeds pop out of the carved face
        let pop_face = pumpkin_data::HorizontalFacingExt::to_block_direction(&props.facing);
        for drop_stack in drops {
            world.drop_carved_pumpkin_stack(location, pop_face, drop_stack);
        }
        if player.gamemode.load() != pumpkin_util::GameMode::Creative {
            let _ = item.damage_item(1);
        }
        true
    } else {
        false
    }
}
