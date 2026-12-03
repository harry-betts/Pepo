use crate::entity::ai::goal::{Controls, Goal};
use crate::entity::mob::Mob;
use crate::entity::mob::guardian::guardian_state;
use pumpkin_data::damage::DamageType;
use pumpkin_data::entity::EntityStatus;
use pumpkin_protocol::bedrock::server::ActorEventID;
use pumpkin_util::Difficulty;
use std::sync::atomic::Ordering::Relaxed;

/// Vanilla `Guardian.GuardianAttackGoal`: the beam charges while the guardian stands still and
/// looks at a visible target, then hurts it with indirect magic damage plus a melee hit.
///
pub struct GuardianAttackGoal {
    attack_time: i32,
    attack_duration: i32,
    elder: bool,
}

impl GuardianAttackGoal {
    #[must_use]
    pub const fn new(elder: bool) -> Self {
        Self {
            attack_time: 0,
            attack_duration: if elder { 60 } else { 80 },
            elder,
        }
    }
}

impl Goal for GuardianAttackGoal {
    fn can_start(&mut self, mob: &dyn Mob) -> bool {
        mob.get_mob_entity()
            .get_target()
            .is_some_and(|target| target.get_entity().is_alive())
    }

    /// Vanilla `canContinueToUse`: an elder keeps attacking at any range, a guardian only beyond 3 blocks.
    fn should_continue(&mut self, mob: &dyn Mob) -> bool {
        self.can_start(mob)
            && (self.elder
                || mob.get_mob_entity().get_target().is_some_and(|target| {
                    mob.get_entity()
                        .pos
                        .load()
                        .squared_distance_to_vec(&target.get_entity().pos.load())
                        > 9.0
                }))
    }

    fn start(&mut self, mob: &dyn Mob) {
        self.attack_time = -10;
        let mob_entity = mob.get_mob_entity();
        mob_entity.steered().navigator().stop();
        if let Some(target) = mob_entity.get_target() {
            mob_entity
                .look_control
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .look_at_entity_with_range(&target, 90.0, 90.0);
        }
    }

    /// Vanilla `stop`: the beam target is cleared and so is the attack target.
    fn stop(&mut self, mob: &dyn Mob) {
        self.attack_time = 0;
        if let Some(state) = guardian_state(mob) {
            state.beam.store(false, Relaxed);
            state.stroll_now.store(true, Relaxed);
        }
        mob.get_entity().set_synced_data(
            pumpkin_data::tracked_data::guardian::DATA_ID_ATTACK_TARGET,
            pumpkin_protocol::codec::var_int::VarInt(0),
        );
        mob.get_mob_entity().set_target(None);
    }

    fn should_run_every_tick(&self) -> bool {
        true
    }

    fn tick(&mut self, mob: &dyn Mob) {
        let mob_entity = mob.get_mob_entity();
        let Some(target) = mob_entity.get_target() else {
            return;
        };

        mob_entity.steered().navigator().stop();
        mob_entity
            .look_control
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .look_at_entity_with_range(&target, 90.0, 90.0);

        if !mob.has_line_of_sight(target.get_entity()) {
            mob_entity.set_target(None);
            return;
        }

        self.attack_time += 1;
        if self.attack_time == 0 {
            // Vanilla `setActiveAttackTarget` (the client draws the beam from this id) and the attack sound event
            if let Some(state) = guardian_state(mob) {
                state.beam.store(true, Relaxed);
            }
            mob.get_entity().set_synced_data(
                pumpkin_data::tracked_data::guardian::DATA_ID_ATTACK_TARGET,
                pumpkin_protocol::codec::var_int::VarInt(target.get_entity().entity_id),
            );
            let entity = &mob_entity.living_entity.entity;
            if !entity.is_silent() {
                entity.world.load().send_entity_status(
                    entity,
                    EntityStatus::GuardianAttackSound,
                    ActorEventID::None,
                );
            }
        } else if self.attack_time >= self.attack_duration {
            let world = mob_entity.living_entity.entity.world.load_full();
            let mut damage = 1.0_f32;
            if world.level_info.load().difficulty == Difficulty::Hard {
                damage += 2.0;
            }
            if self.elder {
                damage += 2.0;
            }
            let caller = mob.get_entity();
            let _ = target.damage_with_context(
                target.as_ref(),
                damage,
                DamageType::INDIRECT_MAGIC,
                None,
                Some(caller),
                Some(caller),
            );
            let _ = mob_entity.try_attack(caller, target.as_ref());
            mob_entity.set_target(None);
        }
    }

    fn controls(&self) -> Controls {
        Controls::MOVE | Controls::LOOK
    }
}
