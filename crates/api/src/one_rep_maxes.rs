//! The 1RMs that users enter for their exercises, so that the percentages in a program
//! can be shown in kg. They aren't worked out from logs.

use std::fmt;

use rusqlite::{Row, params};
use serde::{Deserialize, Serialize};

use crate::database::{Database, MAX_NAME_LENGTH, clean_name, lookup_name};
use crate::logs::MAX_WEIGHT_KG;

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
