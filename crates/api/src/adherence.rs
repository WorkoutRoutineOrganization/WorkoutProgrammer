//! Compares what was logged with what was planned: the share of sets done, and how far
//! the RPE was from its target.

use serde::Serialize;
use serde_json::Value;
use workout_core::Day;

use crate::coverage::small;
use crate::database::{Database, invalid_column, lookup_name};
use crate::logs::{ExerciseLog, exercises_in, items, planned_sets};

/// Sets without exact reps should leave one to three, which is this RPE.
const FLEXIBLE_RPE: (f64, f64) = (7.0, 9.0);

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Adherence {
    /// The last workout with a log. Workouts after it aren't due yet, so they are left
    /// out. `None` if nothing is logged.
    pub last_workout: Option<LastWorkout>,
    /// The weeks up to that workout. Each has its exercises in the order of the plan.
    pub weeks: Vec<Vec<LiftAdherence>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct LastWorkout {
    /// Counted from 1.
    pub week: usize,
    pub day: Day,
}

/// An exercise in one week.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LiftAdherence {
    pub exercise: String,
    /// With top sets.
    pub planned_sets: u32,
    /// Never more than planned in any workout, so that extra sets in one don't hide
    /// missing sets in another.
    pub sets_done: u32,
    pub extra_sets: u32,
    /// Planned sets without a log. They may have been skipped or not written down.
    pub sets_not_logged: u32,
    /// The logged RPE minus the target, on average. `None` without a logged RPE that has
    /// a target.
    pub rpe_difference: Option<f64>,
    /// How many logged RPEs that is the average of.
    pub rpe_count: u32,
}

impl Database {
    /// How the logs of a saved program compare with its plan, if there is one with this
    /// id.
    pub fn adherence(&self, id: i64) -> rusqlite::Result<Option<Adherence>> {
        let Some(saved) = self.program(id)? else {
            return Ok(None);
        };
        let program: Value =
            serde_json::from_str(saved.program.get()).map_err(|error| invalid_column(4, error))?;
        let logs = self.program_logs(id)?;
        let Some(last) = logs.last_workout() else {
            return Ok(Some(Adherence {
                last_workout: None,
                weeks: Vec::new(),
            }));
        };
        let weeks = items(&program["weeks"])
            .iter()
            .zip(1..)
            .take_while(|&(_, number)| number <= last.0)
            .map(|(week, number)| {
                let mut lifts: Vec<LiftAdherence> = Vec::new();
                for (day, planned) in exercises_in(week) {
                    if (number, day) > last {
                        continue;
                    }
                    let name = planned["name"].as_str().unwrap_or_default();
                    let index = lifts
                        .iter()
                        .position(|lift| lookup_name(&lift.exercise) == lookup_name(name))
                        .unwrap_or_else(|| {
                            lifts.push(LiftAdherence::new(name));
                            lifts.len() - 1
                        });
                    lifts[index].add(planned, logs.find(number, day, planned));
                }
                lifts
            })
            .collect();
        let (week, day) = last;
        Ok(Some(Adherence {
            last_workout: Some(LastWorkout { week, day }),
            weeks,
        }))
    }
}

impl LiftAdherence {
    fn new(exercise: &str) -> Self {
        Self {
            exercise: exercise.to_owned(),
            planned_sets: 0,
            sets_done: 0,
            extra_sets: 0,
            sets_not_logged: 0,
            rpe_difference: None,
            rpe_count: 0,
        }
    }

    /// Adds one workout.
    fn add(&mut self, planned: &Value, log: Option<ExerciseLog>) {
        let sets = planned_sets(planned).unwrap_or(0);
        let has_top_set = planned["top_set"].is_object();
        match log {
            None => {
                let sets = u32::from(sets) + u32::from(has_top_set);
                self.planned_sets += sets;
                self.sets_not_logged += sets;
            }
            Some(ExerciseLog::TopSet(log)) => {
                self.add_sets(1, Some(1));
                self.add_sets(sets, log.dropsets_done.or(log.backoff_sets_done));
                if let Some(target) = small(&planned["top_set"]["rpe"]) {
                    self.add_rpe(log.rpe - f64::from(target));
                }
            }
            Some(ExerciseLog::Regular(log)) => {
                self.add_sets(sets, Some(log.sets_done));
                let is_flexible =
                    planned["reps"].is_null() && planned["percent_of_one_rep_max"].is_null();
                if let Some(rpe) = log.last_set_rpe.filter(|_| is_flexible) {
                    let (least, most) = FLEXIBLE_RPE;
                    self.add_rpe(rpe - rpe.clamp(least, most));
                }
            }
        }
    }

    /// `done` is `None` if it isn't logged.
    fn add_sets(&mut self, planned: u8, done: Option<u8>) {
        self.planned_sets += u32::from(planned);
        match done {
            Some(done) => {
                self.sets_done += u32::from(done.min(planned));
                self.extra_sets += u32::from(done.saturating_sub(planned));
            }
            None => self.sets_not_logged += u32::from(planned),
        }
    }

    fn add_rpe(&mut self, difference: f64) {
        let earlier = self.rpe_difference.unwrap_or(0.0) * f64::from(self.rpe_count);
        self.rpe_count += 1;
        self.rpe_difference = Some((earlier + difference) / f64::from(self.rpe_count));
    }
}
