//! The SQLite file that holds the exercise list and the saved programs.

use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use rusqlite::Connection;

/// The changes that build the database, in order. A database's `user_version`
/// is the number of them it already has, so only add to the end.
const MIGRATIONS: [&str; 2] = [
    include_str!("../migrations/001_exercises.sql"),
    include_str!("../migrations/002_programs.sql"),
];

/// The most characters in the name of an exercise or a program.
pub(crate) const MAX_NAME_LENGTH: usize = 100;

/// A handle to the database. Clones share one connection.
#[derive(Clone)]
pub struct Database {
    connection: Arc<Mutex<Connection>>,
}

impl Database {
    /// Opens the database file. Creates it with the starting exercises if it
    /// doesn't exist, and adds what is missing if an older version made it.
    pub fn open(path: impl AsRef<Path>) -> rusqlite::Result<Self> {
        Self::prepare(Connection::open(path)?)
    }

    /// Creates a database that is gone when it is dropped, for tests.
    pub fn in_memory() -> rusqlite::Result<Self> {
        Self::prepare(Connection::open_in_memory()?)
    }

    fn prepare(mut connection: Connection) -> rusqlite::Result<Self> {
        let transaction = connection.transaction()?;
        let done: u32 = transaction.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        for (version, migration) in (1_u32..).zip(MIGRATIONS) {
            if version > done {
                transaction.execute_batch(migration)?;
                transaction.pragma_update(None, "user_version", version)?;
            }
        }
        transaction.commit()?;
        Ok(Self {
            connection: Arc::new(Mutex::new(connection)),
        })
    }

    pub(crate) fn connection(&self) -> MutexGuard<'_, Connection> {
        // A panic elsewhere can't leave SQLite half-changed, so carry on.
        self.connection
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

/// Removes extra spaces from a name.
pub(crate) fn clean_name(name: &str) -> String {
    name.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The form of a name used to compare it with others.
pub(crate) fn lookup_name(name: &str) -> String {
    clean_name(name).to_lowercase()
}

pub(crate) fn invalid_column(
    column: usize,
    error: impl Into<Box<dyn std::error::Error + Send + Sync>>,
) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(column, rusqlite::types::Type::Text, error.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_database_from_before_programs_keeps_its_exercises() {
        let connection = Connection::open_in_memory().unwrap();
        connection.execute_batch(MIGRATIONS[0]).unwrap();
        connection
            .execute_batch(
                "INSERT INTO exercises (name, lookup_name, goal, min_reps, max_reps)
                 VALUES ('Zercher squat', 'zercher squat', 'strength', 1, 12);
                 PRAGMA user_version = 1;",
            )
            .unwrap();

        let database = Database::prepare(connection).unwrap();

        assert_eq!(database.search_exercises("zercher").unwrap().len(), 1);
        assert!(database.programs().unwrap().is_empty());
    }
}
