use crate::entity::ai::goal::{Controls, Goal};
use crate::entity::mob::Mob;
use pumpkin_data::damage::DamageType;
use pumpkin_util::Difficulty;

/// Vanilla `Guardian.GuardianAttackGoal`: the beam charges while the guardian stands still and
/// looks at a visible target, then hurts it with indirect magic damage plus a melee hit.
///
/// Deviation: the client-side beam (attack target synched data) is not sent.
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

    fn should_continue(&mut self, mob: &dyn Mob) -> bool {
        self.can_start(mob)
    }

    fn start(&mut self, mob: &dyn Mob) {
        self.attack_time = -10;
        mob.get_mob_entity().steered().navigator().stop();
    }

    fn stop(&mut self, _mob: &dyn Mob) {
        self.attack_time = 0;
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
        if self.attack_time >= self.attack_duration {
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
