use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicI32, Ordering},
};

use pepo_data::BlockState;
use pepo_data::data_component_impl::EquipmentSlot;
use pepo_data::entity::EntityType;
use pepo_data::item_stack::ItemStack;
use pepo_data::tag::{self, Taggable};
use pepo_nbt::compound::NbtCompound;
use pepo_util::math::position::BlockPos;
use pepo_util::math::vector3::Vector3;

use crate::entity::{
    Entity, EntityBase,
    ageable::{AgeableData, AgeableMob},
    ai::brain::{Brain, memory::PackedMemories},
    ai::control::{Control, MoveControlTrait, flying_move_control::FlyingMoveControl},
    ai::goal::{Controls, Goal, swim::SwimGoal, tempt::TemptGoal},
    ai::pathfinder::Navigator,
    mob::{
        Mob, MobEntity,
        ghast::{GhastLookGoal, GhastMoveControl, RandomFloatAroundGoal},
    },
    passive::animal::Animal,
    player::Player,
};

mod ai;

const TEMPT_STOP_DISTANCE: f64 = 7.0;
const FLOAT_DISTANCE_TO_BLOCKS: i32 = 16;
const RESTRICTION_RADIUS: i32 = 32;
const UNHARNESSED_RESTRICTION_RADIUS: i32 = 64;
const HOME_SLACK: i32 = 16;

/// Represents a Happy Ghast, a passive flying mob.
///
/// Wiki: <https://minecraft.wiki/w/Happy_Ghast>
pub struct HappyGhastEntity {
    pub mob_entity: MobEntity,
    pub ageable_data: AgeableData,
    pub server_still_timeout: AtomicI32,
    pub leash_holder_time: AtomicI32,
    pub is_leash_holder: AtomicBool,
    pub stays_still: AtomicBool,
}

impl HappyGhastEntity {
    pub fn new(entity: Entity) -> Arc<Self> {
        let mob_entity = MobEntity::new(entity);
        let happy_ghast = Self {
            mob_entity,
            ageable_data: AgeableData::default(),
            server_still_timeout: AtomicI32::new(0),
            leash_holder_time: AtomicI32::new(0),
            is_leash_holder: AtomicBool::new(false),
            stays_still: AtomicBool::new(false),
        };
        let mob_arc = Arc::new(happy_ghast);

        // the navigation only serves the ghastling; the adult steers its move control
        {
            let mut navigator = mob_arc
                .mob_entity
                .navigator
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            *navigator = Navigator::flying();
            navigator.set_can_float(true);
            navigator.set_required_path_length(48.0);
        };
        *mob_arc
            .mob_entity
            .move_control
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) =
            Box::new(HappyGhastMoveControl::new());

        {
            let goal_selector = &mob_arc.mob_entity.goals_selector;
            // vanilla removes the goals of a ghastling: every goal is gated on adulthood
            goal_selector.add_goal(
                3,
                Box::new(AdultOnly::new(Box::new(SwimGoal::default()), true)),
            );
            goal_selector.add_goal(
                4,
                Box::new(AdultOnly::new(
                    Box::new(TemptGoal::for_non_pathfinder(
                        1.0,
                        tempts_adult,
                        false,
                        TEMPT_STOP_DISTANCE,
                    )),
                    false,
                )),
            );
            goal_selector.add_goal(
                5,
                Box::new(AdultOnly::new(
                    Box::new(RandomFloatAroundGoal::new(FLOAT_DISTANCE_TO_BLOCKS)),
                    false,
                )),
            );
            goal_selector.add_goal(
                5,
                Box::new(AdultOnly::new(Box::new(GhastLookGoal::new()), true)),
            );
        };

