use crate::entity::effect::MobEffect;
use crate::entity::living::LivingEntity;

/// Vanilla `AbsorptionMobEffect`: ticks every tick and ends as soon as the absorption hearts are used up.
pub struct AbsorptionMobEffect;

impl MobEffect for AbsorptionMobEffect {
    fn should_apply_effect_tick(&self, _duration: i32, _amplifier: u8) -> bool {
        true
    }

    fn keep_after_tick(&self, living: &LivingEntity, _amplifier: u8) -> bool {
        living.absorption.load() > 0.0
    }
}
