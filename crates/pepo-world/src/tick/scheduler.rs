use std::sync::{
    Mutex,
    atomic::{AtomicUsize, Ordering},
};

use pepo_util::math::position::BlockPos;
use rustc_hash::FxHashSet;

use crate::tick::{MAX_TICK_DELAY, OrderedTick, ScheduledTick};

pub struct ChunkTickScheduler<T> {
    inner: Mutex<Option<Box<ChunkTickSchedulerInner<T>>>>,
    offset: AtomicUsize,
}

struct ChunkTickSchedulerInner<T> {
    tick_queue: [Vec<OrderedTick<T>>; MAX_TICK_DELAY],
    /// Ticks due further away than the ring covers, with the number of steps left until they fire. They move into the
    /// ring once they come within its horizon (sniffer eggs schedule 4000+ ticks ahead).
    far_ticks: Vec<(u32, OrderedTick<T>)>,
    queued_ticks: FxHashSet<(BlockPos, T)>,
    /// Ticks that came due while the chunk did not tick blocks. They are set aside once, not queued again each step:
    /// there can be many of them, around every player.
    held: Vec<OrderedTick<T>>,
}

impl<'a, T: std::hash::Hash + Eq> ChunkTickScheduler<&'a T> {
    pub fn step_tick(&self) -> Vec<OrderedTick<&'a T>> {
        self.step(false)
    }

    fn step(&self, hold: bool) -> Vec<OrderedTick<&'a T>> {
        // Atomic update for the offset
        let current_offset = self.offset.fetch_add(1, Ordering::SeqCst) % MAX_TICK_DELAY;
        let next_offset = (current_offset + 1) % MAX_TICK_DELAY;
        self.offset.store(next_offset, Ordering::SeqCst);

        let mut inner_guard = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(inner) = inner_guard.as_mut() else {
            return Vec::new();
        };

        let res = std::mem::take(&mut inner.tick_queue[current_offset]);

        if !inner.far_ticks.is_empty() {
            // one step has passed: bring the far ticks that now fit into the ring
            let far = std::mem::take(&mut inner.far_ticks);
            for (remaining, tick) in far {
                let remaining = remaining - 1;
                if remaining as usize <= MAX_TICK_DELAY {
                    let index =
                        (next_offset + (remaining as usize).saturating_sub(1)) % MAX_TICK_DELAY;
                    inner.tick_queue[index].push(tick);
                } else {
                    inner.far_ticks.push((remaining, tick));
                }
            }
        }

        if hold {
            inner.held.extend(res);
            return Vec::new();
        }
        let res = if inner.held.is_empty() {
            res
        } else {
            let mut due = std::mem::take(&mut inner.held);
            due.extend(res);
            due
        };

        if !res.is_empty() {
            for next_tick in &res {
                inner
                    .queued_ticks
                    .remove(&(next_tick.position, next_tick.value));
            }
            if inner.queued_ticks.is_empty() {
                *inner_guard = None;
            }
        }
        res
    }

    /// A step for a chunk that does not tick blocks (vanilla `LevelTicks` skips its container): game time passes,
    /// but nothing runs. Due ticks wait and all run on the first step the chunk ticks again.
    pub fn hold_tick(&self) {
        self.step(true);
    }

    pub fn schedule_tick(&self, tick: &ScheduledTick<&'a T>, sub_tick_order: u64) {
        let offset = self.offset.load(Ordering::SeqCst);
        let mut inner_guard = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let inner = inner_guard.get_or_insert_with(|| {
            Box::new(ChunkTickSchedulerInner {
                tick_queue: std::array::from_fn(|_| Vec::new()),
                far_ticks: Vec::new(),
                queued_ticks: FxHashSet::default(),
                held: Vec::new(),
            })
        });

        if inner.queued_ticks.insert((tick.position, tick.value)) {
            // `step_tick` takes the slot at the current offset and then advances it, so a tick with delay `d`
            // (vanilla: due `d` ticks from now, delay 0 behaves like 1) belongs in the slot `d - 1` steps ahead.
            // Before this the tick ran one step late (every repeater/observer/lamp/fluid delay was +1 tick).
            let ordered = OrderedTick {
                priority: tick.priority,
                sub_tick_order,
                position: tick.position,
                value: tick.value,
            };
            if tick.delay as usize > MAX_TICK_DELAY {
                inner.far_ticks.push((tick.delay, ordered));
            } else {
                let index = (offset + (tick.delay as usize).saturating_sub(1)) % MAX_TICK_DELAY;
                inner.tick_queue[index].push(ordered);
            }
        }
    }

    pub fn is_scheduled(&self, pos: BlockPos, value: &T) -> bool {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
            .is_some_and(|inner| inner.queued_ticks.contains(&(pos, value)))
    }

    pub fn clear_area(&self, min: &BlockPos, max: &BlockPos) {
        let mut inner_guard = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(inner) = inner_guard.as_mut() else {
            return;
        };

        let contains = |position: &BlockPos| {
            position.0.x >= min.0.x
                && position.0.x < max.0.x
                && position.0.y >= min.0.y
                && position.0.y < max.0.y
                && position.0.z >= min.0.z
                && position.0.z < max.0.z
        };

        for queue in &mut inner.tick_queue {
            queue.retain(|tick| !contains(&tick.position));
        }
        inner.held.retain(|tick| !contains(&tick.position));
        inner
            .far_ticks
            .retain(|(_, tick)| !contains(&tick.position));
        inner
            .queued_ticks
            .retain(|(position, _)| !contains(position));
        let became_empty = inner.queued_ticks.is_empty();

        if became_empty {
            *inner_guard = None;
        }
    }

    pub fn has_ticks(&self) -> bool {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
            .is_some_and(|inner| !inner.queued_ticks.is_empty())
    }

    #[must_use]
    pub fn to_vec(&self) -> Vec<ScheduledTick<&'a T>> {
        let offset = self.offset.load(Ordering::SeqCst);
        let inner_guard = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(inner) = inner_guard.as_ref() else {
            return Vec::new();
        };

        let mut res = Vec::new();

        for i in 0..MAX_TICK_DELAY {
            let index = (offset + i) % MAX_TICK_DELAY;
            // Within one due slot, list ticks in firing order (priority, then sub-tick order) so a save/load
            // round trip keeps the vanilla order (`from_iter` re-numbers them in list order).
            let mut slot: Vec<&OrderedTick<&'a T>> = inner.tick_queue[index].iter().collect();
            if i == 0 {
                slot.extend(&inner.held);
            }
            slot.sort_by_key(|x| (x.priority, x.sub_tick_order));
            res.extend(slot.into_iter().map(|x| ScheduledTick {
                // inverse of the mapping in `schedule_tick`: slot `i` runs in `i + 1` steps
                delay: (i + 1) as u32,
                priority: x.priority,
                position: x.position,
                value: x.value,
            }));
        }
        let mut far: Vec<&(u32, OrderedTick<&'a T>)> = inner.far_ticks.iter().collect();
        far.sort_by_key(|(remaining, x)| (*remaining, x.priority, x.sub_tick_order));
        res.extend(far.into_iter().map(|(remaining, x)| ScheduledTick {
            delay: *remaining,
            priority: x.priority,
            position: x.position,
            value: x.value,
        }));
        res
    }
}