        mob_arc
    }

    fn is_wearing_body_armor(&self) -> bool {
        !self
            .mob_entity
            .living_entity
            .entity_equipment
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(&EquipmentSlot::BODY)
            .is_empty()
    }

    /// Vanilla `HappyGhast.checkRestriction`: wander around where it is left.
    fn check_restriction(&self) {
        let mob = &self.mob_entity;
        let entity = self.get_entity();
        if entity.is_leashed() || entity.has_passengers() {
            return;
        }
        let radius = if !self.is_baby() && !self.is_wearing_body_armor() {
            UNHARNESSED_RESTRICTION_RADIUS
        } else {
            RESTRICTION_RADIUS
        };
        let pos = entity.block_pos.load();
        if mob.has_position_target() && mob.position_target_range.load(Ordering::Relaxed) == radius
        {
            let slack = i64::from(radius + HOME_SLACK);
            let home = mob.position_target.load();
            let (dx, dy, dz) = (
                i64::from(home.0.x - pos.0.x),
                i64::from(home.0.y - pos.0.y),
                i64::from(home.0.z - pos.0.z),
            );
            if dx * dx + dy * dy + dz * dz < slack * slack {
                return;
            }
        }
        mob.set_home_to(pos, radius);
    }

    pub fn set_server_still_timeout(&self, timeout: i32) {
        self.server_still_timeout.store(timeout, Ordering::Relaxed);
        self.sync_stay_still_flag();
    }

    #[must_use]
    pub fn is_on_still_timeout(&self) -> bool {
        self.stays_still.load(Ordering::Relaxed)
            || self.server_still_timeout.load(Ordering::Relaxed) > 0
    }

    fn set_leash_holder(&self, is_leash_holder: bool) {
        self.is_leash_holder
            .store(is_leash_holder, Ordering::Relaxed);
        let entity = self.get_entity();
        entity.set_synced_data(
            pepo_data::tracked_data::happy_ghast::IS_LEASH_HOLDER,
            is_leash_holder,
        );
    }

    /// Vanilla `HappyGhast.scanPlayerAboveGhast`: someone standing on its back holds it still.
    fn scan_player_above(&self) -> bool {
        let entity = self.get_entity();
        let world = entity.world.load();
        let players = world.players.load();
        if players.is_empty() {
            return false;
        }
        let own = entity.bounding_box.load();
        let (min, max) = (own.min, own.max);
        players.iter().any(|player| {
            let other = player.get_entity();
            let pos = other.pos.load();
            !player.is_spectator()
                && pos.x >= min.x - 1.0
                && pos.x < max.x + 1.0
                && pos.y >= max.y - 1.0E-5
                && pos.y < max.y + (max.y - min.y) / 2.0
                && pos.z >= min.z - 1.0
                && pos.z < max.z + 1.0
                && other.get_vehicle().is_none_or(|vehicle| {
                    vehicle.get_entity().entity_type != &EntityType::HAPPY_GHAST
                })
        })
    }

    /// Vanilla `HappyGhast.continuousHeal`: every second in rain or snow, else every 30 seconds.
    fn continuous_heal(&self) {
        let living = &self.mob_entity.living_entity;
        let entity = self.get_entity();
        if !living.is_alive() || living.health.load() >= living.get_max_health() {
            return;
        }
        let world = entity.world.load();
        let interval = if world.is_raining_at(&entity.block_pos.load()) {
            20
        } else {
            600
        };
        if entity.tick_count.load(Ordering::Relaxed) % interval == 0 {
            living.heal(1.0);
        }
    }

    fn sync_stay_still_flag(&self) {
        let stays_still = self.server_still_timeout.load(Ordering::Relaxed) > 0;
        self.stays_still.store(stays_still, Ordering::Relaxed);
        let entity = self.get_entity();
        entity.set_synced_data(
            pepo_data::tracked_data::happy_ghast::STAYS_STILL,
            stays_still,
        );
    }
}

impl AgeableMob for HappyGhastEntity {
    fn get_ageable_data(&self) -> &AgeableData {
        &self.ageable_data
    }
}

/// Vanilla tempt items of the adult: the harness items until it wears one, food afterwards.
fn tempts_adult(mob: &dyn Mob, stack: &ItemStack) -> bool {
    let ghast = mob.cast_any().downcast_ref::<HappyGhastEntity>();
    let food_only = ghast.is_some_and(|ghast| ghast.is_wearing_body_armor() || ghast.is_baby());
    stack.item.has_tag(if food_only {
        &tag::Item::MINECRAFT_HAPPY_GHAST_FOOD
    } else {
        &tag::Item::MINECRAFT_HAPPY_GHAST_TEMPT_ITEMS
    })
}

