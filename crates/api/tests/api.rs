use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use workout_api::ExerciseDb;

fn new_app() -> Router {
    workout_api::app(ExerciseDb::in_memory().unwrap())
}

async fn send(app: Router, request: Request<Body>) -> (StatusCode, Value) {
    let response = app.oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap())
}

async fn post(app: Router, path: &str, body: Value) -> (StatusCode, Value) {
    let request = Request::post(path)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    send(app, request).await
}

async fn post_program(body: Value) -> (StatusCode, Value) {
    post(new_app(), "/api/program", body).await
}

#[tokio::test]
async fn returns_each_week_in_order() {
    let (status, body) = post_program(json!({
        "weeks": [
            { "intensity": "heavy", "volume": "medium" },
            { "intensity": "light", "volume": "low" },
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
                    "sets": sets,
                    "reps": reps,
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
                week("heavy", "medium", 5, 3, 85),
                week("light", "low", 6, 3, 60),
            ],
        })
    );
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
        "goal": "bodybuilding",
        "rep_range": { "min": 10, "max": 20 },
    });
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(body, zottman);

    let request = Request::get("/api/exercises?search=curl%20zott")
        .body(Body::empty())
        .unwrap();
    let (status, body) = send(app.clone(), request).await;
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
            "sets": 2,
            "reps": 10,
            "percent_of_one_rep_max": null,
        })
    );
}

#[tokio::test]
async fn explains_why_an_exercise_was_not_added() {
    let cases = [
        (
            json!({ "name": "SNATCH", "goal": "olympic_lift" }),
            StatusCode::CONFLICT,
        ),
        (
            json!({ "name": " ", "goal": "pull" }),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (
            json!({ "name": "Curl 21s", "goal": "bodybuilding", "min_reps": 21 }),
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
