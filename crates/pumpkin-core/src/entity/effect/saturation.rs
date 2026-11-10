use crate::entity::effect::MobEffect;
use crate::entity::living::LivingEntity;

pub struct SaturationMobEffect;

impl MobEffect for SaturationMobEffect {
    fn should_apply_effect_tick(&self, _duration: i32, _amplifier: u8) -> bool {
        true
    }

    fn apply_effect_tick(&self, living: &LivingEntity, amplifier: u8) {
        let world = living.entity.world.load();
        if let Some(entity) = world.get_entity_by_id(living.entity.entity_id)
            && let Some(player) = entity.get_player()
        {
            // Vanilla `FoodData.eat(amplifier + 1, 1.0F)`: nutrition n adds n * 1.0 * 2 saturation, capped by the new level.
            let hunger = u8::try_from(i32::from(amplifier) + 1).unwrap_or(u8::MAX);
            player.hunger_manager.add_hunger(hunger);
            player
                .hunger_manager
                .add_saturation(f32::from(hunger) * 1.0_f32 * 2.0);
        }
    }
}