/// A goal of the adult ghast; vanilla swaps the goal set when the ghastling grows up.
struct AdultOnly {
    goal: Box<dyn Goal>,
    /// Vanilla `HappyGhastFloatGoal` / look control: not while it holds still.
    unless_still: bool,
}

impl AdultOnly {
    fn new(goal: Box<dyn Goal>, unless_still: bool) -> Self {
        Self { goal, unless_still }
    }

    fn allowed(&self, mob: &dyn Mob) -> bool {
        mob.cast_any()
            .downcast_ref::<HappyGhastEntity>()
            .is_some_and(|ghast| {
                !(ghast.is_baby() || self.unless_still && ghast.is_on_still_timeout())
            })
    }
}

impl Goal for AdultOnly {
    fn can_start(&mut self, mob: &dyn Mob) -> bool {
        self.allowed(mob) && self.goal.can_start(mob)
    }

    fn should_continue(&mut self, mob: &dyn Mob) -> bool {
        self.allowed(mob) && self.goal.should_continue(mob)
    }

    fn start(&mut self, mob: &dyn Mob) {
        self.goal.start(mob);
    }

    fn stop(&mut self, mob: &dyn Mob) {
        self.goal.stop(mob);
    }

    fn tick(&mut self, mob: &dyn Mob) {
        self.goal.tick(mob);
    }

    fn should_run_every_tick(&self) -> bool {
        self.goal.should_run_every_tick()
    }

    fn controls(&self) -> Controls {
        self.goal.controls()
    }
}

/// Vanilla `Ghast.GhastMoveControl` (careful) for the adult, `FlyingMoveControl(180, true)` for the
/// ghastling.
struct HappyGhastMoveControl {
    adult: GhastMoveControl,
    baby: FlyingMoveControl,
}

impl HappyGhastMoveControl {
    const fn new() -> Self {
        Self {
            adult: GhastMoveControl::careful(),
            baby: FlyingMoveControl::new(180, true),
        }
    }
}

impl Control for HappyGhastMoveControl {}

impl MoveControlTrait for HappyGhastMoveControl {
    fn tick(&mut self, mob: &dyn Mob) {
        let Some(ghast) = mob.cast_any().downcast_ref::<HappyGhastEntity>() else {
            return;
        };
        if ghast.is_baby() {
            self.baby.tick(mob);
        } else if ghast.is_on_still_timeout() {
            // `Mob.stopInPlace`
            self.adult.set_wait();
            ghast
                .mob_entity
                .living_entity
                .movement_input
                .store(Vector3::default());
            ghast.get_entity().velocity.store(Vector3::default());
        } else {
            self.adult.tick(mob);
        }
    }

    fn set_wanted_position(&mut self, x: f64, y: f64, z: f64, speed_modifier: f64) {
        self.adult.set_wanted_position(x, y, z, speed_modifier);
        self.baby.set_wanted_position(x, y, z, speed_modifier);
    }

    fn has_wanted(&self) -> bool {
        self.adult.has_wanted()
    }

    fn set_wait(&mut self) {
        self.adult.set_wait();
    }

    fn get_speed_modifier(&self) -> f64 {
        self.adult.get_speed_modifier()
    }

    fn get_wanted_position(&self) -> Vector3<f64> {
        self.adult.get_wanted_position()
    }
}

impl Animal for HappyGhastEntity {
    fn is_food(&self, item_stack: &ItemStack) -> bool {
        item_stack
            .item
            .has_tag(&tag::Item::MINECRAFT_HAPPY_GHAST_FOOD)
    }
}

impl Mob for HappyGhastEntity {
    /// Vanilla `HappyGhast.travel`: `travelFlying` at `flyingSpeed * 5 / 3` in every medium.
    fn travel(&self, caller: &dyn EntityBase) -> bool {
        let living = &self.mob_entity.living_entity;
        let speed = living.get_attribute_value(&pepo_data::attributes::Attributes::FLYING_SPEED)
            as f32
            * 5.0
            / 3.0;
        living.travel_flying_uniform(caller, speed);
        true
    }

