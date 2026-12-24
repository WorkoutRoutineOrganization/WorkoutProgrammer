//! The HTTP API, which also serves the web page.

mod exercises;

use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use tokio::task::spawn_blocking;
use workout_core::{Program, ProgramRequest, RequestError, generate_program};

pub use exercises::{AddError, Exercise, ExerciseDb, NewExercise, SEARCH_LIMIT};

const PAGE: &str = include_str!("../../../frontend/index.html");

pub fn app(exercises: ExerciseDb) -> Router {
    Router::new()
        .route("/", get(|| async { Html(PAGE) }))
        .route("/api/program", post(create_program))
        .route("/api/exercises", get(search_exercises).post(add_exercise))
        .with_state(exercises)
}

async fn create_program(
    State(exercises): State<ExerciseDb>,
    request: Result<Json<ProgramRequest>, JsonRejection>,
) -> Result<Json<Program>, ApiError> {
    let Json(request) = request?;
    let program = run_blocking(move || {
        let names = request.exercises.iter().map(|plan| plan.name.as_str());
        let rep_ranges = exercises.rep_ranges(names)?;
        Ok(generate_program(&request, &rep_ranges)?)
    })
    .await?;
    Ok(Json(program))
}

#[derive(Deserialize)]
struct SearchQuery {
    #[serde(default)]
    search: String,
}

async fn search_exercises(
    State(exercises): State<ExerciseDb>,
    query: Result<Query<SearchQuery>, QueryRejection>,
) -> Result<Json<Vec<Exercise>>, ApiError> {
    let Query(query) = query?;
    let found = run_blocking(move || Ok(exercises.search(&query.search)?)).await?;
    Ok(Json(found))
}

async fn add_exercise(
    State(exercises): State<ExerciseDb>,
    new: Result<Json<NewExercise>, JsonRejection>,
) -> Result<(StatusCode, Json<Exercise>), ApiError> {
    let Json(new) = new?;
    let added = run_blocking(move || Ok(exercises.add(&new)?)).await?;
    Ok((StatusCode::CREATED, Json(added)))
}

/// Runs database work on a thread where waiting for the disk is fine.
async fn run_blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, ApiError> + Send + 'static,
) -> Result<T, ApiError> {
    spawn_blocking(work).await.unwrap_or_else(|error| {
        eprintln!("A database task failed: {error}");
        Err(ApiError::internal())
    })
}

struct ApiError {
    status: StatusCode,
    message: String,
}

#[derive(Serialize)]
struct ErrorBody {
    error: String,
}

impl ApiError {
    /// An error whose details are in the server's output, not the response.
    fn internal() -> Self {
        Self {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            message: "Something went wrong on the server.".to_owned(),
        }
    }
}

impl From<rusqlite::Error> for ApiError {
    fn from(error: rusqlite::Error) -> Self {
        eprintln!("Database error: {error}");
        Self::internal()
    }
}

impl From<AddError> for ApiError {
    fn from(error: AddError) -> Self {
        let status = match error {
            AddError::Database(error) => return error.into(),
            AddError::AlreadyExists { .. } => StatusCode::CONFLICT,
            AddError::BlankName | AddError::LongName | AddError::InvalidRepRange(_) => {
                StatusCode::UNPROCESSABLE_ENTITY
            }
        };
        Self {
            status,
            message: error.to_string(),
        }
    }
}

impl From<QueryRejection> for ApiError {
    fn from(rejection: QueryRejection) -> Self {
        Self {
            status: rejection.status(),
            message: rejection.body_text(),
        }
    }
}

impl From<JsonRejection> for ApiError {
    fn from(rejection: JsonRejection) -> Self {
        Self {
            status: rejection.status(),
            message: rejection.body_text(),
        }
    }
}

impl From<RequestError> for ApiError {
    fn from(error: RequestError) -> Self {
        Self {
            status: StatusCode::UNPROCESSABLE_ENTITY,
            message: error.to_string(),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let body = ErrorBody {
            error: self.message,
        };
        (self.status, Json(body)).into_response()
    }
}
