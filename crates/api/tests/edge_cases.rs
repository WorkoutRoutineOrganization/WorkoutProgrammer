//! Checks details that other tests ran but didn't notice when they were wrong. They were
//! found by planting small bugs with cargo-mutants.

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use workout_api::{Database, SEARCH_LIMIT};

fn new_app() -> Router {
    workout_api::app(Database::in_memory().unwrap())
}

async fn send(app: &Router, method: &str, path: &str, body: Value) -> (StatusCode, Value) {
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let body = response.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&body).unwrap_or_default())
}

/// Sends a request that should work, and returns the response.
async fn done(app: &Router, method: &str, path: &str, body: Value) -> Value {
    let (status, body) = send(app, method, path, body).await;
    assert!(status.is_success(), "{method} {path}: {status} {body}");
    body
}

async fn get(app: &Router, path: &str) -> Value {
    done(app, "GET", path, Value::Null).await
}

/// Sends a request that should be refused, and returns the explanation.
async fn refused(app: &Router, method: &str, path: &str, body: Value) -> String {
    let (status, body) = send(app, method, path, body).await;
    assert!(status.is_client_error(), "{method} {path}: {status} {body}");
    body["error"].as_str().unwrap().to_owned()
}

/// Saves a program and returns its path.
async fn save(app: &Router, settings: Value) -> String {
    let new = json!({ "name": "Test", "settings": settings });
    let saved = done(app, "POST", "/api/programs", new).await;
    format!("/api/programs/{}", saved["id"])
}

/// A program that repeats a week with squats on Monday and Friday.
fn repeated_week() -> Value {
    json!({
        "method": "emerging_strategies",
        "weeks": [{ "intensity": "heavy", "volume": "medium" }],
        "exercises": [{
            "name": "Back squat",
            "days": ["monday", "friday"],
            "top_sets": { "monday": { "reps": 1 }, "friday": { "reps": 1 } },
        }],
    })
}

async fn log_single(app: &Router, program: &str, week: usize, day: &str, weight_kg: f64) {
    let log = json!({
        "week": week, "day": day, "exercise": "Back squat", "performed_on": "2026-01-05",
        "weight_kg": weight_kg, "reps": 1, "rpe": 8,
    });
    done(app, "PUT", &format!("{program}/top-sets"), log).await;
}

async fn add_week(app: &Router, program: &str, after: usize, next: &str) -> Value {
    let new = json!({ "after_week": after, "next": next });
    done(app, "POST", &format!("{program}/weeks"), new).await
}

#[tokio::test]
async fn a_week_that_is_half_logged_does_not_decide_whether_a_lift_stalled() {
    let app = new_app();
    let program = save(&app, repeated_week()).await;
    for week in 1..=5 {
        if week > 1 {
            add_week(&app, &program, week - 1, "repeat").await;
        }
        log_single(&app, &program, week, "monday", 180.0).await;
        if week < 5 {
            log_single(&app, &program, week, "friday", 180.0).await;
        }
    }
    let state =
        async || get(&app, &format!("{program}/progress")).await["lifts"][0]["state"].clone();
    // Five weeks without progress are a stall, but the fifth isn't finished.
    assert_eq!(state().await, "too_early");
    log_single(&app, &program, 5, "friday", 180.0).await;
    assert_eq!(state().await, "stalled");
}

#[tokio::test]
async fn progress_counts_the_weeks_of_a_block_separately_from_its_easier_weeks() {
    let app = new_app();
    let program = save(&app, repeated_week()).await;
    add_week(&app, &program, 1, "repeat").await;
    add_week(&app, &program, 2, "repeat").await;
    let counts = async || {
        let progress = get(&app, &format!("{program}/progress")).await;
        (
            progress["block_weeks"].clone(),
            progress["easier_weeks"].clone(),
        )
    };
    assert_eq!(counts().await, (json!(3), json!(0)));
    add_week(&app, &program, 3, "easier_week").await;
    assert_eq!(counts().await, (json!(3), json!(1)));
}