    /// Vanilla `HappyGhast.getControllingPassenger`: the first passenger when it is a player, the ghast wears a harness
    /// (body armour) and it is not on its still timeout; otherwise the mob rider rule.
    fn mob_controlling_passenger(&self) -> Option<Arc<dyn EntityBase>> {
        let first = self.mob_entity.first_passenger()?;
        let wearing_harness = self
            .mob_entity
            .living_entity
            .entity_equipment
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .equipment
            .get(&pepo_data::data_component_impl::EquipmentSlot::BODY)
            .is_some_and(|stack| !stack.is_empty());
        if wearing_harness && !self.is_on_still_timeout() && first.get_player().is_some() {
            return Some(first);
        }
        self.mob_rider_controller(first)
    }

    /// Vanilla `HappyGhast.getRiddenInput` / `tickRidden` / `getRiddenRotation`: the rider's strafe and forward input along
    /// its pitch (backwards at half speed, jump lifts by 0.5), scaled by `3.9 * flyingSpeed`; the yaw turns 8 percent of the
    /// way to the rider's yaw per tick and the pitch is half the rider's.
    fn server_ridden_travel(&self, caller: &dyn EntityBase, rider: &Player) -> bool {
        let entity = self.get_entity();
        let living = &self.mob_entity.living_entity;
        let rider_entity = rider.get_entity();
        let input = rider.last_input.load(Ordering::Relaxed);
        let left = input & pepo_protocol::java::server::play::SPlayerInput::LEFT != 0;
        let right = input & pepo_protocol::java::server::play::SPlayerInput::RIGHT != 0;
        let forward = input & pepo_protocol::java::server::play::SPlayerInput::FORWARD != 0;
        let backward = input & pepo_protocol::java::server::play::SPlayerInput::BACKWARD != 0;
        let jump = input & pepo_protocol::java::server::play::SPlayerInput::JUMP != 0;
        let xxa = f32::from(i8::from(left) - i8::from(right));
        let zza = f32::from(i8::from(forward) - i8::from(backward));
        let rider_pitch = rider_entity.pitch.load();
        let (mut forward_part, mut vertical) = (0.0f32, 0.0f32);
        if zza != 0.0 {
            let rad = rider_pitch * 0.017_453_292;
            forward_part = pepo_util::math::cos(rad);
            vertical = -pepo_util::math::sin(rad);
            if zza < 0.0 {
                forward_part *= -0.5;
                vertical *= -0.5;
            }
        }
        if jump {
            vertical += 0.5;
        }
        let flying_speed =
            living.get_attribute_value(&pepo_data::attributes::Attributes::FLYING_SPEED);
        let ridden = Vector3::new(f64::from(xxa), f64::from(vertical), f64::from(forward_part))
            * (3.9 * flying_speed);

        let old_yaw = entity.yaw.load();
        let wrapped = pepo_util::math::wrap_degrees(rider_entity.yaw.load() - old_yaw);
        let yaw = old_yaw + wrapped * 0.08;
        entity.yaw.store(yaw);
        entity.pitch.store(rider_pitch * 0.5);
        entity.body_yaw.store(yaw);
        entity.head_yaw.store(yaw);

        // vanilla: the rider's client moves the mount
        if !crate::entity::mob::rider_needs_server_travel(rider) {
            return false;
        }
        living.set_speed(living.get_speed());
        living.movement_input.store(ridden);
        living.travel_ridden(caller, || {
            let _ = self.travel(caller);
        });
        true
    }

    fn mob_support_quad_leash_as_holder(&self) -> bool {
        true
    }

    fn can_dispenser_equip_into_slot(
        &self,
        slot: &pepo_data::data_component_impl::EquipmentSlot,
    ) -> bool {
        *slot == pepo_data::data_component_impl::EquipmentSlot::BODY
    }

    fn should_stay_close_to_leash_holder(&self) -> bool {
        false
    }

    /// Vanilla `HappyGhast` steps silently.
    fn mob_play_step_sound(&self, _pos: &BlockPos, _state: &BlockState) {}

    fn as_ageable(&self) -> Option<&dyn AgeableMob> {
        Some(self)
    }

    fn as_animal(&self) -> Option<&dyn Animal> {
        Some(self)
    }

