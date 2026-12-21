//! The per-dimension world random streams.
//!
//! The per-dimension world random streams, mirroring vanilla `Level.random` (a `LegacyRandomSource`, `RandomSource.create()` is the 48-bit LCG, not Xoroshiro) and `Level.randValue` (the LCG behind `Level.getBlockRandomPos`).
//!
//! Vanilla draws every block/fluid `randomTick`, scheduled-tick randomness (fire, ...), precipitation, the spawning
//! chunk shuffle and many entity helpers from the single `Level.random`. Pumpkin keeps the same single stream per
//! dimension behind a mutex; it is shared by all callbacks, so results are only vanilla-ordered while callbacks run
//! sequentially (always the case when `PUMPKIN_PARITY_SEED` is set, see `World::tick_chunks`).
//!
//! `PUMPKIN_PARITY_SEED=<i64>` (read by the in-process parity server and also honoured by the normal binary, but meant
//! for the differential harnesses only) reproduces the initial state vanilla reaches under
//! `-javaagent:ParityAgent.jar -Dparity.seed=<same value>`: the agent's `Server thread` draw stream is
//! `splitmix64(mix(seed ^ mix(hash("Server thread") * GOLDEN)))`, and `ServerLevel.<init>` for the overworld takes
//! draw #2 for `randValue` (`SingleThreadedRandomSource(draw).nextInt()`) and draw #3 for `random`
//! (`new LegacyRandomSource(draw)`); the nether uses #6/#7 and the end #9/#10 (agent log `-Dparity.draw.log`).

use pumpkin_data::dimension::Dimension;
use pumpkin_util::random::{RandomImpl, get_seed, legacy_rand::LegacyRand};

const GOLDEN: u64 = 0x9e37_79b9_7f4a_7c15;

