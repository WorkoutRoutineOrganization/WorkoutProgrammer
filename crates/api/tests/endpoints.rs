//! Checks every endpoint of the API in the same way: what it does with requests that make
//! no sense, that refused requests change nothing, and that the data is still there after
//! a restart. What each endpoint is for is tested in `api.rs`.

use std::collections::BTreeSet;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use workout_api::Database;

const JSON: &str = "application/json";

/// Every endpoint that takes a body, with one that it accepts after [`fill`].
fn endpoints_with_a_body() -> Vec<(&'static str, &'static str, Value)> {
    let date = "2026-01-05";
    vec![
        ("POST", "/api/program", settings()),
        ("POST", "/api/program/coverage", settings()),
        (
            "POST",
            "/api/programs",
            json!({ "name": "Another", "settings": settings() }),
        ),
        ("PATCH", "/api/programs/1", json!({ "name": "Renamed" })),
        (
            "POST",
            "/api/programs/1/weeks",
            json!({ "after_week": 1, "next": "repeat" }),
        ),
        (
            "PUT",
            "/api/programs/1/top-sets",
            json!({
                "week": 1, "day": "monday", "exercise": "Back squat", "performed_on": date,
                "weight_kg": 145, "reps": 1, "rpe": 8,
            }),
        ),
        (
            "PATCH",
            "/api/top-sets/1",
            json!({ "backoff_sets_done": 2 }),
        ),
        (
            "PUT",
            "/api/programs/1/regular-sets",
            json!({
                "week": 1, "day": "monday", "exercise": "Snatch", "performed_on": date,
                "weight_kg": 85, "sets_done": 4, "reps": 3,
            }),
        ),
        (
            "PUT",
            "/api/programs/1/mobility",
            json!({
                "week": 1, "day": "monday", "position": "ankles", "performed_on": date,
                "sets_done": 1,
            }),
        ),
        (
            "POST",
            "/api/exercises",
            json!({ "name": "Zercher squat", "goal": "general_strength" }),
        ),
        (
            "PATCH",
            "/api/exercises",
            json!({ "name": "Snatch", "direct_muscles": ["quads"], "indirect_muscles": [] }),
        ),
        (
            "PUT",
            "/api/one-rep-maxes",
            json!({ "exercise": "Snatch", "weight_kg": 105 }),
        ),
        (
            "POST",
            "/api/cardio",
            json!({ "performed_on": date, "activity": "Rowing", "minutes": 20, "effort": "hard" }),
        ),
        (
            "PATCH",
            "/api/settings",
            json!({ "weight_increment_kg": 2.5 }),
        ),
    ]
}

/// The endpoints for one program or log, which don't take a body.
const ENDPOINTS_WITH_AN_ID: [(&str, &str); 9] = [
    ("GET", "/api/programs/{id}"),
    ("GET", "/api/programs/{id}/coverage"),
    ("GET", "/api/programs/{id}/progress"),
    ("DELETE", "/api/programs/{id}"),
    ("DELETE", "/api/programs/{id}/weeks/1"),
    ("DELETE", "/api/top-sets/{id}"),
    ("DELETE", "/api/regular-sets/{id}"),
    ("DELETE", "/api/mobility/{id}"),
    ("DELETE", "/api/cardio/{id}"),
];

/// Together these show everything in the database after [`fill`].
const READS: [&str; 17] = [
    "/api/programs",
    "/api/programs/1",
    "/api/programs/1/coverage",
    "/api/programs/1/progress",
    "/api/programs/1/top-sets",
    "/api/programs/1/regular-sets",
    "/api/programs/1/mobility",
    "/api/top-sets?exercise=back%20squat",
    "/api/top-sets/exercises",
    "/api/regular-sets?exercise=snatch",
    "/api/mobility?position=ankles",
    "/api/exercises?search=snatch",
    "/api/exercises?search=z",
    "/api/one-rep-maxes",
    "/api/one-rep-maxes/estimates",
    "/api/cardio",
    "/api/settings",
];

