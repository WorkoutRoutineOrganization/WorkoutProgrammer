use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use workout_api::Database;

fn new_app() -> Router {
    workout_api::app(Database::in_memory().unwrap())
}

async fn send(app: Router, request: Request<Body>) -> (StatusCode, Value) {
    let response = app.oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap()
    };
    (status, body)
}

async fn send_json(app: Router, method: Method, path: &str, body: Value) -> (StatusCode, Value) {
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    send(app, request).await
}

async fn post(app: Router, path: &str, body: Value) -> (StatusCode, Value) {
    send_json(app, Method::POST, path, body).await
}

async fn rename(app: Router, path: &str, name: &str) -> (StatusCode, Value) {
    send_json(app, Method::PATCH, path, json!({ "name": name })).await
}

async fn delete(app: Router, path: &str) -> (StatusCode, Value) {
    send(app, Request::delete(path).body(Body::empty()).unwrap()).await
}

/// Saves a small program and returns the response.
async fn save(app: Router, name: &str) -> Value {
    let settings = json!({
        "weeks": [{ "intensity": "max", "volume": "low" }],
        "exercises": [{ "name": "Snatch", "days": ["monday"] }],
    });
    let new = json!({ "name": name, "settings": settings });
    let (status, saved) = post(app, "/api/programs", new).await;
    assert_eq!(status, StatusCode::CREATED);
    saved
}

async fn get(app: Router, path: &str) -> (StatusCode, Value) {
    send(app, Request::get(path).body(Body::empty()).unwrap()).await
}

async fn post_program(body: Value) -> (StatusCode, Value) {
    post(new_app(), "/api/program", body).await
}

#[tokio::test]
async fn returns_each_week_in_order() {
    let (status, body) = post_program(json!({
        "weeks": [
            { "intensity": "heavy", "volume": "medium" },
            { "intensity": "light", "volume": "high" },
        ],
        "exercises": [{ "name": "Snatch", "days": ["monday"] }],
    }))
    .await;

    let week = |intensity: &str, volume: &str, sets: u8, reps: u8, percent: u8| {
        json!({
            "intensity": intensity,
            "volume": volume,
            "workouts": [{
                "day": "monday",
                "exercises": [{
                    "name": "Snatch",
                    "rep_range": { "min": 1, "max": 3 },
                    "top_set": null,
                    "sets": sets,
                    "reps": reps,
                    "flexible_reps": null,
                    "percent_of_one_rep_max": percent,
                }],
            }],
        })
    };
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body,
        json!({
            "weeks": [
                week("heavy", "medium", 5, 3, 84),
                week("light", "high", 6, 3, 65),
            ],
        })
    );
}

#[tokio::test]
async fn returns_top_sets_before_the_backoff_sets() {
    let (status, body) = post_program(json!({
        "weeks": [{ "intensity": "moderate", "volume": "low" }],
        "exercises": [{ "name": "Back squat", "days": ["monday"], "top_sets": { "monday": { "reps": 2 } } }],
    }))
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body["weeks"][0]["workouts"][0]["exercises"][0],
        json!({
            "name": "Back squat",
            "rep_range": { "min": 1, "max": 12 },
            "top_set": { "reps": 2, "rpe": 8, "percent_of_one_rep_max": 91, "backoff_drop_percent": 23 },
            "sets": 3,
            "reps": 3,
            "flexible_reps": null,
            "percent_of_one_rep_max": 70,
        })
    );
}

#[tokio::test]
async fn returns_volume_top_sets_before_the_dropsets() {
    let (status, body) = post_program(json!({
        "weeks": [{ "intensity": "moderate", "volume": "high" }],
        "exercises": [{ "name": "Back squat", "days": ["monday"], "top_sets": { "monday": { "reps": 8 } } }],
    }))
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body["weeks"][0]["workouts"][0]["exercises"][0],
        json!({
            "name": "Back squat",
            "rep_range": { "min": 1, "max": 12 },
            "top_set": { "reps": 8, "rpe": 9, "percent_of_one_rep_max": 80, "backoff_drop_percent": 0 },
            "sets": 6,
            "reps": 5,
            "flexible_reps": null,
            "percent_of_one_rep_max": 80,
        })
    );
}

#[tokio::test]
async fn refuses_top_set_reps_on_a_week() {
    let (status, body) = post_program(json!({
        "weeks": [{ "intensity": "heavy", "volume": "medium", "top_set_reps": 3 }],
        "exercises": [{ "name": "Back squat", "days": ["monday"] }],
    }))
    .await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body["error"].as_str().unwrap().contains("top_set_reps"));
}

#[tokio::test]
async fn refuses_one_top_set_for_all_days() {
    let (status, body) = post_program(json!({
        "weeks": [{ "intensity": "heavy", "volume": "medium" }],
        "exercises": [{ "name": "Back squat", "days": ["monday"], "top_set": true }],
    }))
    .await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body["error"].as_str().unwrap().contains("top_set"));
}

#[tokio::test]
async fn explains_what_is_missing() {
    let (status, body) = post_program(json!({
        "weeks": [{ "intensity": "heavy", "volume": "medium" }],
        "exercises": [{ "name": "Snatch", "days": [] }],
    }))
    .await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        body,
        json!({ "error": "Pick at least one day for Snatch." })
    );
}

#[tokio::test]
async fn returns_json_for_unknown_settings() {
    let (status, body) = post_program(json!({
        "weeks": [{ "intensity": "extreme", "volume": "medium" }],
        "exercises": [],
    }))
    .await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body["error"].as_str().unwrap().contains("extreme"));
}

#[tokio::test]
async fn an_added_exercise_can_be_found_and_used() {
    let app = new_app();
    let (status, body) = post(
        app.clone(),
        "/api/exercises",
        json!({ "name": "Zottman curl", "goal": "bodybuilding", "min_reps": 10 }),
    )
    .await;
    let zottman = json!({
        "name": "Zottman curl",
        "direct_muscles": [],
        "indirect_muscles": [],
        "goal": "bodybuilding",
        "rep_range": { "min": 10, "max": 20 },
    });
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(body, zottman);

    let (status, body) = get(app.clone(), "/api/exercises?search=curl%20zott").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!([zottman]));

    let (_, body) = post(
        app,
        "/api/program",
        json!({
            "weeks": [{ "intensity": "max", "volume": "low" }],
            "exercises": [{ "name": "zottman CURL", "days": ["monday"] }],
        }),
    )
    .await;
    assert_eq!(
        body["weeks"][0]["workouts"][0]["exercises"][0],
        json!({
            "name": "zottman CURL",
            "rep_range": { "min": 10, "max": 20 },
            "top_set": null,
            "sets": 2,
            "reps": null,
            "flexible_reps": { "min": 10, "max": 20 },
            "percent_of_one_rep_max": null,
        })
    );
}

