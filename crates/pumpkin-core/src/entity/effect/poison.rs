use pumpkin_data::damage::DamageType;

use crate::entity::effect::MobEffect;
use crate::entity::living::LivingEntity;

pub struct PoisonMobEffect;

impl MobEffect for PoisonMobEffect {
    fn should_apply_effect_tick(&self, duration: i32, amplifier: u8) -> bool {
        super::periodic_tick(25, duration, amplifier)
    }

    fn apply_effect_tick(&self, living: &LivingEntity, _amplifier: u8) {
        let current_health = living.health.load();
        if current_health > 1.0
            && let Some(dyn_self) = living
                .entity
                .world
                .load()
                .get_entity_by_id(living.entity.entity_id)
        {
            // Vanilla hurts for exactly 1.0 whenever health > 1.0 (it can leave 0.5 hearts' worth of health).
            dyn_self.damage(&*dyn_self, 1.0, DamageType::MAGIC);
        }
    }
}
