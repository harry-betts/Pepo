use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crossbeam::atomic::AtomicCell;
use pumpkin_data::data_component_impl::EquipmentSlot;
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::math::vector3::Vector3;
use pumpkin_world::chunk::ChunkHeightmapType;

use crate::entity::EntityBase;
use crate::entity::ai::goal::{Controls, Goal};
use crate::entity::mob::Mob;
use crate::entity::mob::raider::create_ominous_banner;
use crate::entity::mob::spawn::EntitySpawnReason;

pub struct PatrolData {
    pub patrol_target: AtomicCell<Option<BlockPos>>,
    pub patrol_leader: AtomicBool,
    pub patrolling: AtomicBool,
}

impl Default for PatrolData {
    fn default() -> Self {
        Self {
            patrol_target: AtomicCell::new(None),
            patrol_leader: AtomicBool::new(false),
            patrolling: AtomicBool::new(false),
        }
    }
}

pub trait PatrollingMonster: Mob {
    fn get_patrol_data(&self) -> &PatrolData;

    fn can_be_leader(&self) -> bool {
        true
    }

    fn is_patrol_leader(&self) -> bool {
        self.get_patrol_data().patrol_leader.load(Ordering::Relaxed)
    }

    fn set_patrol_leader(&self, is_leader: bool) {
        self.get_patrol_data()
            .patrol_leader
            .store(is_leader, Ordering::Relaxed);
        self.set_patrolling(true);
    }

    fn is_patrolling(&self) -> bool {
        self.get_patrol_data().patrolling.load(Ordering::Relaxed)
    }

    fn set_patrolling(&self, patrolling: bool) {
        self.get_patrol_data()
            .patrolling
            .store(patrolling, Ordering::Relaxed);
    }

    fn get_patrol_target(&self) -> Option<BlockPos> {
        self.get_patrol_data().patrol_target.load()
    }

    fn set_patrol_target(&self, target: BlockPos) {
        self.get_patrol_data().patrol_target.store(Some(target));
        self.set_patrolling(true);
    }

    fn has_patrol_target(&self) -> bool {
        self.get_patrol_data().patrol_target.load().is_some()
    }

    fn can_join_patrol(&self) -> bool {
        true
    }

    fn find_patrol_target(&self) {
        let block_pos = self.get_mob_entity().living_entity.entity.block_pos.load();
        let dx: i32 = rand::random::<i32>().rem_euclid(1000) - 500;
        let dz: i32 = rand::random::<i32>().rem_euclid(1000) - 500;
        let target = BlockPos(Vector3::new(
            block_pos.0.x + dx,
            block_pos.0.y,
            block_pos.0.z + dz,
        ));
        self.set_patrol_target(target);
    }

    /// Vanilla `PatrollingMonster.finalizeSpawn`.
    fn finalize_patrol_spawn(&self, reason: EntitySpawnReason) {
        if !matches!(
            reason,
            EntitySpawnReason::Patrol | EntitySpawnReason::Event | EntitySpawnReason::Structure
        ) && self.can_be_leader()
        {
            let r: f32 = rand::random();
            if r < 0.06 {
                // vanilla `finalizeSpawn` sets the field directly: unlike `setPatrolLeader` it does not start patrolling
                self.get_patrol_data()
                    .patrol_leader
                    .store(true, Ordering::Relaxed);
            }
        }

        if self.is_patrol_leader() {
            self.get_mob_entity()
                .set_item_slot_and_drop_when_killed(&EquipmentSlot::HEAD, create_ominous_banner());
        }

        if reason == EntitySpawnReason::Patrol {
            self.set_patrolling(true);
        }
    }

    fn write_patrol_nbt(&self, nbt: &mut NbtCompound) {
        let data = self.get_patrol_data();
        if let Some(target) = data.patrol_target.load() {
            nbt.put_int("PatrolTargetX", target.0.x);
            nbt.put_int("PatrolTargetY", target.0.y);
            nbt.put_int("PatrolTargetZ", target.0.z);
        }
        nbt.put_bool("PatrolLeader", data.patrol_leader.load(Ordering::Relaxed));
        nbt.put_bool("Patrolling", data.patrolling.load(Ordering::Relaxed));
    }

    fn read_patrol_nbt(&self, nbt: &NbtCompound) {
        let data = self.get_patrol_data();
        if let (Some(x), Some(y), Some(z)) = (
            nbt.get_int("PatrolTargetX"),
            nbt.get_int("PatrolTargetY"),
            nbt.get_int("PatrolTargetZ"),
        ) {
            data.patrol_target
                .store(Some(BlockPos(Vector3::new(x, y, z))));
        }
        if let Some(leader) = nbt.get_bool("PatrolLeader") {
            data.patrol_leader.store(leader, Ordering::Relaxed);
        }
        if let Some(patrolling) = nbt.get_bool("Patrolling") {
            data.patrolling.store(patrolling, Ordering::Relaxed);
        }
    }
}

pub struct LongDistancePatrolGoal {
    speed_modifier: f64,
    leader_speed_modifier: f64,
    cooldown_until: i64,
}

impl LongDistancePatrolGoal {
    #[must_use]
    pub const fn new(speed_modifier: f64, leader_speed_modifier: f64) -> Self {
        Self {
            speed_modifier,
            leader_speed_modifier,
            cooldown_until: -1,
        }
    }
}

