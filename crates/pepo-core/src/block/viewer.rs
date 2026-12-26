use std::sync::{Arc, atomic::Ordering};

use pepo_util::math::position::BlockPos;

use crate::{block::entities::BlockEntity, world::World};

pub use pepo_inventory::ViewerCountTracker;

pub trait ViewerCountTrackerExt {
    fn update_viewer_count<T>(&self, entity: &T, world: &Arc<World>, position: &BlockPos)
    where
        T: BlockEntity + ViewerCountListener + 'static;
}

impl ViewerCountTrackerExt for ViewerCountTracker {
    fn update_viewer_count<T>(&self, entity: &T, world: &Arc<World>, position: &BlockPos)
    where
        T: BlockEntity + ViewerCountListener + 'static,
    {
        let current = self.current.load(Ordering::Relaxed);
        let old = self.old.swap(current, Ordering::Relaxed);
        let closed_to_zero = self.closed_to_zero.swap(false, Ordering::Relaxed);
        if closed_to_zero && old == 0 && current == 0 {
            // opened and closed within the tick: vanilla reported both
            entity.on_container_open(world, position);
            entity.on_viewer_count_update(world, position, 0, 1);
            world.flush_synced_block_events();
            entity.on_container_close(world, position);
            entity.on_viewer_count_update(world, position, 1, 0);
            world.flush_synced_block_events();
        }
        if closed_to_zero && old > 0 && current > 0 {
            // closed and re-opened within the tick: vanilla reported the close and then the open
            entity.on_container_close(world, position);
            entity.on_viewer_count_update(world, position, old, 0);
            entity.on_container_open(world, position);
            entity.on_viewer_count_update(world, position, 0, current);
            world.flush_synced_block_events();
            // the scheduled recheck keeps its timeline (vanilla `scheduleRecheck` does not reschedule)
        }
        if old != current {
            match (old, current) {
                (n, 0) if n > 0 => {
                    entity.on_container_close(world, position);
                }
                (0, n) if n > 0 => {
                    entity.on_container_open(world, position);
                }
                _ => {} // Ignore
            }

            entity.on_viewer_count_update(world, position, old, current);
            // Vanilla queues the lid event while handling the open/close packet, so it is sent in that very tick
            world.flush_synced_block_events();
            // Vanilla `incrementOpeners`: the first opener schedules a recheck (5 ticks; Pepo's open lands a tick
            // after vanilla's, so the first interval is 3).
            if old == 0
                && current > 0
                && entity.rechecks_openers()
                && self.recheck.load(Ordering::Relaxed) == 0
            {
                self.recheck.store(3, Ordering::Relaxed);
                return;
            }
        }
        let pending = self.recheck.load(Ordering::Relaxed);
        if pending > 0 {
            if pending == 1 {
                // `recheckOpeners`: reports the count again (a block event even when unchanged), repeating every
                // 5 ticks while someone still has the container open.
                entity.on_viewer_count_update(world, position, current, current);
                self.recheck
                    .store(if current > 0 { 5 } else { 0 }, Ordering::Relaxed);
            } else {
                self.recheck.store(pending - 1, Ordering::Relaxed);
            }
        }
    }
}

pub trait ViewerCountListener: Send + Sync {
    /// Whether the container re-reports its viewer count every 5 ticks while open (chests and ender chests).
    fn rechecks_openers(&self) -> bool {
        false
    }

    fn on_container_open(&self, _world: &Arc<World>, _position: &BlockPos) {}

    fn on_container_close(&self, _world: &Arc<World>, _position: &BlockPos) {}

    fn on_viewer_count_update(
        &self,
        _world: &Arc<World>,
        _position: &BlockPos,
        _old: u16,
        _new: u16,
    ) {
    }
}