/// A program that can have every kind of log.
fn settings() -> Value {
    json!({
        "method": "emerging_strategies",
        "weeks": [{ "intensity": "heavy", "volume": "medium" }],
        "exercises": [
            { "name": "Snatch", "days": ["monday"] },
            { "name": "Back squat", "days": ["monday"], "top_sets": { "monday": { "reps": 1 } } },
        ],
        "mobility": [{ "position": "ankles", "step": "assisted", "days": ["monday"] }],
    })
}

/// What to put in an empty database, so that every endpoint has something to work with.
fn data() -> Vec<(&'static str, &'static str, Value)> {
    let date = "2026-01-04";
    vec![
        (
            "POST",
            "/api/programs",
            json!({ "name": "Base", "settings": settings() }),
        ),
        (
            "PUT",
            "/api/programs/1/top-sets",
            json!({
                "week": 1, "day": "monday", "exercise": "Back squat", "performed_on": date,
                "weight_kg": 140, "reps": 1, "rpe": 8.5,
            }),
        ),
        (
            "PATCH",
            "/api/top-sets/1",
            json!({ "backoff_sets_done": 4 }),
        ),
        (
            "PUT",
            "/api/programs/1/regular-sets",
            json!({
                "week": 1, "day": "monday", "exercise": "Snatch", "performed_on": date,
                "weight_kg": 80, "sets_done": 5, "reps": 3, "last_set_reps": 2,
            }),
        ),
        (
            "PUT",
            "/api/programs/1/mobility",
            json!({
                "week": 1, "day": "monday", "position": "ankles", "performed_on": date,
                "sets_done": 2,
            }),
        ),
        (
            "POST",
            "/api/exercises",
            json!({ "name": "Zottman curl", "goal": "bodybuilding" }),
        ),
        (
            "PUT",
            "/api/one-rep-maxes",
            json!({ "exercise": "Snatch", "weight_kg": 100 }),
        ),
        (
            "POST",
            "/api/cardio",
            json!({ "performed_on": date, "activity": "Running", "minutes": 30, "effort": "easy" }),
        ),
        (
            "PATCH",
            "/api/settings",
            json!({ "weight_increment_kg": 1.25 }),
        ),
    ]
}

fn new_app() -> Router {
    workout_api::app(Database::in_memory().unwrap())
}

/// Sends a body as it is, even if it isn't JSON, and returns the raw response.
async fn send(
    app: &Router,
    (method, path): (&str, &str),
    content_type: &str,
    body: String,
) -> (StatusCode, String) {
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header(header::CONTENT_TYPE, content_type)
        .body(Body::from(body))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, String::from_utf8(bytes.to_vec()).unwrap())
}

async fn send_json(app: &Router, method: &str, path: &str, body: &Value) -> (StatusCode, Value) {
    let (status, text) = send(app, (method, path), JSON, body.to_string()).await;
    let body = if text.is_empty() {
        Value::Null
    } else {
        serde_json::from_str(&text).unwrap()
    };
    (status, body)
}

async fn get(app: &Router, path: &str) -> Value {
    let (status, body) = send_json(app, "GET", path, &Value::Null).await;
    assert_eq!(status, StatusCode::OK, "{path}: {body}");
    body
}

async fn fill(app: &Router) {
    for (method, path, body) in data() {
        let (status, response) = send_json(app, method, path, &body).await;
        assert!(status.is_success(), "{method} {path}: {response}");
    }
}

async fn read_everything(app: &Router) -> Vec<Value> {
    let mut everything = Vec::new();
    for path in READS {
        everything.push(get(app, path).await);
    }
    everything
}

/// Checks that a response is an error with this status, and says what is wrong.
fn assert_refused((status, body): (StatusCode, String), expected: StatusCode, context: &str) {
    assert_eq!(status, expected, "{context}: {body}");
    let body: Value = serde_json::from_str(&body).unwrap();
    assert!(
        body["error"]
            .as_str()
            .is_some_and(|error| !error.is_empty()),
        "{context}: {body}"
    );
}

/// The other tests here would mean little if these requests were refused for another
/// reason.
#[tokio::test]
async fn every_endpoint_accepts_a_correct_request() {
    for (method, path, body) in endpoints_with_a_body() {
        let app = new_app();
        fill(&app).await;
        let before = read_everything(&app).await;
        let (status, response) = send_json(&app, method, path, &body).await;
        assert!(status.is_success(), "{method} {path}: {response}");
        let is_calculation = path.starts_with("/api/program") && !path.starts_with("/api/programs");
        let is_same = read_everything(&app).await == before;
        assert_eq!(is_same, is_calculation, "{method} {path}");
    }
}

