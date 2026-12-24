//! Generates weeks of training from exercise names, training days, and each
//! week's intensity and volume, following Prilepin's table within each exercise's
//! suggested rep range.

mod goal;
mod prilepin;
mod program;
mod rep_range;

pub use goal::Goal;
pub use prilepin::{Intensity, Prescription, Volume, prescribe};
pub use program::{
    Day, ExercisePlan, MAX_WEEKS, PlannedExercise, Program, ProgramRequest, RequestError, Week,
    WeekSettings, Workout, generate_program,
};
pub use rep_range::{InvalidRepRange, MAX_REPS, RepRange};
