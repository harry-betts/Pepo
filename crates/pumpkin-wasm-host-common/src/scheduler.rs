use crate::plugin::WasmPlugin;
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap, HashSet};
use std::sync::atomic::Ordering as AtomicOrdering;
use std::sync::{Arc, Mutex, Weak};

pub type TaskId = u32;

pub struct ScheduledTask<P = WasmPlugin> {
    pub id: TaskId,
    pub plugin: Arc<P>,
    pub handler_id: u32,
    pub next_tick: u64,
    pub period: Option<u64>,
}

impl<P> PartialEq for ScheduledTask<P> {
    fn eq(&self, other: &Self) -> bool {
        self.next_tick == other.next_tick
    }
}

impl<P> Eq for ScheduledTask<P> {}

impl<P> PartialOrd for ScheduledTask<P> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl<P> Ord for ScheduledTask<P> {
    fn cmp(&self, other: &Self) -> Ordering {
        // Reverse order so BinaryHeap is a min-heap
        other.next_tick.cmp(&self.next_tick)
    }
}

/// The scheduled tasks of every plugin. `P` is the plugin a task belongs to.
pub struct TaskScheduler<P = WasmPlugin> {
    tasks: Mutex<BinaryHeap<ScheduledTask<P>>>,
    /// Repeating tasks that are running right now, by id, with the plugin that owns each.
    running: Mutex<HashMap<TaskId, Weak<P>>>,
    /// Running tasks that were cancelled and must not be queued again.
    cancelled_tasks: Mutex<HashSet<TaskId>>,
    disabled_plugins: Mutex<Vec<Weak<P>>>,
    next_task_id: std::sync::atomic::AtomicU32,
}

impl<P> Default for TaskScheduler<P> {
    fn default() -> Self {
        Self::new()
    }
}

impl<P> TaskScheduler<P> {
    #[must_use]
    pub fn new() -> Self {
        Self {
            tasks: Mutex::new(BinaryHeap::new()),
            running: Mutex::new(HashMap::new()),
            cancelled_tasks: Mutex::new(HashSet::new()),
            disabled_plugins: Mutex::new(Vec::new()),
            next_task_id: std::sync::atomic::AtomicU32::new(0),
        }
    }

    pub fn schedule_delayed_task(
        &self,
        plugin: Arc<P>,
        handler_id: u32,
        delay: u64,
        current_tick: u64,
    ) -> TaskId {
        self.schedule(plugin, handler_id, delay, None, current_tick)
    }

    pub fn schedule_repeating_task(
        &self,
        plugin: Arc<P>,
        handler_id: u32,
        delay: u64,
        period: u64,
        current_tick: u64,
    ) -> TaskId {
        self.schedule(plugin, handler_id, delay, Some(period), current_tick)
    }

    fn schedule(
        &self,
        plugin: Arc<P>,
        handler_id: u32,
        delay: u64,
        period: Option<u64>,
        current_tick: u64,
    ) -> TaskId {
        let id = self.next_task_id.fetch_add(1, AtomicOrdering::SeqCst);
        let mut disabled_plugins = self
            .disabled_plugins
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if Self::is_plugin_disabled(&mut disabled_plugins, &plugin) {
            return id;
        }
        let task = ScheduledTask {
            id,
            plugin,
            handler_id,
            next_tick: current_tick.saturating_add(delay),
            period,
        };
        self.tasks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(task);
        id
    }

    /// Cancels the task `id` if it belongs to `plugin`. Other plugins' tasks are left alone.
    pub fn cancel_task(&self, plugin: &Arc<P>, id: TaskId) {
        let removed_waiting = {
            let mut tasks = self
                .tasks
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let before = tasks.len();
            tasks.retain(|task| !(task.id == id && Arc::ptr_eq(&task.plugin, plugin)));
            tasks.len() != before
        };
        if removed_waiting {
            return;
        }
        // A repeating task that is running is not in the queue; it is kept from going back.
        let owns_running = self
            .running
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(&id)
            .is_some_and(|owner| Weak::ptr_eq(owner, &Arc::downgrade(plugin)));
        if owns_running {
            self.cancelled_tasks
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .insert(id);
        }
    }

    pub fn disable_plugin(&self, plugin: &Arc<P>) {
        let mut disabled_plugins = self
            .disabled_plugins
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !Self::is_plugin_disabled(&mut disabled_plugins, plugin) {
            disabled_plugins.push(Arc::downgrade(plugin));
        }

        self.tasks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .retain(|task| !Arc::ptr_eq(&task.plugin, plugin));
    }

