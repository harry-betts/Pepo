//! Random draws used by the spawn-placement rules (`SpawnPlacements.checkSpawnRules`).
//!
//! Production code draws from the thread-local `rand` generator. The parity probe (`pumpkin-parity spawn_rules`)
//! installs a *script* for the duration of one query: every draw returns the lowest (`z`) or highest (`m`) value and
//! is logged in the same notation as the vanilla oracle (`i<bound>` for `nextInt(bound)`, `f` for `nextFloat`, ...),
//! so the number, order and bounds of the draws a rule makes can be compared against vanilla exactly.
use std::cell::RefCell;

use pumpkin_util::math::int_provider::{IntProvider, NormalIntProvider};

struct Script {
    max: bool,
    log: String,
}

thread_local! {
    static SCRIPT: RefCell<Option<Script>> = const { RefCell::new(None) };
}

fn note(s: &mut Script, what: &str) {
    if !s.log.is_empty() {
        s.log.push(',');
    }
    s.log.push_str(what);
}

/// Runs `f` with a scripted random source and returns its result with the draw log.
pub fn with_script<R>(max: bool, f: impl FnOnce() -> R) -> (R, String) {
    SCRIPT.with(|s| {
        *s.borrow_mut() = Some(Script {
            max,
            log: String::new(),
        });
    });
    let r = f();
    let log = SCRIPT.with(|s| s.borrow_mut().take().map(|s| s.log).unwrap_or_default());
    (r, log)
}

/// `RandomSource.nextInt(bound)`.
#[must_use]
pub fn next_int(bound: i32) -> i32 {
    SCRIPT.with(|s| {
        if let Some(script) = s.borrow_mut().as_mut() {
            note(script, &format!("i{bound}"));
            return if script.max { bound - 1 } else { 0 };
        }
        rand::random_range(0..bound)
    })
}

/// `RandomSource.nextFloat()`.
#[must_use]
pub fn next_float() -> f32 {
    SCRIPT.with(|s| {
        if let Some(script) = s.borrow_mut().as_mut() {
            note(script, "f");
            return if script.max { 0.999_999_94 } else { 0.0 };
        }
        rand::random::<f32>()
    })
}

/// `RandomSource.nextBoolean()`.
#[must_use]
pub fn next_bool() -> bool {
    SCRIPT.with(|s| {
        if let Some(script) = s.borrow_mut().as_mut() {
            note(script, "B");
            return script.max;
        }
        rand::random::<bool>()
    })
}

/// `IntProvider.sample(random)` for the providers dimension types use (constant and uniform).
#[must_use]
pub fn sample_int_provider(provider: &IntProvider) -> i32 {
    match provider {
        IntProvider::Constant(v) => *v,
        IntProvider::Object(NormalIntProvider::Uniform(_)) => {
            provider.get_min() + next_int(provider.get_max() - provider.get_min() + 1)
        }
        other @ IntProvider::Object(_) => {
            let mut random = pumpkin_util::random::RandomGenerator::Xoroshiro(
                pumpkin_util::random::xoroshiro128::Xoroshiro::from_seed(
                    pumpkin_util::random::get_seed(),
                ),
            );
            other.get(&mut random)
        }
    }
}
