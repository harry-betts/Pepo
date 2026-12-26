use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};

use pepo_data::BlockState;
use pepo_data::data_component_impl::EquipmentSlot;
use pepo_data::entity::EntityType;
use pepo_data::item::Item;
use pepo_data::item_stack::ItemStack;
use pepo_data::sound::Sound;
use pepo_data::tag::{self, Taggable};
use pepo_nbt::compound::NbtCompound;
use pepo_util::math::position::BlockPos;

use crate::entity::{
    Entity, EntityBase,
    ageable::{AgeableData, AgeableMob},
    ai::goal::{
        breed::BreedGoal, escape_danger::EscapeDangerGoal, follow_parent::FollowParentGoal,
        look_around::RandomLookAroundGoal, look_at_entity::LookAtEntityGoal, swim::SwimGoal,
        tempt::TemptGoal, wander_around::WanderAroundGoal,
    },
    item_steerable::{ItemBasedSteering, ItemSteerable},
    mob::{
        Mob, MobEntity,
        equipment::equip_on_target,
        spawn::{EntitySpawnReason, SpawnGroupData, finalize_spawn},
    },
    passive::animal::Animal,
    player::Player,
    r#type::from_type,
};
use crate::world::World;

pub struct StriderEntity {
    pub mob_entity: MobEntity,
    pub ageable_data: AgeableData,
    pub steering: ItemBasedSteering,
    pub suffocating: AtomicBool,
}

impl StriderEntity {
    pub fn new(entity: Entity) -> Arc<Self> {
        let mob_entity = MobEntity::new(entity);
        let strider = Self {
            mob_entity,
            ageable_data: AgeableData::default(),
            steering: ItemBasedSteering::new(pepo_data::tracked_data::strider::DATA_BOOST_TIME),
            suffocating: AtomicBool::new(false),
        };
        let mob_arc = Arc::new(strider);
        let mob_weak: Weak<dyn Mob> = {
            let mob_arc: Arc<dyn Mob> = mob_arc.clone();
            Arc::downgrade(&mob_arc)
        };

        {
            let goal_selector = &mob_arc.mob_entity.goals_selector;

            goal_selector.add_goal(0, Box::new(SwimGoal::default()));
            goal_selector.add_goal(1, EscapeDangerGoal::new(1.65));
            goal_selector.add_goal(2, BreedGoal::new(1.0));
            goal_selector.add_goal(
                3,
                Box::new(TemptGoal::with_tag(
                    1.4,
                    &tag::Item::MINECRAFT_STRIDER_TEMPT_ITEMS,
                    false,
                )),
            );
            goal_selector.add_goal(4, Box::new(FollowParentGoal::new(1.1)));
            goal_selector.add_goal(5, Box::new(WanderAroundGoal::new(1.0)));
            goal_selector.add_goal(
                6,
                LookAtEntityGoal::with_default(mob_weak, &EntityType::PLAYER, 6.0),
            );
            goal_selector.add_goal(7, Box::new(RandomLookAroundGoal::default()));
        };

        mob_arc
    }

    #[must_use]
    pub fn is_suffocating(&self) -> bool {
        self.suffocating.load(Ordering::Relaxed)
    }

    pub fn set_suffocating(&self, suffocating: bool) {
        self.suffocating.store(suffocating, Ordering::Relaxed);
        let entity = self.get_entity();
        entity.set_synced_data(
            pepo_data::tracked_data::strider::DATA_SUFFOCATING,
            suffocating,
        );
    }
}

impl AgeableMob for StriderEntity {
    fn get_ageable_data(&self) -> &AgeableData {
        &self.ageable_data
    }

    fn default_baby_spawn_chance(&self) -> f32 {
        crate::entity::ageable::STRIDER_BABY_SPAWN_CHANCE
    }
}

impl Animal for StriderEntity {
    fn is_food(&self, item_stack: &ItemStack) -> bool {
        item_stack.item.has_tag(&tag::Item::MINECRAFT_STRIDER_FOOD)
    }
}