#[tokio::test]
async fn bodies_that_make_no_sense_are_refused_and_change_nothing() {
    let app = new_app();
    fill(&app).await;
    let before = read_everything(&app).await;
    for (method, path, body) in endpoints_with_a_body() {
        let endpoint = (method, path);
        let valid = body.to_string();
        let half = valid[..valid.len() / 2].to_owned();
        for (content_type, body, expected) in [
            (JSON, half, StatusCode::BAD_REQUEST),
            (JSON, String::new(), StatusCode::BAD_REQUEST),
            (JSON, "{}".to_owned(), StatusCode::UNPROCESSABLE_ENTITY),
            ("text/plain", valid, StatusCode::UNSUPPORTED_MEDIA_TYPE),
        ] {
            let context = format!("{method} {path} with {body:?} as {content_type}");
            let response = send(&app, endpoint, content_type, body).await;
            assert_refused(response, expected, &context);
        }
    }
    assert_eq!(read_everything(&app).await, before);
}

/// Replaces each field in turn with something of another type. The JSON library decides
/// between the two statuses, and both mean that the request is wrong.
#[tokio::test]
async fn fields_of_the_wrong_type_are_refused_and_change_nothing() {
    let app = new_app();
    fill(&app).await;
    let before = read_everything(&app).await;
    for (method, path, body) in endpoints_with_a_body() {
        for field in body.as_object().unwrap().keys() {
            for wrong in [json!({ "a": 1 }), json!(-1), json!(true)] {
                let mut body = body.clone();
                body[field] = wrong;
                let context = format!("{method} {path} with {body}");
                let response = send(&app, (method, path), JSON, body.to_string()).await;
                let expected = match response.0 {
                    StatusCode::BAD_REQUEST => StatusCode::BAD_REQUEST,
                    _ => StatusCode::UNPROCESSABLE_ENTITY,
                };
                assert_refused(response, expected, &context);
            }
        }
    }
    assert_eq!(read_everything(&app).await, before);
}

#[tokio::test]
async fn programs_and_logs_that_do_not_exist_are_not_found() {
    let app = new_app();
    fill(&app).await;
    let before = read_everything(&app).await;
    let mut endpoints: Vec<_> = ENDPOINTS_WITH_AN_ID
        .map(|(method, path)| (method, path.to_owned(), Value::Null))
        .into();
    for (method, path, body) in endpoints_with_a_body() {
        if path.contains("/1") {
            endpoints.push((method, path.replace("/1", "/{id}"), body));
        }
    }
    assert_eq!(endpoints.len(), 15);
    for (method, path, body) in endpoints {
        for (id, expected) in [
            ("999", StatusCode::NOT_FOUND),
            ("-1", StatusCode::NOT_FOUND),
            ("one", StatusCode::BAD_REQUEST),
            // More than the database can count to.
            ("99999999999999999999", StatusCode::BAD_REQUEST),
        ] {
            let path = path.replace("{id}", id);
            let response = send(&app, (method, &path), JSON, body.to_string()).await;
            assert_refused(response, expected, &format!("{method} {path}"));
        }
    }
    assert_eq!(read_everything(&app).await, before);
}

#[tokio::test]
async fn lists_need_to_know_what_of() {
    let app = new_app();
    for (method, path) in [
        ("GET", "/api/top-sets"),
        ("GET", "/api/regular-sets"),
        ("GET", "/api/mobility"),
        ("GET", "/api/mobility?position=nose"),
        ("DELETE", "/api/one-rep-maxes"),
    ] {
        let response = send(&app, (method, path), JSON, String::new()).await;
        assert_refused(
            response,
            StatusCode::BAD_REQUEST,
            &format!("{method} {path}"),
        );
    }
}

