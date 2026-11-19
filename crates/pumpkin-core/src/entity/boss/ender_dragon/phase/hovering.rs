use super::EnderDragonPhase;
use crate::entity::boss::ender_dragon::EnderDragonEntity;
use pumpkin_util::math::vector3::Vector3;

/// Vanilla `DragonHoverPhase`: stay where the phase began (target = own position), no transitions.
pub struct HoveringPhase;

impl super::Phase for HoveringPhase {
    fn get_type(&self) -> EnderDragonPhase {
        EnderDragonPhase::Hovering
    }

    fn tick(&self, dragon: &EnderDragonEntity) {
        let mut target = dragon
            .target_location
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if target.is_none() {
            let pos = dragon.mob_entity.living_entity.entity.pos.load();
            *target = Some(Vector3::new(pos.x, pos.y, pos.z));
        }
    }

    fn begin(&self, dragon: &EnderDragonEntity) {
        *dragon
            .target_location
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
    }

    fn is_sitting(&self) -> bool {
        true
    }

    fn get_fly_speed(&self) -> f32 {
        1.0
    }
}
