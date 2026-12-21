use std::sync::Arc;

use pumpkin_data::{
    Block, BlockState,
    entity::EntityType,
    tag::{Block as BlockTag, Taggable},
};
use pumpkin_util::math::{
    boundingbox::{BoundingBox, EntityDimensions},
    position::BlockPos,
    vector3::Vector3,
};
use rand::RngExt;
use uuid::Uuid;

use crate::entity::{Entity, EntityBase, mob::Mob};
use crate::world::World;

#[derive(Clone, Copy)]
pub enum SpawnStrategy {
    OnTopOfCollider,
    /// `SpawnUtil.Strategy.ON_TOP_OF_COLLIDER_NO_LEAVES` (creaking heart).
    OnTopOfColliderNoLeaves,
    LegacyIronGolem,
}

impl SpawnStrategy {
    fn can_spawn_on(self, state: &BlockState, above_state: &BlockState) -> bool {
        match self {
            Self::OnTopOfCollider => {
                above_state.get_block_collision_shapes().next().is_none() && is_face_full_up(state)
            }
            Self::OnTopOfColliderNoLeaves => {
                above_state.get_block_collision_shapes().next().is_none()
                    && !Block::from_state_id(state.id).has_tag(&BlockTag::MINECRAFT_LEAVES)
                    && is_face_full_up(state)
            }
            Self::LegacyIronGolem => {
                let block = Block::from_state_id(state.id);
                let forbidden = block == &Block::COBWEB
                    || block == &Block::CACTUS
                    || block == &Block::GLASS_PANE
                    || block.name.ends_with("_stained_glass_pane")
                    || block.name.ends_with("_stained_glass")
                    || block.has_tag(&BlockTag::MINECRAFT_LEAVES)
                    || block == &Block::CONDUIT
                    || block == &Block::ICE
                    || block == &Block::TNT
                    || block == &Block::GLOWSTONE
                    || block == &Block::BEACON
                    || block == &Block::SEA_LANTERN
                    || block == &Block::FROSTED_ICE
                    || block == &Block::TINTED_GLASS
                    || block == &Block::GLASS;
                !forbidden
                    && (above_state.is_air() || above_state.is_liquid_block())
                    && (state.is_solid() || block == &Block::POWDER_SNOW)
            }
        }
    }
}

/// `BlockState.entityCanStandOn(..)`: the collision shape's top face is full.
#[expect(clippy::manual_midpoint, reason = "the rounding must match vanilla's")]
pub(crate) fn is_face_full_up(state: &BlockState) -> bool {
    if state.is_full_cube() {
        return true;
    }
    // collision shapes are stored as several boxes: the face is full when the boxes that reach y = 1 cover the
    // whole unit square together (azalea, scaffolding, ...)
    let tops: Vec<_> = state
        .get_block_collision_shapes()
        .filter(|shape| shape.max.y >= 1.0)
        .collect();
    if tops.is_empty() {
        return false;
    }
    let mut xs = vec![0.0f64, 1.0];
    let mut zs = vec![0.0f64, 1.0];
    for shape in &tops {
        xs.extend([shape.min.x, shape.max.x]);
        zs.extend([shape.min.z, shape.max.z]);
    }
    xs.retain(|v| (0.0..=1.0).contains(v));
    zs.retain(|v| (0.0..=1.0).contains(v));
    xs.sort_by(f64::total_cmp);
    zs.sort_by(f64::total_cmp);
    xs.windows(2).all(|x| {
        x[1] - x[0] < 1.0e-7 || {
            let cx = (x[0] + x[1]) * 0.5;
            zs.windows(2).all(|z| {
                z[1] - z[0] < 1.0e-7 || {
                    let cz = (z[0] + z[1]) * 0.5;
                    tops.iter()
                        .any(|s| s.min.x <= cx && cx <= s.max.x && s.min.z <= cz && cz <= s.max.z)
                }
            })
        }
    })
}

#[expect(clippy::too_many_arguments)]
pub fn try_spawn_mob<T: Mob + 'static>(
    entity_type: &'static EntityType,
    create: fn(Entity) -> Arc<T>,
    world: &Arc<World>,
    start: &BlockPos,
    spawn_attempts: i32,
    spawn_range_xz: i32,
    spawn_range_y: i32,
    strategy: SpawnStrategy,
    check_collisions: bool,
) -> Option<Arc<T>> {
    try_spawn_mob_finalized(
        entity_type,
        create,
        world,
        start,
        spawn_attempts,
        spawn_range_xz,
        spawn_range_y,
        strategy,
        check_collisions,
        |_| {},
    )
}

/// `try_spawn_mob` with vanilla's `EntityType.create(, spawnReason, ..)` step.
///
/// `finalize` runs on every created mob before its spawn checks, also on the ones that fail them and are discarded (a warden's agitated sound plays once per created warden).
///
#[expect(clippy::too_many_arguments)]
pub fn try_spawn_mob_finalized<T: Mob + 'static>(
    entity_type: &'static EntityType,
    create: fn(Entity) -> Arc<T>,
    world: &Arc<World>,
    start: &BlockPos,
    spawn_attempts: i32,
    spawn_range_xz: i32,
    spawn_range_y: i32,
    strategy: SpawnStrategy,
    check_collisions: bool,
    finalize: impl Fn(&T),
) -> Option<Arc<T>> {
    for _ in 0..spawn_attempts {
        let (dx, dz) = {
            let mut random = rand::rng();
            (
                random.random_range(-spawn_range_xz..=spawn_range_xz),
                random.random_range(-spawn_range_xz..=spawn_range_xz),
            )
        };
        let search_pos = start.add(dx, spawn_range_y, dz);
        let in_border = world
            .worldborder
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .contains_block(search_pos.0.x, search_pos.0.z);
        if !in_border {
            continue;
        }
        let Some(spawn_pos) =
            move_to_possible_spawn_position(world, spawn_range_y, search_pos, strategy)
        else {
            continue;
        };

        let position = Vector3::new(
            f64::from(spawn_pos.0.x) + 0.5,
            f64::from(spawn_pos.0.y),
            f64::from(spawn_pos.0.z) + 0.5,
        );
        if check_collisions {
            let dimensions = EntityDimensions::new(
                entity_type.dimension[0],
                entity_type.dimension[1],
                entity_type.eye_height,
            );
            let bounding_box =
                BoundingBox::new_from_pos(position.x, position.y, position.z, &dimensions);
            if !world.is_space_empty(bounding_box) {
                continue;
            }
        }

        let mob = create(Entity::from_uuid(
            Uuid::new_v4(),
            world.clone(),
            position,
            entity_type,
        ));
        finalize(&mob);
        if !mob.check_spawn_obstruction(world) {
            continue;
        }
        world.spawn_entity(mob.clone() as Arc<dyn EntityBase>);
        return Some(mob);
    }

    None
}

fn move_to_possible_spawn_position(
    world: &World,
    spawn_range_y: i32,
    mut search_pos: BlockPos,
    strategy: SpawnStrategy,
) -> Option<BlockPos> {
    let mut above_state = world.get_block_state(&search_pos);

    for _ in -spawn_range_y..=spawn_range_y {
        search_pos = search_pos.down();
        let current_state = world.get_block_state(&search_pos);
        if strategy.can_spawn_on(current_state, above_state) {
            return Some(search_pos.up());
        }
        above_state = current_state;
    }

    None
}