#[tokio::test]
async fn explains_why_an_exercise_was_not_added() {
    let cases = [
        (
            json!({ "name": "SNATCH", "goal": "competition" }),
            StatusCode::CONFLICT,
        ),
        (
            json!({ "name": " ", "goal": "max_power" }),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (
            json!({ "name": "Curl 21s", "goal": "bodybuilding", "min_reps": 21 }),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (
            json!({ "name": "Long squat", "goal": "general_strength", "max_reps": 13 }),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (
            json!({ "name": "Curl", "goal": "beach" }),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
    ];
    for (exercise, expected) in cases {
        let (status, body) = post(new_app(), "/api/exercises", exercise).await;
        assert_eq!(status, expected, "{body}");
        assert!(body["error"].is_string());
    }
}

#[tokio::test]
async fn a_saved_program_can_be_listed_and_opened() {
    let app = new_app();
    let settings = json!({
        "weeks": [
            { "intensity": "heavy", "volume": "medium" },
            { "intensity": "light_plus", "volume": "low" },
        ],
        "exercises": [
            { "name": "Snatch", "days": ["monday", "friday"] },
            { "name": "Back squat", "days": ["monday", "friday"], "reps": 8, "top_sets": {
                "monday": { "reps": 4, "backoff_sets": 2, "backoff_reps": 6, "backoff_drop_percent": 10 },
                "friday": {},
            } },
        ],
    });
    let (_, program) = post(app.clone(), "/api/program", settings.clone()).await;

    let (status, saved) = post(
        app.clone(),
        "/api/programs",
        json!({ "name": " Spring  block ", "settings": settings }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(saved["name"], "Spring block");
    assert_eq!(saved["settings"], settings);
    assert_eq!(saved["program"], program);

    let (status, list) = get(app.clone(), "/api/programs").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        list,
        json!([{
            "id": saved["id"],
            "name": "Spring block",
            "created_at": saved["created_at"],
        }])
    );

    let (status, opened) = get(app, &format!("/api/programs/{}", saved["id"])).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(opened, saved);
}

#[tokio::test]
async fn a_saved_program_keeps_its_sets_and_reps() {
    let app = new_app();
    let settings = json!({
        "weeks": [{ "intensity": "light", "volume": "high" }],
        "exercises": [{ "name": "Zottman curl", "days": ["monday"] }],
    });
    let (_, saved) = post(
        app.clone(),
        "/api/programs",
        json!({ "name": "Arms", "settings": settings }),
    )
    .await;

    // The same settings give different work once the exercise is in the list.
    post(
        app.clone(),
        "/api/exercises",
        json!({ "name": "Zottman curl", "goal": "bodybuilding" }),
    )
    .await;
    let (_, program) = post(app.clone(), "/api/program", settings).await;
    assert_ne!(program, saved["program"]);

    let (_, opened) = get(app, &format!("/api/programs/{}", saved["id"])).await;
    assert_eq!(opened, saved);
}

#[tokio::test]
async fn explains_why_a_program_was_not_saved() {
    let app = new_app();
    let new = |name: &str, days: Value| {
        json!({
            "name": name,
            "settings": {
                "weeks": [{ "intensity": "max", "volume": "low" }],
                "exercises": [{ "name": "Snatch", "days": days }],
            },
        })
    };
    let (status, _) = post(app.clone(), "/api/programs", new("Peak", json!(["monday"]))).await;
    assert_eq!(status, StatusCode::CREATED);

    let cases = [
        (new("PEAK", json!(["monday"])), StatusCode::CONFLICT),
        (
            new(" ", json!(["monday"])),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (
            new(&"a".repeat(101), json!(["monday"])),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (new("No days", json!([])), StatusCode::UNPROCESSABLE_ENTITY),
    ];
    for (program, expected) in cases {
        let (status, body) = post(app.clone(), "/api/programs", program).await;
        assert_eq!(status, expected, "{body}");
        assert!(body["error"].is_string());
    }
    let (_, list) = get(app, "/api/programs").await;
    assert_eq!(list.as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn explains_that_a_program_does_not_exist() {
    for (path, expected) in [
        ("/api/programs/7", StatusCode::NOT_FOUND),
        ("/api/programs/seven", StatusCode::BAD_REQUEST),
    ] {
        let (status, body) = get(new_app(), path).await;
        assert_eq!(status, expected);
        assert!(body["error"].is_string());
    }
}

#[tokio::test]
async fn renaming_a_program_changes_only_its_name() {
    let app = new_app();
    let mut saved = save(app.clone(), "Peak").await;
    save(app.clone(), "Base").await;
    let path = format!("/api/programs/{}", saved["id"]);

    // A program can keep its name and change only the case.
    for name in ["PEAK", "Peak 2027"] {
        let (status, renamed) = rename(app.clone(), &path, name).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(renamed["name"], name);
    }
    for (name, expected) in [
        ("base", StatusCode::CONFLICT),
        (" ", StatusCode::UNPROCESSABLE_ENTITY),
    ] {
        let (status, body) = rename(app.clone(), &path, name).await;
        assert_eq!(status, expected);
        assert!(body["error"].is_string());
    }

    let (_, opened) = get(app.clone(), &path).await;
    saved["name"] = json!("Peak 2027");
    assert_eq!(opened, saved);
    // The old name is free again.
    save(app, "Peak").await;
}

#[tokio::test]
async fn a_deleted_program_is_gone_and_its_id_is_not_reused() {
    let app = new_app();
    let kept = save(app.clone(), "Base").await;
    let deleted = save(app.clone(), "Peak").await;
    let path = format!("/api/programs/{}", deleted["id"]);

    let (status, _) = delete(app.clone(), &path).await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let again = save(app.clone(), "Peak").await;
    assert_ne!(again["id"], deleted["id"]);
    for (status, body) in [
        get(app.clone(), &path).await,
        rename(app.clone(), &path, "Other").await,
        delete(app.clone(), &path).await,
    ] {
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert!(body["error"].is_string());
    }
    let (_, list) = get(app, "/api/programs").await;
    let ids: Vec<&Value> = list.as_array().unwrap().iter().map(|p| &p["id"]).collect();
    assert_eq!(ids, [&again["id"], &kept["id"]]);
}

/// Saves a one-week program with a heavy top set for back squats on Monday, and
/// returns the path of its logged top sets.
async fn save_with_top_set(app: Router, name: &str) -> String {
    save_with_top_set_reps(app, name, 1).await
}

/// Like [`save_with_top_set`], with a top set of `reps`.
async fn save_with_top_set_reps(app: Router, name: &str, reps: u8) -> String {
    let settings = json!({
        "weeks": [{ "intensity": "heavy", "volume": "medium" }],
        "exercises": [
            { "name": "Back squat", "days": ["monday"], "top_sets": { "monday": { "reps": reps } } },
            { "name": "Snatch", "days": ["monday"] },
        ],
    });
    let new = json!({ "name": name, "settings": settings });
    let (status, saved) = post(app, "/api/programs", new).await;
    assert_eq!(status, StatusCode::CREATED);
    format!("/api/programs/{}/top-sets", saved["id"])
}

/// A log of the top set from [`save_with_top_set`], with some fields replaced.
fn squat_log(changes: Value) -> Value {
    let mut log = json!({
        "week": 1,
        "day": "monday",
        "exercise": "Back squat",
        "performed_on": "2026-12-21",
        "weight_kg": 142.5,
        "reps": 1,
        "rpe": 8.5,
    });
    for (field, value) in changes.as_object().unwrap() {
        log[field] = value.clone();
    }
    log
}

#[tokio::test]
async fn a_logged_top_set_can_be_read_and_corrected() {
    let app = new_app();
    let path = save_with_top_set(app.clone(), "Peak").await;
    let (_, logs) = get(app.clone(), &path).await;
    assert_eq!(logs, json!([]));

    let (status, log) = send_json(app.clone(), Method::PUT, &path, squat_log(json!({}))).await;
    assert_eq!(status, StatusCode::OK);
    let mut expected = squat_log(json!({}));
    expected["id"] = log["id"].clone();
    expected["program_id"] = log["program_id"].clone();
    expected["program_name"] = json!("Peak");
    expected["estimated_one_rep_max_kg"] = json!(151.6);
    expected["dropset_reps"] = json!(1);
    expected["planned_dropsets"] = Value::Null;
    expected["dropsets_done"] = Value::Null;
    expected["planned_backoff_sets"] = json!(4);
    expected["backoff_sets_done"] = Value::Null;
    assert_eq!(log, expected);
    assert_eq!(get(app.clone(), &path).await.1, json!([log]));

    let correction = squat_log(json!({ "exercise": "back SQUAT", "weight_kg": 145.0, "reps": 2 }));
    let (_, corrected) = send_json(app.clone(), Method::PUT, &path, correction).await;
    assert_eq!(corrected["id"], log["id"]);
    assert_eq!(corrected["weight_kg"], 145.0);
    assert_eq!(get(app.clone(), &path).await.1, json!([corrected]));

    // A harder set leaves shorter dropsets.
    for (rpe, dropset_reps) in [(8.0, 8), (10.0, 6)] {
        let long = squat_log(json!({ "reps": 12, "rpe": rpe }));
        let (_, log) = send_json(app.clone(), Method::PUT, &path, long).await;
        assert_eq!(log["dropset_reps"], dropset_reps);
    }

    let log_path = format!("/api/top-sets/{}", log["id"]);
    let (status, _) = delete(app.clone(), &log_path).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, body) = delete(app.clone(), &log_path).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(body["error"].is_string());
    assert_eq!(get(app, &path).await.1, json!([]));
}

#[tokio::test]
async fn dropsets_can_be_counted_after_a_volume_top_set() {
    let app = new_app();
    let path = save_with_top_set_reps(app.clone(), "Base", 8).await;
    let top_set = squat_log(json!({ "weight_kg": 110.0, "reps": 8, "rpe": 9 }));
    let (_, log) = send_json(app.clone(), Method::PUT, &path, top_set).await;
    assert_eq!(log["planned_dropsets"], 5);
    assert_eq!(log["dropsets_done"], Value::Null);

    // Up past the plan, down again, and all the way to none.
    let log_path = format!("/api/top-sets/{}", log["id"]);
    for done in [1, 5, 9, 8, 0, 7] {
        let body = json!({ "dropsets_done": done });
        let (status, counted) = send_json(app.clone(), Method::PATCH, &log_path, body).await;
        assert_eq!(status, StatusCode::OK);
        let mut expected = log.clone();
        expected["dropsets_done"] = json!(done);
        assert_eq!(counted, expected);
        assert_eq!(get(app.clone(), &path).await.1, json!([counted]));
    }

    // Correcting the top set doesn't lose the count.
    let correction = squat_log(json!({ "weight_kg": 112.5, "reps": 8, "rpe": 9 }));
    let (_, corrected) = send_json(app.clone(), Method::PUT, &path, correction).await;
    assert_eq!(corrected["weight_kg"], 112.5);
    assert_eq!(corrected["dropsets_done"], 7);

    // Both numbers stay in the history without the program, and can be corrected.
    delete(app.clone(), path.strip_suffix("/top-sets").unwrap()).await;
    let body = json!({ "dropsets_done": 6 });
    let (status, _) = send_json(app.clone(), Method::PATCH, &log_path, body).await;
    assert_eq!(status, StatusCode::OK);
    let (_, logs) = get(app, "/api/top-sets?exercise=back%20squat").await;
    assert_eq!(logs[0]["program_id"], Value::Null);
    assert_eq!(logs[0]["planned_dropsets"], 5);
    assert_eq!(logs[0]["dropsets_done"], 6);
}

#[tokio::test]
async fn explains_why_sets_after_a_top_set_were_not_logged() {
    let app = new_app();
    let path = save_with_top_set_reps(app.clone(), "Base", 8).await;
    let (_, volume) = send_json(app.clone(), Method::PUT, &path, squat_log(json!({}))).await;
    let path = save_with_top_set(app.clone(), "Peak").await;
    let (_, heavy) = send_json(app.clone(), Method::PUT, &path, squat_log(json!({}))).await;

    let invalid = StatusCode::UNPROCESSABLE_ENTITY;
    for (id, body, expected) in [
        (&volume["id"], json!({ "dropsets_done": 101 }), invalid),
        (&volume["id"], json!({ "dropsets_done": -1 }), invalid),
        (&volume["id"], json!({ "dropsets_done": null }), invalid),
        (&volume["id"], json!({}), invalid),
        // Backoff sets aren't dropsets, and each top set has only one of them.
        (&heavy["id"], json!({ "dropsets_done": 4 }), invalid),
        (&volume["id"], json!({ "backoff_sets_done": 4 }), invalid),
        (&heavy["id"], json!({ "backoff_sets_done": 101 }), invalid),
        (
            &heavy["id"],
            json!({ "backoff_sets_done": 4, "dropsets_done": 4 }),
            invalid,
        ),
        (
            &json!(99),
            json!({ "dropsets_done": 4 }),
            StatusCode::NOT_FOUND,
        ),
    ] {
        let log_path = format!("/api/top-sets/{id}");
        let (status, error) = send_json(app.clone(), Method::PATCH, &log_path, body.clone()).await;
        assert_eq!(status, expected, "{body}: {error}");
        assert!(error["error"].is_string());
    }
    let (_, logs) = get(app, "/api/top-sets?exercise=back%20squat").await;
    for log in logs.as_array().unwrap() {
        assert_eq!(log["dropsets_done"], Value::Null);
        assert_eq!(log["backoff_sets_done"], Value::Null);
    }
}

#[tokio::test]
async fn backoff_sets_can_be_counted_after_a_heavy_top_set() {
    let app = new_app();
    let path = save_with_top_set(app.clone(), "Peak").await;
    let (_, log) = send_json(app.clone(), Method::PUT, &path, squat_log(json!({}))).await;
    assert_eq!(log["planned_backoff_sets"], 4);
    assert_eq!(log["planned_dropsets"], Value::Null);

    let log_path = format!("/api/top-sets/{}", log["id"]);
    for done in [4, 5, 0, 3] {
        let body = json!({ "backoff_sets_done": done });
        let (status, counted) = send_json(app.clone(), Method::PATCH, &log_path, body).await;
        assert_eq!(status, StatusCode::OK);
        let mut expected = log.clone();
        expected["backoff_sets_done"] = json!(done);
        assert_eq!(counted, expected);
        assert_eq!(get(app.clone(), &path).await.1, json!([counted]));
    }

    // Correcting the top set doesn't lose the count.
    let correction = squat_log(json!({ "weight_kg": 145.0 }));
    let (_, corrected) = send_json(app, Method::PUT, &path, correction).await;
    assert_eq!(corrected["weight_kg"], 145.0);
    assert_eq!(corrected["backoff_sets_done"], 3);
}

/// A log of the snatches from [`save_with_top_set`], with some fields replaced.
fn snatch_log(changes: Value) -> Value {
    let mut log = json!({
        "week": 1,
        "day": "monday",
        "exercise": "Snatch",
        "performed_on": "2026-12-21",
        "weight_kg": 80.0,
        "sets_done": 5,
        "reps": 3,
    });
    for (field, value) in changes.as_object().unwrap() {
        log[field] = value.clone();
    }
    log
}

/// Saves the program from [`save_with_top_set`] and returns the path of its logged
/// regular sets.
async fn save_with_regular_sets(app: Router, name: &str) -> String {
    let path = save_with_top_set(app, name).await;
    path.replace("/top-sets", "/regular-sets")
}

#[tokio::test]
async fn logged_regular_sets_can_be_read_and_corrected() {
    let app = new_app();
    let path = save_with_regular_sets(app.clone(), "Peak").await;
    assert_eq!(get(app.clone(), &path).await.1, json!([]));

    // The last set's reps and RPE are optional.
    let (status, log) = send_json(app.clone(), Method::PUT, &path, snatch_log(json!({}))).await;
    assert_eq!(status, StatusCode::OK);
    let mut expected = snatch_log(json!({}));
    expected["id"] = log["id"].clone();
    expected["program_id"] = log["program_id"].clone();
    expected["program_name"] = json!("Peak");
    expected["planned_sets"] = json!(5);
    expected["last_set_reps"] = Value::Null;
    expected["last_set_rpe"] = Value::Null;
    assert_eq!(log, expected);
    assert_eq!(get(app.clone(), &path).await.1, json!([log]));

    // Logging again replaces everything, so it can also take the optional parts away.
    for changes in [
        json!({ "exercise": "SNATCH", "sets_done": 6, "last_set_reps": 2, "last_set_rpe": 9.5 }),
        json!({ "sets_done": 4 }),
    ] {
        let correction = snatch_log(changes.clone());
        let (_, corrected) = send_json(app.clone(), Method::PUT, &path, correction).await;
        assert_eq!(corrected["id"], log["id"]);
        assert_eq!(corrected["planned_sets"], 5);
        assert_eq!(corrected["sets_done"], changes["sets_done"]);
        assert_eq!(corrected["last_set_reps"], changes["last_set_reps"]);
        assert_eq!(corrected["last_set_rpe"], changes["last_set_rpe"]);
        assert_eq!(get(app.clone(), &path).await.1, json!([corrected]));
    }

    let log_path = format!("/api/regular-sets/{}", log["id"]);
    let (status, _) = delete(app.clone(), &log_path).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, body) = delete(app.clone(), &log_path).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(body["error"].is_string());
    assert_eq!(get(app, &path).await.1, json!([]));
}

#[tokio::test]
async fn sets_without_exact_reps_or_added_weight_can_be_logged() {
    let app = new_app();
    let settings = json!({
        "weeks": [{ "intensity": "light", "volume": "medium" }],
        "exercises": [
            { "name": "Pull-up", "days": ["friday"] },
            // Light weeks have no top set, even for exercises that have one elsewhere.
            { "name": "Back squat", "days": ["friday"], "top_sets": { "friday": {} } },
        ],
    });
    let new = json!({ "name": "Base", "settings": settings });
    let (_, saved) = post(app.clone(), "/api/programs", new).await;
    let path = format!("/api/programs/{}/regular-sets", saved["id"]);

    for changes in [
        json!({ "exercise": "Pull-up", "weight_kg": 0, "sets_done": 3, "reps": 10, "last_set_reps": 7 }),
        json!({ "exercise": "Back squat", "sets_done": 6, "reps": 4 }),
    ] {
        let mut log = snatch_log(changes);
        log["day"] = json!("friday");
        let (status, body) = send_json(app.clone(), Method::PUT, &path, log).await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    let (_, logs) = get(app, &path).await;
    assert_eq!(logs[0]["weight_kg"], 0.0);
    assert_eq!(logs[0]["planned_sets"], 3);
    assert_eq!(logs[0]["last_set_reps"], 7);
    assert_eq!(logs[1]["planned_sets"], 6);
}

#[tokio::test]
async fn days_with_different_work_are_logged_separately() {
    let app = new_app();
    let settings = json!({
        "weeks": [{ "intensity": "moderate", "volume": "medium" }],
        "exercises": [{
            "name": "Back squat",
            "days": ["monday", "wednesday", "friday"],
            "top_sets": {
                "monday": { "reps": 8, "backoff_sets": 3 },
                "wednesday": { "reps": 1, "backoff_sets": 7 },
            },
        }],
    });
    let new = json!({ "name": "Undulating", "settings": settings });
    let (_, saved) = post(app.clone(), "/api/programs", new).await;
    let program = format!("/api/programs/{}", saved["id"]);
    let top_sets = format!("{program}/top-sets");
    let regular_sets = format!("{program}/regular-sets");

    // The chosen numbers are the planned ones, and each day counts its own kind.
    for (day, dropsets, backoff_sets, count) in [
        ("monday", json!(3), Value::Null, "dropsets_done"),
        ("wednesday", Value::Null, json!(7), "backoff_sets_done"),
    ] {
        let log = squat_log(json!({ "day": day }));
        let (status, log) = send_json(app.clone(), Method::PUT, &top_sets, log).await;
        assert_eq!(status, StatusCode::OK, "{log}");
        assert_eq!(log["planned_dropsets"], dropsets);
        assert_eq!(log["planned_backoff_sets"], backoff_sets);
        let path = format!("/api/top-sets/{}", log["id"]);
        let (status, log) = send_json(app.clone(), Method::PATCH, &path, json!({ count: 5 })).await;
        assert_eq!(status, StatusCode::OK, "{log}");
        assert_eq!(log[count], 5);
    }

    // Friday has no top set, so only its regular sets can be logged.
    for (day, top_set, regular) in [
        ("monday", StatusCode::OK, StatusCode::NOT_FOUND),
        ("wednesday", StatusCode::OK, StatusCode::NOT_FOUND),
        ("friday", StatusCode::NOT_FOUND, StatusCode::OK),
    ] {
        let log = squat_log(json!({ "day": day }));
        let (status, _) = send_json(app.clone(), Method::PUT, &top_sets, log).await;
        assert_eq!(status, top_set, "{day}");
        let log = snatch_log(json!({ "exercise": "Back squat", "day": day }));
        let (status, _) = send_json(app.clone(), Method::PUT, &regular_sets, log).await;
        assert_eq!(status, regular, "{day}");
    }
    let (_, logs) = get(app.clone(), &top_sets).await;
    assert_eq!(logs.as_array().unwrap().len(), 2);
    let (_, logs) = get(app, &regular_sets).await;
    assert_eq!(logs[0]["planned_sets"], 6);
}

#[tokio::test]
async fn an_exercises_regular_sets_outlive_their_programs() {
    let app = new_app();
    for (name, date) in [("Early", "2026-11-02"), ("Late", "2026-12-21")] {
        let path = save_with_regular_sets(app.clone(), name).await;
        let log = snatch_log(json!({ "performed_on": date }));
        send_json(app.clone(), Method::PUT, &path, log).await;
        let program = path.strip_suffix("/regular-sets").unwrap();
        let (status, _) = delete(app.clone(), program).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
    }
    let (status, logs) = get(app, "/api/regular-sets?exercise=SNATCH").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(logs.as_array().unwrap().len(), 2);
    for (log, date) in logs
        .as_array()
        .unwrap()
        .iter()
        .zip(["2026-12-21", "2026-11-02"])
    {
        assert_eq!(log["performed_on"], date);
        assert_eq!(log["program_id"], Value::Null);
        assert_eq!(log["program_name"], Value::Null);
        assert_eq!(log["planned_sets"], 5);
    }
}

#[tokio::test]
async fn explains_why_regular_sets_were_not_logged() {
    let app = new_app();
    let path = save_with_regular_sets(app.clone(), "Peak").await;
    let invalid = StatusCode::UNPROCESSABLE_ENTITY;
    let missing = StatusCode::NOT_FOUND;
    let cases = [
        (json!({ "weight_kg": -1 }), invalid),
        (json!({ "weight_kg": 1001 }), invalid),
        (json!({ "sets_done": 0 }), invalid),
        (json!({ "sets_done": 101 }), invalid),
        // The number of sets is never assumed to be the planned one.
        (json!({ "sets_done": null }), invalid),
        (json!({ "reps": 0 }), invalid),
        (json!({ "last_set_reps": 0 }), invalid),
        (json!({ "last_set_rpe": 8.3 }), invalid),
        (json!({ "performed_on": "2026-02-30" }), invalid),
        (json!({ "performed_on": "9999-12-21" }), invalid),
        (json!({ "week": 0 }), missing),
        (json!({ "week": 2 }), missing),
        (json!({ "day": "tuesday" }), missing),
        // This one is in the program, but with a top set.
        (json!({ "exercise": "Back squat" }), missing),
    ];
    for (changes, expected) in cases {
        let log = snatch_log(changes.clone());
        let (status, body) = send_json(app.clone(), Method::PUT, &path, log).await;
        assert_eq!(status, expected, "{changes}: {body}");
        assert!(body["error"].is_string());
    }
    let unknown = "/api/programs/99/regular-sets";
    let (status, _) = send_json(app.clone(), Method::PUT, unknown, snatch_log(json!({}))).await;
    assert_eq!(status, missing);
    assert_eq!(get(app, &path).await.1, json!([]));
}

#[tokio::test]
async fn an_exercises_top_sets_outlive_their_programs() {
    let app = new_app();
    let mut paths = Vec::new();
    for (name, date) in [
        ("Late", "2026-12-21"),
        ("Early", "2026-11-02"),
        ("Middle", "2026-12-01"),
    ] {
        let path = save_with_top_set(app.clone(), name).await;
        let log = squat_log(json!({ "performed_on": date }));
        let (status, _) = send_json(app.clone(), Method::PUT, &path, log).await;
        assert_eq!(status, StatusCode::OK);
        paths.push(path);
    }
    // Two deleted programs can have logs for the same week, day and exercise.
    for path in &paths[1..] {
        let (status, _) = delete(app.clone(), path.strip_suffix("/top-sets").unwrap()).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
    }
    let late = paths[0].strip_suffix("/top-sets").unwrap();
    rename(app.clone(), late, "Renamed").await;

    let (status, logs) = get(app.clone(), "/api/top-sets?exercise=back%20SQUAT").await;
    assert_eq!(status, StatusCode::OK);
    let found: Vec<_> = logs
        .as_array()
        .unwrap()
        .iter()
        .map(|log| (log["performed_on"].clone(), log["program_name"].clone()))
        .collect();
    assert_eq!(
        found,
        [
            (json!("2026-12-21"), json!("Renamed")),
            (json!("2026-12-01"), Value::Null),
            (json!("2026-11-02"), Value::Null),
        ]
    );
    let (_, names) = get(app, "/api/top-sets/exercises").await;
    assert_eq!(names, json!(["Back squat"]));
}

#[tokio::test]
async fn explains_why_a_top_set_was_not_logged() {
    let app = new_app();
    let path = save_with_top_set(app.clone(), "Peak").await;
    let invalid = StatusCode::UNPROCESSABLE_ENTITY;
    let missing = StatusCode::NOT_FOUND;
    let cases = [
        (json!({ "weight_kg": 0 }), invalid),
        (json!({ "weight_kg": 1425 }), invalid),
        (json!({ "reps": 0 }), invalid),
        (json!({ "rpe": 8.3 }), invalid),
        (json!({ "rpe": 10.5 }), invalid),
        (json!({ "rpe": null }), invalid),
        (json!({ "performed_on": "2026-02-30" }), invalid),
        (json!({ "performed_on": "yesterday" }), invalid),
        (json!({ "performed_on": "now" }), invalid),
        (json!({ "performed_on": "9999-12-21" }), invalid),
        (json!({ "week": 0 }), missing),
        (json!({ "week": 2 }), missing),
        (json!({ "day": "tuesday" }), missing),
        // This one is in the program, but without a top set.
        (json!({ "exercise": "Snatch" }), missing),
    ];
    for (changes, expected) in cases {
        let log = squat_log(changes.clone());
        let (status, body) = send_json(app.clone(), Method::PUT, &path, log).await;
        assert_eq!(status, expected, "{changes}: {body}");
        assert!(body["error"].is_string());
    }
    let unknown = "/api/programs/99/top-sets";
    let (status, _) = send_json(app.clone(), Method::PUT, unknown, squat_log(json!({}))).await;
    assert_eq!(status, missing);
    assert_eq!(get(app, &path).await.1, json!([]));
}

async fn set_one_rep_max(app: Router, exercise: &str, weight_kg: f64) -> (StatusCode, Value) {
    let new = json!({ "exercise": exercise, "weight_kg": weight_kg });
    send_json(app, Method::PUT, "/api/one-rep-maxes", new).await
}

#[tokio::test]
async fn a_one_rep_max_can_be_saved_replaced_and_deleted() {
    let path = "/api/one-rep-maxes";
    let app = new_app();
    assert_eq!(get(app.clone(), path).await, (StatusCode::OK, json!([])));

    let (status, saved) = set_one_rep_max(app.clone(), " back  Squat ", 150.0).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(saved["exercise"], "back Squat");
    assert_eq!(saved["weight_kg"], 150.0);
    assert!(saved["updated_at"].as_str().unwrap().ends_with('Z'));

    // Exercises don't have to be in the list, and names ignore case.
    set_one_rep_max(app.clone(), "Snatch / hang", 82.5).await;
    let (_, replaced) = set_one_rep_max(app.clone(), "Back squat", 155.0).await;
    let (_, maxes) = get(app.clone(), path).await;
    assert_eq!(maxes[0], replaced);
    assert_eq!(maxes[1]["exercise"], "Snatch / hang");
    assert_eq!(maxes.as_array().unwrap().len(), 2);

    let one = format!("{path}?exercise=BACK%20squat");
    for _ in 0..2 {
        let (status, _) = delete(app.clone(), &one).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
    }
    let (_, maxes) = get(app, path).await;
    assert_eq!(maxes.as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn explains_why_a_one_rep_max_was_not_saved() {
    let app = new_app();
    let long = "a".repeat(101);
    for (exercise, weight) in [
        (" ", 100.0),
        (&*long, 100.0),
        ("Snatch", 0.0),
        ("Snatch", -5.0),
        ("Snatch", 1000.5),
    ] {
        let (status, body) = set_one_rep_max(app.clone(), exercise, weight).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert!(body["error"].is_string());
    }
    assert_eq!(get(app, "/api/one-rep-maxes").await.1, json!([]));
}

#[tokio::test]
async fn shows_what_a_program_covers() {
    let (status, body) = post(
        new_app(),
        "/api/program/coverage",
        json!({
            "weeks": [
                { "intensity": "heavy", "volume": "low" },
                { "intensity": "moderate", "volume": "low" },
            ],
            "exercises": [
                { "name": "back squat", "days": ["monday"] },
                { "name": "Snatch", "days": ["monday"] },
                { "name": "Bench press", "days": ["friday"], "top_sets": { "friday": { "reps": 8 } } },
                { "name": "Lying leg curl", "days": ["friday"] },
                { "name": "Mystery lift", "days": ["friday"] },
            ],
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["not_counted"], json!(["Mystery lift"]));

    let heavy = &body["weeks"][0];
    let squats = heavy["muscles"]["adductors"]["max_strength"]
        .as_f64()
        .unwrap();
    assert!(squats > 0.0);
    // The snatches only add power, and their hamstrings only assist.
    let snatches = heavy["total"]["max_power"].as_f64().unwrap();
    assert_eq!(heavy["muscles"]["hamstrings"]["max_power"], snatches / 2.0);
    assert_eq!(heavy["muscles"]["hamstrings"]["hypertrophy"], 2.0);
    // A top set of 8 and 4 dropsets.
    assert_eq!(heavy["muscles"]["chest"]["hypertrophy"], 5.0);
    assert_eq!(heavy["muscles"]["triceps"]["hypertrophy"], 2.5);
    assert_eq!(heavy["muscles"]["calves"]["sets"], 0.0);

    let moderate = &body["weeks"][1];
    assert_eq!(moderate["muscles"]["adductors"]["max_strength"], 0.0);
    assert!(moderate["muscles"]["adductors"]["other"].as_f64().unwrap() > 0.0);
}

#[tokio::test]
async fn coverage_of_a_saved_program_counts_only_logged_sets_as_done() {
    let app = new_app();
    let settings = json!({
        "weeks": [{ "intensity": "heavy", "volume": "low" }, { "intensity": "heavy", "volume": "low" }],
        "exercises": [
            { "name": "Bench press", "days": ["monday"], "top_sets": { "monday": { "reps": 8 } } },
            { "name": "Lying leg curl", "days": ["monday"] },
        ],
    });
    let (_, saved) = post(
        app.clone(),
        "/api/programs",
        json!({ "name": "Base", "settings": settings }),
    )
    .await;
    let path = format!("/api/programs/{}", saved["id"]);

    let log = json!({
        "week": 1, "day": "monday", "exercise": "Bench press",
        "performed_on": "2026-01-05", "weight_kg": 80, "reps": 9, "rpe": 9,
    });
    let (_, log) = send_json(app.clone(), Method::PUT, &format!("{path}/top-sets"), log).await;
    let (_, before) = get(app.clone(), &format!("{path}/coverage")).await;
    assert_eq!(
        before["done"]["weeks"][0]["muscles"]["chest"]["hypertrophy"],
        1.0
    );

    send_json(
        app.clone(),
        Method::PATCH,
        &format!("/api/top-sets/{}", log["id"]),
        json!({ "dropsets_done": 3 }),
    )
    .await;
    // Sets with an RPE of 4 are too easy to count for building muscle.
    let log = json!({
        "week": 1, "day": "monday", "exercise": "Lying leg curl",
        "performed_on": "2026-01-05", "weight_kg": 30, "sets_done": 3, "reps": 10,
        "last_set_rpe": 4,
    });
    send_json(
        app.clone(),
        Method::PUT,
        &format!("{path}/regular-sets"),
        log,
    )
    .await;

    let (status, body) = get(app.clone(), &format!("{path}/coverage")).await;
    assert_eq!(status, StatusCode::OK);
    let done = &body["done"]["weeks"];
    assert_eq!(done[0]["muscles"]["chest"]["hypertrophy"], 4.0);
    assert_eq!(done[0]["muscles"]["hamstrings"]["hypertrophy"], 0.0);
    assert_eq!(done[0]["muscles"]["hamstrings"]["other"], 3.0);
    assert_eq!(done[1]["total"]["sets"], 0.0);
    assert_eq!(
        body["planned"]["weeks"][1]["muscles"]["chest"]["hypertrophy"],
        5.0
    );

    let (status, _) = get(app, "/api/programs/99/coverage").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn muscles_can_be_added_and_changed() {
    let app = new_app();
    let (status, added) = post(
        app.clone(),
        "/api/exercises",
        json!({ "name": "Zottman curl", "goal": "bodybuilding", "direct_muscles": ["biceps"] }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let (_, found) = get(app.clone(), "/api/exercises?search=zottman").await;
    assert_eq!(found[0], added);
    assert_eq!(added["direct_muscles"], json!(["biceps"]));

    let change = json!({
        "name": "zottman curl", "direct_muscles": ["triceps"], "indirect_muscles": ["biceps"],
    });
    let (status, _) = send_json(app.clone(), Method::PATCH, "/api/exercises", change).await;
    assert_eq!(status, StatusCode::OK);
    let (_, found) = get(app.clone(), "/api/exercises?search=zottman").await;
    assert_eq!(found[0]["direct_muscles"], json!(["triceps"]));
    assert_eq!(found[0]["indirect_muscles"], json!(["biceps"]));

    for (body, expected) in [
        (
            json!({ "name": "Nothing", "direct_muscles": ["abs"] }),
            StatusCode::NOT_FOUND,
        ),
        (
            json!({ "name": "Snatch", "direct_muscles": ["abs"], "indirect_muscles": ["abs"] }),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
    ] {
        let (status, _) = send_json(app.clone(), Method::PATCH, "/api/exercises", body).await;
        assert_eq!(status, expected);
    }
}

#[tokio::test]
async fn the_smallest_weight_step_can_be_chosen() {
    let path = "/api/settings";
    let app = new_app();
    let with = |step: Value| json!({ "weight_increment_kg": step });
    assert_eq!(
        get(app.clone(), path).await,
        (StatusCode::OK, with(json!(0.5)))
    );

    for step in [2.5, 1.25, 5.0] {
        let changed = send_json(app.clone(), Method::PATCH, path, with(json!(step))).await;
        assert_eq!(changed, (StatusCode::OK, with(json!(step))));
    }
    for step in [json!(0), json!(-2.5), json!(3), json!(null)] {
        let (status, body) = send_json(app.clone(), Method::PATCH, path, with(step)).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert!(body["error"].is_string());
    }
    assert_eq!(get(app, path).await.1, with(json!(5.0)));
}

/// Heavy squats on Monday and Friday, for a program that repeats its week.
fn emerging_settings() -> Value {
    json!({
        "method": "emerging_strategies",
        "weeks": [{ "intensity": "heavy", "volume": "medium" }],
        "exercises": [{
            "name": "Back squat",
            "days": ["monday", "friday"],
            "top_sets": { "monday": { "reps": 1 }, "friday": { "reps": 5 } },
        }],
    })
}

async fn save_emerging(app: Router, name: &str) -> String {
    let new = json!({ "name": name, "settings": emerging_settings() });
    let (status, saved) = post(app, "/api/programs", new).await;
    assert_eq!(status, StatusCode::CREATED, "{saved}");
    format!("/api/programs/{}", saved["id"])
}

async fn add_week(app: Router, program: &str, after: usize, next: &str) -> (StatusCode, Value) {
    let new = json!({ "after_week": after, "next": next });
    post(app, &format!("{program}/weeks"), new).await
}

/// Logs both top sets of a week, with weights that point to about this 1RM.
async fn log_week(app: Router, program: &str, week: usize, one_rep_max: f64) {
    for (day, reps, share) in [("monday", 1, 0.93), ("friday", 5, 0.84)] {
        let log = json!({
            "week": week, "day": day, "exercise": "Back squat", "performed_on": "2026-01-05",
            "weight_kg": one_rep_max * share, "reps": reps, "rpe": 8,
        });
        let path = format!("{program}/top-sets");
        let (status, body) = send_json(app.clone(), Method::PUT, &path, log).await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
}

async fn progress(app: Router, program: &str) -> Value {
    let (status, body) = get(app, &format!("{program}/progress")).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body
}

#[tokio::test]
async fn a_logged_top_set_estimates_the_one_rep_max() {
    let app = new_app();
    let program = save_emerging(app.clone(), "Squats").await;
    log_week(app.clone(), &program, 1, 200.0).await;

    let (_, logs) = get(app.clone(), &format!("{program}/top-sets")).await;
    let estimate = logs[0]["estimated_one_rep_max_kg"].as_f64().unwrap();
    assert!((estimate - 200.0).abs() < 1.5, "{estimate}");

    let (status, estimates) = get(app.clone(), "/api/one-rep-maxes/estimates").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(estimates[0]["exercise"], "Back squat");
    assert_eq!(estimates[0]["sets"], 2);
    // It doesn't replace the user's own.
    assert_eq!(get(app, "/api/one-rep-maxes").await.1, json!([]));
}

#[tokio::test]
async fn an_easy_top_set_gives_no_estimate() {
    let app = new_app();
    let path = save_with_top_set(app.clone(), "Easy").await;
    let (status, log) = send_json(
        app.clone(),
        Method::PUT,
        &path,
        squat_log(json!({ "rpe": 6 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{log}");
    assert_eq!(log["estimated_one_rep_max_kg"], Value::Null);
    assert_eq!(get(app, "/api/one-rep-maxes/estimates").await.1, json!([]));
}

#[tokio::test]
async fn a_week_is_repeated_until_the_lift_stalls() {
    let app = new_app();
    let program = save_emerging(app.clone(), "Squats").await;
    assert_eq!(
        progress(app.clone(), &program).await["suggestion"],
        "finish_week"
    );

    let maxes = [200.0, 204.0, 208.0, 208.0, 207.0, 206.0];
    let mut seen = Vec::new();
    for (week, max) in (1..).zip(maxes) {
        log_week(app.clone(), &program, week, max).await;
        seen.push(progress(app.clone(), &program).await["suggestion"].clone());
        if week < maxes.len() {
            let (status, saved) = add_week(app.clone(), &program, week, "repeat").await;
            assert_eq!(status, StatusCode::CREATED);
            let weeks = &saved["program"]["weeks"];
            assert_eq!(weeks[week], weeks[0]);
        }
    }
    assert_eq!(
        seen,
        [
            "repeat",
            "repeat",
            "repeat",
            "repeat",
            "repeat",
            "easier_week"
        ]
    );
    let last = progress(app.clone(), &program).await;
    assert_eq!(last["lifts"][0]["state"], "stalled");
    assert_eq!(last["lifts"][0]["weeks"].as_array().unwrap().len(), 6);

    // Two easier weeks suit a block of six.
    let (_, saved) = add_week(app.clone(), &program, 6, "easier_week").await;
    let easier = &saved["program"]["weeks"][6];
    assert_eq!(easier["block"], json!({ "number": 1, "phase": "easier" }));
    assert_eq!(
        easier["workouts"][0]["exercises"][0]["top_set"],
        Value::Null
    );
    let log = json!({
        "week": 7, "day": "friday", "exercise": "Back squat", "performed_on": "2026-01-05",
        "weight_kg": 120, "sets_done": 3, "reps": 3,
    });
    let path = format!("{program}/regular-sets");
    let (status, _) = send_json(app.clone(), Method::PUT, &path, log.clone()).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        progress(app.clone(), &program).await["suggestion"],
        "easier_week"
    );

    add_week(app.clone(), &program, 7, "easier_week").await;
    let mut log = log;
    log["week"] = json!(8);
    send_json(app.clone(), Method::PUT, &path, log).await;
    assert_eq!(
        progress(app.clone(), &program).await["suggestion"],
        "new_block"
    );

    let (status, body) = add_week(app.clone(), &program, 8, "repeat").await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");

    let mut settings = emerging_settings();
    settings["weeks"][0]["volume"] = json!("high");
    let new = json!({ "after_week": 8, "next": "new_block", "settings": settings });
    let (status, saved) = post(app.clone(), &format!("{program}/weeks"), new).await;
    assert_eq!(status, StatusCode::CREATED, "{saved}");
    assert_eq!(saved["settings"], settings);
    assert_eq!(
        saved["program"]["weeks"][8]["block"],
        json!({ "number": 2, "phase": "development" })
    );

    // Only the new block counts for whether the lift stalled.
    log_week(app.clone(), &program, 9, 206.0).await;
    let now = progress(app, &program).await;
    assert_eq!(now["lifts"][0]["state"], "too_early");
    assert_eq!(now["suggestion"], "repeat");
    assert_eq!(now["lifts"][0]["weeks"][6]["block"], 2);
}

#[tokio::test]
async fn a_week_added_by_mistake_can_be_removed() {
    let app = new_app();
    let program = save_emerging(app.clone(), "Squats").await;
    let (status, _) = delete(app.clone(), &format!("{program}/weeks/1")).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    let mut settings = emerging_settings();
    settings["weeks"][0]["volume"] = json!("low");
    let new = json!({ "after_week": 1, "next": "new_block", "settings": settings });
    post(app.clone(), &format!("{program}/weeks"), new).await;

    let (status, saved) = delete(app.clone(), &format!("{program}/weeks/2")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(saved["program"]["weeks"].as_array().unwrap().len(), 1);
    assert_eq!(saved["settings"], emerging_settings());

    add_week(app.clone(), &program, 1, "repeat").await;
    log_week(app.clone(), &program, 2, 200.0).await;
    let (status, _) = delete(app.clone(), &format!("{program}/weeks/1")).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, _) = delete(app.clone(), &format!("{program}/weeks/2")).await;
    assert_eq!(status, StatusCode::CONFLICT);

    // A program with later blocks can still be deleted.
    let new = json!({ "after_week": 2, "next": "new_block", "settings": settings });
    post(app.clone(), &format!("{program}/weeks"), new).await;
    assert_eq!(delete(app, &program).await.0, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn explains_why_a_week_was_not_added() {
    let app = new_app();
    let program = save_emerging(app.clone(), "Squats").await;
    assert_eq!(
        add_week(app.clone(), &program, 1, "repeat").await.0,
        StatusCode::CREATED
    );
    // The same request again, such as after a double tap.
    let (status, body) = add_week(app.clone(), &program, 1, "repeat").await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");

    let mut light = emerging_settings();
    light["weeks"][0]["intensity"] = json!("light");
    let new = json!({ "after_week": 2, "next": "new_block", "settings": light });
    let (status, _) = post(app.clone(), &format!("{program}/weeks"), new).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    let planned = save(app.clone(), "Planned").await;
    let planned = format!("/api/programs/{}", planned["id"]);
    let (status, _) = add_week(app.clone(), &planned, 1, "repeat").await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, _) = get(app.clone(), &format!("{planned}/progress")).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, _) = add_week(app, "/api/programs/99", 1, "repeat").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

fn cardio(changes: Value) -> Value {
    let mut log = json!({
        "performed_on": "2026-12-21",
        "activity": "Rowing",
        "minutes": 30,
        "effort": "easy",
    });
    for (key, value) in changes.as_object().unwrap() {
        log[key] = value.clone();
    }
    log
}

#[tokio::test]
async fn cardio_can_be_logged_listed_and_deleted() {
    let app = new_app();
    let new = cardio(json!({
        "activity": "  Trail   running ",
        "effort": "hard",
        "distance_km": 5.2,
        "average_heart_rate": 165,
    }));
    let (status, newest) = post(app.clone(), "/api/cardio", new).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(
        newest,
        json!({
            "id": 1,
            "performed_on": "2026-12-21",
            "activity": "Trail running",
            "minutes": 30,
            "effort": "hard",
            "distance_km": 5.2,
            "average_heart_rate": 165,
        })
    );

    // Logged later, but done earlier.
    let new = cardio(json!({ "performed_on": "2026-12-14" }));
    let (_, older) = post(app.clone(), "/api/cardio", new).await;
    assert_eq!(older["distance_km"], Value::Null);
    let (_, logs) = get(app.clone(), "/api/cardio").await;
    assert_eq!(logs, json!([newest, older]));

    let (status, _) = delete(app.clone(), "/api/cardio/1").await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = delete(app.clone(), "/api/cardio/1").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (_, logs) = get(app, "/api/cardio").await;
    assert_eq!(logs, json!([older]));
}

#[tokio::test]
async fn explains_why_cardio_was_not_logged() {
    let app = new_app();
    for (changes, message) in [
        (json!({ "activity": " " }), "The session needs an activity."),
        (
            json!({ "activity": "a".repeat(101) }),
            "The activity can have at most 100 characters.",
        ),
        (json!({ "minutes": 0 }), "Minutes must be from 1 to 1440."),
        (
            json!({ "distance_km": 0 }),
            "The distance must be more than 0 and at most 1000 km.",
        ),
        (
            json!({ "average_heart_rate": 300 }),
            "The average heart rate must be from 30 to 250.",
        ),
        (
            json!({ "performed_on": "2026-02-30" }),
            "The date must be a real one, such as 2026-12-24.",
        ),
        (
            json!({ "performed_on": "2999-01-01" }),
            "The date can't be in the future.",
        ),
    ] {
        let (status, body) = post(app.clone(), "/api/cardio", cardio(changes)).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(body["error"], message);
    }
    let (_, logs) = get(app, "/api/cardio").await;
    assert_eq!(logs, json!([]));
}

/// Saves a program with two weeks of squats and mobility, and returns its path.
async fn save_with_mobility(app: Router, name: &str) -> String {
    let settings = json!({
        "weeks": [
            { "intensity": "heavy", "volume": "low" },
            { "intensity": "light", "volume": "low" },
        ],
        "exercises": [{ "name": "Back squat", "days": ["monday", "friday"] }],
        "mobility": [
            { "position": "ankles", "step": "assisted", "days": ["monday", "friday"] },
            { "position": "hamstrings", "step": "loaded", "days": ["friday"] },
        ],
    });
    let new = json!({ "name": name, "settings": settings });
    let (status, saved) = post(app, "/api/programs", new).await;
    assert_eq!(status, StatusCode::CREATED, "{saved}");
    assert_eq!(saved["settings"], settings);
    format!("/api/programs/{}", saved["id"])
}

fn mobility_log(changes: Value) -> Value {
    let mut log = json!({
        "week": 1, "day": "monday", "position": "ankles",
        "performed_on": "2026-01-05", "sets_done": 2,
    });
    for (key, value) in changes.as_object().unwrap() {
        log[key] = value.clone();
    }
    log
}

async fn log_mobility(app: Router, program: &str, changes: Value) -> (StatusCode, Value) {
    let path = format!("{program}/mobility");
    send_json(app, Method::PUT, &path, mobility_log(changes)).await
}

#[tokio::test]
async fn mobility_drills_can_be_ticked_off() {
    let app = new_app();
    let program = save_with_mobility(app.clone(), "Base").await;
    let (_, saved) = get(app.clone(), &program).await;
    let friday = &saved["program"]["weeks"][0]["workouts"][1]["mobility"];
    assert_eq!(friday[0]["seconds_per_set"], 60);
    assert_eq!(friday[0]["reps"], Value::Null);
    assert_eq!(friday[1]["reps"], 8);

    let (status, first) = log_mobility(app.clone(), &program, json!({})).await;
    assert_eq!(status, StatusCode::OK, "{first}");
    assert_eq!(first["planned_sets"], 2);
    assert_eq!(first["step"], "assisted");
    assert_eq!(first["weight_kg"], Value::Null);
    let (_, corrected) = log_mobility(app.clone(), &program, json!({ "sets_done": 1 })).await;
    assert_eq!(corrected["id"], first["id"]);
    let loaded = json!({
        "day": "friday", "position": "hamstrings", "sets_done": 3, "weight_kg": 20,
    });
    let (status, _) = log_mobility(app.clone(), &program, loaded).await;
    assert_eq!(status, StatusCode::OK);

    let (_, coverage) = get(app.clone(), &format!("{program}/coverage")).await;
    let planned = &coverage["planned"]["weeks"][0];
    assert_eq!(planned["mobility"]["positions"]["ankles"], 4.0);
    assert_eq!(planned["mobility"]["muscles"]["calves"], 4.0);
    assert_eq!(planned["mobility"]["positions"]["hamstrings"], 1.6);
    // Mobility never adds sets.
    assert_eq!(planned["muscles"]["calves"]["sets"], 0.0);
    let done = &coverage["done"]["weeks"];
    assert_eq!(done[0]["mobility"]["positions"]["ankles"], 1.0);
    assert_eq!(done[0]["mobility"]["muscles"]["hamstrings"], 1.6);
    assert_eq!(done[1]["mobility"]["positions"]["ankles"], 0.0);

    let (_, logs) = get(app.clone(), &format!("{program}/mobility")).await;
    assert_eq!(logs.as_array().unwrap().len(), 2);

    // Logs outlive their program, and can be deleted once.
    delete(app.clone(), &program).await;
    let (_, logs) = get(app.clone(), "/api/mobility?position=ankles").await;
    assert_eq!(
        logs,
        json!([{
            "id": first["id"], "program_id": null, "program_name": null,
            "week": 1, "day": "monday", "position": "ankles", "performed_on": "2026-01-05",
            "step": "assisted", "name": "Knee-to-wall lunge, holding a rack",
            "planned_sets": 2, "seconds_per_set": 60, "sets_done": 1, "weight_kg": null,
        }])
    );
    let path = format!("/api/mobility/{}", first["id"]);
    assert_eq!(delete(app.clone(), &path).await.0, StatusCode::NO_CONTENT);
    assert_eq!(delete(app, &path).await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn explains_why_mobility_was_not_logged() {
    let app = new_app();
    let program = save_with_mobility(app.clone(), "Base").await;
    let friday = |changes: Value| {
        let mut log = json!({ "day": "friday", "position": "hamstrings" });
        log.as_object_mut()
            .unwrap()
            .extend(changes.as_object().unwrap().clone());
        log
    };
    for (changes, status, part) in [
        (json!({ "position": "overhead" }), 404, "no such"),
        (json!({ "day": "tuesday" }), 404, "no such"),
        (json!({ "week": 3 }), 404, "no such"),
        (json!({ "sets_done": 0 }), 422, "Sets must"),
        (json!({ "weight_kg": 5 }), 422, "Only loaded"),
        (friday(json!({})), 422, "need the weight"),
        (friday(json!({ "weight_kg": 0 })), 422, "more than 0"),
        (json!({ "performed_on": "2026-02-30" }), 422, "real one"),
    ] {
        let (actual, body) = log_mobility(app.clone(), &program, changes.clone()).await;
        assert_eq!(actual.as_u16(), status, "{changes}");
        assert!(body["error"].as_str().unwrap().contains(part), "{body}");
    }
    let (status, _) = log_mobility(app, "/api/programs/99", json!({})).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn lists_three_drills_for_each_position() {
    let (status, body) = get(new_app(), "/api/mobility/drills").await;
    assert_eq!(status, StatusCode::OK);
    let positions = body.as_array().unwrap();
    assert_eq!(positions.len(), 6);
    for position in positions {
        let steps: Vec<_> = position["drills"]
            .as_array()
            .unwrap()
            .iter()
            .map(|drill| &drill["step"])
            .collect();
        assert_eq!(steps, ["assisted", "bodyweight", "loaded"]);
        assert!(!position["muscles"].as_array().unwrap().is_empty());
    }
}

#[tokio::test]
async fn mobility_does_not_finish_a_week_but_keeps_it() {
    let app = new_app();
    let mut settings = emerging_settings();
    let day = settings["exercises"][0]["days"][0].clone();
    settings["mobility"] = json!([{ "position": "ankles", "step": "assisted", "days": [day] }]);
    let new = json!({ "name": "Block", "settings": settings });
    let (status, saved) = post(app.clone(), "/api/programs", new).await;
    assert_eq!(status, StatusCode::CREATED, "{saved}");
    let program = format!("/api/programs/{}", saved["id"]);
    add_week(app.clone(), &program, 1, "easier_week").await;

    let changes = json!({ "week": 2, "day": day });
    let (status, body) = log_mobility(app.clone(), &program, changes).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let progress = progress(app.clone(), &program).await;
    assert_eq!(progress["suggestion"], "finish_week");
    let (status, _) = delete(app, &format!("{program}/weeks/2")).await;
    assert_eq!(status, StatusCode::CONFLICT);
}

#[tokio::test]
async fn endurance_days_are_saved_and_counted() {
    let app = new_app();
    let settings = json!({
        "weeks": [{ "intensity": "heavy", "volume": "medium" }],
        "exercises": [{
            "name": "Leg press",
            "days": ["monday", "friday"],
            "endurance_days": ["friday"],
        }],
    });
    let new = json!({ "name": "Long sets", "settings": settings });
    let (status, saved) = post(app.clone(), "/api/programs", new).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(
        saved["settings"]["exercises"][0]["endurance_days"],
        json!(["friday"])
    );
    let workouts = &saved["program"]["weeks"][0]["workouts"];
    assert_eq!(workouts[0]["exercises"][0]["is_endurance"], Value::Null);
    let friday = &workouts[1]["exercises"][0];
    assert_eq!(friday["is_endurance"], true);
    assert_eq!(friday["flexible_reps"], json!({ "min": 15, "max": 20 }));

    // Monday is planned at 8 reps, but was done with more.
    let log = json!({
        "week": 1,
        "day": "monday",
        "exercise": "Leg press",
        "performed_on": "2026-12-21",
        "weight_kg": 120,
        "sets_done": 2,
        "reps": 16,
    });
    let path = format!("/api/programs/{}", saved["id"]);
    let (status, _) = send_json(
        app.clone(),
        Method::PUT,
        &format!("{path}/regular-sets"),
        log,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, body) = get(app, &format!("{path}/coverage")).await;
    let quads = |kind: &str| body[kind]["weeks"][0]["muscles"]["quads"].clone();
    assert_eq!(quads("planned")["strength_endurance"], 3.0);
    assert_eq!(quads("planned")["hypertrophy"], 6.0);
    assert_eq!(quads("done")["strength_endurance"], 2.0);
}

fn assert_close(actual: &Value, expected: f64) {
    let actual = actual.as_f64().unwrap();
    assert!((actual - expected).abs() < 1e-9, "{actual} != {expected}");
}

/// Saves a program with two equal weeks and returns its path.
async fn save_two_weeks(app: Router) -> String {
    let week = json!({ "intensity": "heavy", "volume": "medium" });
    let settings = json!({
        "weeks": [week, week],
        "exercises": [
            { "name": "Back squat", "days": ["monday", "friday"], "top_sets": { "monday": { "reps": 1 } } },
            { "name": "Lying leg curl", "days": ["monday"] },
            { "name": "Mystery lift", "days": ["friday"], "top_sets": { "friday": { "reps": 8 } } },
        ],
    });
    let new = json!({ "name": "Base", "settings": settings });
    let (status, saved) = post(app, "/api/programs", new).await;
    assert_eq!(status, StatusCode::CREATED, "{saved}");
    format!("/api/programs/{}", saved["id"])
}

async fn put(app: Router, path: &str, body: Value) -> Value {
    let (status, body) = send_json(app, Method::PUT, path, body).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body
}

/// Logs a single on Monday of week 1, with 3 of its 4 x 3 backoff sets.
async fn log_single(app: Router, path: &str, rpe: f64) {
    let log = json!({
        "week": 1, "day": "monday", "exercise": "back squat",
        "performed_on": "2026-01-05", "weight_kg": 180, "reps": 1, "rpe": rpe,
    });
    let log = put(app.clone(), &format!("{path}/top-sets"), log).await;
    let (status, _) = send_json(
        app,
        Method::PATCH,
        &format!("/api/top-sets/{}", log["id"]),
        json!({ "backoff_sets_done": 3 }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn shows_how_heavy_each_lift_is() {
    let app = new_app();
    let path = save_two_weeks(app.clone()).await;
    let (_, body) = get(app.clone(), &format!("{path}/coverage")).await;
    let planned = &body["planned"]["heaviness"][0];

    // 1 at 93% and 4 x 3 at 84% on Monday, and 5 x 3 at 84% on Friday.
    let squat = &planned[0];
    assert_eq!(squat["exercise"], "Back squat");
    assert_eq!(squat["reps"], 28);
    assert_close(&squat["average_percent"], (93.0 + 27.0 * 84.0) / 28.0);
    assert_eq!(squat["reps_at_80"], 28);
    assert_eq!(squat["reps_at_90"], 1);
    assert_eq!(squat["workouts"][0]["day"], "monday");
    assert_close(&squat["workouts"][0]["inol"], 1.0 / 7.0 + 12.0 / 16.0);
    assert_close(&squat["workouts"][1]["inol"], 15.0 / 16.0);
    assert_close(&squat["inol"], 1.0 / 7.0 + 27.0 / 16.0);

    let curl = &planned[1];
    assert_eq!(curl["average_percent"], Value::Null);
    assert_eq!(curl["sets_without_percent"], 3);
    // Lifts without muscles are here too. A top set of 8 at 80% and 5 dropsets of 5.
    assert_eq!(planned[2]["reps"], 33);
    assert_eq!(planned[2]["reps_at_80"], 33);

    let (_, live) = post(
        app,
        "/api/program/coverage",
        json!({
            "weeks": [{ "intensity": "light", "volume": "low" }],
            "exercises": [{ "name": "Snatch", "days": ["monday"] }],
        }),
    )
    .await;
    assert_eq!(live["heaviness"][0][0]["reps_at_80"], 0);
}

#[tokio::test]
async fn logged_weights_show_how_heavy_the_lifts_were() {
    let app = new_app();
    let path = save_two_weeks(app.clone()).await;
    log_single(app.clone(), &path, 8.0).await;
    let friday = json!({
        "week": 1, "day": "friday", "exercise": "Back squat",
        "performed_on": "2026-01-09", "weight_kg": 158, "sets_done": 5, "reps": 3,
        "last_set_reps": 2,
    });
    put(app.clone(), &format!("{path}/regular-sets"), friday).await;

    let coverage = format!("{path}/coverage");
    let (_, body) = get(app.clone(), &coverage).await;
    let squat = &body["done"]["heaviness"][0][0];
    assert_eq!(squat["reps"], 0);
    assert_eq!(squat["sets_without_one_rep_max"], 9);

    let max = json!({ "exercise": "back squat", "weight_kg": 200 });
    put(app.clone(), "/api/one-rep-maxes", max).await;
    let (_, body) = get(app.clone(), &coverage).await;
    let squat = &body["done"]["heaviness"][0][0];
    // 1 at 90%, 9 at 10% less, and 14 at 79%.
    assert_eq!(squat["reps"], 24);
    assert_close(
        &squat["average_percent"],
        (90.0 + 9.0 * 81.0 + 14.0 * 79.0) / 24.0,
    );
    assert_eq!(squat["reps_at_80"], 10);
    assert_eq!(squat["reps_at_90"], 1);
    assert_eq!(body["done"]["heaviness"][1][0]["reps"], 0);

    // With steps of 5 kg, 158 kg is within half a step of 80%.
    send_json(
        app.clone(),
        Method::PATCH,
        "/api/settings",
        json!({ "weight_increment_kg": 5 }),
    )
    .await;
    let (_, body) = get(app, &coverage).await;
    assert_eq!(body["done"]["heaviness"][0][0]["reps_at_80"], 24);
}

#[tokio::test]
async fn compares_logs_with_the_plan() {
    let app = new_app();
    let path = save_two_weeks(app.clone()).await;
    let adherence = format!("{path}/adherence");
    let (status, body) = get(app.clone(), &adherence).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body,
        json!({ "last_workout": null, "weeks": [], "off_target": [] })
    );

    log_single(app.clone(), &path, 9.5).await;
    let (_, body) = get(app.clone(), &adherence).await;
    assert_eq!(
        body,
        json!({
            "last_workout": { "week": 1, "day": "monday" },
            "weeks": [[
                {
                    "exercise": "Back squat", "planned_sets": 5, "sets_done": 4,
                    "extra_sets": 0, "sets_not_logged": 0,
                    "rpe_difference": 1.5, "rpe_count": 1,
                },
                {
                    "exercise": "Lying leg curl", "planned_sets": 3, "sets_done": 0,
                    "extra_sets": 0, "sets_not_logged": 3,
                    "rpe_difference": null, "rpe_count": 0,
                },
            ]],
            "off_target": [],
        })
    );

    // One set more than planned, with no reps left where 1 to 3 were planned.
    let curl = json!({
        "week": 2, "day": "monday", "exercise": "Lying leg curl",
        "performed_on": "2026-01-12", "weight_kg": 40, "sets_done": 4, "reps": 10,
        "last_set_rpe": 10,
    });
    put(app.clone(), &format!("{path}/regular-sets"), curl).await;
    let (_, body) = get(app.clone(), &adherence).await;
    // The rest of week 1 is due now.
    assert_eq!(body["weeks"][0][0]["planned_sets"], 10);
    assert_eq!(body["weeks"][0][2]["sets_not_logged"], 6);
    assert_eq!(
        body["weeks"][1][1],
        json!({
            "exercise": "Lying leg curl", "planned_sets": 3, "sets_done": 3,
            "extra_sets": 1, "sets_not_logged": 0,
            "rpe_difference": 1.0, "rpe_count": 1,
        })
    );
    // Friday isn't.
    assert_eq!(body["weeks"][1].as_array().unwrap().len(), 2);

    let (status, _) = get(app, "/api/programs/99/adherence").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

/// Saves a week with singles on three days and logs them, each as its weight, reps and RPE.
/// Returns the lifts that are off target.
async fn off_target(app: Router, exercise: &str, singles: [(f64, u8, f64); 3]) -> Value {
    let days = ["monday", "wednesday", "friday"];
    let settings = json!({
        "weeks": [{ "intensity": "heavy", "volume": "low" }],
        "exercises": [{
            "name": exercise, "days": days,
            "top_sets": { "monday": {}, "wednesday": {}, "friday": {} },
        }],
    });
    let new = json!({ "name": "Singles", "settings": settings });
    let (status, saved) = post(app.clone(), "/api/programs", new).await;
    assert_eq!(status, StatusCode::CREATED, "{saved}");
    let path = format!("/api/programs/{}", saved["id"]);
    for (day, (weight_kg, reps, rpe)) in days.into_iter().zip(singles) {
        let log = json!({
            "week": 1, "day": day, "exercise": exercise, "performed_on": "2026-01-05",
            "weight_kg": weight_kg, "reps": reps, "rpe": rpe,
        });
        put(app.clone(), &format!("{path}/top-sets"), log).await;
    }
    get(app, &format!("{path}/adherence")).await.1["off_target"].take()
}

#[tokio::test]
async fn finds_lifts_that_are_consistently_off_target() {
    // Singles are planned at 93% and RPE 8.
    let squat = async |singles, one_rep_max: Option<f64>| {
        let app = new_app();
        if let Some(weight) = one_rep_max {
            let max = json!({ "exercise": "Back squat", "weight_kg": weight });
            put(app.clone(), "/api/one-rep-maxes", max).await;
        }
        off_target(app, "Back squat", singles).await
    };
    let too_hard = [(186.0, 1, 9.0), (186.0, 1, 9.5), (185.0, 1, 9.0)];

    let as_planned = squat(too_hard, Some(200.0)).await;
    assert_eq!(as_planned[0]["exercise"], "Back squat");
    assert_eq!(as_planned[0]["workouts"], 3);
    assert_eq!(as_planned[0]["is_fast"], false);
    assert_close(&as_planned[0]["rpe_difference"], 3.5 / 3.0);
    assert_eq!(as_planned[0]["work"], "as_planned");
    assert_eq!(squat(too_hard, Some(190.0)).await[0]["work"], "more");
    assert_eq!(squat(too_hard, Some(220.0)).await[0]["work"], "less");
    assert_eq!(squat(too_hard, None).await[0]["work"], Value::Null);

    let extra_reps = [(186.0, 2, 9.0), (186.0, 2, 9.0), (186.0, 1, 9.0)];
    assert_eq!(squat(extra_reps, Some(200.0)).await[0]["work"], "more");
    // With more weight and fewer reps, or the reverse, it isn't clear.
    assert_eq!(squat(extra_reps, Some(220.0)).await[0]["work"], Value::Null);

    let too_easy = [(186.0, 1, 7.0), (186.0, 1, 6.5), (186.0, 1, 7.0)];
    let too_easy = squat(too_easy, Some(200.0)).await;
    assert!(too_easy[0]["rpe_difference"].as_f64().unwrap() < -1.0);

    for not_consistent in [
        [(186.0, 1, 9.0), (186.0, 1, 8.5), (186.0, 1, 9.0)],
        [(186.0, 1, 9.0), (186.0, 1, 7.0), (186.0, 1, 9.0)],
    ] {
        assert_eq!(squat(not_consistent, Some(200.0)).await, json!([]));
    }

    let snatch = off_target(new_app(), "Snatch", too_hard).await;
    assert_eq!(snatch[0]["is_fast"], true);
}

async fn report(app: Router, program: &str) -> Value {
    let (status, body) = get(app, &format!("{program}/report")).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body["blocks"].clone()
}

#[tokio::test]
async fn reports_what_was_done_of_a_block_so_far() {
    let app = new_app();
    let path = save_two_weeks(app.clone()).await;
    assert_eq!(report(app.clone(), &path).await, json!([]));

    // 180 kg with a 1RM of 200 kg is 90%, where 93% was planned.
    let max = json!({ "exercise": "Back squat", "weight_kg": 200 });
    put(app.clone(), "/api/one-rep-maxes", max).await;
    log_single(app.clone(), &path, 9.5).await;
    // It skips Friday of week 1.
    let curl = json!({
        "week": 2, "day": "monday", "exercise": "Lying leg curl",
        "performed_on": "2026-01-12", "weight_kg": 40, "sets_done": 4, "reps": 10,
        "last_set_rpe": 6,
    });
    put(app.clone(), &format!("{path}/regular-sets"), curl).await;

    let blocks = report(app.clone(), &path).await;
    assert_eq!(blocks.as_array().unwrap().len(), 1);
    let block = &blocks[0];
    assert_eq!(block["number"], 1);
    assert_eq!(
        (&block["first_week"], &block["last_week"]),
        (&json!(1), &json!(2))
    );
    assert_eq!(block["is_finished"], false);
    assert_eq!(block["workouts"], 3);
    assert_eq!(
        block["missed_workouts"],
        json!([{ "week": 1, "day": "friday" }])
    );
    // Squats 5 + 5 + 5, curls 3 + 3, and 6 of the mystery lift.
    assert_eq!(block["planned_sets"], 27);
    assert_eq!(block["sets_done"], 7);
    assert_eq!(block["extra_sets"], 1);
    assert_eq!(block["is_followed"], false);
    // 1.5 too hard and 1 too easy.
    assert_close(&block["rpe_difference"], 0.25);
    assert_eq!((&block["harder"], &block["easier"]), (&json!(1), &json!(1)));
    assert_eq!(block["effort"], "unknown");
    assert_eq!(block["result"], "unknown");

    let squat = &block["lifts"][0];
    assert_eq!(
        (&squat["weights_compared"], &squat["lighter"]),
        (&json!(1), &json!(1))
    );
    // 1 rep at 90% and 9 at 81%, of 2 at 93% and 39 at 84%.
    assert_close(
        &squat["volume_percent"],
        100.0 * (90.0 + 9.0 * 81.0) / (2.0 * 93.0 + 39.0 * 84.0),
    );
    // The 1RM was entered today, long after the block.
    assert_eq!(squat["is_one_rep_max_newer"], true);
    assert_eq!(squat["strength"]["weeks"].as_array().unwrap().len(), 1);
    assert_eq!(squat["strength"]["change_percent"], Value::Null);
    assert_eq!(block["lifts"][1]["volume_percent"], Value::Null);
    assert_eq!(block["lifts"][2]["strength"], Value::Null);

    let (status, _) = get(app, "/api/programs/99/report").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn reports_each_block_of_emerging_strategies() {
    let app = new_app();
    let program = save_emerging(app.clone(), "Squats").await;
    for (week, one_rep_max) in (1..).zip([200.0, 200.0, 208.0, 216.0, 216.0]) {
        if week > 1 {
            add_week(app.clone(), &program, week - 1, "repeat").await;
        }
        log_week(app.clone(), &program, week, one_rep_max).await;
    }
    let blocks = report(app.clone(), &program).await;
    // It could be repeated again.
    assert_eq!(blocks[0]["is_finished"], false);
    assert_eq!(blocks[0]["result"], "up");
    assert_eq!(blocks[0]["effort"], "as_planned");
    let strength = &blocks[0]["lifts"][0]["strength"];
    assert!((strength["change_percent"].as_f64().unwrap() - 8.0).abs() < 0.1);
    assert_eq!(strength["outcome"], "up");
    assert_eq!(strength["is_other_reps"], false);

    // Skipping the easier week counts once the next block has begun.
    add_week(app.clone(), &program, 5, "easier_week").await;
    let new = json!({ "after_week": 6, "next": "new_block", "settings": emerging_settings() });
    let (status, body) = post(app.clone(), &format!("{program}/weeks"), new).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let blocks = report(app.clone(), &program).await;
    assert_eq!(blocks.as_array().unwrap().len(), 1);
    assert_eq!(blocks[0]["is_finished"], true);
    assert_eq!(blocks[0]["last_week"], 6);
    assert_eq!(blocks[0]["workouts"], 12);
    assert_eq!(blocks[0]["missed_workouts"].as_array().unwrap().len(), 2);

    log_week(app.clone(), &program, 7, 190.0).await;
    let blocks = report(app, &program).await;
    // Each block only has its own weeks.
    assert_eq!(blocks[1]["number"], 2);
    assert_eq!(blocks[1]["lifts"][0]["strength"]["weeks"][0]["week"], 7);
    assert_eq!(blocks[1]["result"], "unknown");
}

/// Saves four weeks of squats once a week, logs them, each as its weight, reps and RPE, and
/// returns the report of the finished block.
async fn four_weeks(singles: [(f64, u8, f64); 4], backoff_sets_done: u8) -> Value {
    let app = new_app();
    let week = json!({ "intensity": "heavy", "volume": "medium" });
    let settings = json!({
        "weeks": [week, week, week, week],
        "exercises": [{
            "name": "Back squat", "days": ["monday"], "top_sets": { "monday": { "reps": 1 } },
        }],
    });
    let new = json!({ "name": "Squats", "settings": settings });
    let (status, saved) = post(app.clone(), "/api/programs", new).await;
    assert_eq!(status, StatusCode::CREATED, "{saved}");
    let path = format!("/api/programs/{}", saved["id"]);
    for (week, (weight_kg, reps, rpe)) in (1..).zip(singles) {
        let log = json!({
            "week": week, "day": "monday", "exercise": "Back squat",
            "performed_on": "2026-01-05", "weight_kg": weight_kg, "reps": reps, "rpe": rpe,
        });
        let log = put(app.clone(), &format!("{path}/top-sets"), log).await;
        let done = json!({ "backoff_sets_done": backoff_sets_done });
        send_json(
            app.clone(),
            Method::PATCH,
            &format!("/api/top-sets/{}", log["id"]),
            done,
        )
        .await;
    }
    report(app, &path).await[0].take()
}

#[tokio::test]
async fn a_report_keeps_the_work_the_effort_and_the_result_apart() {
    // Less weight and still harder, with all sets done.
    let tired = [
        (186.0, 1, 8.5),
        (186.0, 1, 8.5),
        (172.0, 1, 9.5),
        (172.0, 1, 9.5),
    ];
    let block = four_weeks(tired, 4).await;
    assert_eq!(block["is_finished"], true);
    assert_eq!(block["is_followed"], true);
    assert_eq!(block["effort"], "harder");
    assert_eq!(block["result"], "down");

    // A little more weight isn't a clear change, and 2 of 5 sets aren't the plan.
    let steady = [
        (186.0, 1, 8.0),
        (186.0, 1, 8.0),
        (190.0, 1, 8.0),
        (190.0, 1, 8.0),
    ];
    let block = four_weeks(steady, 1).await;
    assert_eq!(block["is_followed"], false);
    assert_eq!(block["effort"], "as_planned");
    assert_eq!(block["result"], "unclear");

    let other_reps = [
        (160.0, 5, 8.0),
        (160.0, 5, 8.0),
        (190.0, 1, 8.0),
        (190.0, 1, 8.0),
    ];
    let block = four_weeks(other_reps, 4).await;
    assert_eq!(block["lifts"][0]["strength"]["is_other_reps"], true);
}
