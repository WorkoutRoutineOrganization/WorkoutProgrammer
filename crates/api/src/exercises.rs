//! The exercise list, which starts with common exercises and which anyone using
//! the app can add to.

use std::collections::{BTreeSet, HashMap};
use std::fmt;

use rusqlite::{Connection, ErrorCode, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};
use workout_core::{
    Goal, InvalidRepRange, KnownExercise, MAX_CHOSEN_REPS, Muscle, Muscles, RepRange,
};

use crate::database::{
    Database, MAX_NAME_LENGTH, clean_name, invalid_column, lookup_name, to_json,
};

/// The most exercises a search returns.
pub const SEARCH_LIMIT: usize = 20;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Exercise {
    pub name: String,
    pub goal: Goal,
    pub rep_range: RepRange,
    #[serde(flatten)]
    pub muscles: Muscles,
}

/// An exercise to add. Without its own reps it gets the usual ones for its goal.
#[derive(Debug, Clone, Deserialize)]
pub struct NewExercise {
    pub name: String,
    pub goal: Goal,
    pub min_reps: Option<u8>,
    pub max_reps: Option<u8>,
    #[serde(flatten)]
    pub muscles: Muscles,
}

/// The muscles that an exercise in the list trains, replacing its earlier ones.
#[derive(Debug, Clone, Deserialize)]
pub struct NewMuscles {
    pub name: String,
    #[serde(flatten)]
    pub muscles: Muscles,
}

#[derive(Debug)]
pub enum AddError {
    BlankName,
    LongName,
    InvalidRepRange(InvalidRepRange),
    TooManyStrengthReps,
    AlreadyExists { name: String },
    RepeatedMuscle,
    NotInList,
    Database(rusqlite::Error),
}

impl fmt::Display for AddError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BlankName => write!(f, "The exercise needs a name."),
            Self::LongName => write!(f, "The name can have at most {MAX_NAME_LENGTH} characters."),
            Self::InvalidRepRange(error) => error.fmt(f),
            Self::TooManyStrengthReps => write!(
                f,
                "General strength exercises can have at most {MAX_CHOSEN_REPS} reps."
            ),
            Self::AlreadyExists { name } => write!(f, "{name} is already in the list."),
            Self::RepeatedMuscle => write!(f, "Give each muscle only once."),
            Self::NotInList => write!(f, "That exercise isn't in the list."),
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

const SELECT_EXERCISES: &str = "SELECT e.name, e.goal, e.min_reps, e.max_reps,
            (SELECT json_group_array(muscle) FROM exercise_muscles
             WHERE exercise_id = e.id AND is_direct),
            (SELECT json_group_array(muscle) FROM exercise_muscles
             WHERE exercise_id = e.id AND NOT is_direct)
     FROM exercises AS e";

