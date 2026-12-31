//! Checks the volume of whole weeks for a few typical programs, with the exercises and
//! muscles in the starting list.
//!
//! The app doesn't limit how many exercises or days a program has. These tests therefore
//! show that sensible choices give a sensible week, not that every program is sensible.
//!
//! The limits here are typed in from the sources, and are not taken from the code
//! under test. When a test fails, either the training rules or the source no longer
//! fits, so don't change a limit only to make it pass.

use std::collections::BTreeMap;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use workout_api::Database;

/// For one lift in one week, Hristo Hristov calls an INOL of 3 to 4 brutal but good for a
/// limited time, and advises against more:
/// <https://www.elitefts.com/wp/wp-content/uploads/2022/03/Hristove-article.pdf>
const MOST_WEEKLY_INOL: f64 = 4.0;

/// The most weekly sets for a muscle with a clear benefit, in a review of seven studies of
/// trained men: <https://pmc.ncbi.nlm.nih.gov/articles/PMC8884877/>
const MOST_WEEKLY_SETS: f64 = 20.0;

/// The least weekly sets for a muscle that a review of time-efficient training advises:
/// <https://pmc.ncbi.nlm.nih.gov/articles/PMC8449772/>
const LEAST_WEEKLY_SETS: f64 = 4.0;

/// From about this many sets for a muscle in one workout, more have no detectable benefit.
/// Sets where it only assists count as half, as in the app:
/// <https://sportrxiv.org/index.php/server/preprint/view/537>
const MOST_SETS_IN_A_WORKOUT: f64 = 11.0;

/// Max is left out, because these weeks aren't meant to be planned by hand.
const INTENSITIES: [&str; 6] = [
    "heavy_plus",
    "heavy",
    "moderate_plus",
    "moderate",
    "light_plus",
    "light",
];

const VOLUMES: [&str; 3] = ["low", "medium", "high"];

