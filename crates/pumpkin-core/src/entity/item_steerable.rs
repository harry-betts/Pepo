use std::any::Any;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};

pub trait ItemSteerable: Send + Sync {
    /// Attempts to boost speed. Returns `true` if boost was successfully activated.
    fn boost(&self) -> bool;

    fn as_any(&self) -> &dyn Any;
}

#[derive(Default)]
pub struct ItemBasedSteering {
    pub boosting: AtomicBool,
    pub boost_time: AtomicI32,
    pub boost_time_total: AtomicI32,
}

impl ItemBasedSteering {
    pub const MIN_BOOST_TIME: i32 = 140;
    pub const MAX_BOOST_TIME: i32 = 980; // vanilla `random.nextInt(841) + 140`

    #[must_use]
    pub fn boost(&self) -> bool {
        if self.boosting.load(Ordering::Relaxed) {
            false
        } else {
            self.boosting.store(true, Ordering::Relaxed);
            self.boost_time.store(0, Ordering::Relaxed);
            let random_range = Self::MAX_BOOST_TIME - Self::MIN_BOOST_TIME + 1;
            let random_time =
                (rand::random::<u32>() as i32).abs() % random_range + Self::MIN_BOOST_TIME;
            self.boost_time_total.store(random_time, Ordering::Relaxed);
            true
        }
    }

    pub fn tick_boost(&self) {
        if self.boosting.load(Ordering::Relaxed) {
            // vanilla `boosting && boostTime++ > boostTimeTotal()`
            let previous = self.boost_time.fetch_add(1, Ordering::Relaxed);
            let total = self.boost_time_total.load(Ordering::Relaxed);
            if previous > total {
                self.boosting.store(false, Ordering::Relaxed);
            }
        }
    }

    #[must_use]
    pub fn boost_factor(&self) -> f32 {
        if self.boosting.load(Ordering::Relaxed) {
            let current = self.boost_time.load(Ordering::Relaxed) as f32;
            let total = self.boost_time_total.load(Ordering::Relaxed).max(1) as f32;
            1.0 + 1.15 * (current / total * std::f32::consts::PI).sin()
        } else {
            1.0
        }
    }
}

/// Vanilla `Pig.tickRidden` / `Strider.tickRidden`: a mount steered by its player rider takes the rider's yaw and half of the rider's pitch
/// (`setRot(player.getYRot(), player.getXRot() * 0.5F)`, then the previous, body and head yaw follow).
pub fn adopt_rider_rotation(entity: &crate::entity::Entity, rider: Option<std::sync::Arc<dyn crate::entity::EntityBase>>) {
    let Some(rider) = rider else {
        return;
    };
    if rider.get_player().is_none() {
        return;
    }
    let rider_entity = rider.get_entity();
    let yaw = rider_entity.yaw.load();
    entity.yaw.store(yaw);
    entity.pitch.store(rider_entity.pitch.load() * 0.5);
    entity.body_yaw.store(yaw);
    entity.head_yaw.store(yaw);
}
