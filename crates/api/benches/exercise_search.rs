//! Measures how long exercise searches take as the list grows. Run it with
//! `cargo bench --bench exercise_search`.
//!
//! Each time is for a whole API request, without the network: finding the
//! exercises in a database file and writing them as JSON.

use std::error::Error;
use std::hint::black_box;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use rusqlite::{Connection, params};
use tower::ServiceExt;
use workout_api::Database;

/// How many exercises are added to the starting list.
const SIZES: [usize; 4] = [0, 1_000, 10_000, 100_000];

/// How often each search is timed.
const RUNS: usize = 300;

/// What someone could type, and why it is measured.
const SEARCHES: [(&str, &str); 11] = [
    ("", "nothing typed yet"),
    ("s", "one letter"),
    ("sq", "two letters"),
    ("squat", "a word in many names"),
    ("barbell", "the first word of many names"),
    ("paused close-grip dumbbell", "how a name starts"),
    ("squat paused", "two words in many names"),
    ("s p b", "three single letters"),
    ("jerk barbell deficit", "three words, few matches"),
    ("curl squat", "two common words, never together"),
    ("xylophone", "no match"),
];

const TEMPOS: [&str; 10] = [
    "Strict",
    "Paused",
    "Tempo",
    "Slow",
    "Explosive",
    "Banded",
    "Chain",
    "Deficit",
    "Elevated",
    "Partial",
];
const STANCES: [&str; 10] = [
    "",
    "Close-grip",
    "Wide-grip",
    "Single-leg",
    "Single-arm",
    "Seated",
    "Standing",
    "Kneeling",
    "Incline",
    "Decline",
];
const EQUIPMENT: [&str; 10] = [
    "Barbell",
    "Dumbbell",
    "Kettlebell",
    "Cable",
    "Machine",
    "Smith machine",
    "Trap bar",
    "Safety bar",
    "Landmine",
    "Sandbag",
];
const LIFTS: [&str; 10] = [
    "squat",
    "deadlift",
    "bench press",
    "row",
    "curl",
    "lunge",
    "snatch",
    "clean",
    "jerk",
    "raise",
];
const ENDINGS: [&str; 10] = [
    "",
    "from blocks",
    "from pins",
    "to a box",
    "with a twist",
    "with a hold",
    "from the floor",
    "from the hip",
    "against a wall",
    "behind the neck",
];

/// A file that is deleted when this is dropped.
struct TemporaryFile(PathBuf);

impl Drop for TemporaryFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let runtime = tokio::runtime::Runtime::new()?;
    let mut columns = Vec::new();
    for size in SIZES {
        let name = format!("workouts-bench-{}-{size}.db", std::process::id());
        let file = TemporaryFile(std::env::temp_dir().join(name));
        let database = Database::open(&file.0)?;
        add_exercises(&file.0, size)?;
        let app = workout_api::app(database);
        let mut times = Vec::new();
        for (text, _) in SEARCHES {
            times.push(runtime.block_on(time_search(&app, text))?);
        }
        columns.push(times);
    }

    println!("Median / 99th percentile in milliseconds, by exercises added to the list\n");
    print!("{:<30}{:<34}", "Search", "");
    for size in SIZES {
        print!("{size:>16}");
    }
    println!();
    for (row, (text, reason)) in SEARCHES.iter().enumerate() {
        print!("{:<30}{reason:<34}", format!("{text:?}"));
        for times in &columns {
            let (median, slow) = times[row];
            print!("{:>16}", format!("{:.2} / {:.2}", ms(median), ms(slow)));
        }
        println!();
    }
    Ok(())
}

fn ms(time: Duration) -> f64 {
    time.as_secs_f64() * 1000.0
}

/// Adds made-up variations, each in its own transaction as the app would, so
/// that the search index ends up in the same pieces.
fn add_exercises(path: &Path, count: usize) -> rusqlite::Result<()> {
    let connection = Connection::open(path)?;
    // Waiting for the disk would take minutes and doesn't change the result.
    connection.pragma_update(None, "synchronous", false)?;
    let mut add_exercise = connection.prepare(
        "INSERT INTO exercises (name, lookup_name, goal, min_reps, max_reps)
         VALUES (?1, ?2, 'bodybuilding', 8, 20)",
    )?;
    let mut add_muscles = connection.prepare(
        "INSERT INTO exercise_muscles (exercise_id, muscle, is_direct)
         VALUES (?1, 'quads', 1), (?1, 'glutes', 1), (?1, 'adductors', 0)",
    )?;
    for number in 0..count {
        let name = variation(number);
        add_exercise.execute(params![name, name.to_lowercase()])?;
        add_muscles.execute([connection.last_insert_rowid()])?;
    }
    Ok(())
}

/// Gives a different name for each number below 100,000, with the variations
/// spread evenly over the list.
fn variation(number: usize) -> String {
    // 100,000 and this have no common factor, so no two numbers meet.
    let mixed = number * 61_803 % 100_000;
    [
        TEMPOS[mixed / 10_000],
        STANCES[mixed / 1_000 % 10],
        EQUIPMENT[mixed / 100 % 10],
        LIFTS[mixed / 10 % 10],
        ENDINGS[mixed % 10],
    ]
    .into_iter()
    .filter(|part| !part.is_empty())
    .collect::<Vec<_>>()
    .join(" ")
}

/// Returns the median and the 99th percentile.
async fn time_search(app: &Router, text: &str) -> Result<(Duration, Duration), Box<dyn Error>> {
    let path = format!("/api/exercises?search={}", text.replace(' ', "+"));
    let mut times = Vec::with_capacity(RUNS);
    // The first tenth only warms up the caches.
    for run in 0..RUNS + RUNS / 10 {
        let request = Request::get(&path).body(Body::empty())?;
        let start = Instant::now();
        let response = app.clone().oneshot(request).await?;
        let status = response.status();
        black_box(response.into_body().collect().await?.to_bytes());
        if run >= RUNS / 10 {
            times.push(start.elapsed());
        }
        assert_eq!(status, StatusCode::OK, "{text:?}");
    }
    times.sort();
    Ok((times[RUNS / 2], times[RUNS * 99 / 100]))
}