#[tokio::test]
async fn a_lift_has_no_state_before_it_is_logged_in_a_new_block() {
    let app = new_app();
    let program = save(&app, repeated_week()).await;
    log_single(&app, &program, 1, "monday", 180.0).await;
    log_single(&app, &program, 1, "friday", 180.0).await;

    // The method can be left out, because the program already has it.
    let mut settings = repeated_week();
    settings.as_object_mut().unwrap().remove("method");
    let new = json!({ "after_week": 1, "next": "new_block", "settings": settings });
    let saved = done(&app, "POST", &format!("{program}/weeks"), new).await;
    assert_eq!(saved["settings"], repeated_week());

    let progress = get(&app, &format!("{program}/progress")).await;
    assert_eq!(progress["lifts"][0]["state"], Value::Null);
    assert_eq!(progress["lifts"][0]["weeks"][0]["block"], 1);
}

#[tokio::test]
async fn added_weeks_use_what_the_list_says_about_an_exercise() {
    let app = new_app();
    let program = save(&app, repeated_week()).await;
    let new = json!({ "after_week": 1, "next": "new_block", "settings": repeated_week() });
    done(&app, "POST", &format!("{program}/weeks"), new).await;
    let saved = add_week(&app, &program, 2, "easier_week").await;
    for week in 0..3 {
        let exercise = &saved["program"]["weeks"][week]["workouts"][0]["exercises"][0];
        assert_eq!(
            exercise["rep_range"],
            json!({ "min": 1, "max": 12 }),
            "week {week}"
        );
    }
}

/// The sets that count as done in the first week of a program with one exercise.
async fn total_done(app: &Router, program: &str) -> Value {
    get(app, &format!("{program}/coverage")).await["done"]["weeks"][0]["total"].clone()
}

#[tokio::test]
async fn coverage_goes_by_the_reps_and_rpe_that_were_logged() {
    let app = new_app();
    let program = save(
        &app,
        json!({
            "weeks": [{ "intensity": "heavy", "volume": "medium" }],
            "exercises": [
                { "name": "Back squat", "days": ["monday"], "top_sets": { "monday": { "reps": 5 } } },
            ],
        }),
    )
    .await;
    // Reps, RPE, and whether the set then trains max strength and hypertrophy.
    for (reps, rpe, strength, growth) in [
        (5, 8, 1.0, 1.0),
        (4, 8, 1.0, 0.0),
        (5, 4, 1.0, 0.0),
        (6, 8, 0.0, 1.0),
    ] {
        let log = json!({
            "week": 1, "day": "monday", "exercise": "Back squat", "performed_on": "2026-01-05",
            "weight_kg": 150, "reps": reps, "rpe": rpe,
        });
        done(&app, "PUT", &format!("{program}/top-sets"), log).await;
        let total = total_done(&app, &program).await;
        let trained = (&total["max_strength"], &total["hypertrophy"]);
        assert_eq!(
            trained,
            (&json!(strength), &json!(growth)),
            "{reps} at RPE {rpe}"
        );
    }
}

#[tokio::test]
async fn hard_regular_sets_count_for_building_muscle() {
    let app = new_app();
    let program = save(
        &app,
        json!({
            "weeks": [{ "intensity": "heavy", "volume": "medium" }],
            "exercises": [{ "name": "Lying leg curl", "days": ["monday"] }],
        }),
    )
    .await;
    for (rpe, growth) in [(9, 3.0), (5, 3.0), (4, 0.0)] {
        let log = json!({
            "week": 1, "day": "monday", "exercise": "Lying leg curl", "performed_on": "2026-01-05",
            "weight_kg": 30, "sets_done": 3, "reps": 10, "last_set_rpe": rpe,
        });
        done(&app, "PUT", &format!("{program}/regular-sets"), log).await;
        let total = total_done(&app, &program).await;
        assert_eq!(total["hypertrophy"], growth, "RPE {rpe}");
    }
}