const fn mix(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// Java `String.hashCode` of `"Server thread"`.
fn server_thread_hash() -> i32 {
    "Server thread"
        .chars()
        .fold(0i32, |h, c| h.wrapping_mul(31).wrapping_add(c as i32))
}

/// The `n`th (1-based) value drawn from the vanilla parity agent's `Server thread` seed stream.
#[must_use]
pub fn parity_server_draw(base: i64, n: u64) -> u64 {
    let key = i64::from(server_thread_hash()) as u64;
    let state = mix((base as u64) ^ mix(key.wrapping_mul(GOLDEN)));
    mix(state.wrapping_add(GOLDEN.wrapping_mul(n)))
}

/// `PUMPKIN_PARITY_SEED`, when set to a valid integer.
#[must_use]
pub fn parity_seed() -> Option<i64> {
    static SEED: std::sync::OnceLock<Option<i64>> = std::sync::OnceLock::new();
    *SEED.get_or_init(|| {
        std::env::var("PUMPKIN_PARITY_SEED")
            .ok()
            .and_then(|v| v.trim().parse::<i64>().ok())
    })
}

/// `PUMPKIN_PARITY_TRACE=1` logs every sampled random tick (`[parity-rt] x y z block`) and chunk to stderr, for diffing
/// against the vanilla agent's `-Dparity.rtrace=1` output.
#[must_use]
pub fn parity_trace() -> bool {
    static T: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *T.get_or_init(|| std::env::var_os("PUMPKIN_PARITY_TRACE").is_some())
}

/// `PUMPKIN_PARITY_EXPLOSION_RESEED=1`: harness mode matching the vanilla agent's `-Dparity.expl=reseed`.
///
/// Every explosion first sets `Level.random` to a hash of its centre, so explosions do not depend on the stream position.
///
#[must_use]
pub fn parity_explosion_reseed() -> bool {
    static T: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *T.get_or_init(|| std::env::var_os("PUMPKIN_PARITY_EXPLOSION_RESEED").is_some())
}

/// The centre of an explosion rounded to 2^-20 (`Math.round(c * 1048576.0)`), as hashed by the agent's `explosion` hook.
#[must_use]
pub fn quantize_explosion_coord(c: f64) -> i64 {
    (c * 1_048_576.0 + 0.5).floor() as i64
}

impl WorldRandom {
    /// The agent's `ParityAgent.Seed.explosion` reseed: `setSeed(mix(qx ^ mix(qy ^ mix(qz))))` over the quantised centre.
    pub fn reseed_for_explosion(&mut self, x: f64, y: f64, z: f64) {
        let h = mix(quantize_explosion_coord(x) as u64
            ^ mix(quantize_explosion_coord(y) as u64 ^ mix(quantize_explosion_coord(z) as u64)));
        self.random = LegacyRand::from_seed(h);
    }
}

pub struct WorldRandom {
    /// vanilla `Level.random`.
    pub random: LegacyRand,
    /// vanilla `Level.randValue`.
    pub rand_value: i32,
}

impl WorldRandom {
    #[must_use]
    pub fn new(dimension: &Dimension) -> Self {
        if let Some(base) = parity_seed() {
            let (value_draw, random_draw) = if *dimension == Dimension::OVERWORLD {
                (2, 3)
            } else if *dimension == Dimension::THE_NETHER {
                (6, 7)
            } else {
                (9, 10)
            };
            let rand_value = LegacyRand::from_seed(parity_server_draw(base, value_draw)).next_i32();
            let mut random = LegacyRand::from_seed(parity_server_draw(base, random_draw));
            // Vanilla consumes a few `Level.random` steps between level creation and the first tick (measured: 5 LCG
            // steps in the flat overworld harness world, constant over the settle ticks; the consumer was not
            // identified). `PUMPKIN_PARITY_RANDOM_SKIP` overrides; the harness verifies the first-tick state with the
            // agent's `-Dparity.rtrace` chunk line.
            let skip = std::env::var("PUMPKIN_PARITY_RANDOM_SKIP")
                .ok()
                .and_then(|v| v.trim().parse::<u32>().ok())
                .unwrap_or(5);
            for _ in 0..skip {
                random.next_i32();
            }
            return Self { random, rand_value };
        }
        Self {
            random: LegacyRand::from_seed(get_seed()),
            rand_value: LegacyRand::from_seed(get_seed()).next_i32(),
        }
    }

    /// vanilla `Level.getBlockRandomPos(x, y, z, mask)`: advances the `randValue` LCG and returns the offset position.
    pub const fn block_random_pos(&mut self, x: i32, y: i32, z: i32, mask: i32) -> (i32, i32, i32) {
        self.rand_value = self.rand_value.wrapping_mul(3).wrapping_add(1_013_904_223);
        let r = self.rand_value >> 2;
        (x + (r & 15), y + ((r >> 16) & mask), z + ((r >> 8) & 15))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Values printed by the vanilla agent (`-Dparity.seed=123456789 -Dparity.draw.log=200`, Server thread draws #1..#3).
    #[test]
    fn matches_vanilla_agent_draws() {
        assert_eq!(
            parity_server_draw(123_456_789, 1) as i64,
            4_846_476_556_905_900_975
        );
        assert_eq!(
            parity_server_draw(123_456_789, 2) as i64,
            -1_236_795_673_449_517_235
        );
        assert_eq!(
            parity_server_draw(123_456_789, 3) as i64,
            -453_612_064_847_621_035
        );
    }

    #[test]
    fn block_random_pos_matches_level_get_block_random_pos() {
        let mut wr = WorldRandom {
            random: LegacyRand::from_seed(0),
            rand_value: 0,
        };
        // randValue = 0*3+1013904223; r = randValue >> 2
        let r = 1_013_904_223i32 >> 2;
        assert_eq!(
            wr.block_random_pos(0, 0, 0, 15),
            (r & 15, (r >> 16) & 15, (r >> 8) & 15)
        );
    }
}
