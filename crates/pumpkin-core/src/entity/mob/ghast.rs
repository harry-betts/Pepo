use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Weak};

use pumpkin_data::BlockDirection;
use pumpkin_data::attributes::Attributes;
use pumpkin_data::damage::DamageType;
use pumpkin_data::entity::EntityType;
use pumpkin_data::sound::Sound;
use pumpkin_data::tag::{self, Taggable};
use pumpkin_data::tracked_data;
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_util::math::boundingbox::BoundingBox;
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::math::vector3::Vector3;
use pumpkin_world::chunk::ChunkHeightmapType;

use crate::entity::ai::behavior::hunting::{self, Hunt};
use crate::entity::ai::control::move_control::Operation;
use crate::entity::ai::control::{Control, MoveControlTrait};
use crate::entity::ai::target_match::TargetMatch;
use crate::entity::custom_sound::CustomSound;
use crate::entity::projectile::fireball::FireballEntity;
use crate::entity::{
    Entity, EntityBase,
    ai::goal::{Controls, Goal},
    mob::{Mob, MobEntity},
};
use crate::world::World;

const GHAST_HUNTS: &[Hunt] = &[Hunt::new(1, TargetMatch::Type(&EntityType::PLAYER), true)
    .matching(hunting::within_four_blocks_height)];

pub struct GhastEntity {
    pub mob_entity: MobEntity,
    pub is_charging: AtomicBool,
    pub explosion_power: AtomicU8,
}

impl GhastEntity {
    pub const DEFAULT_EXPLOSION_POWER: u8 = 1;
    pub const XP_REWARD: u32 = 5;
    pub const FLYING_SPEED: f64 = 0.06;

    pub fn new(entity: Entity) -> Arc<Self> {
        let mob_entity = MobEntity::new(entity);
        let ghast = Self {
            mob_entity,
            is_charging: AtomicBool::new(false),
            explosion_power: AtomicU8::new(Self::DEFAULT_EXPLOSION_POWER),
        };

        let mob_arc = Arc::new(ghast);

        {
            let goal_selector = &mob_arc.mob_entity.goals_selector;

            // Priority 5: Random floating around
            goal_selector.add_goal(5, Box::new(RandomFloatAroundGoal::new(0)));

            *mob_arc
                .mob_entity
                .move_control
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) =
                Box::new(GhastMoveControl::new());

            // Priority 7: Face target / movement direction
            goal_selector.add_goal(7, Box::new(GhastLookGoal::new()));

            // Priority 7: Shoot large fireballs at target
            goal_selector.add_goal(
                7,
                Box::new(GhastShootFireballGoal::new(Arc::downgrade(&mob_arc))),
            );

            let target_selector = &mob_arc.mob_entity.target_selector;

            // Priority 1: Target nearest player within vertical proximity
            hunting::apply(target_selector, &mob_arc.mob_entity, GHAST_HUNTS);
        };

        mob_arc
    }

    pub fn set_charging(&self, charging: bool) {
        self.is_charging.store(charging, Ordering::Relaxed);
        let entity = &self.mob_entity.living_entity.entity;
        entity.set_synced_data(tracked_data::ghast::DATA_IS_CHARGING, charging);
    }

    #[must_use]
    pub fn is_charging(&self) -> bool {
        self.is_charging.load(Ordering::Relaxed)
    }

    #[must_use]
    pub fn get_explosion_power(&self) -> u8 {
        self.explosion_power.load(Ordering::Relaxed)
    }

    pub fn set_explosion_power(&self, power: u8) {
        self.explosion_power.store(power, Ordering::Relaxed);
    }

    #[must_use]
    pub fn check_ghast_spawn_rules(world: &World, pos: &BlockPos) -> bool {
        if world.level_info.load().difficulty == pumpkin_util::Difficulty::Peaceful {
            return false;
        }
        if rand::random_range(0..20) != 0 {
            return false;
        }
        let state = world.get_block_state(pos);
        state.is_air()
    }
}

