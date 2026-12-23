use pumpkin_data::effect::StatusEffect;

use crate::entity::effect::MobEffect;
use crate::entity::living::LivingEntity;

/// Vanilla `InstantenousMobEffect` held as an active effect: instant health or damage with a duration.
pub struct InstantMobEffect(pub &'static StatusEffect);

impl MobEffect for InstantMobEffect {
    fn should_apply_effect_tick(&self, _duration: i32, _amplifier: u8) -> bool {
        true
    }

    fn apply_effect_tick(&self, living: &LivingEntity, amplifier: u8) {
        living.apply_instant_effect(self.0, amplifier, None, None);
    }
}
