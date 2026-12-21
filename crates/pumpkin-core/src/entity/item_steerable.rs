use std::any::Any;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};

use pumpkin_data::tracked_data::TrackedData;
use pumpkin_nbt::compound::NbtCompound;

use crate::entity::Entity;

pub trait ItemSteerable: Send + Sync {
    /// Attempts to boost speed. Returns `true` if boost was successfully activated.
    fn boost(&self) -> bool;

    fn as_any(&self) -> &dyn Any;
}

pub struct ItemBasedSteering {
    boost_time_data: TrackedData,
    pub boosting: AtomicBool,
    pub boost_time: AtomicI32,
    pub boost_time_total: AtomicI32,
}

impl ItemBasedSteering {
    pub const MIN_BOOST_TIME: i32 = 140;
    pub const MAX_BOOST_TIME: i32 = 700; // 26.4: uniform in 140..=700 (26.3 drew `nextInt(841) + 140`)

    #[must_use]
    pub const fn new(boost_time_data: TrackedData) -> Self {
        Self {
            boost_time_data,
            boosting: AtomicBool::new(false),
            boost_time: AtomicI32::new(0),
            boost_time_total: AtomicI32::new(0),
        }
    }

    #[must_use]
    pub fn boost(&self) -> bool {
        if self.boosting.load(Ordering::Relaxed) {
            false
        } else {
            self.boosting.store(true, Ordering::Relaxed);
            self.boost_time.store(0, Ordering::Relaxed);
            let random_range = Self::MAX_BOOST_TIME - Self::MIN_BOOST_TIME + 1;
            let random_time =
                (rand::random::<u32>() % random_range as u32) as i32 + Self::MIN_BOOST_TIME;
            self.boost_time_total.store(random_time, Ordering::Relaxed);
            true
        }
    }

    fn set_boost_time_total(&self, entity: &Entity, total: i32) {
        self.boost_time_total.store(total, Ordering::Relaxed);
        entity.set_synced_data(self.boost_time_data, total);
    }

    pub fn tick_boost(&self, entity: &Entity) {
        if self.boosting.load(Ordering::Relaxed) {
            // vanilla `boosting && boostTime++ > boostTimeTotal()`
            let previous = self.boost_time.fetch_add(1, Ordering::Relaxed);
            let total = self.boost_time_total.load(Ordering::Relaxed);
            if previous > total {
                self.boosting.store(false, Ordering::Relaxed);
                self.set_boost_time_total(entity, 0);
            }
        }
    }

    pub fn save(&self, nbt: &mut NbtCompound) {
        let mut data = NbtCompound::new();
        data.put_bool("boosting", self.boosting.load(Ordering::Relaxed));
        data.put_int("boost_time", self.boost_time.load(Ordering::Relaxed));
        data.put_int(
            "boost_time_total",
            self.boost_time_total.load(Ordering::Relaxed),
        );
        nbt.put_compound("item_based_steering", data);
    }

    pub fn load(&self, entity: &Entity, nbt: &NbtCompound) {
        let data = nbt.get_compound("item_based_steering");
        let get_int = |key| data.and_then(|d| d.get_int(key)).unwrap_or(0);
        let boosting = data.and_then(|d| d.get_bool("boosting")).unwrap_or(false);
        self.boosting.store(boosting, Ordering::Relaxed);
        self.boost_time
            .store(get_int("boost_time"), Ordering::Relaxed);
        let total = if boosting {
            get_int("boost_time_total")
        } else {
            0
        };
        // an idle mount keeps the default, so nothing is synced for it
        if total != 0 || self.boost_time_total.load(Ordering::Relaxed) != 0 {
            self.set_boost_time_total(entity, total);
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

/// Vanilla `Pig.tickRidden` / `Strider.tickRidden`.
///
/// A mount steered by its player rider takes the rider's yaw and half of the rider's pitch (`setRot(player.getYRot(), player.getXRot() * 0.5F)`, then the previous, body and head yaw follow).
///
pub fn adopt_rider_rotation(
    entity: &crate::entity::Entity,
    rider: Option<std::sync::Arc<dyn crate::entity::EntityBase>>,
) {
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