impl Mob for StriderEntity {
    /// Vanilla `Strider.tickRidden` / `getRiddenInput` / `getRiddenSpeed`: the rider's yaw and half its pitch, input (0, 0, 1)
    /// at `movementSpeed * (0.35 suffocating | 0.55) * boostFactor`.
    fn server_ridden_travel(&self, caller: &dyn EntityBase, rider: &Player) -> bool {
        crate::entity::item_steerable::adopt_rider_rotation(
            self.get_entity(),
            self.mob_controlling_passenger(),
        );
        self.steering.tick_boost(self.get_entity());
        // vanilla: the rider's client moves the mount
        if !crate::entity::mob::rider_needs_server_travel(rider) {
            return false;
        }
        let living = &self.mob_entity.living_entity;
        let factor = if self.is_suffocating() {
            0.35f32
        } else {
            0.55f32
        };
        let speed = (living.get_attribute_value(&pepo_data::attributes::Attributes::MOVEMENT_SPEED)
            * f64::from(factor)
            * f64::from(self.steering.boost_factor())) as f32;
        living.set_speed(speed);
        living
            .movement_input
            .store(pepo_util::math::vector3::Vector3::new(0.0, 0.0, 1.0));
        living.travel_ridden(caller, || {
            living.travel(caller);
        });
        true
    }

    fn mob_tick(&self, _caller: &dyn EntityBase) {
        crate::entity::item_steerable::adopt_rider_rotation(
            self.get_entity(),
            self.mob_controlling_passenger(),
        );
    }

    /// Vanilla `Strider.floatStrider`: in lava the strider is on ground when it stands above the stable half of the
    /// top lava block, otherwise it rises.
    fn post_tick(&self) {
        let entity = self.get_entity();
        if !entity.touching_lava.load(Ordering::Relaxed) {
            return;
        }
        let pos = entity.block_pos.load();
        let stable = entity.pos.load().y > f64::from(pos.0.y) + 0.5 - 1.0E-5
            && entity.world.load().get_block(&pos.up()) != &pepo_data::Block::LAVA;
        if stable {
            entity.on_ground.store(true, Ordering::Relaxed);
        } else {
            let mut velocity = entity.velocity.load() * 0.5;
            velocity.y += 0.05;
            entity.velocity.store(velocity);
        }
    }

    fn can_dispenser_equip_into_slot(&self, slot: &EquipmentSlot) -> bool {
        *slot == EquipmentSlot::SADDLE || self.mob_entity.can_pick_up_loot()
    }

    fn mob_controlling_passenger(&self) -> Option<Arc<dyn EntityBase>> {
        self.saddled_controlling_passenger(Some(&Item::WARPED_FUNGUS_ON_A_STICK))
    }

    fn mob_play_step_sound(&self, _pos: &BlockPos, _state: &BlockState) {
        let sound = if self.get_entity().touching_lava.load(Ordering::Relaxed) {
            Sound::EntityStriderStepLava
        } else {
            Sound::EntityStriderStep
        };
        self.play_entity_sound(sound, 1.0, 1.0);
    }

