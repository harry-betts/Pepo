use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Arc, Weak};

use pumpkin_data::BlockState;
use pumpkin_data::attributes::Attributes;
use pumpkin_data::damage::DamageType;
use pumpkin_data::entity::{EntityStatus, EntityType};
use pumpkin_data::game_event::GameEvent;
use pumpkin_data::sound::Sound;
use pumpkin_data::tag::{self, Taggable};
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_protocol::bedrock::server::ActorEventID;
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::math::vector3::Vector3;
use pumpkin_world::world::BlockFlags;

use crate::entity::ageable::AgeableMob;
use crate::entity::ai::behavior::hunting::{self, Hunt};
use crate::entity::ai::pathfinder::node::PathType;
use crate::entity::ai::target_match::TargetMatch;
use crate::entity::{
    Entity, EntityBase,
    ai::goal::{
        look_at_entity::LookAtEntityGoal, melee_attack::MeleeAttackGoal, swim::SwimGoal,
        wander_around::WanderAroundGoal,
    },
    mob::{
        Mob, MobEntity,
        patrol::{LongDistancePatrolGoal, PatrolData, PatrollingMonster},
        raider::{
            self, PathfindToRaidGoal, Raider, RaiderCelebrationGoal, RaiderData,
            RaiderMoveThroughVillageGoal,
        },
    },
};

const RAVAGER_HUNTS: &[Hunt] = &[
    Hunt::new(3, TargetMatch::Type(&EntityType::PLAYER), true),
    Hunt::new(4, TargetMatch::VILLAGER_LIKE, true).only_mobs(is_adult),
    Hunt::new(4, TargetMatch::Type(&EntityType::IRON_GOLEM), true),
];

fn is_adult(mob: &dyn Mob) -> bool {
    !mob.as_ageable().is_some_and(AgeableMob::is_baby)
}

pub struct RavagerEntity {
    pub mob_entity: MobEntity,
    pub raider_data: RaiderData,
    /// Vanilla `attackTick` (10 after an attack: the head swing, immobile meanwhile).
    attack_tick: AtomicI32,
    /// Vanilla `stunnedTick` (40 after a blocked attack; a roar follows).
    stunned_tick: AtomicI32,
    /// Vanilla `roarTick` (20 after the stun; the roar itself fires at 10).
    roar_tick: AtomicI32,
}

impl RavagerEntity {
    #[must_use]
    pub fn new(entity: Entity) -> Arc<Self> {
        let mut mob_entity = MobEntity::new(entity);
        mob_entity
            .navigator
            .get_mut()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .set_pathfinding_malus(PathType::Leaves, 0.0);
        let ravager = Self {
            mob_entity,
            raider_data: RaiderData::default(),
            attack_tick: AtomicI32::new(0),
            stunned_tick: AtomicI32::new(0),
            roar_tick: AtomicI32::new(0),
        };
        let mob_arc = Arc::new(ravager);
        let mob_weak: Weak<dyn Mob> = {
            let mob_arc: Arc<dyn Mob> = mob_arc.clone();
            Arc::downgrade(&mob_arc)
        };

        {
            let goal_selector = &mob_arc.mob_entity.goals_selector;

            goal_selector.add_goal(0, Box::new(SwimGoal::default()));
            goal_selector.add_goal(3, Box::new(PathfindToRaidGoal::default()));
            goal_selector.add_goal(4, Box::new(MeleeAttackGoal::new(1.0, true)));
            goal_selector.add_goal(4, Box::new(LongDistancePatrolGoal::new(0.7, 0.595)));
            goal_selector.add_goal(4, Box::new(RaiderMoveThroughVillageGoal::new(1.05)));
            goal_selector.add_goal(5, Box::new(RaiderCelebrationGoal));
            goal_selector.add_goal(5, Box::new(WanderAroundGoal::water_avoiding(0.4)));
            goal_selector.add_goal(
                6,
                LookAtEntityGoal::with_default(mob_weak.clone(), &EntityType::PLAYER, 6.0),
            );
            goal_selector.add_goal(
                10,
                Box::new(LookAtEntityGoal::matching(
                    mob_weak,
                    TargetMatch::Mob,
                    8.0,
                    0.02,
                    false,
                )),
            );

            let target_selector = &mob_arc.mob_entity.target_selector;
            target_selector.add_goal(2, raider::revenge_goal());
            hunting::apply(target_selector, &mob_arc.mob_entity, RAVAGER_HUNTS);
        };

        mob_arc
    }

    /// Vanilla `Ravager.strongKnockback`: away from the ravager, 4 blocks/tick horizontally scaled by distance, 0.2 up.
    fn strong_knockback(&self, target: &dyn EntityBase) {
        let me = self.mob_entity.living_entity.entity.pos.load();
        let other = target.get_entity().pos.load();
        let dx = other.x - me.x;
        let dz = other.z - me.z;
        let d = (dx * dx + dz * dz).max(0.001);
        target
            .get_entity()
            .push_by(Vector3::new(dx / d * 4.0, 0.2, dz / d * 4.0));
    }

