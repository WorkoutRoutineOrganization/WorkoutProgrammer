//! Generates one week of training from exercise names, training days, and the
//! week's intensity and volume, following Prilepin's table within each exercise's
//! suggested rep range.

mod goal;
mod prilepin;
mod rep_range;
mod week;

pub use goal::Goal;
pub use prilepin::{Intensity, Prescription, Volume, prescribe};
pub use rep_range::{InvalidRepRange, MAX_REPS, RepRange};
pub use week::{
    Day, ExercisePlan, PlannedExercise, RequestError, Week, WeekRequest, Workout, generate_week,
};
