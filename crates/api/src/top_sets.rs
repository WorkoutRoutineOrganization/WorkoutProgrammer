//! Logged top sets: what was actually lifted for the top sets in saved programs.
//! They outlive their program, so that an exercise can be followed over time.

use std::fmt;

use rusqlite::{OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use workout_core::{Day, MAX_HEAVY_REPS, MAX_REPS, dropset_reps};

use crate::database::{Database, clean_name, invalid_column, lookup_name};

/// The heaviest weight that can be logged. It only catches typing mistakes.
pub const MAX_WEIGHT_KG: f64 = 1000.0;

/// The most dropsets that can be logged. It only catches typing mistakes, because
/// doing more than planned is fine.
pub const MAX_DROPSETS: u8 = 100;

/// A top set that was done. It replaces an earlier log of the same planned top set.
#[derive(Debug, Clone, Deserialize)]
pub struct NewTopSetLog {
    /// The week in the program, counted from 1.
    pub week: usize,
    pub day: Day,
    pub exercise: String,
    /// The date where the user is, such as `2026-12-24`.
    pub performed_on: String,
    pub weight_kg: f64,
    pub reps: u8,
    pub rpe: f64,
}

/// How many dropsets have been done so far after a logged volume top set.
#[derive(Debug, Clone, Deserialize)]
pub struct DropsetsDone {
    pub dropsets_done: u8,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TopSetLog {
    pub id: i64,
    /// `None` when the program was deleted, and so is its name.
    pub program_id: Option<i64>,
    pub program_name: Option<String>,
    pub week: usize,
    pub day: Day,
    pub exercise: String,
    pub performed_on: String,
    pub weight_kg: f64,
    pub reps: u8,
    pub rpe: f64,
    /// The reps in each dropset, if this was a volume top set.
    pub dropset_reps: u8,
    /// How many dropsets the program prescribed, or `None` if it had none here.
    pub planned_dropsets: Option<u8>,
    /// `None` until it is logged, which isn't the same as doing none.
    pub dropsets_done: Option<u8>,
}

#[derive(Debug)]
pub enum LogError {
    NoProgram,
    NoTopSet,
    InvalidDate,
    FutureDate,
    InvalidWeight,
    InvalidReps,
    InvalidRpe,
    NoLog,
    NoDropsets,
    InvalidDropsets,
    Database(rusqlite::Error),
}

impl fmt::Display for LogError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoProgram => {
                write!(f, "That program doesn't exist. It may have been deleted.")
            }
            Self::NoTopSet => write!(f, "The program has no such top set."),
            Self::InvalidDate => write!(f, "The date must be a real one, such as 2026-12-24."),
            Self::FutureDate => write!(f, "The date can't be in the future."),
            Self::InvalidWeight => write!(
                f,
                "The weight must be more than 0 and at most {MAX_WEIGHT_KG} kg."
            ),
            Self::InvalidReps => write!(f, "Reps must be from 1 to {MAX_REPS}."),
            Self::InvalidRpe => write!(f, "RPE must be from 1 to 10, in steps of 0.5."),
            Self::NoLog => write!(f, "That log doesn't exist. It may have been deleted."),
            Self::NoDropsets => write!(f, "The program has no dropsets after that top set."),
            Self::InvalidDropsets => write!(f, "Dropsets must be from 0 to {MAX_DROPSETS}."),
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

const SELECT_LOGS: &str = "SELECT l.id, l.program_id, p.name, l.week, l.day, l.exercise,
            l.performed_on, l.weight_kg, l.reps, l.rpe,
            l.planned_dropsets, l.dropsets_done
     FROM top_set_logs AS l LEFT JOIN programs AS p ON p.id = l.program_id";

impl Database {
    /// Logs one of a saved program's top sets, replacing its earlier log if any.
    /// The dropsets already logged after it stay.
    pub fn log_top_set(&self, program_id: i64, new: &NewTopSetLog) -> Result<TopSetLog, LogError> {
        if !(new.weight_kg > 0.0 && new.weight_kg <= MAX_WEIGHT_KG) {
            return Err(LogError::InvalidWeight);
        }
        if !(1..=MAX_REPS).contains(&new.reps) {
            return Err(LogError::InvalidReps);
        }
        if !((1.0..=10.0).contains(&new.rpe) && (new.rpe * 2.0).fract() == 0.0) {
            return Err(LogError::InvalidRpe);
        }

        let connection = self.connection();
        // SQLite moves a date like February 30 into March, so compare them.
        // The user's date can be a day ahead of UTC.
        let (is_date, is_past): (bool, bool) = connection.query_row(
            "SELECT ?1 IS date(?1), ?1 <= date('now', '+1 day')",
            [&new.performed_on],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        if !is_date {
            return Err(LogError::InvalidDate);
        }
        if !is_past {
            return Err(LogError::FutureDate);
        }

        let program: String = connection
            .query_row(
                "SELECT program FROM programs WHERE id = ?1",
                [program_id],
                |row| row.get(0),
            )
            .optional()?
            .ok_or(LogError::NoProgram)?;
        let program = serde_json::from_str(&program).map_err(|error| invalid_column(0, error))?;
        let planned = planned_exercise(&program, new).ok_or(LogError::NoTopSet)?;

        let id: i64 = connection.query_row(
            "INSERT INTO top_set_logs
                 (program_id, week, day, exercise, lookup_name, performed_on, weight_kg, reps, rpe,
                  planned_dropsets)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT (program_id, week, day, lookup_name) DO UPDATE SET
                 performed_on = excluded.performed_on,
                 weight_kg = excluded.weight_kg,
                 reps = excluded.reps,
                 rpe = excluded.rpe,
                 planned_dropsets = excluded.planned_dropsets
             RETURNING id",
            params![
                program_id,
                new.week as i64,
                day_name(new.day)?,
                clean_name(&new.exercise),
                lookup_name(&new.exercise),
                new.performed_on,
                new.weight_kg,
                new.reps,
                new.rpe,
                planned_dropsets(&planned),
            ],
            |row| row.get(0),
        )?;
        Ok(connection.query_row(&format!("{SELECT_LOGS} WHERE l.id = ?1"), [id], read_log)?)
    }

    /// Sets how many dropsets were done after a logged volume top set. It takes the
    /// new total and not a change to it, so sending it twice does no harm.
    pub fn log_dropsets(&self, id: i64, done: &DropsetsDone) -> Result<TopSetLog, LogError> {
        if done.dropsets_done > MAX_DROPSETS {
            return Err(LogError::InvalidDropsets);
        }
        let connection = self.connection();
        let mut log = connection
            .query_row(&format!("{SELECT_LOGS} WHERE l.id = ?1"), [id], read_log)
            .optional()?
            .ok_or(LogError::NoLog)?;
        if log.planned_dropsets.is_none() {
            return Err(LogError::NoDropsets);
        }
        connection.execute(
            "UPDATE top_set_logs SET dropsets_done = ?2 WHERE id = ?1",
            params![id, done.dropsets_done],
        )?;
        log.dropsets_done = Some(done.dropsets_done);
        Ok(log)
    }

    /// Lists the logged top sets of one saved program.
    pub fn program_top_sets(&self, program_id: i64) -> rusqlite::Result<Vec<TopSetLog>> {
        self.connection()
            .prepare_cached(&format!(
                "{SELECT_LOGS} WHERE l.program_id = ?1 ORDER BY l.id"
            ))?
            .query_map([program_id], read_log)?
            .collect()
    }

    /// Lists an exercise's logged top sets from every program, newest first.
    pub fn exercise_top_sets(&self, exercise: &str) -> rusqlite::Result<Vec<TopSetLog>> {
        self.connection()
            .prepare_cached(&format!(
                "{SELECT_LOGS} WHERE l.lookup_name = ?1
                 ORDER BY l.performed_on DESC, l.id DESC"
            ))?
            .query_map([lookup_name(exercise)], read_log)?
            .collect()
    }

    /// Lists the names of the exercises that have logged top sets.
    pub fn logged_exercises(&self) -> rusqlite::Result<Vec<String>> {
        self.connection()
            .prepare_cached(
                "SELECT max(exercise) FROM top_set_logs GROUP BY lookup_name ORDER BY lookup_name",
            )?
            .query_map([], |row| row.get(0))?
            .collect()
    }

    /// Deletes a logged top set. Returns whether there was one with this id.
    pub fn delete_top_set_log(&self, id: i64) -> rusqlite::Result<bool> {
        let deleted = self
            .connection()
            .execute("DELETE FROM top_set_logs WHERE id = ?1", [id])?;
        Ok(deleted > 0)
    }
}

/// The exercise in the saved program whose planned top set is the one in `log`.
/// Reads the program as plain JSON, because older ones may not fit today's types.
fn planned_exercise(program: &Value, log: &NewTopSetLog) -> Option<Value> {
    let items = |value: &Value| value.as_array().cloned().unwrap_or_default();
    let week = log.week.checked_sub(1)?;
    let name = lookup_name(&log.exercise);
    items(&program["weeks"][week]["workouts"])
        .iter()
        .filter(|workout| Day::deserialize(&workout["day"]).is_ok_and(|day| day == log.day))
        .flat_map(|workout| items(&workout["exercises"]))
        .find(|exercise| {
            exercise["top_set"].is_object()
                && exercise["name"]
                    .as_str()
                    .is_some_and(|planned| lookup_name(planned) == name)
        })
}

/// How many dropsets follow an exercise's top set, or `None` if it isn't a volume one.
fn planned_dropsets(exercise: &Value) -> Option<u8> {
    let number = |value: &Value| u8::deserialize(value).ok();
    let reps = number(&exercise["top_set"]["reps"])?;
    number(&exercise["sets"]).filter(|_| reps > MAX_HEAVY_REPS)
}

/// The day as it is written in JSON, such as `monday`.
fn day_name(day: Day) -> rusqlite::Result<String> {
    match serde_json::to_value(day) {
        Ok(Value::String(name)) => Ok(name),
        other => Err(rusqlite::Error::ToSqlConversionFailure(
            format!("a day became {other:?}").into(),
        )),
    }
}

fn read_log(row: &Row<'_>) -> rusqlite::Result<TopSetLog> {
    let day: String = row.get(4)?;
    let (reps, rpe) = (row.get(8)?, row.get(9)?);
    Ok(TopSetLog {
        id: row.get(0)?,
        program_id: row.get(1)?,
        program_name: row.get(2)?,
        week: row.get::<_, i64>(3)? as usize,
        day: Day::deserialize(Value::String(day)).map_err(|error| invalid_column(4, error))?,
        exercise: row.get(5)?,
        performed_on: row.get(6)?,
        weight_kg: row.get(7)?,
        reps,
        rpe,
        dropset_reps: dropset_reps(reps, rpe),
        planned_dropsets: row.get(10)?,
        dropsets_done: row.get(11)?,
    })
}
