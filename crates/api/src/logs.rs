//! What logs of top sets and of regular sets have in common.

use std::fmt;

use rusqlite::{Connection, OptionalExtension};
use serde::Deserialize;
use serde_json::Value;
use workout_core::{Day, MAX_REPS};

use crate::database::{invalid_column, lookup_name};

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

/// What a saved program planned for an exercise on one day, if anything. `week`
/// counts from 1.
///
/// Reads the program as plain JSON, because older ones may not fit today's types.
pub(crate) fn planned_exercise(
    connection: &Connection,
    program_id: i64,
    week: usize,
    day: Day,
    exercise: &str,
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

    let items = |value: &Value| value.as_array().cloned().unwrap_or_default();
    let Some(week) = week.checked_sub(1) else {
        return Ok(None);
    };
    let name = lookup_name(exercise);
    Ok(items(&program["weeks"][week]["workouts"])
        .iter()
        .filter(|workout| Day::deserialize(&workout["day"]).is_ok_and(|planned| planned == day))
        .flat_map(|workout| items(&workout["exercises"]))
        .find(|exercise| {
            exercise["name"]
                .as_str()
                .is_some_and(|planned| lookup_name(planned) == name)
        }))
}

/// Rounds an estimated 1RM to 0.1 kg. More digits would only look exact.
pub(crate) fn round_estimate(weight_kg: f64) -> f64 {
    (weight_kg * 10.0).round() / 10.0
}

/// How many sets were planned for an exercise, not counting its top set.
pub(crate) fn planned_sets(exercise: &Value) -> Option<u8> {
    u8::deserialize(&exercise["sets"]).ok()
}

/// The day as it is written in JSON, such as `monday`.
pub(crate) fn day_name(day: Day) -> rusqlite::Result<String> {
    match serde_json::to_value(day) {
        Ok(Value::String(name)) => Ok(name),
        other => Err(rusqlite::Error::ToSqlConversionFailure(
            format!("a day became {other:?}").into(),
        )),
    }
}

/// Reads a day written by [`day_name`].
pub(crate) fn read_day(row: &rusqlite::Row<'_>, column: usize) -> rusqlite::Result<Day> {
    Day::deserialize(Value::String(row.get(column)?)).map_err(|error| invalid_column(column, error))
}
