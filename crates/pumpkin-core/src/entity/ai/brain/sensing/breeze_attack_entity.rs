use super::super::BrainTick;
use super::super::memory::{MemoryModuleId, types};
use super::{Sensor, is_entity_attackable, nearest_living_entities::NearestLivingEntitySensor};
use crate::entity::predicate::EntityPredicate;

const REQUIRES: [MemoryModuleId; 3] = [
    types::NEAREST_LIVING_ENTITIES.id(),
    types::NEAREST_VISIBLE_LIVING_ENTITIES.id(),
    types::NEAREST_ATTACKABLE.id(),
];

/// Vanilla `BreezeAttackEntitySensor`: the nearest living entity (not creative or spectator)
/// the breeze may attack, taken from the full nearby list rather than the visible one.
pub struct BreezeAttackEntitySensor;

impl Sensor for BreezeAttackEntitySensor {
    fn requires(&self) -> &'static [MemoryModuleId] {
        &REQUIRES
    }

    fn do_tick(&mut self, tick: &mut BrainTick<'_>) {
        NearestLivingEntitySensor.do_tick(tick);
        let ctx = tick.visibility();
        let target = tick
            .state
            .get(types::NEAREST_LIVING_ENTITIES)
            .and_then(|all| {
                all.iter()
                    .find(|entity| {
                        EntityPredicate::ExceptCreativeOrSpectator.test(entity.get_entity())
                            && is_entity_attackable(&ctx, entity.as_ref())
                    })
                    .cloned()
            });
        tick.state.set_optional(types::NEAREST_ATTACKABLE, target);
    }
}
