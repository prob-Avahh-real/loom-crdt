use serde::{Deserialize, Serialize};

/// Hybrid Logical Clock timestamp.
///
/// `wall_ms` tracks physical time closely enough for humans to read, while
/// `logical` preserves causality when the wall clock stalls or two events share
/// a millisecond. The pair is totally ordered by `(wall_ms, logical)`.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub struct Hlc {
    pub wall_ms: u64,
    pub logical: u32,
}

impl Hlc {
    pub fn new(wall_ms: u64, logical: u32) -> Self {
        Self { wall_ms, logical }
    }

    /// Advance the clock for a local event observed at `now_ms`.
    pub fn tick(&mut self, now_ms: u64) -> Self {
        if now_ms > self.wall_ms {
            self.wall_ms = now_ms;
            self.logical = 0;
        } else {
            self.logical = self.logical.saturating_add(1);
        }
        *self
    }

    /// Merge a remote timestamp into the local clock, then tick.
    ///
    /// After `observe`, the local clock is strictly greater than both its
    /// previous value and the remote timestamp, which is the HLC receive rule.
    pub fn observe(&mut self, remote: Hlc, now_ms: u64) -> Self {
        let max_wall = self.wall_ms.max(remote.wall_ms).max(now_ms);
        let logical = if max_wall == self.wall_ms && max_wall == remote.wall_ms {
            self.logical.max(remote.logical).saturating_add(1)
        } else if max_wall == self.wall_ms {
            self.logical.saturating_add(1)
        } else if max_wall == remote.wall_ms {
            remote.logical.saturating_add(1)
        } else {
            0
        };
        self.wall_ms = max_wall;
        self.logical = logical;
        *self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tick_advances_logical_when_wall_stalls() {
        let mut clock = Hlc::default();
        let a = clock.tick(100);
        let b = clock.tick(100);
        assert_eq!(a, Hlc::new(100, 0));
        assert_eq!(b, Hlc::new(100, 1));
        assert!(b > a);
    }

    #[test]
    fn observe_is_strictly_after_remote() {
        let mut clock = Hlc::new(50, 0);
        let remote = Hlc::new(80, 3);
        let seen = clock.observe(remote, 60);
        assert!(seen > remote);
        assert_eq!(seen, Hlc::new(80, 4));
    }
}
