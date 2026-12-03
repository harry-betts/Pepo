use std::sync::Arc;
use std::sync::atomic::{AtomicI32, Ordering::Relaxed};

use pumpkin_data::entity::EntityType;
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::math::vector3::Vector3;
use pumpkin_world::chunk::ChunkHeightmapType;
use rand::RngExt;
use uuid::Uuid;

use crate::entity::EntityBase;
use crate::entity::mob::MobEntity;
use crate::entity::mob::equipment::RegionalDifficulty;
use crate::entity::mob::spawn::{EntitySpawnReason, finalize_spawn};
use crate::entity::r#type::from_type;
use crate::world::World;
use crate::world::natural_spawner::is_valid_empty_spawn_block;

/// Base delay between two patrol attempts (`PatrolSpawner.tick`: `12000 + nextInt(1200)`).
const ATTEMPT_DELAY: i32 = 12000;
const ATTEMPT_DELAY_SPREAD: i32 = 1200;
/// Vanilla `PatrolSpawner.tick`: the patrol appears 24 to 47 blocks from the chosen player.
const MIN_DISTANCE: i32 = 24;
const DISTANCE_SPREAD: i32 = 24;
const CHUNK_MARGIN: i32 = 10;
const VILLAGE_SECTION_DISTANCE: i32 = 2;
/// Vanilla `PatrollingMonster.checkPatrollingMonsterSpawnRules`: no patrol in a block light above 8.
const MAX_BLOCK_LIGHT: u8 = 8;

/// Vanilla `PatrolSpawner`: in daylight a pillager patrol (a captain and followers) spawns near a random player that is
/// not near a village, every 12000 to 13200 ticks with a 1 in 5 chance.
#[derive(Default)]
pub struct PatrolSpawner {
    next_tick: AtomicI32,
}

impl PatrolSpawner {
    pub fn tick(&self, world: &Arc<World>, spawn_enemies: bool) {
        if !spawn_enemies || !world.level_info.load().game_rules.spawn_patrols {
            return;
        }
        let mut rng = rand::rng();
        if self.next_tick.fetch_sub(1, Relaxed) - 1 > 0 {
            return;
        }
        self.next_tick.fetch_add(
            ATTEMPT_DELAY + rng.random_range(0..ATTEMPT_DELAY_SPREAD),
            Relaxed,
        );
        if !world.is_bright_outside() || rng.random_range(0..5) != 0 {
            return;
        }

        let players = world.players.load();
        if players.is_empty() {
            return;
        }
        let Some(player) = players.get(rng.random_range(0..players.len())) else {
            return;
        };
        if player.is_spectator() {
            return;
        }
        let player_pos = player.get_entity().block_pos.load();
        if world.is_close_to_village(&player_pos, VILLAGE_SECTION_DISTANCE) {
            return;
        }

        let dx = (MIN_DISTANCE + rng.random_range(0..DISTANCE_SPREAD))
            * if rng.random::<bool>() { -1 } else { 1 };
        let dz = (MIN_DISTANCE + rng.random_range(0..DISTANCE_SPREAD))
            * if rng.random::<bool>() { -1 } else { 1 };
        let mut x = player_pos.0.x + dx;
        let mut z = player_pos.0.z + dz;
        if !world.has_chunks_at(
            x - CHUNK_MARGIN,
            z - CHUNK_MARGIN,
            x + CHUNK_MARGIN,
            z + CHUNK_MARGIN,
        ) {
            return;
        }
        let probe = BlockPos::new(x, player_pos.0.y, z);
        if !world.can_pillager_patrol_spawn(&probe) {
            return;
        }

        let effective = RegionalDifficulty::at(world, probe.to_f64()).effective_difficulty;
        let count = f64::from(effective).ceil() as i32 + 1;
        for i in 0..count {
            // vanilla `getHeightmapPos` is the first free y above the top block
            let y =
                world.get_heightmap_height(ChunkHeightmapType::MotionBlockingNoLeaves, x, z) + 1;
            let pos = BlockPos::new(x, y, z);
            if i == 0 {
                if !Self::spawn_patrol_member(world, pos, true) {
                    break;
                }
            } else {
                Self::spawn_patrol_member(world, pos, false);
            }
            x += rng.random_range(0..5) - rng.random_range(0..5);
            z += rng.random_range(0..5) - rng.random_range(0..5);
        }
    }

    /// Vanilla `PatrolSpawner.spawnPatrolMember`.
    fn spawn_patrol_member(world: &Arc<World>, pos: BlockPos, leader: bool) -> bool {
        if !is_valid_empty_spawn_block(world.get_block_state(&pos), &EntityType::PILLAGER) {
            return false;
        }
        // `checkPatrollingMonsterSpawnRules`: block light at most 8, then the any-light monster rules
        if world.get_block_light_level(&pos).unwrap_or(0) > MAX_BLOCK_LIGHT
            || world.level_info.load().difficulty == pumpkin_util::Difficulty::Peaceful
            || !MobEntity::check_any_light_monster_spawn_rules(
                &EntityType::PILLAGER,
                world,
                &pos,
                EntitySpawnReason::Patrol,
            )
        {
            return false;
        }

        // vanilla creates the pillager at the origin and picks the captain's patrol target (within 500 blocks of its
        // current block position) before `setPos`, so a captain walks towards the world origin
        let pillager = from_type(
            &EntityType::PILLAGER,
            Vector3::default(),
            world,
            Uuid::new_v4(),
        );
        if leader
            && let Some(patrolling) = pillager
                .get_mob()
                .and_then(|mob| mob.as_patrolling_monster())
        {
            patrolling.set_patrol_leader(true);
            patrolling.find_patrol_target();
        }
        pillager.get_entity().set_pos(Vector3::new(
            f64::from(pos.0.x),
            f64::from(pos.0.y),
            f64::from(pos.0.z),
        ));
        finalize_spawn(&pillager, world, EntitySpawnReason::Patrol, None);
        world.spawn_entity(pillager);
        true
    }
}
