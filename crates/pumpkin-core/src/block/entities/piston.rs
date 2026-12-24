use std::sync::Arc;
use std::sync::atomic::Ordering;

use crossbeam::atomic::AtomicCell;
use pumpkin_data::{Block, BlockDirection, BlockState};
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_util::math::{boundingbox::BoundingBox, position::BlockPos, vector3::Vector3};
use pumpkin_world::block::BlockStateCodec;

use crate::world::{BlockFlags, World};

use super::BlockEntity;

/// World age of the latest tick at which a piston block entity existed (any world): `World::get_block_collisions` scans
/// the ring of cells around a box for moving pistons only shortly after.
static PISTON_ACTIVE_AGE: std::sync::atomic::AtomicI64 =
    std::sync::atomic::AtomicI64::new(i64::MIN);

pub fn mark_piston_active(age: i64) {
    PISTON_ACTIVE_AGE.fetch_max(age, Ordering::Relaxed);
}

#[must_use]
pub fn piston_active(age: i64) -> bool {
    PISTON_ACTIVE_AGE.load(Ordering::Relaxed) >= age.saturating_sub(2)
}

thread_local! {
    /// Vanilla `PistonMovingBlockEntity.NOCLIP`: while an entity is moved by a piston, moving blocks travelling the same
    /// way do not collide with it.
    static NOCLIP: std::cell::Cell<Option<BlockDirection>> = const { std::cell::Cell::new(None) };
}

/// Vanilla `Entity.pistonDeltas` / `pistonDeltasGameTime`: per entity, the distance moved by pistons on each axis this tick.
static PISTON_DELTAS: std::sync::LazyLock<dashmap::DashMap<i32, (i64, [f64; 3])>> =
    std::sync::LazyLock::new(dashmap::DashMap::new);

pub struct PistonBlockEntity {
    pub position: BlockPos,
    pub pushed_block_state: &'static BlockState,
    pub facing: BlockDirection,
    pub current_progress: AtomicCell<f32>,
    pub last_progress: AtomicCell<f32>,
    /// Vanilla `lastTicked`: the game time of this entity's latest tick.
    pub last_ticked: AtomicCell<i64>,
    pub extending: bool,
    pub source: bool,
}

impl PistonBlockEntity {
    pub const ID: &'static str = "minecraft:piston";

    /// Vanilla `PistonMovingBlockEntity.saveAdditional`.
    fn write_moving_state(&self, nbt: &mut NbtCompound) {
        nbt.put(
            BLOCK_STATE,
            BlockStateCodec::state_to_tag(self.pushed_block_state.id),
        );
        nbt.put_byte(FACING, self.facing.to_index() as i8);
        nbt.put_float(LAST_PROGRESS, self.last_progress.load());
        nbt.put_bool(EXTENDING, self.extending);
        nbt.put_bool(SOURCE, self.source);
    }

    const fn movement_direction(&self) -> BlockDirection {
        if self.extending {
            self.facing
        } else {
            self.facing.opposite()
        }
    }

    /// Vanilla's `getAmountExtended`: how far back from the block's final position
    /// the visual is at a given animation progress. Negative for extending.
    fn amount_extended(&self, progress: f32) -> f32 {
        if self.extending {
            progress - 1.0
        } else {
            1.0 - progress
        }
    }

