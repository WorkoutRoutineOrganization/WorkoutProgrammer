//! What a program trains, as planned and as logged.
//!
//! Reads programs as plain JSON, because saved ones may not fit today's types. The
//! exercise list is read each time, so that changes to an exercise's muscles also
//! show in older programs.

use std::collections::{BTreeSet, HashMap};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use workout_core::{Coverage, Day, MAX_HEAVY_REPS, Position, Program, SetGroup, dropset_reps};

use crate::database::{Database, lookup_name};
use crate::exercises::Exercise;
use crate::logs::items;
use crate::regular_sets::RegularSetLog;
use crate::top_sets::TopSetLog;

/// How many more reps are usually possible after sets without exact reps, which
/// should leave one to three.
const FLEXIBLE_REPS_LEFT: f64 = 2.0;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WeeksCoverage {
    /// One for each week of the program, in the same order.
    pub weeks: Vec<Coverage>,
    /// Exercises that aren't counted, because they aren't in the exercise list or have
    /// no muscles there.
    pub not_counted: BTreeSet<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ProgramCoverage {
    pub planned: WeeksCoverage,
    /// Only the logged sets.
    pub done: WeeksCoverage,
}

impl Database {
    pub fn planned_coverage(&self, program: &Program) -> rusqlite::Result<WeeksCoverage> {
        let program = serde_json::to_value(program)
            .map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))?;
        self.coverage(
            &program,
            |_, _, exercise| planned_groups(exercise),
            |_, _, drill| planned_minutes(drill),
        )
    }

    /// What a saved program trains, if there is one with this id.
    pub fn program_coverage(&self, id: i64) -> rusqlite::Result<Option<ProgramCoverage>> {
        let Some(saved) = self.program(id)? else {
            return Ok(None);
        };
        let program: Value = serde_json::from_str(saved.program.get())
            .map_err(|error| crate::database::invalid_column(4, error))?;

        let top_sets: HashMap<_, _> = self
            .program_top_sets(id)?
            .into_iter()
            .map(|log| ((log.week, log.day as u8, lookup_name(&log.exercise)), log))
            .collect();
        let regular_sets: HashMap<_, _> = self
            .program_regular_sets(id)?
            .into_iter()
            .map(|log| ((log.week, log.day as u8, lookup_name(&log.exercise)), log))
            .collect();

        let mobility: HashMap<_, _> = self
            .program_mobility(id)?
            .into_iter()
            .map(|log| ((log.week, log.day, log.position), log))
            .collect();

        Ok(Some(ProgramCoverage {
            planned: self.coverage(
                &program,
                |_, _, exercise| planned_groups(exercise),
                |_, _, drill| planned_minutes(drill),
            )?,
            done: self.coverage(
                &program,
                |week, day, exercise| {
                    let name = lookup_name(exercise["name"].as_str().unwrap_or_default());
                    let place = (week, day as u8, name);
                    if let Some(log) = top_sets.get(&place) {
                        groups_after_top_set(log, exercise)
                    } else if let Some(log) = regular_sets.get(&place) {
                        vec![regular_group(log, exercise)]
                    } else {
                        Vec::new()
                    }
                },
                |week, day, drill| {
                    let position = Position::deserialize(&drill["position"]).ok()?;
                    let log = mobility.get(&(week, day, position))?;
                    Some((position, log.sets_done, log.seconds_per_set))
                },
            )?,
        }))
    }

    /// Adds up the sets that `groups` gives for each planned exercise, and the sets and
    /// seconds per set that `drills` gives for each planned mobility drill. Both get the
    /// week, counted from 1, and the day.
    fn coverage(
        &self,
        program: &Value,
        groups: impl Fn(usize, Day, &Value) -> Vec<SetGroup>,
        drills: impl Fn(usize, Day, &Value) -> Option<(Position, u8, u8)>,
    ) -> rusqlite::Result<WeeksCoverage> {
        let mut known: HashMap<String, Option<Exercise>> = HashMap::new();
        let mut not_counted = BTreeSet::new();
        let mut weeks = Vec::new();
        for (week, number) in items(&program["weeks"]).iter().zip(1..) {
            let mut coverage = Coverage::default();
            for workout in items(&week["workouts"]) {
                let Ok(day) = Day::deserialize(&workout["day"]) else {
                    continue;
                };
                for planned in items(&workout["mobility"]) {
                    if let Some((position, sets, seconds)) = drills(number, day, planned) {
                        coverage.mobility.add(position, sets, seconds);
                    }
                }
                for planned in items(&workout["exercises"]) {
                    let name = planned["name"].as_str().unwrap_or_default();
                    if !known.contains_key(name) {
                        let exercise = self.exercise(name)?.filter(|exercise| {
                            !exercise.muscles.direct.is_empty()
                                || !exercise.muscles.indirect.is_empty()
                        });
                        known.insert(name.to_owned(), exercise);
                    }
                    let Some(exercise) = &known[name] else {
                        not_counted.insert(name.to_owned());
                        continue;
                    };
                    for group in groups(number, day, planned) {
                        coverage.add(exercise.goal, &exercise.muscles, group);
                    }
                }
            }
            weeks.push(coverage);
        }
        Ok(WeeksCoverage { weeks, not_counted })
    }
}

