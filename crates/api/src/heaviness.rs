//! How heavy each lift is from week to week, as planned and as logged.
//!
//! Sets without a planned percentage, which only go by the reps left, aren't included.
//! Their reps aren't exact either, and INOL underrates light sets close to failure.

use std::collections::HashMap;

use serde::Serialize;
use serde_json::Value;
use workout_core::{Day, Heaviness, dropset_reps};

use crate::coverage::{planned_groups, small};
use crate::database::{Database, lookup_name};
use crate::logs::{ExerciseLog, ProgramLogs, exercises_in, items};

/// How many percentage points below 80% or 90% a logged weight may always be to count as
/// that heavy. Percentages aren't more exact than this, and it is less than one point, so
/// that sets planned at 79% don't count.
const MIN_MARGIN: f64 = 0.9;

/// A lift in one week.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LiftHeaviness {
    pub exercise: String,
    #[serde(flatten)]
    pub total: Heaviness,
    /// The INOL of each workout that has some, Monday first.
    pub workouts: Vec<WorkoutInol>,
    /// Sets that aren't included, because the plan has no percentage for them.
    pub sets_without_percent: u32,
    /// Logged sets that aren't included, because their percentage needs a 1RM.
    pub sets_without_one_rep_max: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WorkoutInol {
    pub day: Day,
    pub inol: f64,
}

/// Equal sets, and how heavy they are.
struct Sets {
    sets: u8,
    reps: u8,
    load: Load,
}

enum Load {
    Percent {
        percent: f64,
        /// See [`Heaviness::add`].
        margin: f64,
    },
    NotPlanned,
    NoOneRepMax,
}

/// How heavy each lift is planned to be, for each week.
pub(crate) fn planned_heaviness(program: &Value) -> Vec<Vec<LiftHeaviness>> {
    heaviness(program, |_, _, exercise| {
        let groups = planned_groups(exercise).into_iter();
        groups
            .map(|group| Sets {
                sets: group.sets,
                reps: group.reps,
                load: group
                    .percent_of_one_rep_max
                    .map_or(Load::NotPlanned, |percent| Load::Percent {
                        percent: percent.into(),
                        margin: 0.0,
                    }),
            })
            .collect()
    })
}

impl Database {
    /// The same for the logged sets, from their weights and the entered 1RMs.
    pub(crate) fn done_heaviness(
        &self,
        program: &Value,
        logs: &ProgramLogs,
    ) -> rusqlite::Result<Vec<Vec<LiftHeaviness>>> {
        // A planned 80% can round down to a weight just below it.
        let rounding = self.settings()?.weight_increment_kg / 2.0;
        let maxes: HashMap<String, f64> = self
            .one_rep_maxes()?
            .into_iter()
            .map(|max| (lookup_name(&max.exercise), max.weight_kg))
            .collect();
        Ok(heaviness(program, |week, day, exercise| {
            let Some(log) = logs.find(week, day, exercise) else {
                return Vec::new();
            };
            let name = lookup_name(exercise["name"].as_str().unwrap_or_default());
            let max = maxes.get(&name).copied();
            done_sets(&log, exercise)
                .into_iter()
                .map(|done| Sets {
                    sets: done.sets,
                    reps: done.reps,
                    load: match (done.weight_kg, max) {
                        (None, _) => Load::NotPlanned,
                        (_, None) => Load::NoOneRepMax,
                        (Some(weight), Some(max)) => Load::Percent {
                            percent: 100.0 * weight / max,
                            margin: (100.0 * rounding / max).max(MIN_MARGIN),
                        },
                    },
                })
                .collect()
        }))
    }
}

struct DoneSets {
    sets: u8,
    reps: u8,
    /// `None` if they have no planned percentage or were done with bodyweight alone.
    weight_kg: Option<f64>,
}

/// The logged sets of an exercise. Backoff sets are taken to have the planned reps, and to
/// be as much lighter than the logged top set as planned.
fn done_sets(log: &ExerciseLog, exercise: &Value) -> Vec<DoneSets> {
    let has_percent = !exercise["percent_of_one_rep_max"].is_null();
    match log {
        ExerciseLog::TopSet(log) => {
            let drop = small(&exercise["top_set"]["backoff_drop_percent"]).unwrap_or(0);
            let lighter = log.weight_kg * (1.0 - f64::from(drop) / 100.0);
            let backoff_reps = small(&exercise["reps"]).unwrap_or(1);
            let top_set = DoneSets {
                sets: 1,
                reps: log.reps,
                weight_kg: Some(log.weight_kg),
            };
            let dropsets = log.dropsets_done.map(|sets| DoneSets {
                sets,
                reps: dropset_reps(log.reps, log.rpe),
                weight_kg: Some(log.weight_kg),
            });
            let backoff_sets = log.backoff_sets_done.map(|sets| DoneSets {
                sets,
                reps: backoff_reps,
                weight_kg: has_percent.then_some(lighter),
            });
            [Some(top_set), dropsets, backoff_sets]
                .into_iter()
                .flatten()
                .collect()
        }
        ExerciseLog::Regular(log) => {
            let weight_kg = (has_percent && log.weight_kg > 0.0).then_some(log.weight_kg);
            let sets = |sets, reps| DoneSets {
                sets,
                reps,
                weight_kg,
            };
            vec![
                sets(log.sets_done.saturating_sub(1), log.reps),
                sets(1, log.last_set_reps.unwrap_or(log.reps)),
            ]
        }
    }
}

/// Adds up the sets that `sets_of` gives for each planned exercise. It gets the week,
/// counted from 1, and the day.
fn heaviness(
    program: &Value,
    sets_of: impl Fn(usize, Day, &Value) -> Vec<Sets>,
) -> Vec<Vec<LiftHeaviness>> {
    let weeks = items(&program["weeks"]).iter().zip(1..);
    weeks
        .map(|(week, number)| {
            let mut lifts: Vec<LiftHeaviness> = Vec::new();
            for (day, planned) in exercises_in(week) {
                let name = planned["name"].as_str().unwrap_or_default();
                let index = lifts
                    .iter()
                    .position(|lift| lookup_name(&lift.exercise) == lookup_name(name))
                    .unwrap_or_else(|| {
                        lifts.push(LiftHeaviness {
                            exercise: name.to_owned(),
                            total: Heaviness::default(),
                            workouts: Vec::new(),
                            sets_without_percent: 0,
                            sets_without_one_rep_max: 0,
                        });
                        lifts.len() - 1
                    });
                let lift = &mut lifts[index];
                let earlier = lift.total.inol;
                for Sets { sets, reps, load } in sets_of(number, day, planned) {
                    match load {
                        Load::Percent { percent, margin } => {
                            lift.total.add(sets, reps, percent, margin);
                        }
                        Load::NotPlanned => lift.sets_without_percent += u32::from(sets),
                        Load::NoOneRepMax => lift.sets_without_one_rep_max += u32::from(sets),
                    }
                }
                let inol = lift.total.inol - earlier;
                if inol > 0.0 {
                    lift.workouts.push(WorkoutInol { day, inol });
                }
            }
            lifts
        })
        .collect()
}