impl Database {
    /// Finds up to [`SEARCH_LIMIT`] exercises where every word in `text` starts a
    /// word in the name. Names that start with the whole text come first. Empty
    /// text returns the start of the list.
    pub fn search_exercises(&self, text: &str) -> rusqlite::Result<Vec<Exercise>> {
        let connection = self.connection();
        let start = lookup_name(text);
        if start.is_empty() {
            return connection
                .prepare_cached(&format!("{SELECT_EXERCISES} ORDER BY e.id LIMIT ?1"))?
                .query_map([SEARCH_LIMIT as i64], read_exercise)?
                .collect();
        }

        // Neither query sorts or counts its matches, so a search that matches
        // most of the table can still stop at the limit.
        let end = format!("{start}{}", char::MAX);
        let mut found: Vec<Exercise> = connection
            .prepare_cached(&format!(
                "{SELECT_EXERCISES}
                 WHERE e.lookup_name >= ?1 AND e.lookup_name < ?2
                 ORDER BY e.lookup_name LIMIT ?3"
            ))?
            .query_map(params![start, end, SEARCH_LIMIT as i64], read_exercise)?
            .collect::<Result<_, _>>()?;

        let words = search_words(&start);
        if found.len() < SEARCH_LIMIT && !words.is_empty() {
            let containing: Vec<Exercise> = connection
                .prepare_cached(&format!(
                    "{SELECT_EXERCISES} JOIN exercise_search AS s ON s.rowid = e.id
                     WHERE exercise_search MATCH ?1
                     ORDER BY s.rowid LIMIT ?2"
                ))?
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

    /// Looks up the goal and suggested reps for each name. Unknown names are left out.
    pub fn known_exercises<'a>(
        &self,
        names: impl IntoIterator<Item = &'a str>,
    ) -> rusqlite::Result<HashMap<String, KnownExercise>> {
        let connection = self.connection();
        let mut statement = connection.prepare_cached(
            "SELECT goal, min_reps, max_reps FROM exercises WHERE lookup_name = ?1",
        )?;
        let mut known_exercises = HashMap::new();
        for name in names {
            let known = statement
                .query_row([lookup_name(name)], |row| {
                    Ok(KnownExercise {
                        goal: read_goal(row, 0)?,
                        rep_range: read_rep_range(row, 1)?,
                    })
                })
                .optional()?;
            if let Some(known) = known {
                known_exercises.insert(name.trim().to_owned(), known);
            }
        }
        Ok(known_exercises)
    }

    /// Finds the exercise with this name, if it is in the list.
    pub fn exercise(&self, name: &str) -> rusqlite::Result<Option<Exercise>> {
        self.connection()
            .prepare_cached(&format!("{SELECT_EXERCISES} WHERE e.lookup_name = ?1"))?
            .query_row([lookup_name(name)], read_exercise)
            .optional()
    }

    /// Replaces the muscles of an exercise in the list.
    pub fn set_muscles(&self, new: &NewMuscles) -> Result<Exercise, AddError> {
        check_muscles(&new.muscles)?;
        {
            let mut connection = self.connection();
            let transaction = connection.transaction()?;
            let id: i64 = transaction
                .query_row(
                    "SELECT id FROM exercises WHERE lookup_name = ?1",
                    [lookup_name(&new.name)],
                    |row| row.get(0),
                )
                .optional()?
                .ok_or(AddError::NotInList)?;
            transaction.execute("DELETE FROM exercise_muscles WHERE exercise_id = ?1", [id])?;
            insert_muscles(&transaction, id, &new.muscles)?;
            transaction.commit()?;
        }
        self.exercise(&new.name)?.ok_or(AddError::NotInList)
    }

    pub fn add_exercise(&self, new: &NewExercise) -> Result<Exercise, AddError> {
        let name = clean_name(&new.name);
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
        if new.goal == Goal::GeneralStrength && rep_range.max() > MAX_CHOSEN_REPS {
            return Err(AddError::TooManyStrengthReps);
        }
        check_muscles(&new.muscles)?;

        let mut connection = self.connection();
        let transaction = connection.transaction()?;
        let inserted = transaction.query_row(
            "INSERT INTO exercises (name, lookup_name, goal, min_reps, max_reps)
             VALUES (?1, ?2, ?3, ?4, ?5) RETURNING id",
            params![
                name,
                lookup_name(&name),
                new.goal.as_str(),
                rep_range.min(),
                rep_range.max()
            ],
            |row| row.get(0),
        );
        match inserted {
            Ok(id) => {
                insert_muscles(&transaction, id, &new.muscles)?;
                transaction.commit()?;
                Ok(Exercise {
                    name,
                    goal: new.goal,
                    rep_range,
                    muscles: new.muscles.clone(),
                })
            }
            Err(error) if error.sqlite_error_code() == Some(ErrorCode::ConstraintViolation) => {
                Err(AddError::AlreadyExists { name })
            }
            Err(error) => Err(error.into()),
        }
    }
}

fn check_muscles(muscles: &Muscles) -> Result<(), AddError> {
    let mut seen = BTreeSet::new();
    let mut all = muscles.direct.iter().chain(&muscles.indirect);
    if all.all(|muscle| seen.insert(muscle)) {
        Ok(())
    } else {
        Err(AddError::RepeatedMuscle)
    }
}

fn insert_muscles(connection: &Connection, id: i64, muscles: &Muscles) -> rusqlite::Result<()> {
    let mut statement = connection.prepare_cached(
        "INSERT INTO exercise_muscles (exercise_id, muscle, is_direct)
         SELECT ?1, value, ?3 FROM json_each(?2)",
    )?;
    for (muscles, is_direct) in [(&muscles.direct, true), (&muscles.indirect, false)] {
        statement.execute(params![id, to_json(muscles)?, is_direct])?;
    }
    Ok(())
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
    Ok(Exercise {
        name: row.get(0)?,
        goal: read_goal(row, 1)?,
        rep_range: read_rep_range(row, 2)?,
        muscles: Muscles {
            direct: read_muscles(row, 4)?,
            indirect: read_muscles(row, 5)?,
        },
    })
}

/// Reads a JSON list of muscles, in the order of [`Muscle::ALL`].
fn read_muscles(row: &Row<'_>, column: usize) -> rusqlite::Result<Vec<Muscle>> {
    let muscles: String = row.get(column)?;
    let mut muscles: Vec<Muscle> =
        serde_json::from_str(&muscles).map_err(|error| invalid_column(column, error))?;
    muscles.sort();
    Ok(muscles)
}

fn read_goal(row: &Row<'_>, column: usize) -> rusqlite::Result<Goal> {
    let goal: String = row.get(column)?;
    Goal::ALL
        .into_iter()
        .find(|known| known.as_str() == goal)
        .ok_or_else(|| invalid_column(column, format!("unknown goal {goal}")))
}

/// Reads a range from two columns, the lowest reps first.
fn read_rep_range(row: &Row<'_>, column: usize) -> rusqlite::Result<RepRange> {
    RepRange::new(row.get(column)?, row.get(column + 1)?)
        .map_err(|error| invalid_column(column, error))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    fn names(db: &Database, text: &str) -> Vec<String> {
        let found = db.search_exercises(text).unwrap();
        found.into_iter().map(|exercise| exercise.name).collect()
    }

    fn new_exercise(name: &str) -> NewExercise {
        NewExercise {
            name: name.to_owned(),
            goal: Goal::GeneralStrength,
            min_reps: None,
            max_reps: None,
            muscles: Muscles::default(),
        }
    }

    #[test]
    fn starting_list_uses_each_goals_reps() {
        let db = Database::in_memory().unwrap();
        let connection = db.connection();
        let exercises: Vec<Exercise> = connection
            .prepare(SELECT_EXERCISES)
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
    fn every_exercise_in_the_starting_list_has_muscles() {
        let db = Database::in_memory().unwrap();
        let connection = db.connection();
        let exercises: Vec<Exercise> = connection
            .prepare(SELECT_EXERCISES)
            .unwrap()
            .query_map([], read_exercise)
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        for exercise in exercises {
            assert!(!exercise.muscles.direct.is_empty(), "{exercise:?}");
            assert!(check_muscles(&exercise.muscles).is_ok(), "{exercise:?}");
        }
    }

    #[test]
    fn slow_pulls_are_for_strength_and_push_presses_for_power() {
        let db = Database::in_memory().unwrap();
        for (name, goal) in [
            ("Snatch deadlift", Goal::GeneralStrength),
            ("Clean deadlift", Goal::GeneralStrength),
            ("Push press", Goal::MaxPower),
            ("Snatch push press", Goal::MaxPower),
        ] {
            let found = db.search_exercises(name).unwrap();
            assert_eq!((found[0].name.as_str(), found[0].goal), (name, goal));
        }
    }

    #[test]
    fn search_puts_names_that_start_with_the_text_first() {
        let db = Database::in_memory().unwrap();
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
        let db = Database::in_memory().unwrap();
        assert_eq!(names(&db, "sn hang po"), ["Hang power snatch"]);
        assert_eq!(names(&db, "grip-close"), ["Close-grip bench press"]);
        assert!(names(&db, "natch").is_empty());
    }

    #[test]
    fn search_accepts_any_text() {
        let db = Database::in_memory().unwrap();
        db.add_exercise(&new_exercise("Développé couché")).unwrap();
        assert_eq!(names(&db, "couche"), ["Développé couché"]);
        assert_eq!(names(&db, "").len(), SEARCH_LIMIT);
        for text in ["\"", "*", "a AND", "NOT", "name:", "(", "%", "\0", "a\0b"] {
            db.search_exercises(text)
                .unwrap_or_else(|error| panic!("{text:?}: {error}"));
        }
    }

    /// Counts the steps SQLite takes. Unlike time, they are the same on every run.
    fn steps(db: &Database, work: impl FnOnce()) -> usize {
        let steps = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&steps);
        let count = move || {
            counter.fetch_add(1, Ordering::Relaxed);
            false
        };
        db.connection().progress_handler(1, Some(count)).unwrap();
        work();
        db.connection()
            .progress_handler(1, None::<fn() -> bool>)
            .unwrap();
        steps.load(Ordering::Relaxed)
    }

    /// The steps leave out the work inside the full-text index, which
    /// `benches/exercise_search.rs` times.
    #[test]
    fn a_longer_list_does_not_take_more_steps_to_search() {
        let with_added = |count: i64| {
            let db = Database::in_memory().unwrap();
            db.connection()
                .execute(
                    "WITH RECURSIVE numbers (n) AS
                         (SELECT 1 UNION ALL SELECT n + 1 FROM numbers WHERE n < ?1)
                     INSERT INTO exercises (name, lookup_name, goal, min_reps, max_reps)
                     SELECT 'Paused squat ' || n, 'paused squat ' || n, 'bodybuilding', 8, 20
                     FROM numbers",
                    [count],
                )
                .unwrap();
            db
        };
        let (short, long) = (with_added(100), with_added(5_000));
        for text in [
            "",
            "p",
            "paused squat",
            "squat",
            "squat paused",
            "xylophone",
        ] {
            let search = |db: &Database| {
                steps(db, || {
                    db.search_exercises(text).unwrap();
                })
            };
            let (few, many) = (search(&short), search(&long));
            assert!(few > 0, "{text:?}");
            assert!(many <= few * 3 / 2, "{text:?}: {few} steps became {many}");
        }
        let look_up = |db: &Database| {
            steps(db, || {
                let found = db.known_exercises(["Paused squat 50", "Unknown"]).unwrap();
                assert_eq!(found.len(), 1);
            })
        };
        let (few, many) = (look_up(&short), look_up(&long));
        assert!(few > 0);
        assert!(many <= few * 3 / 2, "{few} steps became {many}");
    }

    #[test]
    fn names_that_differ_only_in_case_or_spacing_are_the_same() {
        let db = Database::in_memory().unwrap();
        db.add_exercise(&new_exercise("Élévation  latérale"))
            .unwrap();
        assert!(matches!(
            db.add_exercise(&new_exercise(" élévation latérale ")),
            Err(AddError::AlreadyExists { .. })
        ));
    }

    #[test]
    fn added_exercises_are_kept_when_the_file_is_reopened() {
        let path = std::env::temp_dir().join(format!("workouts-test-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        Database::open(&path)
            .unwrap()
            .add_exercise(&new_exercise("Zercher squat"))
            .unwrap();
        let reopened = names(&Database::open(&path).unwrap(), "zercher");
        std::fs::remove_file(&path).unwrap();
        assert_eq!(reopened, ["Zercher squat"]);
    }
}
