#[cfg(feature = "codegen")]
use proc_macro2::TokenStream;
#[cfg(feature = "codegen")]
use quote::{ToTokens, quote};
use serde::Deserialize;

use super::int_provider::IntProvider;

#[derive(Deserialize, Clone, Debug)]
pub struct Experience {
    /// The experience points, represented as an `IntProvider`.
    pub experience: IntProvider,
}

#[cfg(feature = "codegen")]
impl ToTokens for Experience {
    fn to_tokens(&self, tokens: &mut TokenStream) {
        let experience = self.experience.to_token_stream();

        tokens.extend(quote! {
            Experience { experience: #experience }
        });
    }
}

/// Returns the number of points required to progress within a specific level.
///
/// # Arguments
/// * `level` – The level to calculate points for.
#[must_use]
pub const fn points_in_level(level: i32) -> i32 {
    match level {
        0..=15 => 2 * level + 7,
        16..=30 => 5 * level - 38,
        _ => 9 * level - 158,
    }
}

/// Calculates the total points required to reach a given level.
///
/// # Arguments
/// * `level` – The target level.
#[must_use]
pub fn points_to_level(level: i32) -> i32 {
    match level {
        0..=16 => level * level + 6 * level,
        17..=31 => {
            (2.5f64.mul_add(f64::from(level * level), -(40.5 * f64::from(level))) + 360.0) as i32
        }
        _ => {
            (4.5f64.mul_add(f64::from(level * level), -(162.5 * f64::from(level))) + 2220.0) as i32
        }
    }
}

/// Converts total experience points into a level and points within that level.
///
/// # Arguments
/// * `total_points` – The total accumulated experience points.
///
/// # Returns
/// A tuple `(level, points_into_level)` representing the current level and
/// remaining points within that level.
#[must_use]
pub fn total_to_level_and_points(total_points: i32) -> (i32, i32) {
    let level = match total_points {
        0..=352 => ((f64::from(total_points) + 9.0).sqrt() - 3.0) as i32,
        353..=1507 => (8.1 + (0.4 * (f64::from(total_points) - (7839.0 / 40.0))).sqrt()) as i32,
        _ => {
            ((325.0 / 18.0) + (2.0 / 9.0 * (f64::from(total_points) - (54215.0 / 72.0))).sqrt())
                as i32
        }
    };
    let level_start = points_to_level(level);
    let points_into_level = total_points - level_start;

    (level, points_into_level)
}

/// Calculates the progress within a level as a value between 0.0 and 1.0.
///
/// # Arguments
/// * `points` – The points accumulated in the current level.
/// * `level` – The current level.
#[must_use]
pub fn progress_in_level(points: i32, level: i32) -> f32 {
    let max_points = points_in_level(level);
    let progress = (points as f32) / (max_points as f32);

    progress.clamp(0.0, 1.0)
}

/// A player's experience as vanilla stores it (`Player.experienceLevel`, `experienceProgress`, `totalExperience`).
///
/// Progress is a *float fraction of the current level* that is accumulated with `f32` arithmetic, exactly like
/// vanilla, so level-ups happen on the same point as in the original. `total` is the running total of
/// points ever earned (it is not reduced when levels are spent on enchanting).
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct ExperienceState {
    pub level: i32,
    pub progress: f32,
    pub total: i32,
}

impl ExperienceState {
    /// `Player.getXpNeededForNextLevel`.
    #[must_use]
    pub const fn xp_needed_for_next_level(&self) -> i32 {
        if self.level >= 30 {
            112i32.wrapping_add(self.level.wrapping_sub(30).wrapping_mul(9))
        } else if self.level >= 15 {
            37 + (self.level - 15) * 5
        } else {
            7 + self.level * 2
        }
    }

    /// Points shown by `/xp query .. points`: `floor(progress * needed)`.
    #[must_use]
    pub fn points_in_level(&self) -> i32 {
        (self.progress * self.xp_needed_for_next_level() as f32).floor() as i32
    }

    /// `Player.giveExperienceLevels`. Returns `true` when the level is a multiple of five after a gain
    /// (the caller plays the level-up sound if it has not played recently).
    pub const fn give_levels(&mut self, levels: i32) -> bool {
        self.level = self.level.saturating_add(levels);
        if self.level < 0 {
            self.level = 0;
            self.progress = 0.0;
            self.total = 0;
        }
        levels > 0 && self.level % 5 == 0
    }

    /// `Player.giveExperiencePoints`. Returns whether a level boundary that is a multiple of five was reached
    /// on the way up (see [`Self::give_levels`]).
    pub fn give_points(&mut self, points: i32) -> bool {
        self.give_points_at(points).is_some()
    }

    /// Like [`Self::give_points`], returning the level at which the first multiple of five was reached (vanilla
    /// plays the level-up sound inside `giveExperienceLevels`, with that level's volume).
    pub fn give_points_at(&mut self, points: i32) -> Option<i32> {
        let mut five = None;
        self.progress += points as f32 / self.xp_needed_for_next_level() as f32;
        // Vanilla adds in `int` (wrapping) and then clamps to [0, i32::MAX].
        self.total = self.total.wrapping_add(points).max(0);
        while self.progress < 0.0 {
            let remaining = self.progress * self.xp_needed_for_next_level() as f32;
            if self.level > 0 {
                self.give_levels(-1);
                self.progress = 1.0 + remaining / self.xp_needed_for_next_level() as f32;
            } else {
                self.give_levels(-1);
                self.progress = 0.0;
            }
        }
        while self.progress >= 1.0 {
            self.progress = (self.progress - 1.0) * self.xp_needed_for_next_level() as f32;
            if self.give_levels(1) && five.is_none() {
                five = Some(self.level);
            }
            self.progress /= self.xp_needed_for_next_level() as f32;
        }
        five
    }

    /// `ServerPlayer.setExperiencePoints` (`/xp set <n> points`): progress is clamped so that it can never
    /// complete the level.
    pub fn set_points(&mut self, points: i32) {
        let needed = self.xp_needed_for_next_level() as f32;
        let max = (needed - 1.0) / needed;
        // `Mth.clamp` semantics (no panic on odd bounds)
        let v = points as f32 / needed;
        self.progress = if v < 0.0 {
            0.0
        } else if v > max {
            max
        } else {
            v
        };
    }

    /// `ServerPlayer.setExperienceLevels` (`/xp set <n> levels`): only the level changes.
    pub const fn set_level(&mut self, level: i32) {
        self.level = level;
    }

    /// `Player.onEnchantmentPerformed`: pays `cost` levels, keeping the progress fraction.
    pub const fn pay_levels(&mut self, cost: i32) {
        self.level = self.level.wrapping_sub(cost);
        if self.level < 0 {
            self.level = 0;
            self.progress = 0.0;
            self.total = 0;
        }
    }
}
