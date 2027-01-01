//! What the logs of top sets, regular sets and mobility drills have in common.

use std::collections::HashMap;
use std::fmt;

use rusqlite::{Connection, OptionalExtension};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use workout_core::{Day, MAX_REPS};

use crate::database::{Database, invalid_column, lookup_name};
use crate::regular_sets::RegularSetLog;
use crate::top_sets::TopSetLog;

/// The heaviest weight that can be logged. It only catches typing mistakes.
pub const MAX_WEIGHT_KG: f64 = 1000.0;

/// The most sets that can be logged at once. It only catches typing mistakes, because
/// doing more than planned is fine.
pub const MAX_SETS: u8 = 100;

#[derive(Debug)]
pub enum LogError {
    NoProgram,
    NoTopSet,
    NoRegularSets,
    InvalidDate,
    FutureDate,
    InvalidWeight,
    InvalidRegularWeight,
    InvalidReps,
    InvalidRpe,
    InvalidSets,
    NoLog,
    NoDropsets,
    InvalidDropsets,
    NoBackoffSets,
    InvalidBackoffSets,
    NotOneCount,
    NoDrill,
    NoDrillWeight,
    UnusedDrillWeight,
    Database(rusqlite::Error),
}

impl fmt::Display for LogError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoProgram => {
                write!(f, "That program doesn't exist. It may have been deleted.")
            }
            Self::NoTopSet => write!(f, "The program has no such top set."),
            Self::NoRegularSets => {
                write!(f, "The program has no such exercise without a top set.")
            }
            Self::InvalidDate => write!(f, "The date must be a real one, such as 2026-12-24."),
            Self::FutureDate => write!(f, "The date can't be in the future."),
            Self::InvalidWeight => write!(
                f,
                "The weight must be more than 0 and at most {MAX_WEIGHT_KG} kg."
            ),
            Self::InvalidRegularWeight => {
                write!(f, "The weight must be from 0 to {MAX_WEIGHT_KG} kg.")
            }
            Self::InvalidReps => write!(f, "Reps must be from 1 to {MAX_REPS}."),
            Self::InvalidRpe => write!(f, "RPE must be from 1 to 10, in steps of 0.5."),
            Self::InvalidSets => write!(f, "Sets must be from 1 to {MAX_SETS}."),
            Self::NoLog => write!(f, "That log doesn't exist. It may have been deleted."),
            Self::NoDropsets => write!(f, "The program has no dropsets after that top set."),
            Self::InvalidDropsets => write!(f, "Dropsets must be from 0 to {MAX_SETS}."),
            Self::NoBackoffSets => {
                write!(f, "The program has no backoff sets after that top set.")
            }
            Self::InvalidBackoffSets => write!(f, "Backoff sets must be from 0 to {MAX_SETS}."),
            Self::NotOneCount => {
                write!(f, "Give either dropsets_done or backoff_sets_done.")
            }
            Self::NoDrill => write!(f, "The program has no such mobility drill."),
            Self::NoDrillWeight => write!(f, "Loaded mobility drills need the weight."),
            Self::UnusedDrillWeight => write!(f, "Only loaded mobility drills have a weight."),
            Self::Database(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for LogError {}

impl From<rusqlite::Error> for LogError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Database(error)
    }
}

pub(crate) fn check_reps(reps: u8) -> Result<(), LogError> {
    if (1..=MAX_REPS).contains(&reps) {
        Ok(())
    } else {
        Err(LogError::InvalidReps)
    }
}

pub(crate) fn check_rpe(rpe: f64) -> Result<(), LogError> {
    if (1.0..=10.0).contains(&rpe) && (rpe * 2.0).fract() == 0.0 {
        Ok(())
    } else {
        Err(LogError::InvalidRpe)
    }
}