fn small(value: &Value) -> Option<u8> {
    u8::deserialize(value).ok()
}

/// The position, sets and seconds per set of a planned mobility drill.
fn planned_minutes(drill: &Value) -> Option<(Position, u8, u8)> {
    let position = Position::deserialize(&drill["position"]).ok()?;
    Some((
        position,
        small(&drill["sets"])?,
        small(&drill["seconds_per_set"])?,
    ))
}

/// All sets that a program prescribes for an exercise.
fn planned_groups(exercise: &Value) -> Vec<SetGroup> {
    let sets = small(&exercise["sets"]).unwrap_or(0);
    let top_set = &exercise["top_set"];
    let Some(reps) = small(&top_set["reps"]) else {
        return vec![other_sets(exercise, sets)];
    };
    let top_set = SetGroup {
        sets: 1,
        reps,
        percent_of_one_rep_max: small(&top_set["percent_of_one_rep_max"]),
        reps_left: small(&top_set["rpe"]).map(|rpe| 10.0 - f64::from(rpe)),
        are_dropsets: false,
    };
    vec![
        top_set,
        SetGroup {
            are_dropsets: reps > MAX_HEAVY_REPS,
            ..other_sets(exercise, sets)
        },
    ]
}

/// The sets that aren't the top set, as planned.
fn other_sets(exercise: &Value, sets: u8) -> SetGroup {
    let exact_reps = small(&exercise["reps"]);
    // Some older programs have only the suggested range.
    let flexible_reps = || {
        small(&exercise["flexible_reps"]["min"]).or_else(|| small(&exercise["rep_range"]["min"]))
    };
    SetGroup {
        sets,
        reps: exact_reps.or_else(flexible_reps).unwrap_or(1),
        percent_of_one_rep_max: small(&exercise["percent_of_one_rep_max"]),
        reps_left: exact_reps.is_none().then_some(FLEXIBLE_REPS_LEFT),
        are_dropsets: false,
    }
}

/// A logged top set and the sets after it, as far as they are logged.
fn groups_after_top_set(log: &TopSetLog, exercise: &Value) -> Vec<SetGroup> {
    let planned = planned_groups(exercise);
    let top_set = SetGroup {
        reps: log.reps,
        reps_left: Some(10.0 - log.rpe),
        ..planned[0]
    };
    let mut groups = vec![top_set];
    if let Some(sets) = log.dropsets_done {
        groups.push(SetGroup {
            sets,
            reps: dropset_reps(log.reps, log.rpe),
            percent_of_one_rep_max: top_set.percent_of_one_rep_max,
            reps_left: None,
            are_dropsets: true,
        });
    }
    if let Some(sets) = log.backoff_sets_done {
        groups.push(other_sets(exercise, sets));
    }
    groups
}

/// Logged sets without a top set. The log has no percentage, so it is taken to be the
/// planned one.
fn regular_group(log: &RegularSetLog, exercise: &Value) -> SetGroup {
    let planned = other_sets(exercise, log.sets_done);
    SetGroup {
        reps: log.reps,
        reps_left: log.last_set_rpe.map(|rpe| 10.0 - rpe).or(planned.reps_left),
        ..planned
    }
}
