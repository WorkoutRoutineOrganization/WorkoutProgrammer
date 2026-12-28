use serde::{Deserialize, Serialize};

use crate::intensity::MAX_CHOSEN_REPS;
use crate::rep_range::RepRange;

/// What an exercise is trained for, which sets its suggested reps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Goal {
    /// The lifts done in competition, and their variations: snatches, cleans and jerks.
    Competition,
    /// Moving heavy weights fast, such as in snatch pulls, clean pulls and push presses.
    MaxPower,
    /// Building strength, such as with squats, bench presses and deadlifts.
    GeneralStrength,
    /// Building muscle.
    Bodybuilding,
}

/// What the exercise list says about an exercise.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KnownExercise {
    pub goal: Goal,
    /// Its suggested reps, which can differ from the usual ones for its goal.
    pub rep_range: RepRange,
}

impl Goal {
    pub const ALL: [Self; 4] = [
        Self::Competition,
        Self::MaxPower,
        Self::GeneralStrength,
        Self::Bodybuilding,
    ];

    /// The name used in the API and the database.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Competition => "competition",
            Self::MaxPower => "max_power",
            Self::GeneralStrength => "general_strength",
            Self::Bodybuilding => "bodybuilding",
        }
    }

    /// The suggested reps for an exercise that doesn't set its own.
    pub fn rep_range(self) -> RepRange {
        let (min, max) = match self {
            Self::Competition => (1, 3),
            Self::MaxPower => (1, 5),
            Self::GeneralStrength => (1, MAX_CHOSEN_REPS),
            Self::Bodybuilding => (8, 20),
        };
        RepRange::new(min, max).expect("the ranges above are valid")
    }
}
