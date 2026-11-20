use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU16, Ordering};

#[derive(Debug)]
pub struct ViewerCountTracker {
    pub old: AtomicU16,
    pub current: AtomicU16,
    /// Ticks until the next vanilla `ContainerOpenersCounter.recheckOpeners` (0 = none scheduled).
    pub recheck: AtomicI32,
    /// The last viewer left (count reached 0) since the tracker was last polled: a viewer that closes and re-opens
    /// within one tick (new menu while another is open) still produces vanilla's close and open events.
    pub closed_to_zero: AtomicBool,
}

impl Default for ViewerCountTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl ViewerCountTracker {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            old: AtomicU16::new(0),
            current: AtomicU16::new(0),
            recheck: AtomicI32::new(0),
            closed_to_zero: AtomicBool::new(false),
        }
    }

    pub fn open_container(&self) {
        self.current.fetch_add(1, Ordering::Relaxed);
    }

    pub fn close_container(&self) {
        if self.current.fetch_sub(1, Ordering::Relaxed) == 1 {
            self.closed_to_zero.store(true, Ordering::Relaxed);
        }
    }

    /// Returns the current number of players viewing this container
    pub fn get_viewer_count(&self) -> u16 {
        self.current.load(Ordering::Relaxed)
    }
}