    fn is_plugin_disabled(disabled_plugins: &mut Vec<Weak<P>>, plugin: &Arc<P>) -> bool {
        disabled_plugins.retain(|entry| entry.strong_count() > 0);
        let plugin = Arc::downgrade(plugin);
        disabled_plugins
            .iter()
            .any(|entry| Weak::ptr_eq(entry, &plugin))
    }

    /// Pops the tasks due at `current_tick`, leaving out those of disabled plugins.
    pub fn take_due_tasks(&self, current_tick: u64) -> Vec<ScheduledTask<P>> {
        let mut tasks_to_run = Vec::new();

        {
            let mut tasks = self
                .tasks
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);

            while let Some(task) = tasks.peek() {
                if task.next_tick > current_tick {
                    break;
                }

                let Some(task) = tasks.pop() else {
                    break;
                };
                tasks_to_run.push(task);
            }
        }

        let mut disabled_plugins = self
            .disabled_plugins
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        tasks_to_run.retain(|task| !Self::is_plugin_disabled(&mut disabled_plugins, &task.plugin));
        drop(disabled_plugins);

        let mut running = self
            .running
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for task in tasks_to_run.iter().filter(|task| task.period.is_some()) {
            running.insert(task.id, Arc::downgrade(&task.plugin));
        }
        tasks_to_run
    }

    /// Queues a repeating task for its next run, unless it was cancelled or its plugin has been
    /// disabled in the meantime.
    pub fn reschedule(&self, mut task: ScheduledTask<P>, current_tick: u64) {
        let Some(period) = task.period else {
            return;
        };
        self.running
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&task.id);
        let cancelled = self
            .cancelled_tasks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&task.id);
        if cancelled {
            return;
        }
        task.next_tick = current_tick.saturating_add(period);
        let mut disabled_plugins = self
            .disabled_plugins
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !Self::is_plugin_disabled(&mut disabled_plugins, &task.plugin) {
            self.tasks
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(task);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::TaskScheduler;
    use std::sync::Arc;

    struct Owner;

    fn due_ids(scheduler: &TaskScheduler<Owner>, tick: u64) -> Vec<u32> {
        let mut ids: Vec<u32> = scheduler
            .take_due_tasks(tick)
            .into_iter()
            .map(|task| task.id)
            .collect();
        ids.sort_unstable();
        ids
    }

    #[test]
    fn a_plugin_can_only_cancel_its_own_tasks() {
        let scheduler = TaskScheduler::<Owner>::new();
        let (first, second) = (Arc::new(Owner), Arc::new(Owner));
        let of_first = scheduler.schedule_delayed_task(Arc::clone(&first), 1, 5, 0);
        let of_second = scheduler.schedule_delayed_task(Arc::clone(&second), 1, 5, 0);

        // Not its own task, and ids that no task has yet.
        scheduler.cancel_task(&second, of_first);
        for id in 2..1000 {
            scheduler.cancel_task(&second, id);
        }
        let later = scheduler.schedule_delayed_task(Arc::clone(&first), 1, 5, 0);
        assert_eq!(due_ids(&scheduler, 5), [of_first, of_second, later]);

        let own = scheduler.schedule_delayed_task(Arc::clone(&second), 1, 5, 10);
        scheduler.cancel_task(&second, own);
        assert!(due_ids(&scheduler, 100).is_empty());
    }

    #[test]
    fn a_running_repeating_task_can_be_cancelled_by_its_owner() {
        let scheduler = TaskScheduler::<Owner>::new();
        let (owner, other) = (Arc::new(Owner), Arc::new(Owner));
        let id = scheduler.schedule_repeating_task(Arc::clone(&owner), 1, 0, 1, 0);

        let mut running = scheduler.take_due_tasks(0);
        scheduler.cancel_task(&other, id);
        scheduler.reschedule(running.remove(0), 0);
        assert_eq!(due_ids(&scheduler, 1), [id]);

        let running = scheduler.schedule_repeating_task(Arc::clone(&owner), 1, 0, 1, 2);
        let mut tasks = scheduler.take_due_tasks(2);
        scheduler.cancel_task(&owner, running);
        scheduler.reschedule(tasks.remove(0), 2);
        assert!(due_ids(&scheduler, 100).is_empty());
    }

    #[test]
    fn a_far_away_delay_does_not_wrap_around() {
        let scheduler = TaskScheduler::<Owner>::new();
        let owner = Arc::new(Owner);
        scheduler.schedule_delayed_task(Arc::clone(&owner), 1, u64::MAX, 10);
        scheduler.schedule_repeating_task(owner, 1, u64::MAX, u64::MAX, 10);
        assert!(due_ids(&scheduler, 11).is_empty());
    }
}
