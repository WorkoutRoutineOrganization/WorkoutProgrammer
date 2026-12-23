use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

async fn post_week(body: Value) -> (StatusCode, Value) {
    let request = Request::post("/api/week")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let response = workout_api::app().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap())
}

#[tokio::test]
async fn returns_a_week() {
    let (status, body) = post_week(json!({
        "intensity": "heavy",
        "volume": "medium",
        "exercises": [{ "name": "Snatch", "days": ["monday"] }],
    }))
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body,
        json!({
            "workouts": [{
                "day": "monday",
                "exercises": [{
                    "name": "Snatch",
                    "sets": 5,
                    "reps": 3,
                    "percent_of_one_rep_max": 85,
                }],
            }],
        })
    );
}

#[tokio::test]
async fn explains_what_is_missing() {
    let (status, body) = post_week(json!({
        "intensity": "heavy",
        "volume": "medium",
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
    let (status, body) = post_week(json!({
        "intensity": "extreme",
        "volume": "medium",
        "exercises": [],
    }))
    .await;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body["error"].as_str().unwrap().contains("extreme"));
}
