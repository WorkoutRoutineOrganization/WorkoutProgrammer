//! Tested 1RMs, how close the estimates were to them, and the ratios between lifts.

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use workout_api::Database;

const TESTS: &str = "/api/one-rep-max-tests";

fn new_app() -> Router {
    workout_api::app(Database::in_memory().unwrap())
}

async fn send(app: &Router, method: Method, path: &str, body: Value) -> (StatusCode, Value) {
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap_or_default())
}

async fn test(app: &Router, exercise: &str, date: &str, weight_kg: f64) -> Value {
    let new = json!({ "exercise": exercise, "performed_on": date, "weight_kg": weight_kg });
    let (status, saved) = send(app, Method::PUT, TESTS, new).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    saved
}

async fn benchmarks(app: &Router) -> Value {
    let (status, body) = send(app, Method::GET, "/api/benchmarks", Value::Null).await;
    assert_eq!(status, StatusCode::OK);
    body
}

/// Logs a back squat single at RPE 10 for each date, so that the estimate of a set is
/// its weight.
async fn log_singles(app: &Router, singles: &[(&str, f64)]) {
    let weeks = vec![json!({ "intensity": "heavy", "volume": "low" }); singles.len()];
    let settings = json!({
        "weeks": weeks,
        "exercises": [
            { "name": "Back squat", "days": ["monday"], "top_sets": { "monday": { "reps": 1 } } },
        ],
    });
    let program = json!({ "name": "Singles", "settings": settings });
    let (status, saved) = send(app, Method::POST, "/api/programs", program).await;
    assert_eq!(status, StatusCode::CREATED, "{saved}");
    for (week, (date, weight)) in (1..).zip(singles) {
        let log = json!({
            "week": week, "day": "monday", "exercise": "Back squat",
            "performed_on": date, "weight_kg": weight, "reps": 1, "rpe": 10,
        });
        let path = format!("/api/programs/{}/top-sets", saved["id"]);
        let (status, log) = send(app, Method::PUT, &path, log).await;
        assert_eq!(status, StatusCode::OK, "{log}");
    }
}

#[tokio::test]
async fn nothing_is_compared_without_tests() {
    let body = benchmarks(&new_app()).await;
    assert_eq!(body["lifts"], json!([]));
    assert_eq!(body["accuracy"], Value::Null);
    let ratios = body["ratios"].as_array().unwrap();
    assert_eq!(ratios.len(), 4);
    assert!(ratios.iter().all(|ratio| ratio["percent"].is_null()));
}