impl LongDistancePatrolGoal {
    /// Vanilla `findPatrolCompanions`: other joinable patrolling monsters within 16 blocks of the bounding box.
    fn find_patrol_companions(mob: &dyn Mob) -> Vec<Arc<dyn EntityBase>> {
        let entity = mob.get_entity();
        let world = entity.world.load();
        let area = entity.bounding_box.load().expand_all(16.0);
        world
            .get_entities_at_box(&area)
            .into_iter()
            .filter(|other| {
                other.get_entity().entity_id != entity.entity_id
                    && other
                        .get_mob()
                        .and_then(|m| m.as_patrolling_monster())
                        .is_some_and(|p| p.can_join_patrol())
            })
            .collect()
    }

    /// Vanilla `moveRandomly`: a random point within 8 blocks of the mob, on the surface.
    fn move_randomly(&self, mob: &dyn Mob) -> bool {
        let entity = mob.get_entity();
        let world = entity.world.load();
        let block_pos = entity.block_pos.load();
        let x = block_pos.0.x - 8 + rand::random_range(0..16);
        let z = block_pos.0.z - 8 + rand::random_range(0..16);
        let y = world.get_heightmap_height(ChunkHeightmapType::MotionBlockingNoLeaves, x, z) + 1;
        mob.get_mob_entity().steered().navigator().move_to_coords(
            f64::from(x),
            f64::from(y),
            f64::from(z),
            self.speed_modifier,
            &mob.get_mob_entity().living_entity,
        )
    }
}

impl Goal for LongDistancePatrolGoal {
    fn can_start(&mut self, mob: &dyn Mob) -> bool {
        let Some(patrol) = mob.as_patrolling_monster() else {
            return false;
        };
        // vanilla compares `Level.getGameTime()` (not the time of day) with the cooldown
        let game_time = mob.get_entity().world.load().get_world_age();
        let is_on_cooldown = game_time < self.cooldown_until;

        let target = mob.get_mob_entity().get_target();
        patrol.is_patrolling()
            && target.is_none()
            && patrol.has_patrol_target()
            && !is_on_cooldown
    }

    fn should_continue(&mut self, mob: &dyn Mob) -> bool {
        // vanilla keeps the default `canContinueToUse() == canUse()`, cooldown included
        self.can_start(mob)
    }

    fn controls(&self) -> Controls {
        Controls::MOVE
    }

    fn tick(&mut self, mob: &dyn Mob) {
        let Some(patrol) = mob.as_patrolling_monster() else {
            return;
        };
        let is_leader = patrol.is_patrol_leader();
        // vanilla only acts once the navigation is done
        if !mob.get_mob_entity().steered().navigator().is_done() {
            return;
        }
        let companions = Self::find_patrol_companions(mob);
        if patrol.is_patrolling() && companions.is_empty() {
            patrol.set_patrolling(false);
            return;
        }
        let Some(patrol_target) = patrol.get_patrol_target() else {
            return;
        };
        let entity = mob.get_entity();
        let pos = entity.pos.load();

        // `BlockPos.closerToCenterThan(position, 10.0)`
        let center_dx = f64::from(patrol_target.0.x) + 0.5 - pos.x;
        let center_dy = f64::from(patrol_target.0.y) + 0.5 - pos.y;
        let center_dz = f64::from(patrol_target.0.z) + 0.5 - pos.z;
        if is_leader
            && center_dx * center_dx + center_dy * center_dy + center_dz * center_dz < 100.0
        {
            patrol.find_patrol_target();
            return;
        }

        // aim 10 blocks along a direction that is bent by `yRot(90.0f)` (radians, as in vanilla) around the target
        let bottom_center = Vector3::new(
            f64::from(patrol_target.0.x) + 0.5,
            f64::from(patrol_target.0.y),
            f64::from(patrol_target.0.z) + 0.5,
        );
        let to_mob = pos.sub(&bottom_center);
        let cos = f64::from(pumpkin_util::math::cos(90.0));
        let sin = f64::from(pumpkin_util::math::sin(90.0));
        let rotated = Vector3::new(
            to_mob.x * cos + to_mob.z * sin,
            to_mob.y,
            to_mob.z * cos - to_mob.x * sin,
        );
        let bent = Vector3::new(
            rotated.x * 0.4 + bottom_center.x,
            rotated.y * 0.4 + bottom_center.y,
            rotated.z * 0.4 + bottom_center.z,
        );
        let step = bent.sub(&pos).normalize();
        let aim = Vector3::new(
            step.x * 10.0 + pos.x,
            step.y * 10.0 + pos.y,
            step.z * 10.0 + pos.z,
        );
        let aim_x = aim.x.floor() as i32;
        let aim_z = aim.z.floor() as i32;
        let world = entity.world.load();
        let aim_y =
            world.get_heightmap_height(ChunkHeightmapType::MotionBlockingNoLeaves, aim_x, aim_z)
                + 1;
        let speed = if is_leader {
            self.leader_speed_modifier
        } else {
            self.speed_modifier
        };
        let moved = mob.get_mob_entity().steered().navigator().move_to_coords(
            f64::from(aim_x),
            f64::from(aim_y),
            f64::from(aim_z),
            speed,
            &mob.get_mob_entity().living_entity,
        );
        if !moved {
            self.move_randomly(mob);
            self.cooldown_until = world.get_world_age() + 200;
        } else if is_leader {
            // the leader hands its waypoint to the patrol
            let waypoint = BlockPos(Vector3::new(aim_x, aim_y, aim_z));
            for companion in &companions {
                if let Some(other) = companion.get_mob().and_then(|m| m.as_patrolling_monster()) {
                    other.set_patrol_target(waypoint);
                }
            }
        }
    }
}
