//! Logged cardio sessions. They are separate from programs and from sets.

use std::fmt;

use rusqlite::{Row, params};
use serde::{Deserialize, Serialize};

use crate::database::{Database, MAX_NAME_LENGTH, clean_name, invalid_column};
use crate::logs::{LogError, check_date};

/// The longest session that can be logged, which is a whole day.
pub const MAX_MINUTES: u16 = 24 * 60;

/// The longest distance that can be logged. It only catches typing mistakes.
pub const MAX_DISTANCE_KM: f64 = 1000.0;

/// The heart rates that can be logged. They only catch typing mistakes.
const HEART_RATES: std::ops::RangeInclusive<u16> = 30..=250;

/// How hard a session was, going by whether the user could still talk.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Effort {
    /// Breathing faster, but still able to talk.
    Easy,
    /// Only able to say a few words at a time.
    Hard,
}

impl Effort {
    /// The name used in the API and the database.
    fn as_str(self) -> &'static str {
        match self {
            Self::Easy => "easy",
            Self::Hard => "hard",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CardioLog {
    pub id: i64,
    pub performed_on: String,
    pub activity: String,
    pub minutes: u16,
    pub effort: Effort,
    pub distance_km: Option<f64>,
    pub average_heart_rate: Option<u16>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewCardioLog {
    /// The date where the user is, such as `2026-12-24`.
    pub performed_on: String,
    pub activity: String,
    pub minutes: u16,
    pub effort: Effort,
    pub distance_km: Option<f64>,
    pub average_heart_rate: Option<u16>,
}

#[derive(Debug)]
pub enum CardioError {
    BlankActivity,
    LongActivity,
    InvalidMinutes,
    InvalidDistance,
    InvalidHeartRate,
    /// Something that can also be wrong with other logs, such as the date.
    Log(LogError),
}

impl fmt::Display for CardioError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BlankActivity => write!(f, "The session needs an activity."),
            Self::LongActivity => write!(
                f,
                "The activity can have at most {MAX_NAME_LENGTH} characters."
            ),
            Self::InvalidMinutes => write!(f, "Minutes must be from 1 to {MAX_MINUTES}."),
            Self::InvalidDistance => write!(
                f,
                "The distance must be more than 0 and at most {MAX_DISTANCE_KM} km."
            ),
            Self::InvalidHeartRate => write!(
                f,
                "The average heart rate must be from {} to {}.",
                HEART_RATES.start(),
                HEART_RATES.end()
            ),
            Self::Log(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for CardioError {}

impl From<LogError> for CardioError {
    fn from(error: LogError) -> Self {
        Self::Log(error)
    }
}

impl From<rusqlite::Error> for CardioError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Log(error.into())
    }
}

impl NewCardioLog {
    /// Checks everything but the date, and returns the activity without extra spaces.
    fn check(&self) -> Result<String, CardioError> {
        let activity = clean_name(&self.activity);
        if activity.is_empty() {
            return Err(CardioError::BlankActivity);
        }
        if activity.chars().count() > MAX_NAME_LENGTH {
            return Err(CardioError::LongActivity);
        }
        if !(1..=MAX_MINUTES).contains(&self.minutes) {
            return Err(CardioError::InvalidMinutes);
        }
        if self
            .distance_km
            .is_some_and(|distance| !(distance > 0.0 && distance <= MAX_DISTANCE_KM))
        {
            return Err(CardioError::InvalidDistance);
        }
        if self
            .average_heart_rate
            .is_some_and(|rate| !HEART_RATES.contains(&rate))
        {
            return Err(CardioError::InvalidHeartRate);
        }
        Ok(activity)
    }
}

const COLUMNS: &str =
    "id, performed_on, activity, minutes, effort, distance_km, average_heart_rate";

impl Database {
    /// All sessions, newest first.
    pub fn cardio_logs(&self) -> rusqlite::Result<Vec<CardioLog>> {
        self.connection()
            .prepare_cached(&format!(
                "SELECT {COLUMNS} FROM cardio_logs ORDER BY performed_on DESC, id DESC"
            ))?
            .query_map([], read_log)?
            .collect()
    }

    /// Adds a session. A day can have several, even equal ones.
    pub fn log_cardio(&self, new: &NewCardioLog) -> Result<CardioLog, CardioError> {
        let activity = new.check()?;
        let connection = self.connection();
        check_date(&connection, &new.performed_on)?;
        Ok(connection.query_row(
            &format!(
                "INSERT INTO cardio_logs
                     (performed_on, activity, minutes, effort, distance_km, average_heart_rate)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 RETURNING {COLUMNS}"
            ),
            params![
                new.performed_on,
                activity,
                new.minutes,
                new.effort.as_str(),
                new.distance_km,
                new.average_heart_rate,
            ],
            read_log,
        )?)
    }

    /// Returns whether there was such a session.
    pub fn delete_cardio_log(&self, id: i64) -> rusqlite::Result<bool> {
        let deleted = self
            .connection()
            .execute("DELETE FROM cardio_logs WHERE id = ?1", [id])?;
        Ok(deleted > 0)
    }
}

fn read_log(row: &Row<'_>) -> rusqlite::Result<CardioLog> {
    let effort: String = row.get(4)?;
    Ok(CardioLog {
        id: row.get(0)?,
        performed_on: row.get(1)?,
        activity: row.get(2)?,
        minutes: row.get(3)?,
        effort: match effort.as_str() {
            "easy" => Effort::Easy,
            "hard" => Effort::Hard,
            other => return Err(invalid_column(4, format!("unknown effort {other}"))),
        },
        distance_km: row.get(5)?,
        average_heart_rate: row.get(6)?,
    })
}