#[tokio::test]
async fn tests_are_kept_by_lift_and_date() {
    let app = new_app();
    test(&app, "Back squat", "2026-12-01", 155.0).await;
    test(&app, " back  SQUAT ", "2026-06-01", 140.0).await;
    test(&app, "Snatch", "2026-12-01", 80.0).await;
    // The same day again is a correction.
    let corrected = test(&app, "Back squat", "2026-12-01", 157.5).await;

    let body = benchmarks(&app).await;
    let lifts = body["lifts"].as_array().unwrap();
    assert_eq!(lifts.len(), 2);
    assert_eq!(lifts[0]["exercise"], "Back squat");
    assert_eq!(lifts[0]["tests"].as_array().unwrap().len(), 2);
    assert_eq!(lifts[0]["tests"][0]["weight_kg"], 140.0);
    assert_eq!(lifts[0]["tests"][1]["weight_kg"], 157.5);
    assert_eq!(lifts[0]["tests"][1]["estimate"], Value::Null);
    assert_eq!(lifts[0]["accuracy"], Value::Null);
    // The 1RM for the plan is the user's choice.
    let (_, maxes) = send(&app, Method::GET, "/api/one-rep-maxes", Value::Null).await;
    assert_eq!(maxes, json!([]));

    let path = format!("{TESTS}/{}", corrected["id"]);
    let (status, _) = send(&app, Method::DELETE, &path, Value::Null).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, body) = send(&app, Method::DELETE, &path, Value::Null).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(body["error"].is_string());
    let body = benchmarks(&app).await;
    assert_eq!(body["lifts"][0]["tests"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn a_test_is_compared_with_the_top_sets_before_it() {
    let app = new_app();
    log_singles(
        &app,
        &[
            ("2026-09-01", 50.0), // more than 4 weeks before the newest
            ("2026-10-05", 92.0),
            ("2026-10-12", 95.0),
            ("2026-10-19", 98.0),
            ("2026-10-26", 100.0), // on the day of the test
            ("2026-11-02", 130.0), // after it
        ],
    )
    .await;
    test(&app, "Back squat", "2026-10-26", 100.0).await;

    let body = benchmarks(&app).await;
    let compared = &body["lifts"][0]["tests"][0];
    assert_eq!(
        compared["estimate"],
        json!({
            "exercise": "Back squat",
            "weight_kg": 95.0,
            "sets": 3,
            "performed_on": "2026-10-19",
        })
    );
    assert_eq!(compared["difference_percent"], -5.0);
}

#[tokio::test]
async fn an_old_top_set_is_not_compared() {
    let app = new_app();
    log_singles(&app, &[("2026-10-01", 100.0)]).await;
    test(&app, "Back squat", "2026-10-29", 100.0).await;
    test(&app, "Back squat", "2026-10-30", 100.0).await;

    let body = benchmarks(&app).await;
    let tests = &body["lifts"][0]["tests"];
    assert_eq!(tests[0]["difference_percent"], 0.0);
    assert_eq!(tests[1]["estimate"], Value::Null);
    assert_eq!(tests[1]["difference_percent"], Value::Null);
    assert_eq!(body["accuracy"]["tests"], 1);
}

#[tokio::test]
async fn errors_in_both_directions_do_not_hide_each_other() {
    let app = new_app();
    log_singles(&app, &[("2026-08-01", 110.0), ("2026-10-01", 96.0)]).await;
    test(&app, "Back squat", "2026-08-02", 100.0).await;
    test(&app, "Back squat", "2026-10-02", 100.0).await;

    let expected = json!({
        "tests": 2,
        "average_error_percent": 7.0,
        "average_difference_percent": 3.0,
    });
    let body = benchmarks(&app).await;
    assert_eq!(body["lifts"][0]["accuracy"], expected);
    assert_eq!(body["accuracy"], expected);
}

#[tokio::test]
async fn ratios_use_the_latest_test_of_each_lift() {
    let app = new_app();
    test(&app, "Snatch", "2026-06-01", 70.0).await;
    test(&app, "snatch", "2026-12-01", 80.0).await;
    test(&app, "Clean and jerk", "2026-11-21", 100.0).await;

    let body = benchmarks(&app).await;
    let ratio = &body["ratios"][0];
    assert_eq!(ratio["lift"], "Snatch");
    assert_eq!(ratio["compared_with"], "Clean and jerk");
    assert_eq!(ratio["percent"], 80.0);
    assert_eq!(ratio["days_apart"], 10);
    assert_eq!(ratio["lift_test"]["performed_on"], "2026-12-01");
    assert_eq!(ratio["reference"]["men_percent"], 80.0);
    // With only one of the lifts tested, it says which one is missing.
    let other = &body["ratios"][2];
    assert_eq!(other["percent"], Value::Null);
    assert_eq!(other["lift_test"]["weight_kg"], 100.0);
    assert_eq!(other["compared_with_test"], Value::Null);
}

#[tokio::test]
async fn explains_why_a_test_was_not_saved() {
    let app = new_app();
    for (exercise, date, weight) in [
        (" ", "2026-12-01", 100.0),
        ("Snatch", "2026-12-01", 0.0),
        ("Snatch", "2026-12-01", 1000.5),
        ("Snatch", "2026-02-30", 100.0),
        ("Snatch", "2999-01-01", 100.0),
    ] {
        let new = json!({ "exercise": exercise, "performed_on": date, "weight_kg": weight });
        let (status, body) = send(&app, Method::PUT, TESTS, new).await;
        assert_eq!(
            status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{exercise} {date}"
        );
        assert!(body["error"].is_string());
    }
    assert_eq!(benchmarks(&app).await["lifts"], json!([]));
}