    /// Vanilla `Ravager.roar`: everything alive within 4 blocks that is not a ravager (and, without `mobGriefing`, not an
    /// armor stand either: the predicate `ROAR_TARGET_WITHOUT_GRIEFING` is the stricter one) takes 6 damage (illagers are
    /// spared) and a strong knockback (players are pushed by their client on the roar event).
    fn roar(&self) {
        let entity = &self.mob_entity.living_entity.entity;
        if !entity.is_alive() {
            return;
        }
        let world = entity.world.load();
        let griefing = world.level_info.load().game_rules.mob_griefing;
        let area = entity.bounding_box.load().expand(4.0, 4.0, 4.0);
        let me = self.get_mob_entity().living_entity.entity.entity_id;
        for e in world.get_entities_at_box(&area) {
            let Some(living) = e.get_living_entity() else {
                continue;
            };
            let target = e.get_entity();
            if target.entity_id == me
                || target.entity_type == &EntityType::RAVAGER
                || !living.entity.is_alive()
                || living.is_dead_or_dying()
                || (!griefing && target.entity_type == &EntityType::ARMOR_STAND)
            {
                continue;
            }
            if !is_illager(target.entity_type) {
                e.damage_with_context(
                    &*e,
                    6.0,
                    DamageType::MOB_ATTACK,
                    None,
                    Some(self),
                    Some(self),
                );
            }
            if e.get_player().is_none() {
                self.strong_knockback(&*e);
            }
        }
        world.emit_game_event(GameEvent::EntityAction.name(), entity.pos.load());
        world.send_entity_status(entity, EntityStatus::RavagerRoared, ActorEventID::None);
    }
}

fn is_illager(t: &'static EntityType) -> bool {
    t == &EntityType::PILLAGER
        || t == &EntityType::VINDICATOR
        || t == &EntityType::EVOKER
        || t == &EntityType::ILLUSIONER
}

impl Mob for RavagerEntity {
    fn mob_play_step_sound(&self, _pos: &BlockPos, _state: &BlockState) {
        self.play_entity_sound(Sound::EntityRavagerStep, 0.15, 1.0);
    }

    fn get_mob_entity(&self) -> &MobEntity {
        &self.mob_entity
    }

    fn get_attack_bounding_box(
        &self,
        horizontal_expansion: f64,
    ) -> pumpkin_util::math::boundingbox::BoundingBox {
        // Vanilla `Ravager.getAttackBoundingBox`
        super::attack_bounding_box(&self.mob_entity.living_entity.entity, horizontal_expansion)
            .expand(-0.05, 0.0, -0.05)
    }

    fn get_max_head_rotation(&self) -> f32 {
        45.0
    }

    /// Vanilla `Ravager.hasLineOfSight`: a stunned or roaring ravager sees nothing.
    fn has_line_of_sight(&self, target: &Entity) -> bool {
        if self.stunned_tick.load(Ordering::Relaxed) > 0
            || self.roar_tick.load(Ordering::Relaxed) > 0
        {
            return false;
        }
        self.mob_entity
            .sensing
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .has_line_of_sight(&self.mob_entity.living_entity.entity, target)
    }

    /// Vanilla `Ravager.updateControlFlags`: a raider rider does not take the controls away.
    fn keeps_controls_with_rider(&self, rider: &dyn EntityBase) -> bool {
        rider
            .get_entity()
            .entity_type
            .has_tag(&tag::EntityType::MINECRAFT_RAIDERS)
    }

    fn as_patrolling_monster(&self) -> Option<&dyn PatrollingMonster> {
        Some(self)
    }

    fn as_raider(&self) -> Option<&dyn Raider> {
        Some(self)
    }

    fn mob_write_nbt(&self, nbt: &mut NbtCompound) {
        self.write_raider_nbt(nbt);
        nbt.put_int("AttackTick", self.attack_tick.load(Ordering::Relaxed));
        nbt.put_int("StunTick", self.stunned_tick.load(Ordering::Relaxed));
        nbt.put_int("RoarTick", self.roar_tick.load(Ordering::Relaxed));
    }

    fn mob_read_nbt(&self, nbt: &NbtCompound) {
        self.read_raider_nbt(nbt);
        self.attack_tick
            .store(nbt.get_int("AttackTick").unwrap_or(0), Ordering::Relaxed);
        self.stunned_tick
            .store(nbt.get_int("StunTick").unwrap_or(0), Ordering::Relaxed);
        self.roar_tick
            .store(nbt.get_int("RoarTick").unwrap_or(0), Ordering::Relaxed);
    }