#[tokio::test]
async fn unknown_addresses_and_methods_are_refused() {
    let app = new_app();
    for (endpoint, expected) in [
        (("GET", "/api/nothing"), StatusCode::NOT_FOUND),
        (("DELETE", "/api/programs"), StatusCode::METHOD_NOT_ALLOWED),
        (("GET", "/api/program"), StatusCode::METHOD_NOT_ALLOWED),
    ] {
        let (status, _) = send(&app, endpoint, JSON, String::new()).await;
        assert_eq!(status, expected, "{endpoint:?}");
    }
}

/// The names of the settings, and a program of every week, go through JSON unharmed.
#[tokio::test]
async fn every_intensity_and_volume_can_be_requested_by_name() {
    let app = new_app();
    let mut weeks = Vec::new();
    for intensity in [
        "max",
        "heavy_plus",
        "heavy",
        "moderate_plus",
        "moderate",
        "light_plus",
        "light",
    ] {
        for volume in ["low", "medium", "high"] {
            weeks.push(json!({ "intensity": intensity, "volume": volume }));
        }
    }
    let settings = json!({
        "weeks": weeks,
        "exercises": [
            { "name": "Snatch", "days": ["sunday", "monday"] },
            { "name": "Curl", "days": ["wednesday"] },
        ],
    });
    let (status, program) = send_json(&app, "POST", "/api/program", &settings).await;
    assert_eq!(status, StatusCode::OK, "{program}");

    let mut schemes = BTreeSet::new();
    assert_eq!(program["weeks"].as_array().unwrap().len(), weeks.len());
    for (planned, asked) in program["weeks"].as_array().unwrap().iter().zip(&weeks) {
        assert_eq!(planned["intensity"], asked["intensity"]);
        assert_eq!(planned["volume"], asked["volume"]);
        let workouts = planned["workouts"].as_array().unwrap();
        let days: Vec<_> = workouts.iter().map(|workout| &workout["day"]).collect();
        assert_eq!(days, ["monday", "wednesday", "sunday"]);
        let snatch = &workouts[0]["exercises"][0];
        schemes.insert(format!(
            "{} x {} at {}%",
            snatch["sets"], snatch["reps"], snatch["percent_of_one_rep_max"]
        ));
    }
    // Every week has its own work.
    assert_eq!(schemes.len(), weeks.len(), "{schemes:?}");
}

/// Goes through a program with every kind of work, and logs each set where it belongs.
#[tokio::test]
async fn everything_that_is_planned_can_be_logged_in_one_place() {
    let app = new_app();
    let settings = json!({
        "weeks": [
            { "intensity": "heavy_plus", "volume": "low" },
            { "intensity": "moderate", "volume": "high" },
            { "intensity": "light", "volume": "medium" },
        ],
        "exercises": [
            { "name": "Snatch", "days": ["monday", "friday"], "top_sets": { "friday": {} } },
            { "name": "Back squat", "days": ["monday", "wednesday", "friday"], "top_sets": {
                "monday": { "reps": 8 }, "wednesday": { "reps": 1, "backoff_sets": 2 },
            } },
            { "name": "My own  \"lift\" 🏋", "days": ["friday"], "endurance_days": ["friday"] },
        ],
    });
    let new = json!({ "name": "Everything", "settings": settings });
    let (status, saved) = send_json(&app, "POST", "/api/programs", &new).await;
    assert_eq!(status, StatusCode::CREATED, "{saved}");

    let (mut top_sets, mut regular_sets) = (0, 0);
    for (week, planned) in (1..).zip(saved["program"]["weeks"].as_array().unwrap()) {
        for workout in planned["workouts"].as_array().unwrap() {
            for exercise in workout["exercises"].as_array().unwrap() {
                let has_top_set = exercise["top_set"].is_object();
                let log = json!({
                    "week": week, "day": workout["day"], "exercise": exercise["name"],
                    "performed_on": "2026-01-05", "weight_kg": 60, "reps": 3, "rpe": 8,
                    "sets_done": exercise["sets"],
                });
                for (path, is_right) in [
                    ("/api/programs/1/top-sets", has_top_set),
                    ("/api/programs/1/regular-sets", !has_top_set),
                ] {
                    let (status, body) = send_json(&app, "PUT", path, &log).await;
                    let expected = if is_right {
                        StatusCode::OK
                    } else {
                        StatusCode::NOT_FOUND
                    };
                    assert_eq!(status, expected, "{path} for {log}: {body}");
                }
                if has_top_set {
                    top_sets += 1;
                } else {
                    regular_sets += 1;
                }
            }
        }
    }
    // Three top sets in each of the two weeks that aren't light, out of six exercises.
    assert_eq!((top_sets, regular_sets), (6, 12));
    let count = async |path| get(&app, path).await.as_array().unwrap().len();
    assert_eq!(count("/api/programs/1/top-sets").await, top_sets);
    assert_eq!(count("/api/programs/1/regular-sets").await, regular_sets);
}

