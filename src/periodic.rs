//! Ada's `delay until` and drift-free periodic loops.
//!
//! `sleep(period)` in a loop drifts, because each iteration's work and
//! scheduling delay add up. Ada's idiom computes the next release time
//! from the previous one, never from "now":
//!
//! ```ada
//! Next := Clock;
//! loop
//!    Work;
//!    Next := Next + Period;
//!    delay until Next;
//! end loop;
//! ```

use std::time::{Duration, Instant};

/// Sleep until `deadline`. Returns at once if it has already passed: Ada's
/// `delay until`.
pub fn delay_until(deadline: Instant) {
    let now = Instant::now();
    if deadline > now {
        std::thread::sleep(deadline - now);
    }
}

/// One release of a [`Periodic`] loop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Tick {
    /// Release number, counting from 0.
    pub index: u64,
    /// The scheduled release time.
    pub release: Instant,
    /// How late the release was, zero if the loop kept up.
    pub late_by: Duration,
}

/// A drift-free periodic release schedule.
///
/// ```
/// use std::time::{Duration, Instant};
/// use adars::Periodic;
///
/// let first = Instant::now();
/// let mut every = Periodic::starting_at(first, Duration::from_millis(5));
/// for _ in 0..4 {
///     let tick = every.wait();
///     // Releases are exact multiples of the period, whatever the work took.
///     assert_eq!(tick.release, first + every.period() * tick.index as u32);
/// }
/// assert!(first.elapsed() >= Duration::from_millis(15));
/// ```
///
/// Releases are at `start + k × period` exactly. A late iteration does not
/// shift later releases. Missed releases are reported through
/// [`Tick::late_by`] and [`Periodic::overruns`] and then caught up on, as
/// with Ada's `Next := Next + Period`. Call [`Periodic::skip_missed`] to
/// drop them instead.
#[derive(Clone, Debug)]
pub struct Periodic {
    period: Duration,
    next: Instant,
    index: u64,
    overruns: u64,
}

const OVERFLOW: &str = "the next release time of this periodic schedule overflows";

impl Periodic {
    /// Releases every `period`, the first one `period` from now.
    ///
    /// # Panics
    ///
    /// If `period` is zero, or so long that the release time overflows.
    #[must_use]
    pub fn new(period: Duration) -> Self {
        let first = Instant::now().checked_add(period).expect(OVERFLOW);
        Self::starting_at(first, period)
    }

    /// Releases every `period`, the first one at `first`.
    ///
    /// # Panics
    ///
    /// If `period` is zero.
    #[must_use]
    pub fn starting_at(first: Instant, period: Duration) -> Self {
        assert!(
            !period.is_zero(),
            "a periodic schedule needs a non-zero period"
        );
        Periodic {
            period,
            next: first,
            index: 0,
            overruns: 0,
        }
    }

    /// Wait for the next release.
    ///
    /// # Panics
    ///
    /// If the release after this one is too far in the future to represent.
    pub fn wait(&mut self) -> Tick {
        let release = self.next;
        delay_until(release);
        let late_by = Instant::now().saturating_duration_since(release);
        if late_by >= self.period {
            self.overruns += 1;
        }
        let tick = Tick {
            index: self.index,
            release,
            late_by,
        };
        self.index += 1;
        self.next = self.next.checked_add(self.period).expect(OVERFLOW);
        tick
    }

    /// Drop every missed release but the latest, so the next [`wait`]
    /// returns at once for that one and the schedule then continues on its
    /// original grid. Returns how many releases were dropped. Constant time,
    /// however far behind the schedule is.
    ///
    /// [`wait`]: Self::wait
    pub fn skip_missed(&mut self) -> u64 {
        let behind = Instant::now().saturating_duration_since(self.next);
        let k = behind.as_nanos() / self.period.as_nanos();
        if k == 0 {
            return 0;
        }
        // `k` whole periods fit in `behind`, so the new release is at most
        // now: it is representable.
        let skip = k * self.period.as_nanos();
        let skip = Duration::new((skip / 1_000_000_000) as u64, (skip % 1_000_000_000) as u32);
        self.next += skip;
        let k = u64::try_from(k).unwrap_or(u64::MAX);
        self.index = self.index.saturating_add(k);
        k
    }

    /// The next release time.
    #[must_use]
    pub fn next_release(&self) -> Instant {
        self.next
    }

    /// The period.
    #[must_use]
    pub fn period(&self) -> Duration {
        self.period
    }

    /// Releases that started a full period or more late.
    #[must_use]
    pub fn overruns(&self) -> u64 {
        self.overruns
    }
}