/// Vanilla `Ghast.getSoundVolume`.
impl CustomSound for GhastEntity {
    fn hurt_sound(&self) -> Option<Sound> {
        Some(Sound::EntityGhastHurt)
    }

    fn death_sound(&self) -> Option<Sound> {
        Some(Sound::EntityGhastDeath)
    }

    fn sound_volume(&self) -> f32 {
        5.0
    }
}

impl Mob for GhastEntity {
    fn as_custom_sound(&self) -> Option<&dyn CustomSound> {
        Some(self)
    }

    fn mob_support_quad_leash_as_holder(&self) -> bool {
        true
    }

    fn get_mob_entity(&self) -> &MobEntity {
        &self.mob_entity
    }

    fn on_climbable(&self) -> bool {
        false
    }

    fn get_mob_gravity(&self) -> f64 {
        0.0 // Ghasts fly, no gravity applied in standard travel
    }

    fn get_mob_y_velocity_drag(&self) -> Option<f64> {
        Some(0.95)
    }

    fn mob_init_data_tracker(&self) {
        let entity = self.get_entity();
        if self.is_charging() {
            entity.set_synced_data(tracked_data::ghast::DATA_IS_CHARGING, true);
        }
    }

    fn mob_write_nbt(&self, nbt: &mut NbtCompound) {
        let power = self.get_explosion_power();
        nbt.put_byte("ExplosionPower", i8::try_from(power).unwrap_or(1));
    }

    fn mob_read_nbt(&self, nbt: &NbtCompound) {
        if let Some(power) = nbt.get_byte("ExplosionPower") {
            self.set_explosion_power(u8::try_from(power).unwrap_or(Self::DEFAULT_EXPLOSION_POWER));
        }
    }

    fn modify_incoming_damage_with_source(
        &self,
        amount: f32,
        damage_type: DamageType,
        source: Option<&dyn EntityBase>,
        cause: Option<&dyn EntityBase>,
    ) -> f32 {
        // vanilla `Ghast.hurtServer`: a reflected fireball does 1000 (a ghast's own or another mob's fireball only the normal 6)
        if is_reflected_fireball(source, cause) {
            1000.0
        } else {
            self.modify_incoming_damage(amount, damage_type)
        }
    }

    fn xp_reward(&self) -> u32 {
        Self::XP_REWARD
    }
}

/// Vanilla `Ghast.isReflectedFireball`: the direct entity is a `LargeFireball` AND the causing entity is a player.
///
/// Such a hit also skips the ghast's fire immunity (`Ghast.isInvulnerableTo` only keeps the `Invulnerable` tag check).
#[must_use]
pub fn is_reflected_fireball(
    source: Option<&dyn EntityBase>,
    cause: Option<&dyn EntityBase>,
) -> bool {
    source.is_some_and(|s| s.get_entity().entity_type.id == EntityType::FIREBALL.id)
        && cause.is_some_and(|c| c.get_player().is_some())
}

pub struct GhastLookGoal {
    goal_control: Controls,
}

impl Default for GhastLookGoal {
    fn default() -> Self {
        Self {
            goal_control: Controls::LOOK,
        }
    }
}

impl GhastLookGoal {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

impl Goal for GhastLookGoal {
    fn can_start(&mut self, _mob: &dyn Mob) -> bool {
        true
    }

    fn should_run_every_tick(&self) -> bool {
        true
    }

    fn tick(&mut self, mob: &dyn Mob) {
        let mob_entity = mob.get_mob_entity();
        let target_opt = mob_entity.get_target();

        if let Some(target) = target_opt {
            let mob_pos = mob_entity.living_entity.entity.pos.load();
            let target_pos = target.get_entity().pos.load();

            if mob_pos.squared_distance_to_vec(&target_pos) < 4096.0 {
                let dx = target_pos.x - mob_pos.x;
                let dz = target_pos.z - mob_pos.z;
                let yaw = (-f64::atan2(dx, dz).to_degrees()) as f32;
                mob_entity.living_entity.entity.yaw.store(yaw);
                mob_entity.living_entity.entity.body_yaw.store(yaw);
                mob_entity.living_entity.entity.head_yaw.store(yaw);
            }
        } else {
            let velocity = mob_entity.living_entity.entity.velocity.load();
            if velocity.x != 0.0 || velocity.z != 0.0 {
                let yaw = (-f64::atan2(velocity.x, velocity.z).to_degrees()) as f32;
                mob_entity.living_entity.entity.yaw.store(yaw);
                mob_entity.living_entity.entity.body_yaw.store(yaw);
                mob_entity.living_entity.entity.head_yaw.store(yaw);
            }
        }
    }

