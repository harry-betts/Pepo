use std::sync::{
    Arc, Weak,
    atomic::{AtomicBool, AtomicI32, Ordering},
};

use pumpkin_data::BlockState;
use pumpkin_data::entity::EntityType;
use pumpkin_data::item_stack::ItemStack;
use pumpkin_data::tag::{self, Taggable};
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_util::math::position::BlockPos;

use crate::entity::{
    Entity, EntityBase,
    ageable::{AgeableData, AgeableMob},
    ai::goal::{
        look_around::RandomLookAroundGoal, look_at_entity::LookAtEntityGoal, swim::SwimGoal,
        tempt::TemptGoal, wander_around::WanderAroundGoal,
    },
    mob::{Mob, MobEntity},
    passive::animal::Animal,
    player::Player,
};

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
        let mob_weak: Weak<dyn Mob> = {
            let mob_arc: Arc<dyn Mob> = mob_arc.clone();
            Arc::downgrade(&mob_arc)
        };

        {
            let goal_selector = &mob_arc.mob_entity.goals_selector;

            goal_selector.add_goal(0, Box::new(SwimGoal::default()));
            goal_selector.add_goal(
                1,
                Box::new(TemptGoal::with_tag_and_stop_distance(
                    1.0,
                    &tag::Item::MINECRAFT_HAPPY_GHAST_TEMPT_ITEMS,
                    false,
                    7.0,
                )),
            );
            goal_selector.add_goal(2, Box::new(WanderAroundGoal::new(1.0)));
            goal_selector.add_goal(
                3,
                LookAtEntityGoal::with_default(mob_weak, &EntityType::PLAYER, 6.0),
            );
            goal_selector.add_goal(4, Box::new(RandomLookAroundGoal::default()));
        };

        mob_arc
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
            pumpkin_data::tracked_data::happy_ghast::IS_LEASH_HOLDER,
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
            pumpkin_data::tracked_data::happy_ghast::STAYS_STILL,
            stays_still,
        );
    }
}

impl AgeableMob for HappyGhastEntity {
    fn get_ageable_data(&self) -> &AgeableData {
        &self.ageable_data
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
        let speed = living.get_attribute_value(&pumpkin_data::attributes::Attributes::FLYING_SPEED) as f32 * 5.0 / 3.0;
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
            .get(&pumpkin_data::data_component_impl::EquipmentSlot::BODY)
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
        let left = input & pumpkin_protocol::java::server::play::SPlayerInput::LEFT != 0;
        let right = input & pumpkin_protocol::java::server::play::SPlayerInput::RIGHT != 0;
        let forward = input & pumpkin_protocol::java::server::play::SPlayerInput::FORWARD != 0;
        let backward = input & pumpkin_protocol::java::server::play::SPlayerInput::BACKWARD != 0;
        let jump = input & pumpkin_protocol::java::server::play::SPlayerInput::JUMP != 0;
        let xxa = f32::from(i8::from(left) - i8::from(right));
        let zza = f32::from(i8::from(forward) - i8::from(backward));
        let rider_pitch = rider_entity.pitch.load();
        let (mut forward_part, mut vertical) = (0.0f32, 0.0f32);
        if zza != 0.0 {
            let rad = rider_pitch * 0.017_453_292;
            forward_part = pumpkin_util::math::cos(rad);
            vertical = -pumpkin_util::math::sin(rad);
            if zza < 0.0 {
                forward_part *= -0.5;
                vertical *= -0.5;
            }
        }
        if jump {
            vertical += 0.5;
        }
        let flying_speed = living.get_attribute_value(&pumpkin_data::attributes::Attributes::FLYING_SPEED);
        let ridden = pumpkin_util::math::vector3::Vector3::new(
            f64::from(xxa),
            f64::from(vertical),
            f64::from(forward_part),
        ) * (3.9 * flying_speed);

        let old_yaw = entity.yaw.load();
        let wrapped = pumpkin_util::math::wrap_degrees(rider_entity.yaw.load() - old_yaw);
        let yaw = old_yaw + wrapped * 0.08;
        entity.yaw.store(yaw);
        entity.pitch.store(rider_pitch * 0.5);
        entity.body_yaw.store(yaw);
        entity.head_yaw.store(yaw);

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
        slot: &pumpkin_data::data_component_impl::EquipmentSlot,
    ) -> bool {
        *slot == pumpkin_data::data_component_impl::EquipmentSlot::BODY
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

    fn get_ambient_sound(&self) -> Option<pumpkin_data::sound::Sound> {
        Some(if self.get_mob_entity().living_entity.is_baby() {
            pumpkin_data::sound::Sound::EntityGhastlingAmbient
        } else {
            pumpkin_data::sound::Sound::EntityHappyGhastAmbient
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
    }

    fn mob_init_data_tracker(&self) {
        let entity = self.get_entity();
        let is_baby = entity.age.load(Ordering::Relaxed) < 0;
        if is_baby {
            entity.set_synced_data(pumpkin_data::tracked_data::happy_ghast::BABY_ID, true);
        }
        entity.set_synced_data(
            pumpkin_data::tracked_data::happy_ghast::IS_LEASH_HOLDER,
            self.is_leash_holder.load(Ordering::Relaxed),
        );
        entity.set_synced_data(
            pumpkin_data::tracked_data::happy_ghast::STAYS_STILL,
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
            .get(&pumpkin_data::data_component_impl::EquipmentSlot::BODY)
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
