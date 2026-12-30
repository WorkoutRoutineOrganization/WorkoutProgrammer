//! Generates weeks of training from exercise names, training days, and each
//! week's intensity and volume, within each exercise's suggested rep range.

mod coverage;
mod goal;
mod intensity;
mod program;
mod rep_range;
mod top_set;

pub use coverage::{Coverage, Muscle, Muscles, SetCounts, SetGroup};
pub use goal::{Goal, KnownExercise};
pub use intensity::{Intensity, MAX_CHOSEN_REPS, Prescription, Volume, prescribe};
pub use program::{
    Day, ExercisePlan, MAX_WEEKS, PlannedExercise, Program, ProgramRequest, RequestError, Week,
    WeekSettings, Workout, generate_program,
};
pub use rep_range::{InvalidRepRange, MAX_REPS, RepRange};
pub use top_set::{
    MAX_BACKOFF_DROP, MAX_BACKOFF_SETS, MAX_HEAVY_REPS, MAX_TOP_SET_REPS, TopSet, TopSetChoice,
    dropset_reps,
};