pub(crate) fn check_date(connection: &Connection, date: &str) -> Result<(), LogError> {
    // SQLite moves a date like February 30 into March, so compare them.
    // The user's date can be a day ahead of UTC.
    let (is_date, is_past): (bool, bool) = connection.query_row(
        "SELECT ?1 IS date(?1), ?1 <= date('now', '+1 day')",
        [date],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    if !is_date {
        return Err(LogError::InvalidDate);
    }
    if !is_past {
        return Err(LogError::FutureDate);
    }
    Ok(())
}

/// The workout that a saved program planned for a day, if any. `week` counts from 1.
///
/// Reads the program as plain JSON, because older ones may not fit today's types.
pub(crate) fn planned_workout(
    connection: &Connection,
    program_id: i64,
    week: usize,
    day: Day,
) -> Result<Option<Value>, LogError> {
    let program: String = connection
        .query_row(
            "SELECT program FROM programs WHERE id = ?1",
            [program_id],
            |row| row.get(0),
        )
        .optional()?
        .ok_or(LogError::NoProgram)?;
    let program: Value =
        serde_json::from_str(&program).map_err(|error| invalid_column(0, error))?;

    let Some(week) = week.checked_sub(1) else {
        return Ok(None);
    };
    Ok(items(&program["weeks"][week]["workouts"])
        .iter()
        .find(|workout| Day::deserialize(&workout["day"]).is_ok_and(|planned| planned == day))
        .cloned())
}

/// What a saved program planned for an exercise on one day, if anything.
pub(crate) fn planned_exercise(
    connection: &Connection,
    program_id: i64,
    week: usize,
    day: Day,
    exercise: &str,
) -> Result<Option<Value>, LogError> {
    let name = lookup_name(exercise);
    let workout = planned_workout(connection, program_id, week, day)?;
    Ok(workout
        .iter()
        .flat_map(|workout| items(&workout["exercises"]))
        .find(|exercise| {
            exercise["name"]
                .as_str()
                .is_some_and(|planned| lookup_name(planned) == name)
        })
        .cloned())
}

/// The week, counted from 1, the day and the exercise.
type Place = (usize, Day, String);

/// What was logged for the exercises of one saved program.
pub(crate) struct ProgramLogs {
    top_sets: HashMap<Place, TopSetLog>,
    regular_sets: HashMap<Place, RegularSetLog>,
}

/// The log of one planned exercise.
pub(crate) enum ExerciseLog<'a> {
    TopSet(&'a TopSetLog),
    Regular(&'a RegularSetLog),
}

impl Database {
    pub(crate) fn program_logs(&self, program_id: i64) -> rusqlite::Result<ProgramLogs> {
        let top_sets = self.program_top_sets(program_id)?.into_iter();
        let regular_sets = self.program_regular_sets(program_id)?.into_iter();
        Ok(ProgramLogs {
            top_sets: top_sets
                .map(|log| ((log.week, log.day, lookup_name(&log.exercise)), log))
                .collect(),
            regular_sets: regular_sets
                .map(|log| ((log.week, log.day, lookup_name(&log.exercise)), log))
                .collect(),
        })
    }
}

impl ProgramLogs {
    /// The log of an exercise as it is in the program.
    pub(crate) fn find(&self, week: usize, day: Day, exercise: &Value) -> Option<ExerciseLog<'_>> {
        let name = lookup_name(exercise["name"].as_str().unwrap_or_default());
        let place = (week, day, name);
        let top_set = self.top_sets.get(&place).map(ExerciseLog::TopSet);
        top_set.or_else(|| self.regular_sets.get(&place).map(ExerciseLog::Regular))
    }

    /// The last workout in the program that has a log, as its week and day.
    pub(crate) fn last_workout(&self) -> Option<(usize, Day)> {
        let places = self.top_sets.keys().chain(self.regular_sets.keys());
        places.map(|&(week, day, _)| (week, day)).max()
    }
}

/// Every exercise in a week of a program, with its day.
pub(crate) fn exercises_in(week: &Value) -> impl Iterator<Item = (Day, &Value)> {
    items(&week["workouts"])
        .iter()
        .filter_map(|workout| Some((Day::deserialize(&workout["day"]).ok()?, workout)))
        .flat_map(|(day, workout)| {
            items(&workout["exercises"])
                .iter()
                .map(move |exercise| (day, exercise))
        })
}

/// The items of a list, or nothing if it isn't one.
pub(crate) fn items(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

/// Rounds an estimated 1RM to 0.1 kg. More digits would only look exact.
pub(crate) fn round_estimate(weight_kg: f64) -> f64 {
    (weight_kg * 10.0).round() / 10.0
}

/// How many sets were planned for an exercise, not counting its top set.
pub(crate) fn planned_sets(exercise: &Value) -> Option<u8> {
    u8::deserialize(&exercise["sets"]).ok()
}

/// A day or another choice as it is written in JSON, such as `monday`.
pub(crate) fn json_name(choice: impl Serialize) -> rusqlite::Result<String> {
    match serde_json::to_value(choice) {
        Ok(Value::String(name)) => Ok(name),
        other => Err(rusqlite::Error::ToSqlConversionFailure(
            format!("a choice became {other:?}").into(),
        )),
    }
}

/// Reads a choice written by [`json_name`].
pub(crate) fn read_name<T: DeserializeOwned>(
    row: &rusqlite::Row<'_>,
    column: usize,
) -> rusqlite::Result<T> {
    T::deserialize(Value::String(row.get(column)?)).map_err(|error| invalid_column(column, error))
}