#[tokio::test]
async fn exercises_that_only_assist_are_counted() {
    let app = new_app();
    for (name, muscles) in [("Suitcase carry", json!(["abs"])), ("Mystery", json!([]))] {
        let new = json!({ "name": name, "goal": "bodybuilding", "indirect_muscles": muscles });
        done(&app, "POST", "/api/exercises", new).await;
    }
    let program = json!({
        "weeks": [{ "intensity": "heavy", "volume": "low" }],
        "exercises": [
            { "name": "Suitcase carry", "days": ["monday"] },
            { "name": "Mystery", "days": ["monday"] },
        ],
    });
    let coverage = done(&app, "POST", "/api/program/coverage", program).await;
    assert_eq!(coverage["not_counted"], json!(["Mystery"]));
    assert_eq!(coverage["weeks"][0]["muscles"]["abs"]["sets"], 1.0);
}

#[tokio::test]
async fn names_can_have_exactly_a_hundred_characters() {
    let app = new_app();
    let program = json!({
        "weeks": [{ "intensity": "heavy", "volume": "low" }],
        "exercises": [{ "name": "Snatch", "days": ["monday"] }],
    });
    let request = |path: &str, name: String| match path {
        "/api/exercises" => ("POST", json!({ "name": name, "goal": "bodybuilding" })),
        "/api/programs" => ("POST", json!({ "name": name, "settings": program })),
        "/api/one-rep-maxes" => ("PUT", json!({ "exercise": name, "weight_kg": 100 })),
        _ => (
            "POST",
            json!({ "activity": name, "performed_on": "2026-01-05", "minutes": 30, "effort": "easy" }),
        ),
    };
    for path in [
        "/api/exercises",
        "/api/programs",
        "/api/one-rep-maxes",
        "/api/cardio",
    ] {
        let (method, body) = request(path, "é".repeat(100));
        done(&app, method, path, body).await;
        let (method, body) = request(path, "é".repeat(101));
        let error = refused(&app, method, path, body).await;
        assert!(error.contains("100 characters"), "{path}: {error}");
    }
}

/// The average of the latest three top sets, from the four weeks before the newest.
#[tokio::test]
async fn the_current_estimate_leaves_out_old_top_sets() {
    let app = new_app();
    let program = save(
        &app,
        json!({
            "weeks": vec![json!({ "intensity": "heavy", "volume": "medium" }); 4],
            "exercises": [{ "name": "Back squat", "days": ["monday"], "top_sets": { "monday": {} } }],
        }),
    )
    .await;
    // Singles at RPE 10, so each is its own estimate.
    let log = async |week, performed_on: &str, weight_kg| {
        let log = json!({
            "week": week, "day": "monday", "exercise": "Back squat",
            "performed_on": performed_on, "weight_kg": weight_kg, "reps": 1, "rpe": 10,
        });
        done(&app, "PUT", &format!("{program}/top-sets"), log).await;
        let estimates = get(&app, "/api/one-rep-maxes/estimates").await;
        (
            estimates[0]["weight_kg"].clone(),
            estimates[0]["sets"].clone(),
        )
    };
    assert_eq!(log(1, "2026-01-01", 100.0).await, (json!(100.0), json!(1)));
    assert_eq!(log(2, "2026-01-05", 110.0).await, (json!(105.0), json!(2)));
    assert_eq!(log(3, "2026-01-20", 120.0).await, (json!(110.0), json!(3)));
    // The first is too old now, and would be the fourth. The second is four weeks old.
    assert_eq!(log(4, "2026-02-02", 130.0).await, (json!(120.0), json!(3)));
    // One day more, and the second is too old as well.
    assert_eq!(log(4, "2026-02-03", 130.0).await, (json!(125.0), json!(2)));
}

