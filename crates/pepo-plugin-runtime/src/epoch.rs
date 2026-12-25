use std::{
    sync::{Mutex, OnceLock, PoisonError},
    time::Duration,
};

use wasmtime::{Engine, EngineWeak};

/// How often the epoch of every watched engine advances.
pub const EPOCH_TICK: Duration = Duration::from_millis(10);

/// The number of epoch ticks that make up `budget`, at least one.
#[must_use]
pub fn epoch_ticks(budget: Duration) -> u64 {
    u64::try_from(budget.as_millis().div_ceil(EPOCH_TICK.as_millis()))
        .unwrap_or(u64::MAX)
        .max(1)
}

static WATCHED: OnceLock<Mutex<Vec<EngineWeak>>> = OnceLock::new();

/// Advances the epoch of `engine` every [`EPOCH_TICK`] for as long as the engine is alive, so
/// stores with an epoch deadline notice when it has passed.
///
/// # Errors
/// Fails when the thread that advances the epochs cannot be started.
pub fn watch_engine(engine: &Engine) -> std::io::Result<()> {
    let mut started = Ok(());
    let watched = WATCHED.get_or_init(|| {
        started = std::thread::Builder::new()
            .name("plugin-epoch".to_string())
            .spawn(advance_epochs)
            .map(drop);
        Mutex::new(Vec::new())
    });
    started?;
    watched
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(engine.weak());
    Ok(())
}

fn advance_epochs() {
    loop {
        std::thread::sleep(EPOCH_TICK);
        if let Some(watched) = WATCHED.get() {
            watched
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .retain(|engine| engine.upgrade().inspect(Engine::increment_epoch).is_some());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{EPOCH_TICK, epoch_ticks};
    use std::time::Duration;

    #[test]
    fn a_budget_is_rounded_up_to_whole_ticks() {
        assert_eq!(epoch_ticks(Duration::ZERO), 1);
        assert_eq!(epoch_ticks(Duration::from_millis(1)), 1);
        assert_eq!(epoch_ticks(EPOCH_TICK * 5), 5);
        assert_eq!(epoch_ticks(EPOCH_TICK * 5 + Duration::from_millis(1)), 6);
    }
}
