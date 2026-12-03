use std::any::Any;
use std::sync::Arc;

use crate::block::blocks::plant::seagrass::supports_seagrass;
use crate::block::registry::BlockActionResult;
use crate::entity::player::Player;
use crate::item::{ItemBehaviour, ItemMetadata};
use crate::server::Server;
use crate::world::World;
use pumpkin_data::block_properties::{
    BlockProperties, HorizontalFacing, LadderLikeProperties, WaterLikeProperties,
};
use pumpkin_data::game_event::GameEvent;
use pumpkin_data::item::Item;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::tag::{self, Taggable, WorldgenBiome};
use pumpkin_data::world::WorldEvent;
use pumpkin_data::{Block, BlockDirection, BlockId, BlockStateId, HorizontalFacingExt};
use pumpkin_util::gamemode::GameMode;
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::math::vector3::Vector3;
use pumpkin_world::world::BlockFlags;
use rand::RngExt;

pub struct BoneMealItem;

/// `BlockState.is(Blocks.WATER) && getFluidState().isFull()`: a source or falling water cell.
fn is_full_water(world: &World, pos: &BlockPos) -> bool {
    let (block, state_id) = world.get_block_and_state_id(pos);
    if block != &Block::WATER {
        return false;
    }
    let level = WaterLikeProperties::from_state_id(state_id).level;
    level == 0 || level >= 8
}

fn sturdy_below(world: &World, pos: &BlockPos) -> bool {
    world
        .get_block_state(&pos.down())
        .is_side_solid(BlockDirection::Up)
}

fn random_block_of(tag: &[u16]) -> Option<&'static Block> {
    if tag.is_empty() {
        return None;
    }
    let id = tag[rand::rng().random_range(0..tag.len())];
    Some(BlockId::new_or_air(id).to_block())
}

fn wall_coral_state(block: &'static Block, facing: HorizontalFacing) -> BlockStateId {
    let mut props = LadderLikeProperties::from_state_id(block.default_state.id);
    props.facing = facing;
    props.to_state_id(block)
}

/// `BaseCoralWallFanBlock.canSurvive`: the block behind the fan has a sturdy face towards it.
fn wall_coral_survives(world: &World, pos: &BlockPos, facing: HorizontalFacing) -> bool {
    let direction = facing.to_block_direction();
    world
        .get_block_state(&pos.offset(direction.opposite().to_offset()))
        .is_side_solid(direction)
}

impl BoneMealItem {
    /// Vanilla `BoneMealItem.growWaterPlant`: seagrass around a full water block, corals in warm oceans.
    /// `face` is the clicked face (or the dispenser facing).
    pub fn grow_water_plant(
        stack: &mut ItemStack,
        world: &Arc<World>,
        pos: &BlockPos,
        face: BlockDirection,
    ) -> bool {
        if !is_full_water(world, pos) {
            return false;
        }
        let mut random = rand::rng();
        'attempts: for i in 0..128 {
            let mut test = *pos;
            let mut block = &Block::SEAGRASS;
            let mut state_id = block.default_state.id;
            for _ in 0..i / 16 {
                let x = random.random_range(0..3) - 1;
                let y = (random.random_range(0..3) - 1) * random.random_range(0..3) / 2;
                let z = random.random_range(0..3) - 1;
                test = test.offset(Vector3::new(x, y, z));
                if world.get_block_state(&test).is_full_cube() {
                    continue 'attempts;
                }
            }

            let mut wall_facing = None;
            if world
                .get_biome(&test)
                .has_tag(&WorldgenBiome::MINECRAFT_PRODUCES_CORALS_FROM_BONEMEAL)
            {
                let horizontal = face.to_horizontal_facing();
                if i == 0 && horizontal.is_some() {
                    if let Some(coral) = random_block_of(tag::Block::MINECRAFT_WALL_CORALS.1) {
                        block = coral;
                        wall_facing = horizontal;
                    }
                } else if random.random_range(0..4) == 0
                    && let Some(plant) =
                        random_block_of(tag::Block::MINECRAFT_UNDERWATER_BONEMEALS.1)
                {
                    block = plant;
                    state_id = block.default_state.id;
                    if block.has_tag(&tag::Block::MINECRAFT_WALL_CORALS) {
                        wall_facing = Some(LadderLikeProperties::from_state_id(state_id).facing);
                    }
                }
            }

            if let Some(mut facing) = wall_facing {
                for _ in 0..4 {
                    if wall_coral_survives(world, &test, facing) {
                        break;
                    }
                    facing = [
                        HorizontalFacing::North,
                        HorizontalFacing::East,
                        HorizontalFacing::South,
                        HorizontalFacing::West,
                    ][random.random_range(0..4)];
                }
                if !wall_coral_survives(world, &test, facing) {
                    continue;
                }
                state_id = wall_coral_state(block, facing);
            } else if block == &Block::SEAGRASS {
                let below = test.down();
                let (support, support_state) = world.get_block_and_state(&below);
                if !supports_seagrass(support, support_state) {
                    continue;
                }
            } else if !sturdy_below(world, &test) {
                continue;
            }

            if is_full_water(world, &test) {
                world.set_block_state(&test, state_id, BlockFlags::NOTIFY_ALL);
            } else {
                let (existing, existing_state) = world.get_block_and_state_id(&test);
                if existing == &Block::SEAGRASS
                    && random.random_range(0..10) == 0
                    && let Some(server) = world.server.upgrade()
                {
                    server
                        .block_registry
                        .bone_meal(existing, world, &test, existing_state);
                }
            }
        }
        stack.decrement(1);
        if stack.item_count == 0 {
            stack.clear();
        }
        true
    }

    pub fn grow_crop(stack: &mut ItemStack, world: &Arc<World>, pos: &BlockPos) -> bool {
        let (block, state) = world.get_block_and_state(pos);
        let Some(server) = world.server.upgrade() else {
            return false;
        };
        if server.block_registry.bone_meal(block, world, pos, state.id) {
            stack.decrement(1);
            if stack.item_count == 0 {
                stack.clear();
            }
            true
        } else {
            false
        }
    }
}

impl ItemMetadata for BoneMealItem {
    fn ids() -> Box<[u16]> {
        Box::new([Item::BONE_MEAL.id])
    }
}

impl ItemBehaviour for BoneMealItem {
    #[allow(clippy::too_many_lines)]
    fn use_on_block(
        &self,
        item: &mut ItemStack,
        player: &Player,
        location: BlockPos,
        face: BlockDirection,
        _cursor_pos: Vector3<f32>,
        _block: &Block,
        _server: &Server,
    ) -> BlockActionResult {
        let world = player.world();
        let original = (player.gamemode.load() == GameMode::Creative).then(|| item.clone());
        if Self::grow_crop(item, &world, &location) {
            if let Some(original) = original {
                *item = original;
            }
            world.emit_game_event(GameEvent::ItemInteractFinish.name(), player.position());
            world.sync_world_event(WorldEvent::ParticlesAndSoundPlantGrowth, location, 15);
            return BlockActionResult::SuccessServer;
        }

        let front = location.offset(face.to_offset());
        if world.get_block_state(&location).is_side_solid(face)
            && Self::grow_water_plant(item, &world, &front, face)
        {
            if let Some(original) = original {
                *item = original;
            }
            world.emit_game_event(GameEvent::ItemInteractFinish.name(), player.position());
            world.sync_world_event(WorldEvent::ParticlesAndSoundPlantGrowth, front, 15);
            return BlockActionResult::Success;
        }
        BlockActionResult::Pass
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}
