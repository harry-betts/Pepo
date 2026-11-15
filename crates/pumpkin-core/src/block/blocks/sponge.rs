use pumpkin_macros::pumpkin_block;
use pumpkin_util::math::vector3::Vector3;
use std::collections::{HashSet, VecDeque};
use std::sync::Arc;

use crate::block::{BlockBehaviour, OnNeighborUpdateArgs, PlacedArgs};
use pumpkin_data::particle::Particle;
use pumpkin_data::sound::{Sound, SoundCategory};
use pumpkin_data::tag::Taggable;
use pumpkin_data::{Block, BlockStateId};
use pumpkin_util::math::position::BlockPos;
use pumpkin_world::world::BlockFlags;

#[pumpkin_block("minecraft:sponge")]
pub struct SpongeBlock;

impl SpongeBlock {
    /// Vanilla `BlockPos.breadthFirstTraversal(pos, 6, 65, ALL_DIRECTIONS order, visitor)` with the sponge visitor.
    /// With `mutate` the visitor removes the water as it goes (vanilla does: removing a cell notifies the sponge,
    /// whose nested `tryAbsorbWater` sees the partially drained world); without it only the count is returned.
    fn breadth_first(world: &Arc<crate::world::World>, position: &BlockPos, mutate: bool) -> i32 {
        // `Direction.values()`: DOWN, UP, NORTH, SOUTH, WEST, EAST
        const DIRECTIONS: [(i32, i32, i32); 6] = [
            (0, -1, 0),
            (0, 1, 0),
            (0, 0, -1),
            (0, 0, 1),
            (-1, 0, 0),
            (1, 0, 0),
        ];
        let mut queue = VecDeque::new();
        queue.push_back((*position, 0_i32));
        let mut visited = HashSet::new();
        let mut count = 0;
        while let Some((pos, depth)) = queue.pop_front() {
            if !visited.insert(pos) {
                continue;
            }
            if pos != *position {
                if !world
                    .get_fluid(&pos)
                    .has_tag(&pumpkin_data::tag::Fluid::MINECRAFT_WATER)
                {
                    continue;
                }
                let (block, state_id) = {
                    let (b, s) = world.get_block_and_state(&pos);
                    (b, s.id)
                };
                if block == &Block::WATER || block == &Block::BUBBLE_COLUMN {
                    if mutate {
                        world.set_block_state(&pos, BlockStateId::AIR, BlockFlags::NOTIFY_ALL);
                    }
                } else if state_id.is_waterlogged() {
                    if mutate && let Some(dry) = state_id.to_state().set_waterlogged(false) {
                        world.set_block_state(&pos, dry.id, BlockFlags::NOTIFY_ALL);
                    }
                } else if block == &Block::KELP
                    || block == &Block::KELP_PLANT
                    || block == &Block::SEAGRASS
                    || block == &Block::TALL_SEAGRASS
                {
                    if mutate {
                        world.break_block(&pos, None, BlockFlags::NOTIFY_ALL);
                        world.set_block_state(&pos, BlockStateId::AIR, BlockFlags::NOTIFY_ALL);
                    }
                } else {
                    continue;
                }
            }
            count += 1;
            if count >= 65 {
                return count;
            }
            if depth < 6 {
                for (dx, dy, dz) in DIRECTIONS {
                    queue.push_back((
                        BlockPos::new(pos.0.x + dx, pos.0.y + dy, pos.0.z + dz),
                        depth + 1,
                    ));
                }
            }
        }
        count
    }

    pub fn absorb_water(world: &Arc<crate::world::World>, position: &BlockPos) -> bool {
        if Self::breadth_first(world, position, false) <= 1 {
            return false;
        }
        let mut event =
            crate::plugin::api::events::block::sponge_absorb::SpongeAbsorbEvent::new(*position);
        if let Some(server) = world.server.upgrade() {
            server.plugin_manager.fire_blocking(&server, &mut event);
        }
        if event.cancelled {
            return false;
        }
        if Self::breadth_first(world, position, true) <= 1 {
            return false;
        }
        // vanilla `setBlock(pos, WET_SPONGE, 2)`: no neighbour updates
        world.set_block_state(
            position,
            Block::WET_SPONGE.default_state.id,
            BlockFlags::NOTIFY_LISTENERS,
        );
        world.play_block_sound(Sound::BlockSpongeAbsorb, SoundCategory::Blocks, *position);
        true
    }
}

impl BlockBehaviour for SpongeBlock {
    fn placed(&self, args: PlacedArgs<'_>) {
        // vanilla `SpongeBlock.onPlace`: not when only the state changed
        if Block::from_state_id(args.old_state_id) != &Block::SPONGE {
            Self::absorb_water(args.world, args.position);
        }
    }

    fn on_neighbor_update(&self, args: OnNeighborUpdateArgs<'_>) {
        Self::absorb_water(args.world, args.position);
    }
}

#[pumpkin_block("minecraft:wet_sponge")]
pub struct WetSpongeBlock;

impl BlockBehaviour for WetSpongeBlock {
    fn placed(&self, args: PlacedArgs<'_>) {
        {
            // Check if placed where water evaporates (EnvironmentAttributes.WATER_EVAPORATES), if so, dry out
            if args.world.dimension.water_evaporates {
                args.world.set_block_state(
                    args.position,
                    Block::SPONGE.default_state.id,
                    BlockFlags::NOTIFY_ALL,
                );

                // Play dry sound and spawn smoke particles
                args.world.play_block_sound(
                    Sound::BlockWetSpongeDries,
                    SoundCategory::Blocks,
                    *args.position,
                );

                args.world.spawn_particle(
                    Vector3::new(
                        args.position.0.x as f64 + 0.5,
                        args.position.0.y as f64 + 1.0,
                        args.position.0.z as f64 + 0.5,
                    ),
                    Vector3::new(0.25, 0.0, 0.25),
                    0.01,
                    16,
                    Particle::Cloud,
                );
            }
        }
    }
}
