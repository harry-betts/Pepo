use super::{Controls, Goal};

use crate::entity::EntityBase;
use crate::entity::ai::goal::revenge::MobFilter;
use crate::entity::ai::pathfinder::NavigatorGoal;
use crate::entity::mob::Mob;
use crate::entity::predicate::EntityPredicate;
use crate::plugin::api::events::entity::entity_target::TargetReason;
use pumpkin_util::math::vector3::Vector3;
use rand::RngExt;

const MAX_ATTACK_TIME: i64 = 20;

pub struct MeleeAttackGoal {
    goal_control: Controls,
    speed: f64,
    pause_when_mob_idle: bool,
    //path: Path, TODO: add path when Navigation is implemented
    #[expect(dead_code)]
    target_location: Vector3<f64>,
    update_countdown_ticks: i32,
    pub cooldown: i32,
    attack_interval_ticks: i32,
    /// Vanilla `MeleeAttackGoal.canUse` checks only every 20 ticks; brain driven mobs (warden) start at once.
    start_throttle: bool,
    last_update_time: i64,
    last_target_position: Option<Vector3<f64>>,
    gate: Option<MobFilter>,
    attack: Option<fn(&dyn Mob, &dyn EntityBase)>,
    /// Vanilla `ATTACK_COOLING_DOWN` set by another behaviour: no attack while it is above zero (warden sonic boom).
    blocked_while: Option<std::sync::Arc<std::sync::atomic::AtomicI32>>,
    /// Does not start while this counter is above zero (a brain walk target takes a few ticks to become a path).
    start_delay: Option<std::sync::Arc<std::sync::atomic::AtomicI32>>,
}

impl MeleeAttackGoal {
    #[must_use]
    pub fn new(speed: f64, pause_when_mob_idle: bool) -> Self {
        Self {
            goal_control: Controls::MOVE | Controls::LOOK,
            speed,
            pause_when_mob_idle,
            target_location: Vector3::new(0.0, 0.0, 0.0),
            update_countdown_ticks: 0,
            cooldown: 0,
            attack_interval_ticks: 20,
            start_throttle: true,
            last_update_time: 0,
            last_target_position: None,
            gate: None,
            attack: None,
            blocked_while: None,
            start_delay: None,
        }
    }

    /// Extra condition for starting and for continuing
    #[must_use]
    pub const fn gated_by(mut self, gate: MobFilter) -> Self {
        self.gate = Some(gate);
        self
    }

    /// Replaces the swing and hit, vanilla `checkAndPerformAttack` overrides.
    #[must_use]
    pub const fn performing(mut self, attack: fn(&dyn Mob, &dyn EntityBase)) -> Self {
        self.attack = Some(attack);
        self
    }

    /// No attack while `counter` is above zero (the goal keeps walking).
    #[must_use]
    pub fn blocked_while(mut self, counter: std::sync::Arc<std::sync::atomic::AtomicI32>) -> Self {
        self.blocked_while = Some(counter);
        self
    }

    /// Does not start while `counter` is above zero.
    #[must_use]
    pub fn start_delayed_while(
        mut self,
        counter: std::sync::Arc<std::sync::atomic::AtomicI32>,
    ) -> Self {
        self.start_delay = Some(counter);
        self
    }

    /// Starts without the 20 tick `canUse` throttle (the warden's brain behaviours have none).
    #[must_use]
    pub const fn without_start_throttle(mut self) -> Self {
        self.start_throttle = false;
        self
    }

    /// Ticks between two attacks (default 20; the warden's brain attack waits 18 ticks plus the check tick).
    #[must_use]
    pub const fn with_attack_interval(mut self, ticks: i32) -> Self {
        self.attack_interval_ticks = ticks;
        self
    }

    #[must_use]
    pub fn get_max_cooldown(&self) -> i32 {
        self.get_tick_count(self.attack_interval_ticks)
    }
}

impl Goal for MeleeAttackGoal {
    fn can_start(&mut self, mob: &dyn Mob) -> bool {
        if self.gate.is_some_and(|gate| !gate(mob)) {
            return false;
        }
        if self
            .start_delay
            .as_ref()
            .is_some_and(|c| c.load(std::sync::atomic::Ordering::Relaxed) > 0)
        {
            return false;
        }
        let time = mob.get_entity().world.load().get_world_age();

        if self.start_throttle && time - self.last_update_time < MAX_ATTACK_TIME {
            return false;
        }
        self.last_update_time = time;

        let target = mob.get_mob_entity().get_target();

        let Some(target) = target.as_ref() else {
            return false;
        };
        if !target.get_entity().is_alive() {
            return false;
        }
        // Vanilla: a path to the target (reach 0) starts the goal, else only being in melee range does.
        let has_path = {
            let steered = mob.get_mob_entity().steered();
            let mut navigator = steered.navigator();
            navigator
                .create_path(
                    &steered.mob_entity().living_entity,
                    target.get_entity().pos.load(),
                    0,
                )
                .is_some()
        };
        has_path || mob.is_in_attack_range(target.as_ref())
    }