    fn controls(&self) -> Controls {
        self.goal_control
    }
}

pub struct GhastShootFireballGoal {
    ghast: Weak<GhastEntity>,
    charge_time: i32,
}

impl GhastShootFireballGoal {
    #[must_use]
    pub const fn new(ghast: Weak<GhastEntity>) -> Self {
        Self {
            ghast,
            charge_time: 0,
        }
    }
}

impl Goal for GhastShootFireballGoal {
    fn can_start(&mut self, _mob: &dyn Mob) -> bool {
        let Some(ghast) = self.ghast.upgrade() else {
            return false;
        };
        let target = ghast.mob_entity.get_target();
        target.is_some_and(|t| t.get_entity().is_alive())
    }

    fn should_continue(&mut self, _mob: &dyn Mob) -> bool {
        let Some(ghast) = self.ghast.upgrade() else {
            return false;
        };
        let target = ghast.mob_entity.get_target();
        target.is_some_and(|t| t.get_entity().is_alive())
    }

    fn start(&mut self, _mob: &dyn Mob) {
        self.charge_time = 0;
    }

    fn stop(&mut self, _mob: &dyn Mob) {
        if let Some(ghast) = self.ghast.upgrade() {
            ghast.set_charging(false);
        }
    }

    fn should_run_every_tick(&self) -> bool {
        true
    }

    fn tick(&mut self, _mob: &dyn Mob) {
        let Some(ghast) = self.ghast.upgrade() else {
            return;
        };

        let target_opt = ghast.mob_entity.get_target();
        let Some(target) = target_opt else {
            return;
        };

        let entity = &ghast.mob_entity.living_entity.entity;
        let ghast_pos = entity.pos.load();
        let target_pos = target.get_entity().pos.load();
        let dist_sq = ghast_pos.squared_distance_to_vec(&target_pos);

        if dist_sq < 4096.0 && entity.has_line_of_sight(target.get_entity()) {
            let world = entity.world.load();
            self.charge_time += 1;

            if self.charge_time == 10 {
                // vanilla `Ghast$GhastShootFireballGoal.tick`: level event 1015 (client plays `ghast.warn`)
                if !entity.is_silent() {
                    world.sync_world_event(
                        pumpkin_data::world::WorldEvent::SoundGhastWarning,
                        entity.block_pos.load(),
                        0,
                    );
                }
            }

            if self.charge_time == 20 {
                // level event 1016 (client plays `ghast.shoot`)
                if !entity.is_silent() {
                    world.sync_world_event(
                        pumpkin_data::world::WorldEvent::SoundGhastFireball,
                        entity.block_pos.load(),
                        0,
                    );
                }

                let yaw_rad = f64::from(entity.yaw.load()).to_radians();
                let pitch_rad = f64::from(entity.pitch.load()).to_radians();
                let view_x = -pitch_rad.cos() * yaw_rad.sin();
                let view_z = pitch_rad.cos() * yaw_rad.cos();

                let spawn_pos = Vector3::new(
                    ghast_pos.x + view_x * 4.0,
                    ghast_pos.y + 2.5,
                    ghast_pos.z + view_z * 4.0,
                );

                let target_y = target_pos.y + f64::from(target.get_entity().height()) * 0.5;
                let dir_x = target_pos.x - spawn_pos.x;
                let dir_y = target_y - spawn_pos.y;
                let dir_z = target_pos.z - spawn_pos.z;
                let direction = Vector3::new(dir_x, dir_y, dir_z);

                let fireball_base = Entity::from_uuid(
                    uuid::Uuid::new_v4(),
                    world.clone(),
                    spawn_pos,
                    &EntityType::FIREBALL,
                );

                let fireball = FireballEntity::new_shot(fireball_base, entity, direction);
                fireball
                    .explosion_power
                    .store(f32::from(ghast.get_explosion_power()), Ordering::Relaxed);

                world.spawn_entity_non_save(Arc::new(fireball));
                self.charge_time = -40;
            }
        } else if self.charge_time > 0 {
            self.charge_time -= 1;
        }

        ghast.set_charging(self.charge_time > 10);
    }

