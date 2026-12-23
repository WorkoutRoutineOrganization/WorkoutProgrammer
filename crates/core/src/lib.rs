//! Generates one week of training from exercise names, training days, and the
//! week's intensity and volume, following Prilepin's table.

mod prilepin;
mod week;

pub use prilepin::{Intensity, Prescription, Volume, prescribe};
pub use week::{
    Day, ExercisePlan, PlannedExercise, RequestError, Week, WeekRequest, Workout, generate_week,
};