/// The exercises of three typical programs.
fn programs() -> [(&'static str, Value); 3] {
    [
        ("weightlifting", weightlifting()),
        ("powerlifting", powerlifting()),
        ("bodybuilding", bodybuilding()),
    ]
}

/// Four days, with the competition lifts and squats twice a week.
fn weightlifting() -> Value {
    json!([
        { "name": "Snatch", "days": ["monday", "friday"], "top_sets": { "friday": {} } },
        { "name": "Clean and jerk", "days": ["tuesday", "saturday"], "top_sets": { "saturday": {} } },
        { "name": "Snatch pull", "days": ["tuesday"] },
        { "name": "Clean pull", "days": ["friday"] },
        { "name": "Back squat", "days": ["monday", "friday"], "top_sets": { "monday": {} } },
        { "name": "Front squat", "days": ["saturday"] },
        { "name": "Push press", "days": ["monday"] },
        { "name": "Strict press", "days": ["tuesday"] },
    ])
}

/// Three days that differ, with bench presses on all of them. Each lift has a volume top
/// set at most once a week.
fn powerlifting() -> Value {
    json!([
        {
            "name": "Back squat",
            "days": ["monday", "friday"],
            "top_sets": { "monday": { "reps": 8 }, "friday": { "reps": 1 } },
        },
        {
            "name": "Bench press",
            "days": ["monday", "wednesday", "friday"],
            "top_sets": { "monday": { "reps": 1 }, "wednesday": { "reps": 8 }, "friday": {} },
        },
        { "name": "Deadlift", "days": ["wednesday"], "top_sets": { "wednesday": { "reps": 3 } } },
        { "name": "Barbell row", "days": ["monday", "friday"] },
        { "name": "Lat pulldown", "days": ["wednesday"] },
        { "name": "Hanging leg raise", "days": ["friday"] },
    ])
}

/// Upper and lower body, twice a week each.
fn bodybuilding() -> Value {
    json!([
        { "name": "Dumbbell bench press", "days": ["monday", "thursday"] },
        { "name": "Cable fly", "days": ["monday"] },
        { "name": "Barbell row", "days": ["monday", "thursday"] },
        { "name": "Lat pulldown", "days": ["monday", "thursday"] },
        { "name": "Lateral raise", "days": ["monday", "thursday"] },
        { "name": "Barbell curl", "days": ["monday", "thursday"] },
        { "name": "Triceps pushdown", "days": ["monday", "thursday"] },
        { "name": "Leg press", "days": ["tuesday", "friday"] },
        { "name": "Leg extension", "days": ["tuesday", "friday"] },
        { "name": "Seated leg curl", "days": ["tuesday", "friday"] },
        { "name": "Romanian deadlift", "days": ["tuesday"] },
        { "name": "Hip thrust", "days": ["friday"] },
        { "name": "Standing calf raise", "days": ["tuesday", "friday"] },
        { "name": "Hanging leg raise", "days": ["tuesday", "friday"] },
    ])
}

/// Every intensity with low, medium and high volume, in that order.
fn all_weeks() -> Vec<Value> {
    INTENSITIES
        .into_iter()
        .flat_map(|intensity| {
            VOLUMES.map(|volume| json!({ "intensity": intensity, "volume": volume }))
        })
        .collect()
}

/// Sends the program with [`all_weeks`], and returns the weeks in the response.
async fn post_weeks(app: &Router, path: &str, exercises: &Value) -> Vec<Value> {
    let body = json!({ "weeks": all_weeks(), "exercises": exercises });
    let request = Request::post(path)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let mut body: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(status, StatusCode::OK, "{body}");
    // A misspelled exercise would otherwise have no muscles, and no limits.
    if let Some(not_counted) = body.get("not_counted") {
        assert_eq!(not_counted, &json!([]));
    }
    let Value::Array(weeks) = body["weeks"].take() else {
        panic!("{body}");
    };
    assert_eq!(weeks.len(), INTENSITIES.len() * VOLUMES.len());
    weeks
}

fn new_app() -> Router {
    workout_api::app(Database::in_memory().unwrap())
}

/// The planned exercises of all workouts in a week.
fn planned(week: &Value) -> impl Iterator<Item = &Value> {
    let workouts = week["workouts"].as_array().unwrap();
    workouts
        .iter()
        .flat_map(|workout| workout["exercises"].as_array().unwrap())
}

/// The sets that build muscle, for each muscle.
fn growth_sets(coverage: &Value) -> BTreeMap<&str, f64> {
    let muscles = coverage["muscles"].as_object().unwrap();
    muscles
        .iter()
        .map(|(muscle, sets)| (muscle.as_str(), sets["hypertrophy"].as_f64().unwrap()))
        .collect()
}

/// The INOL of each lift in a week. Sets without a percentage aren't counted.
fn weekly_inol(week: &Value) -> BTreeMap<&str, f64> {
    let mut totals = BTreeMap::new();
    for exercise in planned(week) {
        let total = totals
            .entry(exercise["name"].as_str().unwrap())
            .or_insert(0.0);
        for (work, sets) in [
            (&exercise["top_set"], Some(1.0)),
            (exercise, exercise["sets"].as_f64()),
        ] {
            let reps = work["reps"].as_f64();
            let percent = work["percent_of_one_rep_max"].as_f64();
            if let (Some(sets), Some(reps), Some(percent)) = (sets, reps, percent) {
                *total += sets * reps / (100.0 - percent);
            }
        }
    }
    totals
}

#[tokio::test]
async fn no_lift_is_too_much_for_one_week() {
    let app = new_app();
    for (name, exercises) in programs() {
        let weeks = post_weeks(&app, "/api/program", &exercises).await;
        for (week, settings) in weeks.iter().zip(all_weeks()) {
            for (lift, inol) in weekly_inol(week) {
                assert!(
                    inol <= MOST_WEEKLY_INOL,
                    "{name}, {settings}: {lift} has an INOL of {inol:.2}"
                );
            }
        }
    }
}

#[tokio::test]
async fn no_muscle_gets_more_sets_than_it_can_use() {
    let app = new_app();
    for (name, exercises) in programs() {
        let weeks = post_weeks(&app, "/api/program/coverage", &exercises).await;
        for (week, settings) in weeks.iter().zip(all_weeks()) {
            for (muscle, sets) in growth_sets(week) {
                assert!(
                    sets <= MOST_WEEKLY_SETS,
                    "{name}, {settings}: {sets} weekly sets for {muscle}"
                );
            }
        }

        for day in [
            "monday",
            "tuesday",
            "wednesday",
            "thursday",
            "friday",
            "saturday",
        ] {
            let exercises = only_on(day, &exercises);
            if exercises.is_empty() {
                continue;
            }
            let weeks = post_weeks(&app, "/api/program/coverage", &json!(exercises)).await;
            for (week, settings) in weeks.iter().zip(all_weeks()) {
                for (muscle, sets) in growth_sets(week) {
                    assert!(
                        sets <= MOST_SETS_IN_A_WORKOUT,
                        "{name}, {settings}: {sets} sets for {muscle} on {day}"
                    );
                }
            }
        }
    }
}

/// The exercises done on a day, without their other days.
fn only_on(day: &str, exercises: &Value) -> Vec<Value> {
    let exercises = exercises.as_array().unwrap().iter();
    exercises
        .filter(|exercise| exercise["days"].as_array().unwrap().contains(&json!(day)))
        .map(|exercise| {
            let mut exercise = exercise.clone();
            exercise["days"] = json!([day]);
            if let Some(Value::Object(top_sets)) = exercise.get_mut("top_sets") {
                top_sets.retain(|top_set_day, _| top_set_day == day);
            }
            exercise
        })
        .collect()
}

#[tokio::test]
async fn bodybuilding_gives_the_big_muscles_enough_sets() {
    let weeks = post_weeks(&new_app(), "/api/program/coverage", &bodybuilding()).await;
    for (week, settings) in weeks.iter().zip(all_weeks()) {
        let sets = growth_sets(week);
        for muscle in [
            "chest",
            "upper_back",
            "lats",
            "glutes",
            "quads",
            "hamstrings",
            "calves",
        ] {
            assert!(
                sets[muscle] >= LEAST_WEEKLY_SETS,
                "{settings}: {} weekly sets for {muscle}",
                sets[muscle]
            );
        }
    }
}

#[tokio::test]
async fn more_volume_means_more_reps_in_the_week() {
    let app = new_app();
    for (name, exercises) in programs() {
        let weeks = post_weeks(&app, "/api/program", &exercises).await;
        for (weeks, intensity) in weeks.chunks(VOLUMES.len()).zip(INTENSITIES) {
            let reps: Vec<u64> = weeks
                .iter()
                .map(|week| planned(week).map(least_reps).sum())
                .collect();
            assert!(
                reps.is_sorted_by(|a, b| a < b),
                "{name}, {intensity}: {reps:?} reps for {VOLUMES:?} volume"
            );
        }
    }
}

/// The reps of an exercise in one workout, with the fewest where they aren't exact.
fn least_reps(exercise: &Value) -> u64 {
    let reps = exercise["reps"]
        .as_u64()
        .or_else(|| exercise["flexible_reps"]["min"].as_u64())
        .unwrap();
    let top_set = exercise["top_set"]["reps"].as_u64().unwrap_or(0);
    exercise["sets"].as_u64().unwrap() * reps + top_set
}
