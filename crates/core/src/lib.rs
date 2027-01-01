//! Generates weeks of training from exercise names, training days, and each
//! week's intensity and volume, within each exercise's suggested rep range.

mod coverage;
mod goal;
mod heaviness;
mod intensity;
mod mobility;
mod one_rep_max;
mod program;
mod rep_range;
mod review;
mod top_set;

pub use coverage::{Coverage, Muscle, Muscles, SetCounts, SetGroup};
pub use goal::{Goal, KnownExercise};
pub use heaviness::Heaviness;
pub use intensity::{Intensity, MAX_CHOSEN_REPS, Prescription, Volume, prescribe};
pub use mobility::{Drill, MobilityMinutes, MobilityPlan, Position, Step, drill};
pub use one_rep_max::{LiftState, estimate_one_rep_max, lift_state, weekly_estimates};
pub use program::{
    BlockWeek, Day, ExercisePlan, MAX_WEEKS, Method, Phase, PlannedExercise, Program,
    ProgramRequest, RequestError, Week, WeekSettings, Workout, generate_easier_week,
    generate_program,
};
pub use rep_range::{InvalidRepRange, MAX_REPS, RepRange};
pub use review::{
    Basis, Comment, CommentKind, Design, DesignWeek, DesignWorkout, Lift, ProgramGoal, Review,
    Source, Topic, review,
};
pub use top_set::{
    MAX_BACKOFF_DROP, MAX_BACKOFF_SETS, MAX_HEAVY_REPS, MAX_TOP_SET_REPS, TopSet, TopSetChoice,
    dropset_reps,
};
