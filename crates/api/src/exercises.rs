//! The exercise database: a SQLite file that starts with a list of common
//! exercises and that anyone using the app can add to.

use std::collections::HashMap;
use std::fmt;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use rusqlite::{Connection, ErrorCode, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};
use workout_core::{Goal, InvalidRepRange, RepRange};

const CREATE_EXERCISES: &str = include_str!("../migrations/001_exercises.sql");

/// The most exercises a search returns.
pub const SEARCH_LIMIT: usize = 20;

const MAX_NAME_LENGTH: usize = 100;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Exercise {
    pub name: String,
    pub goal: Goal,
    pub rep_range: RepRange,
}

/// An exercise to add. Without its own reps it gets the usual ones for its goal.
#[derive(Debug, Clone, Deserialize)]
pub struct NewExercise {
    pub name: String,
    pub goal: Goal,
    pub min_reps: Option<u8>,
    pub max_reps: Option<u8>,
}

#[derive(Debug)]
pub enum AddError {
    BlankName,
    LongName,
    InvalidRepRange(InvalidRepRange),
    AlreadyExists { name: String },
    Database(rusqlite::Error),
}

impl fmt::Display for AddError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BlankName => write!(f, "The exercise needs a name."),
            Self::LongName => write!(f, "The name can have at most {MAX_NAME_LENGTH} characters."),
            Self::InvalidRepRange(error) => error.fmt(f),
            Self::AlreadyExists { name } => write!(f, "{name} is already in the list."),
            Self::Database(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for AddError {}

impl From<rusqlite::Error> for AddError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Database(error)
    }
}

/// A handle to the database. Clones share one connection.
#[derive(Clone)]
pub struct ExerciseDb {
    connection: Arc<Mutex<Connection>>,
}

impl ExerciseDb {
    /// Opens the database file, creating it with the starting list if needed.
    pub fn open(path: impl AsRef<Path>) -> rusqlite::Result<Self> {
        Self::prepare(Connection::open(path)?)
    }

    /// Creates a database that is gone when it is dropped, for tests.
    pub fn in_memory() -> rusqlite::Result<Self> {
        Self::prepare(Connection::open_in_memory()?)
    }

    fn prepare(mut connection: Connection) -> rusqlite::Result<Self> {
        let transaction = connection.transaction()?;
        let version: i64 = transaction.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        if version < 1 {
            transaction.execute_batch(CREATE_EXERCISES)?;
            transaction.execute_batch("PRAGMA user_version = 1")?;
        }
        transaction.commit()?;
        Ok(Self {
            connection: Arc::new(Mutex::new(connection)),
        })
    }

    /// Finds up to [`SEARCH_LIMIT`] exercises where every word in `text` starts a
    /// word in the name. Names that start with the whole text come first. Empty
    /// text returns the start of the list.
    pub fn search(&self, text: &str) -> rusqlite::Result<Vec<Exercise>> {
        let connection = self.connection();
        let start = lookup_name(text);
        if start.is_empty() {
            return connection
                .prepare_cached(
                    "SELECT name, goal, min_reps, max_reps FROM exercises ORDER BY id LIMIT ?1",
                )?
                .query_map([SEARCH_LIMIT as i64], read_exercise)?
                .collect();
        }

        // Neither query sorts or counts its matches, so a search that matches
        // most of the table can still stop at the limit.
        let end = format!("{start}{}", char::MAX);
        let mut found: Vec<Exercise> = connection
            .prepare_cached(
                "SELECT name, goal, min_reps, max_reps FROM exercises
                 WHERE lookup_name >= ?1 AND lookup_name < ?2
                 ORDER BY lookup_name LIMIT ?3",
            )?
            .query_map(params![start, end, SEARCH_LIMIT as i64], read_exercise)?
            .collect::<Result<_, _>>()?;

        let words = search_words(&start);
        if found.len() < SEARCH_LIMIT && !words.is_empty() {
            let containing: Vec<Exercise> = connection
                .prepare_cached(
                    "SELECT e.name, e.goal, e.min_reps, e.max_reps
                     FROM exercise_search AS s JOIN exercises AS e ON e.id = s.rowid
                     WHERE exercise_search MATCH ?1
                     ORDER BY s.rowid LIMIT ?2",
                )?
                .query_map(params![words, SEARCH_LIMIT as i64], read_exercise)?
                .collect::<Result<_, _>>()?;
            for exercise in containing {
                if found.len() < SEARCH_LIMIT && !found.contains(&exercise) {
                    found.push(exercise);
                }
            }
        }
        Ok(found)
    }

    /// Looks up the suggested reps for each name. Unknown names are left out.
    pub fn rep_ranges<'a>(
        &self,
        names: impl IntoIterator<Item = &'a str>,
    ) -> rusqlite::Result<HashMap<String, RepRange>> {
        let connection = self.connection();
        let mut statement = connection
            .prepare_cached("SELECT min_reps, max_reps FROM exercises WHERE lookup_name = ?1")?;
        let mut rep_ranges = HashMap::new();
        for name in names {
            let rep_range = statement
                .query_row([lookup_name(name)], |row| read_rep_range(row, 0))
                .optional()?;
            if let Some(rep_range) = rep_range {
                rep_ranges.insert(name.trim().to_owned(), rep_range);
            }
        }
        Ok(rep_ranges)
    }

    pub fn add(&self, new: &NewExercise) -> Result<Exercise, AddError> {
        let name = new.name.split_whitespace().collect::<Vec<_>>().join(" ");
        if name.is_empty() {
            return Err(AddError::BlankName);
        }
        if name.chars().count() > MAX_NAME_LENGTH {
            return Err(AddError::LongName);
        }
        let usual = new.goal.rep_range();
        let rep_range = RepRange::new(
            new.min_reps.unwrap_or(usual.min()),
            new.max_reps.unwrap_or(usual.max()),
        )
        .map_err(AddError::InvalidRepRange)?;

        let inserted = self.connection().execute(
            "INSERT INTO exercises (name, lookup_name, goal, min_reps, max_reps)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                name,
                lookup_name(&name),
                new.goal.as_str(),
                rep_range.min(),
                rep_range.max()
            ],
        );
        match inserted {
            Ok(_) => Ok(Exercise {
                name,
                goal: new.goal,
                rep_range,
            }),
            Err(error) if error.sqlite_error_code() == Some(ErrorCode::ConstraintViolation) => {
                Err(AddError::AlreadyExists { name })
            }
            Err(error) => Err(error.into()),
        }
    }

    fn connection(&self) -> std::sync::MutexGuard<'_, Connection> {
        // A panic elsewhere can't leave SQLite half-changed, so carry on.
        self.connection
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