#[tokio::test]
async fn a_search_never_finds_more_than_the_limit() {
    let app = new_app();
    // Names that start with the text come first, and then those that only contain it.
    for number in 1..=15 {
        for name in [
            format!("Zercher {number}"),
            format!("Front zercher {number}"),
        ] {
            let new = json!({ "name": name, "goal": "general_strength" });
            done(&app, "POST", "/api/exercises", new).await;
        }
    }
    let found = get(&app, "/api/exercises?search=zercher").await;
    let starts = |exercise: &&Value| exercise["name"].as_str().unwrap().starts_with("Zercher");
    let found = found.as_array().unwrap();
    assert_eq!(found.len(), SEARCH_LIMIT);
    assert!(found.iter().take_while(starts).count() >= 15);
}

#[tokio::test]
async fn refusals_say_what_is_wrong() {
    let app = new_app();
    let program = save(&app, repeated_week()).await;
    let weeks = format!("{program}/weeks");
    let stale = json!({ "after_week": 7, "next": "repeat" });
    let error = refused(&app, "POST", &weeks, stale).await;
    assert!(error.contains("have changed"), "{error}");

    let again = json!({ "name": "test", "settings": repeated_week() });
    let error = refused(&app, "POST", "/api/programs", again).await;
    assert!(error.contains("already a program called"), "{error}");

    let known = json!({ "name": "Snatch", "goal": "competition" });
    let error = refused(&app, "POST", "/api/exercises", known).await;
    assert!(error.contains("Snatch"), "{error}");
    let backwards = json!({ "name": "New", "goal": "max_power", "min_reps": 5, "max_reps": 3 });
    let error = refused(&app, "POST", "/api/exercises", backwards).await;
    assert!(error.contains("lowest first"), "{error}");

    // Whether a volume top set would work depends on the suggested reps.
    let long = json!({ "name": "Long", "goal": "bodybuilding", "min_reps": 13, "max_reps": 20 });
    done(&app, "POST", "/api/exercises", long).await;
    for (name, advice) in [
        ("Barbell curl", "Choose a volume topset of 8 to 12"),
        ("Long", "can't have a top set"),
    ] {
        let program = json!({
            "weeks": [{ "intensity": "heavy", "volume": "low" }],
            "exercises": [{ "name": name, "days": ["monday"], "top_sets": { "monday": {} } }],
        });
        let error = refused(&app, "POST", "/api/program", program).await;
        assert!(error.contains(advice), "{error}");
    }

    let program = json!({
        "weeks": [{ "intensity": "heavy", "volume": "low" }],
        "exercises": [{ "name": "Snatch", "days": ["monday"] }],
        "mobility": [{ "position": "deep_squat", "step": "assisted", "days": [] }],
    });
    let error = refused(&app, "POST", "/api/program", program).await;
    assert!(error.contains("deep squat mobility"), "{error}");
}

#[tokio::test]
async fn a_hundred_sets_can_be_logged_after_the_longest_heavy_top_set() {
    let app = new_app();
    for (reps, kind, other) in [
        (5, "backoff_sets_done", "dropsets_done"),
        (6, "dropsets_done", "backoff_sets_done"),
    ] {
        let new = json!({
            "name": format!("{reps} reps"),
            "settings": {
                "weeks": [{ "intensity": "heavy", "volume": "medium" }],
                "exercises": [
                    { "name": "Back squat", "days": ["monday"], "top_sets": { "monday": { "reps": reps } } },
                ],
            },
        });
        let id = done(&app, "POST", "/api/programs", new).await["id"].clone();
        let log = json!({
            "week": 1, "day": "monday", "exercise": "Back squat", "performed_on": "2026-01-05",
            "weight_kg": 150, "reps": reps, "rpe": 8,
        });
        let log = done(&app, "PUT", &format!("/api/programs/{id}/top-sets"), log).await;
        let path = format!("/api/top-sets/{}", log["id"]);
        let saved = done(&app, "PATCH", &path, json!({ kind: 100 })).await;
        assert_eq!(saved[kind], 100);
        refused(&app, "PATCH", &path, json!({ kind: 101 })).await;
        refused(&app, "PATCH", &path, json!({ other: 1 })).await;
    }
}
