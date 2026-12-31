//! Logged top sets: what was actually lifted for the top sets in saved programs.
//! They outlive their program, so that an exercise can be followed over time.

use rusqlite::{OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use workout_core::{Day, MAX_HEAVY_REPS, dropset_reps, estimate_one_rep_max};

use crate::database::{Database, clean_name, lookup_name};
use crate::logs::{
    LogError, MAX_SETS, MAX_WEIGHT_KG, check_date, check_reps, check_rpe, json_name,
    planned_exercise, planned_sets, read_name, round_estimate,
};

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

/// How many sets have been done so far after a logged top set. Only the field for the
/// kind of sets that follow it can be given.
#[derive(Debug, Clone, Deserialize)]
pub struct SetsDone {
    /// After a volume top set.
    pub dropsets_done: Option<u8>,
    /// After a heavy top set.
    pub backoff_sets_done: Option<u8>,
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
    /// The 1RM this set points to, or `None` if it was too easy or too long to tell.
    pub estimated_one_rep_max_kg: Option<f64>,
    /// The reps in each dropset, if this was a volume top set.
    pub dropset_reps: u8,
    /// How many dropsets the program prescribed, or `None` if it had none here.
    pub planned_dropsets: Option<u8>,
    /// `None` until it is logged, which isn't the same as doing none.
    pub dropsets_done: Option<u8>,
    /// How many backoff sets the program prescribed, or `None` if it had none here.
    pub planned_backoff_sets: Option<u8>,
    /// `None` until it is logged, which isn't the same as doing none.
    pub backoff_sets_done: Option<u8>,
}

const SELECT_LOGS: &str = "SELECT l.id, l.program_id, p.name, l.week, l.day, l.exercise,
            l.performed_on, l.weight_kg, l.reps, l.rpe,
            l.planned_dropsets, l.dropsets_done,
            l.planned_backoff_sets, l.backoff_sets_done
     FROM top_set_logs AS l LEFT JOIN programs AS p ON p.id = l.program_id";

impl Database {
    /// Logs one of a saved program's top sets, replacing its earlier log if any.
    /// The dropsets or backoff sets already logged after it stay.
    pub fn log_top_set(&self, program_id: i64, new: &NewTopSetLog) -> Result<TopSetLog, LogError> {
        if !(new.weight_kg > 0.0 && new.weight_kg <= MAX_WEIGHT_KG) {
            return Err(LogError::InvalidWeight);
        }
        check_reps(new.reps)?;
        check_rpe(new.rpe)?;

        let connection = self.connection();
        check_date(&connection, &new.performed_on)?;
        let planned = planned_exercise(&connection, program_id, new.week, new.day, &new.exercise)?
            .filter(|planned| planned["top_set"].is_object())
            .ok_or(LogError::NoTopSet)?;
        let (planned_dropsets, planned_backoff_sets) = sets_after_top_set(&planned);

        let id: i64 = connection.query_row(
            "INSERT INTO top_set_logs
                 (program_id, week, day, exercise, lookup_name, performed_on, weight_kg, reps, rpe,
                  planned_dropsets, planned_backoff_sets)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT (program_id, week, day, lookup_name) DO UPDATE SET
                 performed_on = excluded.performed_on,
                 weight_kg = excluded.weight_kg,
                 reps = excluded.reps,
                 rpe = excluded.rpe,
                 planned_dropsets = excluded.planned_dropsets,
                 planned_backoff_sets = excluded.planned_backoff_sets
             RETURNING id",
            params![
                program_id,
                new.week as i64,
                json_name(new.day)?,
                clean_name(&new.exercise),
                lookup_name(&new.exercise),
                new.performed_on,
                new.weight_kg,
                new.reps,
                new.rpe,
                planned_dropsets,
                planned_backoff_sets,
            ],
            |row| row.get(0),
        )?;
        Ok(connection.query_row(&format!("{SELECT_LOGS} WHERE l.id = ?1"), [id], read_log)?)
    }

    /// Sets how many dropsets or backoff sets were done after a logged top set. It takes
    /// the new total and not a change to it, so sending it twice does no harm.
    pub fn log_sets_done(&self, id: i64, done: &SetsDone) -> Result<TopSetLog, LogError> {
        let connection = self.connection();
        let mut log = connection
            .query_row(&format!("{SELECT_LOGS} WHERE l.id = ?1"), [id], read_log)
            .optional()?
            .ok_or(LogError::NoLog)?;
        match (done.dropsets_done, done.backoff_sets_done) {
            (Some(sets), None) => {
                if sets > MAX_SETS {
                    return Err(LogError::InvalidDropsets);
                }
                log.planned_dropsets.ok_or(LogError::NoDropsets)?;
                log.dropsets_done = Some(sets);
            }
            (None, Some(sets)) => {
                if sets > MAX_SETS {
                    return Err(LogError::InvalidBackoffSets);
                }
                log.planned_backoff_sets.ok_or(LogError::NoBackoffSets)?;
                log.backoff_sets_done = Some(sets);
            }
            _ => return Err(LogError::NotOneCount),
        }
        connection.execute(
            "UPDATE top_set_logs SET dropsets_done = ?2, backoff_sets_done = ?3 WHERE id = ?1",
            params![id, log.dropsets_done, log.backoff_sets_done],
        )?;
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

/// How many dropsets and how many backoff sets follow an exercise's top set. Only one of
/// them is there: dropsets after a volume top set, and backoff sets after a heavy one.
fn sets_after_top_set(exercise: &Value) -> (Option<u8>, Option<u8>) {
    let sets = planned_sets(exercise);
    match u8::deserialize(&exercise["top_set"]["reps"]) {
        Ok(reps) if reps > MAX_HEAVY_REPS => (sets, None),
        Ok(_) => (None, sets),
        Err(_) => (None, None),
    }
}

fn read_log(row: &Row<'_>) -> rusqlite::Result<TopSetLog> {
    let (weight_kg, reps, rpe) = (row.get(7)?, row.get(8)?, row.get(9)?);
    Ok(TopSetLog {
        id: row.get(0)?,
        program_id: row.get(1)?,
        program_name: row.get(2)?,
        week: row.get::<_, i64>(3)? as usize,
        day: read_name(row, 4)?,
        exercise: row.get(5)?,
        performed_on: row.get(6)?,
        weight_kg,
        reps,
        rpe,
        estimated_one_rep_max_kg: estimate_one_rep_max(weight_kg, reps, rpe).map(round_estimate),
        dropset_reps: dropset_reps(reps, rpe),
        planned_dropsets: row.get(10)?,
        dropsets_done: row.get(11)?,
        planned_backoff_sets: row.get(12)?,
        backoff_sets_done: row.get(13)?,
    })
}