    /// Vanilla `Ravager.isImmobile`: attacking, stunned or roaring.
    fn is_mob_immobile(&self) -> bool {
        self.mob_entity.living_entity.is_dead_or_dying()
            || self.attack_tick.load(Ordering::Relaxed) > 0
            || self.stunned_tick.load(Ordering::Relaxed) > 0
            || self.roar_tick.load(Ordering::Relaxed) > 0
    }

    /// Vanilla `Ravager.doHurtTarget`: attack animation (event 4), 10 ticks immobile.
    fn do_hurt_target(&self, target: &dyn EntityBase) -> bool {
        let entity = &self.mob_entity.living_entity.entity;
        self.attack_tick.store(10, Ordering::Relaxed);
        entity.world.load().send_entity_status(
            entity,
            EntityStatus::StartAttacking,
            ActorEventID::StartAttacking,
        );
        self.play_entity_sound(Sound::EntityRavagerAttack, 1.0, 1.0);
        self.mob_entity.try_attack(self, target)
    }

    /// Vanilla `Ravager.blockedByItem`: a shield block stuns (half the time, 40 ticks, event 39) or knocks the blocker back,
    /// but only while it is not roaring.
    fn blocked_by_shield(&self, blocker: &dyn EntityBase) {
        if self.roar_tick.load(Ordering::Relaxed) != 0 {
            return;
        }
        if rand::random::<f64>() < 0.5 {
            let entity = &self.mob_entity.living_entity.entity;
            self.stunned_tick.store(40, Ordering::Relaxed);
            self.play_entity_sound(Sound::EntityRavagerStunned, 1.0, 1.0);
            entity.world.load().send_entity_status(
                entity,
                EntityStatus::RavagerStunned,
                ActorEventID::None,
            );
            blocker.push(self);
        } else {
            self.strong_knockback(blocker);
        }
        blocker
            .get_entity()
            .velocity_dirty
            .store(true, Ordering::SeqCst);
    }

    /// Vanilla `Ravager.aiStep` (after `Raider.aiStep`): speed lerp (0 while immobile), leaf breaking on a horizontal
    /// collision with `mobGriefing`, and the roar / attack / stun countdowns.
    fn mob_ai_step(&self) {
        let living = &self.mob_entity.living_entity;
        let entity = &living.entity;
        if !entity.is_alive() {
            return;
        }
        if self.is_mob_immobile() {
            living.set_attribute_base(&Attributes::MOVEMENT_SPEED, 0.0);
        } else {
            let goal = if self
                .mob_entity
                .target
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .is_some()
            {
                0.35
            } else {
                0.3
            };
            let cur = living.get_attribute_base(&Attributes::MOVEMENT_SPEED);
            living.set_attribute_base(&Attributes::MOVEMENT_SPEED, cur + (goal - cur) * 0.1);
        }
        let world = entity.world.load();
        if entity.horizontal_collision.load(Ordering::Relaxed)
            && world.level_info.load().game_rules.mob_griefing
        {
            let bb = entity.bounding_box.load().expand(0.2, 0.2, 0.2);
            let mut destroyed = false;
            for x in (bb.min.x.floor() as i32)..=(bb.max.x.floor() as i32) {
                for y in (bb.min.y.floor() as i32)..=(bb.max.y.floor() as i32) {
                    for z in (bb.min.z.floor() as i32)..=(bb.max.z.floor() as i32) {
                        let pos = BlockPos::new(x, y, z);
                        let block = world.get_block(&pos);
                        if block.has_tag(&tag::Block::MINECRAFT_LEAVES) {
                            destroyed |= world
                                .break_block(&pos, None, BlockFlags::NOTIFY_ALL)
                                .is_some();
                        }
                    }
                }
            }
            if !destroyed && entity.on_ground.load(Ordering::Relaxed) {
                living.jump_from_ground(1.0);
            }
        }
        let roar = self.roar_tick.load(Ordering::Relaxed);
        if roar > 0 {
            self.roar_tick.store(roar - 1, Ordering::Relaxed);
            if roar - 1 == 10 {
                self.roar();
            }
        }
        let attack = self.attack_tick.load(Ordering::Relaxed);
        if attack > 0 {
            self.attack_tick.store(attack - 1, Ordering::Relaxed);
        }
        let stun = self.stunned_tick.load(Ordering::Relaxed);
        if stun > 0 {
            self.stunned_tick.store(stun - 1, Ordering::Relaxed);
            if stun - 1 == 0 {
                self.play_entity_sound(Sound::EntityRavagerRoar, 1.0, 1.0);
                self.roar_tick.store(20, Ordering::Relaxed);
            }
        }
    }
}

impl PatrollingMonster for RavagerEntity {
    fn get_patrol_data(&self) -> &PatrolData {
        &self.raider_data.patrol_data
    }

    fn can_be_leader(&self) -> bool {
        false
    }
}

impl Raider for RavagerEntity {
    fn get_raider_data(&self) -> &RaiderData {
        &self.raider_data
    }

    fn get_celebrate_sound(&self) -> Sound {
        Sound::EntityRavagerCelebrate
    }
}
