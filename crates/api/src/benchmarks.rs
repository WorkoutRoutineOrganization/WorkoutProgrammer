//! The 1RMs that users tested, and what they are compared with: the estimates from the
//! top sets before each test, and the user's other lifts.

use rusqlite::{Row, params};
use serde::{Deserialize, Serialize};

use crate::database::{Database, lookup_name};
use crate::logs::{LogError, check_date};
use crate::one_rep_maxes::{
    DAYS_IN_ESTIMATE, EstimatedOneRepMax, OneRepMaxError, SetEstimate, average_latest,
    check_one_rep_max,
};

/// A tested 1RM to save. It replaces one of the same exercise on the same day.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewOneRepMaxTest {
    pub exercise: String,
    /// The date where the user is, such as `2026-12-24`.
    pub performed_on: String,
    pub weight_kg: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OneRepMaxTest {
    pub id: i64,
    pub exercise: String,
    pub performed_on: String,
    pub weight_kg: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Benchmarks {
    /// The exercises with a tested 1RM, by name.
    pub lifts: Vec<LiftBenchmark>,
    /// Over the tests of all lifts.
    pub accuracy: Option<Accuracy>,
    pub ratios: Vec<LiftRatio>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LiftBenchmark {
    pub exercise: String,
    /// Oldest first.
    pub tests: Vec<ComparedTest>,
    pub accuracy: Option<Accuracy>,
}

/// A tested 1RM next to what the app would have estimated the day before.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ComparedTest {
    #[serde(flatten)]
    pub test: OneRepMaxTest,
    /// `None` without a usable top set in the weeks before the test.
    pub estimate: Option<EstimatedOneRepMax>,
    /// How far the estimate is above the test, as a percentage of the test. Negative
    /// when the estimate was too low.
    pub difference_percent: Option<f64>,
}

/// How close the estimates were to the tests that have one.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Accuracy {
    pub tests: usize,
    /// How far off they were, whether too high or too low.
    pub average_error_percent: f64,
    /// The same with too high and too low cancelling out, so it shows whether they lean
    /// one way. Negative when they are too low.
    pub average_difference_percent: f64,
}

/// One lift as a percentage of another, from the latest test of each.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LiftRatio {
    pub lift: &'static str,
    pub compared_with: &'static str,
    /// `None` until both are tested.
    pub percent: Option<f64>,
    pub lift_test: Option<OneRepMaxTest>,
    pub compared_with_test: Option<OneRepMaxTest>,
    pub days_apart: Option<u32>,
    pub reference: RatioReference,
}

/// What a ratio was in a group of athletes. It describes them, and isn't a target.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct RatioReference {
    pub men_percent: f64,
    pub women_percent: f64,
    pub athletes: u32,
    pub group: &'static str,
    pub source: &'static str,
}

/// From the 13 lifters' average lifts in table 1, which doesn't give the ratios
/// themselves.
const fn spanish_team(men_percent: f64, women_percent: f64) -> RatioReference {
    RatioReference {
        men_percent,
        women_percent,
        athletes: 13,
        group: "Spanish national team weightlifters",
        source: "https://www.mdpi.com/2076-3417/14/9/3762",
    }
}

const RATIOS: [(&str, &str, RatioReference); 4] = [
    (
        "Snatch",
        "Clean and jerk",
        RatioReference {
            men_percent: 80.0,
            women_percent: 82.0,
            athletes: 2994,
            group: "top 10 lifters at World Championships and Olympic Games",
            source: "https://buleria.unileon.es/handle/10612/18730",
        },
    ),
    ("Front squat", "Back squat", spanish_team(91.0, 87.0)),
    ("Clean and jerk", "Front squat", spanish_team(89.0, 88.0)),
    ("Clean and jerk", "Back squat", spanish_team(81.0, 76.0)),
];

/// A test with what it takes to compare it.
struct TestRow {
    test: OneRepMaxTest,
    lookup_name: String,
    day_number: f64,
}

impl Database {
    /// Saves a tested 1RM. It doesn't change the 1RM that the plan's percentages use.
    pub fn log_one_rep_max_test(
        &self,
        new: &NewOneRepMaxTest,
    ) -> Result<OneRepMaxTest, OneRepMaxTestError> {
        let exercise = check_one_rep_max(&new.exercise, new.weight_kg)?;
        let connection = self.connection();
        check_date(&connection, &new.performed_on)?;
        Ok(connection.query_row(
            "INSERT INTO one_rep_max_tests (exercise, lookup_name, performed_on, weight_kg)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (lookup_name, performed_on) DO UPDATE SET
                 exercise = excluded.exercise,
                 weight_kg = excluded.weight_kg
             RETURNING id, exercise, performed_on, weight_kg",
            params![
                exercise,
                lookup_name(&exercise),
                new.performed_on,
                new.weight_kg
            ],
            read_test,
        )?)
    }

    /// Returns whether there was such a test.
    pub fn delete_one_rep_max_test(&self, id: i64) -> rusqlite::Result<bool> {
        let deleted = self
            .connection()
            .execute("DELETE FROM one_rep_max_tests WHERE id = ?1", [id])?;
        Ok(deleted > 0)
    }

