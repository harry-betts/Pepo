//! Slows down and locks out RCON clients that keep sending a wrong password.

use std::{
    collections::HashMap,
    net::IpAddr,
    time::{Duration, Instant},
};

/// Wrong passwords one connection may send before it is closed.
pub const MAX_FAILURES_PER_CONNECTION: u32 = 3;
/// Wrong passwords one address may send within [`FAILURE_WINDOW`] before it is locked out.
pub const MAX_FAILURES_PER_ADDRESS: u32 = 5;
/// The time over which wrong passwords of one address are counted.
pub const FAILURE_WINDOW: Duration = Duration::from_secs(600);
/// How long a locked out address is refused.
pub const LOCKOUT: Duration = Duration::from_secs(600);
/// How long the answer to a wrong password is held back.
pub const FAILURE_DELAY: Duration = Duration::from_secs(1);
/// Above this many remembered addresses, those whose window and lockout are over are forgotten.
const PRUNE_ABOVE: usize = 1024;
/// The most addresses remembered. When still above after pruning, the oldest are forgotten.
const MAX_ADDRESSES: usize = 16_384;

struct Record {
    failures: u32,
    window_start: Instant,
    locked_until: Option<Instant>,
}

impl Record {
    fn is_over(&self, now: Instant) -> bool {
        self.locked_until.is_none_or(|until| now >= until)
            && now.duration_since(self.window_start) >= FAILURE_WINDOW
    }
}

/// What became of a login attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Attempt {
    /// The password was right.
    Accepted,
    /// The password was wrong.
    Refused,
    /// The password was wrong and the address is locked out from now on.
    RefusedAndLockedOut,
    /// The address is locked out; the password was not looked at.
    LockedOut,
}

/// The wrong passwords seen per address.
#[derive(Default)]
pub struct AuthGuard {
    records: HashMap<IpAddr, Record>,
}

/// An IPv4 address inside an IPv6 one as plain IPv4, so both forms count as one address.
const fn plain_address(address: IpAddr) -> IpAddr {
    match address {
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => IpAddr::V4(v4),
            None => address,
        },
        IpAddr::V4(_) => address,
    }
}

impl AuthGuard {
    /// Whether `address` is locked out at `now`.
    #[must_use]
    pub fn is_locked(&self, address: IpAddr, now: Instant) -> bool {
        self.records
            .get(&plain_address(address))
            .and_then(|record| record.locked_until)
            .is_some_and(|until| now < until)
    }

    /// Counts a wrong password from `address`. Returns whether the address is locked out now.
    pub fn record_failure(&mut self, address: IpAddr, now: Instant) -> bool {
        let address = plain_address(address);
        if self.records.len() >= PRUNE_ABOVE {
            self.records.retain(|_, record| !record.is_over(now));
            if self.records.len() >= MAX_ADDRESSES {
                let mut starts: Vec<Instant> = self
                    .records
                    .values()
                    .map(|record| record.window_start)
                    .collect();
                starts.sort_unstable();
                let cutoff = starts[starts.len() / 2];
                self.records
                    .retain(|_, record| record.window_start > cutoff);
            }
        }
        let record = self.records.entry(address).or_insert(Record {
            failures: 0,
            window_start: now,
            locked_until: None,
        });
        if record.is_over(now) {
            record.failures = 0;
            record.window_start = now;
            record.locked_until = None;
        }
        record.failures += 1;
        if record.failures >= MAX_FAILURES_PER_ADDRESS {
            record.locked_until = Some(now + LOCKOUT);
        }
        record.locked_until.is_some_and(|until| now < until)
    }

    /// One login attempt from `address`; `correct` says whether its password was right. While
    /// the address is locked out the attempt is refused without counting, right or wrong.
    pub fn attempt(&mut self, address: IpAddr, now: Instant, correct: bool) -> Attempt {
        if self.is_locked(address, now) {
            Attempt::LockedOut
        } else if correct {
            Attempt::Accepted
        } else if self.record_failure(address, now) {
            Attempt::RefusedAndLockedOut
        } else {
            Attempt::Refused
        }
    }

    /// How many addresses are remembered.
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.records.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    #[test]
    fn an_address_is_locked_out_after_repeated_wrong_passwords() {
        let mut guard = AuthGuard::default();
        let start = Instant::now();
        let address = ip("203.0.113.5");
        for attempt in 1..MAX_FAILURES_PER_ADDRESS {
            assert!(!guard.record_failure(address, start), "attempt {attempt}");
            assert!(!guard.is_locked(address, start));
        }
        assert!(guard.record_failure(address, start));
        assert!(guard.is_locked(address, start));
        assert!(guard.is_locked(ip("::ffff:203.0.113.5"), start));
        // other addresses are not affected
        assert!(!guard.is_locked(ip("203.0.113.6"), start));

        let almost = start + (LOCKOUT / 2);
        assert!(guard.is_locked(address, almost));
        let after = start + LOCKOUT;
        assert!(!guard.is_locked(address, after));
        // and the count starts again
        assert!(!guard.record_failure(address, after));
    }

    #[test]
    fn a_locked_out_address_is_refused_even_with_the_right_password() {
        let mut guard = AuthGuard::default();
        let start = Instant::now();
        let address = ip("203.0.113.5");
        assert_eq!(guard.attempt(address, start, true), Attempt::Accepted);
        for _ in 1..MAX_FAILURES_PER_ADDRESS {
            assert_eq!(guard.attempt(address, start, false), Attempt::Refused);
        }
        // a right password in between does not wipe the count
        assert_eq!(guard.attempt(address, start, true), Attempt::Accepted);
        assert_eq!(
            guard.attempt(address, start, false),
            Attempt::RefusedAndLockedOut
        );
        assert_eq!(guard.attempt(address, start, true), Attempt::LockedOut);
        assert_eq!(guard.attempt(address, start, false), Attempt::LockedOut);
        assert_eq!(
            guard.attempt(ip("203.0.113.6"), start, true),
            Attempt::Accepted
        );
        assert_eq!(
            guard.attempt(address, start + LOCKOUT, true),
            Attempt::Accepted
        );
    }

    #[test]
    fn wrong_passwords_far_apart_do_not_add_up() {
        let mut guard = AuthGuard::default();
        let mut now = Instant::now();
        let address = ip("203.0.113.5");
        for _ in 0..20 {
            assert!(!guard.record_failure(address, now));
            now += FAILURE_WINDOW;
        }
    }

    #[test]
    fn remembered_addresses_are_bounded() {
        let mut guard = AuthGuard::default();
        let start = Instant::now();
        for n in 0..(PRUNE_ABOVE as u32 + 100) {
            let address = IpAddr::V4(std::net::Ipv4Addr::from(0x0b00_0000 + n));
            guard.record_failure(address, start);
        }
        guard.record_failure(ip("203.0.113.5"), start + FAILURE_WINDOW + LOCKOUT);
        assert_eq!(guard.len(), 1);

        let mut guard = AuthGuard::default();
        for n in 0..(MAX_ADDRESSES as u32 * 2) {
            let address = IpAddr::V4(std::net::Ipv4Addr::from(0x0b00_0000 + n));
            guard.record_failure(address, start + Duration::from_millis(u64::from(n)));
        }
        assert!(guard.len() <= MAX_ADDRESSES);
    }
}
