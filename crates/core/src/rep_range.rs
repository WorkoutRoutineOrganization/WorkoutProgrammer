use std::fmt;

use serde::Serialize;

/// The suggested reps per set for an exercise, from `min` to `max`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct RepRange {
    min: u8,
    max: u8,
}

/// The most reps per set a range can go up to.
pub const MAX_REPS: u8 = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidRepRange;

impl fmt::Display for InvalidRepRange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Reps must be between 1 and {MAX_REPS}, with the lowest first."
        )
    }
}

impl std::error::Error for InvalidRepRange {}

impl RepRange {
    pub fn new(min: u8, max: u8) -> Result<Self, InvalidRepRange> {
        if min >= 1 && min <= max && max <= MAX_REPS {
            Ok(Self { min, max })
        } else {
            Err(InvalidRepRange)
        }
    }

    /// From one rep to `max`, which must be at least one.
    pub(crate) const fn up_to(max: u8) -> Self {
        Self { min: 1, max }
    }

    /// The part of the range that is for building muscle, if it goes up to at
    /// least 10 reps.
    pub(crate) fn long_sets(self) -> Option<Self> {
        (self.max >= 10).then(|| Self {
            min: self.min.max(8),
            max: self.max,
        })
    }

    pub fn contains(self, reps: u8) -> bool {
        (self.min..=self.max).contains(&reps)
    }

    pub fn min(self) -> u8 {
        self.min
    }

    pub fn max(self) -> u8 {
        self.max
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_impossible_ranges() {
        assert!(RepRange::new(1, 1).is_ok());
        assert!(RepRange::new(8, 20).is_ok());
        assert_eq!(RepRange::new(0, 5), Err(InvalidRepRange));
        assert_eq!(RepRange::new(6, 5), Err(InvalidRepRange));
        assert_eq!(RepRange::new(1, 101), Err(InvalidRepRange));
    }
}
