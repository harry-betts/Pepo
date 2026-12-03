//! Lightweight equivalent of vanilla `ServerWatchdog` (`max-tick-time`): a mostly sleeping
//! thread that shuts the server down when one tick runs too long. The ticker pays two relaxed
//! atomic stores per tick.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use tokio_util::sync::CancellationToken;
use tracing::{error, warn};

/// Time vanilla gives the shutdown before it halts the process.
const SHUTDOWN_GRACE: Duration = Duration::from_secs(10);

/// Start of the running tick, shared between the ticker and the watchdog.
pub struct TickWatch {
    base: Instant,
    /// Milliseconds since `base` plus one, `0` between ticks.
    started: AtomicU64,
}

impl TickWatch {
    fn new() -> Self {
        Self {
            base: Instant::now(),
            started: AtomicU64::new(0),
        }
    }

    fn now_millis(&self) -> u64 {
        self.base.elapsed().as_millis() as u64
    }

    pub fn tick_started(&self) {
        self.started
            .store(self.now_millis() + 1, Ordering::Relaxed);
    }

    pub fn tick_finished(&self) {
        self.started.store(0, Ordering::Relaxed);
    }

    /// How long the current tick has run at `now_millis`, `None` between ticks.
    fn running_for(&self, now_millis: u64) -> Option<Duration> {
        let started = self.started.load(Ordering::Relaxed).checked_sub(1)?;
        Some(Duration::from_millis(now_millis.saturating_sub(started)))
    }

    /// Starts the watchdog thread. `None` when `max_tick_time_millis` disables it (`<= 0`).
    #[must_use]
    pub fn spawn(max_tick_time_millis: i64, stop: CancellationToken) -> Option<Arc<Self>> {
        let max = Duration::from_millis(u64::try_from(max_tick_time_millis).ok()?);
        if max.is_zero() {
            return None;
        }
        let watch = Arc::new(Self::new());
        let watched = watch.clone();
        let spawned = std::thread::Builder::new()
            .name("Server Watchdog".into())
            .spawn(move || watched.run(max, &stop));
        match spawned {
            Ok(_) => Some(watch),
            Err(err) => {
                warn!("Failed to start the server watchdog: {err}");
                None
            }
        }
    }

    fn run(&self, max: Duration, stop: &CancellationToken) {
        let poll = max.min(Duration::from_secs(1));
        loop {
            std::thread::sleep(poll);
            if stop.is_cancelled() || crate::SERVER_IS_STOPPING.load(Ordering::Acquire) {
                return;
            }
            if let Some(elapsed) = self.running_for(self.now_millis())
                && elapsed > max
            {
                crash(elapsed, max);
            }
        }
    }
}

#[allow(clippy::exit)]
fn crash(elapsed: Duration, max: Duration) -> ! {
    let message = format!(
        "A single server tick took {:.2} seconds (should be max {:.2})",
        elapsed.as_secs_f64(),
        max.as_secs_f64()
    );
    error!("{message}");
    error!("Considering it to be crashed, server will forcibly shutdown.");
    match crate::crash::CrashReport::save_watchdog_report(&message) {
        Ok(path) => error!("This crash report has been saved to: {}", path.display()),
        Err(err) => error!("We were unable to save this crash report to disk: {err}"),
    }
    // Let the normal shutdown save what it can, then halt.
    crate::SERVER_EXIT_CODE.store(1, Ordering::Release);
    crate::stop_server();
    std::thread::sleep(SHUTDOWN_GRACE);
    std::process::exit(1);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn running_time_is_only_reported_during_a_tick() {
        let watch = TickWatch::new();
        assert_eq!(watch.running_for(5_000), None);
        watch.tick_started();
        let elapsed = watch.running_for(u64::from(u32::MAX)).expect("in a tick");
        assert!(elapsed > Duration::from_secs(60));
        watch.tick_finished();
        assert_eq!(watch.running_for(u64::from(u32::MAX)), None);
    }

    #[test]
    fn non_positive_max_tick_time_disables_the_watchdog() {
        assert!(TickWatch::spawn(0, CancellationToken::new()).is_none());
        assert!(TickWatch::spawn(-1, CancellationToken::new()).is_none());
    }
}