    /// Vanilla `Strider.finalizeSpawn`: 1/30 a zombified piglin rider (if monsters spawn),
    /// else 1/10 a baby strider rider.
    fn finalize_spawn(
        &self,
        world: &Arc<World>,
        _reason: EntitySpawnReason,
        group_data: Option<SpawnGroupData>,
    ) -> Option<SpawnGroupData> {
        if self.is_baby() {
            return self.finalize_spawn_super(group_data);
        }
        let entity = &self.mob_entity.living_entity.entity;
        let jockey = |entity_type: &'static EntityType| {
            let rider = from_type(entity_type, entity.pos.load(), world, uuid::Uuid::new_v4());
            rider.get_entity().set_rotation(entity.yaw.load(), 0.0);
            rider
        };
        let mut baby_spawn_chance = 0.0;
        if rand::random_range(0..30) == 0 && world.should_spawn_monsters() {
            let rider = jockey(&EntityType::ZOMBIFIED_PIGLIN);
            finalize_spawn(
                &rider,
                world,
                EntitySpawnReason::Jockey,
                Some(SpawnGroupData::Zombie {
                    is_baby: rand::random::<f32>() < 0.05,
                    can_spawn_jockey: false,
                }),
            );
            if let Some(mob) = rider.get_mob() {
                let _ = mob.get_mob_entity().set_item_slot(
                    &EquipmentSlot::MAIN_HAND,
                    ItemStack::new(1, &Item::WARPED_FUNGUS_ON_A_STICK),
                );
            }
            let _ = self
                .mob_entity
                .set_item_slot(&EquipmentSlot::SADDLE, ItemStack::new(1, &Item::SADDLE));
            self.mob_entity.set_guaranteed_drop(&EquipmentSlot::SADDLE);
            self.mob_entity.add_pending_rider(rider);
        } else if rand::random_range(0..10) == 0 {
            let rider = jockey(&EntityType::STRIDER);
            if let Some(mob) = rider.get_mob() {
                mob.spawn_as_baby();
            }
            finalize_spawn(&rider, world, EntitySpawnReason::Jockey, None);
            self.mob_entity.add_pending_rider(rider);
        } else {
            baby_spawn_chance = 0.5;
        }
        // Always a fresh group, as vanilla builds it.
        self.finalize_spawn_super(Some(SpawnGroupData::Ageable {
            group_size: 0,
            should_spawn_baby: true,
            baby_spawn_chance,
        }))
    }

    fn as_ageable(&self) -> Option<&dyn AgeableMob> {
        Some(self)
    }

    fn as_animal(&self) -> Option<&dyn Animal> {
        Some(self)
    }

    fn mob_write_nbt(&self, nbt: &mut NbtCompound) {
        self.write_ageable_nbt(nbt);
        self.steering.save(nbt);
    }

    fn mob_read_nbt(&self, nbt: &NbtCompound) {
        self.read_ageable_nbt(nbt);
        self.mob_entity
            .read_legacy_saddle(nbt.get_bool("Saddle") == Some(true));
        self.steering.load(self.get_entity(), nbt);
    }

    fn get_ambient_sound(&self) -> Option<pepo_data::sound::Sound> {
        let tempted = self
            .get_mob_entity()
            .goals_selector
            .is_running::<crate::entity::ai::goal::tempt::TemptGoal>();
        (!self.is_panicking() && !tempted).then_some(pepo_data::sound::Sound::EntityStriderAmbient)
    }

    fn get_mob_entity(&self) -> &MobEntity {
        &self.mob_entity
    }

    fn get_item_steerable(&self) -> Option<&dyn ItemSteerable> {
        Some(self)
    }

    fn can_use_slot(&self, slot: &EquipmentSlot) -> bool {
        *slot != EquipmentSlot::SADDLE
            || (self.mob_entity.living_entity.entity.is_alive() && !self.is_baby())
    }

    fn get_equip_sound(&self, slot: &EquipmentSlot) -> Option<Sound> {
        (*slot == EquipmentSlot::SADDLE).then_some(Sound::EntityStriderSaddle)
    }

    fn mob_init_data_tracker(&self) {
        let entity = self.get_entity();
        let is_baby = entity.age.load(Ordering::Relaxed) < 0;
        // Vanilla defaults (false): only sent once they change.
        entity
            .synched_data
            .define(pepo_data::tracked_data::strider::DATA_SUFFOCATING, false);
        entity
            .synched_data
            .define(pepo_data::tracked_data::strider::DATA_BABY_ID, false);
        if is_baby {
            entity.set_synced_data(pepo_data::tracked_data::strider::DATA_BABY_ID, true);
        }
        entity.set_synced_data(
            pepo_data::tracked_data::strider::DATA_SUFFOCATING,
            self.is_suffocating(),
        );
    }

    fn mob_interact(&self, player: &Arc<Player>, item_stack: &mut ItemStack) -> bool {
        if !self.is_food(item_stack)
            && self.is_saddled()
            && !self.get_entity().has_passengers()
            && !player.get_entity().is_sneaking()
        {
            let world = player.world();
            let ent = &self.mob_entity.living_entity.entity;
            if let Some(vehicle) = world.get_entity_by_id(ent.entity_id)
                && let Some(passenger) = world.get_player_by_id(player.entity_id())
            {
                ent.add_passenger(vehicle, passenger as Arc<dyn EntityBase>);
            }
            return true;
        }

        if self.animal_interact(player, item_stack) {
            return true;
        }
        self.is_equippable_in_slot(item_stack, &EquipmentSlot::SADDLE)
            && equip_on_target(self, player, item_stack)
    }
}

impl ItemSteerable for StriderEntity {
    fn boost(&self) -> bool {
        let boosted = self.steering.boost();
        if boosted {
            // vanilla `ItemBasedSteering.boost` stores the drawn total in the synched `DATA_BOOST_TIME`
            self.get_entity().set_synced_data(
                pepo_data::tracked_data::strider::DATA_BOOST_TIME,
                self.steering
                    .boost_time_total
                    .load(std::sync::atomic::Ordering::Relaxed),
            );
        }
        boosted
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}
