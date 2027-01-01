//! The SQLite file that holds the exercise list, the saved programs, the logged sets
//! and the 1RMs.

use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use rusqlite::Connection;
use serde::Serialize;

/// The changes that build the database, in order. A database's `user_version`
/// is the number of them it already has, so only add to the end.
const MIGRATIONS: [&str; 14] = [
    include_str!("../migrations/001_exercises.sql"),
    include_str!("../migrations/002_programs.sql"),
    include_str!("../migrations/003_goals.sql"),
    include_str!("../migrations/004_better_goals.sql"),
    include_str!("../migrations/005_top_set_logs.sql"),
    include_str!("../migrations/006_dropsets.sql"),
    include_str!("../migrations/007_regular_and_backoff_sets.sql"),
    include_str!("../migrations/008_one_rep_maxes.sql"),
    include_str!("../migrations/009_exercise_muscles.sql"),
    include_str!("../migrations/010_settings.sql"),
    include_str!("../migrations/011_program_blocks.sql"),
    include_str!("../migrations/012_cardio_logs.sql"),
    include_str!("../migrations/013_mobility_logs.sql"),
    include_str!("../migrations/014_one_rep_max_tests.sql"),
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
        // Deleting a program relies on this to keep its logged sets.
        connection.pragma_update(None, "foreign_keys", true)?;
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

pub(crate) fn to_json(value: &impl Serialize) -> rusqlite::Result<String> {
    serde_json::to_string(value)
        .map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))
}

pub(crate) fn invalid_column(
    column: usize,
    error: impl Into<Box<dyn std::error::Error + Send + Sync>>,
) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(column, rusqlite::types::Type::Text, error.into())
}

#[cfg(test)]
mod tests {
    use workout_core::Goal;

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

    #[test]
    fn a_database_with_the_old_goals_gets_the_new_ones() {
        let connection = Connection::open_in_memory().unwrap();
        connection.execute_batch(MIGRATIONS[0]).unwrap();
        connection.execute_batch(MIGRATIONS[1]).unwrap();
        connection
            .execute_batch(
                "INSERT INTO exercises (name, lookup_name, goal, min_reps, max_reps) VALUES
                     ('Old lift', 'old lift', 'olympic_lift', 1, 2),
                     ('Old pull', 'old pull', 'pull', 2, 4),
                     ('Old squat', 'old squat', 'strength', 3, 6),
                     ('Old curl', 'old curl', 'bodybuilding', 10, 15);
                 PRAGMA user_version = 2;",
            )
            .unwrap();

        let database = Database::prepare(connection).unwrap();

        let found: Vec<_> = database
            .search_exercises("old")
            .unwrap()
            .into_iter()
            .map(|e| (e.name, e.goal, e.rep_range.min(), e.rep_range.max()))
            .collect();
        assert_eq!(
            found,
            [
                ("Old curl".to_owned(), Goal::Bodybuilding, 10, 15),
                ("Old lift".to_owned(), Goal::Competition, 1, 2),
                ("Old pull".to_owned(), Goal::MaxPower, 2, 4),
                ("Old squat".to_owned(), Goal::GeneralStrength, 3, 6),
            ]
        );
    }

    #[test]
    fn older_logs_get_the_sets_their_program_planned() {
        let connection = Connection::open_in_memory().unwrap();
        for migration in &MIGRATIONS[..5] {
            connection.execute_batch(migration).unwrap();
        }
        connection
            .execute_batch(
                r#"INSERT INTO programs (id, name, lookup_name, settings, program) VALUES
                     (1, 'Base', 'base', '{}', '{"weeks": [{"workouts": []}, {"workouts": [
                         {"day": "monday", "exercises": [
                             {"name": "Bench press", "sets": 3, "top_set": null},
                             {"name": "Back squat", "sets": 6, "top_set": {"reps": 8}},
                             {"name": "Deadlift", "sets": 4, "top_set": {"reps": 5}}
                         ]}
                     ]}]}');
                 INSERT INTO top_set_logs
                     (program_id, week, day, exercise, lookup_name, performed_on, weight_kg, reps, rpe)
                 VALUES
                     (1, 2, 'monday', 'Back squat', 'back squat', '2026-12-26', 100, 8, 9),
                     (1, 2, 'monday', 'Deadlift', 'deadlift', '2026-12-26', 150, 5, 8),
                     (NULL, 2, 'monday', 'Back squat', 'back squat', '2026-12-01', 95, 8, 9);
                 PRAGMA user_version = 5;"#,
            )
            .unwrap();

        let database = Database::prepare(connection).unwrap();

        let planned = |exercise| -> Vec<_> {
            let logs = database.exercise_top_sets(exercise).unwrap();
            logs.iter()
                .map(|log| {
                    (
                        log.weight_kg,
                        log.planned_dropsets,
                        log.planned_backoff_sets,
                    )
                })
                .collect()
        };
        assert_eq!(
            planned("back squat"),
            [(100.0, Some(6), None), (95.0, None, None)]
        );
        assert_eq!(planned("deadlift"), [(150.0, None, Some(4))]);
    }

    #[test]
    fn counted_dropsets_survive_the_upgrade() {
        let connection = Connection::open_in_memory().unwrap();
        for migration in &MIGRATIONS[..6] {
            connection.execute_batch(migration).unwrap();
        }
        connection
            .execute_batch(
                "INSERT INTO top_set_logs
                     (week, day, exercise, lookup_name, performed_on, weight_kg, reps, rpe,
                      planned_dropsets, dropsets_done)
                 VALUES (1, 'monday', 'Back squat', 'back squat', '2026-12-26', 100, 8, 9, 5, 7);
                 PRAGMA user_version = 6;",
            )
            .unwrap();

        let database = Database::prepare(connection).unwrap();

        let logs = database.exercise_top_sets("back squat").unwrap();
        assert_eq!(logs.len(), 1);
        assert_eq!(
            (logs[0].weight_kg, logs[0].reps, logs[0].rpe),
            (100.0, 8, 9.0)
        );
        assert_eq!(logs[0].planned_dropsets, Some(5));
        assert_eq!(logs[0].dropsets_done, Some(7));
        assert_eq!(logs[0].backoff_sets_done, None);
    }
}