    fn controls(&self) -> Controls {
        Controls::empty()
    }
}

/// Vanilla `Ghast.GhastMoveControl` (non-careful variant): every 2..=6 ticks pushes the velocity towards the wanted position when the
/// swept box is free, otherwise gives up the move.
pub struct GhastMoveControl {
    wanted_x: f64,
    wanted_y: f64,
    wanted_z: f64,
    speed_modifier: f64,
    operation: Operation,
    float_duration: i32,
    /// Vanilla `careful` (happy ghast): keeps a block of clearance and avoids its tag.
    careful: bool,
}

impl GhastMoveControl {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            wanted_x: 0.0,
            wanted_y: 0.0,
            wanted_z: 0.0,
            speed_modifier: 0.0,
            operation: Operation::Wait,
            float_duration: 0,
            careful: false,
        }
    }

    #[must_use]
    pub const fn careful() -> Self {
        let mut control = Self::new();
        control.careful = true;
        control
    }

    /// Vanilla `canReach` without the `careful` and fluid cases: no block with a collision shape in the path that the moved box does not already contain.
    fn can_reach(mob: &dyn Mob, travel: Vector3<f64>, careful: bool) -> bool {
        let entity = &mob.get_mob_entity().living_entity.entity;
        let start = entity.bounding_box.load();
        let end = BoundingBox {
            min: start.min + travel,
            max: start.max + travel,
        };
        let swept = start.expand_towards(travel.x, travel.y, travel.z);
        let world = entity.world.load();
        if careful {
            let clearance = end.expand(1.0, 1.0, 1.0);
            for pos in BlockPos::iterate(clearance.min_block_pos(), clearance.max_block_pos()) {
                let (block, state) = world.get_block_and_state(&pos);
                if !state.is_air()
                    && (block.has_tag(&tag::Block::MINECRAFT_HAPPY_GHAST_AVOIDS)
                        || state.get_block_collision_shapes_at(&pos).next().is_some())
                {
                    return false;
                }
            }
        }
        for pos in BlockPos::iterate(swept.min_block_pos(), swept.max_block_pos()) {
            let state = world.get_block_state(&pos);
            if state.is_air() || end.intersects(&BoundingBox::from_block(&pos)) {
                continue;
            }
            if state.get_block_collision_shapes_at(&pos).next().is_some() {
                return false;
            }
        }
        true
    }
}

impl Default for GhastMoveControl {
    fn default() -> Self {
        Self::new()
    }
}

impl Control for GhastMoveControl {}

impl MoveControlTrait for GhastMoveControl {
    fn tick(&mut self, mob: &dyn Mob) {
        if self.operation != Operation::MoveTo {
            return;
        }
        self.float_duration -= 1;
        if self.float_duration > 0 {
            return;
        }
        self.float_duration += rand::random_range(0..5) + 2;
        let entity = &mob.get_mob_entity().living_entity.entity;
        let pos = entity.pos.load();
        let travel = Vector3::new(
            self.wanted_x - pos.x,
            self.wanted_y - pos.y,
            self.wanted_z - pos.z,
        );
        if Self::can_reach(mob, travel, self.careful) {
            let speed = mob
                .get_mob_entity()
                .living_entity
                .get_attribute_value(&Attributes::FLYING_SPEED)
                * 5.0
                / 3.0;
            let delta = travel.normalize() * speed;
            let velocity = entity.velocity.load();
            entity.velocity.store(velocity + delta);
        } else {
            self.operation = Operation::Wait;
        }
    }