    fn mob_write_nbt(&self, nbt: &mut NbtCompound) {
        nbt.put_int(
            "still_timeout",
            self.server_still_timeout.load(Ordering::Relaxed),
        );
    }

    fn mob_read_nbt(&self, nbt: &NbtCompound) {
        if let Some(timeout) = nbt.get_int("still_timeout") {
            self.set_server_still_timeout(timeout);
        }
    }

    fn get_ambient_sound(&self) -> Option<pepo_data::sound::Sound> {
        Some(if self.get_mob_entity().living_entity.is_baby() {
            pepo_data::sound::Sound::EntityGhastlingAmbient
        } else {
            pepo_data::sound::Sound::EntityHappyGhastAmbient
        })
    }

    fn get_ambient_sound_interval(&self) -> i32 {
        if self.get_entity().has_passengers() {
            720
        } else {
            120
        }
    }

    fn get_mob_entity(&self) -> &MobEntity {
        &self.mob_entity
    }

    fn mob_tick(&self, _caller: &dyn EntityBase) {
        let leash_time = self.leash_holder_time.load(Ordering::Relaxed);
        if leash_time > 0 {
            self.leash_holder_time.fetch_sub(1, Ordering::Relaxed);
        }
        self.set_leash_holder(leash_time > 0);

        let still_timeout = self.server_still_timeout.load(Ordering::Relaxed);
        if still_timeout > 0 {
            let entity = self.get_entity();
            if entity.tick_count.load(Ordering::Relaxed) > 60 {
                self.server_still_timeout.fetch_sub(1, Ordering::Relaxed);
            }
            self.sync_stay_still_flag();
        }

        if self.scan_player_above() {
            self.set_server_still_timeout(10);
        }
        self.continuous_heal();
        self.check_restriction();
    }

    fn make_brain(&self, packed: &PackedMemories) -> Brain {
        ai::make_brain(self, packed)
    }

    /// Vanilla `HappyGhast.customServerAiStep`: only the ghastling runs its brain.
    fn custom_server_ai_step(&self, _caller: &dyn EntityBase) {
        if self.is_baby() {
            self.mob_entity.tick_brain(self);
            self.mob_entity.with_brain(self, |brain| {
                brain.set_active_activity_to_first_valid(&[
                    pepo_data::environment_attribute::Activity::Panic,
                    pepo_data::environment_attribute::Activity::Idle,
                ]);
            });
        }
    }

    fn mob_init_data_tracker(&self) {
        let entity = self.get_entity();
        let is_baby = entity.age.load(Ordering::Relaxed) < 0;
        if is_baby {
            entity.set_synced_data(pepo_data::tracked_data::happy_ghast::BABY_ID, true);
        }
        entity.set_synced_data(
            pepo_data::tracked_data::happy_ghast::IS_LEASH_HOLDER,
            self.is_leash_holder.load(Ordering::Relaxed),
        );
        entity.set_synced_data(
            pepo_data::tracked_data::happy_ghast::STAYS_STILL,
            self.stays_still.load(Ordering::Relaxed),
        );
    }

    fn mob_interact(&self, player: &Arc<Player>, item_stack: &mut ItemStack) -> bool {
        if self.is_baby() {
            return self.animal_interact(player, item_stack);
        }

        // Vanilla `HappyGhast.mobInteract`: wearing a harness (body slot) and not sneaking -> `doPlayerRide`
        // (`canAddPassenger`: fewer than 4 passengers).
        let wearing_harness = self
            .mob_entity
            .living_entity
            .entity_equipment
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .equipment
            .get(&pepo_data::data_component_impl::EquipmentSlot::BODY)
            .is_some_and(|stack| !stack.is_empty());
        let ent = &self.mob_entity.living_entity.entity;
        if wearing_harness
            && !player.get_entity().is_sneaking()
            && ent
                .passengers
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .len()
                < 4
        {
            let world = player.world();
            if let Some(vehicle) = world.get_entity_by_id(ent.entity_id)
                && let Some(passenger) = world.get_player_by_id(player.entity_id())
            {
                ent.add_passenger(vehicle, passenger as Arc<dyn EntityBase>);
            }
            return true;
        }

        self.animal_interact(player, item_stack)
    }
}