#[tokio::test]
async fn sending_the_same_request_twice_at_once_does_it_once() {
    let app = new_app();
    fill(&app).await;
    let new_program = json!({ "name": "Twice", "settings": settings() });
    let new_week = json!({ "after_week": 1, "next": "repeat" });
    for (path, body) in [
        ("/api/programs", new_program),
        ("/api/programs/1/weeks", new_week),
    ] {
        let requests: Vec<_> = (0..8)
            .map(|_| {
                let (app, body) = (app.clone(), body.clone());
                tokio::spawn(async move { send_json(&app, "POST", path, &body).await.0 })
            })
            .collect();
        let mut statuses = Vec::new();
        for request in requests {
            statuses.push(request.await.unwrap());
        }
        statuses.sort();
        let mut expected = [StatusCode::CONFLICT; 8];
        expected[0] = StatusCode::CREATED;
        assert_eq!(statuses, expected, "{path}");
    }
    assert_eq!(
        get(&app, "/api/programs").await.as_array().unwrap().len(),
        2
    );
    let program = get(&app, "/api/programs/1").await;
    assert_eq!(program["program"]["weeks"].as_array().unwrap().len(), 2);
}

/// A folder that is deleted at the end of a test.
struct TemporaryFolder(PathBuf);

impl TemporaryFolder {
    fn new() -> Self {
        let name = format!("workout-api-test-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        std::fs::create_dir(&folder).unwrap();
        Self(folder)
    }
}

impl Drop for TemporaryFolder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The real server in its own process, stopped at the end of a test.
struct Server {
    process: Child,
    address: String,
}

impl Server {
    fn start(database: &Path) -> Self {
        let mut process = Command::new(env!("CARGO_BIN_EXE_workout-api"))
            .env("DATABASE_PATH", database)
            // Any free port.
            .env("PORT", "0")
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut line = String::new();
        let output = process.stdout.take().unwrap();
        BufReader::new(output).read_line(&mut line).unwrap();
        let address = line.trim().rsplit('/').next().unwrap().to_owned();
        Self { process, address }
    }

    /// Returns the status and the body.
    fn send(&self, method: &str, path: &str, body: &str) -> (u16, String) {
        let mut stream = TcpStream::connect(&self.address).unwrap();
        // Version 1.0 closes the connection after the response, and doesn't split it.
        write!(
            stream,
            "{method} {path} HTTP/1.0\r\nHost: localhost\r\nContent-Type: {JSON}\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        let (head, body) = response.split_once("\r\n\r\n").unwrap();
        let status = head.split(' ').nth(1).unwrap().parse().unwrap();
        (status, body.to_owned())
    }

    fn read_everything(&self) -> Vec<(u16, String)> {
        READS.map(|path| self.send("GET", path, "")).into()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

#[test]
fn everything_is_still_there_after_a_restart() {
    let folder = TemporaryFolder::new();
    let database = folder.0.join("workouts.db");

    let server = Server::start(&database);
    let (status, page) = server.send("GET", "/", "");
    assert_eq!(status, 200);
    assert!(page.contains("</html>"));
    for (method, path, body) in data() {
        let (status, response) = server.send(method, path, &body.to_string());
        assert!((200..300).contains(&status), "{method} {path}: {response}");
    }
    let before = server.read_everything();
    for ((status, body), path) in before.iter().zip(READS) {
        assert_eq!(*status, 200, "{path}: {body}");
        assert_ne!(body, "[]", "{path}");
    }
    drop(server);

    let server = Server::start(&database);
    assert_eq!(server.read_everything(), before);
}