impl<'a, T: std::hash::Hash + Eq + 'static> FromIterator<ScheduledTick<&'a T>>
    for ChunkTickScheduler<&'a T>
{
    fn from_iter<I: IntoIterator<Item = ScheduledTick<&'a T>>>(iter: I) -> Self {
        let scheduler = Self::default();
        let iter = iter.into_iter();

        let (lower, _) = iter.size_hint();
        if lower > 0 {
            let mut inner_guard = scheduler
                .inner
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let inner = inner_guard.get_or_insert_with(|| {
                Box::new(ChunkTickSchedulerInner {
                    tick_queue: std::array::from_fn(|_| Vec::new()),
                    far_ticks: Vec::new(),
                    queued_ticks: FxHashSet::default(),
                    held: Vec::new(),
                })
            });
            inner.queued_ticks.reserve(lower);
        }

        // Vanilla `LevelChunkTicks.unpack` numbers loaded ticks in list order (below any newly scheduled tick),
        // so ticks sharing a due tick and priority fire in their saved order after a load.
        for (order, tick) in iter.enumerate() {
            scheduler.schedule_tick(&tick, order as u64);
        }
        scheduler
    }
}

impl<T> Default for ChunkTickScheduler<T> {
    fn default() -> Self {
        Self {
            inner: Mutex::new(None),
            offset: AtomicUsize::new(0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tick::TickPriority;

    static A: u32 = 1;
    static B: u32 = 2;
    static C: u32 = 3;

    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "the signature matches its siblings and the trait"
    )]
    fn tick(delay: u32, x: i32, value: &'static u32) -> ScheduledTick<&'static u32> {
        ScheduledTick {
            delay,
            priority: TickPriority::Normal,
            position: BlockPos::new(x, 0, 0),
            value,
        }
    }

    /// Steps the scheduler and returns, per step number (1 = first step), the positions' x that fired.
    fn run(scheduler: &ChunkTickScheduler<&'static u32>, steps: u32) -> Vec<(u32, i32)> {
        let mut fired = Vec::new();
        for step in 1..=steps {
            for t in scheduler.step_tick() {
                fired.push((step, t.position.0.x));
            }
        }
        fired
    }

    #[test]
    fn held_ticks_wait_and_all_fire_on_the_first_step_again() {
        let scheduler = ChunkTickScheduler::default();
        scheduler.schedule_tick(&tick(2, 1, &A), 0);
        scheduler.schedule_tick(&tick(5, 2, &B), 1);
        scheduler.schedule_tick(&tick(30, 3, &C), 2);
        for _ in 0..10 {
            scheduler.hold_tick();
        }
        assert!(scheduler.is_scheduled(BlockPos::new(1, 0, 0), &A));
        let mut fired = run(&scheduler, 25);
        fired.sort_unstable();
        // the two overdue ticks run at once, the third is still 20 steps out
        assert_eq!(fired, vec![(1, 1), (1, 2), (20, 3)]);
    }

    #[test]
    fn held_ticks_are_saved_and_cleared_with_the_others() {
        let scheduler = ChunkTickScheduler::default();
        scheduler.schedule_tick(&tick(1, 1, &A), 0);
        scheduler.hold_tick();
        scheduler.hold_tick();
        assert_eq!(scheduler.to_vec().len(), 1);
        assert!(scheduler.has_ticks());
        scheduler.clear_area(&BlockPos::new(0, -1, -1), &BlockPos::new(2, 1, 1));
        assert!(!scheduler.has_ticks());
    }

    #[test]
    fn far_ticks_fire_exactly_at_their_delay_and_in_order() {
        let scheduler = ChunkTickScheduler::default();
        // the ring holds 256 steps: around the boundary, plus a sniffer-egg sized delay
        scheduler.schedule_tick(&tick(4000, 7, &C), 2);
        scheduler.schedule_tick(&tick(256, 1, &A), 0);
        scheduler.schedule_tick(&tick(257, 2, &B), 1);
        scheduler.schedule_tick(&tick(3, 3, &A), 3);
        scheduler.schedule_tick(&tick(600, 4, &B), 4);
        assert!(scheduler.is_scheduled(BlockPos::new(7, 0, 0), &C));
        let fired = run(&scheduler, 4100);
        assert_eq!(fired, vec![(3, 3), (256, 1), (257, 2), (600, 4), (4000, 7)]);
        assert!(!scheduler.is_scheduled(BlockPos::new(7, 0, 0), &C));
    }

    #[test]
    fn far_ticks_survive_a_to_vec_round_trip() {
        let scheduler = ChunkTickScheduler::default();
        scheduler.schedule_tick(&tick(1000, 1, &A), 0);
        scheduler.schedule_tick(&tick(10, 2, &B), 1);
        let _ = run(&scheduler, 100);
        let saved = scheduler.to_vec();
        let delays: Vec<u32> = saved.iter().map(|t| t.delay).collect();
        assert_eq!(delays, vec![900]);
        let reloaded: ChunkTickScheduler<&'static u32> = saved.into_iter().collect();
        assert_eq!(run(&reloaded, 1000), vec![(900, 1)]);
    }
}