    /// Vanilla `PistonMovingBlockEntity.getCollisionShape` (without the NOCLIP rule): the moved block's collision
    /// shapes at its current visual offset, so an entity resting on a moving block keeps its support while the
    /// block slides away. A source piston (the extending head, or the piston base while it retracts) contributes the
    /// piston head at its animated offset (short arm in the last quarter), and the extended base while retracting.
    #[must_use]
    pub fn collision_boxes(&self) -> Vec<BoundingBox> {
        use pumpkin_data::block_properties::{
            PistonHeadLikeProperties, PistonType, StickyPistonLikeProperties,
        };
        let progress = self.current_progress.load();
        let moved_block = Block::from_state_id(self.pushed_block_state.id);
        let mut out = Vec::new();
        // the extended base of a retracting piston stays solid while the head moves
        if self.source
            && !self.extending
            && (moved_block == &Block::PISTON || moved_block == &Block::STICKY_PISTON)
        {
            let mut base = StickyPistonLikeProperties::from_state_id(self.pushed_block_state.id);
            base.extended = true;
            let base_state = BlockState::from_id(base.to_state_id(moved_block));
            out.extend(
                base_state
                    .get_block_collision_shapes()
                    .map(|shape| shape.at_pos(self.position)),
            );
        }
        if progress < 1.0 && NOCLIP.with(std::cell::Cell::get) == Some(self.movement_direction()) {
            return out;
        }
        let amount = f64::from(self.amount_extended(progress));
        let offset = Self::dir_vec(self.facing, amount);
        if !self.source {
            out.extend(
                self.pushed_block_state
                    .get_block_collision_shapes()
                    .map(|shape| shape.at_pos(self.position).shift(offset)),
            );
            return out;
        }
        let sticky = if moved_block == &Block::PISTON_HEAD {
            PistonHeadLikeProperties::from_state_id(self.pushed_block_state.id).r#type
                == PistonType::Sticky
        } else {
            moved_block == &Block::STICKY_PISTON
        };
        let mut head = PistonHeadLikeProperties::default(&Block::PISTON_HEAD);
        head.facing = self.facing.to_facing();
        head.r#type = if sticky {
            PistonType::Sticky
        } else {
            PistonType::Normal
        };
        head.short = self.extending != (1.0 - progress < 0.25);
        let head_state = BlockState::from_id(head.to_state_id(&Block::PISTON_HEAD));
        out.extend(
            head_state
                .get_block_collision_shapes()
                .map(|shape| shape.at_pos(self.position).shift(offset)),
        );
        out
    }

    fn dir_vec(dir: BlockDirection, scale: f64) -> Vector3<f64> {
        let off = dir.to_offset();
        Vector3::new(
            f64::from(off.x) * scale,
            f64::from(off.y) * scale,
            f64::from(off.z) * scale,
        )
    }

    /// Ports vanilla `PistonBlockEntity.pushEntities`: pushes entities whose
    /// bounding box intersects the moving block's swept volume during this tick.
    fn push_entities(&self, world: &Arc<World>, new_progress: f32) {
        let last = self.last_progress.load();
        let delta = f64::from(new_progress - last);
        if delta <= 0.0 {
            return;
        }

        let motion_dir = self.movement_direction();
        let amount = f64::from(self.amount_extended(last));

        // Block AABB at the current visual position (start of this tick).
        // For source=true (the piston head BE), vanilla uses the piston-head
        // collision shape — a 4-pixel-thick slab at the front face — rather than
        // the full cube. Without this, the head "sweeps" too much volume and
        // drags entities (e.g. end crystals) back with it during retraction.
        let raw_block_aabb = BoundingBox::from_block(&self.position);
        let block_aabb = if self.source {
            Self::head_shape_aabb(raw_block_aabb, self.facing)
        } else {
            raw_block_aabb
        }
        .shift(Self::dir_vec(self.facing, amount));

        // Stretch by motion to get the swept volume (one tick of animation).
        let motion = Self::dir_vec(motion_dir, delta);
        let swept = block_aabb.stretch(motion);

        for entity in world.get_entities_at_box(&swept) {
            let e = entity.get_entity();
            if e.no_physics.load(Ordering::Relaxed) {
                continue;
            }
            // Player movement is client-authoritative; vanilla still nudges them
            // via Entity.move(PISTON), but we skip them here to avoid teleport jank.
            if entity.get_player().is_some() {
                continue;
            }

            let entity_aabb = e.bounding_box.load();
            // `AABB.intersects` is exclusive: an entity resting on the block's face (touching) is not pushed
            let moved_block = Block::from_state_id(self.pushed_block_state.id);
            let sticky = moved_block == &Block::SLIME_BLOCK || moved_block == &Block::HONEY_BLOCK;
            if !sticky
                && (entity_aabb.min.x >= swept.max.x
                    || entity_aabb.max.x <= swept.min.x
                    || entity_aabb.min.y >= swept.max.y
                    || entity_aabb.max.y <= swept.min.y
                    || entity_aabb.min.z >= swept.max.z
                    || entity_aabb.max.z <= swept.min.z)
            {
                continue;
            }
            let intersection = Self::intersection_size(swept, motion_dir, entity_aabb);
            if intersection <= 0.0 {
                continue;
            }
            // vanilla `PistonMovingBlockEntity.moveCollidedEntities`: a moving slime block sets the entity's motion along the
            // piston axis to the direction's step (+-1), keeping the other components
            if moved_block == &Block::SLIME_BLOCK {
                let mut velocity = e.velocity.load();
                let step = motion_dir.to_offset();
                match motion_dir {
                    BlockDirection::East | BlockDirection::West => velocity.x = f64::from(step.x),
                    BlockDirection::Up | BlockDirection::Down => velocity.y = f64::from(step.y),
                    BlockDirection::South | BlockDirection::North => velocity.z = f64::from(step.z),
                }
                e.velocity.store(velocity);
                e.velocity_dirty
                    .store(true, std::sync::atomic::Ordering::SeqCst);
            }
            let push_amount = intersection.min(delta) + 0.01;
            Self::move_entity(entity.as_ref(), motion_dir, push_amount, motion_dir);

            // For a retracting head, vanilla also shoves the entity OUT of the
            // piston body cube. Without this, entities get pulled into the
            // piston and "stick" to it (looks like a sticky-piston drag).
            // For a retract-head BE, `self.position` already IS the piston
            // block position (it replaces the piston during animation).
            if !self.extending && self.source {
                Self::push_out_of_piston_body(entity.as_ref(), &self.position, motion_dir, delta);
            }
        }
    }

    /// Vanilla `getIntersectionSize`: how much `entity` overlaps `swept` along
    /// `motion_dir`. Positive means the entity is in the path of the moving block.
    fn intersection_size(
        swept: BoundingBox,
        motion_dir: BlockDirection,
        entity: BoundingBox,
    ) -> f64 {
        match motion_dir {
            BlockDirection::East => swept.max.x - entity.min.x,
            BlockDirection::West => entity.max.x - swept.min.x,
            BlockDirection::Up => swept.max.y - entity.min.y,
            BlockDirection::Down => entity.max.y - swept.min.y,
            BlockDirection::South => swept.max.z - entity.min.z,
            BlockDirection::North => entity.max.z - swept.min.z,
        }
    }

    /// Vanilla `moveEntityByPiston`: `Entity.move(MoverType.PISTON)` with `limitPistonMovement` (at most 0.51 per axis
    /// and tick) and the moving block of the same direction ignored (`NOCLIP`), so the entity is blocked by everything else.
    fn move_entity(
        entity: &dyn crate::entity::EntityBase,
        dir: BlockDirection,
        distance: f64,
        noclip: BlockDirection,
    ) {
        let base = entity.get_entity();
        let movement = Self::dir_vec(dir, distance);
        if movement.length_squared() > 1.0e-7 {
            let world = base.world.load();
            let age = world.get_world_age();
            let axis = if movement.x != 0.0 {
                0
            } else if movement.y != 0.0 {
                1
            } else if movement.z != 0.0 {
                2
            } else {
                return;
            };
            let amount = [movement.x, movement.y, movement.z][axis];
            // only this tick's entries matter; drop old ones before the map grows without end
            if PISTON_DELTAS.len() >= 1024 {
                PISTON_DELTAS.retain(|_, entry| entry.0.abs_diff(age) <= 1);
            }
            let mut entry = PISTON_DELTAS
                .entry(base.entity_id)
                .or_insert((age, [0.0; 3]));
            if entry.0 != age {
                *entry = (age, [0.0; 3]);
            }
            let total = (amount + entry.1[axis]).clamp(-0.51, 0.51);
            let applied = total - entry.1[axis];
            entry.1[axis] = total;
            drop(entry);
            if applied.abs() <= 1.0e-5 {
                return;
            }
            let mut limited = Vector3::new(0.0, 0.0, 0.0);
            match axis {
                0 => limited.x = applied,
                1 => limited.y = applied,
                _ => limited.z = applied,
            }
            // vanilla keeps `deltaMovement` over `Entity.move`, only the blocked axis is zeroed (`move_entity` here stores
            // the moved distance as the new velocity)
            let velocity = base.velocity.load();
            let before = base.pos.load();
            let previous = NOCLIP.with(|c| c.replace(Some(noclip)));
            base.move_entity(entity, limited);
            NOCLIP.with(|c| c.set(previous));
            let moved = base.pos.load() - before;
            let mut restored = velocity;
            match axis {
                0 if (moved.x - limited.x).abs() > 1.0e-9 => restored.x = 0.0,
                1 if (moved.y - limited.y).abs() > 1.0e-9 => restored.y = 0.0,
                2 if (moved.z - limited.z).abs() > 1.0e-9 => restored.z = 0.0,
                _ => {}
            }
            base.velocity.store(restored);
        }
    }

    /// Vanilla `push`: when a piston head retracts, shove entities that ended up
    /// inside the piston-body cube back out the opposite direction (slightly past
    /// the move they just got, so the net motion is essentially zero).
    fn push_out_of_piston_body(
        entity_base: &dyn crate::entity::EntityBase,
        piston_pos: &BlockPos,
        motion_dir: BlockDirection,
        amount: f64,
    ) {
        let body_aabb = BoundingBox::from_block(piston_pos);
        let entity_aabb = entity_base.get_entity().bounding_box.load();
        if !body_aabb.intersects(&entity_aabb) {
            return;
        }
        let back = motion_dir.opposite();
        let e = Self::intersection_size(body_aabb, back, entity_aabb) + 0.01;
        let f = Self::intersection_size(
            body_aabb,
            back,
            Self::aabb_intersection(body_aabb, entity_aabb),
        ) + 0.01;
        if (e - f).abs() < 0.01 {
            let distance = e.min(amount) + 0.01;
            Self::move_entity(entity_base, back, distance, motion_dir);
        }
    }

    /// Approximation of vanilla `PistonHeadBlock` collision shape: a 4-pixel
    /// (0.25 block) slab at the front face of the block in the facing direction.
    fn head_shape_aabb(block_aabb: BoundingBox, facing: BlockDirection) -> BoundingBox {
        const HEAD_THICKNESS: f64 = 0.25;
        let mut min = block_aabb.min;
        let mut max = block_aabb.max;
        match facing {
            BlockDirection::East => min.x = max.x - HEAD_THICKNESS,
            BlockDirection::West => max.x = min.x + HEAD_THICKNESS,
            BlockDirection::Up => min.y = max.y - HEAD_THICKNESS,
            BlockDirection::Down => max.y = min.y + HEAD_THICKNESS,
            BlockDirection::South => min.z = max.z - HEAD_THICKNESS,
            BlockDirection::North => max.z = min.z + HEAD_THICKNESS,
        }
        BoundingBox::new(min, max)
    }

    const fn aabb_intersection(a: BoundingBox, b: BoundingBox) -> BoundingBox {
        BoundingBox::new(
            Vector3::new(
                a.min.x.max(b.min.x),
                a.min.y.max(b.min.y),
                a.min.z.max(b.min.z),
            ),
            Vector3::new(
                a.max.x.min(b.max.x),
                a.max.y.min(b.max.y),
                a.max.z.min(b.max.z),
            ),
        )
    }

    pub fn finish(&self, world: &Arc<World>) {
        if self.last_progress.load() < 1.0 {
            let pos = self.position;
            world.remove_block_entity(&pos);
            if world.get_block(&pos) == &Block::MOVING_PISTON {
                let state = if self.source {
                    Block::AIR.default_state.id
                } else {
                    world.update_from_neighbor_shapes(self.pushed_block_state.id, &pos)
                };
                let state = Self::without_waterlogging(state);
                world.set_block_state(&pos, state, BlockFlags::NOTIFY_ALL);
                world.update_neighbors(&pos, None);
                Self::notify_self(world, &pos);
            }
        }
    }

    /// Vanilla `PistonMovingBlockEntity.tick`/`finalTick`: the arriving block loses its waterlogging.
    fn without_waterlogging(state: pumpkin_data::BlockStateId) -> pumpkin_data::BlockStateId {
        let s = state.to_state();
        if s.is_waterlogged() {
            s.set_waterlogged(false).map_or(state, |n| n.id)
        } else {
            state
        }
    }

    /// Vanilla `level.neighborChanged(pos, block, orientation)` after the block arrived: the block itself re-checks
    /// its neighbours (lamps, doors, dispensers, ...).
    fn notify_self(world: &Arc<World>, pos: &BlockPos) {
        let block = world.get_block(pos);
        world
            .block_registry
            .on_neighbor_update(world, block, pos, block, false);
    }
}