    fn should_continue(&mut self, mob: &dyn Mob) -> bool {
        if self.gate.is_some_and(|gate| !gate(mob)) {
            return false;
        }
        let target = mob.get_mob_entity().get_target().clone();

        let Some(target) = target else {
            return false;
        };
        if !target.get_entity().is_alive() {
            return false;
        }

        if !self.pause_when_mob_idle {
            let is_idle = mob.is_navigator_idle();
            return !is_idle;
        }

        let is_valid_target = !target
            .get_player()
            .is_some_and(|p| p.is_spectator() || p.is_creative());

        let in_range = mob
            .get_mob_entity()
            .is_in_position_target_range_pos(&target.get_entity().block_pos.load());

        in_range && is_valid_target
    }

    fn start(&mut self, mob: &dyn Mob) {
        mob.get_mob_entity().set_attacking(true);

        let target = mob.get_mob_entity().get_target().clone();
        if let Some(target) = target {
            let steered = mob.get_mob_entity().steered();
            let mut navigator = steered.navigator();
            let target_pos = target.get_entity().pos.load();
            navigator.set_progress(NavigatorGoal {
                current_progress: mob.get_entity().pos.load(),
                destination: target_pos,
                speed: self.speed,
                reach: 0,
            });
            // Vanilla `MeleeAttackGoal.start` leaves `pathedTarget` unset: the first `tick` always requests the path
            // again and draws the 4..10 tick countdown. With the position stored here the countdown stayed 0 and
            // every tick drew the 1 in 20 re-path, also on the airborne tick right after the start (no path from
            // the air: the mob stood still until the 20 tick `canUse` gate opened again).
            self.last_target_position = None;
        }
        self.update_countdown_ticks = 0;
        self.cooldown = 0;
    }

    fn stop(&mut self, mob: &dyn Mob) {
        // Only clear target if they switched to creative/spectator
        let should_clear = mob
            .get_mob_entity()
            .get_target()
            .as_deref()
            .is_some_and(|entity| {
                !EntityPredicate::ExceptCreativeOrSpectator.test(entity.get_entity())
            });
        if should_clear {
            mob.set_mob_target(None, TargetReason::ForgotTarget);
        }

        mob.get_mob_entity().set_attacking(false);

        // Vanilla: this.mob.getNavigation().stop()
        mob.get_mob_entity().steered().navigator().stop();
        self.last_target_position = None;
    }

    fn tick(&mut self, mob: &dyn Mob) {
        let target = mob.get_mob_entity().get_target().clone();
        let Some(target) = target else {
            return;
        };

        mob.get_mob_entity()
            .look_control
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .look_at_entity_with_range(&target, 30.0, 30.0);

        self.update_countdown_ticks = (self.update_countdown_ticks - 1).max(0);

        let current_target_pos = target.get_entity().pos.load();
        let has_line_of_sight =
            self.pause_when_mob_idle || mob.has_line_of_sight(target.get_entity());
        let should_update_nav = has_line_of_sight
            && self.update_countdown_ticks <= 0
            && (self.last_target_position.is_none_or(|last_pos| {
                current_target_pos.squared_distance_to_vec(&last_pos) >= 1.0
            }) || mob.get_random().random::<f32>() < 0.05);

        if should_update_nav {
            let mob_pos = mob.get_entity().pos.load();
            let dist_sq = mob_pos.squared_distance_to_vec(&current_target_pos);
            let steered = mob.get_mob_entity().steered();
            let mut navigator = steered.navigator();
            navigator.set_progress(NavigatorGoal {
                current_progress: mob_pos,
                destination: current_target_pos,
                speed: self.speed,
                reach: 0,
            });
            // vanilla `moveTo(target, speed)`: a failed request (the mob is in the air) keeps the path it follows
            navigator.keep_path_if_request_fails();
            self.last_target_position = Some(current_target_pos);
            self.update_countdown_ticks = 4 + mob.get_random().random_range(0..7);
            if dist_sq > 1024.0 {
                self.update_countdown_ticks += 10;
            } else if dist_sq > 256.0 {
                self.update_countdown_ticks += 5;
            }
            // TODO: add 15 more ticks when the path request fails.
            self.update_countdown_ticks = self.get_tick_count(self.update_countdown_ticks);
        }

        self.cooldown = (self.cooldown - 1).max(0);

        let blocked = self
            .blocked_while
            .as_ref()
            .is_some_and(|c| c.load(std::sync::atomic::Ordering::Relaxed) > 0);
        if self.cooldown <= 0
            && !blocked
            && mob.is_in_attack_range(target.as_ref())
            && mob.has_line_of_sight(target.get_entity())
        {
            self.cooldown = self.get_max_cooldown();
            if let Some(attack) = self.attack {
                attack(mob, target.as_ref());
                return;
            }

            mob.get_mob_entity().living_entity.swing_hand();
            let damaged = mob.do_hurt_target(target.as_ref());
            if damaged {
                mob.on_attack(target.as_ref());
            }
        }
    }

    fn should_run_every_tick(&self) -> bool {
        true
    }

    fn controls(&self) -> Controls {
        self.goal_control
    }
}
