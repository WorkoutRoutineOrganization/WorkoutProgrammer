//! Sends random programs with exercises from the real list through the API. Their training
//! rules are checked in the core crate, with many more programs. This checks that nothing
//! is lost or changed on the way to the response, the database and the coverage.

#[path = "../../core/tests/random/mod.rs"]
mod random;

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use http_body_util::BodyExt;
use proptest::collection::vec;
use proptest::prelude::*;
use proptest::sample::subsequence;
use random::{Lift, config, week};
use serde_json::{Value, json};
use tower::ServiceExt;
use workout_api::Database;
use workout_core::{ProgramRequest, RequestError, generate_program};

/// Exercises with every goal. The last two aren't in the list.
const NAMES: [&str; 10] = [
    "Snatch",
    "Clean and jerk",
    "Snatch pull",
    "Push press",
    "Back squat",
    "Bench press",
    "Barbell curl",
    "Leg press",
    "Something new",
    "Something else",
];

fn request() -> impl Strategy<Value = ProgramRequest> {
    let known = Database::in_memory().unwrap().known_exercises(NAMES);
    let known = known.unwrap();
    assert_eq!(known.len(), NAMES.len() - 2);
    let lifts: Vec<Lift> = NAMES
        .into_iter()
        .map(|name| Lift {
            name: name.to_owned(),
            known: known.get(name).copied(),
        })
        .collect();
    subsequence(lifts, 1..=5)
        .prop_shuffle()
        .prop_flat_map(|lifts| random::request(lifts, vec(week(), 1..=3)))
}

#[tokio::main(flavor = "current_thread")]
async fn send(app: &Router, method: Method, path: &str, body: &Value) -> (StatusCode, Value) {
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let body = response.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&body).unwrap())
}

fn number(value: &Value) -> f64 {
    value.as_f64().unwrap()
}

fn list(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

const QUALITIES: [&str; 5] = [
    "max_strength",
    "max_power",
    "hypertrophy",
    "strength_endurance",
    "other",
];

/// Checks that the counted sets add up to the planned ones.
fn check_coverage(program: &Value, coverage: &Value) -> Result<(), TestCaseError> {
    let not_counted = list(&coverage["not_counted"]);
    let weeks = list(&program["weeks"]);
    prop_assert_eq!(weeks.len(), list(&coverage["weeks"]).len());
    for (week, covered) in weeks.iter().zip(list(&coverage["weeks"])) {
        let workouts = list(&week["workouts"]);
        let planned_sets: f64 = workouts
            .iter()
            .flat_map(|workout| list(&workout["exercises"]))
            .filter(|exercise| !not_counted.contains(&exercise["name"]))
            .map(|exercise| {
                let top_sets = if exercise["top_set"].is_null() {
                    0.0
                } else {
                    1.0
                };
                number(&exercise["sets"]) + top_sets
            })
            .sum();
        let total = &covered["total"];
        prop_assert_eq!(number(&total["sets"]), planned_sets);

        // Every set trains something, and none trains a quality twice.
        let qualities = QUALITIES.map(|quality| number(&total[quality]));
        prop_assert!(qualities.iter().sum::<f64>() >= planned_sets);
        prop_assert!(qualities.iter().all(|&sets| sets <= planned_sets));
        for muscle in covered["muscles"].as_object().unwrap().values() {
            prop_assert!(number(&muscle["sets"]) <= planned_sets);
            prop_assert!(
                QUALITIES
                    .iter()
                    .all(|&quality| number(&muscle[quality]) <= number(&muscle["sets"]))
            );
        }

        let planned_seconds: f64 = workouts
            .iter()
            .flat_map(|workout| list(&workout["mobility"]))
            .map(|drill| number(&drill["sets"]) * number(&drill["seconds_per_set"]))
            .sum();
        let positions = covered["mobility"]["positions"].as_object().unwrap();
        let minutes: f64 = positions.values().map(number).sum();
        prop_assert!((minutes * 60.0 - planned_seconds).abs() < 0.001);
    }
    Ok(())
}

proptest! {
    #![proptest_config(config(200))]

    #[test]
    fn a_program_survives_the_api_and_the_database(request in request()) {
        let database = Database::in_memory().unwrap();
        let names = request.exercises.iter().map(|plan| plan.name.as_str());
        let known = database.known_exercises(names).unwrap();
        let app = workout_api::app(database);
        let settings = serde_json::to_value(&request).unwrap();
        let new = json!({ "name": "Random", "settings": settings });

        let program = match generate_program(&request, &known) {
            Ok(program) => serde_json::to_value(&program).unwrap(),
            Err(error) => {
                prop_assert!(matches!(error, RequestError::BackoffTooHard { .. }), "{}", error);
                let refused = (
                    StatusCode::UNPROCESSABLE_ENTITY,
                    json!({ "error": error.to_string() }),
                );
                prop_assert_eq!(&send(&app, Method::POST, "/api/program", &settings), &refused);
                prop_assert_eq!(&send(&app, Method::POST, "/api/programs", &new), &refused);
                return Ok(());
            }
        };
        let created = send(&app, Method::POST, "/api/program", &settings);
        prop_assert_eq!(created, (StatusCode::OK, program.clone()));

        let (status, coverage) = send(&app, Method::POST, "/api/program/coverage", &settings);
        prop_assert_eq!(status, StatusCode::OK);
        check_coverage(&program, &coverage)?;

        let (status, saved) = send(&app, Method::POST, "/api/programs", &new);
        prop_assert_eq!(status, StatusCode::CREATED);
        let path = format!("/api/programs/{}", saved["id"]);
        let (status, opened) = send(&app, Method::GET, &path, &Value::Null);
        prop_assert_eq!(status, StatusCode::OK);
        prop_assert_eq!(&opened, &saved);
        prop_assert_eq!(&opened["program"], &program);

        // The settings can be used to make the same program again.
        let again = send(&app, Method::POST, "/api/program", &opened["settings"]);
        prop_assert_eq!(again, (StatusCode::OK, program));

        let (status, both) = send(&app, Method::GET, &format!("{path}/coverage"), &Value::Null);
        prop_assert_eq!(status, StatusCode::OK);
        prop_assert_eq!(&both["planned"], &coverage);
    }
}