const BLOCK_STATE: &str = "blockState";
const FACING: &str = "facing";
const LAST_PROGRESS: &str = "progress";
const EXTENDING: &str = "extending";
const SOURCE: &str = "source";

impl BlockEntity for PistonBlockEntity {
    fn resource_location(&self) -> &'static str {
        Self::ID
    }

    fn get_position(&self) -> BlockPos {
        self.position
    }

    fn tick(&self, world: &Arc<World>) {
        mark_piston_active(world.get_world_age());
        self.last_ticked.store(world.get_world_age());
        let current_progress = self.current_progress.load();
        self.last_progress.store(current_progress);
        if current_progress >= 1.0 {
            let pos = self.position;
            world.remove_block_entity(&pos);
            if world.get_block(&pos) == &Block::MOVING_PISTON {
                if self.pushed_block_state.is_air() {
                    world.set_block_state(
                        &pos,
                        self.pushed_block_state.id,
                        BlockFlags::FORCE_STATE | BlockFlags::MOVED,
                    );
                } else {
                    let updated_state = Self::without_waterlogging(
                        world.update_from_neighbor_shapes(self.pushed_block_state.id, &pos),
                    );
                    world.set_block_state(
                        &pos,
                        updated_state,
                        BlockFlags::NOTIFY_ALL | BlockFlags::MOVED,
                    );
                    world.update_neighbors(&pos, None);
                    Self::notify_self(world, &pos);
                }
            }
            return;
        }
        let new_progress = (current_progress + 0.5).min(1.0);
        self.push_entities(world, new_progress);
        self.current_progress.store(new_progress);
    }

    fn from_nbt(nbt: &pumpkin_nbt::compound::NbtCompound, position: BlockPos) -> Self
    where
        Self: Sized,
    {
        let pushed_block_state = nbt
            .get(BLOCK_STATE)
            .and_then(BlockStateCodec::state_from_tag)
            .map_or(Block::AIR.default_state, BlockState::from_id);
        let facing = nbt.get_byte(FACING).unwrap_or(0);
        let last_progress = nbt.get_float(LAST_PROGRESS).unwrap_or(0.0);
        let extending = nbt.get_bool(EXTENDING).unwrap_or(false);
        let source = nbt.get_bool(SOURCE).unwrap_or(false);
        Self {
            pushed_block_state,
            position,
            facing: BlockDirection::from_index(facing as u8).unwrap_or(BlockDirection::Down),
            current_progress: last_progress.into(),
            last_progress: last_progress.into(),
            last_ticked: 0.into(),
            extending,
            source,
        }
    }

    fn write_nbt(&self, nbt: &mut NbtCompound) {
        self.write_moving_state(nbt);
    }

    fn chunk_data_nbt(&self) -> Option<NbtCompound> {
        let mut nbt = NbtCompound::new();
        self.write_moving_state(&mut nbt);
        Some(nbt)
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}
