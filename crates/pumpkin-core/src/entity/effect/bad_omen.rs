use crate::entity::effect::MobEffect;

/// Vanilla `BadOmenMobEffect` ticks every tick; the conversion into Raid Omen on entering a village is done by
/// `Player::tick_raid_omen`.
pub struct BadOmenMobEffect;

impl MobEffect for BadOmenMobEffect {
    fn should_apply_effect_tick(&self, _duration: i32, _amplifier: u8) -> bool {
        true
    }
}