    fn set_wanted_position(&mut self, x: f64, y: f64, z: f64, speed_modifier: f64) {
        self.wanted_x = x;
        self.wanted_y = y;
        self.wanted_z = z;
        self.speed_modifier = speed_modifier;
        self.operation = Operation::MoveTo;
    }

    fn has_wanted(&self) -> bool {
        self.operation == Operation::MoveTo
    }

    fn set_wait(&mut self) {
        self.operation = Operation::Wait;
    }

    fn get_speed_modifier(&self) -> f64 {
        self.speed_modifier
    }

    fn get_wanted_position(&self) -> Vector3<f64> {
        Vector3::new(self.wanted_x, self.wanted_y, self.wanted_z)
    }
}

/// Vanilla `Ghast.RandomFloatAroundGoal`: a random point within 16 blocks.
pub struct RandomFloatAroundGoal {
    /// A good point has a block within this many blocks of it; 0 accepts any point.
    distance_to_blocks: i32,
}

impl RandomFloatAroundGoal {
    #[must_use]
    pub const fn new(distance_to_blocks: i32) -> Self {
        Self { distance_to_blocks }
    }

    fn choose_random_position(pos: Vector3<f64>) -> Vector3<f64> {
        let offset = || f64::from((rand::random::<f32>() * 2.0 - 1.0) * 16.0);
        Vector3::new(pos.x + offset(), pos.y + offset(), pos.z + offset())
    }

    /// Vanilla `isGoodTarget`: an air block with some block in reach along an axis.
    fn is_good_target(world: &World, target: Vector3<f64>, distance: i32) -> bool {
        if distance <= 0 {
            return true;
        }
        let pos = BlockPos::floored_v(target);
        if !world.get_block_state(&pos).is_air() {
            return false;
        }
        BlockDirection::all().iter().any(|direction| {
            let offset = direction.to_offset();
            (1..distance).any(|i| {
                let other = BlockPos::new(
                    pos.0.x + offset.x * i,
                    pos.0.y + offset.y * i,
                    pos.0.z + offset.z * i,
                );
                !world.get_block_state(&other).is_air()
            })
        })
    }

    /// Vanilla `getSuitableFlyToPosition`: 64 tries, then any point, kept at the mob's height or
    /// below when the column above ground is under it.
    fn suitable_fly_to_position(&self, mob: &dyn Mob) -> Vector3<f64> {
        let mob_entity = mob.get_mob_entity();
        let entity = &mob_entity.living_entity.entity;
        let pos = entity.pos.load();
        let world = entity.world.load();
        for _ in 0..64 {
            let target = Self::choose_random_position(pos);
            if mob_entity.is_in_position_target_range_pos(&BlockPos::floored_v(target))
                && Self::is_good_target(&world, target, self.distance_to_blocks)
            {
                return target;
            }
        }
        let mut target = Self::choose_random_position(pos);
        let block = BlockPos::floored_v(target);
        let height =
            world.get_heightmap_height(ChunkHeightmapType::MotionBlocking, block.0.x, block.0.z)
                + 1;
        if height < block.0.y && height > world.dimension.min_y {
            target.y = pos.y - (pos.y - target.y).abs();
        }
        target
    }
}

impl Goal for RandomFloatAroundGoal {
    fn can_start(&mut self, mob: &dyn Mob) -> bool {
        let control = mob
            .get_mob_entity()
            .move_control
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !control.has_wanted() {
            return true;
        }
        let wanted = control.get_wanted_position();
        let pos = mob.get_mob_entity().living_entity.entity.pos.load();
        let dist_sq = (wanted - pos).length_squared();
        !(1.0..=3600.0).contains(&dist_sq)
    }

    fn should_continue(&mut self, _mob: &dyn Mob) -> bool {
        false
    }

    fn start(&mut self, mob: &dyn Mob) {
        let target = self.suitable_fly_to_position(mob);
        mob.get_mob_entity()
            .move_control
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .set_wanted_position(target.x, target.y, target.z, 1.0);
    }

    fn controls(&self) -> Controls {
        Controls::MOVE
    }
}