    /// Compares every tested 1RM with its estimate, and the lifts with each other.
    ///
    /// The estimates are worked out again from the logs, so they always show how good
    /// the current calculation is.
    pub fn benchmarks(&self) -> rusqlite::Result<Benchmarks> {
        let sets = self.set_estimates()?;
        let tests = self.one_rep_max_tests()?;
        let lifts: Vec<LiftBenchmark> = tests
            .chunk_by(|a, b| a.lookup_name == b.lookup_name)
            .map(|tests| {
                let tests: Vec<ComparedTest> =
                    tests.iter().map(|test| compare(test, &sets)).collect();
                LiftBenchmark {
                    exercise: tests[tests.len() - 1].test.exercise.clone(),
                    accuracy: accuracy(&tests),
                    tests,
                }
            })
            .collect();
        let accuracy = accuracy(lifts.iter().flat_map(|lift| &lift.tests));
        let ratios = RATIOS
            .iter()
            .map(|&(lift, compared_with, reference)| {
                let latest = |name: &str| {
                    let name = lookup_name(name);
                    tests.iter().rfind(|test| test.lookup_name == name)
                };
                let (top, bottom) = (latest(lift), latest(compared_with));
                let both = top.zip(bottom);
                LiftRatio {
                    lift,
                    compared_with,
                    percent: both.map(|(top, bottom)| {
                        round(top.test.weight_kg / bottom.test.weight_kg * 100.0)
                    }),
                    lift_test: top.map(|row| row.test.clone()),
                    compared_with_test: bottom.map(|row| row.test.clone()),
                    days_apart: both
                        .map(|(top, bottom)| (top.day_number - bottom.day_number).abs() as u32),
                    reference,
                }
            })
            .collect();
        Ok(Benchmarks {
            lifts,
            accuracy,
            ratios,
        })
    }

    /// Every test by the exercise's name, oldest first.
    fn one_rep_max_tests(&self) -> rusqlite::Result<Vec<TestRow>> {
        self.connection()
            .prepare_cached(
                "SELECT id, exercise, performed_on, weight_kg, lookup_name,
                        julianday(performed_on)
                 FROM one_rep_max_tests ORDER BY lookup_name, performed_on",
            )?
            .query_map([], |row| {
                Ok(TestRow {
                    test: read_test(row)?,
                    lookup_name: row.get(4)?,
                    day_number: row.get(5)?,
                })
            })?
            .collect()
    }
}

/// Compares a test with the estimate from the sets before its day. Sets from the day
/// itself could be the test, which would make the estimate look better than it is.
fn compare(row: &TestRow, sets: &[SetEstimate]) -> ComparedTest {
    let before: Vec<&SetEstimate> = sets
        .iter()
        .filter(|set| set.lookup_name == row.lookup_name && set.day_number < row.day_number)
        .collect();
    // An old estimate says little about the strength on the day of the test.
    let estimate = average_latest(&before)
        .filter(|_| row.day_number - before[0].day_number <= DAYS_IN_ESTIMATE);
    let tested = row.test.weight_kg;
    ComparedTest {
        test: row.test.clone(),
        difference_percent: estimate
            .as_ref()
            .map(|estimate| round((estimate.weight_kg - tested) / tested * 100.0)),
        estimate,
    }
}

fn accuracy<'a>(tests: impl IntoIterator<Item = &'a ComparedTest>) -> Option<Accuracy> {
    let differences: Vec<f64> = tests
        .into_iter()
        .filter_map(|test| test.difference_percent)
        .collect();
    if differences.is_empty() {
        return None;
    }
    let count = differences.len() as f64;
    Some(Accuracy {
        tests: differences.len(),
        average_error_percent: round(differences.iter().map(|d| d.abs()).sum::<f64>() / count),
        average_difference_percent: round(differences.iter().sum::<f64>() / count),
    })
}

/// Rounds a percentage to one decimal. Adding 0 turns -0 into 0.
fn round(percent: f64) -> f64 {
    (percent * 10.0).round() / 10.0 + 0.0
}

fn read_test(row: &Row<'_>) -> rusqlite::Result<OneRepMaxTest> {
    Ok(OneRepMaxTest {
        id: row.get(0)?,
        exercise: row.get(1)?,
        performed_on: row.get(2)?,
        weight_kg: row.get(3)?,
    })
}

/// Why a tested 1RM wasn't saved.
#[derive(Debug)]
pub enum OneRepMaxTestError {
    OneRepMax(OneRepMaxError),
    /// The date is wrong.
    Log(LogError),
}

impl std::fmt::Display for OneRepMaxTestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::OneRepMax(error) => error.fmt(f),
            Self::Log(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for OneRepMaxTestError {}

impl From<OneRepMaxError> for OneRepMaxTestError {
    fn from(error: OneRepMaxError) -> Self {
        Self::OneRepMax(error)
    }
}

impl From<LogError> for OneRepMaxTestError {
    fn from(error: LogError) -> Self {
        Self::Log(error)
    }
}

impl From<rusqlite::Error> for OneRepMaxTestError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Log(error.into())
    }
}