/// The form of a name used to compare it with others.
fn lookup_name(name: &str) -> String {
    name.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Turns text into a full-text query that matches the start of each word. Each
/// word is quoted, so that nothing in it is read as query syntax.
fn search_words(text: &str) -> String {
    text.split(|c: char| c.is_whitespace() || c.is_control() || c.is_ascii_punctuation())
        .filter(|word| word.chars().any(char::is_alphanumeric))
        .map(|word| format!("\"{word}\"*"))
        .collect::<Vec<_>>()
        .join(" ")
}

fn read_exercise(row: &Row<'_>) -> rusqlite::Result<Exercise> {
    let goal: String = row.get(1)?;
    Ok(Exercise {
        name: row.get(0)?,
        goal: Goal::ALL
            .into_iter()
            .find(|known| known.as_str() == goal)
            .ok_or_else(|| invalid_column(1, format!("unknown goal {goal}")))?,
        rep_range: read_rep_range(row, 2)?,
    })
}

/// Reads a range from two columns, the lowest reps first.
fn read_rep_range(row: &Row<'_>, column: usize) -> rusqlite::Result<RepRange> {
    RepRange::new(row.get(column)?, row.get(column + 1)?)
        .map_err(|error| invalid_column(column, error))
}

fn invalid_column(
    column: usize,
    error: impl Into<Box<dyn std::error::Error + Send + Sync>>,
) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(column, rusqlite::types::Type::Text, error.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(db: &ExerciseDb, text: &str) -> Vec<String> {
        let found = db.search(text).unwrap();
        found.into_iter().map(|exercise| exercise.name).collect()
    }

    fn new_exercise(name: &str) -> NewExercise {
        NewExercise {
            name: name.to_owned(),
            goal: Goal::Strength,
            min_reps: None,
            max_reps: None,
        }
    }

    #[test]
    fn starting_list_uses_each_goals_reps() {
        let db = ExerciseDb::in_memory().unwrap();
        let connection = db.connection();
        let exercises: Vec<Exercise> = connection
            .prepare("SELECT name, goal, min_reps, max_reps FROM exercises")
            .unwrap()
            .query_map([], read_exercise)
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        for goal in Goal::ALL {
            assert!(exercises.iter().any(|exercise| exercise.goal == goal));
        }
        for exercise in exercises {
            assert_eq!(
                exercise.rep_range,
                exercise.goal.rep_range(),
                "{exercise:?}"
            );
        }
    }

    #[test]
    fn search_puts_names_that_start_with_the_text_first() {
        let db = ExerciseDb::in_memory().unwrap();
        let found = names(&db, "SNATCH");
        assert_eq!(
            found[..5],
            [
                "Snatch",
                "Snatch balance",
                "Snatch deadlift",
                "Snatch high pull",
                "Snatch pull"
            ]
        );
        assert!(found.contains(&"Hang power snatch".to_owned()));
    }

    #[test]
    fn search_matches_the_start_of_words_in_any_order() {
        let db = ExerciseDb::in_memory().unwrap();
        assert_eq!(names(&db, "sn hang po"), ["Hang power snatch"]);
        assert_eq!(names(&db, "grip-close"), ["Close-grip bench press"]);
        assert!(names(&db, "natch").is_empty());
    }

    #[test]
    fn search_accepts_any_text() {
        let db = ExerciseDb::in_memory().unwrap();
        db.add(&new_exercise("Développé couché")).unwrap();
        assert_eq!(names(&db, "couche"), ["Développé couché"]);
        assert_eq!(names(&db, "").len(), SEARCH_LIMIT);
        for text in ["\"", "*", "a AND", "NOT", "name:", "(", "%", "\0", "a\0b"] {
            db.search(text)
                .unwrap_or_else(|error| panic!("{text:?}: {error}"));
        }
    }

    #[test]
    fn names_that_differ_only_in_case_or_spacing_are_the_same() {
        let db = ExerciseDb::in_memory().unwrap();
        db.add(&new_exercise("Élévation  latérale")).unwrap();
        assert!(matches!(
            db.add(&new_exercise(" élévation latérale ")),
            Err(AddError::AlreadyExists { .. })
        ));
    }

    #[test]
    fn added_exercises_are_kept_when_the_file_is_reopened() {
        let path = std::env::temp_dir().join(format!("workouts-test-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        ExerciseDb::open(&path)
            .unwrap()
            .add(&new_exercise("Zercher squat"))
            .unwrap();
        let reopened = names(&ExerciseDb::open(&path).unwrap(), "zercher");
        std::fs::remove_file(&path).unwrap();
        assert_eq!(reopened, ["Zercher squat"]);
    }
}
