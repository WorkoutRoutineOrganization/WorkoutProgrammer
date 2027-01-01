//! The 1RMs that users enter for their exercises, so that the percentages in a program
//! can be shown in kg, and the ones estimated from logged top sets. An estimate never
//! replaces an entered 1RM by itself.

use std::collections::HashMap;
use std::fmt;

use rusqlite::{Row, params};
use serde::{Deserialize, Serialize};
use workout_core::estimate_one_rep_max;

use crate::database::{Database, MAX_NAME_LENGTH, clean_name, lookup_name};
use crate::logs::{MAX_WEIGHT_KG, round_estimate};

/// An estimate is the average of up to this many sets, because single ones vary.
const SETS_IN_ESTIMATE: usize = 3;

/// The sets in an estimate are at most this many days older than the newest.
const DAYS_IN_ESTIMATE: f64 = 28.0;

/// A 1RM to save. It replaces the exercise's earlier one.
#[derive(Debug, Clone, Deserialize)]
pub struct NewOneRepMax {
    pub exercise: String,
    pub weight_kg: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OneRepMax {
    pub exercise: String,
    pub weight_kg: f64,
    /// In UTC, such as `2026-12-24T19:02:30Z`.
    pub updated_at: String,
}

/// A 1RM worked out from an exercise's latest logged top sets.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EstimatedOneRepMax {
    pub exercise: String,
    pub weight_kg: f64,
    /// How many logged sets it is the average of.
    pub sets: usize,
    /// The date of the newest of them.
    pub performed_on: String,
}

#[derive(Debug)]
pub enum OneRepMaxError {
    BlankName,
    LongName,
    InvalidWeight,
    Database(rusqlite::Error),
}

impl fmt::Display for OneRepMaxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BlankName => write!(f, "The exercise needs a name."),
            Self::LongName => write!(f, "The name can have at most {MAX_NAME_LENGTH} characters."),
            Self::InvalidWeight => write!(
                f,
                "A 1RM must be more than 0 and at most {MAX_WEIGHT_KG} kg."
            ),
            Self::Database(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for OneRepMaxError {}

impl From<rusqlite::Error> for OneRepMaxError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Database(error)
    }
}

impl Database {
    /// Saves an exercise's 1RM, replacing its earlier one if any.
    pub fn set_one_rep_max(&self, new: &NewOneRepMax) -> Result<OneRepMax, OneRepMaxError> {
        let exercise = clean_name(&new.exercise);
        if exercise.is_empty() {
            return Err(OneRepMaxError::BlankName);
        }
        if exercise.chars().count() > MAX_NAME_LENGTH {
            return Err(OneRepMaxError::LongName);
        }
        if !(new.weight_kg > 0.0 && new.weight_kg <= MAX_WEIGHT_KG) {
            return Err(OneRepMaxError::InvalidWeight);
        }
        Ok(self.connection().query_row(
            "INSERT INTO one_rep_maxes (lookup_name, exercise, weight_kg)
             VALUES (?1, ?2, ?3)
             ON CONFLICT (lookup_name) DO UPDATE SET
                 exercise = excluded.exercise,
                 weight_kg = excluded.weight_kg,
                 updated_at = excluded.updated_at
             RETURNING exercise, weight_kg, updated_at",
            params![lookup_name(&exercise), exercise, new.weight_kg],
            read_one_rep_max,
        )?)
    }

    /// Lists every saved 1RM by the exercise's name.
    pub fn one_rep_maxes(&self) -> rusqlite::Result<Vec<OneRepMax>> {
        self.connection()
            .prepare_cached(
                "SELECT exercise, weight_kg, updated_at FROM one_rep_maxes ORDER BY lookup_name",
            )?
            .query_map([], read_one_rep_max)?
            .collect()
    }

    /// Every saved 1RM in kg, by the exercise's [`lookup_name`].
    pub(crate) fn one_rep_maxes_by_name(&self) -> rusqlite::Result<HashMap<String, f64>> {
        let maxes = self.one_rep_maxes()?.into_iter();
        Ok(maxes
            .map(|max| (lookup_name(&max.exercise), max.weight_kg))
            .collect())
    }

    /// Lists the estimated 1RM of every exercise with logged top sets that allow one, by
    /// the exercise's name.
    pub fn estimated_one_rep_maxes(&self) -> rusqlite::Result<Vec<EstimatedOneRepMax>> {
        struct Estimate {
            lookup_name: String,
            exercise: String,
            performed_on: String,
            day_number: f64,
            weight_kg: f64,
        }
        let connection = self.connection();
        let mut statement = connection.prepare_cached(
            "SELECT lookup_name, exercise, performed_on, julianday(performed_on),
                    weight_kg, reps, rpe
             FROM top_set_logs ORDER BY lookup_name, performed_on DESC, id DESC",
        )?;
        let estimates = statement
            .query_map([], |row| {
                let estimate = estimate_one_rep_max(row.get(4)?, row.get(5)?, row.get(6)?);
                estimate
                    .map(|weight_kg| {
                        Ok(Estimate {
                            lookup_name: row.get(0)?,
                            exercise: row.get(1)?,
                            performed_on: row.get(2)?,
                            day_number: row.get(3)?,
                            weight_kg,
                        })
                    })
                    .transpose()
            })?
            .filter_map(Result::transpose)
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(estimates
            .chunk_by(|a, b| a.lookup_name == b.lookup_name)
            .map(|sets| {
                let newest = &sets[0];
                let latest: Vec<f64> = sets
                    .iter()
                    .take(SETS_IN_ESTIMATE)
                    .take_while(|set| newest.day_number - set.day_number <= DAYS_IN_ESTIMATE)
                    .map(|set| set.weight_kg)
                    .collect();
                EstimatedOneRepMax {
                    exercise: newest.exercise.clone(),
                    weight_kg: round_estimate(latest.iter().sum::<f64>() / latest.len() as f64),
                    sets: latest.len(),
                    performed_on: newest.performed_on.clone(),
                }
            })
            .collect())
    }

    /// Deletes an exercise's 1RM. Returns whether it had one.
    pub fn delete_one_rep_max(&self, exercise: &str) -> rusqlite::Result<bool> {
        let deleted = self.connection().execute(
            "DELETE FROM one_rep_maxes WHERE lookup_name = ?1",
            [lookup_name(exercise)],
        )?;
        Ok(deleted > 0)
    }
}

fn read_one_rep_max(row: &Row<'_>) -> rusqlite::Result<OneRepMax> {
    Ok(OneRepMax {
        exercise: row.get(0)?,
        weight_kg: row.get(1)?,
        updated_at: row.get(2)?,
    })
}
