//! The list of mobility drills, and logs of the ones that were done. One log covers all
//! sets of a drill in a workout, so that it takes one tap.

use rusqlite::{Row, params};
use serde::{Deserialize, Serialize};
use workout_core::{Day, Drill, Muscle, Position, Step, drill};

use crate::database::Database;
use crate::logs::{
    LogError, MAX_SETS, MAX_WEIGHT_KG, check_date, items, json_name, planned_workout, read_name,
};

/// A position to work on, with its drills from assisted to loaded.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PositionDrills {
    pub position: Position,
    /// The muscles that it stretches.
    pub muscles: &'static [Muscle],
    pub drills: Vec<Drill>,
}

/// Every position that can be planned.
pub fn position_drills() -> Vec<PositionDrills> {
    Position::ALL
        .map(|position| PositionDrills {
            position,
            muscles: position.muscles(),
            drills: Step::ALL.map(|step| drill(position, step)).into(),
        })
        .into()
}

/// A drill that was done. It replaces an earlier log of the same planned drill.
#[derive(Debug, Clone, Deserialize)]
pub struct NewMobilityLog {
    /// The week in the program, counted from 1.
    pub week: usize,
    pub day: Day,
    pub position: Position,
    /// The date where the user is, such as `2026-12-24`.
    pub performed_on: String,
    pub sets_done: u8,
    /// Only for loaded drills, which need it.
    pub weight_kg: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MobilityLog {
    pub id: i64,
    /// `None` when the program was deleted, and so is its name.
    pub program_id: Option<i64>,
    pub program_name: Option<String>,
    pub week: usize,
    pub day: Day,
    pub position: Position,
    pub performed_on: String,
    /// What was planned, as it was then.
    pub step: Step,
    pub name: String,
    pub planned_sets: u8,
    pub seconds_per_set: u8,
    pub sets_done: u8,
    pub weight_kg: Option<f64>,
}

/// The part of a planned drill that its log keeps.
#[derive(Deserialize)]
struct PlannedDrill {
    position: Position,
    step: Step,
    name: String,
    sets: u8,
    seconds_per_set: u8,
}

const SELECT_LOGS: &str = "SELECT l.id, l.program_id, p.name, l.week, l.day, l.position,
            l.performed_on, l.step, l.name, l.planned_sets, l.seconds_per_set, l.sets_done,
            l.weight_kg
     FROM mobility_logs AS l LEFT JOIN programs AS p ON p.id = l.program_id";

impl Database {
    /// Logs one of a saved program's mobility drills, replacing its earlier log if any.
    pub fn log_mobility(
        &self,
        program_id: i64,
        new: &NewMobilityLog,
    ) -> Result<MobilityLog, LogError> {
        if !(1..=MAX_SETS).contains(&new.sets_done) {
            return Err(LogError::InvalidSets);
        }
        if new
            .weight_kg
            .is_some_and(|weight| !(weight > 0.0 && weight <= MAX_WEIGHT_KG))
        {
            return Err(LogError::InvalidWeight);
        }

        let connection = self.connection();
        check_date(&connection, &new.performed_on)?;
        let planned = planned_workout(&connection, program_id, new.week, new.day)?
            .iter()
            .flat_map(|workout| items(&workout["mobility"]))
            .filter_map(|planned| PlannedDrill::deserialize(planned).ok())
            .find(|planned| planned.position == new.position)
            .ok_or(LogError::NoDrill)?;
        match (planned.step, new.weight_kg) {
            (Step::Loaded, None) => return Err(LogError::NoDrillWeight),
            (Step::Assisted | Step::Bodyweight, Some(_)) => {
                return Err(LogError::UnusedDrillWeight);
            }
            _ => {}
        }

        let id: i64 = connection.query_row(
            "INSERT INTO mobility_logs
                 (program_id, week, day, position, performed_on, step, name, planned_sets,
                  seconds_per_set, sets_done, weight_kg)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT (program_id, week, day, position) DO UPDATE SET
                 performed_on = excluded.performed_on,
                 sets_done = excluded.sets_done,
                 weight_kg = excluded.weight_kg
             RETURNING id",
            params![
                program_id,
                new.week as i64,
                json_name(new.day)?,
                json_name(new.position)?,
                new.performed_on,
                json_name(planned.step)?,
                planned.name,
                planned.sets,
                planned.seconds_per_set,
                new.sets_done,
                new.weight_kg,
            ],
            |row| row.get(0),
        )?;
        Ok(connection.query_row(&format!("{SELECT_LOGS} WHERE l.id = ?1"), [id], read_log)?)
    }

    /// Lists the logged mobility drills of one saved program.
    pub fn program_mobility(&self, program_id: i64) -> rusqlite::Result<Vec<MobilityLog>> {
        self.connection()
            .prepare_cached(&format!(
                "{SELECT_LOGS} WHERE l.program_id = ?1 ORDER BY l.id"
            ))?
            .query_map([program_id], read_log)?
            .collect()
    }

    /// Lists a position's logged drills from every program, newest first.
    pub fn position_mobility(&self, position: Position) -> rusqlite::Result<Vec<MobilityLog>> {
        self.connection()
            .prepare_cached(&format!(
                "{SELECT_LOGS} WHERE l.position = ?1 ORDER BY l.performed_on DESC, l.id DESC"
            ))?
            .query_map([json_name(position)?], read_log)?
            .collect()
    }

    /// Deletes a log of a drill. Returns whether there was one with this id.
    pub fn delete_mobility_log(&self, id: i64) -> rusqlite::Result<bool> {
        let deleted = self
            .connection()
            .execute("DELETE FROM mobility_logs WHERE id = ?1", [id])?;
        Ok(deleted > 0)
    }
}

fn read_log(row: &Row<'_>) -> rusqlite::Result<MobilityLog> {
    Ok(MobilityLog {
        id: row.get(0)?,
        program_id: row.get(1)?,
        program_name: row.get(2)?,
        week: row.get::<_, i64>(3)? as usize,
        day: read_name(row, 4)?,
        position: read_name(row, 5)?,
        performed_on: row.get(6)?,
        step: read_name(row, 7)?,
        name: row.get(8)?,
        planned_sets: row.get(9)?,
        seconds_per_set: row.get(10)?,
        sets_done: row.get(11)?,
        weight_kg: row.get(12)?,
    })
}
