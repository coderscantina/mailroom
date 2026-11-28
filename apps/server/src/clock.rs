//! The application clock. Server code reads wall time only through it and passes the result
//! to the store, so tests can pin receive times, retention cutoffs and wait timeouts.

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use mailroom_api::Timestamp;

/// The system clock, or with the `dev-clock` feature (and in unit tests) a frozen one.
#[derive(Debug, Clone, Default)]
pub struct Clock(Option<Arc<AtomicI64>>);

impl Clock {
    pub fn system() -> Self {
        Self(None)
    }

    pub fn now(&self) -> Timestamp {
        match &self.0 {
            Some(frozen) => Timestamp::from_millis(frozen.load(Ordering::SeqCst)),
            None => jiff::Timestamp::now().into(),
        }
    }
}

#[cfg(any(test, feature = "dev-clock"))]
impl Clock {
    /// A clock that stays at `at` until [`Clock::set`] moves it.
    pub fn frozen(at: Timestamp) -> Self {
        Self(Some(Arc::new(AtomicI64::new(at.as_millis()))))
    }

    /// Moves a frozen clock forward. Like a real clock it never goes back, so an earlier
    /// `at` is ignored. Panics on the system clock.
    pub fn set(&self, at: Timestamp) {
        let frozen = self.0.as_ref().expect("only a frozen clock can be set");
        frozen.fetch_max(at.as_millis(), Ordering::SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frozen_clock_moves_only_forward() {
        let start: Timestamp = "2026-11-29T12:00:00Z".parse().unwrap();
        let later: Timestamp = "2026-11-29T12:10:00Z".parse().unwrap();
        let clock = Clock::frozen(start);
        assert_eq!(clock.now(), start);
        clock.set(later);
        clock.set(start);
        assert_eq!(clock.clone().now(), later);
    }
}
