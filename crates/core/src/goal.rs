use serde::{Deserialize, Serialize};

use crate::intensity::MAX_CHOSEN_REPS;
use crate::rep_range::RepRange;

/// What an exercise is for, which sets its suggested reps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Goal {
    /// Snatches, cleans, jerks and their variations.
    OlympicLift,
    /// Snatch pulls, clean pulls and their variations.
    Pull,
    /// Squats, presses and deadlifts.
    Strength,
    /// Exercises for building muscle.
    Bodybuilding,
}

impl Goal {
    pub const ALL: [Self; 4] = [
        Self::OlympicLift,
        Self::Pull,
        Self::Strength,
        Self::Bodybuilding,
    ];

    /// The name used in the API and the database.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::OlympicLift => "olympic_lift",
            Self::Pull => "pull",
            Self::Strength => "strength",
            Self::Bodybuilding => "bodybuilding",
        }
    }

    /// The suggested reps for an exercise that doesn't set its own.
    pub fn rep_range(self) -> RepRange {
        let (min, max) = match self {
            Self::OlympicLift => (1, 3),
            Self::Pull => (1, 5),
            Self::Strength => (1, MAX_CHOSEN_REPS),
            Self::Bodybuilding => (8, 20),
        };
        RepRange::new(min, max).expect("the ranges above are valid")
    }
}
