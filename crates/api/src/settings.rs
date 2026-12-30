//! The choices that apply everywhere in the app.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::database::Database;

/// The steps between weights that can be chosen, in kg.
pub const WEIGHT_INCREMENTS_KG: [f64; 6] = [0.5, 1.0, 1.25, 2.0, 2.5, 5.0];

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Settings {
    /// The smallest step between two weights that the user can load. Apps round the
    /// weights they work out to it. Logged weights and 1RMs can be anything.
    pub weight_increment_kg: f64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SettingsChange {
    pub weight_increment_kg: f64,
}

#[derive(Debug)]
pub enum SettingsError {
    InvalidIncrement,
    Database(rusqlite::Error),
}

impl fmt::Display for SettingsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidIncrement => {
                let steps = WEIGHT_INCREMENTS_KG.map(|step| step.to_string()).join(", ");
                write!(f, "The smallest weight step must be one of {steps} kg.")
            }
            Self::Database(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for SettingsError {}

impl From<rusqlite::Error> for SettingsError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Database(error)
    }
}

impl Database {
    pub fn settings(&self) -> rusqlite::Result<Settings> {
        self.connection()
            .query_row("SELECT weight_increment_kg FROM settings", [], |row| {
                Ok(Settings {
                    weight_increment_kg: row.get(0)?,
                })
            })
    }

    pub fn change_settings(&self, change: &SettingsChange) -> Result<Settings, SettingsError> {
        if !WEIGHT_INCREMENTS_KG.contains(&change.weight_increment_kg) {
            return Err(SettingsError::InvalidIncrement);
        }
        self.connection().execute(
            "UPDATE settings SET weight_increment_kg = ?1",
            [change.weight_increment_kg],
        )?;
        Ok(self.settings()?)
    }
}
