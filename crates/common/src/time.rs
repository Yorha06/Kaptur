use std::time::{Duration, Instant};

/// Waktu media dalam nanodetik sejak rekaman dimulai.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Timestamp(pub i64);

impl Timestamp {
    pub const ZERO: Timestamp = Timestamp(0);

    pub fn from_duration(d: Duration) -> Self {
        Timestamp(d.as_nanos() as i64)
    }

    pub fn as_duration(self) -> Duration {
        Duration::from_nanos(self.0.max(0) as u64)
    }

    pub fn as_secs_f64(self) -> f64 {
        self.0 as f64 / 1e9
    }
}

/// Satu sumber waktu untuk audio dan video.
///
/// `std::time::Instant` di Windows memakai QueryPerformanceCounter (QPC),
/// jadi cukup untuk menjaga sinkronisasi. Struct ini `Copy`, bagikan saja
/// ke setiap thread capture.
#[derive(Clone, Copy, Debug)]
pub struct MasterClock {
    start: Instant,
}

impl MasterClock {
    pub fn start_now() -> Self {
        Self {
            start: Instant::now(),
        }
    }

    pub fn now(&self) -> Timestamp {
        Timestamp::from_duration(self.start.elapsed())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duration_roundtrip() {
        let d = Duration::from_millis(1500);
        assert_eq!(Timestamp::from_duration(d).as_duration(), d);
        assert!((Timestamp::from_duration(d).as_secs_f64() - 1.5).abs() < 1e-9);
    }

    #[test]
    fn clock_is_monotonic() {
        let c = MasterClock::start_now();
        let a = c.now();
        let b = c.now();
        assert!(b >= a);
    }
}
