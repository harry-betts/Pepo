//! Vanilla `ClockTimeMarker` arithmetic: a named point on a world clock, optionally repeating every `period` ticks
//! (timeline markers repeat with the timeline period). Used by `/time set <marker>` and `/time query <timeline>`.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClockTimeMarker {
    pub ticks: i32,
    pub period: Option<i32>,
}

impl ClockTimeMarker {
    /// Java `long % long` / `long / long` (truncating) are used on purpose: `total` may be negative.
    #[must_use]
    pub fn repetition_count(&self, total: i64) -> i64 {
        match self.period {
            None => i64::from(total >= i64::from(self.ticks)),
            Some(p) => {
                let p = i64::from(p);
                total.wrapping_div(p) + i64::from(total.wrapping_rem(p) >= i64::from(self.ticks))
            }
        }
    }

    /// The clock value `/time set <marker>` moves to: the next occurrence strictly after the current position
    /// inside the period (a full period ahead when already on the marker).
    #[must_use]
    pub fn resolve_time_to_move_to(&self, total: i64) -> i64 {
        match self.period {
            None => i64::from(self.ticks),
            Some(p) => {
                let p64 = i64::from(p);
                let into = total.wrapping_rem(p64);
                let diff = i64::from(self.ticks) - into;
                let duration = if diff > 0 { diff } else { p64 + diff };
                total.wrapping_add(duration)
            }
        }
    }

    #[must_use]
    pub fn occurs_at(&self, total: i64) -> bool {
        match self.period {
            None => i64::from(self.ticks) == total,
            Some(p) => i64::from(self.ticks) == total.wrapping_rem(i64::from(p)),
        }
    }
}
