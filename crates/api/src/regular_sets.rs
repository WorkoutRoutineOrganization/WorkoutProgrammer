//! Logged regular sets: what was actually lifted for the exercises in saved programs
//! that have no top set. One log covers all sets of an exercise in a workout, so that
//! logging takes little time during training.

use rusqlite::{Row, params};
use serde::{Deserialize, Serialize};
use workout_core::Day;

use crate::database::{Database, clean_name, lookup_name};
use crate::logs::{
    LogError, MAX_SETS, MAX_WEIGHT_KG, check_date, check_reps, check_rpe, json_name,
    planned_exercise, planned_sets, read_name,
};

/// All sets that were done of one exercise in a workout. It replaces an earlier log of
/// the same planned exercise.
#[derive(Debug, Clone, Deserialize)]
pub struct NewRegularSetLog {
    /// The week in the program, counted from 1.
    pub week: usize,
    pub day: Day,
    pub exercise: String,
    /// The date where the user is, such as `2026-12-24`.
    pub performed_on: String,
    /// Zero for an exercise done with bodyweight alone.
    pub weight_kg: f64,
    pub sets_done: u8,
    /// The reps in each set.
    pub reps: u8,
    /// For when the last set had other reps than the rest.
    pub last_set_reps: Option<u8>,
    pub last_set_rpe: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RegularSetLog {
    pub id: i64,
    /// `None` when the program was deleted, and so is its name.
    pub program_id: Option<i64>,
    pub program_name: Option<String>,
    pub week: usize,
    pub day: Day,
    pub exercise: String,
    pub performed_on: String,
    pub weight_kg: f64,
    pub planned_sets: u8,
    pub sets_done: u8,
    pub reps: u8,
    /// `None` if it wasn't given, which doesn't mean that it was the same as `reps`.
    pub last_set_reps: Option<u8>,
    pub last_set_rpe: Option<f64>,
}

const SELECT_LOGS: &str = "SELECT l.id, l.program_id, p.name, l.week, l.day, l.exercise,
            l.performed_on, l.weight_kg, l.planned_sets, l.sets_done, l.reps,
            l.last_set_reps, l.last_set_rpe
     FROM regular_set_logs AS l LEFT JOIN programs AS p ON p.id = l.program_id";

impl Database {
    /// Logs the sets of one of a saved program's exercises without a top set,
    /// replacing its earlier log if any.
    pub fn log_regular_sets(
        &self,
        program_id: i64,
        new: &NewRegularSetLog,
    ) -> Result<RegularSetLog, LogError> {
        if !(0.0..=MAX_WEIGHT_KG).contains(&new.weight_kg) {
            return Err(LogError::InvalidRegularWeight);
        }
        if !(1..=MAX_SETS).contains(&new.sets_done) {
            return Err(LogError::InvalidSets);
        }
        check_reps(new.reps)?;
        new.last_set_reps.map_or(Ok(()), check_reps)?;
        new.last_set_rpe.map_or(Ok(()), check_rpe)?;

        let connection = self.connection();
        check_date(&connection, &new.performed_on)?;
        let planned_sets =
            planned_exercise(&connection, program_id, new.week, new.day, &new.exercise)?
                .filter(|planned| !planned["top_set"].is_object())
                .and_then(|planned| planned_sets(&planned))
                .ok_or(LogError::NoRegularSets)?;

        let id: i64 = connection.query_row(
            "INSERT INTO regular_set_logs
                 (program_id, week, day, exercise, lookup_name, performed_on, weight_kg,
                  planned_sets, sets_done, reps, last_set_reps, last_set_rpe)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
             ON CONFLICT (program_id, week, day, lookup_name) DO UPDATE SET
                 performed_on = excluded.performed_on,
                 weight_kg = excluded.weight_kg,
                 planned_sets = excluded.planned_sets,
                 sets_done = excluded.sets_done,
                 reps = excluded.reps,
                 last_set_reps = excluded.last_set_reps,
                 last_set_rpe = excluded.last_set_rpe
             RETURNING id",
            params![
                program_id,
                new.week as i64,
                json_name(new.day)?,
                clean_name(&new.exercise),
                lookup_name(&new.exercise),
                new.performed_on,
                new.weight_kg,
                planned_sets,
                new.sets_done,
                new.reps,
                new.last_set_reps,
                new.last_set_rpe,
            ],
            |row| row.get(0),
        )?;
        Ok(connection.query_row(&format!("{SELECT_LOGS} WHERE l.id = ?1"), [id], read_log)?)
    }

    /// Lists the logged regular sets of one saved program.
    pub fn program_regular_sets(&self, program_id: i64) -> rusqlite::Result<Vec<RegularSetLog>> {
        self.connection()
            .prepare_cached(&format!(
                "{SELECT_LOGS} WHERE l.program_id = ?1 ORDER BY l.id"
            ))?
            .query_map([program_id], read_log)?
            .collect()
    }

    /// Lists an exercise's logged regular sets from every program, newest first.
    pub fn exercise_regular_sets(&self, exercise: &str) -> rusqlite::Result<Vec<RegularSetLog>> {
        self.connection()
            .prepare_cached(&format!(
                "{SELECT_LOGS} WHERE l.lookup_name = ?1
                 ORDER BY l.performed_on DESC, l.id DESC"
            ))?
            .query_map([lookup_name(exercise)], read_log)?
            .collect()
    }

    /// Deletes a log of regular sets. Returns whether there was one with this id.
    pub fn delete_regular_set_log(&self, id: i64) -> rusqlite::Result<bool> {
        let deleted = self
            .connection()
            .execute("DELETE FROM regular_set_logs WHERE id = ?1", [id])?;
        Ok(deleted > 0)
    }
}

fn read_log(row: &Row<'_>) -> rusqlite::Result<RegularSetLog> {
    Ok(RegularSetLog {
        id: row.get(0)?,
        program_id: row.get(1)?,
        program_name: row.get(2)?,
        week: row.get::<_, i64>(3)? as usize,
        day: read_name(row, 4)?,
        exercise: row.get(5)?,
        performed_on: row.get(6)?,
        weight_kg: row.get(7)?,
        planned_sets: row.get(8)?,
        sets_done: row.get(9)?,
        reps: row.get(10)?,
        last_set_reps: row.get(11)?,
        last_set_rpe: row.get(12)?,
    })
}
